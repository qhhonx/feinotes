//! Native Messaging for the Chromium extension packaged in Fei Notes.app.

use anyhow::{Context as _, Result, ensure};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use fdl_core::web_clip::{CLIP_LIMIT, ClipPayload};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant};

const HOST: &str = "app.feinotes.clipper";
const CHROME_BUNDLE: &std::ffi::CStr = c"com.google.Chrome";
const CHROME_SUPPORT_HINT: &str = "~/Library/Application Support/Google/Chrome";

fn app_bundle() -> Result<PathBuf> {
    let executable = std::env::current_exe()?;
    let bundle = executable.ancestors().nth(3).context("Fei Notes application bundle missing")?;
    ensure!(bundle.extension().is_some_and(|ext| ext == "app"), "Fei Notes application bundle missing");
    Ok(bundle.to_path_buf())
}

pub(crate) fn extension_dir() -> Result<PathBuf> {
    let dir = app_bundle()?.join("Contents/Resources/FeiNotesClipper");
    ensure!(dir.join("manifest.json").is_file(), "Bundled extension missing");
    Ok(dir)
}

fn extension_id(extension: &Path) -> Result<String> {
    let manifest: Value = serde_json::from_reader(File::open(extension.join("manifest.json"))?)?;
    let key = manifest["key"].as_str().context("Bundled extension key missing")?;
    let digest = Sha256::digest(STANDARD.decode(key)?);
    Ok(digest[..16].iter().flat_map(|byte| [(b'a' + (byte >> 4)) as char, (b'a' + (byte & 15)) as char]).collect())
}

fn quote(path: &Path) -> Result<String> {
    let path = path.to_str().context("Unsupported characters in path")?;
    Ok(format!("'{}'", path.replace('\'', "'\\''")))
}

fn publish(path: &Path, data: &[u8], mode: u32) -> Result<()> {
    let temp = path.with_extension(format!("{}.tmp", uuid::Uuid::new_v4()));
    let mut file = OpenOptions::new().write(true).create_new(true).mode(mode).open(&temp)?;
    let result = file.write_all(data).and_then(|()| fs::rename(&temp, path));
    if result.is_err() { let _ = fs::remove_file(temp); }
    Ok(result?)
}

fn install(browser_support: &Path) -> Result<bool> {
    let bundle = app_bundle()?;
    let extension = extension_dir()?;
    let inbox = crate::web_clip::inbox_dir();
    register(browser_support, &chrome_picker_directory()?, &bundle, &extension, &inbox)
}

fn install_default() -> Result<bool> {
    let Some(path) = dirs::home_dir().and_then(|home| default_chrome_support(&home)) else { return Ok(false) };
    match install(&path) {
        Ok(registered) => Ok(registered),
        Err(error) if error.downcast_ref::<io::Error>().is_some_and(|error|
            matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::PermissionDenied)) => Ok(false),
        Err(error) => Err(error),
    }
}

fn default_chrome_support(home: &Path) -> Option<PathBuf> {
    if sandbox_user_home(home).is_some() { return None; }
    let path = home.join(CHROME_SUPPORT_HINT.trim_start_matches("~/"));
    path.is_dir().then_some(path)
}

// The panel can navigate to the real user directory before sandbox access is granted.
fn sandbox_user_home(home: &Path) -> Option<&Path> {
    let containers = home.parent()?.parent()?;
    (home.ends_with("Data") && containers.ends_with("Library/Containers"))
        .then(|| containers.parent()?.parent()).flatten()
}

fn chrome_folder_for_picker(home: &Path) -> PathBuf {
    sandbox_user_home(home).unwrap_or(home).join(CHROME_SUPPORT_HINT.trim_start_matches("~/"))
}

fn chrome_picker_directory() -> Result<PathBuf> {
    Ok(chrome_folder_for_picker(&dirs::home_dir().context("User home directory unavailable")?))
}

fn is_chrome_root(folder: &Path, default: &Path) -> bool {
    if folder == default || default.canonicalize().is_ok_and(|path| path == folder) { return true; }
    // A custom --user-data-dir belongs to the running browser that owns its singleton lock.
    let Some(pid) = fs::read_link(folder.join("SingletonLock")).ok()
        .and_then(|link| link.to_str()?.rsplit_once('-')?.1.parse::<i32>().ok()) else { return false };
    folder.join("Local State").is_file()
        && objc2_app_kit::NSRunningApplication::runningApplicationWithProcessIdentifier(pid)
            .and_then(|app| app.bundleIdentifier()).is_some_and(|id| id.to_string() == "com.google.Chrome")
}

