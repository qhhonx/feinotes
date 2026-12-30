//! Fei Notes application host using Longbridge's UIKit platform.
#[path = "ipad_board_input.rs"]
mod board_input;
use crate::{assets::Assets, editor, settings, shared_store::SharedStore, themes};
use crate::cloud_sync::shared::NewSharedItem;
use gpui::*;
use gpui_mobile::ios::ffi;
use std::{cell::RefCell, ffi::{CStr, c_char}, path::PathBuf, rc::Rc};

thread_local! {
    static APPLICATION: RefCell<Option<ApplicationHandle>> = const { RefCell::new(None) };
    #[cfg(feature = "cloudkit-sync")]
    static EDITOR_PRESENCE_SCOPE: RefCell<Option<String>> = const { RefCell::new(None) };
}

static EDITOR_INPUT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
#[cfg(feature = "cloudkit-sync")]
static SCENE_ACTIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn editor_input_active() -> bool { EDITOR_INPUT.load(std::sync::atomic::Ordering::Relaxed) }

#[cfg(feature = "cloudkit-sync")]
pub(crate) fn editor_presence_active(workspace: &crate::app::Workspace) -> bool {
    SCENE_ACTIVE.load(std::sync::atomic::Ordering::Relaxed)
        && EDITOR_PRESENCE_SCOPE.with(|scope| scope.borrow().as_ref().is_some_and(|scope| scope == &editor_scope(workspace)))
}

#[unsafe(no_mangle)]
pub extern "C" fn fei_ios_presence_scene_active(_active: bool) {
    #[cfg(feature = "cloudkit-sync")]
    if SCENE_ACTIVE.swap(_active,std::sync::atomic::Ordering::Relaxed) != _active {
        APPLICATION.with(|slot| {
            if let Some(app) = slot.borrow().as_ref() { app.update(crate::cloud_sync::presence::wake_all); }
        });
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn fei_ios_set_editor_input(active: bool, _scope: *const c_char) {
    let changed = EDITOR_INPUT.swap(active,std::sync::atomic::Ordering::Relaxed) != active;
    #[cfg(feature = "cloudkit-sync")]
    EDITOR_PRESENCE_SCOPE.with(|scope| {
        *scope.borrow_mut() = if !_scope.is_null() { unsafe { CStr::from_ptr(_scope) }.to_str().ok().map(str::to_owned) } else { None };
    });
    APPLICATION.with(|slot| {
        if let Some(app) = slot.borrow().as_ref() {
            app.update(|cx| {
                for handle in cx.windows().into_iter().filter_map(|w|w.downcast::<crate::app::Workspace>()) {
                    let _ = handle.update(cx,|w,window,cx| {
                        #[cfg(feature = "cloudkit-sync")]
                        crate::cloud_sync::presence::wake(w.store.root(),cx);
                        if changed && let Some(editor) = &w.editor {
                            editor.update(cx,|ed,cx| {
                                if active { ed.restart_blink(window,cx); }
                                cx.notify();
                            });
                        }
                    });
                }
            });
        }
    });
}

pub(crate) fn has_cloud() -> bool {
    #[cfg(feature = "cloudkit-sync")]
    return crate::ipad_session::has_cloud();
    #[cfg(not(feature = "cloudkit-sync"))]
    false
}

fn open_editor(cx: &mut App) -> anyhow::Result<()> {
    editor::math::load_fonts(cx);
    crate::board::fonts::load(cx);
    crate::board::bind_keys(cx);
    editor::image::init_pictures(cx);
    crate::input::bind_keys(cx);
    editor::keymap::bind_keys(cx);
    editor::image::bind_keys(cx);
    crate::app::bind_keys(cx);
    crate::shortcuts::init(cx);
    settings::load();
    settings::sync_dark(cx);
    #[cfg(feature = "cloudkit-sync")]
    crate::cloud_subscription::watch(cx);
    themes::load(&settings::prefs().theme_id(), false, || cx.text_system().all_font_names());

    let mut store = SharedStore::open()?;
    #[cfg(feature = "mobile-qa")]
    if let Ok(title) = std::env::var("FEI_MOBILE_QA_READING_LIST")
        && !store.list().iter().any(|entry| entry.title == title) {
        if std::env::var_os("FEI_MOBILE_QA_RESET_TABLE_LAYOUT").is_some() {
            let mut prefs = crate::settings::prefs();
            prefs.table_keyboard_layout = false;
            prefs.table_content_size = 1;
            prefs.table_dock_center = None;
            prefs.table_dock_folded = false;
            crate::settings::save(&prefs)?;
        }
        let mut sample = crate::table::document::reading_list()?;
        if let Ok(field) = std::env::var("FEI_MOBILE_QA_TABLE_FIELD") {
            let t = &mut sample.tables[0];
            if let Some(id) = t.field_named(&field).map(|f| f.id) { t.views[0].opts.order = vec![t.fields[0].id, id]; }
        }
        if std::env::var_os("FEI_MOBILE_QA_GROUP_ATTACHMENT").is_some() {
            use crate::table::{Attachment, SortBy, Value};
            let t = &mut sample.tables[0];
            t.records.truncate(3);
            let file = t.field_named("附件").unwrap().id;
            let status = t.field_named("状态").unwrap().id;
            let path = crate::store::Store::assets_in(store.root()).join("touch-qa.txt");
            std::fs::create_dir_all(path.parent().unwrap())?;
            std::fs::write(&path, b"Touch attachment preview")?;
            if let Some(home) = std::env::var_os("HOME") {
                let documents = std::path::PathBuf::from(home).join("Documents");
                std::fs::create_dir_all(&documents)?;
                std::fs::write(documents.join("TouchImportQA.txt"), b"Imported from the system picker")?;
            }
            t.records[0].cells.insert(file, Value::Files(vec![Attachment {
                path: path.strip_prefix(store.root())?.to_string_lossy().into_owned(), name: "touch-qa.txt".into()
            }]));
            t.views[0].opts.order = vec![t.fields[0].id, file, status];
            t.views[0].opts.groups = vec![SortBy { field: status, desc: false }];
        }
        store.create_table_in(&title, &sample, None)?;
    }
    #[cfg(feature = "mobile-qa")]
    if let Ok(path) = std::env::var("FEI_MOBILE_QA_FIXTURES") {
        let path = std::path::Path::new(&path);
        let samples = path.join("samples");
        let assets = crate::store::Store::assets_in(store.root());
        std::fs::create_dir_all(&assets)?;
        const QA_ASSETS: &[&str] = &["image.png","canopy.jpg","two-pages.pdf","audio-15s.wav","video-15s.mp4","file.txt","riverside-supplies-v7.sqlite"];
        for &name in QA_ASSETS {
            let source = samples.join(name);
            if source.is_file() { std::fs::copy(source,assets.join(format!("qa45-{name}")))?; }
        }
        for entry in std::fs::read_dir(path)?.flatten() {
            let path = entry.path();
            if path.extension().and_then(|v| v.to_str()) == Some("excalidraw") {
                let Some(title) = path.file_stem().and_then(|v| v.to_str()) else { continue };
                if !store.list().iter().any(|e| e.title == title) {
                    let board = crate::whiteboard::Board::from_file(&std::fs::read_to_string(&path)?)?;
                    store.create_board_in(title,&board,None)?;
                }
                continue;
            }
            if path.extension().and_then(|v| v.to_str()) != Some("xml") { continue; }
            let mut xml = std::fs::read_to_string(path)?;
            for &name in QA_ASSETS {
                xml = xml.replace(&format!("@{name}@"),&crate::store::asset_source_in(store.root(),&assets.join(format!("qa45-{name}"))));
            }
            if xml.contains("@qa-linked-reading-list@") {
                let title = "QA reference source · Reading list";
                let source = match store.list().iter().cloned().find(|entry| entry.title == title) {
                    Some(entry) => entry.id,
                    None => store.create_table_in(title, &crate::table::document::reading_list()?, None)?,
                };
                xml = xml.replace("@qa-linked-reading-list@", &format!("{}{source}", crate::table::DOCUMENT_REF));
            }
            let doc = crate::docxml::parse(&xml)?;
            if !store.list().iter().any(|e| e.title == doc.title.text) { store.create_from(&doc)?; }
        }
    }
    #[cfg(feature="mobile-qa")]
    if std::env::var_os("FEI_MOBILE_QA_FIXTURES").is_some() {
        let mut target=None;
        for title in ["QA49 Linked target","QA49 Linked middle","QA49 Linked source"] {
            let existing=store.list().iter().cloned().find(|e|e.title==title);
            let id=if let Some(entry)=existing { entry.id } else {
                let body=target.as_ref().map(|id|format!("<cite type=\"doc\" doc-id=\"{id}\">Open next document</cite>")).unwrap_or_else(||"Synthetic target content.".into());
                store.create_from(&crate::docxml::parse(&format!("<title>{title}</title><p>{body}</p><p>Return to the previous document.</p>"))?)?
            };
            target=Some(id);
        }
    }
    // A QA launch can reopen a bundled fixture at its saved comment, using the normal Handoff renderer.
    #[cfg(feature = "mobile-qa")]
    let preview = std::env::var("FEI_QA_ANNOTATION_THREAD").ok().and_then(|s| uuid::Uuid::parse_str(&s).ok())
        .zip(std::env::var("FEI_QA_ANNOTATION_NOTE").ok())
        .filter(|_| std::env::var_os("FEI_MOBILE_QA_FIXTURES").is_some());
    #[cfg(feature = "cloudkit-sync")]
    let resuming = crate::ipad_session::resuming();
    #[cfg(not(feature = "cloudkit-sync"))]
    let resuming = false;
    if store.list().is_empty() && !has_cloud() && !resuming {
        let xml = "<title>随手记</title>\n<p>在这里记下今天的想法。</p>";
        store.create_from(&crate::docxml::parse(xml)?)?;
    }
    #[cfg(feature = "mobile-qa")]
    let preview_document = preview.as_ref().and_then(|(_,title)| store.list().iter().cloned().find(|entry| &entry.title == title)).map(|entry|entry.id);
    cx.set_global(store);
    #[cfg(feature = "cloudkit-sync")]
    crate::ipad_session::start(crate::ipad_session::base_path()?,cx)?;
    cx.open_window(WindowOptions::default(), move |window, cx| {
        cx.new(|cx| {
            #[cfg(feature = "mobile-qa")]
            let target = preview_document;
            #[cfg(not(feature = "mobile-qa"))]
            let target = None;
            let mut workspace = crate::app::Workspace::build_window_with_recent(false, target.clone(), None, false, window, cx);
            #[cfg(feature = "cloudkit-sync")]
            if target.is_none() && !crate::settings::prefs().start_folder { workspace.restore_library_location(window,cx); }
            workspace.search.update(cx, |field, _| { field.size = 17.; field.line_height = 24.; });
            #[cfg(feature = "mobile-qa")]
            if let Some((thread, title)) = preview
                && let Some(editor) = &workspace.editor
                && editor.read(cx).core.doc.title.text == title
                && editor.update(cx, |ed, cx| ed.restore_handoff_comments(crate::handoff::CommentView::Thread { thread, anchor: Some(0) }, cx)) {
                return workspace;
            }
            workspace
        })
    })?;
    #[cfg(feature = "cloudkit-sync")]
    crate::ipad_session::resume_when_ready(cx);
    #[cfg(feature = "cloudkit-sync")]
    crate::handoff::start(cx);
    Ok(())
}

/// The UIKit host calls this once, on the main thread, before attaching the view.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fei_ipad_start(library: *const c_char) -> bool {
    if library.is_null() { return false; }
    let path = unsafe { CStr::from_ptr(library) };
    let Ok(path) = path.to_str() else { return false; };
    let path = PathBuf::from(path);
    if !path.is_absolute() || !path.ends_with("FeiNotesEditorProbe") { return false; }
    #[cfg(feature = "cloudkit-sync")]
    let path = crate::ipad_session::startup_root(&path);
    if !has_cloud()
        && let Err(error) = std::fs::create_dir_all(&path).map_err(anyhow::Error::from)
            .and_then(|()| crate::store::Store::initialize_local_sqlite(&path)) {
        eprintln!("Fei Notes local library startup: {error:#}");
        return false;
    }
    if crate::store::Store::set_sqlite_session_root(path).is_err() { return false; }
    ffi::gpui_ios_set_embedded();
    if ffi::gpui_ios_initialize().is_null() { return false; }
    let _ = log::set_logger(&PROBE_LOG);
    log::set_max_level(log::LevelFilter::Info);
    let app = Application::with_platform(Rc::new(gpui_mobile::IosPlatform::new()))
        .with_assets(Assets)
        .run_embedded(|cx| {
            crate::cloud::init(cx);
            #[cfg(feature = "cloudkit-sync")]
            crate::cloud_sync::diagnostics::start_cleanup(cx);
            if let Err(error) = open_editor(cx) { eprintln!("Fei Notes editor startup: {error:#}"); }
        });
    APPLICATION.with(|slot| *slot.borrow_mut() = Some(app));
    ffi::gpui_ios_did_finish_launching(std::ptr::null_mut());
    !ffi::gpui_ios_get_window().is_null()
}


/// The host calls this on a worker thread, before creating the GPUI app.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fei_ipad_prepare_cloud(_library: *const c_char, _channel: *const c_char) -> bool {
    #[cfg(feature = "cloudkit-sync")]
    {
        if _library.is_null() || _channel.is_null() { return false; }
        let path = unsafe { CStr::from_ptr(_library) }.to_str().map(PathBuf::from);
        let channel = unsafe { CStr::from_ptr(_channel) }.to_str().ok().and_then(|value| uuid::Uuid::parse_str(value).ok());
        let (Ok(path), Some(channel)) = (path, channel) else { return false; };
        if !path.is_absolute() || !path.ends_with("FeiNotesEditorProbe") { return false; }
        match crate::ipad_session::prepare_start(path,channel) {
            Ok(cached) => return cached,
            Err(error) => eprintln!("Fei Notes CloudKit startup: {error:#}"),
        }
    }
    false
}

#[unsafe(no_mangle)]
pub extern "C" fn fei_ipad_flush() {
    APPLICATION.with(|slot| {
        if let Some(app) = slot.borrow().as_ref() {
            let mut canceled_composition = false;
            app.update(|cx| {
                for window in cx.windows().into_iter().filter_map(|window| window.downcast::<crate::app::Workspace>()) {
                    let _ = window.update(cx, |workspace, _, cx| {
                        if let Some(editor) = &workspace.editor {
                            canceled_composition |= editor.update(cx, |editor, cx| editor.cancel_background_composition(cx));
                        }
                        workspace.flush(cx)
                    });
                }
            });
            if canceled_composition {
                ffi::gpui_ios_hide_keyboard(ffi::gpui_ios_get_window());
            }
        }
    });
}

/// Close the embedded app on the main thread before thread-local GPU teardown.
#[unsafe(no_mangle)]
pub extern "C" fn fei_ipad_shutdown() {
    fei_ipad_flush();
    let app = APPLICATION.with(|slot| slot.borrow_mut().take());
    if let Some(app) = app {
        #[cfg(feature = "cloudkit-sync")]
        app.update(|cx| {
            crate::handoff::stop(cx);
            crate::cloud_sync::stop(cx);
        });
        drop(app);
    }
}


