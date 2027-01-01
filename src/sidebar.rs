//! Left pane: document list with search. Rows, sections and footer, sunken:
//! no panel, border or shadow, straight on the window surface (only the note
//! floats). 30pt rows 1pt apart (`ROW_GAP`), selection pill radius 9.

use crate::app::{RowMenu, View, Workspace};
use crate::settings::display_title;
use crate::store::Entry;
use crate::theme::{self, Theme};
use crate::design::{Button, MenuItem, MenuLabel, MenuSeparator, Pointer, Popover, menu};
use crate::ui::{TipExt, TitleBarExt, icon, ui_text};
use gpui::{prelude::FluentBuilder, *};

mod library_navigation;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SidebarSection { Personal, Shared, Pinned, Local }

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SidebarEntry { pub section: SidebarSection, pub id: String }

impl SidebarEntry {
    pub fn new(section: SidebarSection, id: &str) -> Self { Self { section, id: id.into() } }
}

/// Minimum width of a sidebar row menu.
pub(crate) const ROW_MENU_W: f32 = 180.;
const ROW_DIVIDER: f32 = crate::design::menu::SEP_H;
const ROW_ITEMS: usize = 8;
const ROW_DIVIDERS: usize = 2;


/// Sidebar geometry (measured from the window edge), shared by the
/// document sidebar and 设置's: selection pills start 14pt in, every row is
/// 30pt with radius 9, `ROW_GAP` (1) apart, glyphs (18pt) centre at 37pt and
/// labels start at 54pt; groups are 16pt apart, a section header is 34pt
/// (6 above its 28pt label).
pub(crate) const SB_X: f32 = 14.;
pub(crate) const ROW_H: f32 = if crate::design::touch() { 44. } else { 30. };
pub(crate) const ROW_ICON: f32 = if crate::design::touch() { 22. } else { 18. };
pub(crate) const INDENT: f32 = 14.;
pub(crate) const TOP_GAP: f32 = 12.;
pub(crate) const LIST_LIFT: f32 = 4.;
pub(crate) const TOUCH_BUTTON_X: f32 = SB_X + 6. + 10. - crate::design::T.tool_h / 2.;
/// The sidebar button's glyph: a phone's drawer opens and closes on the
/// three bars, the desktop's panel on its show / hide pair.
pub(crate) fn toggle_glyph(_open: bool) -> &'static str {
    if crate::design::touch() { "menu" } else { "sidebar" }
}


pub(crate) fn row_height() -> f32 { ROW_H + theme::navigation_offset() }
pub(crate) const ROW_R: f32 = 9.;
pub(crate) const ROW_GAP: f32 = crate::design::G.sidebar_gap;
pub(crate) fn row_icon() -> f32 { crate::ui::navigation_icon_size(18.) }
pub(crate) fn leading_icon_width() -> f32 { crate::ui::navigation_icon_size(20.) }
pub(crate) const GROUP_GAP: f32 = 16.;
fn action_size() -> f32 { 22. + theme::navigation_offset() }
pub(crate) fn row_action_reserve(two: bool) -> f32 { action_size() * if two { 2. } else { 1. } + if two { 8. } else { 6. } }
pub(crate) fn section_height() -> f32 { 34. + theme::navigation_offset() }
pub(crate) const SECTION_TOP: f32 = 6.;

/// 批量操作 caps at 50 pages.
pub(crate) const BATCH_LIMIT: usize = 50;

pub(crate) fn surface() -> Option<Hsla> { crate::themes::interface_chrome().color("sidebar.bg") }
pub(crate) fn text_color() -> Hsla { crate::themes::interface_chrome().color("sidebar.text").unwrap_or_else(Theme::sidebar_text) }
pub(crate) fn section_color() -> Hsla { crate::themes::interface_chrome().color("sidebar.section").unwrap_or_else(Theme::sidebar_section) }
pub(crate) fn folder_color() -> Hsla { crate::design::color::interface_ink().unwrap_or_else(|| crate::themes::interface().color("sidebar.folder").unwrap_or_else(Theme::icon)) }
pub(crate) fn hover() -> Hsla { crate::themes::interface_chrome().color("sidebar.hover").unwrap_or_else(Theme::sidebar_hover) }
pub(crate) fn selection_fill() -> Hsla { crate::themes::interface_chrome().color("sidebar.selected").unwrap_or_else(Theme::sidebar_selected) }

pub(crate) fn shared_document_badge() -> Stateful<Div> {
    div().id("shared-document-status").flex_none().flex().items_center()
        .child(icon("shared-document", crate::ui::navigation_icon_size(14.), Theme::text_caption()))
        .tip(crate::settings::tr("已共享", "Shared"), None)
}

pub(crate) fn shared_unread_dot() -> Div { div().size(px(6.)).flex_none().rounded_full().bg(crate::design::color::control_fill()) }

#[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
pub(crate) fn row_action_slot() -> Div {
    div().relative().size(px(action_size())).mr(px(4.)).flex_none().flex().items_center().justify_center()
}

pub(crate) fn folder_glyph(entry: &Entry, open: bool, _mark_shared: bool, _cx: &App) -> Option<&'static str> {
    entry.meta.folder.as_ref()?;
    #[cfg(all(target_family = "wasm", feature = "web-sync"))]
    if _mark_shared && entry.meta.share_root.as_ref() == Some(&entry.id) {
        return Some(if open { "folder-shared-open" } else { "folder-shared" });
    }
    #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
    if _mark_shared && (entry.meta.share_root.is_some()
        || _cx.try_global::<crate::cloud_sync::activity::ActivityView>().is_some_and(|view|
            view.0.iter().any(|row| row.room.scope.folder && row.room.scope.note == entry.id))) {
        return Some(if open { "folder-shared-open" } else { "folder-shared" });
    }
    let clipper = entry.meta.clipper_destination && entry.meta.share_root.is_none();
    #[cfg(all(target_os = "macos", feature = "cloudkit-sync"))]
    let clipper = _cx.try_global::<crate::shared_store::SharedStore>()
        .and_then(|store| store.is_clipper_destination(&entry.id)).unwrap_or(clipper);
    if clipper {
        return Some(if open { "clip-inbox-open" } else { "clip-inbox" });
    }
    Some(if open { "folder-open" } else { "folder" })
}

pub(crate) fn web_shared_badge(shared: bool) -> Option<Stateful<Div>> {
    (crate::WEB_LIBRARY && shared).then(|| {
        let size = crate::ui::navigation_icon_size(14.);
        div().id("shared-document-status").relative().flex_none().w(px(size)).h(px(size + 4.))
            .flex().items_center().justify_center().child(icon("shared-document", size, Theme::text_caption()))
            .tip(crate::settings::tr("已共享", "Shared"), None)
    })
}

pub(crate) fn web_entry_badge(entry: &Entry) -> Option<Stateful<Div>> {
    web_shared_badge(entry.meta.folder.is_none() && entry.meta.share_root.is_some())
}

pub(crate) fn web_entry_pin(pinned: bool) -> Option<Div> {
    (crate::WEB_LIBRARY && pinned).then(|| div().flex_none().flex().items_center().child(icon("pin-filled", crate::ui::navigation_icon_size(14.), Theme::pinned())))
}

#[cfg(all(target_family = "wasm", feature = "web-sync"))]
#[derive(Clone)]
struct SidebarOrderDrag { id: String, shared: bool, title: String, glyph: &'static str }

#[cfg(all(target_family = "wasm", feature = "web-sync"))]
impl Render for SidebarOrderDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().h(px(row_height())).w(px(220.)).px(px(8.)).flex().items_center().gap(px(9.)).rounded(px(ROW_R))
            .bg(theme::raised(Theme::bg_body())).shadow(theme::shadow_menu())
            .child(icon(self.glyph, row_icon(), Theme::icon()))
            .child(div().flex_1().min_w_0().truncate().text_size(px(theme::ui_font())).text_color(Theme::text()).child(self.title.clone()))
    }
}

#[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
pub(crate) fn entry_icon(entry: &Entry, open: bool, mark_shared: bool, folder_foreground: Option<Hsla>, cx: &App) -> Div {
    let folder = folder_glyph(entry, open, mark_shared, cx);
    div().size(px(leading_icon_width())).flex_none().flex().items_center().justify_center().relative().map(|d| match &entry.icon {
        _ if let Some(glyph) = folder => d.child(icon(glyph, row_icon(), folder_foreground.unwrap_or_else(folder_color))),
        _ if entry.meta.markdown => d.child(icon("doc-md", row_icon(), Theme::icon())),
        Some(emoji) => d.text_size(px(theme::ui_font())).line_height(px(theme::ui_font() + 7.)).child(emoji.clone()),
        None => d.child(icon("doc", row_icon(), Theme::icon())),
    })
}

/// The footer row: like 主页 (same pill, glyph and label columns) under
/// the footer line, so the bottom corner mirrors the top.
pub(crate) fn footer_row(id: &'static str, glyph: &'static str, label: &'static str) -> crate::design::focus::Focusable {
    crate::design::focus::focusable(div()
        .id(id)
        .h(px(row_height()))
        .pl(px(6.))
        .pr(px(4.))
        .flex()
        .items_center()
        .rounded(px(ROW_R))
        .cursor_default()
        .text_size(px(theme::ui_font()))
        .line_height(px(crate::ui::navigation_line_height()))
        .text_color(text_color())
        .hover(|s| s.bg(hover()))
        .child(div().size(px(leading_icon_width())).flex_none().flex().items_center().justify_center().mr(px(9.)).child(icon(glyph, row_icon(), Theme::icon())))
        .child(label)
        .relative().children(crate::devtools::row_probe(label)), ROW_R)
}

impl Workspace {
    /// The web client's footer row (cloud-sync.md §12), shadcn's NavUser (sidebar-07): the avatar,
    /// the name over the email and ChevronsUpDown, opening a menu with 设置, 账号 and 退出登录;
    /// signed out, one 登录 row, which goes to Google.
    fn account_row(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        use fdl_core::remote::cloud::status::AccountState;
        let who = match &crate::cloud::Cloud::status(cx).account {
            AccountState::SignedIn { email, name, picture } => Some((name.clone(), email.clone(), picture.clone())),
            _ => None,
        };
        let open = self.account_menu.is_some();
        let row = div().id("ft-account").pl(px(6.)).pr(px(4.)).flex().items_center().rounded(px(ROW_R)).cursor_default()
            .text_size(px(theme::ui_font())).text_color(Theme::sidebar_text()).hover(|s| s.bg(Theme::sidebar_hover()))
            .when(open, |d| d.bg(Theme::sidebar_hover()));
        match who {
            Some((name, email, picture)) => {
                let (record, lookup) = (self.more_bounds.clone(), self.more_bounds.clone());
                row.h(px(ACCOUNT_H)).relative()
                    .child(account_who(&name, &email, picture, ACCOUNT_AVATAR))
                    .child(icon("chevrons-up-down", 16., Theme::icon()).flex_none().ml(px(8.)))
                    .child(canvas(move |b, _, _| { record.borrow_mut().insert(ACCOUNT_SLOT.into(), b); }, |_, _, _, _| {}).absolute().inset_0())
                    // The menu's outside-press has closed it on this press already: a press on the row
                    // closes it rather than reopening it. Where it opens comes from the row (`account_menu`).
                    .on_mouse_down(MouseButton::Left, cx.listener(move |w, _: &MouseDownEvent, _, cx| { cx.stop_propagation(); w.account_menu = if open { None } else { lookup.borrow().get(ACCOUNT_SLOT).copied() }; cx.notify(); }))
            }
            // One action, as ChatGPT's or Linear's signed-out sidebars: the whole row is 登录, the
            // person in the avatar's place, so nothing moves when it turns into the account.
            None => row.h(px(ACCOUNT_H)).gap(px(8.)).line_height(px(18.))
                .child(div().size(px(ACCOUNT_AVATAR)).flex_none().flex().items_center().justify_center().child(icon("ft-person", ROW_ICON, Theme::icon())))
                .child(div().flex_1().min_w_0().truncate().font_weight(FontWeight::MEDIUM).child(crate::settings::tr("登录", "Sign in")))
                .on_click(cx.listener(|_, _, _, cx| crate::cloud::Cloud::sign_in(cx))),
        }
    }

    /// The account row's menu, hung off the row's measured bounds (side top, align start, sideOffset 4,
    /// flipped and kept in the window as `hang` does), as wide as the row and no narrower than
    /// shadcn's min-w-56; its label repeats who is signed in.
    fn account_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        use fdl_core::remote::cloud::status::AccountState;
        let b = self.account_menu?;
        let AccountState::SignedIn { email, name, picture } = crate::cloud::Cloud::status(cx).account.clone() else { return None };
        let item = |id: &'static str, label: &'static str| MenuItem::new(id).label(label);
        let menu_h = 2. * crate::design::menu::PAD + ACCOUNT_LABEL_H + 3. * crate::design::menu::row_height() + 2. * ROW_DIVIDER;
        let (pos, corner) = crate::design::hang(b, crate::design::Align::Start, Some(menu_h));
        let menu = Popover::new("account-menu").menu().w(px(f32::from(b.size.width).max(224.)))
            .on_mouse_down_out(cx.listener(|w, _, _, cx| { w.account_menu = None; cx.notify(); }))
            .child(div().h(px(ACCOUNT_LABEL_H)).px(px(4.)).flex().items_center().child(account_who(&name, &email, picture, 32.)))
            .child(MenuSeparator::new())
            .child(item("am-settings", crate::settings::tr("设置", "Settings")).on_click(cx.listener(|w, _, _, cx| { w.account_menu = None; w.show_view(View::Settings, cx); })))
            .child(item("am-account", crate::settings::tr("账号", "Account")).on_click(cx.listener(|w, _, _, cx| { w.account_menu = None; w.open_settings(crate::settings::Page::Sync, cx); cx.notify(); })))
            .child(MenuSeparator::new())
            .child(item("am-sign-out", crate::settings::tr("退出登录", "Sign out")).on_click(cx.listener(|w, _, _, cx| { w.account_menu = None; crate::cloud::Cloud::sign_out(cx); cx.notify(); })));
        Some(deferred(anchored().anchor(corner).position(pos).snap_to_window_with_margin(px(crate::design::menu::EDGE)).child(menu)).with_priority(2).into_any_element())
    }
}

/// The account row's height (NavUser's size lg, h-12, held to the sidebar's scale) and avatar.
const ACCOUNT_H: f32 = 44.;
/// The account row's slot (`footer_slot`): the part of the sidebar's picture kept at the window's bottom.
#[cfg(target_family = "wasm")]
const SNAP_FOOT: f32 = 6. + ACCOUNT_H + 10.;
const ACCOUNT_AVATAR: f32 = 28.;
/// The account menu's label: a 32 avatar, py-1.5 round it.
const ACCOUNT_LABEL_H: f32 = 44.;
const ACCOUNT_SLOT: &str = "account-row";

/// The avatar (the picture, else the initial), and the name over the email (one line when they're
/// the same, or no name): NavUser's `grid text-sm leading-tight`, the email in text-xs.
fn account_who(name: &str, email: &str, picture: Option<String>, avatar: f32) -> Div {
    let shown = if name.is_empty() { email } else { name };
    div().flex_1().min_w_0().flex().items_center().gap(px(8.))
        .child(crate::design::Avatar::new(shown).sized(avatar).picture(picture))
        .child(div().flex_1().min_w_0().flex().flex_col().line_height(px(18.))
            .child(div().truncate().font_weight(FontWeight::MEDIUM).text_color(Theme::text()).child(shown.to_string()))
            .when(!name.is_empty() && name != email, |d| d.child(div().truncate().text_size(px(12.)).line_height(px(16.)).text_color(Theme::text_caption()).child(email.to_string()))))
}