async fn choose_chrome_folder() -> Result<Option<PathBuf>> {
    use block2::RcBlock;
    use objc2::{ClassType, rc::Retained};
    use objc2_app_kit::{NSModalResponseOK, NSOpenPanel};
    use objc2_foundation::{NSString, NSURL};
    // Some AppKit versions return nil despite the binding's non-null annotation.
    let panel: Retained<NSOpenPanel> = unsafe {
        let panel: Option<Retained<NSOpenPanel>> = objc2::msg_send![NSOpenPanel::class(), openPanel];
        panel.context("Could not open the Chrome folder picker")?
    };
    panel.setCanChooseDirectories(true);
    panel.setCanChooseFiles(false);
    panel.setAllowsMultipleSelection(false);
    panel.setCanCreateDirectories(false);
    panel.setDirectoryURL(NSURL::from_directory_path(chrome_picker_directory()?).as_deref());
    panel.setPrompt(Some(&NSString::from_str(crate::settings::tr("选择 Chrome 数据文件夹", "Choose the Chrome Data Folder"))));
    let (send, receive) = async_channel::bounded(1);
    let selected = panel.clone();
    panel.beginWithCompletionHandler(&RcBlock::new(move |response| {
        let path = (response == NSModalResponseOK).then(|| selected.URL()?.to_file_path()).flatten();
        let _ = send.try_send(path);
    }));
    Ok(receive.recv().await?)
}

fn chrome_application() -> *mut objc::runtime::Object {
    use objc::{class, msg_send, runtime::Object, sel, sel_impl};
    unsafe {
        let workspace: *mut Object = msg_send![class!(NSWorkspace), sharedWorkspace];
        let identifier: *mut Object = msg_send![class!(NSString), stringWithUTF8String: CHROME_BUNDLE.as_ptr()];
        msg_send![workspace, URLForApplicationWithBundleIdentifier: identifier]
    }
}

/// Rasterize the installed app's icon using AppKit, including ICNS representations.
fn chrome_icon(app: *mut objc::runtime::Object) -> Option<gpui::ImageSource> {
    use objc::{class, msg_send, runtime::Object, sel, sel_impl};
    use std::sync::Arc;
    let image = unsafe {
        let path: *mut Object = msg_send![app, path];
        let workspace: *mut Object = msg_send![class!(NSWorkspace), sharedWorkspace];
        let icon: *mut Object = msg_send![workspace, iconForFile: path];
        let null = std::ptr::null_mut::<std::ffi::c_void>();
        let cg: *mut std::ffi::c_void = msg_send![icon, CGImageForProposedRect: null context: null hints: null];
        if cg.is_null() { return None; }
        let rep: *mut Object = msg_send![class!(NSBitmapImageRep), alloc];
        let rep: *mut Object = msg_send![rep, initWithCGImage: cg];
        if rep.is_null() { return None; }
        let properties: *mut Object = msg_send![class!(NSDictionary), dictionary];
        const PNG: usize = 4; // NSBitmapImageFileTypePNG
        let data: *mut Object = msg_send![rep, representationUsingType: PNG properties: properties];
        let len: usize = msg_send![data, length];
        let ptr: *const u8 = msg_send![data, bytes];
        let image = if ptr.is_null() || len == 0 { None } else {
            image::load_from_memory_with_format(std::slice::from_raw_parts(ptr, len), image::ImageFormat::Png).ok()
        };
        let _: () = msg_send![rep, release];
        image
    }?;
    let mut image = image.thumbnail(64, 64).into_rgba8();
    for pixel in image.pixels_mut() { pixel.0.swap(0, 2); }
    Some(Arc::new(gpui::RenderImage::new(vec![image::Frame::new(image)])).into())
}