struct ProbeLog;
static PROBE_LOG: ProbeLog = ProbeLog;
impl log::Log for ProbeLog {
    fn enabled(&self, record: &log::Metadata<'_>) -> bool { record.level() <= log::Level::Info }
    fn log(&self, record: &log::Record<'_>) {
        if self.enabled(record.metadata()) {
            eprintln!("{} {}: {}", record.level(), record.target(), record.args());
        }
    }
    fn flush(&self) {}
}

#[derive(serde::Serialize)]
struct NavigationRoute { key: String, title: String }

#[derive(serde::Serialize)]
struct NavigationItem {
    id: String, title: String, parent: Option<String>, folder: bool, board: bool, pinned: bool, starred: bool, trashed: bool, shared: bool, owned: bool,
    offline_recovery: bool, personal: bool, inherited_share: bool, share_end: Option<&'static str>,
    menu_root: Option<String>, menu_writable: bool, menu_shareable: bool, menu_copyable: bool,
}

#[derive(serde::Serialize)]
struct NativeConfirmation { versions: Option<Vec<NativeCloudVersion>>, selected_version: Option<i64>, serial: u64, title: String, message: String, action: &'static str, danger: bool, choice: Option<&'static str>, choice_on: bool, save_failed: bool, enable_cloud: bool, above_document_sheet: bool }

#[derive(serde::Serialize)]
struct NativeCloudVersion { sequence:i64, time:String, preview:String }

#[derive(serde::Serialize)]
struct NativeListing { favorite_count:usize, shared_origin:usize, kind:&'static str, can_select:bool, can_sort:bool, can_reorder:bool, shared_create:bool, sort_rule:String, folders_first:Option<bool>, shared_count:usize, selection:Option<serde_json::Value>, interface_size:String, notice:Option<String>, notice_kind:Option<&'static str>, scope:String, query:String, tab:usize, tabs:bool, shared_available:bool, header_detail:Option<String>, empty:String, rows:Vec<NativeListingRow> }
#[derive(serde::Serialize)]
struct NativeListingRow { id:String, title:String, summary:String, folder:bool, pinned:bool, reorderable:bool, shared_badge:bool, shared_folder:bool, clipper_destination:bool, unread_update:bool }
pub(crate) fn editor_scope(workspace:&crate::app::Workspace) -> String { format!("{:?}|{:?}",workspace.store.root(),workspace.current) }
fn listing_scope(workspace:&crate::app::Workspace) -> String { format!("{:?}|{:?}|{:?}",workspace.store.root(),workspace.view,(&workspace.folder_current,workspace.home.tab,&workspace.sharing.collection)) }

#[derive(serde::Serialize)]
struct NativeNotice { kind: &'static str, message: String }

#[derive(serde::Serialize)]
struct NativeHandoffNotice { message: &'static str, retry: Option<&'static str> }

#[derive(serde::Serialize)]
struct NavigationState {
    #[cfg(feature = "mobile-qa")]
    qa:Option<serde_json::Value>,
    database:Option<serde_json::Value>,
    browser:Option<serde_json::Value>,
    settings:Option<serde_json::Value>,
    restore_shared_sync:bool,
    shared_sync:Option<settings::sync_status::Status>,
    local_history:Option<crate::history::mobile::NativeHistory>,
    sharing_title:Option<&'static str>,
    sharing_toast:Option<crate::sharing::mobile::SharingToast>,
    editor_notice:Option<NativeNotice>,
    handoff_notice:Option<NativeHandoffNotice>,
    folder_access:bool,
    document_needs_attention: bool,
    conflict_review: bool,
    shared_opening:Option<crate::sharing::mobile::NativeSharedOpening>,
    slash_available:bool,
    slash_open:bool,
    can_undo:bool,
    slash_row:Option<serde_json::Value>,
    comments_available:bool,
    comments_unread:bool,
    inline_format:Option<serde_json::Value>,
    composing_text:bool,
    editor_scope:String, reading:bool, write_allowed:bool, find_active:bool, embedded_table_source:Option<String>, embedded_table_open:bool, board_open:bool, standalone_board_open:bool,
    listing:Option<NativeListing>,
    information:Option<crate::docinfo::NativeInformation>,
    can_reorder:bool,
    reorder:Option<crate::mobile_reorder::ReorderRequest>,
    cloud_history: bool,
    routes: Vec<NavigationRoute>,
    kind: String,
    title: String,
    current: Option<String>,
    busy: bool,
    cloud_active: bool,
    cloud_start_pending: bool,
    shared_session: bool,
    document_shared: bool,
    editing_collaborators: Vec<String>,
    author_highlights: Option<bool>,
    document_theme: Option<&'static str>,
    document_theme_choices: Vec<(&'static str, String)>,
    comment_markers: Option<bool>,
    can_create: bool,
    can_edit: bool,
    table_active: bool,
    image_target: Option<String>,
    image_croppable: bool,
    existing_link: bool,
    context_object: Option<String>,
    enclosing_container: Option<String>,
    callout_emoji: Option<String>,
    callout_emoji_picker_open: bool,
    object_shortcut_state: Option<serde_json::Value>,
    block_actions: bool,
    block_selected: bool,
    block_range: Option<editor::block_mobile::MobileBlockRange>,
    has_code: bool,
    confirmation: Option<NativeConfirmation>,
    appearance: String,
    creation_ack: u64,
    theme: serde_json::Value,
    items: Vec<NavigationItem>,
    labels: std::collections::BTreeMap<&'static str, &'static str>,
}

#[derive(Default)]
struct PublishedNavigation { revision: u64, payload: Vec<u8>, confirmation: Option<(String,u64)>, creation_ack:u64 }
thread_local! { static NAVIGATION: RefCell<PublishedNavigation> = RefCell::new(PublishedNavigation::default()); }

fn confirmation_key(workspace: &crate::app::Workspace, cx: &App) -> Option<String> {
    workspace.confirm.as_ref().map(|confirm| {
        let trash = matches!(confirm,crate::app::Confirm::EmptyTrash(_)).then(||workspace.trash.iter().map(|entry|&entry.id).collect::<Vec<_>>());
        format!("{:?}|{:?}|{:?}|{:?}|{:?}",crate::store::Store::root_dir(),workspace.current,confirm,workspace.confirmation_text(cx),trash)
    })
}

fn confirmation_matches(workspace: &crate::app::Workspace, serial: Option<u64>, cx: &App) -> bool {
    let Some(key) = confirmation_key(workspace,cx) else { return false };
    NAVIGATION.with(|published|published.borrow().confirmation.as_ref().is_some_and(|(current,expected)|current == &key && serial == Some(*expected)))
}

#[derive(serde::Serialize)]
struct NavigationEnvelope<'a> { revision: u64, #[serde(flatten)] state: &'a NavigationState }

unsafe extern "C" {
    pub(crate) fn fei_ios_compact_catalogue() -> bool;
    pub(crate) fn fei_ios_is_phone() -> bool;
    pub(crate) fn fei_ios_supports_workspace_browser() -> bool;
}

unsafe extern "C" { fn fei_ios_navigation_changed(json: *const c_char); }

pub(crate) fn mobile_accent() -> gpui::Hsla {
    crate::design::color::interface_accent().unwrap_or_else(|| crate::themes::interface().token("primary_500"))
}

pub(crate) fn mobile_sharing_accent() -> gpui::Hsla { mobile_accent() }

fn native_theme(choice: Option<crate::model::DocumentTheme>) -> serde_json::Value {
    let document = crate::themes::document_style(choice).unwrap_or_else(crate::themes::active);
    let style = crate::themes::interface_chrome();
    let rgba = |color:gpui::Hsla| { let c = color.to_rgb(); [c.r,c.g,c.b,c.a] };
    let optional = |key:&str| style.color(key).map(rgba);
    let (warning, warning_ink) = settings::sync_status::marker_colors();
    let accent = mobile_accent();
    serde_json::json!({
        "sync_warning": rgba(warning), "sync_warning_ink": rgba(warning_ink),
        "id":choice.map_or_else(|| crate::settings::prefs().theme_id(), |theme| theme.id().to_owned()),
        "interface_style":crate::settings::prefs().interface_style().id(),
        "accent":rgba(accent),
        "sharing_accent":rgba(mobile_sharing_accent()),
        "paper":rgba(document.color("page.bg").unwrap_or_else(||document.token("bg_body"))),
        "workspace_list":rgba(style.token("bg_overlay")),
        "folder":rgba(accent),
        "chrome":optional("mobile.chrome.bg"),"list":optional("mobile.list.bg"),
        "text":optional("mobile.list.text"),"row":optional("mobile.row.bg"),
        "selected":rgba(accent),"selected_text":rgba(gpui::white())
    })
}

pub(crate) fn publish_navigation(workspace: &crate::app::Workspace, cx: &App) {
    publish_navigation_state(workspace, cx, false);
}

fn publish_navigation_state(workspace: &crate::app::Workspace, cx: &App, force: bool) {
    use crate::{app::View, settings::{tr, display_title}};
    // The outgoing workspace may still receive a queued notification while switching libraries.
    if !cx.has_global::<crate::shared_store::SharedStore>() { return; }
    let title = workspace.current.as_ref().and_then(|id| workspace.entries.iter().find(|entry| &entry.id == id))
        .map(|entry| display_title(&entry.title)).unwrap_or_else(|| tr("文档", "Document").into());
    let shared_opening = workspace.mobile_shared_opening(cx);
    let opening = workspace.sharing.opening.as_ref().filter(|_| shared_opening.is_some());
    let title = opening.map_or(title, |pending| display_title(&pending.title));
    let mut routes = vec![NavigationRoute { key: "notes".into(), title: tr("文档库","Library").into() }];
    if workspace.home.tab != crate::home::HomeTab::Recent {
        let key = if workspace.home.tab == crate::home::HomeTab::Starred { "favorites" } else { "shared-library" };
        routes.push(NavigationRoute { key: key.into(), title: workspace.home.tab.library_title().into() });
    }
    let trash_origin=workspace.mobile_navigation.trash.as_ref().filter(|point|point.root==workspace.store.root());
    let in_settings=workspace.view==View::Settings || workspace.view==View::Trash && trash_origin.is_some_and(|point|point.view==View::Settings);
    let previous = if in_settings { workspace.mobile_settings_return } else if workspace.view==View::Trash { trash_origin.map_or(View::Home,|point|point.view) } else { workspace.view };
    let mut ancestors = Vec::new();
    let personal_browser = workspace.mobile_personal_browser(cx);
    let personal_entries = (personal_browser && workspace.folder_current.is_some()).then(||workspace.personal_navigation_entries(cx));
    let browser_entries = personal_entries.as_deref().unwrap_or(&workspace.entries);
    let mut folder = workspace.folder_current.clone();
    if (!workspace.is_shared() || personal_browser) && workspace.home.tab==crate::home::HomeTab::Shared { for (id,title) in workspace.mobile_collection_path(cx) { routes.push(NavigationRoute {key:format!("folder:{id}"),title}); } }
    while let Some(id) = folder {
        if ancestors.iter().any(|(seen, _): &(String, String)| seen == &id) { break; }
        let Some(entry) = browser_entries.iter().find(|entry| entry.id == id) else { break };
        let favorite_root=workspace.mobile_navigation.favorite_folder.as_deref()==Some(id.as_str());
        ancestors.push((id, display_title(&entry.title)));
        if favorite_root {
            if workspace.home.tab == crate::home::HomeTab::Recent {
                routes.push(NavigationRoute { key:"favorites".into(),title:crate::home::HomeTab::Starred.library_title().into() });
            }
            break;
        }
        folder = entry.meta.parent.clone();
    }
    if matches!(previous, View::Doc | View::Folder) {
        for (id, title) in ancestors.into_iter().rev() {
            routes.push(NavigationRoute { key: format!("folder:{id}"), title });
        }
    }
    for point in &workspace.mobile_navigation.links {
        if point.root==workspace.store.root() && let Some(entry)=point.current.as_ref().and_then(|id|workspace.entries.iter().find(|e|&e.id==id)) {
            routes.push(NavigationRoute { key:point.key.clone(),title:display_title(&entry.title) });
        }
    }
    if let Some(pending) = opening {
        routes.push(NavigationRoute { key: format!("note:{}",pending.target), title: title.clone() });
    } else if previous == View::Doc && workspace.current.is_some() {
        routes.push(NavigationRoute { key: workspace.mobile_document_key(), title: title.clone() });
    } else if previous == View::Doc && workspace.draft.is_some() {
        routes.push(NavigationRoute { key: "note:draft".into(), title: title.clone() });
    }
    let shared_folder = crate::cloud_sync::shared::scope(&workspace.store,cx).is_some_and(|scope|scope.folder);
    let folder_access = tr("文件夹共享权限","Folder sharing access");
    let document_access = tr("文档共享权限","Document sharing access");
    let sharing_title = workspace.mobile_sharing_title(cx);
    let body_view = if sharing_title.is_some() { previous } else { workspace.view };
    if in_settings && sharing_title.is_none() {
        use settings::Page;
        let page = workspace.settings_page;
        if !page.shared_sync_scope() && !workspace.cloud_settings_from_share && (workspace.mobile_settings_root || page != Page::Shared) {
            routes.push(NavigationRoute { key: "settings".into(), title: tr("设置", "Settings").into() });
        }
        if !workspace.mobile_settings_root {
            if let Some(parent) = page.sync_issues_parent().or(workspace.mobile_settings_parent) {
                routes.push(NavigationRoute { key:format!("settings:{parent:?}"),title:parent.title().into() });
            }
            routes.push(NavigationRoute { key:format!("settings:{page:?}"),title:page.title().into() });
        }
    }
    if workspace.view == View::Trash {
        routes.push(NavigationRoute { key: "trash".into(), title: tr("回收站", "Trash").into() });
    }
    let kind = match body_view { _ if opening.is_some() => "shared-opening", View::Doc => "note", View::Settings => "settings", View::Folder => "folder", View::Trash => "trash", View::Home | View::Default | View::Shared => "notes" };
    let local_history = workspace.native_history(cx);
    let kind = if local_history.as_ref().is_some_and(|history| history.previewing) { "history-preview" } else { kind };
    let title = if let Some(history) = local_history.as_ref().filter(|history| history.previewing) {
        let label = history.versions.iter().find(|v|Some(&v.name) == history.selected.as_ref()).map(|v|v.title.clone()).unwrap_or_else(||tr("预览版本","Preview version").into());
        routes.push(NavigationRoute { key:format!("history-preview:{}",history.token),title:label.clone() });
        label
    } else { title };
    let mut labels: std::collections::BTreeMap<_, _> = [
        ("folders",tr("文件夹","Folders")),("select-note",tr("选择一篇文档","Select a document")),("show-browser",tr("显示文档列表","Show documents")),("focus-note",tr("专注正文","Focus on document")),("hide-browser",tr("隐藏文档列表","Hide documents")),
        ("sidebar-open",tr("已展开","Expanded")),("sidebar-closed",tr("已收起","Collapsed")),
        ("history",tr("版本历史","Version history")),("history-save",tr("保存当前版本","Save current version")),("history-named",tr("仅看命名版本","Named versions only")),("history-marks",tr("显示改动","Show changes")),("history-return",tr("返回版本列表","Back to version list")),("history-restore",tr("恢复此版本","Restore this version")),("history-copy",tr("另存为新文档","Save as a new document")),("history-name",tr("命名版本","Name version")),("history-delete",tr("删除此版本","Delete version")),("history-filter",tr("筛选版本","Filter versions")),("history-restore-confirm",tr("恢复此版本并替换当前正文？","Restore this version and replace the current document?")),("history-delete-confirm",tr("删除这个本机历史版本？","Delete this local version?")),
        ("document-theme",tr("文档主题","Document theme")),
        ("author-highlights",tr("显示作者","Show Authors")),
        ("show-comment-markers",tr("显示批注","Show annotations")),("hide-comment-markers",tr("隐藏批注","Hide annotations")),
        ("hide-author-highlights",tr("隐藏作者","Hide Authors")),
        ("doc-info",tr("文档信息","Document information")),("reorder",tr("调整顺序","Reorder")),("cloud-versions",tr("iCloud 历史版本","iCloud Version History")),("sharing",tr("共享文档","Shared documents")),("share-note",if shared_folder { folder_access } else if workspace.is_shared() { document_access } else { tr("共享","Share") }),
        ("share-object",tr("共享","Share")),("share-document",tr("共享文档","Share document")),("share-board",tr("共享画板","Share board")),("switch-to-grid",tr("切换为宫格视图","View as Gallery")),("switch-to-list",tr("切换为列表视图","View as List")),("new-and-share",tr("新建并共享","Create and share")),("new-shared-document",crate::sharing::new_shared_title(NewSharedItem::Document)),("new-shared-board",crate::sharing::new_shared_title(NewSharedItem::Board)),("new-shared-folder",crate::sharing::new_shared_title(NewSharedItem::Folder)),("folders-first",tr("文件夹优先","Folders first")),("new-in-my-documents",tr("新建到我的文档","New in My Documents")),("export-document",crate::docmenu::export_title(false)),("export-board",crate::docmenu::export_title(true)),("stop-sharing",tr("停止共享","Stop sharing")),("shared-folder-access",folder_access),("shared-document-access",document_access),("shared-sync-status",tr("同步状态","Sync status")),("sync-diagnostics",crate::cloud_sync::diagnostics_ui::action_title()),("editing-collaborators",tr("正在编辑","Editing")),
        ("sync-needs-attention",tr("同步需要处理","Sync needs attention")),
        ("sync-retry",tr("立即同步","Sync now")),("sync-settings",tr("前往 iCloud 设置","Open iCloud Settings")),
        ("already-shared",tr("已共享","Shared")),("online-collaborators",tr("在线协作者","Online collaborators")),
        ("online-context",tr("当前文档 · %d 人","This document · %d online")),("online-status",tr("在线","Online")),
        ("close-share-overview",tr("关闭","Close")),
        ("no-online-collaborators",tr("当前没有其他协作者在线","No other collaborators are online")),
        ("share-access-action",if workspace.sharing_access(cx) == Some(crate::cloud_sync::shared::Access::Owner) { tr("成员与权限","Members and access") } else { tr("查看共享权限","View sharing access") }),
        ("members-and-access",tr("成员与权限","Members and access")),("view-share-access",tr("查看共享权限","View sharing access")),
        ("unread-update",tr("有未读更新","Unread updates")),
        ("slash",tr("斜杠菜单","Slash menu")),("edit-note",tr("编辑文档","Edit document")),("keyboard",tr("显示键盘","Show keyboard")),("hide-keyboard",tr("收起键盘","Hide keyboard")),("not-editable",tr("此共享文档当前不可编辑","This shared document is not editable")),("opening",tr("正在打开文档库…","Opening library…")),("search",tr("搜索文档","Search documents")),("shared-scope",tr("共享","Shared")),("sources-all",tr("全部","All")),("sources-mine",tr("我发起的","Shared by me")),("sources-received",tr("我收到的","Shared with me")),("grid-view",tr("宫格","Grid")),("list-view",tr("列表","List")),("library",tr("文档库","Library")),("library-root",crate::home::personal_library_title()),("browse-library",tr("文档库","Library")),("all-notes",tr("我的文档","My documents")),("favorites",tr("收藏","Favorites")),("back",tr("返回","Back")),("done",tr("完成","Done")),("settings",tr("设置","Settings")),("close-settings",tr("关闭设置","Close settings")),
        ("note-count",tr("%d 篇文档","%d documents")),("item-count",tr("%d 个项目","%d items")),("result-count",tr("%d 个结果","%d results")),
        ("new",tr("新建文档","New document")),("new-folder",tr("新建文件夹","New folder")),("new-in-folder",tr("新建","New")),("share-folder",tr("共享文件夹","Share folder")),("already-shared-folder",tr("已共享文件夹","Shared folder")),
        ("more",tr("更多","More")),("note-more",tr("文档更多操作","Document actions")),("folder-more",tr("文件夹更多操作","Folder actions")),("end-typing",tr("结束输入","End typing")),("cancel",tr("取消","Cancel")),("rename",tr("重命名","Rename")),
        ("objects",tr("内容设置","Content settings")),("find",tr("文档内查找","Find in document")),("comments",tr("批注","Comments")),("export",crate::docmenu::export_format_label(true)),
        ("pdf",crate::docmenu::export_format_label(false)),
        ("delete",tr("删除文档","Delete document")),("delete-child-folder",tr("删除子文件夹","Delete subfolder")),("delete-folder",tr("删除文件夹","Delete folder")),("delete-shared-folder",tr("删除共享文件夹","Delete shared folder")),("import",tr("导入文档","Import documents")),
        ("new-database",tr("新建数据表","New database")),("new-document",tr("新建文档","New document")),("new-board",tr("新建画板","New board")),("new-markdown",tr("新建 Markdown","New Markdown")),("batch",tr("选择文档","Select documents")),("sort",tr("排序规则","Sort by")),("manual",tr("手动排序","Manual order")),
        ("visited",tr("最近访问时间","Recently opened")),("modified",tr("最近修改时间","Recently modified")),
        ("created",tr("创建时间（最新优先）","Recently created")),("title",tr("标题（升序）","Title ascending")),
        ("save",tr("保存","Save")),("format",tr("编辑和格式","Editing and formatting")),
        ("options",tr("文档选项","Document options")),("move",tr("移动到","Move to")),("organize-shared-entry",tr("整理到个人分类","Organize in personal folder")),("copy-shared-to-personal",tr("复制到我的文档","Copy to My Documents")),
        ("library",tr("文档库","Library")),("library-local",tr("本机文档库","Local library")),
        ("library-cloud",tr("iCloud 文档库","iCloud library")),("library-copy",tr("复制本机文档并开启 iCloud","Copy local documents and enable iCloud")),
        ("root",tr("我的文档","My documents")),("select-all",tr("全选","Select all")),("deselect-all",tr("取消全选","Deselect all")),("selected-count",tr("已选择 %d 项","%d selected")),("shared-count",tr("%d 篇共享文档","%d shared documents")),("pinned",tr("置顶","Pinned")),("pin",tr("置顶","Pin")),("unpin",tr("取消置顶","Unpin")),
        ("star",tr("收藏","Favorite")),("unstar",tr("取消收藏","Remove favorite")),
        ("duplicate",tr("创建副本","Duplicate")),("text-only",tr("仅文本","Text only")),
        ("all-content",tr("包含图片和附件","Include images and attachments")),
        ("trash",tr("回收站","Trash")),("backup",tr("导出整库文件","Export Library File")),
        ("restore-backup",tr("从备份恢复","Restore from backup")),
        ("database-add",tr("添加记录","Add record")),("reading",tr("阅读模式","Reading mode")),("editing",tr("编辑模式","Editing mode")),
        ("bold",tr("粗体","Bold")),("italic",tr("斜体","Italic")),("underline",tr("下划线","Underline")),
        ("strike",tr("删除线","Strikethrough")),("inline-code",tr("行内代码","Inline code")),
        ("text",tr("正文","Text")),("heading1",tr("一级标题","Heading 1")),("heading2",tr("二级标题","Heading 2")),
        ("heading3",tr("三级标题","Heading 3")),("bullet",tr("无序列表","Bullet list")),
        ("ordered",tr("有序列表","Numbered list")),("todo",tr("待办列表","Checklist")),
        ("code-tools",tr("代码块工具","Code tools")),
        ("code",tr("代码块","Code block")),("quote",tr("引用","Quote")),
        ("divider",tr("分隔线","Divider")),("table",tr("表格","Table")),
        ("table-controls",tr("表格操作","Table controls")),
        ("outline",tr("文档目录","Outline")),
        ("insert",tr("插入内容","Insert content")),
        ("attachments",tr("图片和附件","Images and attachments")),
        ("remove-personal-folder",tr("移除分类并保留文档","Remove folder, keep items")),("accept-invitation",tr("接受邀请","Accept invitation")),("delete-shared",tr("删除共享文档","Delete shared document")),("leave-shared",tr("离开共享","Leave share")),
        ("undo",tr("撤销","Undo")),("redo",tr("重做","Redo")),
        ("format-text",tr("文字样式","Text style")),("format-block",tr("段落类型","Block type")),("format-more",tr("完整格式","All formatting")),("block-actions",tr("块操作","Block actions")),
        ("append-row",tr("在下方插入行","Insert row below")),("append-column",tr("在右侧插入列","Insert column right")),
        ("objects-index",tr("文内索引","Document index")),("edit-board",tr("编辑画板","Edit board")),("code-language",tr("选择代码语言","Choose code language")),("show-source",tr("显示源码","Show source")),("show-diagram",tr("显示图表","Show diagram")),("copy-code",tr("复制代码","Copy code")),("wrap-code",tr("自动换行","Wrap lines")),("fold-code",tr("折叠代码","Fold code")),("expand-code",tr("展开代码","Expand code")),("export-file",tr("导出附件","Export attachment")),("open-preview",tr("打开附件预览","Open attachment preview")),
        ("open-linked-page",tr("打开链接","Open link")),("timer-minutes",tr("%d 分钟","%d min")),("edit-link",tr("编辑链接文字与地址","Edit link text and URL")),
        ("photo",tr("照片","Photos")),("attachment",tr("附件","Attachment")),("image-adjust",tr("调整图片","Adjust image")),("image-crop",tr("裁剪","Crop")),("select-current-block",tr("选择整块","Select block")),("object-tools",tr("对象设置","Object settings")),
        ("select-blocks",tr("选择整块","Select blocks")),
        ("block-first",tr("点选第一个块","Tap the first block")),
        ("block-last",tr("点选最后一个块","Tap the last block")),
        ("block-count",tr("已选择 %d 个块","%d blocks selected")),
        ("block-move-up",tr("上移选中块","Move selected blocks up")),
        ("block-move-down",tr("下移选中块","Move selected blocks down")),
        ("restore",tr("恢复","Restore")),("purge",tr("彻底删除","Delete permanently")),
        ("restore-folder",tr("恢复文件夹","Restore folder")),("purge-folder",tr("彻底删除文件夹","Delete folder permanently")),
        ("trash-document-kind",tr("文档","Document")),("trash-folder-kind",tr("文件夹","Folder")),
        ("keep-recovery",tr("另存为新文档","Save as New Document")),("discard-recovery",tr("移除恢复项","Remove Recovery Item")),
        ("empty-trash",tr("清空","Empty")),
    ].into_iter().collect();
    if workspace.object_link_available(cx) { labels.insert("copy-object-link",tr("复制链接","Copy Link")); }
    let mut navigation_entries = workspace.personal_navigation_entries(cx);
    let personal_ids: std::collections::HashSet<_> = navigation_entries.iter().map(|entry| entry.id.clone()).collect();
    let personal_by_id: std::collections::HashMap<_,_> = navigation_entries.iter().map(|entry| (entry.id.clone(),entry.meta.parent.clone())).collect();
    let mut restricted_folders = std::collections::HashSet::new();
    for entry in navigation_entries.iter().filter(|entry| entry.meta.share_root.is_some() || entry.meta.database || entry.meta.kind == crate::store::DocKind::Table) {
        let mut parent=entry.meta.parent.as_ref();
        while let Some(id)=parent {
            if !restricted_folders.insert(id.clone()) { break; }
            parent=personal_by_id.get(id).and_then(Option::as_ref);
        }
    }
    let projected=workspace.shared_sidebar_entries(cx);
    let projected_roots: std::collections::HashMap<_,_> = projected.iter()
        .filter_map(|entry| entry.meta.share_root.as_ref().map(|root|(entry.id.as_str(),root.as_str()))).collect();
    let active=workspace.current_room(cx);
    let active_ids: std::collections::HashSet<_> = workspace.entries.iter().map(|entry|entry.id.as_str()).collect();
    let mut menu_permissions=std::collections::HashMap::new();

    if workspace.home.tab == crate::home::HomeTab::Starred { navigation_entries.extend(workspace.favorite_entries(cx)); }
    navigation_entries.extend(workspace.shared_entries(cx));
    navigation_entries.extend(workspace.mobile_collection_entries(cx));
    // The native destination picker needs shared folders even when the editor still hosts a different library.
    navigation_entries.extend(projected.iter().filter(|entry| entry.meta.folder.is_some() && entry.meta.share_root.is_some()).cloned());
    if workspace.is_shared() { for entry in &workspace.entries { if !navigation_entries.iter().any(|e|e.id==entry.id) { navigation_entries.push(entry.clone()); } } }
    let mut nav_ids = std::collections::HashSet::new();
    let mut items: Vec<_> = navigation_entries.iter().filter(|entry| nav_ids.insert(&entry.id)).map(|entry| {
        let room=workspace.shared_list_room(&entry.id,cx);
        let owned=room.as_ref().is_some_and(|room|room.scope.owner.is_none());
        let share_end=room.as_ref().map(|room|if workspace.stopping_original(room,cx) { "stop-sharing" } else if !owned { "leave-shared" } else if room.scope.folder { "delete-shared-folder" } else { "delete-shared" });
        let marks = workspace.shared_child_marks(&entry.id,cx);
        let active_room=active.as_ref().filter(|room| (room.scope.folder || room.scope.note == entry.id) && active_ids.contains(entry.id.as_str()));
        let root=entry.meta.share_root.as_deref().or_else(||projected_roots.get(entry.id.as_str()).copied());
        let parent_room=root.filter(|root| *root != entry.id).and_then(|root|workspace.shared_list_room(root,cx));
        let menu_room=room.as_ref().or(active_room).or(parent_room.as_ref());
        let inherited_share = menu_room.is_some_and(|room| room.scope.note != entry.id)
            || entry.meta.share_root.as_deref().is_some_and(|root| root != entry.id);
        let menu_writable=menu_room.is_some_and(|room|*menu_permissions.entry(room.scope.note.clone()).or_insert_with(||
            workspace.mobile_menu_room_writable(room,cx)));
        let pending_original=menu_room.is_none() && entry.meta.share_root.as_deref()==Some(entry.id.as_str())
            && personal_ids.contains(&entry.id) && crate::cloud_sync::shared::original::awaiting_publication(
                &crate::store::Store::root_dir(), &crate::cloud_sync::shared::Room {
                    scope: crate::cloud_sync::shared::Scope { note: entry.id.clone(), owner: None, folder: entry.meta.folder.is_some() },
                    title: entry.title.clone(),
                });
        let ordinary=menu_room.is_none() && entry.meta.share_root.is_none() && !entry.meta.local()
            && entry.meta.kind != crate::store::DocKind::Table && !restricted_folders.contains(&entry.id);
        NavigationItem {
            id: entry.id.clone(), title: display_title(&entry.title), parent: entry.meta.parent.clone(),
            folder: entry.meta.folder.is_some(), board: entry.meta.kind == crate::store::DocKind::Board, pinned: marks.map_or(entry.meta.pinned, |(pin,_)| pin), starred: marks.map_or(entry.meta.starred, |(_,star)| star) > 0, trashed: false,
            shared:room.is_some() && (workspace.home.tab==crate::home::HomeTab::Shared || !personal_ids.contains(&entry.id)), owned, offline_recovery: false, personal: personal_ids.contains(&entry.id), inherited_share, share_end,
            menu_root: menu_room.map(|room|room.scope.note.clone()), menu_writable,
            menu_shareable: (ordinary || pending_original) && !crate::cloud_restore::local_only(), menu_copyable: ordinary,
        }
    }).collect();
    #[cfg(feature = "cloudkit-sync")]
    let recoveries = if workspace.view == View::Trash && !workspace.is_shared() {
        crate::cloud_sync::offline_recoveries(workspace.store.root(), cx).unwrap_or_default()
    } else { vec![] };
    #[cfg(not(feature = "cloudkit-sync"))]
    let recoveries: Vec<(String, String)> = vec![];
    if workspace.view == View::Trash {
        items.extend(workspace.trash.iter().map(|entry| NavigationItem {
            id: entry.id.clone(), title: display_title(&entry.title), parent: entry.parent.clone(),
            folder: entry.folder, board: false, pinned: false, starred: false, trashed: true, shared:false, owned:false, offline_recovery: false, personal: true, inherited_share: false, share_end: None, menu_root: None, menu_writable: false, menu_shareable: false, menu_copyable: false,
        }));
        items.extend(recoveries.iter().map(|(id, title)| NavigationItem {
            id: id.clone(), title: display_title(title), parent: None, folder: false, board: false, pinned: false, starred: false,
            trashed: false, shared: false, owned: false, offline_recovery: true, personal: true, inherited_share: false, share_end: None, menu_root: None, menu_writable: false, menu_shareable: false, menu_copyable: false,
        }));
    }
    let confirmation = workspace.confirmation_text(cx).map(|(title,message,action,danger)| {
        use crate::app::Confirm;
        let (choice,choice_on) = match &workspace.confirm {
            Some(Confirm::Refs { show:false,no_ask,.. })=>(Some(tr("不再提示","Don’t ask again")),*no_ask),
            #[cfg(feature = "cloudkit-sync")]
            Some(Confirm::SwitchCloudLibrary { cloud:true,copy_local })=>(Some(tr("同时复制本机文档到 iCloud","Also copy local documents to iCloud")),*copy_local),
            _=>(None,false),
        };
        let (versions,selected_version) = match &workspace.confirm {
            #[cfg(feature = "cloudkit-sync")]
            Some(Confirm::CloudVersions { versions,selected,.. })=>(Some(versions.iter().map(|(sequence,time,preview)|NativeCloudVersion { sequence:*sequence,time:time.clone(),preview:preview.clone() }).collect()),*selected),
            _=>(None,None),
        };
        NativeConfirmation { versions,selected_version,serial:0,title,message,action,danger,choice,choice_on,save_failed:matches!(workspace.confirm,Some(Confirm::SaveFailed)), enable_cloud:matches!(workspace.confirm,Some(Confirm::SwitchCloudLibrary { cloud:true,.. })), above_document_sheet:matches!(workspace.confirm,Some(Confirm::EndSharing { .. })) }
    });
    let query = workspace.query(cx);
    let listing = (opening.is_none() && (matches!(body_view,View::Home | View::Folder) && unsafe { fei_ios_is_phone() } || body_view==View::Trash) && (!workspace.is_shared() || crate::cloud_sync::shared::scope(&workspace.store,cx).is_some_and(|scope|scope.folder))).then(||NativeListing { favorite_count:workspace.favorite_entries(cx).len(),shared_origin:workspace.home.shared_origin,
        kind:if body_view==View::Trash { "trash" } else if !workspace.is_shared() && workspace.home.tab==crate::home::HomeTab::Shared { "shared" } else { "notes" },can_select:workspace.mobile_can_select(cx),can_sort:workspace.mobile_can_sort(cx),can_reorder:workspace.mobile_can_reorder(cx),
        shared_create:body_view == View::Home && !workspace.is_shared() && workspace.home.shared() && workspace.sharing.collection.is_none() && query.is_empty() && !crate::cloud_restore::local_only(),
        sort_rule:workspace.mobile_sort_key(cx),folders_first:workspace.mobile_folders_first(cx),shared_count:workspace.shared_entries(cx).len(),selection:workspace.mobile_batch_state(cx),
        notice_kind:workspace.mobile_list_notice().map(|(kind, _)| kind),
        notice:workspace.mobile_list_notice().map(|(_, text)| text.to_owned()),
        interface_size:settings::prefs().ui_font,scope:listing_scope(workspace),query:if body_view==View::Trash { String::new() } else { workspace.search.read(cx).text.clone() },tab:match workspace.home.tab { crate::home::HomeTab::Starred=>1,crate::home::HomeTab::Shared=>2,_=>0 },
        tabs:body_view == View::Home && query.is_empty() && workspace.sharing.collection.is_none() && !workspace.is_shared(), shared_available:!crate::cloud_restore::local_only(),
        header_detail:(body_view == View::Trash).then(crate::trash::retention_note),
        empty:if body_view==View::Trash { tr("回收站为空","Trash is empty") } else if !query.is_empty() { tr("没有找到匹配的结果","No matching documents") } else if workspace.home.tab == crate::home::HomeTab::Starred { tr("暂无收藏文档","No favorite documents yet") } else if workspace.home.tab == crate::home::HomeTab::Shared { tr("暂无共享文档。你可以从菜单接受邀请，或邀请他人一起编辑文档。","No shared documents yet. Accept an invitation from the menu, or invite someone to edit a document with you.") } else { tr("点新建按钮创建文档","Tap New to start a document") }.into(),
        rows:if body_view==View::Trash { workspace.trash.iter().map(|entry|NativeListingRow {
            id:entry.id.clone(),title:display_title(&entry.title),
            summary:format!("{} · {}",workspace.trash_location(entry),crate::trash::remaining(entry.deleted)),
            folder:entry.folder,pinned:false,reorderable:false,shared_badge:!entry.folder && entry.share_root.is_some(),
            shared_folder:entry.folder && entry.share_root.is_some(),clipper_destination:false,unread_update:false })
            .chain(recoveries.iter().map(|(id,title)| NativeListingRow { id:id.clone(),title:display_title(title),
                summary:tr("离线恢复副本","Offline Recovery Copy").into(),folder:false,pinned:false,reorderable:false,shared_badge:false,shared_folder:false,clipper_destination:false,unread_update:false })).collect() } else { { let visible=workspace.mobile_visible_entries(cx); let counts=workspace.folder_counts(&visible,cx); visible.into_iter().map(|entry|NativeListingRow {
            id:entry.id.clone(),title:display_title(&entry.title),folder:entry.meta.folder.is_some(),pinned:entry.meta.pinned,
            summary:if let Some(count)=counts.get(&entry.id) { crate::localized_format!("{} 个项目","{} items",count) } else { crate::mobile::list_summary(&entry.body,&query) },reorderable:workspace.mobile_row_reorderable(&entry),
            shared_badge:!workspace.mobile_shared_list_context(cx) && workspace.published_document_share(&entry,cx),
            shared_folder:workspace.mobile_folder_share_mark(&entry,cx),
            clipper_destination:entry.meta.clipper_destination && entry.meta.share_root.is_none(),
            unread_update:workspace.home.tab == crate::home::HomeTab::Shared && workspace.shared_document_unread(&entry.id,cx),
        }).collect() } },
    });
    let context_object = workspace.editor.as_ref().and_then(|ed|ed.read(cx).mobile_context_object());
    let object_shortcut_state = context_object.as_deref().and_then(|key|workspace.editor.as_ref()?.read(cx).mobile_object_shortcut_state(key));
    let block_target = workspace.editor.as_ref().and_then(|ed|ed.read(cx).mobile_block_toolbar_target());
    let document_needs_attention = workspace.has_conflict_banner(cx);
    let mut state = NavigationState {
        database: workspace.editor.as_ref().map(|e| e.read(cx)).filter(|e| kind == "note" && e.personal_database)
            .map(crate::ipad_database::projection),
        restore_shared_sync: workspace.sharing.sync_panel_open && matches!(workspace.view,View::Doc | View::Folder),
        shared_sync: matches!(workspace.view, View::Doc | View::Folder).then(||settings::sync_status::shared(workspace,cx)).flatten(),
        document_needs_attention,
        sharing_toast: workspace.sharing.mobile_toast.clone(),
        handoff_notice: workspace.handoff.notice().map(|(message, retry)| NativeHandoffNotice { message, retry }),
        editor_notice: matches!(kind, "note" | "history-preview").then(|| workspace.mobile_list_notice())
            .flatten().map(|(kind, message)| NativeNotice { kind, message: message.into() }),
        conflict_review: document_needs_attention && workspace.conflict_review.is_some(),
        #[cfg(feature = "mobile-qa")]
        qa:workspace.editor.as_ref().map(|ed| { let ed=ed.read(cx);serde_json::json!({"draft":workspace.draft.is_some(),"generation":ed.core.generation,"title":ed.core.doc.title.text,"body":ed.core.doc.plain_text(),"selection":ed.core.sel,"scroll":ed.mobile_scroll_probe(),"board":ed.mobile_board_probe()}) }),
        can_undo:workspace.editor.as_ref().is_some_and(|ed| ed.read(cx).core.can_undo()),
        slash_row:workspace.editor.as_ref().and_then(|e|e.read(cx).mobile_slash_row()),
        slash_open:workspace.editor.as_ref().is_some_and(|ed|ed.read(cx).slash.is_some()),
        comments_unread:workspace.editor.as_ref().is_some_and(|ed|ed.read(cx).has_unread_replies(cx)),
        comments_available:workspace.editor.as_ref().is_some_and(|ed|ed.read(cx).comments_available()),
        inline_format:workspace.editor.as_ref().and_then(|ed|ed.read(cx).inline_format_state()),
        composing_text:workspace.editor.as_ref().is_some_and(|ed|ed.read(cx).composing()),
        browser:crate::ipad_browser::project(workspace,cx),settings:workspace.native_settings(cx),local_history,sharing_title,folder_access:shared_folder,shared_opening,slash_available:workspace.editor.as_ref().is_some_and(|ed|ed.read(cx).mobile_slash_available()),editor_scope:editor_scope(workspace),reading:workspace.reading(),write_allowed:crate::cloud_sync::shared::can_edit_in(workspace.store.root(),cx),find_active:workspace.editor.as_ref().is_some_and(|ed|ed.read(cx).find.is_some()),listing, information:workspace.native_document_information(),can_reorder:workspace.mobile_can_reorder(cx),reorder:workspace.mobile_reorder_request(cx),cloud_history:crate::cloud_sync::history_available(workspace.store.root(),cx),routes,kind:kind.into(),title,labels,items,
        has_code: workspace.editor.as_ref().is_some_and(|ed| ed.read(cx).has_code_blocks()),
        embedded_table_source: workspace.editor.as_ref().and_then(|e| e.read(cx).open_table_source()).map(str::to_owned),
        embedded_table_open: kind == "note" && workspace.editor.as_ref().is_some_and(|e| e.read(cx).table_block_open()),
        board_open: kind == "note" && workspace.editor.as_ref().is_some_and(|ed| ed.read(cx).board_open()),
        standalone_board_open: kind == "note" && workspace.editor.as_ref().is_some_and(|ed| {
            let editor = ed.read(cx);
            editor.board_open() && !editor.board_block_open()
        }),
        table_active: workspace.editor.as_ref().is_some_and(|ed| ed.read(cx).mobile_table_target().is_some()),
        image_croppable: workspace.editor.as_ref().is_some_and(|ed|ed.read(cx).can_crop_mobile_image()),
        existing_link: workspace.editor.as_ref().is_some_and(|ed|ed.read(cx).mobile_existing_link().is_some()),
        callout_emoji_picker_open: workspace.editor.as_ref().is_some_and(|ed| ed.read(cx).callout_emoji_picker_open()),
        callout_emoji: workspace.editor.as_ref().and_then(|ed|ed.read(cx).enclosing_callout_emoji().map(str::to_owned)),
        context_object, enclosing_container: workspace.editor.as_ref().and_then(|ed|ed.read(cx).mobile_enclosing_container()), object_shortcut_state,
        image_target: workspace.editor.as_ref().and_then(|ed| ed.read(cx).mobile_image_target()).map(|id| id.0.to_string()),
        block_actions: block_target.is_some(), block_selected: block_target.is_some_and(|(_,selected)|selected),
        block_range: if kind == "note" && crate::cloud_sync::shared::can_edit_in(workspace.store.root(),cx) {
            workspace.editor.as_ref().and_then(|ed| ed.read(cx).mobile_block_range())
        } else { None },
        current: workspace.current.clone(), busy: workspace.library_switching || workspace.store.file_task_busy() || workspace.file_history.busy || workspace.sharing_busy(), cloud_active: has_cloud(), cloud_start_pending: crate::ipad_session::resuming(), shared_session: workspace.is_shared(), can_create: !workspace.is_shared() || workspace.can_create_in_shared_folder(workspace.creation_parent().as_deref(),cx),
        document_shared: kind == "note" && (workspace.is_shared() || workspace.current.as_ref().is_some_and(|id|
            workspace.entries.iter().any(|entry| &entry.id == id && workspace.published_document_share(entry, cx)))),
        document_theme: workspace.can_set_document_theme(cx).then(|| workspace.editor.as_ref().and_then(|e| e.read(cx).core.doc.theme).map_or("default", |t| t.id())),
        document_theme_choices: if workspace.can_set_document_theme(cx) { crate::docmenu::theme_choices().into_iter()
            .map(|(theme, title)| (theme.map_or("default", |t| t.id()), title)).collect() } else { vec![] },
        comment_markers: workspace.editor.as_ref().map(|ed| ed.read(cx)).filter(|ed| ed.comments_available() && !ed.board_open()).map(|ed| ed.comment_markers_visible()),
        author_highlights: workspace.can_view_block_authors(cx).then(|| workspace.showing_block_authors()),
        editing_collaborators: if kind == "note" && workspace.is_shared() { workspace.online_collaborators(cx).iter().filter_map(|person| person.name.as_ref().map(ToString::to_string)).collect() } else { vec![] },
        can_edit: crate::cloud_sync::shared::can_edit_in(workspace.store.root(),cx) && workspace.editor.as_ref().is_none_or(|ed| !ed.read(cx).read_only), confirmation, appearance: crate::settings::prefs().appearance, creation_ack:NAVIGATION.with(|p|p.borrow().creation_ack), theme: native_theme(workspace.editor.as_ref().filter(|_| workspace.view == View::Doc).and_then(|ed| ed.read(cx).displayed_theme())) };
    NAVIGATION.with(|published| {
        let Ok(payload) = serde_json::to_vec(&state) else { return };
        let mut published = published.borrow_mut();
        if let Some(key) = confirmation_key(workspace,cx) {
            let serial = published.confirmation.as_ref().filter(|(previous,_)|previous == &key).map(|(_,serial)|*serial).unwrap_or(published.revision+1);
            published.confirmation = Some((key,serial));
            if let Some(confirmation) = &mut state.confirmation { confirmation.serial = serial; }
        } else { published.confirmation = None; }
        if !force && published.payload == payload { return; }
        published.revision += 1;
        published.payload = payload;
        let envelope = NavigationEnvelope { revision: published.revision,state: &state };
        if let Some(json) = serde_json::to_vec(&envelope).ok().and_then(|bytes| std::ffi::CString::new(bytes).ok()) {
            unsafe { fei_ios_navigation_changed(json.as_ptr()); }
        }
    });
}

/// A completed UIKit pop commits through Rust. Publish the current root
/// after all back actions so queued snapshots from the old route stay stale.
#[unsafe(no_mangle)]
pub extern "C" fn fei_ios_publish_navigation_after_pop() -> u64 {
    refresh_navigation(true);
    NAVIGATION.with(|published| published.borrow().revision)
}

#[unsafe(no_mangle)]
pub extern "C" fn fei_ios_refresh_workspace_browser() {
    refresh_navigation(false);
}

fn refresh_navigation(force: bool) {
    APPLICATION.with(|slot| {
        if let Some(app) = slot.borrow().as_ref() {
            app.update(|cx| {
                for handle in cx.windows().into_iter().filter_map(|window| window.downcast::<crate::app::Workspace>()) {
                    let _ = handle.update(cx, |workspace, _, cx| publish_navigation_state(workspace, cx, force));
                }
            });
        }
    });
}

#[derive(serde::Deserialize)]
struct NativeCommand { point:Option<[f32;2]>, scope:Option<String>, action: String, value: Option<String>, id: Option<String>, selection_serial: Option<u64> }

/// Query the rendered document hitbox at a UIKit scroll gesture's starting point.
#[unsafe(no_mangle)]
pub extern "C" fn fei_ios_document_scroll_at(x: f32, y: f32) -> bool {
    APPLICATION.with(|slot| {
        slot.borrow().as_ref().is_some_and(|app| app.update(|cx| {
            cx.windows().into_iter().any(|handle| {
                handle.update(cx, |_, window, _| crate::editor::touch_native::document_scroll_at(point(px(x), px(y)), window))
                    .unwrap_or(false)
            })
        }))
    })
}

/// Writes a frame-synchronous probe for isolated window-continuity UI tests.
#[cfg(feature = "mobile-qa")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fei_ios_qa_viewport(out: *mut u8, capacity: usize) -> usize {
    if out.is_null() { return 0; }
    APPLICATION.with(|slot| {
        let slot = slot.borrow();
        let Some(app) = slot.as_ref() else { return 0; };
        app.update(|cx| {
            let Some(root) = cx.windows().into_iter().find_map(|w| w.downcast::<crate::app::Workspace>()) else { return 0; };
            root.update(cx, |workspace, _, cx| {
                let Some(editor) = workspace.editor.as_ref().map(|ed| ed.read(cx)) else { return 0; };
                let probe = editor.mobile_table_viewport_probe(cx).or_else(|| editor.mobile_board_viewport_probe(cx)).unwrap_or_else(|| editor.mobile_document_viewport_probe());
                let Ok(bytes) = serde_json::to_vec(&probe) else { return 0; };
                if bytes.len() > capacity { return 0; }
                unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), out, bytes.len()); }
                bytes.len()
            }).unwrap_or(0)
        })
    })
}