/// The footer's divider and padding around `row`.
pub(crate) fn footer_slot(row: impl IntoElement) -> Div {
    div().pt(px(6.)).pb(px(10.)).px(px(SB_X)).child(row)
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Check {
    Off,
    Partial,
    On,
}

/// The batch checkbox: `design::Checkbox`, with 部分选中 as its indeterminate state.
pub(crate) fn checkbox(state: Check, disabled: bool) -> crate::design::Checkbox {
    crate::design::Checkbox::new(state == Check::On).partial(state == Check::Partial).disabled(disabled)
        .sized_by(theme::navigation_offset())
}

pub(crate) fn batch_check_slot() -> Div {
    div().size(px(leading_icon_width())).flex_none().flex().items_center().justify_center()
}

impl Workspace {
    pub(crate) fn sidebar_selection(&self, folder: bool) -> Hsla {
        if self.sidebar_focused && self.sidebar_window_active {
            if let Some(accent) = crate::design::color::interface_accent() {
                return if folder { accent } else { accent.opacity(0.14) };
            }
            let key = if folder { "sidebar.folder.focused" } else { "sidebar.focused" };
            crate::themes::interface_chrome().color(key).unwrap_or_else(selection_fill)
        } else { selection_fill() }
    }

    pub(crate) fn sidebar_selection_text(&self, folder: bool) -> Hsla {
        if folder && self.sidebar_focused && self.sidebar_window_active {
            if crate::FEI_NOTES { return gpui::white(); }
            crate::themes::interface_chrome().color("sidebar.folder.focused.text").unwrap_or_else(Theme::text)
        } else { Theme::text() }
    }

    pub(crate) fn sidebar_selected_folder_foreground(&self, selected: bool) -> Option<Hsla> {
        (selected && self.sidebar_focused && self.sidebar_window_active).then(|| self.sidebar_selection_text(true))
    }

    /// Sidebar width for the current window: the dragged width, kept between
    /// 268 and min(800, window − 540).
    pub(crate) fn set_sidebar(&mut self,open:bool,cx:&mut Context<Self>) {
        self.sidebar_open=open;
        if crate::settings::prefs().sidebar_closed==open {self.set_pref(|p|p.sidebar_closed = !open,cx);} else {cx.notify();}
    }

    /// The web client keeps a picture of the sidebar for the next visit's first moment (web/boot.js
    /// `quietSnap`): what it shows, hashed, and whether it is at rest now (nothing open or moving,
    /// the pointer elsewhere), so a picture is only taken of the sidebar as the next visit opens it.
    #[cfg(target_family = "wasm")]
    pub(crate) fn note_snap(&self, window: &Window, cx: &App) {
        use std::hash::{Hash, Hasher};
        let w = self.sidebar_w(window);
        let mut h = std::hash::DefaultHasher::new();
        let mut open: Vec<&String> = self.expanded.iter().chain(self.folded_tops.iter()).collect();
        open.sort();
        (self.list_key(), open, &self.current, &self.folder_current, self.view == View::Doc, self.folded, self.sidebar_open, w.to_bits(), theme::dark(), theme::ui_font().to_bits()).hash(&mut h);
        format!("{:?}", crate::cloud::Cloud::status(cx).account).hash(&mut h);
        let size = window.viewport_size();
        let mouse = window.mouse_position();
        let away = !self.sidebar_open || f32::from(mouse.x) > w + 16. || mouse.y < px(0.) || mouse.y > size.height;
        let rest = away && matches!(self.view, View::Doc | View::Folder | View::Default) && self.row_menu.is_none() && self.account_menu.is_none()
            && self.create_menu.is_none() && self.rename.is_none() && self.batch.is_none() && self.folder_drag.active.is_none()
            && self.folder_drag.pins.active.is_none() && !crate::loading::phase(cx).moving();
        crate::web::note_snap(h.finish(), rest, if self.sidebar_open { w } else { 0. }, SNAP_FOOT);
    }

    pub(crate) fn sidebar_w(&self, window: &Window) -> f32 {
        let vw = f32::from(window.viewport_size().width);
        if crate::ui::web_compact() { return vw; }
        if self.drawer(window) { return (vw * 0.8).min(300.); }
        let max = theme::SIDEBAR_MAX.min(vw - theme::SIDEBAR_MIN_CONTENT).max(theme::SIDEBAR_MIN);
        self.sidebar_width.clamp(theme::SIDEBAR_MIN, max)
    }

    fn browsing_tab(&self) -> crate::home::HomeTab {
        #[cfg(all(target_os = "macos", feature = "cloudkit-sync"))]
        { self.library_source_tab() }
        #[cfg(not(all(target_os = "macos", feature = "cloudkit-sync")))]
        { self.home.tab }
    }

    fn enter_library_scope(&mut self, tab: crate::home::HomeTab, window: &mut Window, cx: &mut Context<Self>) {
        self.personal_action(window, cx, move |w, window, cx| {
            w.navigate_home(window, cx);
            if w.view != View::Home { return; }
            w.home.tab = tab;
            w.folder_current = None;
            w.batch = None;
            w.create_menu = None;
            w.home.sort_menu = false;
            #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
            { w.sharing.collection = None; w.sharing.batch = false; }
            #[cfg(all(target_family = "wasm", feature = "web-sync"))]
            crate::browser_sync::action(if tab == crate::home::HomeTab::Shared { "shared" } else { "cancel-shared-return" });
            cx.notify();
        });
    }

    /// A phone (`theme::compact`): the sidebar is a drawer over the note
    /// instead of a column beside it.
    pub(crate) fn drawer(&self, window: &Window) -> bool { !crate::ui::web_compact() && theme::compact(f32::from(window.viewport_size().width)) }

    /// Only a sidebar drawn beside the pane reserves horizontal space.
    pub(crate) fn sidebar_room(&self, window: &Window) -> f32 {
        if !crate::ui::web_compact() && self.sidebar_open && !self.drawer(window) { self.sidebar_w(window) } else { 0. }
    }

    /// The drawer: the sidebar over the note, a scrim behind it that closes it when tapped.
    pub(crate) fn render_drawer(&self, sidebar: AnyElement, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        div().absolute().inset_0()
            .child(div().id("drawer-scrim").absolute().inset_0().bg(crate::design::color::overlay()).occlude()
                .on_mouse_down(MouseButton::Left, cx.listener(|w, _, _, cx| { cx.stop_propagation(); w.sidebar_open = false; cx.notify(); })))
            .child(div().id("drawer").absolute().top_0().left_0().h_full().w(px(self.sidebar_w(window))).flex()
                .bg(Theme::window()).shadow(crate::design::shadow::dialog()).occlude()
                // The window's own press tracking sits behind the scrim: a row's tap opens it here.
                .on_mouse_move(cx.listener(|w, ev: &MouseMoveEvent, window, cx| w.track_sidebar_press(ev, window, cx)))
                .on_mouse_up(MouseButton::Left, cx.listener(|w, _, window, cx| {
                    // A document tapped closes the drawer even when it is the one open.
                    let doc = w.pressed_row().is_some_and(|id| w.entries.iter().any(|e| e.id == id && e.meta.folder.is_none()));
                    w.finish_sidebar_click(window, cx);
                    if doc { w.sidebar_open = false; cx.notify(); }
                }))
                .child(sidebar))
            .into_any_element()
    }

    /// The window's header over the sidebar (macOS Notes): clear of the traffic lights, then
    /// room to drag the window by, and at the sidebar's right end `first` (添加文件夹; 设置's and
    /// 回收站's 返回) and the toggle that hides the sidebar, HEADER_ACTIONS_GAP apart like a folder
    /// page's header buttons. The toggle sits in the same spot in every sidebar; hidden, it waits
    /// by the traffic lights.
    /// Windows and Linux have no traffic lights (their caption buttons are at the right): the
    /// toggle starts the row at the window's left padding, where it also waits with the sidebar
    /// hidden, 添加文件夹 after it, the 更新 pill after that. A phone's drawer has no `first`.
    pub(crate) fn sidebar_header(&self, first: Option<impl IntoElement>, cx: &mut Context<Self>) -> Div {
        let toggle = crate::ui::header_icon("collapse-sidebar", toggle_glyph(true))
            .tip(crate::settings::tr("收起侧栏", "Hide sidebar"), Some(crate::shortcuts::hint("workspace::ToggleSidebar", "⌘ + ⌥ + B")))
            .on_click(cx.listener(|w, _, _, cx| w.set_sidebar(false, cx)));
        let head = div()
            .h(px(crate::app::HEADER_H))
            .mb(px(-LIST_LIFT))
            .flex_none()
            .flex()
            .items_center()
            .title_bar();
        if crate::design::touch() { return head.pl(px(TOUCH_BUTTON_X)).pr(px(SB_X + 4.)).child(div().flex_1())
            .child(div().flex_none().flex().items_center().gap(px(crate::app::HEADER_ACTIONS_GAP)).children(first).child(toggle)); }
        if !theme::traffic_lights() {
            return head.pl(px(theme::traffic_lights_w() + 4.)).pr(px(SB_X + 4.))
                .child(div().flex_none().flex().items_center().gap(px(crate::app::HEADER_ACTIONS_GAP)).child(toggle).children(first))
                .children(crate::settings::update_pill(cx).map(|p| div().ml(px(crate::app::HEADER_ACTIONS_GAP)).flex().child(p)))
                .child(div().flex_1());
        }
        head.pl(px(theme::traffic_lights_w()))
            .pr(px(SB_X + 4.))
            .child(div().flex_1())
            .children(crate::settings::update_pill(cx))
            .child(div().flex_none().flex().items_center().gap(px(crate::app::HEADER_ACTIONS_GAP))
                .children(first)
                .child(toggle))
    }

    pub(crate) fn render_sidebar(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        self.update_sidebar_here();
        self.tree_lit = self.tree_ring(window);
        let entries = self.personal_navigation_entries(cx);
        self.folder_drag.personal_rows = (self.is_shared() || cfg!(any(all(target_os = "macos", feature = "cloudkit-sync"),
            all(target_family = "wasm", feature = "web-sync")))).then(|| entries.clone());
        let mut pinned: Vec<Entry> = entries.iter().filter(|entry| entry.meta.pinned).cloned().collect();
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        pinned.extend(self.shared_sidebar_entries(cx).into_iter().filter(|entry| entry.meta.pinned));
        let mut seen = std::collections::HashSet::new();
        pinned.retain(|entry| seen.insert(entry.id.clone()));
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        let shared_rows = (!crate::cloud_restore::local_only() && !self.sharing.folded).then(|| self.shared_sidebar_entries(cx));
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        let shared_entries = crate::browser_sync::restored_library().is_none().then(crate::browser_sync::shared_entries);
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        let shared_rows = shared_entries.as_deref().filter(|_| !self.web_shared_folded);
        #[cfg(not(any(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync"))))]
        let shared_rows: Option<Vec<Entry>> = None;
        self.sidebar_selection_row = self.resolve_sidebar_entry(&entries, shared_rows.as_deref(), &pinned, cx);
        self.more_bounds.borrow_mut().clear();
        self.settle_sidebar_drop(cx);
        crate::devtools::rows_begin(window);

        let mut web_header = || div()
            .h(px(crate::ui::navigation_height(false)))
            .flex_none()
            .flex()
            .items_center()
            .pl(px(theme::TRAFFIC_LIGHTS_W))
            .pr(px(12.))
            .title_bar()
            .when(crate::WEB_LIBRARY, |d| d.child(div().flex_1().min_w_0().flex().items_center().gap(px(7.))
                .child(img(crate::settings::about_icon()).size(px(crate::ui::navigation_icon_size(25.))).flex_none())
                .child(div().truncate().text_size(px(theme::ui_font())).line_height(px(theme::ui_font() + 7.)).font_weight(FontWeight::SEMIBOLD)
                    .text_color(Theme::text()).child(crate::app_name()))))
            .child(
                crate::ui::navigation_button("collapse-sidebar", if crate::ui::web_compact() { "chevron-left" } else { "panel-left-close" }, 28.)
                    .no_drag()
                    .ml(px(4.))
                    .when(crate::ui::web_compact(), |d| d.size(px(44.)))
                    .tip(crate::settings::tr("收起侧栏", "Hide sidebar"), Some(crate::shortcuts::hint("workspace::ToggleSidebar", "⌘ + ]")))
                    .on_click(cx.listener(|w, _, _, cx| {
                        if crate::ui::web_compact() { w.web_directory_open = false; }
                        else { w.sidebar_open = false; }
                        cx.notify();
                    })),
            )
            .when(!crate::WEB_LIBRARY, |d| d.child(div().flex_1()))
            .children(crate::settings::update_pill(cx));
        let header = if crate::ui::web_compact() {
            web_header()
        } else {
            let add = (!self.drawer(window) && !crate::FEI_NOTES && !self.store.is_session()).then(|| {
                crate::ui::header_icon("sidebar-add-folder", "folder-plus")
                    .on_click(cx.listener(|w, _, window, cx| w.open_folder_dialog(window, cx)))
            });
            self.sidebar_header(add, cx)
        };

        // The icon column is shared with 搜索 and the doc rows.
        let home_on = self.view == View::Home && !self.is_shared();
        let nav = div().flex_none().pt(px(4.)).pb(px(4.)).px(px(SB_X)).child(
            div()
                .id("nav-home")
                .h(px(row_height()))
                .pl(px(6.))
                .pr(px(4.))
                .flex()
                .items_center()
                .rounded(px(ROW_R))
                .cursor_pointer()
                .text_size(px(theme::ui_font()))
                .line_height(px(crate::ui::navigation_line_height()))
                .when(home_on, |d| d.bg(selection_fill()).text_color(Theme::text()))
                .when(!home_on, |d| d.text_color(text_color()).hover(|s| s.bg(hover())))
                .child(
                    // Selected or not, the same outline: the row's fill marks the selection.
                    div().size(px(leading_icon_width())).flex_none().flex().items_center().justify_center().mr(px(9.)).child(icon(
                        "home",
                        row_icon(),
                        Theme::icon(),
                    )),
                )
                .child(crate::settings::tr("主页", "Home"))
                .on_click(cx.listener(|w, _, window, cx| w.navigate_home(window, cx))),
        );
        let library = self.store.is_session() || crate::WEB_LIBRARY;


        // Keep the section headings above the viewport of the personal rows.
        let mut fixed = div().flex_none().flex().flex_col().px(px(SB_X));
        let mut list = div().flex().flex_col().px(px(SB_X)).pb(px(8.));
        let pin_height = window.viewport_size().height / 3.;
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        let group_height = (window.viewport_size().height - px(230.)).max(px(48.));
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        let shared_height = if pinned.is_empty() || self.folded[0] { group_height * 0.62 } else { group_height / 3. };
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        let pin_height = if shared_rows.is_some_and(|rows| !rows.is_empty()) { pin_height.min(group_height / 3.) } else { pin_height };
        // Pinned docs are shortcuts: they stay in 我的文档 too.
        let order = self.home.order_rule();
        if library || crate::FEI_NOTES {
            pinned.sort_by(|a,b| order.cmp(a,b));
        } else {
            pinned = fdl_core::pins::sorted(pinned.iter()).into_iter().cloned().collect();
        }
        if library {
            list=list.child(self.library_groups(window,cx));
        } else {
        if !pinned.is_empty() {
            fixed = fixed.child(self.section(0, crate::settings::text("置顶"), cx));
            if !self.folded[0] {
                let scroll = window.use_keyed_state("sidebar-pinned-scroll", cx, |_, _| ScrollHandle::new()).read(cx).clone();
                let manual_pins = !crate::FEI_NOTES && !self.store.is_session() && !self.is_shared();
                let offsets = if manual_pins {
                    self.pin_offsets(&pinned.iter().map(|entry| entry.id.clone()).collect::<Vec<_>>(), window)
                } else {
                    vec![0.; pinned.len()]
                };
                let mut rows = div().flex().flex_col()
                    .when(manual_pins, |d| d.on_mouse_move(cx.listener(|w, ev: &MouseMoveEvent, window, cx| {
                        w.move_pin_drag(ev.position, ev.pressed_button == Some(MouseButton::Left), window, cx);
                    })).on_mouse_up(MouseButton::Left, cx.listener(|w, _, window, cx| {
                        w.finish_pin_click(window, cx);
                    })));
                for (e, offset) in pinned.into_iter().zip(offsets) {
                    #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
                    if self.shared_list_room(&e.id, cx).is_some() || e.meta.share_root.as_deref().is_some_and(|root| root != e.id) { rows = rows.child(self.shared_shortcut_row(&e, cx)); continue; }
                    let row = self.doc_row(&e, "pinned", 0, cx);
                    rows = if manual_pins { rows.child(self.pin_row(&e.id, offset, row)) } else { rows.child(row) };
                }
                fixed = fixed.child(div().id("sidebar-pinned").max_h(pin_height)
                    .overflow_y_scroll().track_scroll(&scroll).child(rows)
                    .child(crate::design::scroll::bar("sidebar-pinned", &scroll, 0.)));
            }
            fixed = fixed.child(div().h(px(GROUP_GAP - SECTION_TOP)));
        }
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        if !crate::cloud_restore::local_only() && (!library || self.home.shared() || self.is_shared()) { list = list.child(self.shared_sidebar(shared_rows, window, cx)).child(div().h(px(GROUP_GAP - SECTION_TOP))); }
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        if let Some(entries) = shared_entries.filter(|_| self.home.shared()) {
            let header = if self.shared_batch() {
                let tree = crate::tree::Tree::new(&entries);
                let ids = tree.rows(|id| self.expanded.contains(id)).iter().filter(|(e, _)| self.web_batch_eligible(e))
                    .take(BATCH_LIMIT).map(|(e, _)| e.id.clone()).collect();
                self.batch_section(true, ids, cx)
            } else {
                self.section_heading(None, crate::settings::tr("共享文档", "Shared documents"), self.web_shared_folded, false, cx)
                .when(crate::browser_sync::writable() && !entries.is_empty(), |d| d.child(self.section_batch_button(true, cx)))
                .when(crate::browser_sync::writable(), |row| row.child(self.section_add_button(true, cx)))
            };
            fixed = fixed.child(header);
            if !self.web_shared_folded {
                self.web_shared_drag.shared_rows = Some(entries);
                let rows = self.with_sidebar(true, |w| w.render_folder_rows(window, cx));
                fixed = fixed.child(div().id("sidebar-web-shared").max_h(shared_height)
                    .overflow_y_scroll().track_scroll(&self.web_shared_scroll).child(rows)
                    .child(crate::design::scroll::bar("sidebar-web-shared", &self.web_shared_scroll, 0.)));
            }
            fixed = fixed.child(div().h(px(GROUP_GAP - SECTION_TOP)));
        }
        // Dropped from outside with no tree shown to open a slot in: the heading lights.
        // 工作区: one root is headed by its folder's name (W5); several show
        // as rows of the tree under 文件夹; none, a way to open one.
        let roots = self.store.roots();
        if library && (self.home.shared() || self.is_shared()) {
            // This scope has its own folder tree above.
        } else if roots.is_empty() {
            list = list.child(self.empty_sidebar(cx));
        } else {
            let heading = self.section(1, if library { crate::settings::tr("目录", "Contents") } else { crate::settings::text("我的文档") }, cx);
            #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
            { list = list.child(heading); }
            #[cfg(not(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync")))]
            { fixed = fixed.child(heading); }
            list = list.child(self.render_folder_rows(window, cx));
        }
        }
        // The first listing still running: grey rows in place of the tree, fading out over it once it is here.
        let load = if crate::loading::adding(cx) { crate::loading::Phase::Gone } else { crate::loading::phase(cx) };
        if load.loading() { list = div().flex().flex_col().px(px(SB_X)).pb(px(8.)).child(crate::loading::sidebar_rows(load, crate::loading::t(cx))); }
        // The sidebar sits on the window's glass: nothing can cover the rows, so they fade in as the grey ones fade out.
        else if load.moving() { list = div().relative().child(list.opacity(1. - load.cover())).child(crate::loading::sidebar_rows(load, crate::loading::t(cx)).absolute().top_0().left(px(SB_X)).right(px(SB_X))); }
        // The footer holds one row: 设置 (存储管理 and 回收站 live in 设置).
        // The 批量操作 toolbar: ghost icon buttons.
        let footer_btn = |id: &'static str, name: &'static str, tip: &'static str, enabled: bool, on: bool| {
            Button::ghost(id).w(px(36.)).h(px(32.)).icon(if on { format!("{name}-filled") } else { name.to_string() }).selected(on).disabled(!enabled).tip(tip, None)
        };
        let some = self.batch.as_ref().is_some_and(|b| !b.is_empty());
        let copy = some && self.batch_can_copy();
        // 设置; in 设置 the same row reads 返回 (`settings.rs`), so one spot toggles.
        let separate_account = !crate::FEI_NOTES && (crate::cloud::web_client() || crate::cloud::sync_first());
        let settings_footer = (self.batch.is_none() && !separate_account).then(|| {
            let row = footer_row("ft-settings", "settings-gear", crate::settings::tr("设置", "Settings"))
                .on_click(cx.listener(|w, _, window, cx| w.open_global_settings(window, cx)));
            #[cfg(all(target_family = "wasm", feature = "web-sync"))]
            let row = div().flex().items_center().justify_between()
                .gap(px(4.)).child(row).children(self.web_save_indicator(cx));
            footer_slot(row)
        });
        let footer = div()
            .flex_none()
            .flex()
            .flex_col()
            .children(settings_footer)
            .when(self.batch.is_none() && separate_account, |d| {
                d.child(footer_slot(self.account_row(cx))).children(self.account_menu(cx))
            })
            // 批量操作 toolbar: 创建副本 | 移动到 | 删除, minus the cloud ones.
            .when(self.batch.is_some(), |d| {
                d.child(
                    div().h(px(46.)).mx(px(SB_X + 6. + 10. - 18.)).flex().items_center().gap(px(4.))
                        .child(footer_btn("bt-copy", "copy", crate::settings::text("创建副本"), copy, false)
                            .when(copy, |d| d.on_click(cx.listener(|w, _, _, cx| w.batch_copy(cx)))))
                        .when(self.batch_can_move(cx), |d| d.child(footer_btn("bt-move", "folder-input", crate::settings::text("移动到"), some, false).on_click(cx.listener(|w, _, window, cx| w.batch_move(window, cx)))))
                        .children({
                            #[cfg(all(target_family = "wasm", feature = "web-sync"))]
                            { self.shared_batch().then(|| {
                                let leave = self.web_batch_can_leave();
                                footer_btn("bt-leave-shares", "bin", crate::settings::tr("离开所选共享…", "Leave selected shares…"), leave, false)
                                    .when(leave, |d| d.on_click(cx.listener(|w, _, _, cx| w.web_leave_batch(cx))))
                            }) }
                            #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
                            { None::<Stateful<Div>> }
                        })
                        .when(self.batch_can_delete(cx), |d| d.child(footer_btn("bt-delete", "bin", crate::settings::text("删除"), some, false).on_click(cx.listener(|w, _, window, cx| w.ask_batch_delete(window, cx))))),
                )
            });

        div()
            .w(px(self.sidebar_w(window)))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .when_some(surface(), |d, c| d.bg(c))
            .child(header)
            .when(!library, |v| v.child(nav))
            .child(fixed)
            .child(self.sidebar_drop_zone(div().id("doc-list").flex_1().min_h_0().overflow_y_scroll()
                .track_scroll(&self.list_scroll).child(list).child(crate::design::scroll::bar("doc-list", &self.list_scroll, 0.)), cx))
            .when(!self.drawer(window), |d| d.children(crate::changelog::card(cx.listener(|_, _, _, cx| cx.notify()))))
            .child(footer)
            .into_any_element()
    }

    #[cfg(all(target_family = "wasm", feature = "web-sync"))]
    fn web_save_indicator(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        use crate::browser_sync::BrowserSavePhase;
        use crate::settings::tr;
        let (phase, detail) = crate::browser_sync::save_status();
        if detail.is_empty() { return None; }
        let (glyph, label) = match phase {
            BrowserSavePhase::Saved => ("check", tr("已存本机", "Saved locally")),
            BrowserSavePhase::Pending => ("cloud", tr("待同步", "Pending sync")),
            BrowserSavePhase::Synced => ("check", tr("已同步", "Synced")),
            BrowserSavePhase::Saving => ("storage", tr("保存中", "Saving")),
            BrowserSavePhase::Syncing => ("cloud", tr("同步中", "Syncing")),
            BrowserSavePhase::Offline => ("cloud", tr("离线", "Offline")),
            BrowserSavePhase::Failed => ("info", tr("保存失败", "Save failed")),
            BrowserSavePhase::NeedsAttention => ("info", tr("需处理", "Check")),
            BrowserSavePhase::ReadOnly => ("cloud", tr("只读", "Read-only")),
        };
        let color = if matches!(phase, BrowserSavePhase::Failed | BrowserSavePhase::NeedsAttention) { Theme::danger() } else { Theme::text_caption() };
        Some(div().id("web-library-status").flex_none().h(px(row_height())).px(px(6.))
            .flex().items_center().gap(px(5.)).rounded(px(ROW_R)).cursor_pointer()
            .text_size(px(theme::ui_font_small())).text_color(color).hover(|s| s.bg(hover()))
            .tip(detail.as_ref(), None).child(icon(glyph, crate::ui::navigation_icon_size(14.), color)).child(ui_text(label))
            .on_click(cx.listener(|w, _, _, cx| {
                let page = if crate::browser_sync::restored_library().is_some() { crate::settings::Page::Library }
                    else { crate::settings::Page::Cloud };
                w.open_settings(page, cx);
            })))
    }

    #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
    pub(crate) fn shared_sidebar(&mut self, entries: Option<Vec<Entry>>, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let folded = self.sharing.folded;
        let rows = cx.try_global::<crate::cloud_sync::activity::ActivityView>().map(|view| view.0.clone()).unwrap_or_default();
        let header = if self.shared_batch() {
            self.batch_section(true, rows.iter().filter(|row| !row.room.scope.folder).take(BATCH_LIMIT).map(|row| row.room.scope.note.clone()).collect(), cx)
        } else {
            self.section_heading(None, crate::settings::tr("共享文档", "Shared documents"), folded, folded && rows.iter().any(|row| row.unread), cx)
                .child(self.section_batch_button(true, cx)).child(self.section_add_button(true, cx))
        };
        let mut section = div().flex().flex_col().child(header);
        if let Some(entries) = entries { section = section.child(self.render_shared_sidebar_rows(entries, window, cx)); }
        section
    }

    /// Width handle: a 15px hit strip straddling the sidebar edge (6px inside,
    /// 9px over the note's margin). Borderless like the sidebar: only the
    /// cursor changes, and a faint line shows while dragging.
    pub(crate) fn render_resize_handle(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let w = self.sidebar_w(window);
        let dragging = self.sidebar_drag;
        div()
            .id("sidebar-resize")
            .absolute()
            .top_0()
            .bottom_0()
            .left(px(w - 6.))
            .w(px(15.))
            .group("sidebar-resize")
            .cursor(CursorStyle::ResizeLeftRight)
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(px(5.))
                    .w(px(2.))
                    .rounded(px(1.))
                    .when(dragging, |d| d.bg(Theme::primary()))
                    .group_hover("sidebar-resize", |s| s.bg(Theme::primary())),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |ws, _, window, cx| {
                    cx.stop_propagation();
                    ws.sidebar_width = ws.sidebar_w(window);
                    ws.sidebar_drag = true;
                    cx.notify();
                }),
            )
            .into_any_element()
    }

    /// While dragging, a transparent full-window layer keeps the resize cursor
    /// and follows the mouse.
    pub(crate) fn render_resize_overlay(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.sidebar_drag {
            return None;
        }
        let end = |ws: &mut Workspace, cx: &mut Context<Workspace>| {
            ws.sidebar_drag = false;
            let mut s = ws.store.settings();
            s.sidebar_width = Some(ws.sidebar_width);
            let _ = ws.store.save_settings(&s);
            cx.notify();
        };
        Some(
            deferred(
                div()
                    .id("sidebar-resize-overlay")
                    .absolute()
                    .inset_0()
                    .occlude()
                    .cursor(CursorStyle::ResizeLeftRight)
                    .on_mouse_move(cx.listener(move |ws, ev: &MouseMoveEvent, window, cx| {
                        // The release can land before this layer exists.
                        if ev.pressed_button != Some(MouseButton::Left) {
                            return end(ws, cx);
                        }
                        ws.sidebar_width = f32::from(ev.position.x);
                        ws.sidebar_width = ws.sidebar_w(window);
                        cx.notify();
                    }))
                    .on_mouse_up(MouseButton::Left, cx.listener(move |ws, _, _, cx| end(ws, cx)))
                    .on_mouse_up_out(MouseButton::Left, cx.listener(move |ws, _, _, cx| end(ws, cx))),
            )
            .with_priority(4)
            .into_any_element(),
        )
    }

    /// Section header: the title folds the list (an
    /// arrow appears on hover); 我的文档 has "+" and 批量操作 on the right,
    /// laid out so the last one lines up with the rows' "…".
    pub(crate) fn section(&self, idx: usize, title: impl AsRef<str>, cx: &mut Context<Self>) -> Div {
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        let can_create = crate::browser_sync::personal_writable();
        #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
        let can_create = true;
        if idx == 1 && self.batch.is_some() && !self.shared_batch() {
            let ids = self.personal_navigation_entries(cx).into_iter().filter(|e| self.web_batch_eligible(e)).take(BATCH_LIMIT).map(|entry| entry.id).collect();
            return self.batch_section(false, ids, cx);
        }
        if idx == 1 {
            return div().h(px(section_height())).pt(px(SECTION_TOP)).flex()
                .child(div().id("section-library").flex_1().min_w_0().h(px(section_height() - SECTION_TOP - ROW_GAP)).pl(px(8.))
                    .flex().items_center().rounded(px(ROW_R)).cursor_pointer()
                    .relative().children(crate::devtools::row_probe(crate::settings::label(title.as_ref())))
                    .hover(|s| s.bg(hover())).when(self.sidebar_drop.as_ref().is_some_and(|drop| drop.parent.is_none() && drop.slot.is_none()), |d| d.bg(selection_fill()))
                    .text_size(px(theme::ui_font())).line_height(px(theme::ui_font() + 7.)).font_weight(FontWeight::SEMIBOLD)
                    .text_color(section_color()).child(crate::settings::label(title.as_ref()))
                    .on_click(cx.listener(|w,_,window,cx| w.personal_action(window,cx,|w,window,cx| {
                        w.home.tab = crate::home::HomeTab::Recent; w.navigate_home(window,cx);
                    }))))
                .child(self.section_batch_button(false,cx)).child(self.section_add_button(false,cx));
        }
        self.section_heading(Some(idx), title, self.folded[idx], false, cx)
            .when(idx == 1, |row| row.when(self.batch_available(), |row| row.child(self.section_batch_button(false, cx)))
                .when(can_create, |row| row.child(self.section_add_button(false, cx))))
    }

    fn section_heading(&self, idx: Option<usize>, title: impl AsRef<str>, folded: bool, unread: bool, cx: &mut Context<Self>) -> Div {
        let slot = idx.map_or_else(|| "shared".to_string(), |idx| idx.to_string());
        let group = SharedString::from(format!("section-{slot}"));
        let row = div().h(px(section_height())).pl(px(4.)).pt(px(SECTION_TOP)).flex().items_center().group(group.clone());
        row.child(
            div()
                // Keyed by state so the tooltip is rebuilt after a toggle.
                .id(SharedString::from(format!("section-title-{slot}-{folded}")))
                .px(px(4.))
                .h(px(action_size()))
                .flex()
                .items_center()
                .rounded(px(6.))
                .cursor_control()
                .hover(|s| s.bg(Theme::sidebar_hover()))
                .tip(if folded { crate::settings::text("点击展开") } else { crate::settings::text("点击折叠") }, None)
                .child(div().pr(px(4.)).text_size(px(theme::ui_font())).line_height(px(theme::ui_font() + 7.)).font_weight(FontWeight::SEMIBOLD).text_color(section_color()).child(crate::settings::label(title)))
                .child(
                    div()
                        .when(!folded, |d| d.opacity(0.).group_hover(group, |s| s.opacity(1.)))
                        .child(icon(if folded { "chevron-right" } else { "chevron-down" }, crate::ui::navigation_icon_size(10.), Theme::icon())),
                )
                .when(unread, |d| d.child(shared_unread_dot().ml(px(6.))))
                .on_click(cx.listener(move |w, _, _, cx| {
                    if let Some(idx) = idx {
                        w.folded[idx] = !w.folded[idx];
                        if idx == 1 { w.folder_drag.reset(); }
                    }
                    #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
                    if idx.is_none() { w.sharing.folded = !w.sharing.folded; if !w.sharing.folded { w.sharing.sidebar.reset(); } }
                    #[cfg(all(target_family = "wasm", feature = "web-sync"))]
                    if idx.is_none() {
                        w.web_shared_folded = !w.web_shared_folded;
                        w.web_shared_drag.reset();
                    }
                    cx.notify();
                })),
        )
        .child(div().flex_1())
    }

    fn section_trigger(id: &'static str, glyph: &'static str) -> Stateful<Div> {
        div().id(id).flex_none().size(px(action_size())).p(px(3.)).rounded(px(6.)).cursor_pointer()
            .hover(|s| s.bg(hover())).child(icon(glyph, crate::ui::navigation_icon_size(16.), Theme::icon()))
    }

    fn section_batch_button(&self, shared: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        Self::section_trigger(if shared { "shared-section-batch" } else { "section-batch" }, "batch")
            .when(shared, |d| d.ml(px(2.)))
            .tip(crate::settings::text("批量操作"), None).on_click(cx.listener(move |w, _, window, cx| {
                #[cfg(all(target_family = "wasm", feature = "web-sync"))]
                if shared { w.begin_web_shared_batch(cx); return; }
                #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
                if shared {
                    w.batch = Some(vec![]); w.sharing.batch = true; w.sharing.folded = false;
                    if w.view == View::Home { w.home.tab = crate::home::HomeTab::Shared; }
                    w.row_menu = None; cx.notify(); return;
                }
                w.personal_action(window, cx, |w, _, cx| {
                    w.begin_personal_batch(); w.folded[1] = false;
                    if w.view == View::Home { w.home.tab = crate::home::HomeTab::Recent; }
                    w.row_menu = None; cx.notify();
                })
            }))
    }




    #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
    fn section_add_button(&self, shared: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        use crate::folders::CreateTarget;
        let key = if shared { "create-shared-sidebar" } else { "create-sidebar" };
        let target = CreateTarget::PersonalSidebar(None);
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        let target = if shared { CreateTarget::SharedSidebar } else { target };
        let open = self.create_menu.as_ref().is_some_and(|(item, _)| *item == target);
        Self::section_trigger(if shared { "shared-section-add" } else { "section-add" }, "plus")
            .ml(px(2.)).mr(px(4.)).child(self.home.track(key)).when(open, |d| d.bg(selection_fill()))
            .tip(if shared { crate::settings::tr("新建并共享", "Create and share") } else { crate::settings::tr("新建", "New") }, None)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |w, ev: &ClickEvent, _window, cx| {
                let pos = w.home.anchor(key).map_or(ev.position(), |b| point(b.left(), b.bottom() + px(4.)));
                #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
                if shared && w.accept_invitation_open() { w.close_sharing(_window, cx); }
                w.create_menu = (!open).then(|| (target.clone(), pos));
                cx.notify();
            }))
    }

    #[cfg(all(target_family = "wasm", feature = "web-sync"))]
    fn section_add_button(&self, shared: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        use crate::folders::CreateTarget;
        let key = if shared { "accept-sidebar" } else { "create-sidebar" };
        let target = CreateTarget::PersonalSidebar(None);
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        let target = if shared { CreateTarget::SharedSidebar } else { target };
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        let target = if shared { CreateTarget::Shared } else { target };
        let open = self.create_menu.as_ref().is_some_and(|(item, pos)| *item == target && (!crate::WEB_LIBRARY
            || self.home.anchor(key).is_some_and(|b| point(b.left(), b.bottom() + px(4.)) == *pos)));
        Self::section_trigger(if shared { "shared-section-add" } else { "section-add" }, "plus")
            .ml(px(2.)).mr(px(4.)).child(self.home.track(key)).when(open, |d| d.bg(selection_fill()))
            .tip(if shared { crate::settings::tr("新建并共享", "Create and share") } else { crate::settings::tr("新建", "New") }, None)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |w, ev: &ClickEvent, window, cx| {
                let pos = w.home.anchor(key).map_or(ev.position(), |b| point(b.left(), b.bottom() + px(4.)));
                #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
                if shared {
                    if w.accept_invitation_open() { w.close_sharing(window, cx); }
                    w.create_menu = (!open).then_some((CreateTarget::SharedSidebar, pos)); cx.notify(); return;
                }
                #[cfg(all(target_family = "wasm", feature = "web-sync"))]
                if shared { w.create_menu = (!open).then_some((CreateTarget::Shared, pos)); cx.notify(); return; }
                w.personal_action(window, cx, move |w, _, cx| {
                    w.create_menu = (!open).then_some((CreateTarget::PersonalSidebar(None), pos)); cx.notify();
                });
            }))
    }

    /// Check or uncheck a 我的文档 row (entering 批量操作 if needed); false
    /// when the 50-page limit blocks it.
    pub(crate) fn in_batch_scope(&self, id: &str) -> bool {
        if crate::shared_store::top_of_row(id).is_some() { return false; }
        if self.batch.is_none() { return true; }
        self.batch_top.as_ref().is_none_or(|k| self.entries.iter().any(|e| e.id == id && &e.top == k))
    }

    pub(crate) fn toggle_check(&mut self, id: &str, cx: &App) -> bool {
        if self.favorite_batch() && !self.sorted_favorites(cx).iter().any(|e| e.id == id) { return false; }
        if crate::shared_store::root_of_row(id).is_some() { return false; }
        if crate::WEB_LIBRARY && !self.entries.iter().any(|e| e.id == id && self.web_batch_eligible(e)) { return false; }
        if !self.shared_batch() && !self.favorite_batch() { self.folded[1] = false; }
        let sel = self.batch.get_or_insert_with(Vec::new);
        if let Some(i) = sel.iter().position(|x| x == id) {
            sel.remove(i);
        } else if sel.len() < BATCH_LIMIT {
            sel.push(id.to_string());
        } else {
            return false;
        }
        true
    }

    /// The checked rows, in list order.
    fn checked(&self) -> Vec<String> {
        let Some(sel) = &self.batch else { return vec![] };
        self.entries.iter().filter(|e| sel.contains(&e.id) && self.web_batch_eligible(e)).map(|e| e.id.clone()).collect()
    }

    pub(crate) fn batch_can_copy(&self) -> bool {
        !crate::WEB_LIBRARY || self.batch.as_ref().is_none_or(|selected| {
            !self.entries.iter().any(|entry| crate::web_shared_route(&entry.id)
                && entry.meta.folder.is_some() && selected.contains(&entry.id))
        })
    }

    /// 批量创建副本: a "… 副本" of each checked doc; leaves 批量操作.
    pub(crate) fn batch_copy(&mut self, cx: &mut Context<Self>) {
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        {
            if !self.batch_can_copy() { return; }
            let ids = self.checked();
            if !ids.is_empty() { self.copy_web_entries(&ids, cx); }
            return;
        }
        #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
        {
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        let shared_ids = self.batch.as_ref().into_iter().flatten().filter(|id| self.shared_list_room(id, cx).is_some()).cloned().collect::<Vec<_>>();
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        if self.shared_batch() { self.copy_shared_documents(shared_ids, cx); return; }
        let file_before = self.store.track_file_changes();
        let ids = self.checked();
        if ids.is_empty() {
            #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
            self.copy_shared_documents(shared_ids, cx);
            return;
        }
        for id in &ids {
            self.copy_doc(id, cx);
        }
        self.entries.set(self.store.list());
        self.sort();
        self.batch = None;
        self.row_menu = None;
        self.remember_files(file_before, crate::settings::tr("批量创建副本", "Duplicate selection"));
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        if !shared_ids.is_empty() { self.copy_shared_documents(shared_ids, cx); }
        cx.notify();
        }
    }

    pub(crate) fn batch_can_move(&self, cx: &App) -> bool {
        if !self.batch_contains_shared(cx) { return true; }
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        { crate::browser_sync::shared_move_root(&self.checked()).is_some() }
        #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
        false
    }

    pub(crate) fn batch_move(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if crate::WEB_LIBRARY && !self.batch_can_move(cx) { return; }
        let ids = self.checked();
        if !ids.is_empty() {
            self.open_move(ids, window, cx);
        }
    }

    pub(crate) fn ask_batch_delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.batch_can_delete(cx) { return; }
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        if self.batch_contains_shared(cx) { self.confirm_shared_batch_removal(window, cx); return; }
        let _ = window;
        let ids = self.checked();
        if !ids.is_empty() {
            self.prepare_delete(ids, true);
            self.row_menu = None;
            cx.notify();
        }
    }

    fn batch_can_delete(&self, cx: &App) -> bool {
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        if self.batch_contains_shared(cx) {
            return self.shared_batch() && crate::browser_sync::shared_move_root(&self.checked()).is_some();
        }
        let _ = cx;
        true
    }

    fn row_base(&self, e: &Entry, key: &str, cx: &mut Context<Self>) -> Stateful<Div> {
        let id = e.id.clone();
        let personal_menu = self.personal_sidebar_menu_id(e, key);
        let id2 = e.id.clone();
        let stable_menu = cfg!(target_os = "macos") && e.meta.folder.is_some();
        let in_lib = key == "doc";
        let key_is_pin = key == "pinned";
        let web_shared_tree = key == "web-shared";
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        let web_tree_gesture = in_lib && self.batch.is_none()
            && (crate::browser_sync::can_manage(&e.id) || crate::browser_sync::sidebar_shared_drag(e).is_some());
        #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
        let web_tree_gesture = false;
        div()
            .id(SharedString::from(format!("{key}-{}", e.id)))
            .group("doc-row")
            .mb(px(ROW_GAP))
            .rounded(px(ROW_R))
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |w, ev: &MouseDownEvent, window, cx| {
                    if web_shared_tree {
                        w.row_menu = None;
                        if w.batch.is_none() && !w.rename.as_ref().is_some_and(|r| r.id == id) {
                            w.with_sidebar(true, |w| w.arm_folder_drag(&id, ev.position, cx));
                        }
                        cx.notify();
                        return;
                    }
                    if key_is_pin && !crate::FEI_NOTES && !w.store.is_session() && !w.is_shared() {
                        w.arm_pin_drag(&id, ev.position, cx);
                        return;
                    }
                    if !in_lib || crate::WEB_LIBRARY && (!web_tree_gesture || ev.modifiers.shift) {
                        w.row_menu = None; cx.notify(); return;
                    }
                    if w.rename.as_ref().is_some_and(|r| r.id == id) {
                        return;
                    }
                    w.row_menu = None;
                    // In 批量操作 a click checks the row; Shift-click enters it.
                    if w.batch.is_some() || ev.modifiers.shift {
                        let id = id.clone();
                        w.personal_action(window, cx, move |w, _, cx| {
                            if w.shared_batch() { w.begin_personal_batch(); }
                            w.toggle_check(&id, cx);
                            cx.notify();
                        });
                    } else {
                        // The projected personal rows can be pressed while a shared editor stays open.
                        w.folder_drag.tab_press = !w.is_shared() && ev.modifiers.secondary(cx);
                        w.arm_folder_drag(&id, ev.position, cx);
                    }
                }),
            )
            .when(crate::WEB_LIBRARY && in_lib, |d| {
                let id = e.id.clone();
                d.on_click(cx.listener(move |w, ev: &ClickEvent, window, cx| {
                    if w.batch.is_some() || ev.modifiers().shift {
                        if !w.shared_batch() { w.toggle_check(&id, cx); cx.notify(); }
                    } else if !web_tree_gesture { w.sidebar_click(&id, window, cx); }
                }))
            })
            .when(key != "favorite-link" && crate::web_shared_route(&e.id) && (!web_shared_tree || self.batch.is_some()), |d| {
                let id = e.id.clone();
                d.on_click(cx.listener(move |w, _, window, cx| {
                    if w.batch.is_some() { w.toggle_check(&id, cx); cx.notify(); }
                    else {
                        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
                        { w.home.tab = crate::home::HomeTab::Shared; }
                        w.open(&id, window, cx);
                    }
                }))
            })
            .when(key == "favorite-link", |d| { let item=e.id.clone(); d.on_click(cx.listener(move |w,_,window,cx| {
                if w.favorite_batch() { w.toggle_check(&item, cx); cx.notify(); return; }
                let id=item.clone();
                w.personal_action(window,cx,move|w,window,cx|{ w.navigate_home(window,cx); if w.view==View::Home {w.home.tab=crate::home::HomeTab::Starred;w.home_click(&id,window,cx);} });
            })) })
            .when(key == "pinned" && !crate::web_shared_route(&e.id) && (crate::FEI_NOTES || self.store.is_session() || self.is_shared()), |d| { let id = e.id.clone(); d.on_click(cx.listener(move |w, _, window, cx| { w.sidebar_focused = true; w.open_personal_sidebar_item(&id, SidebarSection::Pinned, window, cx); })) })
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |w, ev: &MouseDownEvent, window, cx| {
                    let id2 = id2.clone(); let pos = ev.position;
                    if w.batch.is_none() && let Some(id) = &personal_menu {
                        w.row_menu = Some(RowMenu { id: id.clone(), pos, corner: Anchor::TopLeft, sub: false, batch: false, from: None });
                        w.create_menu = None;
                        cx.notify();
                        return;
                    }
                    if stable_menu {
                        w.row_menu = Some(RowMenu { id: id2, pos, corner: Anchor::TopLeft, sub: false, batch: false, from: None });
                        w.create_menu = None;
                        cx.notify();
                        return;
                    }
                    w.personal_action(window, cx, move |w, _, cx| {
                    let batch = in_lib && w.batch.is_some();
                    if batch && !w.batch.as_ref().is_some_and(|b| b.contains(&id2)) && !w.toggle_check(&id2, cx) {
                        return;
                    }
                    w.row_menu = Some(RowMenu { id: id2.clone(), pos, corner: Anchor::TopLeft, sub: false, batch, from: None });
                    cx.notify();
                    });
                }),
            )
    }

    pub(crate) fn more_button(&self, e: &Entry, key: &str, cx: &mut Context<Self>) -> Stateful<Div> {
        self.more_button_with_status(e, key, None, None, cx)
    }

    fn personal_sidebar_menu_id(&self, entry: &Entry, key: &str) -> Option<String> {
        (cfg!(all(target_os = "macos", feature = "cloudkit-sync")) && self.is_shared() && matches!(key, "doc" | "pinned")).then(|| format!("personal:{}", entry.id))
    }

    fn row_document_action(&mut self, personal: bool, window: &mut Window, cx: &mut Context<Self>, action: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static) {
        if personal {
            self.row_menu = None;
            self.personal_action(window, cx, action);
        } else {
            action(self, window, cx);
        }
    }

    pub(crate) fn document_has_shared_status(&self, entry: &Entry, cx: &App) -> bool {
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        { self.published_document_share(entry, cx) }
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        { let _ = cx; entry.meta.folder.is_none() && entry.meta.share_root.is_some() }
        #[cfg(not(any(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync"))))]
        { let _ = (entry, cx); false }
    }

    pub(crate) fn more_button_with_status(&self, e: &Entry, key: &str, status: Option<Div>, foreground: Option<Hsla>, cx: &mut Context<Self>) -> Stateful<Div> {
        let personal_menu = self.personal_sidebar_menu_id(e, key);
        let id = if key.starts_with("shared") { format!("shared:{}", e.id) } else { personal_menu.clone().unwrap_or_else(|| e.id.clone()) };
        let stable_menu = cfg!(target_os = "macos") && e.meta.folder.is_some();
        let shared = key.starts_with("shared");
        let slot = format!("{key}-{}", e.id);
        let slot2 = slot.clone();
        let record = self.more_bounds.clone();
        let lookup = self.more_bounds.clone();
        let open = self.row_menu.as_ref().is_some_and(|m| m.id == id && m.pos.x < px(0.));
        let status = status.filter(|_| !open);
        let glyph = icon("ellipsis", crate::ui::navigation_icon_size(15.), foreground.unwrap_or_else(Theme::icon));
        let action = if status.is_some() {
            div().flex().items_center().opacity(0.).group_hover("doc-row", |s| s.opacity(1.)).child(glyph).into_any_element()
        } else { glyph.into_any_element() };
        // 我的文档 rows fade their buttons in with the hover wash.
        let reveal = (key == "doc" && !crate::WEB_LIBRARY).then(|| self.folder_drag.reveal(&e.id));
        div()
            .id(SharedString::from(format!("more-{slot}")))
            .size(px(action_size())).flex_none().flex().items_center().justify_center()
            .rounded(px(6.))
            .when(!open, |d| match reveal { Some(a) => d.opacity(a), None => d.opacity(0.).group_hover("doc-row", |s| s.opacity(1.)) })
            .when(open, |d| d.bg(selection_fill()))
            .hover(|s| s.bg(selection_fill()))
            .child(action)
            .when_some(status, |d, status| d.child(div().absolute().inset_0().flex().items_center().justify_center()
                .group_hover("doc-row", |s| s.opacity(0.)).child(status)))
            .child(canvas(move |b, _, _| record.borrow_mut().insert(slot.clone(), b), |_, _, _, _| {}).absolute().inset_0())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |w, ev: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    // The row menu's outside-click handler has already closed it on this press, so
                    // a press on its own button closes it rather than reopening it (see `open`).
                    if open { w.row_menu = None; cx.notify(); return; }
                    // Hang the menu from the button; a negative x marks "from the button".
                    let b = lookup.borrow().get(&slot2).copied();
                    let pos = b.map_or(ev.position, |b| point(-b.left() - px(1.), b.top()));
                    let id = id.clone();
                    if shared || stable_menu || personal_menu.is_some() || id.starts_with("collection-") {
                        w.row_menu = Some(RowMenu { id, pos, corner: Anchor::TopLeft, sub: false, batch: false, from: None });
                        w.create_menu = None;
                        cx.notify();
                    } else {
                        w.personal_action(window, cx, move |w, _, cx| {
                            w.row_menu = Some(RowMenu { id, pos, corner: Anchor::TopLeft, sub: false, batch: false, from: None });
                            w.create_menu = None;
                            cx.notify();
                        });
                    }
                }),
            )
    }

    /// Creation inside a folder: the folder button makes one directly; the plus
    /// opens the same 新建 menu as 我的文档's, hung from the button.
    pub(crate) fn add_button(&self, e: &Entry, key: &str, folder: bool, target: crate::folders::CreateTarget, foreground: Option<Hsla>, cx: &mut Context<Self>) -> Stateful<Div> {
        let slot = format!("add-{key}-{folder}-{}", e.id);
        let (record, lookup) = (self.more_bounds.clone(), self.more_bounds.clone());
        let anchor = |b: Bounds<Pixels>| point(b.left(), b.bottom() + px(4.));
        let open = !folder && self.create_menu.as_ref().is_some_and(|(item, _)| item == &target);
        div()
            .id(SharedString::from(format!("add-{key}-{folder}-{}", e.id)))
            .relative()
            .size(px(action_size()))
            .p(px(3.))
            .flex_none()
            .rounded(px(6.))
            .when(!open, |d| if crate::WEB_LIBRARY || key == "shared-folder" {
                d.opacity(0.).group_hover("doc-row", |s| s.opacity(1.))
            } else { d.opacity(self.folder_drag.reveal(&e.id)) })
            .when(open, |d| d.bg(selection_fill()))
            .hover(|s| s.bg(selection_fill()))
            .child(icon(if folder { "folder-plus" } else { "plus" }, crate::ui::navigation_icon_size(16.), foreground.unwrap_or_else(Theme::icon)))
            .child({ let slot = slot.clone(); canvas(move |b, _, _| { record.borrow_mut().insert(slot.clone(), b); }, |_, _, _, _| {}).absolute().inset_0() })
            .tip(crate::settings::tr(if folder { "新建文件夹" } else { "新建" }, if folder { "New folder" } else { "New" }), None)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |w, ev: &ClickEvent, window, cx| {
                cx.stop_propagation();
                w.row_menu = None;
                let pos = lookup.borrow().get(&slot).copied().map_or(ev.position(), anchor);
                if folder { w.new_folder(target.clone(), None, window, cx); }
                else { w.create_menu = (!open).then(|| (target.clone(), pos)); cx.notify(); }
            }))
    }

    pub(crate) fn open_personal_sidebar_item(&mut self, id: &str, section: SidebarSection, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let origin = SidebarEntry::new(section, id);
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        {
            use crate::cloud_sync::shared::original;
            let personal;
            let entries = if self.is_shared() || cfg!(target_os = "macos") { personal = self.personal_navigation_entries(cx); personal.as_slice() } else { &*self.entries };
            if !entries.iter().any(|entry| entry.id == id) { return false; }
            if let Some(room) = original::owner_room(entries, id)
                && !original::awaiting_publication(&crate::store::Store::root_dir(), &room) {
                if !cfg!(target_os = "macos") && room.scope.folder && entries.iter().any(|entry| entry.id == id && entry.meta.folder.is_some()) {
                    self.expanded.insert(id.to_owned());
                }
                self.navigate_shared_sidebar(room, origin, window, cx);
                return true;
            }
            if self.is_shared() {
                self.navigate_personal_from(View::Doc, Some(id.to_owned()), Some(origin), window, cx);
                return true;
            }
        }
        if !self.try_open(id, window, cx) { return false; }
        self.sidebar_entry = Some(origin);
        cx.notify();
        true
    }

    pub(crate) fn folder_row_actions(&self, entry: &Entry, key: &str, target: Option<crate::folders::CreateTarget>, selected: bool, cx: &mut Context<Self>) -> Div {
        let foreground = self.sidebar_selected_folder_foreground(selected);
        div().absolute().top_0().bottom_0().right_0().flex().items_center()
            .child(self.more_button_with_status(entry, key, None, foreground, cx))
            .when_some(target, |d, target| d.child(self.add_button(entry, key, false, target, foreground, cx).ml(px(2.)).mr(px(4.))))
    }

    pub(crate) fn sidebar_rename(&self, id: &str, section: SidebarSection) -> Option<&crate::app::Rename> {
        self.rename.as_ref().filter(|r| r.id == id && r.sidebar_section.is_none_or(|origin| origin == section))
    }

    pub(crate) fn sidebar_title(&self, e: &Entry, section: SidebarSection, selected: bool, drop_target: bool, cx: &App) -> AnyElement {
        let title=display_title(&e.title);
        let renaming = self.sidebar_rename(&e.id, section).map(|r| r.field.clone());
        match renaming {
            // The field opens with the text exactly where the name was (2 + 1 + 6 = the
            // label's 9): a white well with a thin edge, wrapped in a soft focus ring.
            // The ring is its own 3px band, not a box-shadow, so its corner is drawn at
            // the well's radius + 3 — inner 圆角 + padding = outer 圆角, corners parallel.
            // Both layers overflow without taking layout space, and fade in together.
            Some(field) => {
                let a = self.folder_drag.rename_in(&e.id);
                let r = ROW_R - 2.;
                div()
                    .ml(px(2.))
                    .mr(px(4.))
                    .flex_1()
                    .min_w_0()
                    .h(px(row_height() - 4.))
                    .relative()
                    .child(div().absolute().inset(px(-3.)).rounded(px(r + 3.)).bg(Theme::sidebar_field_ring().opacity(a)))
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .px(px(6.))
                            .flex()
                            .items_center()
                            .rounded(px(r))
                            .bg(crate::theme::raised(Theme::bg_body()).opacity(a))
                            .border_1()
                            .border_color(Theme::sidebar_field_edge().opacity(a))
                            .text_size(px(theme::ui_font()))
                            .child(field),
                    )
                    .into_any_element()
            }
            None => div().id("sidebar-entry-title").relative()
                .pl(px(9.))
                .when(crate::WEB_LIBRARY, crate::gpui_compat::flex_shrink)
                .when(!crate::WEB_LIBRARY, |d| d.flex_1())
                .min_w_0()
                .flex()
                .items_center()
                .text_size(px(theme::ui_font()))
                .line_height(px(row_height()))
                .text_color(if selected { self.sidebar_selection_text(e.meta.folder.is_some()) } else if drop_target { Theme::text() } else { text_color() })
                .when(selected, |d| d.when_some(crate::themes::interface_chrome().num_override("sidebar.selected.weight"), |d, w| d.font_weight(FontWeight(w))))
                .when(crate::WEB_LIBRARY, |d| d.tip(&title, None))
                .child(crate::ui::document_title(&title).child(ui_text(title)))
                .when(e.meta.pinned && (crate::WEB_LIBRARY || section != SidebarSection::Shared || e.meta.parent.is_some()), |d| d.child(icon("pin-filled",crate::ui::navigation_icon_size(12.),Theme::pinned()).ml(px(5.))))
                .when(matches!(section, SidebarSection::Personal | SidebarSection::Pinned) && self.document_has_shared_status(e, cx), |d| {
                    d.child(shared_document_badge().ml(px(6.)))
                })
                .into_any_element(),
        }
    }

    pub(crate) fn doc_row(&self, e: &Entry, key: &str, depth: usize, cx: &mut Context<Self>) -> impl IntoElement {
        let drop_target = self.folder_drop_target(&e.id);
        let section = match key { "pinned" => SidebarSection::Pinned, "local" => SidebarSection::Local,
            "web-shared" => SidebarSection::Shared, _ => SidebarSection::Personal };
        let tree_row = matches!(key, "doc" | "web-shared");
        let note = e.note.as_deref();
        let selected = self.sidebar_row_selected(section, note.unwrap_or(&e.id));
        let folder = e.meta.folder.is_some() && e.note.is_none();
        let lib_batch = self.batch.is_some() && key == "doc";
        let renaming = self.sidebar_rename(&e.id, section).is_some();
        let float = key == "doc" && !lib_batch && !renaming;
        let target = (float && folder).then(|| {
            #[cfg(all(target_os = "macos", feature = "cloudkit-sync"))]
            { self.sidebar_create_target(e) }
            #[cfg(not(all(target_os = "macos", feature = "cloudkit-sync")))]
            { crate::folders::CreateTarget::PersonalSidebar(Some(e.id.clone())) }
        });
        let personal_menu = self.personal_sidebar_menu_id(e, key);
        let menu_open = self.row_menu.as_ref().is_some_and(|m| m.id == personal_menu.as_deref().unwrap_or(&e.id) && !m.batch && m.from.as_deref().is_some_and(|f| f.starts_with("sidebar:")))
            || self.create_menu.as_ref().is_some_and(|(item, _)| target.as_ref() == Some(item));
        let give = if float { row_action_reserve(folder) * if menu_open { 1. } else { self.folder_drag.reveal(&e.id) } } else { 0. };
        let mut title = div().id("sidebar-row-title").flex_1().min_w_0().flex().items_center().mr(px(give))
            .child(self.sidebar_title(e, section, selected, drop_target, cx));
        if !crate::FEI_NOTES && let Some(top) = crate::shared_store::top_of_row(&e.id) {
            use fdl_core::remote::cloud::status::{Phase, SyncState};
            let state = crate::cloud::Cloud::folder(top, cx);
            let hint = state.and_then(crate::cloud::ui::sidebar::tip);
            let downloading = state.is_some_and(|f| matches!(f.state, SyncState::Syncing { phase: Phase::FirstDownload, .. }));
            title = title.when_some(hint, |d, hint| d.tip(&hint, None))
                .when(downloading, |d| d.opacity(0.35 + 0.5 * crate::cloud::ui::mobile::shimmer(0.))
                    .child(canvas(|_, _, _| {}, |_, _, window, _| window.request_animation_frame()).absolute().size_0()))
                .children(self.cloud_mark(top, cx))
                .children(crate::feishu::ui::sidebar_mark(top, cx));
        }
        // 批量操作: 我的文档 rows get a checkbox and lose "…"; checked rows are tinted.
        let batch = self.batch.as_ref().filter(|_| {
            if self.favorite_batch() { key == "favorite-link" && self.web_batch_eligible(e) } else { (key == "doc" && !self.shared_batch() || key == "web-shared") && self.web_batch_eligible(e) }
        });
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        let original_available = !crate::web_shared_route(&e.id) && e.meta.share_root.is_some()
            && crate::browser_sync::owned_original_route(e).is_some();
        #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
        let original_available = false;
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        let can_read_cloud = crate::browser_sync::cloud_cached() && crate::browser_sync::cloud_read_only()
            && crate::browser_sync::cloud_connected() && !e.meta.local();
        #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
        let can_read_cloud = false;
        // Rows with floating actions already render their more button.
        let show_more = !float && !renaming && (key != "doc" || crate::WEB_LIBRARY) && batch.is_none()
            && (self.store.can_manage(&e.id) || crate::web_shared_route(&e.id) || original_available || can_read_cloud);
        let checked = batch.is_some_and(|b| b.contains(&e.id));
        let blocked = batch.is_some_and(|b| !checked && b.len() >= BATCH_LIMIT);
        self.row_base(e, key, cx)
            .h(px(row_height()))
            .w_full()
            .relative()
            .children(crate::devtools::row_probe(display_title(&e.title)))
            .when(tree_row && self.tree_lit.as_deref() == Some(e.id.as_str()), |d| d.child(crate::design::focus::ring(ROW_R)))
            .when(crate::design::touch() && !crate::FEI_NOTES && tree_row && batch.is_none() && !renaming, |d| {
                d.child(self.sidebar_row_hold(&e.id, cx)).child(self.drawer_row_swipe(&e.id, cx))
            })
            .flex()
            .items_center()
            // In 我的文档 the selection pill and the hover wash are drawn under the row (`sidebar_drag.rs`).
            .when(checked || (selected && !tree_row), |d| d.bg(if checked { selection_fill() } else { self.sidebar_selection(folder) }))
            .when(!selected && !checked && !drop_target && !tree_row, |d| d.hover(|s| s.bg(hover())))
            .pl(px(6. + 18. * depth as f32))
            .when(batch.is_some(), |d| {
                d.child(
                    batch_check_slot()
                        .id(SharedString::from(format!("check-{}", e.id)))
                        .mr(px(4.))
                        .when(blocked, |d| d.tip(crate::settings::text("无法选中，选择的页面数已到达上限"), None))
                        .child(checkbox(if checked { Check::On } else { Check::Off }, blocked)),
                )
            })
            .child({
                // A folder with something in it folds from its icon, the way Notion's
                // pages do: hovering the row turns the icon into a chevron (pointing
                // down when open), and a press on it folds instead of opening the page.
                let toggle = e.meta.folder.is_some() && tree_row && !drop_target && self.folder_drag.has_children(&e.id) && batch.is_none();
                let chevron = if toggle { self.folder_drag.reveal(&e.id) } else { 0. };
                let open = self.expanded.contains(&e.id);
                div().id(SharedString::from(format!("sidebar-icon-{key}-{}", e.id))).size(px(leading_icon_width())).flex_none().flex().items_center().justify_center().relative()
                    .when(toggle, |d| {
                        let shared = section == SidebarSection::Shared;
                        d.rounded(px(5.)).hover(|s| s.bg(hover()))
                            .on_mouse_down(MouseButton::Left, cx.listener(move |w, ev: &MouseDownEvent, _, _| {
                                w.with_sidebar(shared, |w| {
                                    w.folder_drag.icon_press = true;
                                    w.folder_drag.icon_alt = ev.modifiers.alt;
                                });
                            }))
                    })
                    .map(|d| match &e.icon {
                    _ if folder => {
                        let s = if tree_row { self.folder_drag.pop(&e.id) } else { 1. };
                        d.child(div().absolute().inset_0().flex().items_center().justify_center().opacity(1. - chevron)
                            .child(icon(if drop_target { "folder-input" } else { folder_glyph(e, open, true, cx).unwrap_or("folder") }, row_icon(), self.sidebar_selected_folder_foreground(selected).unwrap_or_else(folder_color))
                                .with_transformation(Transformation::scale(size(s, s)))))
                        .when(chevron > 0.005, |d| d.child(div().absolute().inset_0().flex().items_center().justify_center().opacity(chevron)
                            .child(icon("disclosure", row_icon(), self.sidebar_selected_folder_foreground(selected).unwrap_or_else(Theme::icon))
                                .with_transformation(Transformation::rotate(radians(if open { std::f32::consts::FRAC_PI_2 } else { 0. }))))))
                    }
                    // A document with children: its own icon, turning into the chevron on hover like a folder's.
                    _ if note.is_some() => {
                        let face = div().absolute().inset_0().flex().items_center().justify_center().opacity(1. - chevron);
                        d.child(match &e.icon {
                            Some(em) if !e.meta.markdown => face.text_size(px(theme::ui_font())).line_height(px(theme::ui_font() + 7.)).child(em.clone()),
                            _ => face.child(icon(crate::search::file_glyph(&e.meta), row_icon(), Theme::icon())),
                        })
                        .when(chevron > 0.005, |d| d.child(div().absolute().inset_0().flex().items_center().justify_center().opacity(chevron)
                            .child(icon("disclosure", row_icon(), Theme::icon())
                                .with_transformation(Transformation::rotate(radians(if open { std::f32::consts::FRAC_PI_2 } else { 0. }))))))
                    }
                    _ if e.meta.named_by_file() => d.child(icon(crate::search::file_glyph(&e.meta), row_icon(), Theme::icon())),
                    Some(em) => d.text_size(px(theme::ui_font())).line_height(px(theme::ui_font() + 7.)).child(em.clone()),
                    None => d.child(icon("doc", row_icon(), Theme::icon())),
                })
            })
            .child(title)
            // Both sidebar sections share the folder's ellipsis and single creation menu.
            .when(float && folder, |d| d.child(self.folder_row_actions(e, key, target.filter(|target| self.can_create_folder(target, cx)), selected, cx)))
            .when(float && !folder, |d| d.child(div().absolute().top_0().bottom_0().right_0().flex().items_center()
                .child(self.more_button(e, key, cx))))
            .when(show_more, |d| d.child(self.more_button(e, key, cx)))
    }

    pub(crate) fn render_row_menu(&self, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(mut m) = self.row_menu.clone() else { return vec![] };
        // Showing a menu on the personal projection must not replace the live shared editor.
        let personal_sidebar = m.id.starts_with("personal:");
        if let Some(id) = m.id.strip_prefix("personal:") { m.id = id.to_owned(); }
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        {
            let shared_id = m.id.strip_prefix("shared:").unwrap_or(&m.id);
            #[cfg(target_os = "macos")]
            if !m.batch && let Some((room, _)) = self.shared_folder_context(shared_id, cx)
                && shared_id != room.scope.note {
                let section = if m.id.starts_with("shared:") || room.scope.owner.is_some() { SidebarSection::Shared } else { SidebarSection::Personal };
                return self.shared_nested_folder_menu(&m, room, SidebarEntry::new(section, shared_id), window, cx);
            }
            if self.shared_list_room(shared_id, cx).is_some() {
                let mut menu = m.clone();
                menu.id = shared_id.to_owned();
                let section = if m.id.starts_with("shared:") || (!personal_sidebar && self.home.shared()) { SidebarSection::Shared } else { SidebarSection::Personal };
                return self.shared_row_menu(menu, section, window, cx);
            }
            #[cfg(target_os = "macos")]
            if !m.batch && let Some(room) = self.shared_child_room(shared_id, cx) {
                let section = if m.id.starts_with("shared:") || (!personal_sidebar && self.home.shared()) || room.scope.owner.is_some() {
                    SidebarSection::Shared
                } else { SidebarSection::Personal };
                return self.shared_child_row_menu(&m, room, SidebarEntry::new(section, shared_id), window, cx);
            }
            #[cfg(target_os = "ios")]
            if (m.id.starts_with("shared:") || !self.is_shared()) && let Some(room) = self.shared_child_room(shared_id, cx) {
                return self.shared_child_row_menu(&m, shared_id, room, cx);
            }
        }
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        {
            if !crate::browser_sync::writable() { return self.render_web_read_only_menu(m, window, cx); }
            if crate::web_shared_route(&m.id) && !m.batch { return self.render_web_shared_menu(m, window, cx); }
        }
        if let Some(key) = crate::shared_store::root_of_row(&m.id).map(str::to_string) { return self.top_row_menu(&key, m, cx); }
        if !m.batch && self.entries.iter().any(|e| e.id == m.id && e.meta.folder.is_some() && e.note.is_none()) { return self.folder_row_menu(m, cx); }
        // A document with children (a folder with a 正文, #357): the document's menu, its
        // file for what concerns the page, the folder for 移动到, 重命名 and 删除.
        let personal_entry = if personal_sidebar {
            let Some(entry) = self.folder_drag.personal_rows.iter().flatten().find(|e| e.id == m.id) else { return vec![]; };
            Some(entry)
        } else { None };
        let doc = personal_entry.map_or_else(|| self.note_or(&m.id), |entry| entry.note.clone().unwrap_or_else(|| entry.id.clone()));
        let child = !m.batch && personal_entry.map_or_else(|| self.takes_children(&m.id), |entry| {
            entry.note.is_some() || !entry.meta.local() && entry.meta.kind.is_doc()
                && cx.global::<crate::shared_store::SharedStore>().can_have_children(&m.id)
        });
        let item = |id: &'static str, icon: &'static str, label: &'static str| {
            MenuItem::new(id).icon(icon).label(crate::settings::label(label))
        };
        let divider = MenuSeparator::new;
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        if m.id.starts_with("collection-") {
            let rename = m.id.clone(); let remove = rename.clone();
            let pos = if m.pos.x < px(0.) { point(-m.pos.x, m.pos.y + px(action_size())) } else { m.pos };
            return vec![deferred(anchored().anchor(m.corner).position(pos).snap_to_window_with_margin(px(8.)).child(Popover::new("private-folder-menu").menu().fit(crate::design::room(pos, m.corner)).min_w(px(180.))
                .on_mouse_down_out(cx.listener(|w, _, _, cx| { w.row_menu = None; cx.notify(); }))
                .child(item("private-folder-rename", "square-pen", crate::settings::tr("重命名", "Rename")).on_click(cx.listener(move |w, _, window, cx| { w.row_menu = None; w.rename_collection(rename.clone(), window, cx); })))
                .child(divider())
                .child(item("private-folder-remove", "folder", crate::settings::tr("移除分类并保留文档", "Remove folder, keep items")).on_click(cx.listener(move |w, _, _, cx| w.remove_collection(&remove, cx))))))
                .with_priority(2).into_any_element()];
        }
        if !m.batch && self.entries.iter().chain(self.folder_drag.personal_rows.iter().flatten())
            .any(|e| e.id == m.id && e.meta.folder.is_some()) { return self.folder_row_menu(m, cx); }
        let Some(entry) = personal_entry.or_else(|| self.entries.iter().find(|e| e.id == m.id)) else { return vec![] };
        let (pinned, starred) = (entry.meta.pinned, entry.meta.starred > 0);
        // A standalone data table exports CSV from its table view, not as a document.
        let document_export = entry.meta.kind != crate::store::DocKind::Table;
        let board = entry.meta.kind == crate::store::DocKind::Board;
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        let (pinned, starred) = self.shared_child_marks(&m.id,cx).map_or((pinned,starred), |(pin,star)| (pin,star>0));
        if m.batch {
            // Right-click in 批量操作: the batch menu minus 添加快捷方式到, 转移所有权.
            let n = self.batch.as_ref().map_or(0, |b| b.len());
            let menu = Popover::new("batch-menu")
                .menu()
                .min_w(px(menu::width_for_font(ROW_MENU_W)))
                .on_mouse_down_out(cx.listener(|w, _, _, cx| {
                    w.row_menu = None;
                    cx.notify();
                }))
                .keyboard(crate::docmenu::on_ws(cx, |w, cx| { w.row_menu = None; cx.notify(); }))
                .child(MenuLabel::new(crate::localized_format!("已选 {n} 项", "Selected: {n}")))
                .child(item("bm-copy", "copy", crate::settings::text("创建副本")).on_click(cx.listener(|w, _, _, cx| w.batch_copy(cx))))
                .when(self.batch_can_move(cx), |d| d.child(item("bm-move", "folder-input", crate::settings::text("移动到")).on_click(cx.listener(|w, _, window, cx| w.batch_move(window, cx)))))
                .when(self.batch_can_delete(cx), |d| d.child(
                    item("bm-delete", "bin", crate::settings::text("删除")).on_click(cx.listener(|w, _, window, cx| w.ask_batch_delete(window, cx)))));
            return vec![
                deferred(anchored().anchor(m.corner).position(m.pos).snap_to_window_with_margin(px(8.)).child(menu.fit(crate::design::room(m.pos, m.corner))))
                    .with_priority(2)
                    .into_any_element(),
            ];
        }
        let (dup, mv, pin, star, ren, del) = (doc.clone(), m.id.clone(), doc.clone(), doc.clone(), m.id.clone(), m.id.clone());
        let new_window = doc.clone();
        let sub_doc = m.id.clone();
        let store = if personal_sidebar { cx.global::<crate::shared_store::SharedStore>() } else { &self.store };
        let path_id = doc.clone();
        let has_file = store.file_path(&path_id).is_some();
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        let share_row = (personal_sidebar || !self.is_shared()) && self.personal_row_can_share(&m.id, cx);
        #[cfg(not(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync")))]
        let share_row = false;
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        let link_row = self.object_link_available(cx);
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        let link_row = crate::browser_sync::cloud_connected();
        #[cfg(not(any(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"),
            all(target_family = "wasm", feature = "web-sync"))))]
        let link_row = false;
        // Keep the rendered width available for the long-translation regression (#225).
        let menu_w_record = self.row_menu_w.clone();
        let tab_id = doc.clone();
        let side_id = doc.clone();
        let can_open_pane = !personal_sidebar && !self.is_shared() && self.tabs_on();
        let menu = Popover::new("row-menu").menu().min_w(px(menu::width_for_font(ROW_MENU_W)))
            .child(canvas(move |b, _, _| menu_w_record.set(Some(f32::from(b.size.width))), |_, _, _, _| {}).absolute().left_0().right_0().top(relative(0.5)).h_0())
            .on_mouse_down_out(cx.listener(Self::dismiss_row_menu))
            .keyboard(crate::docmenu::on_ws(cx, |w, cx| { w.row_menu = None; cx.notify(); }))
            .when(child, |d| d.child(
                item("rm-child", "plus", crate::settings::tr("新建子文档", "New child page"))
                    .on_hover(cx.listener(Self::close_row_download))
                    .on_click(cx.listener(move |w, _, window, cx| {
                        let id = sub_doc.clone();
                        w.row_document_action(personal_sidebar, window, cx, move |w, window, cx| { w.row_menu = None; w.new_child(&id, window, cx); });
                    })),
            ))
            .when(can_open_pane, |d| d
                .child(item("rm-tab", "plus", crate::settings::tr("在新标签页中打开", "Open in New Tab"))
                    .on_hover(cx.listener(Self::close_row_download))
                    .on_click(cx.listener(move |w, _, window, cx| {
                        w.row_menu = None;
                        w.open_in_new_tab(&tab_id, true, window, cx);
                    })))
                .child(item("rm-side", "page-width", crate::settings::tr("在右侧打开", "Open to the Side"))
                    .on_hover(cx.listener(Self::close_row_download))
                    .on_click(cx.listener(move |w, _, window, cx| {
                        w.row_menu = None;
                        w.open_to_side(&side_id, window, cx);
                    }))))
            .when(!crate::WEB_LIBRARY, |d| d.child(
                item("rm-window", "copy", crate::settings::text("在新窗口中打开"))
                    .on_hover(cx.listener(Self::close_row_download))
                    .on_click(cx.listener(move |w, _, window, cx| {
                        w.open_in_new_window(new_window.clone(), window, cx);
                    })),
            ))
            .children({
                #[cfg(all(target_family = "wasm", feature = "web-sync"))]
                {
                    let id = doc.clone();
                    link_row.then(|| item("rm-new-tab", "copy", crate::settings::tr("在新标签页中打开", "Open in new tab"))
                        .on_hover(cx.listener(Self::close_row_download))
                        .on_click(cx.listener(move |w, _, _, cx| {
                            w.row_menu = None;
                            crate::browser_sync::open_object_tab(&id);
                            cx.notify();
                        })))
                }
                #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
                { None::<MenuItem> }
            })
            .child(
                item("rm-copy", "copy", crate::settings::text("创建副本"))
                    .on_hover(cx.listener(Self::close_row_download))
                    .on_click(cx.listener(move |w, _, window, cx| {
                        let id = dup.clone();
                        w.row_document_action(personal_sidebar, window, cx, move |w, window, cx| w.duplicate_doc(&id, window, cx));
                    })),
            )
            .child(
                item("rm-move", "folder-input", crate::settings::text("移动到"))
                    .on_hover(cx.listener(Self::close_row_download))
                    .on_click(cx.listener(move |w, _, window, cx| {
                        let id = mv.clone();
                        w.row_document_action(personal_sidebar, window, cx, move |w, window, cx| w.open_move(vec![id], window, cx));
                    })),
            )
            .children((!crate::FEI_NOTES && !self.store.is_session()).then(|| {
                crate::copy_path::items(&m.id, true, cx).into_iter()
                    .map(|item| item.on_hover(cx.listener(Self::close_row_download))).collect::<Vec<_>>()
            }).into_iter().flatten())
            .when(crate::FEI_NOTES && has_file, |d| d.child(
                item("rm-path", "copy", crate::settings::text("复制文件地址"))
                    .on_hover(cx.listener(Self::close_row_download))
                    .on_click(cx.listener(move |w, _, _, cx| {
                        w.row_menu = None;
                        let store = if personal_sidebar { cx.global::<crate::shared_store::SharedStore>() } else { &w.store };
                        if let Some(path) = store.file_path(&path_id) {
                            cx.write_to_clipboard(ClipboardItem::new_string(path.display().to_string()));
                            w.show_toast(crate::settings::text("已复制文件地址"), cx);
                        }
                        cx.notify();
                    })),
            ))
            .child(
                item("rm-pin", if pinned { "pin-off" } else { "pin" }, if pinned { crate::settings::text("从“置顶”移除") } else { crate::settings::text("添加到“置顶”") })
                    .when(cfg!(feature = "devtools"), |d| d.relative().child(self.home.track("qa-personal-row-pin")))
                    .on_hover(cx.listener(Self::close_row_download))
                    .on_click(cx.listener(move |w, _, window, cx| {
                        let id = pin.clone();
                        w.row_document_action(personal_sidebar, window, cx, move |w, _, cx| w.toggle_pin(&id, cx));
                    })),
            )
            .child(
                item("rm-star", if starred { "star-off" } else { "star" }, if starred { crate::settings::text("取消收藏") } else { crate::settings::tr("收藏", "Add to favorites") })
                    .on_hover(cx.listener(Self::close_row_download))
                    .on_click(cx.listener(move |w, _, window, cx| {
                        let id = star.clone();
                        w.row_document_action(personal_sidebar, window, cx, move |w, _, cx| w.toggle_star(&id, cx));
                    })),
            )
            .child(divider())
            .when(document_export, |d| d.child(item("rm-download", "export", if crate::FEI_NOTES { crate::docmenu::export_title(board) } else { crate::settings::text("下载") })
                .relative().child(self.home.track("row-download-anchor")).submenu(true).open(m.sub)
                .on_hover(cx.listener(Self::open_row_download))
                .on_click(cx.listener(|w, _, _, cx| {
                    if let Some(menu) = w.row_menu.as_mut() { menu.sub = true; cx.notify(); }
                }))))
            .child(
                item("rm-rename", "square-pen", crate::settings::text("重命名"))
                    .on_hover(cx.listener(Self::close_row_download))
                    .on_click(cx.listener(move |w, _, window, cx| {
                        let id = ren.clone();
                        w.row_document_action(personal_sidebar, window, cx, move |w, window, cx| w.start_rename(&id, window, cx));
                    })),
            )
            .when(share_row || link_row, |d| d.child(divider()))
            .map(|d| {
                #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
                {
                    let target = m.id.clone();
                    d.when(share_row, |d| d.child(item("rm-share", "share", if board { crate::settings::tr("共享画板", "Share board") } else { crate::settings::tr("共享文档", "Share document") })
                        .on_hover(cx.listener(Self::close_row_download)).on_click(cx.listener(move |w, _, window, cx| {
                            w.row_menu = None;
                            let id = target.clone();
                            w.row_document_action(personal_sidebar, window, cx, move |w, window, cx| w.create_shared_note(&id, window, cx));
                        }))))
                }
                #[cfg(not(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync")))]
                d
            })
            .children({
                #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
                {
                    let target = doc.to_owned();
                    link_row.then(|| item("rm-copy-object-link", "copy", crate::settings::tr("复制链接", "Copy Link"))
                        .on_hover(cx.listener(Self::close_row_download))
                        .on_click(cx.listener(move |w, _, _, cx| w.copy_object_link(&target, None, personal_sidebar || !w.is_shared(), cx))))
                }
                #[cfg(all(target_family = "wasm", feature = "web-sync"))]
                {
                    let id = doc.clone();
                    link_row.then(|| item("rm-web-copy-object-link", "copy", crate::settings::tr("复制链接", "Copy Link"))
                        .on_hover(cx.listener(Self::close_row_download))
                        .on_click(cx.listener(move |w, _, _, cx| {
                            w.row_menu = None;
                            crate::browser_sync::copy_object_link(&id);
                            cx.notify();
                        })))
                }
                #[cfg(not(any(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"),
                    all(target_family = "wasm", feature = "web-sync"))))]
                { None::<MenuItem> }
            })
            .child(divider())
            .child(
                item("rm-del", "bin", crate::settings::text("删除")).destructive(true)
                    .on_hover(cx.listener(Self::close_row_download))
                    .on_click(cx.listener(move |w, _, window, cx| {
                        let id = del.clone();
                        w.row_document_action(personal_sidebar, window, cx, move |w, _, cx| w.ask_delete(&id, cx));
                    })),
            );
        let vh = f32::from(window.viewport_size().height);
        let items = ROW_ITEMS - usize::from(!document_export) + [child, has_file, share_row, link_row].into_iter().filter(|shown| *shown).count();
        let menu_h = crate::design::menu::PAD * 2. + crate::design::menu::row_height() * items as f32
            + crate::design::menu::SEP_H * (ROW_DIVIDERS + usize::from(share_row || link_row)) as f32;
        // From the "…" button: hang 2px below it, or sit 2px above it when
        // there's no room below. From a right-click: at the pointer.
        let (origin, corner) = if m.pos.x < px(0.) {
            let (left, top) = (-m.pos.x, f32::from(m.pos.y));
            if top + 20. + 2. + menu_h > vh - 8. {
                (point(left, px(top - 2.)), Anchor::BottomLeft)
            } else {
                (point(left, px(top + 22.)), Anchor::TopLeft)
            }
        } else {
            (m.pos, m.corner)
        };
        // An anchored row menu can slide up to fit the window. Limiting it to
        // the space below a click near the bottom can leave just two rows.
        let room = if crate::FEI_MAC || crate::WEB_LIBRARY { (vh - 16.).max(crate::design::menu::row_height()) }
            else { crate::design::room(origin, corner) };
        let mut out = vec![deferred(anchored().anchor(corner).position(origin).snap_to_window_with_margin(px(8.)).child(menu.fit(room)))
            .with_priority(2).into_any_element()];
        out.extend(self.row_download_submenu(document_export && m.sub, window, cx, move |w, format, window, cx| {
            let id = doc.clone();
            w.row_document_action(personal_sidebar, window, cx, move |w, window, cx| format.export(w, &id, window, cx));
        }));
        out
    }

    #[cfg(all(target_family = "wasm", feature = "web-sync"))]
    fn render_web_read_only_menu(&self, menu: RowMenu, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        use crate::settings::tr;
        let Some(entry) = self.entries.iter().find(|entry| entry.id == menu.id && !entry.meta.local()) else { return vec![]; };
        if crate::browser_sync::is_collection(&entry.id) { return vec![]; }
        let scope = crate::browser_shared::route_scope(&entry.id);
        let connected = crate::browser_sync::cloud_connected();
        let document = entry.meta.folder.is_none() && entry.meta.kind != crate::store::DocKind::Board;
        if !document && scope.is_none() && !connected { return vec![]; }
        let open_tab = document && connected;
        let row_anchor = if menu.pos.x < px(0.) { point(-menu.pos.x, menu.pos.y + px(action_size())) } else { menu.pos };
        let sub_bounds = self.row_sub_bounds.clone();
        let viewport = window.viewport_size();
        let available_width = (viewport.width - px(16.)).max(px(1.));
        let menu_width = px(menu::width_for_font(190.)).min(available_width);
        let item = |id: &'static str, glyph: &'static str, label: &'static str| crate::design::MenuItem::new(id).icon(glyph).label(label);
        let close_sub = || cx.listener(|w, hovered: &bool, _, cx| {
            if *hovered && let Some(row) = &mut w.row_menu && row.sub { row.sub = false; cx.notify(); }
        });
        let mut rows = crate::design::Popover::new("web-read-only-row-menu").menu().w(menu_width)
            .on_mouse_down_out(cx.listener(move |w, event: &MouseDownEvent, _, cx| {
                if sub_bounds.get().is_none_or(|b| !b.contains(&event.position)) { w.row_menu = None; cx.notify(); }
            }));
        if open_tab {
            let id = entry.id.clone();
            rows = rows.child(item("web-read-only-new-tab", "copy", tr("在新标签页中打开", "Open in new tab"))
                .on_hover(close_sub())
                .on_click(cx.listener(move |w, _, _, cx| {
                    w.row_menu = None; cx.notify(); crate::browser_sync::open_object_tab(&id);
                })));
        }
        if document {
            rows = rows.child(item("web-read-only-download", "export", tr("下载", "Download"))
                .submenu(true).open(menu.sub)
                .on_hover(cx.listener(|w, hovered: &bool, _, cx| {
                    if *hovered && let Some(row) = &mut w.row_menu && !row.sub { row.sub = true; cx.notify(); }
                }))
                .on_click(cx.listener(|w, _, _, cx| {
                    if let Some(row) = &mut w.row_menu { row.sub = true; cx.notify(); }
                })));
        }
        if scope.is_some() {
            let nested = entry.meta.share_root.as_deref() != Some(&entry.id);
            let label = if nested { tr("文件夹共享权限", "Folder sharing access") }
                else if crate::browser_shared::is_owned(&entry.id) { tr("成员与权限…", "Members and access…") }
                else { tr("查看共享权限…", "View sharing access…") };
            let id = entry.id.clone();
            rows = rows.child(item("web-read-only-access", "shared-document", label)
                .on_hover(close_sub())
                .on_click(cx.listener(move |w, _, _, cx| {
                    w.row_menu = None; cx.notify(); crate::browser_sync::show_share_members_at(&id, row_anchor);
                })));
        }
        if connected {
            let id = entry.id.clone();
            rows = rows.child(item("web-read-only-copy-link", "copy", tr("复制链接", "Copy Link"))
                .on_hover(close_sub())
                .on_click(cx.listener(move |w, _, _, cx| {
                    w.row_menu = None; cx.notify(); crate::browser_sync::copy_object_link(&id);
                })));
        }
        let count = usize::from(document) + usize::from(open_tab) + usize::from(scope.is_some()) + usize::from(connected);
        let height = px(crate::design::menu::PAD * 2. + crate::design::menu::row_height() * count as f32);
        let lower = if menu.pos.x < px(0.) && row_anchor.y + height > viewport.height - px(8.) {
            menu.pos.y - px(2.) - height
        } else { row_anchor.y };
        let left = if matches!(menu.corner, Anchor::TopRight) { row_anchor.x - menu_width } else { row_anchor.x };
        let pos = point(left.clamp(px(8.), (viewport.width - menu_width - px(8.)).max(px(8.))),
            lower.clamp(px(8.), (viewport.height - height - px(8.)).max(px(8.))));
        let mut out = vec![deferred(anchored().position(pos)
            .child(rows.fit(crate::design::room(pos, Anchor::TopLeft)))).with_priority(2).into_any_element()];
        self.row_sub_bounds.set(None);
        if document && menu.sub {
            let (markdown, pdf) = (entry.id.clone(), entry.id.clone());
            let record = self.row_sub_bounds.clone();
            let left = pos.x + menu_width;
            let sub_width = px(menu::width_for_font(145.)).min(available_width);
            let x = if left + sub_width + px(10.) <= viewport.width { left } else { (pos.x - sub_width).max(px(8.)) };
            let y = pos.y + px(if open_tab { crate::design::menu::row_height() } else { 0. });
            let sub = crate::design::Popover::new("web-read-only-download-menu").menu().w(sub_width)
                .child(canvas(move |b, _, _| record.set(Some(b)), |_, _, _, _| {}).absolute().inset_0())
                .child(crate::docmenu::sub_item("web-read-only-md", "Markdown")
                    .on_click(cx.listener(move |w, _, _, cx| w.open_web_row_export(&markdown, cx))))
                .child(crate::docmenu::sub_item("web-read-only-pdf", tr("PDF 打印", "Print PDF"))
                    .on_click(cx.listener(move |w, _, _, cx| w.open_web_row_print(&pdf, cx))));
            out.push(deferred(anchored().position(point(x, y)).snap_to_window_with_margin(px(8.)).child(sub))
                .with_priority(2).into_any_element());
        }
        out
    }

    #[cfg(all(target_family = "wasm", feature = "web-sync"))]
    fn render_web_shared_menu(&self, menu: RowMenu, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(entry) = self.entries.iter().find(|entry| entry.id == menu.id) else { return vec![]; };
        let open = menu.id.clone();
        let glyph = if entry.meta.folder.is_some() { "folder" } else { "doc" };
        let can_export = entry.meta.folder.is_none() && entry.meta.kind != crate::store::DocKind::Table;
        let menu_items = crate::design::Popover::new("web-shared-row-menu").menu().min_w(px(menu::width_for_font(ROW_MENU_W)))
            .on_mouse_down_out(cx.listener(Self::dismiss_row_menu))
            .child(crate::design::MenuItem::new("web-share-open").icon(glyph).label(crate::settings::tr("打开", "Open"))
                .on_click(cx.listener(move |w, _, window, cx| { w.row_menu = None; w.open(&open, window, cx); })))
            .children(self.web_share_actions(entry, true, cx))
            .when(can_export, |d| d.child(MenuItem::new("web-share-export").icon("export")
                .label(crate::settings::tr("下载", "Download")).submenu(true).open(menu.sub)
                .relative().child(self.home.track("row-download-anchor"))
                .on_hover(cx.listener(Self::open_row_download))
                .on_click(cx.listener(|w, _, _, cx| {
                    if let Some(menu) = &mut w.row_menu { menu.sub = true; cx.notify(); }
                }))))
            .when_some(self.web_share_leave(entry, cx), |d, leave| d.child(crate::design::MenuSeparator::new()).child(leave));
        let position = if menu.pos.x < px(0.) { point(-menu.pos.x, menu.pos.y + px(action_size())) } else { menu.pos };
        let mut rows = vec![deferred(anchored().anchor(menu.corner).position(position).snap_to_window_with_margin(px(8.))
            .child(menu_items.fit(crate::design::room(position, menu.corner)))).with_priority(2).into_any_element()];
        rows.extend(self.row_download_submenu(can_export && menu.sub, window, cx, move |w, format, window, cx| {
            format.export(w, &menu.id, window, cx);
        }));
        rows
    }

    #[cfg(all(target_family = "wasm", feature = "web-sync"))]
    pub(crate) fn web_share_actions(&self, entry: &Entry, row_menu: bool, cx: &mut Context<Self>) -> Vec<AnyElement> {
        use crate::settings::{tr, text};
        let item = |id: &'static str, glyph: &'static str, label: &'static str| crate::design::MenuItem::new(id).icon(glyph).label(label);
        let organize = crate::browser_sync::writable() && self.batch.is_none();
        let document = entry.meta.folder.is_none();
        let collection = crate::browser_sync::is_collection(&entry.id);
        let mut rows = vec![];
        if crate::browser_sync::cloud_connected() && !collection {
            if row_menu && document {
                let id = entry.id.clone();
                rows.push(item("web-share-new-tab", "copy", tr("在新标签页中打开", "Open in new tab"))
                    .on_click(cx.listener(move |w, _, _, cx| {
                        w.row_menu = None; cx.notify(); crate::browser_sync::open_object_tab(&id);
                    })).into_any_element());
            }
            let target = entry.id.clone();
            rows.push(item("web-share-copy-object-link", "copy", tr("复制链接", "Copy Link"))
                .on_click(cx.listener(move |w, _, _, cx| {
                    w.row_menu = None; w.close_doc_menu(cx); cx.notify(); crate::browser_sync::copy_object_link(&target);
                })).into_any_element());
        }
        if row_menu && organize && crate::browser_sync::can_create_in_shared_folder(&entry.id) {
            let (document, folder) = (entry.id.clone(), entry.id.clone());
            rows.push(item("web-share-create-document", "doc", tr("新建文档", "New document"))
                .on_click(cx.listener(move |w, _, window, cx| { w.row_menu = None; w.create_doc(false, Some(document.clone()), window, cx); })).into_any_element());
            rows.push(item("web-share-create-folder", "folder", tr("新建文件夹", "New folder"))
                .on_click(cx.listener(move |w, _, window, cx| { w.row_menu = None; w.new_folder(crate::folders::CreateTarget::Library(Some(folder.clone())), None, window, cx); })).into_any_element());
        }
        if organize && !collection {
            let (copy, pin, star) = (entry.id.clone(), entry.id.clone(), entry.id.clone());
            if document {
                rows.push(item("web-share-copy", "copy", text("创建副本"))
                    .on_click(cx.listener(move |w, _, _, cx| { w.copy_web_entries(&[copy.clone()], cx); })).into_any_element());
            }
            let (pin_glyph, pin_text) = if entry.meta.pinned { ("pin-off", text("从“置顶”移除")) } else { ("pin", text("添加到“置顶”")) };
            let (star_glyph, star_text) = if entry.meta.starred > 0 { ("star-off", text("取消收藏")) } else { ("star", tr("收藏", "Add to favorites")) };
            rows.push(item("web-share-pin", pin_glyph, pin_text).on_click(cx.listener(move |w, _, _, cx| {
                w.toggle_pin(&pin, cx); w.close_doc_menu(cx);
            })).into_any_element());
            rows.push(item("web-share-star", star_glyph, star_text).on_click(cx.listener(move |w, _, _, cx| w.toggle_star(&star, cx))).into_any_element());
        }
        let editable_child = organize && crate::browser_sync::shared_move_root(std::slice::from_ref(&entry.id)).is_some();
        if organize && (crate::browser_sync::can_place_in_collection(entry) || editable_child) {
            let id = entry.id.clone();
            rows.push(item("web-share-move", "folder-input", text("移动到"))
                .on_click(cx.listener(move |w, _, window, cx| {
                    w.row_menu = None;
                    w.close_doc_menu(cx);
                    w.open_move(vec![id.clone()], window, cx);
                })).into_any_element());
        }
        if editable_child {
            if row_menu {
                let id = entry.id.clone();
                rows.push(item("web-share-rename", "square-pen", tr("重命名", "Rename"))
                    .on_click(cx.listener(move |w, _, window, cx| w.start_rename(&id, window, cx))).into_any_element());
            }
            let id = entry.id.clone();
            let label = if document { text("删除") } else { tr("删除文件夹", "Delete folder") };
            rows.push(item("web-share-trash", "bin", label).text_color(Theme::danger())
                .on_click(cx.listener(move |w, _, _, cx| w.ask_delete(&id, cx))).into_any_element());
        }
        if row_menu && !rows.is_empty() {
            rows.push(crate::design::MenuSeparator::new().into_any_element());
        }
        if collection && organize {
            let (rename, remove, parent) = (entry.id.clone(), entry.id.clone(), entry.meta.parent.clone());
            rows.push(item("web-collection-rename", "square-pen", tr("重命名", "Rename"))
                .on_click(cx.listener(move |w, _, window, cx| { w.web_shared_folded = false; w.start_rename(&rename, window, cx); })).into_any_element());
            rows.push(item("web-collection-remove", "bin", tr("移除个人文件夹", "Remove personal folder")).text_color(Theme::danger())
                .on_click(cx.listener(move |w, _, window, cx| {
                    w.row_menu = None;
                    let open = w.folder_current.as_ref() == Some(&remove) && w.view == View::Folder;
                    match crate::browser_sync::remove_collection(&remove) {
                        Ok(()) => {
                            w.refresh_web_library(cx);
                            if open {
                                if let Some(parent) = parent.as_deref() { w.open_folder(parent, window, cx); }
                                else { w.show_web_shared(cx); }
                            }
                        }
                        Err(error) => w.show_toast_kind(crate::ui::ToastKind::Error, &error.to_string(), cx),
                    }
                })).into_any_element());
        } else if !collection && row_menu {
            let id = entry.id.clone();
            let access = if crate::browser_shared::is_owned(&id) { tr("成员与权限…", "Members and access…") }
                else { tr("查看共享权限…", "View sharing access…") };
            let anchor = self.row_menu.as_ref().map(|menu| if menu.pos.x < px(0.) { point(-menu.pos.x, menu.pos.y + px(action_size())) } else { menu.pos });
            rows.push(item("web-share-members", "shared-document", access)
                .on_click(cx.listener(move |w, _, _, cx| {
                    w.row_menu = None; w.close_doc_menu(cx); cx.notify();
                    if let Some(anchor) = anchor { crate::browser_sync::show_share_members_at(&id, anchor); }
                    else { crate::browser_sync::show_share_members(&id); }
                })).into_any_element());
        }
        rows
    }

    #[cfg(all(target_family = "wasm", feature = "web-sync"))]
    pub(crate) fn web_share_leave(&self, entry: &Entry, cx: &mut Context<Self>) -> Option<crate::design::MenuItem> {
        if !crate::browser_sync::can_leave_share(&entry.id) { return None }
        let id = entry.id.clone();
        Some(crate::design::MenuItem::new("web-share-leave").icon("bin")
            .label(crate::settings::tr("离开共享…", "Leave share…")).text_color(Theme::danger())
            .on_click(cx.listener(move |w, _, _, cx| {
                w.row_menu = None; w.close_doc_menu(cx);
                crate::browser_sync::confirm_leave_share(&id);
            })))
    }
    pub(crate) fn dismiss_row_menu(&mut self, event: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.row_menu.as_ref().is_some_and(|menu| menu.sub)
            && self.row_sub_bounds.get().is_some_and(|bounds| bounds.contains(&event.position)) { return; }
        self.row_menu = None;
        self.row_sub_bounds.set(None);
        cx.notify();
    }

    pub(crate) fn close_row_download(&mut self, hovered: &bool, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(menu) = self.row_menu.as_mut().filter(|menu| *hovered && menu.sub) {
            menu.sub = false;
            cx.notify();
        }
    }

    fn open_row_download(&mut self, hovered: &bool, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(menu) = self.row_menu.as_mut().filter(|menu| *hovered && !menu.sub) {
            menu.sub = true;
            cx.notify();
        }
    }

    #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
    pub(crate) fn row_download_item(&self, row: MenuItem, open: bool, cx: &Context<Self>) -> MenuItem {
        row.relative().child(self.home.track_visible("row-download-anchor")).submenu(true).open(open)
            .on_hover(cx.listener(Self::open_row_download))
    }

    pub(crate) fn row_download_submenu(&self, open: bool, window: &Window, cx: &Context<Self>,
        action: impl Fn(&mut Self, RowDownload, &mut Window, &mut Context<Self>) + Clone + 'static) -> Option<AnyElement> {
        let record = self.row_sub_bounds.clone();
        record.set(None);
        let bounds = self.home.anchor("row-download-anchor").filter(|_| open)?;
        if bounds.size.height <= px(0.) || bounds.size.width <= px(0.) { return None; }
        let pdf = action.clone();
        let width = menu::width_for_font(130.);
        let body = Popover::new("rm-download-menu").menu().min_w(px(width))
            .child(canvas(move |b, _, _| record.set(Some(b)), |_, _, _, _| {}).absolute().inset_0())
            .when(crate::printing::SUPPORTED || crate::WEB_LIBRARY, |d| d.child(crate::docmenu::sub_item("rm-pdf",
                if crate::WEB_LIBRARY { crate::settings::tr("PDF 打印", "Print PDF") } else if crate::FEI_NOTES { crate::docmenu::export_format_label(false) } else { "PDF" })
                .on_click(cx.listener(move |w, _, window, cx| pdf(w, RowDownload::Pdf, window, cx)))))
            .child(crate::docmenu::sub_item("rm-md", if crate::FEI_NOTES { crate::docmenu::export_format_label(true) } else { "Markdown" })
                .on_click(cx.listener(move |w, _, window, cx| action(w, RowDownload::Markdown, window, cx))));
        let flip = bounds.right() + px(width + 10.) > window.viewport_size().width;
        let (corner, x) = if flip { (Anchor::TopRight, bounds.left() - px(4.)) } else { (Anchor::TopLeft, bounds.right() + px(4.)) };
        Some(deferred(anchored().anchor(corner).position(point(x, bounds.top() - px(menu::PAD)))
            .snap_to_window_with_margin(px(8.)).child(body)).with_priority(3).into_any_element())
    }

}