pub(crate) fn show_install_guide(parent: &gpui::Window, cx: &mut gpui::App) -> Result<()> {
    use gpui::*;
    use objc::{msg_send, runtime::{NO, Object}, sel, sel_impl};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    if let Some(guide) = cx.windows().into_iter().find_map(|w| w.downcast::<InstallGuide>()) {
        return guide.update(cx, |_, window, _| window.activate_window());
    }
    let extension = extension_dir()?;
    let desired = size(px(508.), px(550.));
    let display = parent.display(cx);
    let bounds = display.as_ref().map(|display| {
        let usable = display.visible_bounds();
        let offset = usable.origin - display.bounds().origin;
        let size = size(desired.width.min(usable.size.width), desired.height.min((usable.size.height - px(60.)).max(px(200.))));
        WindowBounds::Windowed(Bounds {
            origin: point(offset.x + (usable.size.width - size.width - px(24.)).max(px(0.)),
                offset.y + (usable.size.height - size.height - px(24.)).max(px(0.))),
            size,
        })
    });
    cx.open_window(WindowOptions {
        window_bounds: bounds, display_id: display.as_ref().map(|d| d.id()),
        titlebar: Some(TitlebarOptions {
            title: Some(crate::settings::tr("飞记剪存安装指南", "Fei Notes Clipper Setup Guide").into()),
            appears_transparent: false, traffic_light_position: None,
        }),
        kind: WindowKind::Floating, focus: true, is_resizable: false, is_minimizable: false,
        ..Default::default()
    }, move |window, cx| {
        if let Ok(handle) = HasWindowHandle::window_handle(window)
            && let RawWindowHandle::AppKit(handle) = handle.as_raw() {
            unsafe {
                let view: *mut Object = handle.ns_view.as_ptr().cast();
                let panel: *mut Object = msg_send![view, window];
                if !panel.is_null() {
                    let _: () = msg_send![panel, setHidesOnDeactivate: NO];
                }
            }
        }
        cx.new(|cx| {
            let mut guide = InstallGuide {
                extension, connection: Connection::Preparing, chrome_icon: None, opening: None,
                browser_error: None, chrome_opened: false, extensions_copied: false, step: GuideStep::DeveloperMode, manual: false, copied: false,
            };
            guide.prepare_connection(crate::devtools::take_pick().and_then(|paths| paths.into_iter().next()), cx);
            guide
        })
    })?;
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Connection { MissingChrome, Preparing, NeedsFolder, WrongFolder, Failed, Ready }

#[derive(Clone, Copy, PartialEq, Eq)]
enum ChromePage { Extensions, Sample }

#[derive(Clone, Copy, PartialEq, Eq)]
enum GuideStep { DeveloperMode, Load, Sample }

struct InstallGuide {
    extension: PathBuf,
    connection: Connection,
    chrome_icon: Option<gpui::ImageSource>,
    opening: Option<ChromePage>,
    browser_error: Option<ChromePage>,
    chrome_opened: bool,
    extensions_copied: bool,
    step: GuideStep,
    manual: bool,
    copied: bool,
}

fn guide_button(id: &'static str, primary: bool) -> crate::design::Button {
    use crate::design::{Button, ButtonSize};
    use gpui::{Styled, px};
    let button = if primary { Button::primary(id) } else { Button::outline(id) };
    button.sized(ButtonSize::Sm).min_w(px(96.))
}

impl InstallGuide {
    fn confirm_step(&mut self, step: GuideStep, cx: &mut gpui::Context<Self>) {
        if self.step != step { return; }
        self.step = match step {
            GuideStep::DeveloperMode => GuideStep::Load,
            GuideStep::Load => GuideStep::Sample,
            GuideStep::Sample => return,
        };
        self.manual = false;
        self.copied = false;
        cx.notify();
    }

    fn prepare_connection(&mut self, picked: Option<PathBuf>, cx: &mut gpui::Context<Self>) {
        let chrome = chrome_application();
        if chrome.is_null() {
            self.connection = Connection::MissingChrome;
            cx.notify();
            return;
        }
        if self.chrome_icon.is_none() { self.chrome_icon = chrome_icon(chrome); }
        self.copied = false;
        self.connection = Connection::Preparing;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let manual = picked.is_some();
            let result = cx.background_executor().spawn(async move {
                match picked { Some(path) => install(&path), None => install_default() }
            }).await;
            let _ = this.update(cx, |guide, cx| {
                guide.connection = match result {
                    Ok(true) => Connection::Ready,
                    Ok(false) if manual => Connection::WrongFolder,
                    Ok(false) => Connection::NeedsFolder,
                    Err(error) => {
                        log::warn!("Could not register the clipper native host: {error}");
                        Connection::Failed
                    }
                };
                cx.notify();
            });
        }).detach();
    }

    fn pick_chrome_data(&mut self, cx: &mut gpui::Context<Self>) {
        if let Some(path) = crate::devtools::take_pick().and_then(|paths| paths.into_iter().next()) {
            self.prepare_connection(Some(path), cx);
            return;
        }
        let previous = self.connection;
        self.connection = Connection::Preparing;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let picked = choose_chrome_folder().await;
            let _ = this.update(cx, |guide, cx| match picked {
                Ok(Some(path)) => guide.prepare_connection(Some(path), cx),
                result => {
                    guide.connection = if let Err(error) = result {
                        log::warn!("Could not choose the Chrome data folder: {error}");
                        Connection::Failed
                    } else { previous };
                    cx.notify();
                }
            });
        }).detach();
    }

    fn open_chrome(&mut self, page: ChromePage, cx: &mut gpui::Context<Self>) {
        if self.opening.is_some() || (page == ChromePage::Sample && self.step != GuideStep::Sample) { return; }
        self.opening = Some(page);
        self.browser_error = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let opened = cx.background_executor().spawn(async move { open_chrome_page(page) }).await;
            let _ = this.update(cx, |guide, cx| {
                guide.opening = None;
                match opened {
                    Ok(()) => guide.chrome_opened = page == ChromePage::Extensions,
                    Err(error) => {
                        log::warn!("Could not open the clipper setup page in Chrome: {error}");
                        guide.browser_error = Some(page);
                    }
                }
                cx.notify();
            });
        }).detach();
    }

    fn connection_help(&self, cx: &mut gpui::Context<Self>) -> gpui::AnyElement {
        use crate::{design::color, settings::tr, ui::ui_para};
        use gpui::{prelude::*, *};
        let mut block = div().bg(color::muted_half()).rounded(px(crate::design::geo().card_r))
            .p(px(14.)).flex().flex_col().gap(px(9.)).text_color(color::foreground());
        block = match self.connection {
            Connection::MissingChrome => block
                .child(ui_para(tr("请先安装 Google Chrome，然后回到这里继续。", "Install Google Chrome, then return here to continue.")))
                .child(div().flex().flex_wrap().gap(px(8.))
                    .child(guide_button("clipper-download-chrome", true).label(tr("下载 Chrome", "Download Chrome"))
                        .on_click(|_, _, cx| cx.open_url("https://www.google.com/chrome/")))
                    .child(guide_button("clipper-check-chrome", false).label(tr("检查是否已安装", "Check again"))
                        .on_click(cx.listener(|guide, _, _, cx| guide.prepare_connection(None, cx))))),
            Connection::NeedsFolder | Connection::WrongFolder | Connection::Failed => block
                .child(ui_para(match self.connection {
                    Connection::WrongFolder => tr("选中的文件夹不是 Chrome 数据文件夹，请重新选择。", "This is not the Chrome data folder. Please choose again."),
                    Connection::Failed => tr("无法连接 Chrome，请重新选择数据文件夹并允许访问。", "Could not connect to Chrome. Choose the data folder again and allow access."),
                    _ => tr("请选择 Chrome 数据文件夹，将剪存扩展连接到飞记。", "Choose the Chrome data folder to connect the clipper to Fei Notes."),
                }))
                .child(div().text_size(px(12.)).text_color(color::muted_foreground())
                    .child(ui_para(tr("选择器会打开默认的 Chrome 数据文件夹。若使用自定义目录，请先打开对应的 Chrome。", "The picker opens at the default Chrome data folder. For a custom location, open Chrome with that folder first."))))
                .child(div().flex().flex_wrap().gap(px(8.))
                    .child(guide_button("clipper-choose-chrome-data", true).label(if self.connection == Connection::WrongFolder { tr("重新选择", "Choose again") } else { tr("选择数据文件夹", "Choose data folder") })
                        .on_click(cx.listener(|guide, _, _, cx| guide.pick_chrome_data(cx))))
                    .child(guide_button("clipper-copy-chrome-data", false).icon(if self.copied { "check" } else { "copy" })
                        .label(if self.copied { tr("已复制", "Copied") } else { tr("复制默认路径", "Copy default path") })
                        .on_click(cx.listener(|guide, _, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(CHROME_SUPPORT_HINT.into()));
                            guide.copied = true;
                            cx.notify();
                        })))),
            Connection::Preparing | Connection::Ready =>
                block.child(ui_para(tr("正在准备飞记与 Chrome 的连接…", "Connecting Fei Notes with Chrome…"))),
        };
        block.into_any_element()
    }
}