/// Apply one UIKit scroll update before the next GPUI frame.
#[unsafe(no_mangle)]
pub extern "C" fn fei_ios_scroll_editor(delta: f32, top: bool) {
    if !delta.is_finite() { return; }
    APPLICATION.with(|slot| {
        if let Some(app) = slot.borrow().as_ref() {
            app.update(|cx| {
                for handle in cx.windows().into_iter().filter_map(|window| window.downcast::<crate::app::Workspace>()) {
                    let _ = handle.update(cx, |workspace, window, cx| {
                        if delta == 0. && !top {
                            window.refresh();
                            return;
                        }
                        if let Some(editor) = &workspace.editor {
                            editor.update(cx, |ed, cx| ed.apply_native_scroll(delta, top, cx));
                        }
                    });
                }
            });
        }
    });
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn fei_ios_command(json: *const c_char) {
    if json.is_null() { return; }
    let Ok(command) = serde_json::from_slice::<NativeCommand>(unsafe { CStr::from_ptr(json) }.to_bytes()) else { return };
    APPLICATION.with(|slot| {
        if let Some(app) = slot.borrow().as_ref() {
            app.update(|cx| {
                for handle in cx.windows().into_iter().filter_map(|window| window.downcast::<crate::app::Workspace>()) {
                    let _ = handle.update(cx, |workspace, window, cx| {
                        if workspace.store.file_task_busy() || workspace.file_history.busy { return; }
                        if command.action == "settings-command" {
                            if let (Some(id),Some(scope)) = (command.id.as_deref(),command.scope.as_deref()) { workspace.native_settings_command(id,command.value.as_deref().unwrap_or(""),scope,window,cx); }
                            publish_navigation(workspace,cx);
                            return;
                        }
                        #[cfg(feature="mobile-qa")]
                        if let Ok(mut file)=std::fs::OpenOptions::new().create(true).append(true).open(workspace.store.root().join(".qa49-commands.log")) {
                            let _=std::io::Write::write_all(&mut file,format!("{} view={:?} current={:?}\n",command.action,workspace.view,workspace.current).as_bytes());
                        }
                        let id = command.id.clone().or_else(|| workspace.current.clone());
                        if command.action == "item-menu" {
                            let expected=command.scope.as_deref();
                            let browser=expected==Some(crate::ipad_browser::scope(workspace,cx).as_str());
                            if !workspace.library_switching && !workspace.sharing_request_busy() && workspace.confirm.is_none()
                                && (browser || expected==Some(listing_scope(workspace).as_str()))
                                && let (Some(id),Some(value))=(command.id.as_deref(),command.value.as_deref())
                            {
                                workspace.mobile_item_menu(id,value,window,cx);
                                publish_navigation(workspace,cx);
                            }
                            return;
                        }


                        if command.scope.is_none() && workspace.view == crate::app::View::Doc && id == workspace.current
                            && workspace.reading() && matches!(command.action.as_str(),"move" | "rename" | "delete") { return; }

                        if workspace.is_shared() && matches!(command.action.as_str(),"pin" | "star")
                            && workspace.mobile_personal_browser(cx) && workspace.home.tab != crate::home::HomeTab::Shared
                            && !workspace.library_switching && command.scope.as_deref() == Some(crate::ipad_browser::scope(workspace,cx).as_str()) {
                            if let Some(id) = command.id.as_deref() {
                                let pin = command.action == "pin";
                                if !workspace.toggle_shared_child_organization(id,pin,cx) {
                                    workspace.toggle_personal_organization(id,pin,false,cx);
                                }
                            }
                            publish_navigation(workspace,cx);
                            return;
                        }
                        if let Some(room) = crate::cloud_sync::shared::scope(&workspace.store,cx).cloned() {
                            if matches!(command.action.as_str(),"format" | "editing") && !crate::cloud_sync::shared::can_edit_in(workspace.store.root(),cx) { return; }
                            let child = room.folder && id.as_ref().is_some_and(|id| id != &room.note
                                && workspace.entries.iter().any(|entry| &entry.id == id));
                            let marks = child && matches!(command.action.as_str(),"pin" | "star");
                            let edit_child = child && matches!(command.action.as_str(),"delete" | "move" | "duplicate")
                                && crate::cloud_sync::shared::can_edit_in(workspace.store.root(),cx);
                            if !marks && !edit_child && matches!(command.action.as_str(),"new" | "new-document" | "new-markdown" | "import" | "delete" | "move" | "pin" | "star" | "duplicate" | "backup" | "restore-backup" | "library-copy" | "restore" | "purge" | "empty-trash") { return; }
                        }
                        match command.action.as_str() {
                            #[cfg(all(target_abi = "sim", feature = "mobile-qa"))]
                            "qa-shared-handoff-editing" if crate::ipad_session::offline_invitation_fixture()
                                && std::env::var_os("FEI_QA_SHARED_HANDOFF_EDITING").is_some()
                                && command.scope.as_deref() == Some(editor_scope(workspace).as_str()) => {
                                workspace.resume_shared_handoff_fixture(window, cx);
                            }
                            #[cfg(all(target_abi = "sim", feature = "mobile-qa"))]
                            "qa-author-handoff" if crate::ipad_session::offline_invitation_fixture()
                                && std::env::var_os("FEI_QA_AUTHOR_HANDOFF").is_some()
                                && command.scope.as_deref() == Some(editor_scope(workspace).as_str()) => {
                                workspace.replay_author_handoff_fixture(window, cx).expect("Author Handoff replay failed");
                            }
                            #[cfg(feature = "mobile-qa")]
                            "qa-shared-browser-refresh" if workspace.mobile_personal_browser(cx)
                                && crate::ipad_session::sync_badge_fixture()
                                && command.scope.as_deref() == Some(editor_scope(workspace).as_str())
                                && std::env::var_os("FEI_QA_SHARED_BROWSER_REFRESH").is_some() => {
                                let (Some(id), Some(editor)) = (&workspace.current, &workspace.editor) else { return };
                                let mut document = editor.read(cx).core.doc.clone();
                                if document.title.text != "QA standalone collaboration" { return; }
                                document.blocks.push(crate::model::Block::text("Remote fixture paragraph"));
                                let change = crate::cloud_sync::NoteChange { id: id.clone(), document, positions: vec![] };
                                let root = workspace.store.root().to_path_buf();
                                cx.defer(move |cx| crate::app::cloud_notes_changed(&root, &[change], true, cx));
                            }
                            #[cfg(feature = "mobile-qa")]
                            "qa-revoke-open-share" if crate::ipad_session::sync_badge_fixture()
                                && std::env::var("FEI_QA_REVOKE_OPEN_SHARE").as_deref() == Ok("1")
                                && command.scope.as_deref() == Some(editor_scope(workspace).as_str())
                                && matches!(workspace.sharing.sheet.as_ref(), Some(crate::sharing::Sheet::Access(room) | crate::sharing::Sheet::Members(room))
                                    if Some(&room.scope) == crate::cloud_sync::shared::scope(&workspace.store,cx)) => {
                                let root = workspace.store.root().to_path_buf();
                                cx.defer(move |cx| {
                                    if let Err(error) = crate::cloud_sync::fixture_remote_shared_revocation(&root,cx) {
                                        crate::logging::write(&format!("QA shared access revocation: {error:#}"));
                                    }
                                });
                            }
                            #[cfg(feature = "mobile-qa")]
                            "qa-sync-state" if workspace.is_shared() && matches!(workspace.view,crate::app::View::Doc)
                                && command.scope.as_deref() == Some(editor_scope(workspace).as_str())
                                && crate::ipad_session::sync_badge_fixture() => {
                                let phase = match command.value.as_deref() {
                                    Some("ready") => crate::cloud_sync::SyncPhase::Ready,
                                    Some("uploading") => crate::cloud_sync::SyncPhase::Uploading,
                                    Some("stalled") => crate::cloud_sync::SyncPhase::Failed,
                                    Some("signed-out") => crate::cloud_sync::SyncPhase::SignedOut,
                                    _ => return,
                                };
                                crate::cloud_sync::fixture_status(workspace.store.root(),phase,cx);
                            }
                        "database-tool" | "embedded-table-source" | "embedded-table-close" if command.id == workspace.current
                            && command.scope.as_deref() == Some(editor_scope(workspace).as_str())
                            && matches!(workspace.view, crate::app::View::Doc) && !workspace.library_switching
                            && workspace.confirm.is_none() && !workspace.has_conflict_banner(cx) => {
                            let can_write = !workspace.is_shared() || crate::cloud_sync::shared::can_edit_in(workspace.store.root(), cx);
                            if let Some(ed) = &workspace.editor {
                                ed.update(cx, |e, cx| {
                                    if command.action == "embedded-table-close" { e.close_open_table(window, cx); }
                                    else if command.action == "embedded-table-source" {
                                        if let Some(doc) = e.open_table_source().filter(|doc| Some(*doc) == command.value.as_deref() && e.can_open_table_source(doc)) {
                                            cx.emit(crate::editor::view::EditorEvent::OpenDoc(doc.to_owned()));
                                        }
                                    } else if let Some(tool) = &command.value && (can_write || matches!(tool.as_str(), "find" | "csv" | "md" | "copy-md")) { e.database_navigation_tool(tool, window, cx); }
                                });
                                cx.notify();
                            }
                        }
                        "database-cell" | "database-row-add" | "database-grid-add" if command.id.is_some() && command.id == workspace.current
                            && command.scope.as_deref() == Some(editor_scope(workspace).as_str())
                            && matches!(workspace.view, crate::app::View::Doc)
                            && (!workspace.is_shared() || crate::cloud_sync::shared::can_edit_in(workspace.store.root(), cx))
                            && !workspace.reading() && !workspace.library_switching && workspace.confirm.is_none()
                            && !workspace.has_conflict_banner(cx) => {
                            let result = match (&workspace.editor, &command.value) {
                                (Some(editor), Some(value)) => editor.update(cx, |e, cx| {
                                    if command.action == "database-grid-add" { e.add_visible_database_record(value, window, cx) }
                                    else if command.action == "database-row-add" { crate::ipad_database::add_record(e, value, window, cx) }
                                    else { crate::ipad_database::change(e, value, window, cx) }
                                }),
                                _ => Err(anyhow::anyhow!("Missing database")),
                            };
                            crate::ipad_database::reply(command.value.as_ref(), result.is_ok());
                            if let Err(error) = result { workspace.show_toast_kind(crate::ui::ToastKind::Error, &error.to_string(), cx); }
                            cx.notify();
                        }
                        "database-cell" => crate::ipad_database::reply(command.value.as_ref(), false),
                        "history-open"=>{
                            if workspace.view == crate::app::View::Doc && id == workspace.current && workspace.history.is_none() && command.scope.as_deref() == Some(editor_scope(workspace).as_str()) {
                                if let Some(id) = &id {
                                    if let Some(editor) = &workspace.editor { editor.update(cx,|ed,cx|ed.cancel_background_composition(cx)); }
                                    workspace.open_history(id,window,cx);
                                    ffi::gpui_ios_hide_keyboard(ffi::gpui_ios_get_window());
                                    cx.notify();
                                }
                            }
                        }
                        "history-command"=>{
                            if id == workspace.current { workspace.mobile_history_command(command.selection_serial,command.scope.as_deref(),command.value.as_deref(),window,cx); }
                        }
                        "cloud-versions"=>{
                            if !workspace.library_switching && crate::cloud_sync::history_available(workspace.store.root(),cx) && workspace.view == crate::app::View::Doc && id == workspace.current && workspace.flush(cx) {
                                if let Some(id) = &id { workspace.recover_cloud_version(id.clone(),cx); }
                            }
                        }
                        "cloud-version-select"=>{
                            if workspace.library_switching || !crate::cloud_sync::history_available(workspace.store.root(),cx) || !confirmation_matches(workspace,command.selection_serial,cx) { return; }
                            if let (Some(crate::app::Confirm::CloudVersions { versions,selected,.. }),Some(sequence)) = (&mut workspace.confirm,command.value.as_deref().and_then(|v|v.parse::<i64>().ok())) {
                                if versions.iter().any(|(id,_,_)|*id == sequence) { *selected = Some(sequence); cx.notify(); }
                            }
                        }
                        #[cfg(feature = "cloudkit-sync")]
                        "reply-alert-complete" => {
                            if let (Some(room),Some(note),Some(message)) = (command.scope.as_deref(),id.as_deref(),command.value.as_deref()) {
                                crate::cloud_sync::finish_reply_alert(room,note,message,cx);
                            }
                        }
                        #[cfg(feature = "cloudkit-sync")]
                        "reply-wake" => {
                            if command.scope.as_deref() == Some(crate::ipad_notifications::namespace().as_str())
                                && let Some(watched) = command.value.as_deref().and_then(|s| serde_json::from_str::<std::collections::HashSet<String>>(s).ok()) {
                                let personal = crate::store::Store::root_dir();
                                for room in crate::cloud_sync::shared::rooms(&personal).unwrap_or_default()
                                    .into_iter().filter(|r|watched.contains(&r.scope.note)) {
                                    let _ = crate::cloud_sync::shared::load_sidebar_store(room,cx,Box::new(|result,cx| {
                                        if let Ok(store) = result { crate::cloud_sync::wake_reply_room(store.root(),cx); }
                                    }));
                                }
                            }
                        }
                        "reminder-open"=>{
                            #[cfg(feature = "cloudkit-sync")]
                            if let Some((room_id,thread)) = command.scope.as_deref().and_then(|s|s.strip_prefix("reply:")).and_then(|s|s.split_once(':')) {
                                let personal = crate::store::Store::root_dir();
                                if command.value.as_deref() == Some(crate::ipad_notifications::namespace().as_str())
                                    && let Some(note) = id.as_ref()
                                    && let Some(room) = crate::cloud_sync::shared::rooms(&personal).unwrap_or_default().into_iter().find(|r|r.scope.note == room_id && r.scope.permits(note)) {
                                    workspace.open_notification_target(room,note.clone(),format!("reply:{thread}"),window,cx);
                                } else { workspace.show_toast(crate::settings::tr("无法访问这条共享讨论。","This shared discussion is unavailable."),cx); }
                                return;
                            }
                            #[cfg(feature = "cloudkit-sync")]
                            if let (Some(library),Some(note),Some(anchor)) = (command.value.as_deref(),id.as_ref(),command.scope.as_deref())
                                && library != crate::ipad_notifications::namespace_for(workspace.store.root()) {
                                let personal = crate::store::Store::root_dir();
                                if let Some(room) = crate::cloud_sync::shared::rooms(&personal).unwrap_or_default().into_iter()
                                    .find(|r| r.scope.permits(note) && crate::cloud_sync::shared::room_root(&personal,&r.scope.note)
                                        .is_ok_and(|p|crate::ipad_notifications::namespace_for(&p) == library)) {
                                    workspace.open_notification_target(room,note.clone(),anchor.to_owned(),window,cx);
                                    return;
                                }
                            }
                            if command.value.as_deref() == Some(crate::ipad_notifications::namespace_for(workspace.store.root()).as_str()) && id.as_ref().is_some_and(|id| workspace.entries.iter().any(|entry|&entry.id == id)) {
                                let note = id.as_deref().unwrap();
                                workspace.open(note,window,cx);
                                if workspace.current.as_deref() == Some(note) && let Some(anchor) = command.scope.as_deref()
                                    && let Some(editor) = workspace.editor.clone() {
                                    let found = editor.update(cx, |e,cx| {
                                        if let Some(thread) = anchor.strip_prefix("reply:") { return e.open_reply_notification(thread,window,cx); }
                                        let Some(block) = crate::ipad_notifications::target(&e.core.doc,anchor) else { return false; };
                                        e.scroll_to_block(block,cx); true
                                    });
                                    if !found { workspace.show_toast(crate::settings::tr("原文位置已变更。","The original item has changed."),cx); }
                                }
                            } else { workspace.show_toast(crate::settings::tr("请先打开该提醒所属的文档库。","Open the library that owns this reminder first."),cx); }
                        }
                        "reminder-settings"=>{ crate::ipad_notifications::publish(workspace,cx); crate::ipad_notifications::present_settings(); },
                        "reminder-refresh"=>crate::ipad_notifications::publish(workspace,cx),
                        "find-query" | "find-next" | "find-previous" | "find-replace" | "find-replace-all" | "find-close" | "find-mode-search" | "find-mode-replace" => {
                            if let (Some(serial),Some(editor)) = (command.selection_serial,workspace.editor.as_ref()) {
                                editor.update(cx,|ed,cx|ed.mobile_find_command(serial,&command.action,command.value.as_deref(),window,cx));
                            }
                        }
                        "confirm-action" | "confirm-option" | "confirm-enable-cloud" | "cancel-confirm" | "confirm-save-copy" | "confirm-reload" => {
                            if !confirmation_matches(workspace,command.selection_serial,cx) { return; }
                            if command.action == "confirm-action" && matches!(&workspace.confirm,Some(crate::app::Confirm::CloudVersions { .. }))
                                && (workspace.library_switching || !crate::cloud_sync::history_available(workspace.store.root(),cx) || matches!(&workspace.confirm,Some(crate::app::Confirm::CloudVersions { selected:None,.. }))) { return; }
                            NAVIGATION.with(|published|published.borrow_mut().confirmation = None);
                            match command.action.as_str() {
                                "confirm-enable-cloud"=>{
                                    if let Some(crate::app::Confirm::SwitchCloudLibrary { cloud:true,copy_local }) = &mut workspace.confirm
                                        && let Some(value @ ("true" | "false")) = command.value.as_deref() {
                                        *copy_local = value=="true";
                                        workspace.confirm_current(window,cx);
                                    }
                                }
                                "confirm-action"=>{
                                    if matches!(&workspace.confirm,Some(crate::app::Confirm::CloudVersions { selected:None,.. })) { return; }
                                    workspace.confirm_current(window,cx);
                                },
                                "cancel-confirm"=>{ workspace.confirm = None; workspace.after_save = None; cx.notify(); }
                                "confirm-option"=>{
                                    match &mut workspace.confirm {
                                        Some(crate::app::Confirm::Refs { show:false,no_ask,.. })=>*no_ask = !*no_ask,
                                        #[cfg(feature = "cloudkit-sync")]
                                        Some(crate::app::Confirm::SwitchCloudLibrary { cloud:true,copy_local })=>*copy_local = !*copy_local,
                                        _=>return,
                                    }
                                    cx.notify();
                                }
                                "confirm-save-copy" if matches!(workspace.confirm,Some(crate::app::Confirm::SaveFailed))=>workspace.save_failed_copy(window,cx),
                                "confirm-reload" if matches!(workspace.confirm,Some(crate::app::Confirm::SaveFailed))=>{ workspace.confirm = None; workspace.resolve_save_failed(false,window,cx); }
                                _=>{}
                            }
                        }
                        "object-open" => {
                            if let (Some(serial),Some(name),Some(editor)) = (command.selection_serial,command.value.as_deref(),workspace.editor.as_ref()) {
                                editor.update(cx,|ed,cx|ed.mobile_object_open(serial,name,window,cx));
                            }
                        }
                        "object-edit" | "object-submit" | "object-close" | "object-action" => {
                            if let (Some(serial),Some(editor)) = (command.selection_serial,workspace.editor.as_ref()) {
                                editor.update(cx,|ed,cx|ed.mobile_object_command(serial,&command.action,command.value.as_deref(),window,cx));
                            }
                        }
                        "attachments-menu" => {
                            if let Some(editor) = &workspace.editor { editor.update(cx,|ed,cx| ed.present_attachment_controls(cx)); }
                        }
                        "attachment-action" => {
                            if let (Some(serial),Some(name),Some(editor)) = (command.selection_serial,command.value.as_deref(),workspace.editor.as_ref()) {
                                editor.update(cx,|ed,cx| ed.mobile_attachment_action(serial,name,cx));
                            }
                        }
                        "insert-menu" => {
                            if let Some(editor) = workspace.editor.as_ref().filter(|ed| !ed.read(cx).read_only
                                && crate::cloud_sync::shared::can_edit_in(&ed.read(cx).library_root,cx)) {
                                editor.update(cx,|ed,cx|ed.present_insert_controls(cx));
                            }
                        }
                        "insert-action" => {
                            if let (Some(serial),Some(name),Some(editor)) = (command.selection_serial,command.value.as_deref(),workspace.editor.as_ref()) {
                                editor.update(cx,|ed,cx| ed.mobile_insert_action(serial,name,window,cx));
                            }
                        }
                        "link-submit" | "link-cancel" | "link-remove" => {
                            if let (Some(serial),Some(editor)) = (command.selection_serial,workspace.editor.as_ref()) {
                                editor.update(cx,|ed,cx| ed.mobile_link_command(serial,&command.action,command.value.as_deref(),window,cx));
                            }
                        }
                        "mobile-choose-slash" if workspace.view == crate::app::View::Doc && workspace.history.is_none()
                            && !workspace.library_switching && workspace.confirm.is_none() && id == workspace.current
                            && command.scope.as_deref() == Some(editor_scope(workspace).as_str()) => {
                            if let (Some(token),Some(editor)) = (command.value.as_deref(),workspace.editor.as_ref()) {
                                editor.update(cx,|ed,cx| ed.mobile_choose_slash(token,window,cx));
                            }
                        }
                        "panel-body-tap" if workspace.view == crate::app::View::Doc && workspace.history.is_none()
                            && !workspace.library_switching && workspace.confirm.is_none() && id == workspace.current
                            && command.scope.as_deref() == Some(editor_scope(workspace).as_str()) => {
                            if let (Some([x,y]),Some(editor)) = (command.point,workspace.editor.as_ref()) {
                                editor.update(cx,|ed,cx| ed.retarget_native_panel(point(px(x),px(y)),window,cx));
                            }
                        }
                        "inline-format-action" if workspace.view == crate::app::View::Doc && workspace.history.is_none()
                            && !workspace.library_switching && workspace.confirm.is_none() && id == workspace.current
                            && command.scope.as_deref() == Some(editor_scope(workspace).as_str()) => {
                            if let (Some(name),Some(editor)) = (command.value.as_deref(),workspace.editor.as_ref()) {
                                editor.update(cx,|ed,cx| ed.apply_inline_format(name,window,cx));
                            }
                        }
                        "format-menu" => {
                            if let Some(editor) = &workspace.editor { editor.update(cx,|ed,cx| ed.present_format_controls(command.value.as_deref(),cx)); }
                        }
                        "format-action" => {
                            if let (Some(serial),Some(name),Some(editor)) = (command.selection_serial,command.value.as_deref(),workspace.editor.as_ref()) {
                                editor.update(cx,|ed,cx| ed.mobile_format_action(serial,name,window,cx));
                            }
                        }
                        "block-cancel" => {
                            if let (Some(serial),Some(editor)) = (command.selection_serial,workspace.editor.as_ref()) {
                                editor.update(cx,|ed,cx| ed.cancel_mobile_block_controls(serial,cx));
                            }
                        }
                        "block-action" => {
                            if workspace.view == crate::app::View::Doc && workspace.history.is_none() && !workspace.library_switching
                                && let (Some(serial),Some(name),Some(editor)) = (command.selection_serial,command.value.as_deref(),workspace.editor.as_ref()) {
                                editor.update(cx,|ed,cx| ed.mobile_block_action(serial,name,window,cx));
                            }
                        }
                        "object-shortcut" if command.id == workspace.current && workspace.view == crate::app::View::Doc && workspace.history.is_none()
                            && !workspace.library_switching && command.scope.as_deref() == Some(editor_scope(workspace).as_str()) => {
                            if let Some(editor) = &workspace.editor { editor.update(cx,|ed,cx|ed.mobile_object_shortcut(command.value.as_deref(),window,cx)); }
                        }
                        "countdown-preset" if command.id == workspace.current && workspace.view == crate::app::View::Doc && workspace.history.is_none()
                            && !workspace.library_switching && command.scope.as_deref() == Some(editor_scope(workspace).as_str()) => {
                            if let Some((minutes,target)) = command.value.as_deref().and_then(|v|v.split_once('|'))
                                && let Some(minutes) = minutes.parse::<u32>().ok().filter(|m|[5,15,30].contains(m))
                                && let Some(editor) = &workspace.editor {
                                editor.update(cx,|ed,cx|ed.mobile_timer_preset(target,minutes,window,cx));
                            }
                        }
                        "context-object" if command.id == workspace.current && workspace.view == crate::app::View::Doc && workspace.history.is_none() && !workspace.library_switching
                            && command.scope.as_deref() == Some(editor_scope(workspace).as_str()) => {
                            if let Some(editor) = &workspace.editor { editor.update(cx,|ed,cx| ed.open_context_object(command.value.as_deref(),window,cx)); }
                        }
                        "image-menu" | "image-crop" if workspace.view == crate::app::View::Doc && workspace.history.is_none()
                            && !workspace.library_switching && command.id == workspace.current
                            && command.scope.as_deref() == Some(editor_scope(workspace).as_str()) => {
                            let target = command.value.as_deref().and_then(|v| v.parse::<u64>().ok());
                            if let Some(editor) = &workspace.editor { editor.update(cx,|ed,cx| {
                                if let Some(id) = ed.mobile_image_target().filter(|id| Some(id.0) == target) {
                                    if command.action == "image-crop" { ed.open_mobile_crop(id,window,cx); } else { ed.open_native_image(id,window,cx); }
                                }
                            }); }
                        }
                        "table-menu" => {
                            if let Some(editor) = &workspace.editor { editor.update(cx,|ed,cx| ed.present_table_controls(cx)); }
                        }
                        "table-close" => {
                            if let (Some(serial),Some(editor)) = (command.selection_serial,workspace.editor.as_ref()) {
                                editor.update(cx,|ed,_| ed.close_table_controls(serial));
                            }
                        }
                        "table-action" => {
                            if let (Some(serial),Some(name),Some(editor)) = (command.selection_serial,command.value.as_deref(),workspace.editor.as_ref()) {
                                editor.update(cx,|ed,cx| ed.mobile_table_action(serial,name,window,cx));
                            }
                        }
                        "text-action" => {
                            if let (Some(serial),Some(name),Some(editor)) = (command.selection_serial,command.value.as_deref(),workspace.editor.clone()) {
                                if editor.update(cx,|ed,cx| ed.validate_touch_menu(serial,name,cx)) {
                                    if name == "comment" { editor.update(cx,|ed,cx| ed.start_selection_comment(window,cx)); }
                                    else if name == "format" { editor.update(cx,|ed,cx| ed.present_format_controls(None,cx)); }
                                    else { dispatch_editor(workspace,name,window,cx); }
                                    if name == "select-all" { window.on_next_frame(move |_,cx| editor.update(cx,|ed,cx| ed.repeat_touch_menu(cx))); }
                                }
                            }
                        }
                        "receive-invitation" => { if let Some(link) = command.value.clone() { workspace.receive_invitation(link,window,cx); } }
                        "retry-handoff" => workspace.retry_handoff(window,cx),
                        "new-shared-document" | "new-shared-board" | "new-shared-folder" if !workspace.library_switching && workspace.query(cx).is_empty()
                            && (command.scope.as_deref() == Some(listing_scope(workspace).as_str()) || command.scope.as_deref() == Some(crate::ipad_browser::scope(workspace,cx).as_str())) => {
                            let kind = match command.action.as_str() {
                                "new-shared-board" => NewSharedItem::Board,
                                "new-shared-folder" => NewSharedItem::Folder,
                                _ => NewSharedItem::Document,
                            };
                            workspace.new_and_share(kind, window, cx);
                        }
                        "accept-invitation" => workspace.open_accept_invitation(window,cx),
                        "copy-object-link" => {
                            let expected = command.scope.as_deref();
                            let browser = expected == Some(crate::ipad_browser::scope(workspace,cx).as_str());
                            let editor = expected == Some(editor_scope(workspace).as_str());
                            if !browser && !editor && expected != Some(listing_scope(workspace).as_str()) { return; }
                            if let Some(id) = id.as_deref() {
                                let personal_browser = browser && workspace.mobile_personal_browser(cx)
                                    && workspace.home.tab != crate::home::HomeTab::Shared;
                                let in_editor = editor && workspace.current.as_deref() == Some(id);
                                let in_share = workspace.is_shared() && !personal_browser
                                    && (in_editor || workspace.entries.iter().any(|entry| entry.id == id));
                                let room = if in_share {
                                    workspace.current_room(cx)
                                } else if workspace.home.shared() && !in_editor && !personal_browser {
                                    workspace.shared_list_room(id,cx).or_else(|| workspace.shared_child_room(id,cx))
                                } else { None };
                                workspace.copy_object_link(id, room, !in_share, cx);
                            }
                        }
                        "shared-list" => {
                            if workspace.is_shared() { workspace.navigate_personal(crate::app::View::Shared,None,window,cx); }
                            else if workspace.save_before(cx,|w,_,cx|w.show_view(crate::app::View::Shared,cx)) { workspace.folder_current = None; workspace.show_view(crate::app::View::Shared,cx); }
                        }
                        "shared-pin"|"shared-star"|"shared-copy"|"shared-end"|"shared-members" => {
                            let expected = command.scope.as_deref();
                            if expected != Some(listing_scope(workspace).as_str()) && expected != Some(crate::ipad_browser::scope(workspace,cx).as_str()) && expected != Some(editor_scope(workspace).as_str()) { return; }
                            if let Some(room) = id.as_deref().and_then(|id|workspace.shared_list_room(id,cx)) {
                                match command.action.as_str() {
                                    "shared-pin"|"shared-star" => workspace.toggle_shared_organization(&room.scope.note,command.action == "shared-pin",cx),
                                    "shared-copy" => workspace.copy_shared_documents(vec![room.scope.note.clone()],cx),
                                    "shared-members" => workspace.mobile_open_room_access(room,window,cx),
                                    "shared-end" => workspace.open_end_shared(room,window,cx),
                                    _ => {}
                                }
                            }
                        }
                        "shared-child-access" => {
                            let expected = command.scope.as_deref();
                            if (expected == Some(listing_scope(workspace).as_str()) || expected == Some(crate::ipad_browser::scope(workspace,cx).as_str()))
                                && let Some(room) = id.as_deref().and_then(|id| workspace.shared_child_room(id,cx)) {
                                workspace.mobile_open_room_access(room,window,cx);
                            }
                        }
                        "share-folder" => {
                            let expected = command.scope.as_deref();
                            if expected == Some(listing_scope(workspace).as_str()) || expected == Some(crate::ipad_browser::scope(workspace,cx).as_str()) {
                                if let Some(id) = command.id.as_deref().filter(|id|workspace.folder_current.as_deref()==Some(*id) || workspace.mobile_visible_entries(cx).iter().any(|e|e.id==*id && e.meta.folder.is_some())) {
                                    if let Some(room) = workspace.current_room(cx).filter(|room|room.scope.folder && !workspace.mobile_personal_browser(cx)) {
                                        workspace.mobile_open_room_access(room,window,cx);
                                    } else { workspace.mobile_share_personal_item(id,window,cx); }
                                }
                            }
                        }
                        "shared-folder-access" if workspace.current_room(cx).is_some_and(|room|room.scope.folder)
                            && !workspace.library_switching && !workspace.sharing_busy()
                            && matches!(workspace.view,crate::app::View::Doc | crate::app::View::Folder)
                            && id == workspace.current && command.scope.as_deref() == Some(editor_scope(workspace).as_str()) =>
                                workspace.mobile_open_shared_access(window,cx),
                        "share-list-document" => {
                            let expected = command.scope.as_deref();
                            if !workspace.library_switching && !workspace.sharing_busy()
                                && (expected == Some(listing_scope(workspace).as_str()) || expected == Some(crate::ipad_browser::scope(workspace,cx).as_str()))
                                && let Some(id) = id.as_deref().filter(|id| workspace.mobile_visible_entries(cx).iter().any(|e| e.id==*id && e.meta.folder.is_none())) {
                                workspace.mobile_share_personal_item(id,window,cx);
                            }
                        }
                        "share-note" => {
                            if workspace.view==crate::app::View::Doc && !workspace.library_switching && !workspace.sharing_busy()
                                && id==workspace.current && command.scope.as_deref()==Some(editor_scope(workspace).as_str()) {
                                workspace.mobile_share_document(window,cx);
                            }
                        }
                        "list-reorder" => {
                            if command.scope.as_deref()==Some(listing_scope(workspace).as_str()) || command.scope.as_deref()==Some(crate::ipad_browser::scope(workspace,cx).as_str()) {
                                if let Some(id)=id.filter(|_|workspace.mobile_can_reorder(cx)) {
                                    if workspace.is_shared() && workspace.mobile_personal_browser(cx) && workspace.private_order_key().is_none() {
                                        let before = command.value.clone();
                                        workspace.personal_action(window,cx,move|w,_,cx|{ w.mobile_move_row(&id,before.as_deref(),cx); });
                                    } else { workspace.mobile_move_row(&id,command.value.as_deref(),cx); }
                                }
                            }
                        }
                        "library-filter" if command.scope.as_deref()==Some(listing_scope(workspace).as_str()) || command.scope.as_deref()==Some(crate::ipad_browser::scope(workspace,cx).as_str()) => {
                            if workspace.home.shared() && workspace.sharing.collection.is_none() && let Some(value)=command.value.as_deref().and_then(|v|v.parse::<usize>().ok()).filter(|v|*v<3) {workspace.home.shared_origin=value;cx.notify();}
                        }
                        "list-open" | "list-search" | "list-tab" => {
                            if !workspace.library_switching && matches!(workspace.view,crate::app::View::Home | crate::app::View::Folder) && command.scope.as_deref() == Some(listing_scope(workspace).as_str()) {
                                match command.action.as_str() {
                                    "list-open" => { if let Some(id) = &id { if workspace.mobile_visible_entries(cx).iter().any(|entry|&entry.id == id) { workspace.mobile_open_entry(id,window,cx); } } }
                                    "list-search" => { if let Some(query) = &command.value { workspace.cancel_shared_open(); workspace.search.update(cx,|field,cx|field.set_text(query,cx)); cx.notify(); } }
                                    "list-tab" if workspace.view == crate::app::View::Home => { workspace.cancel_shared_open(); workspace.mobile_navigation.links.clear(); workspace.folder_current=None; workspace.sharing.collection=None; workspace.home.tab = match command.value.as_deref() { Some("1")=>crate::home::HomeTab::Starred,Some("2") if !crate::cloud_restore::local_only()=>crate::home::HomeTab::Shared,_=>crate::home::HomeTab::Recent }; cx.notify(); }
                                    _ => {}
                                }
                            }
                        }
                        "browse-scope" | "browse-search" | "browse-open" | "browse-new-folder" | "browse-import" => crate::ipad_browser::command(workspace,&command.action,command.value.as_deref(),command.id.as_deref(),command.scope.as_deref(),window,cx),
                        "shared-open-retry" if command.scope.as_deref() == Some(editor_scope(workspace).as_str()) => workspace.retry_shared_open(window,cx),
                        "back" => {
                            #[cfg(feature = "mobile-qa")]
                            if std::env::var_os("FEI_QA_STALE_POP_SNAPSHOT").is_some() { publish_navigation_state(workspace,cx,true); }
                            workspace.mobile_back(window,cx);
                        }
                        "type-scale" => { themes::touch(); settings::refresh_all(workspace,cx); }
                        "editor-chrome-layout" => { if let Some(editor) = &workspace.editor { editor.update(cx,|_,cx| cx.notify()); } }
                        "system-appearance" => { if settings::sync_dark(cx) { settings::refresh_all(workspace,cx); } }
                        "settings" => workspace.mobile_open_settings(cx),
                        "shared-library-settings" if workspace.is_shared() && !workspace.library_switching && !workspace.sharing_busy()
                            && matches!(workspace.view,crate::app::View::Doc | crate::app::View::Folder | crate::app::View::Home)
                            && id == workspace.current && command.scope.as_deref() == Some(editor_scope(workspace).as_str()) => workspace.mobile_open_settings_for(true,cx),
                        "shared-sync-diagnostics" if !workspace.library_switching && workspace.is_shared()
                            && matches!(workspace.view,crate::app::View::Doc | crate::app::View::Folder) && id == workspace.current
                            && command.scope.as_deref() == Some(editor_scope(workspace).as_str()) => workspace.preview_current_diagnostics(cx),
                        "shared-sync-retry" | "shared-sync-settings" if !workspace.library_switching
                            && matches!(workspace.view,crate::app::View::Doc | crate::app::View::Folder) && id == workspace.current
                            && command.scope.as_deref() == Some(editor_scope(workspace).as_str()) => {
                            use settings::sync_status::Action;
                            match settings::sync_status::shared(workspace,cx).and_then(|s|s.action) {
                                Some(Action::Retry) if command.action=="shared-sync-retry" => {
                                    crate::cloud_sync::retry_shared(workspace.store.root(),cx); cx.notify();
                                }
                                Some(Action::Account | Action::Plans) if command.action=="shared-sync-settings" => workspace.open_cloud_settings_from_share(window,cx),
                                _=>{}
                            }
                        }
                        "close-settings" => workspace.mobile_close_settings(window,cx),
                        "document-theme" if command.scope.as_deref() == Some(editor_scope(workspace).as_str())
                            && command.id.is_some() && command.id == workspace.current => {
                            match command.value.as_deref() {
                                Some("default") => workspace.set_document_theme(None, cx),
                                Some(id) => if let Some(theme) = crate::model::DocumentTheme::parse(id) { workspace.set_document_theme(Some(theme), cx); },
                                None => {}
                            }
                        }
                        "comment-markers" if command.scope.as_deref() == Some(editor_scope(workspace).as_str())
                            && command.id.as_deref() == workspace.current.as_deref() => {
                            if let Some(ed) = &workspace.editor { ed.update(cx, |e,cx| e.set_comment_markers_visible(!e.comment_markers_visible(),window,cx)); }
                        }
                        "author-highlights" if command.scope.as_deref() == Some(editor_scope(workspace).as_str())
                            && command.id.as_deref() == workspace.current.as_deref() => workspace.toggle_block_authors(cx),
                        "close-document-sharing" if workspace.mobile_contextual_sharing() && command.scope.as_deref() == Some(editor_scope(workspace).as_str()) => workspace.close_sharing(window,cx),
                        "compose" | "browse-compose" | "editor-compose" => {
                            let Some(serial) = command.selection_serial else { return };
                            let accepted = NAVIGATION.with(|p| {
                                let mut p = p.borrow_mut();
                                if serial <= p.creation_ack { false } else { p.creation_ack = serial; true }
                            });
                            if !accepted { return; }
                            if command.action == "browse-compose" {
                                crate::ipad_browser::command(workspace,"browse-compose",command.value.as_deref(),id.as_deref(),command.scope.as_deref(),window,cx);
                                cx.notify();return;
                            }
                            if command.action == "editor-compose" {
                                if workspace.view==crate::app::View::Doc && id.is_some() && id==workspace.current
                                    && command.scope.as_deref()==Some(editor_scope(workspace).as_str()) && !workspace.library_switching && workspace.confirm.is_none() {
                                    let parent = workspace.creation_parent();
                                    if !workspace.is_shared() || workspace.can_create_in_shared_folder(parent.as_deref(),cx) {
                                        workspace.create_doc(false,parent,window,cx);
                                    }
                                }
                                cx.notify();
                                return;
                            }
                            let valid_scope = match workspace.view {
                                crate::app::View::Home | crate::app::View::Folder => command.scope.as_deref() == Some(listing_scope(workspace).as_str())
                                   ,
                                _ => false,
                            };
                            if valid_scope && !workspace.library_switching && workspace.confirm.is_none() {
                                let parent = if workspace.is_shared() || workspace.home.tab==crate::home::HomeTab::Recent { workspace.creation_parent() } else { None };
                                if command.value.as_deref() == Some("database") {
                                    if !workspace.is_shared() && workspace.home.tab == crate::home::HomeTab::Recent { workspace.create_table(parent,window,cx); }
                                } else if command.value.as_deref() == Some("board") {
                                    if workspace.is_shared() || workspace.home.tab == crate::home::HomeTab::Recent { workspace.create_board(parent,window,cx); }
                                } else { workspace.create_doc(false,parent,window,cx); }
                            }
                            cx.notify();
                        }
                        "collection-rename" => if let Some(id)=&id { workspace.rename_collection(id.clone(),window,cx); },
                        "collection-remove" => if let Some(id)=&id { workspace.remove_collection(id,cx); },
                        "new" => workspace.create_doc(false,workspace.creation_parent(),window,cx),
                        "new-document" => workspace.create_doc(false,workspace.creation_parent(),window,cx),
                        "new-folder" => {
                            if !unsafe { fei_ios_is_phone() } || workspace.library_switching || workspace.confirm.is_some()
                                || !matches!(workspace.view, crate::app::View::Home | crate::app::View::Folder)
                                || command.scope.as_deref() != Some(listing_scope(workspace).as_str()) { return; }
                            let Some(name) = command.value.as_deref().map(str::trim).filter(|name| !name.is_empty()) else { return; };
                            if !workspace.is_shared() && workspace.home.tab!=crate::home::HomeTab::Recent { return; }
                            let parent=command.id.clone().or_else(||workspace.creation_parent());
                            workspace.new_folder(crate::folders::CreateTarget::Library(parent),Some(name.to_owned()),window,cx);
                        },
                        "doc-info"=>{
                            if !workspace.library_switching && workspace.view == crate::app::View::Doc && id == workspace.current && workspace.confirm.is_none() { workspace.open_doc_info(window,cx); }
                        }
                        "doc-info-close"=>{ if let Some(serial) = command.selection_serial { workspace.close_native_information(serial,cx); } }
                        "reorder-open" => workspace.open_mobile_reorder(cx),
                        "reorder-move" | "reorder-close" => {
                            if let Some(serial) = command.selection_serial { workspace.mobile_reorder_command(serial,&command.action,command.id.as_deref(),command.value.as_deref(),cx); }
                        }
                        "batch-open" => {
                            if workspace.mobile_can_select(cx) && (command.scope.as_deref()==Some(listing_scope(workspace).as_str()) || command.scope.as_deref()==Some(crate::ipad_browser::scope(workspace,cx).as_str())) {
                                workspace.personal_action(window,cx,|w,_,cx|w.open_mobile_batch(cx));
                            }
                        },
                        "batch-action" | "batch-close" | "batch-move" | "batch-move-cancel" => {
                            if let Some(serial) = command.selection_serial { workspace.mobile_batch_command(serial,&command.action,command.value.as_deref(),window,cx); }
                        }
                        "find" => workspace.find_in_doc(false,window,cx),
                        #[cfg(feature = "mobile-qa")]
                        "qa-annotation-reply" if std::env::var("FEI_QA_ANNOTATION_VIEW").as_deref() == Ok("reply")
                            && command.scope.as_deref() == Some(editor_scope(workspace).as_str()) => {
                            if let Some(editor) = &workspace.editor { editor.update(cx, |ed,cx| ed.preview_current_reply(window,cx)); }
                        }
                        "comments" => {
                            if let Some(editor) = &workspace.editor { editor.update(cx, |ed,cx| ed.toggle_comments(window,cx)); }
                        }
                        "comment-action" => {
                            if let (Some(editor),Some(serial),Some(payload)) = (&workspace.editor,command.selection_serial,command.value.as_deref()) {
                                editor.update(cx, |ed,cx| ed.native_comment_action(serial,payload,window,cx));
                            }
                        }
                        "import" => workspace.open_import(window,cx),
                        "delete" => { if let Some(id) = &id { workspace.ask_delete(id,cx); } }
                        "organize-shared-entry" => {
                            if let Some(id)=&id {
                                let expected=command.scope.as_deref();
                                if !workspace.library_switching && (expected==Some(listing_scope(workspace).as_str()) || expected==Some(crate::ipad_browser::scope(workspace,cx).as_str()))
                                    && workspace.mobile_visible_entries(cx).iter().any(|entry|&entry.id==id) {
                                    workspace.mobile_place_shared_entry(id,command.value.as_deref().filter(|target|!target.is_empty()),cx);
                                }
                            }
                        }
                        "personal-row-action" => {
                            if !workspace.mobile_personal_browser(cx) || command.scope.as_deref() != Some(crate::ipad_browser::scope(workspace,cx).as_str()) { return; }
                            let Some(id) = id.filter(|id|workspace.mobile_visible_entries(cx).iter().any(|entry| &entry.id == id)
                                && workspace.personal_navigation_entries(cx).iter().any(|entry| &entry.id == id)) else { return; };
                            let Some((action,value)) = command.value.as_deref().and_then(|input| input.split_once(':')) else { return; };
                            let (action,value) = (action.to_owned(),value.to_owned());
                            workspace.personal_action(window,cx,move |w,window,cx| match action.as_str() {
                                "delete" => w.ask_delete(&id,cx),
                                "move" => w.move_docs(&[id],(!value.is_empty()).then_some(value),cx),
                                "duplicate" => w.duplicate_doc(&id,window,cx),
                                "export" => w.mobile_export(&id,value == "all",cx),
                                "pdf" => w.export_pdf(&id,window,cx),
                                "print" => w.print_doc(&id,window,cx),
                                _ => {},
                            });
                        }
                        "move" => { if let Some(id) = &id { workspace.move_docs(&[id.clone()],command.value.clone().filter(|id| !id.is_empty()),cx); } }
                        "pin" => { if let Some(id) = &id { workspace.toggle_pin(id,cx); } }
                        "star" => { if let Some(id) = &id { workspace.toggle_star(id,cx); } }
                        "duplicate" => { if let Some(id) = &id { workspace.duplicate_doc(id,window,cx); } }
                        "export" => { if let Some(id) = &id { workspace.mobile_export(id, command.value.as_deref() == Some("all"), cx); } }
                        "pdf" => { if let Some(id) = &id { workspace.export_pdf(id,window,cx); } }
                        "print" => { if let Some(id) = &id { workspace.print_doc(id,window,cx); } }
                        "sort" => {
                            if command.scope.as_deref()==Some(listing_scope(workspace).as_str()) || command.scope.as_deref()==Some(crate::ipad_browser::scope(workspace,cx).as_str()) {
                                if let Some(value) = command.value.clone().filter(|_|workspace.mobile_can_sort(cx)) {
                                    if workspace.is_shared() && workspace.mobile_personal_browser(cx) && workspace.private_order_key().is_none() {
                                        workspace.personal_action(window,cx,move|w,_,cx|{ w.mobile_native_sort(&value,cx); });
                                    } else { workspace.mobile_native_sort(&value,cx); }
                                }
                            }
                        }
                        "library-local" => workspace.select_library(crate::cloud_restore::LibrarySelection::Local,cx),
                        "library-cloud" => workspace.select_library(crate::cloud_restore::LibrarySelection::Cloud,cx),
                        "library-copy" => workspace.select_library(crate::cloud_restore::LibrarySelection::CopyToCloud,cx),
                        "trash" if !workspace.is_shared() => workspace.mobile_open_trash(cx),
                        #[cfg(feature = "cloudkit-sync")]
                        "keep-recovery" | "discard-recovery" if workspace.view == crate::app::View::Trash && !workspace.is_shared()
                            && !workspace.library_switching && workspace.confirm.is_none()
                            && command.scope.as_deref() == Some(listing_scope(workspace).as_str()) => {
                            if let Some(id) = id {
                                if command.action == "keep-recovery" {
                                    workspace.resolve_offline_recovery(&id, true, window, cx);
                                } else if crate::cloud_sync::offline_recoveries(workspace.store.root(), cx)
                                    .is_ok_and(|rows| rows.iter().any(|(key, _)| key == &id)) {
                                    workspace.confirm = Some(crate::app::Confirm::DiscardOfflineRecovery(id));
                                    cx.notify();
                                }
                            }
                        }
                        "restore" | "purge" | "empty-trash" if !workspace.is_shared() && workspace.view == crate::app::View::Trash => {
                            workspace.confirm = match command.action.as_str() {
                                "restore" => id.map(crate::app::Confirm::Restore),
                                "purge" => id.map(crate::app::Confirm::Purge),
                                _ => Some(crate::app::Confirm::EmptyTrash(workspace.trash.iter().map(|entry| entry.id.clone()).collect())),
                            };
                            cx.notify();
                        }
                        "backup" => mobile_backup(workspace,cx),
                        "restore-backup" => workspace.mobile_choose_backup(window,cx),
                        "reading" | "editing" if workspace.view == crate::app::View::Doc && id.is_some() && id == workspace.current
                            && command.scope.as_deref() == Some(editor_scope(workspace).as_str()) => {
                            workspace.set_mode_from_navigation(command.action == "reading",window,cx);
                        }
                        "toolbar-command" => {
                            if workspace.library_switching || workspace.view != crate::app::View::Doc || id != workspace.current || command.scope.as_deref() != Some(editor_scope(workspace).as_str()) { return; }
                            if let Some(editor) = workspace.editor.as_ref().filter(|ed| ed.read(cx).table_block_open()) {
                                if command.value.as_deref() == Some("database-close") {
                                    editor.update(cx, |ed, cx| ed.close_open_table(window,cx));
                                }
                                return;
                            }
                            if let Some(editor) = workspace.editor.as_ref().filter(|ed| ed.read(cx).board_open()) {
                                if command.value.as_deref() == Some("board-close") { editor.update(cx, |ed, cx| ed.close_mobile_board(window,cx)); }
                                return;
                            }
                            if !matches!(command.value.as_deref(),Some("done" | "objects-index"))
                                && workspace.editor.as_ref().is_none_or(|ed| ed.read(cx).read_only) { return; }
                            match command.value.as_deref() {
                                Some("hide-keyboard") => ffi::gpui_ios_hide_keyboard(ffi::gpui_ios_get_window()),
                                Some("done") => {
                                    if let Some(editor) = &workspace.editor { editor.update(cx,|ed,cx|{ ed.cancel_background_composition(cx); ed.finish_mobile_block_picking(cx); ed.core.clear_block_sel(); ed.hover = None; ed.dismiss_mobile_format(cx); }); }
                                    workspace.flush(cx);
                                    ffi::gpui_ios_hide_keyboard(ffi::gpui_ios_get_window());
                                }
                                Some("objects-index") if workspace.history.is_none() => {
                                    if let Some(editor) = &workspace.editor { editor.update(cx,|ed,cx|ed.present_object_list(cx)); }
                                }
                                Some("edit") => workspace.set_mode(false,window,cx),
                                Some("quick-checklist" | "quick-insert") if crate::cloud_sync::shared::can_edit_in(workspace.store.root(),cx) => {
                                    if command.value.as_deref() == Some("quick-checklist") {
                                        dispatch_editor(workspace,"todo",window,cx);
                                        if workspace.editor.as_ref().is_some_and(|ed|!ed.read(cx).read_only) { gpui_mobile::show_keyboard(); }
                                    }
                                    else if let Some(editor) = &workspace.editor {
                                        editor.update(cx,|ed,cx| { if !ed.read_only { ed.present_insert_controls(cx); } });
                                    }
                                }
                                Some("keyboard") if crate::cloud_sync::shared::can_edit_in(workspace.store.root(),cx) => {
                                    if let Some(editor) = &workspace.editor {
                                        editor.update(cx,|ed,cx| {
                                            if !ed.read_only {
                                                ed.finish_mobile_block_picking(cx);
                                                ed.core.clear_block_sel();
                                                crate::gpui_compat::focus(window,&ed.focus_handle(cx),cx);
                                                gpui_mobile::show_keyboard();
                                                cx.notify();
                                            }
                                        });
                                    }
                                }
                                Some("undo" | "redo" | "bullet" | "todo" | "table") => { if let Some(value) = &command.value { dispatch_editor(workspace,value,window,cx); } }
                                Some(key @ ("insert-table-row" | "insert-table-column" | "open-linked-page" | "edit-link" | "insert-photo" | "insert-file" | "insert-link" | "insert-checklist" | "insert-code")) => {
                                    if let Some(editor) = &workspace.editor { editor.update(cx,|ed,cx|ed.mobile_quick_insert(key,window,cx)); }
                                }
                                Some("table-tools") => {
                                    if let Some(editor) = &workspace.editor { editor.update(cx,|ed,cx| ed.present_table_controls(cx)); }
                                }
                                Some("slash") if crate::cloud_sync::shared::can_edit_in(workspace.store.root(),cx) => {
                                    if let Some(editor) = &workspace.editor {
                                        crate::gpui_compat::focus(window,&editor.read(cx).focus_handle(cx),cx);
                                        editor.update(cx,|ed,cx| ed.toggle_mobile_slash_menu(cx));
                                    }
                                }
                                Some("select-word") if workspace.history.is_none() => {
                                    if let Some(editor) = &workspace.editor { editor.update(cx,|ed,cx| ed.select_word_at_caret(window,cx)); }
                                }
                                Some("select-blocks" | "select-current-block" | "block-range-up" | "block-range-down" | "finish-block-range") if workspace.history.is_none() => {
                                    if let Some(editor) = &workspace.editor {
                                        editor.update(cx, |ed,cx| match command.value.as_deref() {
                                            Some("select-current-block") => {
                                                if let Some((id,_)) = ed.mobile_block_target() {
                                                    ed.begin_mobile_block_picking(Some(id),cx);
                                                    ffi::gpui_ios_hide_keyboard(ffi::gpui_ios_get_window());
                                                }
                                            }
                                            Some("select-blocks") => {
                                                ed.begin_mobile_block_picking(None,cx);
                                                ffi::gpui_ios_hide_keyboard(ffi::gpui_ios_get_window());
                                            }
                                            Some("block-range-up") => ed.move_picked_mobile_blocks(false,window,cx),
                                            Some("block-range-down") => ed.move_picked_mobile_blocks(true,window,cx),
                                            Some("finish-block-range") => ed.finish_mobile_block_picking(cx),
                                            _ => {}
                                        });
                                    }
                                }
                                Some("block-actions") if workspace.history.is_none() => {
                                    if let Some(editor) = &workspace.editor {
                                        editor.update(cx,|ed,cx| {
                                            if let Some((block,_)) = ed.mobile_block_toolbar_target().filter(|(_,selected)| *selected || editor_input_active()) {
                                                ed.present_block_controls(block,cx);
                                            }
                                        });
                                    }
                                }
                                Some("styles" | "insert") if crate::cloud_sync::shared::can_edit_in(workspace.store.root(),cx) => {
                                    if let Some(editor)=&workspace.editor {
                                        crate::gpui_compat::focus(window,&editor.read(cx).focus_handle(cx),cx);
                                        editor.update(cx,|ed,cx| {
                                            if command.value.as_deref()==Some("styles") { ed.present_format_controls(None,cx); }
                                            else { ed.present_insert_controls(cx); }
                                        });
                                    }
                                }
                                _ => {}
                            }
                        }
                        "format" => { if let Some(value) = &command.value { dispatch_editor(workspace,value,window,cx); } }
                        "rename" => {
                            if let (Some(id),Some(value)) = (id,command.value.as_ref()) {
                                let scoped_browser = command.scope.as_deref().is_some();
                                if scoped_browser && (command.scope.as_deref()!=Some(crate::ipad_browser::scope(workspace,cx).as_str())
                                    || workspace.folder_current.as_ref()!=Some(&id) && !workspace.mobile_visible_entries(cx).iter().any(|entry| entry.id == id)) { return; }
                                let value = value.clone();
                                let rename = move |w:&mut crate::app::Workspace,window:&mut Window,cx:&mut Context<crate::app::Workspace>| {
                                    w.start_rename(&id,window,cx);
                                    if let Some(rename) = &w.rename { rename.field.update(cx, |field,cx| field.set_text(&value,cx)); }
                                    w.finish_rename(true,window,cx);
                                };
                                if scoped_browser && workspace.mobile_personal_browser(cx) { workspace.personal_action(window,cx,rename); }
                                else { rename(workspace,window,cx); }
                            }
                        }
                        _ => {}
                        }
                    });
                }
            });
        }
    });
}


unsafe extern "C" {
    fn fei_ios_present_export(path: *const c_char, sharing: bool);
    fn fei_ios_edit_theme(json: *const c_char);
}

pub(crate) fn export_folder() -> anyhow::Result<PathBuf> {
    let path = std::env::temp_dir().join("FeiNotesExports").join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&path)?;
    Ok(path)
}