#[derive(Clone, Copy)]
pub(crate) enum RowDownload { Pdf, Markdown }

impl RowDownload {
    pub(crate) fn export(self, ws: &mut Workspace, id: &str, window: &mut Window, cx: &mut Context<Workspace>) {
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        {
            let _ = window;
            match self {
                Self::Pdf => ws.open_web_row_print(id, cx),
                Self::Markdown => ws.open_web_row_export(id, cx),
            }
        }
        #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
        match self {
            Self::Pdf => ws.export_pdf(id, window, cx),
            Self::Markdown => ws.open_export_md(id, cx),
        }
    }
}

// Sidebar actions target the personal library even while a shared note is open.
type PersonalAction = Box<dyn FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>)>;
impl Workspace {
    fn resolve_sidebar_entry(&self, personal: &[Entry], shared_rows: Option<&[Entry]>, pinned: &[Entry], cx: &App) -> Option<SidebarEntry> {
        let shared_tree = shared_rows.unwrap_or_default();
        let in_tree = |rows: &[Entry], expanded: &std::collections::HashSet<String>, id: &str| {
            crate::tree::Tree::new(rows).rows(|id| expanded.contains(id)).iter().any(|(row, _)| row.id == id)
        };
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        let shared_expanded = &self.sharing.expanded;
        #[cfg(not(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync")))]
        let shared_expanded = &self.expanded;
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        let scope = crate::cloud_sync::shared::scope(&self.store, cx);
        let id = match self.view {
            View::Doc => self.current.as_deref(),
            View::Folder => self.folder_current.as_deref(),
            #[cfg(all(target_os = "macos", feature = "cloudkit-sync"))]
            View::Home if self.is_shared() => self.sharing.sidebar_waiting.as_deref().or_else(|| scope.map(|scope| scope.note.as_str())),
            #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
            View::Home if self.home.tab == crate::home::HomeTab::Shared => {
                let id = self.sharing.collection.as_deref()?;
                return in_tree(shared_tree, shared_expanded, id).then(|| SidebarEntry::new(SidebarSection::Shared, id));
            }
            _ => None,
        }?;
        #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
        let (mut personal_item, mut shared_item) = (!self.is_shared(), false);
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        let shared_item = crate::web_shared_route(id);
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        let personal_item = !shared_item;
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        if let Some(scope) = scope {
            if crate::cloud_sync::shared::access(&self.store, cx) == Some(crate::cloud_sync::shared::Access::Revoked) { return None; }
            shared_item = scope.note == id || (scope.folder && shared_tree.iter().any(|row|
                row.id == id && row.meta.share_root.as_ref() == Some(&scope.note)));
            personal_item = crate::cloud_sync::shared::original::owner_room(personal, id).is_some_and(|room| room.scope == *scope);
        }
        #[cfg(not(any(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync"))))]
        let _ = (cx, &mut personal_item, &mut shared_item);
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        let _ = cx;
        let visible = |section| match section {
            SidebarSection::Personal => personal_item && !self.folded[1] && in_tree(personal, &self.expanded, id),
            SidebarSection::Shared => shared_item && in_tree(shared_tree, shared_expanded, id),
            SidebarSection::Pinned => (personal_item || shared_item) && !self.folded[0] && pinned.iter().any(|row| row.id == id),
            SidebarSection::Local => personal_item && !self.folded[2] && personal.iter().any(|row| row.id == id && row.meta.local()),
        };
        #[cfg(all(target_os = "macos", feature = "cloudkit-sync"))]
        if let Some(entry) = self.sidebar_entry.as_ref().filter(|entry| entry.id == id
            && matches!(entry.section, SidebarSection::Personal | SidebarSection::Shared)) {
            // Folding the originating tree hides its selection without selecting its duplicate.
            return visible(entry.section).then(|| entry.clone());
        }
        self.sidebar_entry.as_ref().filter(|entry| entry.id == id && visible(entry.section)).cloned()
            .or_else(|| [SidebarSection::Shared, SidebarSection::Personal, SidebarSection::Local, SidebarSection::Pinned]
                .into_iter().find(|section| visible(*section)).map(|section| SidebarEntry::new(section, id)))
    }