impl InstallGuide {
    fn steps(&self, cx: &mut gpui::Context<Self>) -> gpui::AnyElement {
        use crate::{design::{self, Badge, Button, ButtonSize, color, icon}, settings::tr, ui::{ui_para, ui_text}};
        use gpui::{prelude::*, *};
        let view = cx.weak_entity();
        let radius = design::geo().card_r;
        let muted = color::muted_foreground();
        let hint = |copy| div().text_size(px(12.)).text_color(muted).child(ui_para(copy));
        let panel = |step, number, title, copy, content: AnyElement| {
            let active = self.step == step;
            let accent = color::control_fill();
            let badge = if active { Badge::colored(number, (accent, color::control_foreground())) } else { Badge::new(number) };
            div().w_full().p(px(12.)).rounded(px(radius)).border_1()
                .border_color(if active { design::alpha(accent, 0.35) } else { color::border() })
                .bg(if active { design::alpha(accent, 0.10) } else { color::background() })
                .flex().flex_col().gap(px(8.))
                .child(div().flex().items_center().gap(px(8.)).child(badge)
                    .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(ui_text(title))))
                .child(hint(copy)).child(content)
        };
        let folder = div().id("clipper-install-folder").w_full().px(px(12.)).py(px(9.))
            .cursor(CursorStyle::OpenHand).rounded(px(radius)).border_1().border_color(color::border()).bg(color::card())
            .hover(|s| s.bg(color::accent())).flex().items_center().gap(px(9.))
            .child(icon("folder", 22., color::control_fill()).flex_none())
            .child(div().font_weight(FontWeight::SEMIBOLD).flex_1().min_w_0().child(ui_text(tr("飞记剪存", "Fei Notes Clipper"))))
            .child(div().text_size(px(11.)).text_color(muted).child(tr("拖动文件夹", "Drag folder")))
            .child(icon("grip-vertical", 17., muted).flex_none())
            .on_drag(self.extension.clone(), move |_, _, _, cx| {
                let _ = view.update(cx, |guide, cx| {
                    if !guide.chrome_opened { guide.open_chrome(ChromePage::Extensions, cx); }
                });
                cx.new(|_| Empty)
            })
            .external_drag_payload(|path: &PathBuf, _, _| {
                Some(ExternalDragPayload::Files(FileDragPaths::new([(path.clone(), true)])))
            });
        let configuring = self.step == GuideStep::DeveloperMode;
        let loading = self.step == GuideStep::Load;
        let trying = self.step == GuideStep::Sample;
        let browser = div().flex().flex_wrap().gap(px(8.))
            .child(guide_button("clipper-open-chrome", configuring && !self.chrome_opened)
                .disabled(self.opening.is_some())
                .label(if self.opening == Some(ChromePage::Extensions) { tr("正在打开…", "Opening…") }
                    else { tr("打开 Chrome", "Open Chrome") })
                .on_click(cx.listener(|guide, _, _, cx| guide.open_chrome(ChromePage::Extensions, cx))))
            .child(guide_button("clipper-copy-extensions-url", configuring && self.chrome_opened)
                .icon(if self.extensions_copied { "check" } else { "copy" })
                .label(if self.extensions_copied { tr("地址已复制", "Address copied") }
                    else { tr("复制扩展页地址", "Copy extensions address") })
                .on_click(cx.listener(|guide, _, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string("chrome://extensions/".into()));
                    guide.extensions_copied = true;
                    cx.notify();
                })))
            .when(configuring, |d| d.child(guide_button("clipper-confirm-dev-mode", self.chrome_opened)
                .label(tr("开发者模式已开启", "Developer mode is on"))
                .on_click(cx.listener(|guide, _, _, cx| guide.confirm_step(GuideStep::DeveloperMode, cx)))));
        let load = div().flex().flex_col().gap(px(8.)).child(folder)
            .child(div().flex().flex_wrap().items_center().gap(px(8.))
                .when(loading, |d| d.child(guide_button("clipper-confirm-load", true)
                    .label(tr("扩展已加载", "Extension is loaded"))
                    .on_click(cx.listener(|guide, _, _, cx| guide.confirm_step(GuideStep::Load, cx)))))
                .child(Button::ghost("clipper-show-manual").sized(ButtonSize::Sm)
                    .icon(if self.manual { "chevron-down" } else { "chevron-right" })
                    .label(tr("用文件夹选择器安装", "Use the folder picker"))
                    .on_click(cx.listener(|guide, _, _, cx| { guide.manual = !guide.manual; cx.notify(); }))))
            .when(self.manual, |d| d.child(div().rounded(px(radius)).bg(color::muted_half()).p(px(10.))
                .flex().flex_col().gap(px(8.))
                .child(hint(tr("在 Chrome 点「加载未打包的扩展程序」，按 ⌘⇧G，粘贴路径并确认。",
                    "In Chrome, click Load unpacked, press ⌘⇧G, paste the path, and confirm.")))
                .child(div().flex().gap(px(8.))
                    .child(guide_button("clipper-copy-extension", false).flex_1().icon("copy")
                        .label(tr("复制路径", "Copy Path"))
                        .on_click(cx.listener(|guide, _, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(guide.extension.display().to_string()));
                            guide.copied = true;
                            cx.notify();
                        })))
                    .child(guide_button("clipper-reveal-folder", false).flex_1().icon("folder-open")
                        .label(tr("在访达中显示", "Show in Finder"))
                        .on_click(cx.listener(|guide, _, _, cx| cx.reveal_path(&guide.extension)))))
                .when(self.copied, |d| d.child(hint(tr("已复制路径", "Path copied"))))));
        let sample = guide_button("clipper-open-sample", trying).disabled(!trying || self.opening.is_some())
            .label(if self.opening == Some(ChromePage::Sample) { tr("正在打开…", "Opening…") }
                else { tr("在 Chrome 打开飞记官网", "Open the Fei Notes Website in Chrome") })
            .on_click(cx.listener(|guide, _, _, cx| guide.open_chrome(ChromePage::Sample, cx))).self_start();
        div().flex().flex_col().gap(px(10.))
            .child(panel(GuideStep::DeveloperMode, "1", tr("开启开发者模式", "Turn on Developer Mode"),
                if self.browser_error == Some(ChromePage::Extensions) {
                    tr("请先打开 Chrome，再把扩展页地址粘贴到地址栏。", "Open Chrome, then paste the extensions address into its address bar.")
                } else { tr("打开 Chrome，把扩展页地址粘贴到地址栏，再开启右上角的「开发者模式」。", "Open Chrome, paste the extensions address into its address bar, then turn on Developer mode at the top right.") },
                browser.into_any_element()))
            .child(panel(GuideStep::Load, "2", tr("加载飞记剪存", "Load Fei Notes Clipper"),
                tr("把文件夹拖到 Chrome 扩展页的空白处。看到「飞记剪存」后，点「扩展已加载」。",
                    "Drop the folder onto Chrome’s Extensions page. Confirm when Fei Notes Clipper appears."),
                load.into_any_element()))
            .child(panel(GuideStep::Sample, "3", tr("试剪第一篇", "Try Your First Clip"),
                if self.browser_error == Some(ChromePage::Sample) {
                    tr("请在 Chrome 地址栏输入 feinotes.app，再选择「飞记剪存 → 全文」。",
                        "Enter feinotes.app in Chrome’s address bar, then choose Fei Notes Clipper → Article.")
                } else { tr("打开飞记官网后，在 Chrome 工具栏的扩展菜单选择「飞记剪存 → 全文」。",
                    "On the Fei Notes website, choose Fei Notes Clipper → Article from Chrome’s extensions menu.") },
                sample.into_any_element()))
            .into_any_element()
    }
}