pub(crate) fn present_export(path: &std::path::Path, sharing: bool) {
    if let Ok(path) = std::ffi::CString::new(path.as_os_str().as_encoded_bytes()) {
        unsafe { fei_ios_present_export(path.as_ptr(),sharing); }
    }
}

pub(crate) fn present_theme_editor(path: &std::path::Path) {
    let request = serde_json::json!({ "path": path, "title": settings::tr("编辑 CSS","Edit CSS"),
        "save": settings::tr("保存","Save"), "cancel": settings::tr("取消","Cancel"),
        "discard": settings::tr("放弃修改","Discard changes"),
        "discardMessage": settings::tr("放弃尚未保存的主题修改？","Discard your unsaved theme changes?"),
        "error": settings::tr("无法保存主题，请重试。","Could not save the theme. Please try again."),
        "changed": settings::tr("主题文件已更新，请关闭后重新打开再编辑。","The theme file changed. Close and reopen it before editing.") });
    if let Ok(json) = std::ffi::CString::new(request.to_string()) { unsafe { fei_ios_edit_theme(json.as_ptr()); } }
}

fn dispatch_editor(workspace: &crate::app::Workspace, name: &str, window: &mut Window, cx: &mut Context<crate::app::Workspace>) {
    use crate::editor::keymap as k;
    if let Some(editor) = &workspace.editor {
        if !matches!(name,"copy"|"select-all") && (editor.read(cx).read_only || !crate::cloud_sync::shared::can_edit_in(&editor.read(cx).library_root,cx)) { return; }
        crate::gpui_compat::focus(window,&editor.read(cx).focus_handle(cx),cx);
        if editor.update(cx,|ed,cx| ed.apply_native_format(name,true,window,cx)) { return; }
    }
    let action: Box<dyn Action> = match name {
        "undo" => Box::new(k::Undo), "redo" => Box::new(k::Redo),
        "copy" => Box::new(k::Copy), "cut" => Box::new(k::Cut), "paste" => Box::new(k::Paste), "select-all" => Box::new(k::SelectAll),
        "divider" => Box::new(k::InsertDivider), "table" => Box::new(k::InsertTable), _ => return,
    };
    if let Some(editor) = &workspace.editor {
        crate::gpui_compat::focus(window,&editor.read(cx).focus_handle(cx),cx);
        window.dispatch_action(action,cx);
        if name == "table" {
            let editor = editor.clone();
            window.on_next_frame(move |_,cx| {
                if !editor.read(cx).read_only && crate::cloud_sync::shared::can_edit_in(&editor.read(cx).library_root,cx) {
                    ffi::gpui_ios_show_keyboard(ffi::gpui_ios_get_window());
                }
            });
        }
    }
}