    pub(crate) fn sidebar_row_selected(&self, section: SidebarSection, id: &str) -> bool {
        self.sidebar_selection_row.as_ref().is_some_and(|entry| entry.section == section && entry.id == id)
    }

    pub(crate) fn personal_navigation_entries(&self, cx: &App) -> Vec<Entry> {
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        {
            let _ = cx;
            return crate::browser_sync::personal_entries();
        }
        #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
        {
            #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
            let entries = if self.is_shared() { cx.global::<crate::shared_store::SharedStore>().clone().list().to_vec() } else { self.entries.to_vec() };
            #[cfg(not(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync")))]
            let entries = self.entries.to_vec();
            #[cfg(all(target_os = "macos", feature = "cloudkit-sync"))]
            let entries = {
                let mut entries = entries;
                self.project_owned_sidebar_folders(&mut entries, cx);
                entries
            };
            let _ = cx;
            entries
        }
    }

    pub(crate) fn shared_batch(&self) -> bool {
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        { self.batch.is_some() && self.sharing.batch }
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        { self.batch.is_some() && self.web_shared_batch }
        #[cfg(not(any(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync"))))]
        { false }
    }

    pub(crate) fn batch_contains_shared(&self, cx: &App) -> bool {
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        { self.shared_batch() || self.batch.as_ref().is_some_and(|ids| ids.iter().any(|id| self.shared_list_room(id, cx).is_some())) }
        #[cfg(not(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync")))]
        { let _ = cx; self.shared_batch() || (crate::WEB_LIBRARY && self.batch.as_ref().is_some_and(|ids| ids.iter().any(|id| crate::web_shared_route(id)))) }
    }