impl gpui::Render for InstallGuide {
    fn render(&mut self, _: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
        use crate::{design::color, settings::tr, ui::{ui_para, ui_text}};
        use gpui::{prelude::*, *};
        div().id("clipper-guide").size_full().overflow_y_scroll().p(px(20.)).flex().flex_col().gap(px(16.))
            .font_family(crate::theme::ui_family()).text_size(px(13.)).line_height(px(18.))
            .bg(color::background()).text_color(color::foreground())
            .child(div().flex().items_center().gap(px(10.)).flex_none()
                .child(img(crate::settings::about_icon()).size(px(42.)).flex_none())
                .child(div().min_w_0().flex_1().flex().flex_col().gap(px(4.))
                    .child(div().text_size(px(18.)).font_weight(FontWeight::SEMIBOLD)
                        .child(ui_text(tr("安装飞记剪存", "Install Fei Notes Clipper"))))
                    .child(div().text_size(px(12.)).text_color(color::muted_foreground())
                        .child(ui_para(tr("在 Google Chrome 把网页存成飞记文档。", "Save pages from Google Chrome as Fei Notes documents.")))))
                .when_some(self.chrome_icon.clone(), |d, logo| d.child(img(logo).size(px(32.)).flex_none())))
            .child(div().flex_none().child(if self.connection == Connection::Ready { self.steps(cx) } else { self.connection_help(cx) }))
    }
}

