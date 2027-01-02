//! The header's 编辑 / 阅读 mode switch, the 快捷键 drawer (⌘ + /) and the
//! "?" help button at the bottom right of the page that opens it.

use crate::app::Workspace;
use crate::theme::Theme;
use crate::design::{MenuItem, Popover};
use crate::ui::{TipExt, TitleBarExt, ToastKind};
use gpui::{prelude::FluentBuilder, *};

actions!(workspace, [EditMode, ReadMode, ToggleShortcuts]);

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("ctrl-alt-e", EditMode, None),
        KeyBinding::new("ctrl-alt-v", ReadMode, None),
        KeyBinding::new("cmd-/", ToggleShortcuts, None),
        KeyBinding::new("cmd-alt-n", crate::app::NewDoc, None),
    ]);
}

/// The mode button: 85×32, 16px left of "…" (whose right edge is
/// `MENU_RIGHT` from the window's).
const DRAWER_W: f32 = 314.;

/// 快捷键 rows: icon, description, keys; `None` separates groups.
type Row = Option<(&'static str, &'static str, &'static str)>;

const STANDARD: &[Row] = &[
    // 复制, 剪切, 粘贴 and 全选 are the live rows above (with the user's keys), not repeated here.
    Some(("keyboard", "阅读模式切回编辑", "E")), Some(("keyboard", "逐字扩选", "⇧← / ⇧→")), Some(("keyboard", "逐行扩选", "⇧↑ / ⇧↓")),
    Some(("keyboard", "选到行首 / 行尾", "⌘⇧← / ⌘⇧→")), Some(("keyboard", "选到文档开头 / 结尾", "⌘⇧↑ / ⌘⇧↓")),
];
const MARKDOWN: &[Row] = &[
    Some(("heading-1", "一级标题", "# 空格")),
    Some(("heading-2", "二级标题", "## 空格")),
    Some(("heading-3", "三级标题", "### 空格")),
    Some(("list-ordered", "有序列表", "1. 空格")),
    Some(("list", "无序列表", "- 空格 或 * 空格")),
    Some(("list-todo", "任务列表", "[] 空格")),
    Some(("indent-increase", "增加缩进", "Tab")),
    Some(("indent-decrease", "减少缩进", "Shift + Tab")),
    Some(("quote", "引用", "> 空格")),
    Some(("code", "代码", "`代码`")),
    Some(("braces", "代码块", "``` 空格 或 ``` 代码语言 空格")),
    None,
    Some(("bold", "加粗", "**文字** 空格")),
    Some(("italic", "斜体", "*文字* 空格")),
    Some(("underline", "下划线", "~文字~ 空格")),
    Some(("strikethrough", "删除线", "~~文字~~ 空格")),
    Some(("sigma", "公式", "$$文字$$")),
    Some(("divider", "分隔线", "--- 或 ***")),
];

/// Vim 编辑模式's keys (shown while it is on): (中文, English, keys); `None` separates groups.
/// ⌃ reads as Ctrl off the Mac (`shortcuts::keys`).
const VIM: &[Option<(&str, &str, &str)>] = &[
    Some(("回到普通模式", "Back to Normal mode", "Esc / ⌃[")),
    Some(("在光标前 / 行首插入", "Insert before caret / at line start", "i / I")),
    Some(("在光标后 / 行尾插入", "Append after caret / at line end", "a / A")),
    Some(("在下方 / 上方新起一行", "Open a line below / above", "o / O")),
    Some(("可视 / 整行可视", "Visual / Visual line", "v / V")),
    None,
    Some(("左 / 下 / 上 / 右", "Left / down / up / right", "h / j / k / l")),
    Some(("下一词 / 词尾 / 上一词", "Next word / word end / previous word", "w / e / b")),
    Some(("行首 / 第一个字 / 行尾", "Line start / first character / line end", "0 / ^ / $")),
    Some(("文档开头 / 结尾", "Document start / end", "gg / G")),
    Some(("上一个 / 下一个标题", "Previous / next heading", "[h / ]h")),
    Some(("上一段 / 下一段", "Previous / next paragraph", "{ / }")),
    Some(("向下 / 向上半页", "Half a page down / up", "⌃D / ⌃U")),
    Some(("在行内找字符", "Find a character in the line", "f / F / t / T")),
    Some(("Flash 跳转", "Flash jump", "s")),
    Some(("查找 / 下一个 / 上一个", "Find / next / previous", "/ / n / N")),
    None,
    Some(("删除 / 整行 / 到行尾", "Delete / line / to line end", "d / dd / D")),
    Some(("修改 / 整行 / 到行尾", "Change / line / to line end", "c / cc / C")),
    Some(("复制 / 整行 / 粘贴", "Yank / line / paste", "y / yy / p / P")),
    Some(("缩进 / 减少缩进", "Indent / outdent", ">> / <<")),
    Some(("撤销 / 重做 / 重复", "Undo / redo / repeat", "u / ⌃R / .")),
    Some(("切换大小写 / 合并行", "Toggle case / join lines", "~ / J")),
    Some(("文本对象", "Text objects", "iw / aw / i\" / i(")),
    None,
    Some(("后退 / 前进", "Back / forward", "⌃O / ⌃I")),
    Some(("搜索文档", "Search documents", "Space b")),
    Some(("目录 / 侧栏 / 快捷键", "Outline / sidebar / shortcuts", "Space o / Space e / Space ?")),
];

fn vim_rows() -> Vec<AnyElement> {
    VIM.iter().map(|r| match r {
        None => div().h(px(12.)).into_any_element(),
        Some((zh, en, keys)) => row(crate::settings::tr(zh, en), None, seq(crate::shortcuts::keys(keys))),
    }).collect()
}

fn rows(list: &[Row]) -> Vec<AnyElement> {
    list.iter()
        .map(|r| match r {
            None => div().h(px(12.)).into_any_element(),
            Some((ic, desc, keys)) => row(crate::settings::text(desc), (*ic != "keyboard").then_some(*ic), seq(crate::shortcuts::keys(crate::settings::text(keys)))),
        })
        .collect()
}

/// One line: shadcn's small `Item` without its frame — an optional muted glyph, the action in
/// `text-sm`, its keys on the right.
fn row(title: impl Into<SharedString>, glyph: Option<&'static str>, keys: AnyElement) -> AnyElement {
    let g = crate::design::geo();
    div().min_h(px(32.)).py(px(4.)).flex().items_center().gap(px(g.menu_gap))
        .children(glyph.map(|ic| div().flex_none().child(crate::design::icon(ic, 16., crate::design::color::muted_foreground()))))
        .child(div().flex_1().min_w_0().text_size(px(g.text)).line_height(px(crate::design::text::SM_LINE)).text_color(crate::design::color::foreground()).child(title.into()))
        .child(div().flex_none().max_w(px(150.)).flex().flex_wrap().justify_end().items_center().gap(px(4.)).child(keys))
        .into_any_element()
}

/// A sequence (`# 空格`, `- 空格 或 * 空格`, `⌘C / ⌘X / ⌘V`): each way to type it a `Kbd`, the
/// language's "or" (as the translated string has it) or the / between. The 键盘快捷键 rows
/// go without the keyboard glyph, as the ones above them.
fn seq(keys: &'static str) -> AnyElement {
    const OR: &[&str] = &[" / ", " 或 ", " or ", " o ", " ou ", " または ", " 또는 ", " veya ", " أو "];
    let sep = OR.iter().find(|o| keys.contains(**o)).copied();
    let parts: Vec<&str> = match sep { Some(o) => keys.split(o).collect(), None => vec![keys] };
    let mut d = div().flex().flex_wrap().justify_end().items_center().gap(px(4.));
    for (i, k) in parts.into_iter().enumerate() {
        if i > 0 { d = d.child(div().text_size(px(crate::design::geo().text_xs)).text_color(crate::design::color::muted_foreground()).child(sep.unwrap_or("").trim())); }
        d = d.child(crate::design::Kbd::new(k));
    }
    d.into_any_element()
}

fn caps(key: &str) -> AnyElement {
    if key.is_empty() { return div().text_size(px(crate::design::geo().text_xs)).text_color(crate::design::color::muted_foreground()).child(crate::shortcuts::pretty(key)).into_any_element() }
    crate::design::KbdGroup::new(crate::shortcuts::strokes(key)).into_any_element()
}

/// A section's heading: a group label (`text-xs`, `muted-foreground`, medium), as a menu's.
fn section(title: &'static str) -> Div {
    let g = crate::design::geo();
    div().pb(px(4.)).text_size(px(g.text_xs)).line_height(px(crate::design::text::XS_LINE)).font_weight(FontWeight::SEMIBOLD).text_color(crate::design::color::muted_foreground()).child(title)
}

impl Workspace {
    /// The open document is in 阅读模式.
    pub fn reading(&self) -> bool {
        self.showing_block_authors() || self.current.as_deref().is_some_and(|id| self.reading_document(id))
    }

    pub(crate) fn reading_document(&self, id: &str) -> bool {
        if crate::web_shared_route(id) { return self.store.settings().shared_reading.contains(id); }
        self.entries.iter().find(|e| e.id == id).is_some_and(|e| e.meta.reading)
    }

    #[cfg(all(target_family = "wasm", feature = "web-sync"))]
    pub(crate) fn web_can_switch_shared_mode(&self, cx: &App) -> bool {
        self.preview.is_none() && self.current.as_deref().filter(|id| crate::web_shared_route(id)).is_some_and(|id|
            self.editor.as_ref().is_some_and(|editor| !editor.read(cx).board_file && crate::browser_sync::can_edit(id, &editor.read(cx).core.doc)))
    }

    #[cfg(all(target_family = "wasm", feature = "web-sync"))]
    pub(crate) fn web_shared_mode_button(&self, window: &Window, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        if !crate::settings::feishu() || !self.web_can_switch_shared_mode(cx) { return None; }
        let bounds = self.mode_btn_bounds.clone();
        let label = if self.reading() { crate::settings::tr("阅读", "Read") } else { crate::settings::tr("编辑", "Edit") };
        Some(crate::ui::grouped_toolbar_control(div().id("web-shared-mode").no_drag().relative().flex_none()
            .h(px(crate::ui::header_action_size())).px(px(7.)).gap(px(4.)).flex().items_center().cursor_pointer(),
            8., Theme::fill_hover, Some(Theme::fill_pressed))
            .text_size(px(crate::ui::navigation_font_size())).line_height(px(crate::ui::navigation_line_height()))
            .when(crate::ui::web_compact(), |d| {
                let size = px(crate::ui::compact_navigation_action_size());
                d.min_w(size).h(size).justify_center()
            })
            .child(crate::ui::icon(if self.reading() { "eye-open" } else { "pen-line" }, crate::ui::header_icon_size(), Theme::icon()))
            .when(self.header_action_labels(window), |d| d.child(label))
            .child(canvas(move |b, _, _| bounds.set(Some(b)), |_, _, _, _| {}).absolute().inset_0())
            .tip(label, None)
            .on_click(cx.listener(|w, _, _, cx| {
                w.doc_menu = false;
                w.mode_menu = !w.mode_menu;
                cx.notify();
            })))
    }

    pub fn set_mode(&mut self, reading: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.set_mode_with_focus(reading, true, true, window, cx);
    }

    #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
    pub(crate) fn apply_handoff_mode(&mut self, reading: bool, show_confirmation: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.reading() != reading {
            self.set_mode_with_focus(reading, false, show_confirmation, window, cx);
            if self.reading() != reading { return; }
        }
        // A sync refresh can update the document's metadata while the open
        // editor still has the previous mode. Match both before restoring a caret.
        let Some(editor) = &self.editor else { return; };
        if self.is_shared() {
            let paused = crate::cloud_sync::shared::editing_paused(&self.store, cx);
            let writable = self.sharing_access(cx).is_some_and(|access| access.can_write());
            editor.update(cx, |e, cx| e.set_shared_access(reading, paused, writable, cx));
        } else {
            editor.update(cx, |e, cx| e.set_read_only(reading, cx));
        }
    }

    #[cfg(target_os = "ios")]
    pub(crate) fn set_mode_from_navigation(&mut self, reading: bool, window: &mut Window, cx: &mut Context<Self>) {
        if reading && let Some(ed) = &self.editor { ed.update(cx, |e, cx| e.finish_mobile_board_edit(window, cx)); }
        self.set_mode_with_focus(reading, false, true, window, cx);
    }

    /// Metadata may arrive while the same personal table stays on screen.
    pub(crate) fn reconcile_database_mode(&mut self, reading: bool, cx: &mut Context<Self>) {
        if self.is_shared() || self.preview.is_some() { return; }
        let Some(editor) = self.editor.clone() else { return };
        if !editor.read(cx).personal_database || editor.read(cx).database_reading == reading { return; }
        // A remote preference must not discard the cell being typed locally.
        if reading && !self.flush(cx) { return; }
        editor.update(cx, |e, cx| e.set_read_only(reading, cx));
    }

    fn set_mode_with_focus(&mut self, reading: bool, focus_input: bool, show_confirmation: bool, window: &mut Window, cx: &mut Context<Self>) {
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        if self.is_shared() && (crate::cloud_sync::shared::editing_paused(&self.store, cx)
            || !crate::cloud_sync::shared::access(&self.store, cx).is_some_and(|access| access.can_write())) { return; }
        self.mode_menu = false;
        cx.notify();
        let Some(id) = self.current.clone() else { return };
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        if !crate::browser_sync::writable() || (!reading && self.editor.as_ref().is_some_and(|ed| !crate::browser_sync::can_edit(&id, &ed.read(cx).core.doc))) { return; }
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        if crate::web_shared_route(&id) && !self.web_can_switch_shared_mode(cx) { return; }
        if self.reading() == reading {
            self.reconcile_database_mode(reading, cx);
            return;
        }
        if self.reading_document(&id) != reading {
            // Do not flush the input method's provisional text into the reading snapshot.
            #[cfg(target_os = "macos")]
            if reading && let Some(ed) = &self.editor {
                ed.update(cx, |e, cx| e.cancel_background_composition(cx));
            }
            // The snapshot reading mode keeps must be what is on disk.
            if !self.save_before(cx, move |w, window, cx| w.set_mode_with_focus(reading, focus_input, show_confirmation, window, cx)) {
                return;
            }
            if crate::web_shared_route(&id) {
                let mut settings = self.store.settings();
                if reading { settings.shared_reading.insert(id.clone()); } else { settings.shared_reading.remove(&id); }
                if self.store.save_settings(&settings).is_err() {
                    self.show_toast_kind(ToastKind::Error, crate::settings::tr("无法保存阅读偏好", "Could not save reading preference"), cx);
                    return;
                }
            } else {
                if let Some(e) = self.entries.edit().iter_mut().find(|e| e.id == id) { e.meta.reading = reading; }
                let _ = self.store.update_meta(&id, |m| m.reading = reading);
            }
        }
        self.hide_block_authors(cx);
        if let Some(ed) = &self.editor {
            ed.update(cx, |e, cx| e.set_read_only(reading, cx));
            if focus_input {
                crate::gpui_compat::focus(window, &ed.read(cx).focus_handle(cx), cx);
                #[cfg(target_os = "ios")]
                if !reading { gpui_mobile::show_keyboard(); }
                #[cfg(all(target_family = "wasm", feature = "web-sync"))]
                if !reading { window.request_virtual_keyboard(); }
            }
        }
        if show_confirmation {
            self.show_toast_kind(ToastKind::Info, if reading { crate::settings::text("已切换为阅读模式") } else { crate::settings::text("已切换为编辑模式") }, cx);
        }
    }

    pub fn set_info_row(&mut self, info: crate::store::InfoRow) {
        let Some(id) = self.current.clone() else { return };
        if let Some(e) = self.entries.edit().iter_mut().find(|e| e.id == id) {
            e.meta.info = info;
        }
        let _ = self.store.update_meta(&id, |m| m.info = info);
    }

    pub(crate) fn web_compact_document_mode(&self, _window: &Window, _cx: &mut Context<Self>) -> Option<crate::design::Button> {
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        {
            let cx = _cx;
            let window = _window;
            let editor = self.editor.as_ref()?;
            let state = editor.read(cx);
            if self.preview.is_some() || state.board_open() || state.table_open() || !crate::browser_sync::writable() { return None; }
            if let Some(id) = &self.current {
                if crate::web_shared_route(id) || !crate::browser_sync::can_edit(id, &state.core.doc) { return None; }
            }
            let active = state.focus.is_focused(window) && !state.read_only;
            let label = if active { crate::settings::tr("完成", "Done") } else { crate::settings::tr("编辑", "Edit") };
            let size = px(crate::ui::compact_navigation_action_size());
            Some(crate::design::Button::ghost("compact-web-edit").min_w(size).h(size).text_size(px(crate::ui::navigation_font_size())).label(label)
                .on_mouse_down(MouseButton::Left, |_, window, cx| { window.prevent_default(); cx.stop_propagation(); })
                .on_click(cx.listener(move |w, _, window, cx| {
                    if active {
                        crate::gpui_compat::focus(window, &w.focus, cx);
                    } else if w.reading() {
                        w.set_mode(false, window, cx);
                    } else if let Some(editor) = &w.editor {
                        crate::gpui_compat::focus(window, &editor.read(cx).focus_handle(cx), cx);
                        window.request_virtual_keyboard();
                    }
                    cx.notify();
                })))
        }
        #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
        { None }
    }

    pub(crate) fn document_mode_button(&self, window: &Window, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        if !crate::FEI_NOTES || self.current.is_none() || self.preview.is_some() { return None; }
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        if !crate::browser_sync::writable() || self.current.as_deref().is_some_and(crate::web_shared_route) { return None; }
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        if self.is_shared() && (crate::cloud_sync::shared::editing_paused(&self.store, cx)
            || !crate::cloud_sync::shared::access(&self.store, cx).is_some_and(|access| access.can_write())) { return None; }
        let bounds = self.mode_btn_bounds.clone();
        let (glyph, text) = if self.reading() { ("book-open", crate::settings::tr("阅读", "Read")) }
            else { ("pen-line", crate::settings::tr("编辑", "Edit")) };
        let labels = self.header_action_labels(window);
        let size = px(crate::ui::header_action_size());
        Some(crate::ui::grouped_toolbar_control(div().id("doc-mode").no_drag().relative().flex_none()
            .h(size).min_w(size).flex().items_center().justify_center().gap(px(5.)).cursor_pointer(),
            8., Theme::fill_hover, Some(Theme::fill_pressed))
            .text_size(px(crate::ui::navigation_font_size())).line_height(px(crate::ui::navigation_line_height())).font_weight(gpui::FontWeight::NORMAL)
            .child(crate::ui::toolbar_icon(glyph, crate::ui::header_icon_size()))
            .when(labels, |d| d.px(px(7.)).child(text)
                .child(crate::ui::icon("chevron-down", crate::ui::navigation_icon_size(12.), Theme::icon())))
            .when(!labels && !self.mode_menu, |d| d.tip(text, None))
            .child(canvas(move |b, _, _| bounds.set(Some(b)), |_, _, _, _| {}).absolute().inset_0())
            .on_click(cx.listener(|w, _, _, cx| {
                w.doc_menu = false;
                w.mode_menu = !w.mode_menu;
                cx.notify();
            })))
    }

    /// The mode menu: a native menu with two-line rows (name over a
    /// description); hovering paints the accent, the current mode carries a check.
    pub(crate) fn render_mode_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.mode_menu || self.current.is_none() {
            return None;
        }
        let at = self.mode_btn_bounds.get()?;
        let reading = self.reading();
        let item = |id: &'static str, ic: &'static str, title: &'static str, desc: &'static str, selected: bool, to_reading: bool| {
            MenuItem::new(id).icon(ic).label(crate::settings::label(title)).description(crate::settings::label(desc)).checked(selected)
                .on_click(cx.listener(move |w, _, window, cx| w.set_mode(to_reading, window, cx)))
        };
        let btn = self.mode_btn_bounds.clone();
        let menu = Popover::new("doc-mode-menu")
            .menu()
            .w(px(crate::design::menu_w::MD))
            .on_mouse_down_out(cx.listener(move |w, ev: &MouseDownEvent, _, cx| {
                // The button toggles the menu itself.
                if btn.get().is_none_or(|b| !b.contains(&ev.position)) {
                    w.mode_menu = false;
                    cx.notify();
                }
            }))
            .keyboard(crate::docmenu::on_ws(cx, |w, cx| { w.mode_menu = false; cx.notify(); }))
            .child(item("mode-edit", "pen-line", crate::settings::text("编辑"), crate::settings::text("可编辑文档"), !reading, false))
            .child(item("mode-read", if crate::FEI_NOTES { "book-open" } else { "eye-open" }, crate::settings::text("阅读"),
                if crate::FEI_NOTES { crate::settings::tr("仅查看文档", "View this document") }
                else { crate::settings::tr("仅查看或批注文档", "View or comment on this document") }, reading, true));
        let (pos, corner) = crate::design::hang(at, crate::design::Align::Start, None);
        Some(deferred(anchored().anchor(corner).position(pos).snap_to_window_with_margin(px(crate::design::menu::EDGE)).child(menu.fit(crate::design::room(pos, corner)))).with_priority(2).into_any_element())
    }

    /// The 快捷键 drawer to the right of the page, below the top bar: shadcn's `Sheet` (side
    /// right) — `background`, a `border` on its open side, the title in `font-semibold` beside a
    /// ghost ✕, then the keys in labelled groups split by a `Separator`.
    pub(crate) fn render_shortcuts(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.shortcuts {
            return None;
        }
        let g = crate::design::geo();
        Some(
            div()
                .id("shortcuts")
                .flex_none()
                .w(px(DRAWER_W))
                .h_full()
                .flex()
                .flex_col()
                .border_l_1()
                .border_color(crate::design::color::border())
                .bg(crate::design::color::background())
                .child(
                    div()
                        .flex_none()
                        .h(px(52.))
                        .pl(px(16.))
                        .pr(px(10.))
                        .flex()
                        .items_center()
                        .child(div().flex_1().text_size(px(16.)).line_height(px(24.)).font_weight(FontWeight::SEMIBOLD).text_color(crate::design::color::foreground()).child(crate::settings::tr("快捷键", "Keyboard shortcuts")))
                        .child(crate::design::Button::ghost("shortcuts-close").sized(crate::design::ButtonSize::Sm).icon("x").on_click(cx.listener(|w, _, _, cx| {
                            w.shortcuts = false;
                            cx.notify();
                        }))),
                )
                .child(
                    div()
                        .id("shortcuts-body")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .track_scroll(&crate::design::scroll::handle("shortcuts-body"))
                        .pt(px(4.))
                        .px(px(16.))
                        .pb(px(24.))
                        .child(section(crate::settings::text("键盘快捷键")))
                        .children(crate::shortcuts::rows(cx).into_iter().map(|(_, title, key)| row(title, None, caps(&key))))
                        .children(rows(STANDARD))
                        .child(crate::design::Separator::new().my(px(16.)))
                        .child(section("Markdown"))
                        .child(
                            div()
                                .pb(px(8.))
                                .text_size(px(g.text_xs))
                                .line_height(px(crate::design::text::XS_LINE + 2.))
                                .text_color(crate::design::color::muted_foreground())
                                .child(crate::settings::text("Markdown 是一种快速输入带格式文本的方式，让你书写文档时行云流水，一气呵成，例如输入#空格，即可输入一级标题。")),
                        )
                        .children(rows(MARKDOWN))
                        .when(crate::settings::vim(), |d| d.child(crate::design::Separator::new().my(px(16.))).child(section(crate::settings::tr("Vim 编辑模式", "Vim mode"))).children(vim_rows()))
                        // the shared scrollbar, down to the window's corner (the rows keep 16 from the side: room enough)
                        .child(crate::design::scroll::bar_corners("shortcuts-body", &crate::design::scroll::handle("shortcuts-body"), 0., crate::design::scroll::WINDOW_R)),
                )
                .into_any_element(),
        )
    }

}