    pub(crate) fn begin_personal_batch(&mut self) {
        self.batch = Some(vec![]);
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        { self.web_shared_batch = false; }
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        { self.sharing.batch = false; }
    }

    pub(crate) fn batch_available(&self) -> bool {
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        { crate::browser_sync::writable() }
        #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
        { true }
    }

    pub(crate) fn web_batch_eligible(&self, e: &Entry) -> bool {
        if !crate::WEB_LIBRARY { return true; }
        if !self.batch_available() { return false; }
        let shared = crate::web_shared_route(&e.id);
        if self.shared_batch() {
            #[cfg(all(target_family = "wasm", feature = "web-sync"))]
            { return shared && (e.meta.folder.is_none() || crate::browser_sync::can_leave_share(&e.id)
                || crate::browser_sync::shared_move_root(std::slice::from_ref(&e.id)).is_some()); }
        }
        let favorites = self.view == View::Home && self.home.tab == crate::home::HomeTab::Starred;
        if favorites && e.meta.starred == 0 { return false; }
        if shared { favorites && e.meta.folder.is_none() } else { self.store.can_manage(&e.id) }
    }

    #[cfg(all(target_family = "wasm", feature = "web-sync"))]
    pub(crate) fn begin_web_shared_batch(&mut self, cx: &mut Context<Self>) {
        if !self.batch_available() { return; }
        self.batch = Some(vec![]);
        self.web_shared_batch = true;
        self.web_shared_folded = false;
        if self.view == View::Home { self.home.tab = crate::home::HomeTab::Shared; }
        self.row_menu = None;
        self.home.sort_menu = false;
        cx.notify();
    }