fn register(browser_support: &Path, default: &Path, bundle: &Path, extension: &Path, inbox: &Path) -> Result<bool> {
    let browser_support = browser_support.canonicalize()?;
    ensure!(browser_support.is_dir(), "Browser data folder missing");
    if !is_chrome_root(&browser_support, default) { return Ok(false); }
    let id = extension_id(extension)?;
    let hosts = browser_support.join("NativeMessagingHosts");
    fs::create_dir_all(&hosts)?;
    let launcher = hosts.join(format!("{HOST}.sh"));
    let origin = format!("chrome-extension://{id}/");
    let script = format!("#!/bin/sh\nexec {} --clipper-native-host {} {} \"$@\"\n",
        quote(&bundle.join("Contents/MacOS/quiet_md"))?, quote(bundle)?, quote(inbox)?);
    let manifest = json!({
        "name": HOST, "description": "Fei Notes Web Clipper",
        "path": launcher, "type": "stdio", "allowed_origins": [origin],
    });
    publish(&launcher, script.as_bytes(), 0o700)?;
    publish(&hosts.join(format!("{HOST}.json")), &serde_json::to_vec_pretty(&manifest)?, 0o600)?;
    Ok(true)
}

fn open_chrome_page(page: ChromePage) -> Result<()> {
    // Sandboxed callers may only deliver schemes the target app declares.
    // Chrome does not declare chrome:, so the guide copies that address.
    let url = match page { ChromePage::Extensions => None, ChromePage::Sample => Some("https://feinotes.app/") };
    open_application_url(url, None)
}