pub(crate) fn mobile_backup(workspace: &mut crate::app::Workspace, cx: &mut Context<crate::app::Workspace>) {
    #[cfg(feature = "cloudkit-sync")]
    {
        if !workspace.save_before(cx, |workspace,_,cx| mobile_backup(workspace,cx)) { return; }
        let Some(store) = workspace.personal_settings_store(cx) else { return; };
        let root = store.root().to_path_buf();
        let session = crate::store::Store::session_lease(&root);
        cx.spawn(async move |this,cx| {
            let result = cx.background_executor().spawn(async move {
                let _session = session;
                export_folder().and_then(|folder| crate::cloud_sync::backup::create(&root,&folder))
            }).await;
            let _ = this.update(cx, |workspace,cx| match result {
                Ok((path,_)) => present_export(&path,false),
                Err(error) => workspace.show_toast_kind(crate::ui::ToastKind::Error,&error.to_string(),cx),
            });
        }).detach();
    }
}


impl crate::app::Workspace {
    pub(crate) fn mobile_choose_backup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.library_switching { return; }
        let Some(store) = self.personal_settings_store(cx) else { return; };
        let root = store.root().to_path_buf();
        let paths = cx.prompt_for_paths(PathPromptOptions { files: true,directories: false,multiple: false,
            prompt: Some(crate::settings::tr("选择飞记整库文件","Choose a Fei Notes library file").into()) });
        cx.spawn_in(window,async move |this,cx| {
            let Ok(Ok(Some(paths))) = paths.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let current = root.clone();
            let session = crate::store::Store::session_lease(&root);
            let prepared = cx.background_executor().spawn(async move { let _session = session; crate::cloud_sync::backup::prepare(&root,&path) }).await;
            let _ = this.update_in(cx,|workspace,_,cx| {
                if crate::store::Store::root_dir() != current { return; }
                match prepared {
                    Ok(backup) => workspace.confirm = Some(crate::app::Confirm::RestoreLibraryBackup(Box::new(backup))),
                    Err(error) => workspace.show_toast_kind(crate::ui::ToastKind::Error,&error.to_string(),cx),
                }
                cx.notify();
            });
        }).detach();
    }
}