    #[cfg(all(target_family = "wasm", feature = "web-sync"))]
    pub(crate) fn web_batch_can_leave(&self) -> bool {
        self.shared_batch() && self.batch.as_ref().is_some_and(|ids| !ids.is_empty() &&
            ids.iter().all(|id| crate::browser_sync::can_leave_share(id)))
    }

    #[cfg(all(target_family = "wasm", feature = "web-sync"))]
    pub(crate) fn web_leave_batch(&mut self, cx: &mut Context<Self>) {
        if !self.web_batch_can_leave() { return; }
        self.row_menu = None;
        crate::browser_sync::confirm_leave_shares(&self.checked());
        cx.notify();
    }

    #[cfg(all(target_family = "wasm", feature = "web-sync"))]
    pub(crate) fn copy_web_entries(&mut self, ids: &[String], cx: &mut Context<Self>) -> Option<Vec<String>> {
        if !self.flush(cx) {
            self.show_toast_kind(crate::ui::ToastKind::Error,
                crate::settings::tr("请先保存当前文档，再创建副本", "Save the current document before copying"), cx);
            return None;
        }
        match crate::browser_sync::copy_documents(ids) {
            Ok(copies) => {
                self.entries.set(self.store.list());
                self.sort();
                self.batch = None;
                self.row_menu = None;
                self.close_doc_menu(cx);
                self.show_toast(crate::settings::tr("副本已保存到“我的文档”", "Copies saved to My documents"), cx);
                Some(copies)
            }
            Err(error) => { self.show_toast_kind(crate::ui::ToastKind::Error, &error.to_string(), cx); None }
        }
    }