fn open_application_url(url: Option<&str>, bundle: Option<&Path>) -> Result<()> {
    use objc::{class, msg_send, runtime::Object, sel, sel_impl};
    let (send, receive) = std::sync::mpsc::sync_channel(1);
    // Keep the request in the signed app's sandbox context, rather than
    // launching /usr/bin/open and mistaking its exit status for delivery.
    objc::rc::autoreleasepool(|| unsafe {
        let app = if let Some(bundle) = bundle {
            let path = std::ffi::CString::new(bundle.to_str().context("Unsupported application path")?)?;
            let path: *mut Object = msg_send![class!(NSString), stringWithUTF8String: path.as_ptr()];
            msg_send![class!(NSURL), fileURLWithPath: path]
        } else { chrome_application() };
        ensure!(!app.is_null(), "Application is not installed");
        let workspace: *mut Object = msg_send![class!(NSWorkspace), sharedWorkspace];
        let configuration: *mut Object = msg_send![class!(NSWorkspaceOpenConfiguration), configuration];
        let callback = block2::RcBlock::new(move |app: *mut objc2::runtime::AnyObject, error: *mut objc2::runtime::AnyObject| {
            let result = if !error.is_null() {
                let error = error.cast::<Object>();
                let code: isize = msg_send![error, code];
                let description: *mut Object = msg_send![error, description];
                let text: *const std::ffi::c_char = msg_send![description, UTF8String];
                let detail = if text.is_null() { String::new() } else { std::ffi::CStr::from_ptr(text).to_string_lossy().into_owned() };
                Err(anyhow::anyhow!("Application launch failed (code {code}): {detail}"))
            } else if app.is_null() { Err(anyhow::anyhow!("Application did not accept the launch request")) }
            else { Ok(()) };
            let _ = send.send(result);
        });
        let handler = std::ptr::from_ref(&*callback).cast::<Object>();
        if let Some(url) = url {
            let string: *mut Object = msg_send![class!(NSString), stringWithUTF8String: std::ffi::CString::new(url)?.as_ptr()];
            let url: *mut Object = msg_send![class!(NSURL), URLWithString: string];
            ensure!(!url.is_null(), "Invalid application URL");
            let urls: *mut Object = msg_send![class!(NSArray), arrayWithObject: url];
            let _: () = msg_send![workspace, openURLs: urls withApplicationAtURL: app configuration: configuration completionHandler: handler];
        } else {
            let _: () = msg_send![workspace, openApplicationAtURL: app configuration: configuration completionHandler: handler];
        }
        Ok::<_, anyhow::Error>(())
    })?;
    receive.recv_timeout(Duration::from_secs(15)).context("Application launch did not complete")?
}

fn read_clip(input: &mut impl Read) -> Result<Option<Vec<u8>>> {
    let mut length = [0; 4];
    if input.read(&mut length[..1])? == 0 { return Ok(None); }
    input.read_exact(&mut length[1..])?;
    let length = u32::from_ne_bytes(length) as usize;
    ensure!((1..=CLIP_LIMIT).contains(&length), "Invalid clip message size");
    let mut bytes = vec![0; length];
    input.read_exact(&mut bytes)?;
    ClipPayload::from_slice(&bytes)?;
    Ok(Some(bytes))
}

fn deliver(bundle: &Path, inbox: &Path, bytes: &[u8]) -> Result<Value> {
    DirBuilder::new().recursive(true).mode(0o700).create(inbox)?;
    let id = uuid::Uuid::new_v4().to_string();
    let path = inbox.join(format!("{id}.json"));
    let receipt = path.with_extension("receipt");
    publish(&path, bytes, 0o600)?;
    let result = (|| {
        open_application_url(Some(&format!("feinotes://clip/{id}")), Some(bundle))?;
        let deadline = Instant::now() + Duration::from_secs(20);
        while Instant::now() < deadline {
            match File::open(&receipt) {
                Ok(file) => return Ok(serde_json::from_reader(file.take(1024 * 1024))?),
                Err(error) if error.kind() == io::ErrorKind::NotFound => sleep(Duration::from_millis(50)),
                Err(error) => return Err(error.into()),
            }
        }
        anyhow::bail!("Fei Notes did not confirm the clip")
    })();
    let _ = fs::remove_file(path);
    let _ = fs::remove_file(receipt);
    result
}