    pub(crate) fn personal_action(&mut self, window: &mut Window, cx: &mut Context<Self>, action: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static) {
        self.personal_action_boxed(window, cx, Box::new(action));
    }

    fn personal_action_boxed(&mut self, window: &mut Window, cx: &mut Context<Self>, action: PersonalAction) {
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        if self.is_shared() {
            if self.sharing_busy() { return; }
            let held = std::rc::Rc::new(std::cell::RefCell::new(Some(action))); let retry = held.clone();
            if !self.save_before(cx, move |w, window, cx| { if let Some(action) = retry.borrow_mut().take() { w.personal_action_boxed(window, cx, action); } }) { return; }
            let action = held.borrow_mut().take().unwrap();
            let window_id = window.window_handle().window_id();
            self.navigate_personal(View::Doc, None, window, cx);
            cx.defer(move |cx| {
                if let Some(handle) = cx.windows().into_iter().find(|handle| handle.window_id() == window_id).and_then(|handle| handle.downcast::<Workspace>()) {
                    let _ = handle.update(cx, |ws, window, cx| { if !ws.is_shared() { action(ws, window, cx); } });
                }
            });
            return;
        }
        action(self, window, cx);
    }
}

impl Workspace {
    fn batch_section(&self, shared: bool, ids: Vec<String>, cx: &mut Context<Self>) -> Div {
        let n = self.batch.as_ref().map_or(0, Vec::len);
        let all = !ids.is_empty() && self.batch.as_ref().is_some_and(|selected| ids.iter().all(|id| selected.contains(id)));
        let id = if shared { "shared-batch-all" } else { "batch-all" };
        let row = div().h(px(section_height())).pl(px(6.)).pt(px(SECTION_TOP)).flex().items_center()
            .child(batch_check_slot().id(id).cursor_pointer().group(id)
                .child(checkbox(if all { Check::On } else if n > 0 { Check::Partial } else { Check::Off }, false))
                .on_click(cx.listener(move |w, _, _, cx| { w.batch = Some(if all { vec![] } else { ids.clone() }); cx.notify(); })))
            .child(div().flex_1().min_w_0().ml(px(8.)).text_size(px(theme::ui_font())).text_color(Theme::text()).child(crate::localized_format!("已选 {n} 项", "Selected: {n}")))
            .child(Self::section_trigger(if shared { "shared-batch-exit" } else { "batch-exit" }, "x").ml(px(8.)).tip(crate::settings::text("退出批量操作"), None)
                .on_click(cx.listener(|w, _, _, cx| { w.batch = None; w.row_menu = None; cx.notify(); })));
        row.when(!crate::WEB_LIBRARY || !shared, |d| d.when(!self.favorite_batch(), |d| d.child(self.section_add_button(shared, cx))))
    }
}

/// The drawer closes once another document or page opens from it. `from`:
/// what was shown when it opened (`None` while it is closed). True: it stays.
pub(crate) fn drawer_stays<K: Clone + PartialEq>(from: &mut Option<K>, open: bool, current: &K) -> bool {
    if !open { *from = None; return false }
    let stays = from.get_or_insert_with(|| current.clone()) == current;
    if !stays { *from = None; }
    stays
}

#[cfg(test)]
mod tests {
    use super::drawer_stays;

    #[test]
    fn the_drawer_closes_once_another_document_opens() {
        let (a, b) = (Some("a".to_string()), Some("b".to_string()));
        let mut from = None;
        assert!(!drawer_stays(&mut from, false, &a) && from.is_none());
        // Opened over a: stays while a is open, also after a frame or two.
        assert!(drawer_stays(&mut from, true, &a) && drawer_stays(&mut from, true, &a));
        // b chosen in it: closes, and forgets a.
        assert!(!drawer_stays(&mut from, true, &b) && from.is_none());
        // Opened again over b, or with nothing open, then a document chosen.
        assert!(drawer_stays(&mut from, true, &b));
        assert!(!drawer_stays(&mut from, false, &b) && from.is_none());
        assert!(drawer_stays(&mut from, true, &None) && !drawer_stays(&mut from, true, &a));
    }
}