pub(crate) fn run() {
    let mut args = std::env::args_os().skip(2);
    let reply = (|| {
        let bundle = PathBuf::from(args.next().context("Fei Notes application bundle missing")?);
        let inbox = PathBuf::from(args.next().context("Clip inbox missing")?);
        let origin = args.next().context("Extension origin missing")?;
        ensure!(bundle == app_bundle()? && inbox.is_absolute(), "Invalid native host paths");
        ensure!(origin == std::ffi::OsString::from(format!("chrome-extension://{}/", extension_id(&extension_dir()?)?)),
            "Unrecognized extension origin");
        read_clip(&mut io::stdin().lock())?.map(|bytes| deliver(&bundle, &inbox, &bytes)).transpose()
    })();
    let value = match reply {
        Ok(Some(value)) => value,
        Ok(None) => return,
        Err(error) => json!({"ok": false, "error": error.to_string()}),
    };
    if let Ok(bytes) = serde_json::to_vec(&value) {
        let mut output = io::stdout().lock();
        let _ = output.write_all(&(bytes.len() as u32).to_ne_bytes()).and_then(|()| output.write_all(&bytes));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_registration_never_creates_a_phantom_chrome_profile() -> Result<()> {
        let work = std::env::temp_dir().join(format!("fei-clipper-home-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&work)?;
        assert_eq!(default_chrome_support(&work), None);
        let chrome = work.join("Library/Application Support/Google/Chrome");
        fs::create_dir_all(&chrome)?;
        assert_eq!(default_chrome_support(&work), Some(chrome.clone()));
        let sandbox = work.join("Library/Containers/app.feinotes.mac/Data");
        fs::create_dir_all(sandbox.join("Library/Application Support/Google/Chrome"))?;
        assert_eq!(default_chrome_support(&sandbox), None);
        assert_eq!(chrome_folder_for_picker(&sandbox), chrome);
        assert_eq!(chrome_folder_for_picker(&work), chrome);
        fs::remove_dir_all(work)?;
        Ok(())
    }

    #[test]
    fn registration_is_scoped_to_the_bundled_extension() -> Result<()> {
        let work = std::env::temp_dir().join(format!("fei-clipper-host-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&work)?;
        let extension = work.join("extension");
        fs::create_dir(&extension)?;
        fs::write(extension.join("manifest.json"), r#"{"key":"AQID"}"#)?;
        let browser = work.canonicalize()?;
        let bundle = work.join("Fei's Notes.app");
        let inbox = work.join("Clip Inbox");
        for wrong in [work.join("Documents/飞记剪存"), work.join("Default"), work.join("Chrome")] {
            fs::create_dir_all(&wrong)?;
            assert!(!register(&wrong, &browser, &bundle, &extension, &inbox)?);
            assert!(!wrong.join("NativeMessagingHosts").exists());
        }
        assert!(register(&browser, &browser, &bundle, &extension, &inbox)?);
        let hosts = browser.join("NativeMessagingHosts");
        let manifest: Value = serde_json::from_reader(File::open(hosts.join(format!("{HOST}.json")))?)?;
        assert_eq!(manifest["type"], "stdio");
        assert_eq!(manifest["allowed_origins"], json!([format!("chrome-extension://{}/", extension_id(&extension)?)]));
        let path = Path::new(manifest["path"].as_str().unwrap());
        assert_eq!(path, hosts.join(format!("{HOST}.sh")));
        assert!(fs::read_to_string(path)?.contains("Fei'\\''s Notes.app"));
        fs::remove_dir_all(work)?;
        Ok(())
    }

    #[test]
    fn native_messages_require_a_complete_supported_clip() -> Result<()> {
        let payload = br#"{"version":1,"mode":"link","url":"https://example.com/"}"#;
        let frame = [((payload.len() as u32).to_ne_bytes()).as_slice(), payload].concat();
        assert_eq!(read_clip(&mut frame.as_slice())?, Some(payload.to_vec()));
        assert!(read_clip(&mut &frame[..8]).is_err());
        assert!(read_clip(&mut [0; 4].as_slice()).is_err());
        Ok(())
    }
}
