//! 回收站 page and the confirmation dialogs (删除, 恢复, 彻底删除).
//! Deleted pages wait in the library's `trash/` for the 自动删除 days (1–30, the
//! header's dropdown); each row is a
//! deleted page together with the child pages that went with it.

use crate::app::{Confirm, ConfirmCancel, ConfirmOk, Workspace};
use crate::settings::display_title;
use crate::search::doc_icon_named;
use crate::store::{TRASH_DAYS, TrashEntry};
use crate::design::{MenuItem, MenuLabel, MenuSeparator, Popover};
pub(crate) use crate::ui::{ToastKind, list_header_text, row_hover, row_line};
use crate::theme::{self, Theme};
use crate::ui::{ROW_RADIUS, TipExt, TitleBarExt, icon, ui_para, ui_text};
use crate::design::{Button, ButtonSize, Checkbox, Dialog, Pointer};
use gpui::{prelude::FluentBuilder, *};

pub const TRASH_MENU_W: f32 = crate::design::menu_w::SM;

struct ListedTrash { lists: Vec<(String, Vec<TrashEntry>)>, warnings: Vec<String> }
struct PurgedTrash { errors: Vec<String> }

/// 自动删除's choices; 自定义 steps through the days between them.
const DAY_CHOICES: [u64; 5] = [1, 3, 7, 14, 30];

/// A row's icon, the sidebar's for what it was: a folder's glyph, a file's
/// (Markdown, 画板, 数据表), else the page's emoji or the page glyph.
#[derive(Debug, PartialEq)]
enum RowIcon<'a> { Emoji(&'a str), Glyph(&'static str) }

fn row_icon(t: &TrashEntry) -> RowIcon<'_> {
    match &t.icon {
        _ if t.meta.folder.is_some() => RowIcon::Glyph("folder"),
        _ if t.meta.named_by_file() => RowIcon::Glyph(crate::search::file_glyph(&t.meta)),
        Some(e) => RowIcon::Emoji(e),
        None => RowIcon::Glyph("doc"),
    }
}

/// 剩余时间: whole days left before the automatic 彻底删除.
pub(crate) fn remaining(deleted: u64) -> String { remaining_for(deleted, TRASH_DAYS) }

fn remaining_for(deleted: u64, days: u64) -> String {
    let end = deleted.saturating_add(days * 86_400);
    let left = end.saturating_sub(crate::time::now());
    if left < 86_400 { crate::settings::text("即将彻底删除").into() } else { crate::localized_count!(left.div_ceil(86_400), "{} 天", "{} day", "{} days", left.div_ceil(86_400)) }
}

pub(crate) fn retention_note() -> String {
    crate::localized_format!("删除的文档保留 {} 天后自动清除。", "Deleted documents are automatically removed after {} days.", crate::store::TRASH_DAYS)
}

/// The page header, as tall as the document's so the header pills sit in
/// the same place: a 17pt semibold view title, and the open-sidebar
/// button (and a downloaded update's) when the sidebar is hidden.
pub(crate) fn page_header(ws: &Workspace, title: &'static str, left: f32, cx: &mut Context<Workspace>) -> Stateful<Div> {
    page_header_with(ws, div().text_size(px(17. + theme::navigation_offset())).line_height(px(24. + theme::navigation_offset())).font_weight(FontWeight::SEMIBOLD).child(crate::settings::label(title)), left, cx)
}

/// `page_header` with any title element (a folder page puts its breadcrumbs there).
pub(crate) fn page_header_with(ws: &Workspace, title: impl IntoElement, left: f32, cx: &mut Context<Workspace>) -> Stateful<Div> {
    let compact = crate::ui::web_compact();
    let ios = cfg!(mobile);
    div()
        .id("page-header")
        .h(px(crate::ui::navigation_height(compact)))
        .flex_none()
        .flex()
        .items_center()
        // Clear of the traffic lights, like the document header.
        .pl(if compact { px(4.) } else if !ws.tabs.corner.get() { px(left) } else { px(theme::traffic_lights_w()) })
        .pr(px(if compact { 6. } else { crate::ui::header_right_inset() }))
        .title_bar()
        .when_some(crate::ui::toolbar_color("toolbar.bg"), |d, c| d.bg(c))
        .when(compact, |d| d.border_b_1().border_color(crate::ui::list_line()).child(ws.web_compact_nav(ws.view == crate::app::View::Home, cx)))
        .when(!compact && !ws.sidebar_open && cfg!(target_os = "windows"), |d| d.child(div().mr(px(12.)).child(ws.header_navigation(cx))))
        .when(!compact && !ws.sidebar_open && !cfg!(target_os = "windows"), |d| {
            d.child(
                if ios { Button::ghost("open-sidebar").no_drag().icon(crate::sidebar::toggle_glyph(false)) } else { crate::ui::sidebar_opener("open-sidebar").ml(px(4.)) }
                    .tip(crate::settings::tr("展开侧栏", "Show sidebar"), Some(crate::shortcuts::hint("workspace::ToggleSidebar", "⌘ + ⌥ + B")))
                    .on_click(cx.listener(|w, _, _, cx| w.set_sidebar(true, cx))),
            )
            // the sidebar's update button (a downloaded update), by its button while it is hidden, as on a document's header
            .children(if ios { None } else { crate::settings::update_pill(cx) }.map(|p| div().ml(px(crate::app::HEADER_ACTIONS_GAP)).flex().child(p)))
            .child(div().mx(px(12.)).child(crate::design::Separator::new().vertical().h(px(18.))))
        })
        .child(title)
        .child(div().flex_1())
}

/// An illustration in the app's look, using its dark variant when available.
pub(crate) fn illus_for(path: &'static str) -> SharedString {
    if crate::theme::dark() && let Some(name) = path.strip_prefix("illus/") {
        let dark = format!("illus/dark/{name}");
        if crate::assets::get(&dark).is_some() { return dark.into() }
    }
    path.into()
}

/// Centred empty-state illustration and caption.
pub(crate) fn empty_state(illus: &'static str, text: impl Into<SharedString>) -> Div {
    div()
        .flex_1()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .pb(px(64.))
        .child(img(illus_for(illus)).size(px(120.)))
        .child(div().mt(px(16.)).text_size(px(13.)).line_height(px(20.)).text_color(Theme::text_caption()).child(text.into()))
}

#[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
pub(crate) fn backup_confirmation(prepared: &crate::cloud_sync::backup::Prepared) -> (String,String,&'static str,bool) {
    let info = &prepared.summary;
    (crate::settings::tr("从整库文件恢复？", "Restore from this library file?").into(),
        crate::localized_format!(
            "整库文件包含 {} 篇文档、{} 个文件夹、回收站 {} 项、共享文档 {} 篇和 {} 条待上传改动。恢复前的文档库会保留。",
            "The library file contains {} documents, {} folders, {} items in Trash, {} shared documents and {} pending uploads. The library before restoration will be kept.",
            info.notes,info.folders,info.trash,info.shared,info.pending),crate::settings::tr("恢复","Restore"),false)
}

impl Workspace {
    fn trash_kind(&self, id: &str) -> (bool, bool) {
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        if self.trash.iter().any(|entry| entry.id == id) { return crate::browser_sync::trash_kind(id); }
        let _ = id;
        (false, false)
    }

    /// Where a trashed page goes back to: its parent if that page is live.
    pub(crate) fn trash_location(&self, t: &TrashEntry) -> String {
        t.parent
            .as_ref()
            .and_then(|p| self.entries.iter().find(|e| &e.id == p).map(|entry| display_title(&entry.title))
                .or_else(|| self.trash.iter().find(|row| &row.id == p).map(|row| display_title(&row.title))))
            .or_else(|| {
                if crate::FEI_NOTES || self.store.is_session() { return None; }
                let key = self.store.trash_top(&t.id)?;
                let row = crate::shared_store::top_row(&key);
                self.entries.iter().find(|e| e.id == row).map(|e| display_title(&e.title))
                    .or_else(|| self.store.top_path(&key)?.file_name().map(|n| n.to_string_lossy().into_owned()))
            })
            .unwrap_or_else(|| crate::settings::label(if crate::web_shared_route(&t.id) { "共享文档" } else { "我的文档" }))
    }

    pub(crate) fn render_trash(&mut self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        // 清空回收站: a labelled button, only when there is something to empty.
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        let can_purge = self.trash.iter().any(|row| crate::browser_sync::can_edit_trash(&row.id));
        #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
        let can_purge = true;
        let empty = (can_purge && !self.trash.is_empty()).then(|| Button::ghost("trash-empty").no_drag().mr(px(8.)).icon("bin").label(crate::settings::text("清空回收站"))
            .on_click(cx.listener(|w, _, _, cx| w.ask_empty_trash(cx))));
        // 自动删除: how long a page waits, a dropdown beside 清空回收站 (#410).
        let days = self.store.trash_days();
        let open = self.trash_days_menu;
        let auto = (!crate::FEI_NOTES && !self.store.is_session()).then(|| Button::ghost("trash-days").no_drag().mr(px(4.)).has_popup().selected(open)
            .label(crate::localized_count!(days, "{} 天后自动删除", "Delete after {} day", "Delete after {} days", days)).icon_end("chevron-down")
            .relative().child(self.folder_page.track("trash-days"))
            .on_mouse_down(MouseButton::Left, cx.listener(move |w, _, _, cx| { cx.stop_propagation(); w.trash_menu = None; w.trash_days_menu = !open; cx.notify(); }))
            .on_click(crate::design::focus::keyboard_click(cx.listener(move |w, _, _, cx| { w.trash_menu = None; w.trash_days_menu = !open; cx.notify(); }))));
        let header = page_header(self, "回收站", 26., cx).children(auto).children(empty).child(
            crate::ui::header_icon("trash-search", "search")
                .tip_label(crate::shortcuts::keys(crate::settings::text("搜索(⌘ + J)")).into(), crate::ui::TipSide::Below)
                .on_click(cx.listener(|_, _, window, cx| window.dispatch_action(Box::new(crate::app::FocusSearch), cx))),
        );
        let mut page = div().flex_1().min_w_0().h_full().flex().flex_col().child(header)
            .when(crate::WEB_LIBRARY, |d| d.child(div().mx(px(26.)).pb(px(10.))
                .text_size(px(theme::ui_font())).line_height(px(theme::ui_font() + 6.)).text_color(Theme::text_caption())
                .child(ui_para(crate::localized_format!("删除的文档保留 {} 天后自动清除。",
                    "Deleted documents are automatically removed after {} days.", TRASH_DAYS)))));
        #[cfg(any(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync")))]
        let recoveries = self.render_offline_recoveries(cx);
        #[cfg(not(any(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync"))))]
        let recoveries: Option<Div> = None;
        if self.trash.is_empty() && recoveries.is_none() {
            return page.child(empty_state("illus/empty-trash.svg", crate::settings::text("回收站暂无内容"))).into_any_element();
        }
        let main_width = f32::from(window.viewport_size().width) - if self.sidebar_open { self.sidebar_w(window) } else { 0. };
        let compact = crate::WEB_LIBRARY && main_width < 595.;
        // The list: 13pt tertiary headers over a hairline,
        // 15pt titles, 13pt secondary cells.
        let col = |w: Option<f32>, label: &'static str| {
            div()
                .when_some(w, |d, w| d.w(px(w)).flex_none())
                .when(w.is_none(), |d| d.flex_1().min_w_0())
                .pl(px(20.))
                .text_size(px(13.))
                .line_height(px(24.))
                .text_color(list_header_text())
                .child(crate::settings::label(label))
        };
        // A row is lit while hovered or holding its menu; the lines touching it hide.
        let lit = |i: usize| self.trash.get(i).is_some_and(|t| {
            self.folder_page.list_hover.as_ref().is_some_and(|h| *h == format!("trash-row-{}", t.id))
                || self.trash_menu.as_ref().is_some_and(|(m, _, _)| *m == t.id)
        });
        let table_header = div()
            .h(px(33.))
            .flex_none()
            .mx(px(24.))
            .flex()
            .items_center()
            .border_b_1()
            .border_color(row_line(lit(0)))
            .child(col(None, "标题"))
            .child(col(Some(168.), "位置"))
            .child(col(Some(168.), "剩余时间"))
            .child(div().w(px(48.)).flex_none());
        let scroll = crate::design::scroll::handle("trash-list");
        let mut list = div().id("trash-list").flex_1().min_h_0().overflow_y_scroll().track_scroll(&scroll).px(px(24.)).pb(px(24.));
        for (i, t) in self.trash.iter().enumerate() {
            #[cfg(all(target_family = "wasm", feature = "web-sync"))]
            let can_purge = crate::browser_sync::can_edit_trash(&t.id);
            let (id, id2) = (t.id.clone(), t.id.clone());
            let menu_open = self.trash_menu.as_ref().is_some_and(|(m, _, _)| *m == t.id);
            let title = display_title(&t.title);
            let (folder, shared) = self.trash_kind(&t.id);
            let more = Button::ghost(SharedString::from(format!("trash-more-{}", t.id)))
                .sized(ButtonSize::Xs)
                .icon("ellipsis")
                .has_popup().selected(menu_open)
                .relative()
                .on_click(cx.listener(move |w, ev: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    let p = ev.position();
                    if crate::WEB_LIBRARY { crate::gpui_compat::focus(window, &w.focus, cx); }
                    w.trash_menu = Some((id.clone(), point(p.x + px(12.), p.y + px(14.)), Anchor::TopRight));
                    cx.notify();
                }));
            let leading = match (folder, shared, &t.icon) {
                (true, shared, _) => crate::search::doc_icon_named(if shared { "folder-shared" } else { "folder" }),
                (_, _, Some(e)) => div().size(px(24.)).mr(px(10.)).flex_none().flex().items_center().justify_center().text_size(px(18.)).child(e.clone()),
                _ => doc_icon_named(match row_icon(t) { RowIcon::Glyph(glyph) => glyph, RowIcon::Emoji(_) => "doc" }),
            };
            let name = div().flex().items_center().min_w_0()
                .child(div().id("trash-entry-title").relative().min_w_0().text_size(px(15.)).line_height(px(22.))
                    .overflow_hidden().whitespace_nowrap().text_ellipsis()
                    .when(crate::WEB_LIBRARY, |d| d.tip(&title, None)).child(ui_text(title)))
                .children(crate::sidebar::web_shared_badge(shared && !folder).map(|badge| badge.ml(px(6.))));
            let location = self.trash_location(t);
            let remaining = if crate::FEI_NOTES || self.store.is_session() { remaining(t.deleted) } else { remaining_for(t.deleted, days) };
            let details = div().flex().min_w_0().items_center().gap(px(7.)).text_size(px(12.)).text_color(Theme::text_caption())
                .child(div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(ui_text(location.clone())))
                .child(div().flex_none().child("·"))
                .child(div().flex_none().child(remaining.clone()));
            let location_col = div().w(px(168.)).flex_none().pl(px(16.)).flex().items_center().gap(px(4.))
                .child(icon("library", 16., Theme::icon()))
                .child(div().min_w_0().text_size(px(13.)).text_color(Theme::text_caption()).overflow_hidden().whitespace_nowrap().text_ellipsis().child(ui_text(location)));
            let time_col = div().w(px(168.)).flex_none().pl(px(20.)).text_size(px(13.)).text_color(Theme::text_caption()).child(remaining);
            let key = SharedString::from(format!("trash-row-{}", t.id));
            list = list.child(
                div()
                    .id(key.clone())
                    .h(px(56.))
                    .flex()
                    .items_center()
                    .when(i > 0, |d| d.border_t_1().border_color(row_line(lit(i - 1) || lit(i))))
                    .hover(row_hover)
                    .on_hover(cx.listener(move |w, on: &bool, _, cx| if w.folder_page.hover_row(&key, *on) { cx.notify() }))
                    .when(menu_open, |d| d.bg(Theme::fill_hover()).border_color(transparent_black()).rounded(px(ROW_RADIUS)))
                    .when(can_purge, |d| d.on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |w, ev: &MouseDownEvent, window, cx| {
                            if crate::WEB_LIBRARY { crate::gpui_compat::focus(window, &w.focus, cx); }
                            w.trash_menu = Some((id2.clone(), ev.position, Anchor::TopLeft));
                            cx.notify();
                        }),
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .pl(px(if compact { 12. } else { 24. }))
                            .flex()
                            .items_center()
                            .child(leading)
                            .child(div().min_w_0().flex().flex_col().gap(px(2.)).child(name).when(compact, |d| d.child(details))),
                    )
                    .when(!compact, |d| d.child(location_col).child(time_col))
                    .child(div().w(px(48.)).flex_none().flex().justify_end().pr(px(12.)).when(can_purge, |d| d.child(more))),
            );
        }
        page = page.when(!compact && !self.trash.is_empty(), |page| page.child(table_header)).child(list.children(recoveries));
        page.into_any_element()
    }

    #[cfg(any(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync")))]
    fn render_offline_recoveries(&self, cx: &mut Context<Self>) -> Option<Div> {
        use crate::settings::{button, tr};
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        let recoveries = crate::cloud_sync::offline_recoveries(self.store.root(), cx).ok()?;
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        let recoveries = crate::browser_sync::offline_recoveries();
        if recoveries.is_empty() { return None; }
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        let writable = crate::browser_sync::writable();
        #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
        let writable = true;
        Some(div().mt(px(20.)).px(px(20.)).py(px(12.)).rounded(px(ROW_RADIUS))
            .border_1().border_color(crate::ui::list_line())
            .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(tr("离线恢复副本", "Offline Recovery Copies")))
            .child(div().mt(px(4.)).text_size(px(13.)).text_color(Theme::text_caption()).child(ui_para(if crate::WEB_LIBRARY {
                tr("原文档已删除。此浏览器保留了删除时未包含的改动。", "The originals were deleted. This browser kept changes that were missing at deletion.")
            } else { tr(
                "原笔记已删除。这台 Mac 保留了删除时未包含的改动。",
                "The original notes were deleted. This Mac kept changes that were missing at deletion.") })))
            .children(recoveries.into_iter().map(|(id, title)| {
                let discard = id.clone();
                div().mt(px(10.)).flex().flex_wrap().items_center().gap(px(8.))
                    .child(div().flex_1().min_w(px(120.)).max_w_full().text_size(px(14.)).child(ui_para(display_title(&title))))
                    .when(writable, |d| d.child(button(SharedString::from(format!("keep-recovery-{id}")),
                        if crate::WEB_LIBRARY { tr("另存为新文档", "Save as New Document") } else { tr("另存为新笔记", "Save as New Note") })
                        .on_click(cx.listener(move |w, _, window, cx| {
                            w.resolve_offline_recovery(&id, true, window, cx);
                        })))
                    .child(button(SharedString::from(format!("discard-recovery-{discard}")), tr("移除恢复项", "Remove Recovery Item"))
                        .on_click(cx.listener(move |w, _, _, cx| {
                            w.confirm = Some(Confirm::DiscardOfflineRecovery(discard.clone()));
                            cx.notify();
                        }))))
            })))
    }

    #[cfg(any(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync")))]
    pub(crate) fn resolve_offline_recovery(&mut self, id: &str, keep: bool, window: &mut Window, cx: &mut Context<Self>) {
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        let result = crate::cloud_sync::resolve_offline_recovery(self.store.root(), id, keep, cx);
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        let result = crate::browser_sync::resolve_offline_recovery(id, keep);
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        if result.is_ok() {
            if self.current.as_deref() == Some(id) {
                self.current = None;
                self.editor = None;
                self.editor_sub = None;
            }
            self.refresh_web_library(cx);
        }
        match result {
            Ok(Some(new)) => {
                self.entries.set(self.store.list());
                self.sort();
                self.open(&new, window, cx);
            }
            Ok(None) => cx.notify(),
            Err(error) => self.show_toast_kind(crate::ui::ToastKind::Error, &error.to_string(), cx),
        }
    }

    pub(crate) fn render_trash_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !crate::FEI_NOTES && !self.store.is_session() && self.trash_days_menu { return self.render_trash_days_menu(cx) }
        let (id, pos, corner) = self.trash_menu.clone()?;
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        if !crate::browser_sync::can_edit_trash(&id) { return None; }
        let item = |key: &'static str, ic: &'static str, label: &'static str, danger: bool| crate::design::MenuItem::new(key).icon(ic).label(crate::settings::label(label)).destructive(danger);
        if !self.trash.iter().any(|entry| entry.id == id) { return None; }
        let (folder, _) = self.trash_kind(&id);
        let restore = if folder { crate::settings::tr("恢复文件夹", "Restore Folder") } else { crate::settings::text("恢复") };
        let purge = if folder { crate::settings::tr("彻底删除文件夹", "Permanently Delete Folder") } else { crate::settings::text("彻底删除") };
        let (a, b) = (id.clone(), id);
        let menu = crate::design::Popover::new("trash-menu")
            .menu()
            // At least TRASH_MENU_W, wider when a label needs it (English
            // "Delete permanently" ran into the edge).
            .w(px(TRASH_MENU_W))
            .on_mouse_down_out(cx.listener(|w, _, _, cx| {
                w.trash_menu = None;
                cx.notify();
            }))
            .keyboard(crate::docmenu::on_ws(cx, |w, cx| { w.trash_menu = None; cx.notify(); }))
            .child(item("tm-restore", "restore", restore, false).on_click(cx.listener(move |w, _, window, cx| {
                if crate::WEB_LIBRARY { crate::gpui_compat::focus(window, &w.focus, cx); }
                w.trash_menu = None;
                w.confirm = Some(Confirm::Restore(a.clone()));
                cx.notify();
            })))
            .child(item("tm-purge", "bin", purge, true).on_click(cx.listener(move |w, _, window, cx| {
                if crate::WEB_LIBRARY { crate::gpui_compat::focus(window, &w.focus, cx); }
                w.trash_menu = None;
                w.confirm = Some(Confirm::Purge(b.clone()));
                cx.notify();
            })));
        Some(
            deferred(anchored().anchor(corner).position(pos).snap_to_window_with_margin(px(8.)).child(menu.fit(crate::design::room(pos, corner))))
                .with_priority(2)
                .into_any_element(),
        )
    }

    #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
    fn handle_linked_trash(&mut self, id: &str, action: crate::sharing::SharedTrashAction, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(item) = self.trash.iter().find(|item| item.id == id) else { return false; };
        let Some(scope) = item.share_root.as_ref() else { return false; };
        if self.detach_ended_trash_document(item) { return false; }
        if let Some(room) = self.linked_trash_room(scope, cx) { self.change_shared_trash(room, id.into(), action, window, cx); }
        else {
            let message = if scope == id { crate::settings::tr(
                "请确认此项目已停止共享，再操作回收站。", "Confirm that sharing has ended before changing this Trash item.") }
            else { crate::settings::tr("共享文件夹暂不可用，请稍后重试。", "The shared folder is unavailable. Try again shortly.") };
            self.show_toast_kind(crate::ui::ToastKind::Error, message, cx);
        }
        true
    }

    #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
    fn detach_ended_trash_document(&self, item: &TrashEntry) -> bool {
        item.share_root.as_deref() == Some(item.id.as_str())
            && crate::cloud_sync::shared::detach_ended_standalone_trash(self.store.root(), &item.id)
                .inspect_err(|error| crate::logging::write(&format!("Detach ended Trash document: {error:#}"))).unwrap_or(false)
    }

    #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
    fn linked_trash_room(&self, scope: &str, cx: &App) -> Option<crate::cloud_sync::shared::Room> {
        crate::cloud_sync::shared::owned_trash_room(self.store.root(), scope)
            .inspect_err(|error| crate::logging::write(&format!("Find shared Trash folder: {error:#}"))).ok().flatten()
            .or_else(|| self.shared_list_room(scope, cx).filter(|room| room.scope.folder && room.scope.owner.is_none()))
    }

    #[cfg(all(target_family = "wasm", feature = "web-sync"))]
    pub(crate) fn restore_doc(&mut self, id: &str, cx: &mut Context<Self>) {
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        let (result, changes) = match crate::browser_sync::restore(id) {
            Ok((moved, changes)) => (Ok(moved), changes),
            Err(error) => (Err(error), vec![]),
        };
        #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
        let (result, changes) = {
            let before = self.store.track_file_changes();
            (self.store.restore(id), before.take())
        };
        match result {
            Ok(moved) => {
                self.show_toast(if moved { crate::settings::text("恢复成功。部分文档由于原位置不存在，已恢复到“我的文档”") } else { crate::settings::text("恢复成功") }, cx);
            }
            Err(e) => {
                let detail = e.chain().map(|cause| crate::settings::diagnostic(&cause.to_string())).collect::<Vec<_>>().join(": ");
                let msg = crate::localized_format!("恢复失败：{}", "Could not restore document: {}", detail);
                self.show_toast_kind(crate::ui::ToastKind::Error, &msg, cx);
                self.status = crate::app::SaveStatus::Failed(msg);
            }
        }
        self.entries.set(self.store.list());
        self.sort();
        self.sync_sub_pages(cx);
        self.trash = self.store.list_trash();
        self.show_store_warnings(cx);
        self.remember_file_changes(changes, crate::settings::tr("恢复", "Restore"));
    }

    /// 自动删除's menu: the usual days, then 自定义 a day at a time (1–30).
    fn render_trash_days_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let b = self.view.eq(&crate::app::View::Trash).then(|| self.folder_page.anchor("trash-days")).flatten()?;
        let days = self.store.trash_days();
        let set = |n: u64, close: bool| cx.listener(move |w: &mut Workspace, _: &ClickEvent, _: &mut Window, cx: &mut Context<Workspace>| {
            if w.store.set_trash_days(n).is_err() { w.show_toast(crate::settings::tr("设置保存失败", "Saving the setting failed"), cx); }
            if close { w.trash_days_menu = false; }
            w.trash = w.store.list_trash();
            cx.notify();
        });
        let mut menu = Popover::new("trash-days-menu").menu().w(px(crate::design::menu_w::SM))
            .on_mouse_down_out(cx.listener(|w, _, _, cx| { w.trash_days_menu = false; cx.notify(); }))
            .keyboard(crate::docmenu::on_ws(cx, |w, cx| { w.trash_days_menu = false; cx.notify(); }))
            .child(MenuLabel::new(crate::settings::tr("自动删除", "Auto-delete")));
        for n in DAY_CHOICES {
            menu = menu.child(MenuItem::new(SharedString::from(format!("trash-days-{n}"))).checked(days == n)
                .label(crate::localized_count!(n, "{} 天后", "After {} day", "After {} days", n)).on_click(set(n, true)));
        }
        let step = |id: &'static str, ic: &'static str, n: u64, on: bool| Button::ghost(id).sized(ButtonSize::Xs).icon(ic).disabled(!on).on_click(set(n, false));
        let custom = div().pl(px(12.)).pr(px(4.)).h(px(32.)).flex().items_center().gap(px(4.))
            .child(div().flex_1().text_size(px(theme::ui_font())).child(crate::settings::tr("自定义", "Custom")))
            .child(step("trash-days-minus", "minus", days.saturating_sub(1).max(1), days > 1))
            .child(div().w(px(56.)).flex().justify_center().text_size(px(theme::ui_font())).child(crate::localized_count!(days, "{} 天", "{} day", "{} days", days)))
            .child(step("trash-days-plus", "plus", (days + 1).min(TRASH_DAYS), days < TRASH_DAYS));
        menu = menu.child(MenuSeparator::new()).child(custom);
        let (pos, corner) = crate::design::hang(b, crate::design::Align::End, None);
        Some(deferred(anchored().anchor(corner).position(pos).snap_to_window_with_margin(px(8.)).child(menu.fit(crate::design::room(pos, corner)))).with_priority(2).into_any_element())
    }

    #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
    pub(crate) fn restore_doc(&mut self, id: &str, cx: &mut Context<Self>) {
        let file_before = self.store.track_file_changes();
        match self.store.restore(id) {
            Ok(moved) => {
                let t = crate::design::Toast::new(crate::ui::ToastKind::Success, crate::settings::text("恢复成功"));
                // a page whose folder is gone came back to 我的文档
                self.show_toast_with(if moved { t.description(crate::settings::tr("原位置已删除的文档放在了“我的文档”", "Pages whose folder is gone are in My documents")) } else { t }, cx);
            }
            Err(e) => {
                let detail = e.chain().map(|cause| crate::settings::diagnostic(&cause.to_string())).collect::<Vec<_>>().join(": ");
                let msg = crate::localized_format!("恢复失败：{}", "Restoring the document failed: {}", detail);
                self.show_toast_kind(crate::ui::ToastKind::Error, &msg, cx);
                self.status = crate::app::SaveStatus::Failed(msg);
            }
        }
        self.entries.set(self.store.list());
        self.sort();
        self.sync_sub_pages(cx);
        self.trash = self.store.list_trash();
        self.show_store_warnings(cx);
        self.remember_files(file_before, crate::settings::tr("恢复", "Restore"));
    }

    fn purge_doc(&mut self, id: &str, cx: &mut Context<Self>) {
        let success = crate::settings::text("已彻底删除");
        self.purge_trash(vec![id.to_string()], success, false, None, cx);
    }

    pub(crate) fn ask_empty_trash(&mut self, cx: &mut Context<Self>) {
        self.trash_menu = None;
        self.confirm = Some(Confirm::EmptyTrash(self.trash.iter().map(|t| t.id.clone()).collect()));
        cx.notify();
    }

    /// 管理空间's 清空回收站 for one top-level folder (`key`); then 检查未使用资源 there, since the
    /// pictures only those pages used are unused now.
    fn empty_trash_of(&mut self, key: &str, cx: &mut Context<Self>) {
        if crate::FEI_NOTES || self.store.is_session() || self.is_shared() { return; }
        let ids: Vec<String> = self.trash.iter().filter(|t| self.store.trash_top(&t.id).as_deref() == Some(key)).map(|t| t.id.clone()).collect();
        let root = self.store.top_keys_dirs().into_iter().find(|(k, _)| k == key).map(|(_, d)| d);
        if ids.is_empty() { if let Some(r) = root { self.check_unused(r, cx) } return }
        self.purge_trash(ids, crate::settings::text("已清空回收站"), false, root, cx);
    }

    fn purge_trash(&mut self, ids: Vec<String>, success: &'static str, _clear: bool, then: Option<std::path::PathBuf>, cx: &mut Context<Self>) {
        if ids.is_empty() { return; }
        if self.file_history.busy || self.store.file_task_busy() {
            self.show_toast_kind(crate::ui::ToastKind::Info, crate::settings::tr(
                "文档库正在处理文件，请稍后再试。", "The library is processing files. Try again shortly."), cx);
            return;
        }
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        if crate::WEB_LIBRARY {
            let result = if _clear { crate::browser_sync::clear_trash(&ids, success) }
                else { crate::browser_sync::purge_trash(&ids, success) };
            match result {
                Ok(()) => self.refresh_web_library(cx),
                Err(error) => self.show_toast_kind(crate::ui::ToastKind::Error, &error.to_string(), cx),
            }
            return;
        }
        let (later, next) = (ids.clone(), then.clone());
        if self.after_tree_writes(move |w, _, cx| w.purge_trash(later, success, _clear, next, cx)) { return; }
        let Some(task_guard) = self.store.begin_file_task() else { return };
        // Each top-level folder's 回收站 is its own: one writer, and one write, per top-level folder.
        let mut writers: Vec<(String, crate::store::Store, Vec<String>)> = vec![];
        for id in &ids {
            let Some(key) = self.store.trash_top(id) else { continue };
            match writers.iter_mut().find(|(k, _, _)| *k == key) {
                Some((_, _, v)) => v.push(id.clone()),
                None => if let Some(w) = self.store.top_writer(&key) { writers.push((key, w, vec![id.clone()])); },
            }
        }
        let task = cx.background_executor().spawn(async move {
            let (mut errors, mut lists, mut warnings) = (vec![], vec![], vec![]);
            for (key, mut writer, gone) in writers {
                // The 回收站's index is written once, not once a page.
                errors.extend(writer.purge_many(&gone).err().map(|e| e.to_string()));
                warnings.extend(writer.take_warnings());
                lists.push((key, writer.list_trash()));
            }
            (PurgedTrash { errors }, ListedTrash { lists, warnings })
        });
        // The rows go now; the 回收站 read back afterwards replaces this.
        let ids: std::collections::HashSet<String> = ids.into_iter().collect();
        self.trash.retain(|t| !ids.contains(&t.id));
        self.trash_menu = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let (done, listed) = task.await;
            drop(task_guard);
            let _ = this.update(cx, |w, cx| {
                for (key, trash) in listed.lists { w.trash = w.store.merge_trash(&key, trash); }
                let mut errors = done.errors;
                errors.extend(listed.warnings.iter().map(|s| crate::settings::diagnostic(s)));
                #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
                crate::cloud_sync::recheck_account(w.store.root(), cx);
                if errors.is_empty() {
                    w.show_toast(success, cx);
                    if let Some(root) = then { w.check_unused(root, cx); }
                }
                else {
                    let msg = errors.iter().map(|e| crate::localized_format!("删除失败：{}", "Could not delete document: {}", crate::settings::diagnostic(e))).collect::<Vec<_>>().join("；");
                    w.show_toast_kind(crate::ui::ToastKind::Error, &msg, cx);
                    w.status = crate::app::SaveStatus::Failed(msg);
                }
                cx.notify();
            });
        }).detach();
    }

    /// What the unused-asset sweep (#237) reads besides the library: the
    /// sources every open editor holds — this window's and the others',
    /// quick notes included — that the disk does not (unsaved text, the
    /// snapshots Undo can still bring back), and the files opened on their own,
    /// whose pasted pictures are copied into the library's assets too.
    pub(crate) fn sweep_inputs(&self, cx: &Context<Self>) -> (Vec<String>, Vec<std::path::PathBuf>) {
        let mut live: Vec<String> = self.editor.as_ref().map(|e| e.read(cx).core.asset_refs()).unwrap_or_default();
        // This workspace is being updated: reading it again would panic.
        let me = cx.entity_id();
        for w in cx.windows().into_iter().filter_map(|w| w.downcast::<Workspace>()) {
            let Ok(ws) = w.entity(cx) else { continue };
            if ws.entity_id() == me { continue }
            if let Some(e) = &ws.read(cx).editor { live.extend(e.read(cx).core.asset_refs()); }
        }
        let outside = self.entries.iter().filter_map(|e| e.meta.path.as_ref().map(std::path::PathBuf::from)).collect();
        (live, outside)
    }

    pub(crate) fn sweep_failed(&mut self, e: &anyhow::Error, cx: &mut Context<Self>) {
        log::warn!("unused assets: {e:#}");
        self.show_toast_with(crate::design::Toast::new(ToastKind::Error, crate::settings::tr("读取文档库失败", "Reading the library failed"))
            .description(crate::localized_format!("文件都保持原样：{}", "Every file stays as it was: {}", e)), cx);
    }

    /// A folder's ⋯ › 检查未使用资源 (#237): take away the listed files that are
    /// still unused. The sweep runs again first, off the UI thread: a page
    /// restored or a picture brought back by Undo since the list was made
    /// keeps its file.
    fn remove_unused_assets(&mut self, root: std::path::PathBuf, names: Vec<(String, u64)>, cx: &mut Context<Self>) {
        if crate::FEI_NOTES || self.is_shared() || self.store.is_session()
            || !self.store.top_keys_dirs().iter().any(|(_, dir)| dir == &root)
        {
            return;
        }
        let (live, outside) = self.sweep_inputs(cx);
        cx.spawn(async move |this, cx| {
            let gone = cx.background_executor().spawn(async move {
                let still = crate::store::Store::unused_assets_at(root.clone(), live, outside)?;
                let names: Vec<String> = names.into_iter().map(|(n, _)| n).filter(|n| still.iter().any(|(s, _)| s == n)).collect();
                anyhow::Ok(crate::store::Store::remove_unused_assets(&root, &names))
            }).await;
            let _ = this.update(cx, |w, cx| match gone {
                Ok(0) => w.show_toast_kind(ToastKind::Info, crate::settings::text("资源都在使用中"), cx),
                Ok(n) => w.show_toast_kind(ToastKind::Success, &crate::localized_format!("已移出 {} 个未使用资源", "Moved {} unused assets out of the asset folder", n), cx),
                Err(e) => w.sweep_failed(&e, cx),
            });
        }).detach();
    }

    fn show_store_warnings(&mut self, cx: &mut Context<Self>) {
        self.show_store_warnings_from(&self.store.take_warnings(), cx);
    }

    pub(crate) fn show_store_warnings_from(&mut self, warnings: &[String], cx: &mut Context<Self>) {
        if !warnings.is_empty() {
            let msg = warnings.iter().map(|s| crate::settings::diagnostic(s)).collect::<Vec<_>>().join(crate::settings::tr("；", "; "));
            self.show_toast_kind(crate::ui::ToastKind::Error, &msg, cx);
            self.status = crate::app::SaveStatus::Failed(msg);
        }
    }

    /// A dialog takes focus as it opens, so ↩ can't reach the document
    /// beneath, and gives it back where it was once it closes (unless what
    /// the dialog did moved it on).
    pub(crate) fn dismiss_confirm(&mut self, cx: &mut Context<Self>) {
        self.confirm = None;
        self.after_save = None;
        cx.notify();
    }

    #[cfg(not(target_os = "ios"))]
    pub(crate) fn sync_confirm_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match (self.confirm.is_some(), self.confirm_return.is_some()) {
            (true, false) => {
                self.confirm_return = Some(window.focused(cx).map(|f| f.downgrade()));
                // 新建文件夹's name is typed right away (its ↩ makes the folder)
                if let Some(Confirm::NewFolder(f)) = &self.confirm { let f = f.focus_handle(cx); window.focus(&f, cx); return }
                window.focus(&self.confirm_focus, cx);
                // then the button ↩ answers (`autofocus`: 取消 on a delete, else the action)
                crate::design::focus::enter_later(&self.confirm_focus, window);
            }
            (false, true) => {
                let back = self.confirm_return.take().flatten().and_then(|f| f.upgrade());
                if !self.confirm_focus.contains_focused(window, cx) { return }
                match back.or_else(|| self.editor.as_ref().map(|e| e.read(cx).focus.clone())) {
                    Some(f) => window.focus(&f, cx),
                    None => window.focus(&self.focus, cx),
                }
            }
            _ => {}
        }
    }

    pub(crate) fn confirm_ok(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.confirm_current(window, cx);
    }

    pub(crate) fn confirm_current(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(c) = self.confirm.take() else { return };
        if crate::WEB_LIBRARY && matches!(&c, Confirm::Delete { .. } | Confirm::Restore(_)) {
            crate::gpui_compat::focus(window, &self.focus, cx);
        }
        match c {
            Confirm::Delete { ids, batch, .. } => {
                if batch {
                    self.batch = None;
                }
                if self.is_shared() && ids.iter().all(|id| !self.entries.iter().any(|e| &e.id == id)) {
                    self.personal_action(window, cx, move |w, window, cx| w.delete_docs(&ids, window, cx));
                } else { self.delete_docs(&ids, window, cx); }
            }
            #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
            Confirm::DeleteSharedFolder { room, id, .. } => self.delete_shared_folder(room, id, window, cx),
            #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
            Confirm::DeleteSharedDocument { room, id, .. } =>
                self.change_shared_trash(room, id, crate::sharing::SharedTrashAction::DeleteDocument, window, cx),
            #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
            Confirm::EndSharing { room } => self.end_shared_document(room, window, cx),
            Confirm::Restore(id) => {
                #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
                if self.handle_linked_trash(&id, crate::sharing::SharedTrashAction::Restore, window, cx) { return; }
                self.restore_doc(&id, cx);
            }
            Confirm::Purge(id) => {
                #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
                if self.handle_linked_trash(&id, crate::sharing::SharedTrashAction::Purge, window, cx) { return; }
                self.purge_doc(&id, cx);
            }
            Confirm::EmptyTrash(ids) => {
                let success = if self.trash.iter().all(|entry| ids.contains(&entry.id)) { "已清空回收站" } else { "已彻底删除" };
                self.purge_trash(ids, crate::settings::text(success), true, None, cx);
            }
            Confirm::EmptyTrashOf(key, _, _) => self.empty_trash_of(&key, cx),
            Confirm::RemoveUnused(root, files) => self.remove_unused_assets(root, files, cx),
            Confirm::ClearHistory(lib, _, _) => {
                if !crate::FEI_NOTES { crate::cloud::Cloud::clear_history(&lib, cx); }
            }
            Confirm::PurgeLibrary(lib, _) => {
                if !crate::FEI_NOTES { crate::cloud::Cloud::purge_library(&lib, cx); }
            }
            Confirm::RemoveFromCloud(key, _) => {
                if !crate::FEI_NOTES { self.remove_from_cloud(&key, cx); }
            }
            Confirm::ClearBrowser(_) => {
                if !crate::FEI_NOTES { crate::cloud::Cloud::sign_in(cx); }
            }
            Confirm::DeleteAccount(_) => {
                if !crate::FEI_NOTES { crate::cloud::Cloud::delete_account(cx); }
            }
            Confirm::RotateKey => {
                if !crate::FEI_NOTES { crate::cloud::Cloud::rotate_key(cx); }
            }
            Confirm::Convert { id, markdown, .. } => {
                if !crate::FEI_NOTES { self.convert_doc(&id, markdown, window, cx); }
            }
            Confirm::NewFolder(field) => {
                if !crate::FEI_NOTES { self.make_top_folder(&field.read(cx).text); }
            }
            Confirm::Migrate(_) => self.migrate_library(window,cx),
            Confirm::AddFolder(ask) => self.add_asked_folder(ask, window, cx),
            Confirm::RemoveFolder(key, _) => self.remove_folder(&key, window, cx),
            Confirm::Import { what,target } => self.import_dropped(what,target,window,cx),
            #[cfg(all(target_family = "wasm", feature = "web-sync"))]
            Confirm::MoveIntoOwnedShare { ids, route, .. } => {
                if self.flush(cx) {
                    match crate::browser_sync::stage_owner_move(&ids, &route) {
                        Ok(()) => self.show_toast_kind(crate::ui::ToastKind::Info,
                            crate::settings::tr("正在移入共享文件夹", "Moving into shared folder"), cx),
                        Err(error) => self.show_toast_kind(crate::ui::ToastKind::Error, &error.to_string(), cx),
                    }
                }
            }
            #[cfg(any(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync")))]
            Confirm::DiscardOfflineRecovery(id) => self.resolve_offline_recovery(&id, false, window, cx),
            Confirm::Refs { document, show, no_ask,
                #[cfg(all(target_family = "wasm", feature = "web-sync"))]
                target,
            } => {
                #[cfg(all(target_family = "wasm", feature = "web-sync"))]
                if self.web_reference_target(&document).as_deref() != Some(target.as_str()) { return; }
                if self.current.as_deref() == Some(&document) && self.set_refs_hidden(!show, cx) && no_ask {
                    let mut s = self.store.settings();
                    s.refs_hide_no_ask = true;
                    let _ = self.store.save_settings(&s);
                }
            }
            Confirm::SaveFailed => self.resolve_save_failed(true, window, cx),
            #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
            Confirm::StartCloudTrial => self.trial_action(true, window, cx),
            #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
            Confirm::SwitchCloudLibrary { cloud, copy_local } => self.select_library(match (cloud, copy_local) {
                (true, true) => crate::cloud_restore::LibrarySelection::CopyToCloud,
                (true, false) => crate::cloud_restore::LibrarySelection::Cloud,
                (false, _) => crate::cloud_restore::LibrarySelection::Local,
            }, cx),
            #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
            Confirm::RestoreLibraryBackup(prepared) => self.restore_library_backup(*prepared, cx),
            #[cfg(any(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync")))]
            Confirm::CloudVersions { id, selected, versions } => {
                if let Some(sequence) = selected {
                    #[cfg(all(target_family = "wasm", feature = "web-sync"))]
                    if crate::browser_sync::cloud_read_only() {
                        if let Some((_, time, _)) = versions.into_iter().find(|(version, _, _)| *version == sequence) {
                            self.preview_cloud_version(&id, sequence, time, cx);
                        }
                        return;
                    }
                    let _ = versions;
                    self.restore_cloud_version(&id, sequence, window, cx);
                }
            }
        }
        cx.notify();
    }

    /// Summarize references once, from the current library's visible entries.
    /// Documents going to Trash together do not need a warning about each other.
    pub(crate) fn prepare_delete(&mut self, ids: Vec<String>, batch: bool) {
        use std::collections::HashSet;
        let tree = crate::tree::Tree::new(&self.entries);
        let targets: HashSet<_> = ids.iter().flat_map(|id| tree.subtree(id)).collect();
        let parents: HashSet<String> = self.entries.iter().filter(|e| !targets.contains(e.id.as_str())
            && e.links.iter().any(|l| targets.contains(l.target.as_str()))).map(|e| e.id.clone()).collect();
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        let parents = {
            let mut parents = parents;
            let mut by_root = std::collections::HashMap::<&str, HashSet<String>>::new();
            for e in self.entries.iter().filter(|e| e.meta.database && targets.contains(e.id.as_str())) {
                by_root.entry(&e.top).or_default().insert(e.id.clone());
            }
            for databases in by_root.values() {
                if let Ok(found) = self.store.with(databases.iter().next().map(String::as_str), |s| s.linked_database_parents(databases)) {
                    parents.extend(found);
                }
            }
            parents
        };
        let mut references: Vec<_> = self.entries.iter().filter(|e| parents.contains(&e.id) && !targets.contains(e.id.as_str()))
            .map(|e| display_title(&e.title)).collect();
        references.sort();
        self.confirm = Some(Confirm::Delete { ids, batch, references });
    }

    pub(crate) fn confirmation_text(&self, cx: &App) -> Option<(String,String,&'static str,bool)> {
        let _ = cx;
        let c = self.confirm.as_ref()?;
        let title_of = |id: &str| {
            self.entries
                .iter()
                .chain(self.folder_drag.personal_rows.iter().flatten())
                .find(|e| e.id == id)
                .map(|e| display_title(&e.title))
                .or_else(|| self.trash.iter().find(|t| t.id == id).map(|t| display_title(&t.title)))
                .unwrap_or_default()
        };
        Some(match c {
            #[cfg(all(target_family = "wasm", feature = "web-sync"))]
            Confirm::MoveIntoOwnedShare { ids, title, .. } => (
                crate::settings::tr("移入共享文件夹", "Move into shared folder").into(),
                crate::localized_format!("将 {} 项移入「{}」。这个文件夹的所有成员都能访问移入的文档及子文件夹。",
                    "Move {} items into “{}”. Everyone with access to this folder can access the moved documents and subfolders.", ids.len(), title),
                crate::settings::tr("移入并共享", "Move and share"), false,
            ),
            #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
            Confirm::EndSharing { room } => {
                let action = self.shared_end_label(room,cx);
                let effect = self.shared_end_effect(room,cx);
                let name = display_title(&room.title);
                (action.into(), format!("{name}\n{effect}"), action, true)
            },
            #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
            Confirm::DeleteSharedFolder { room, id, title } => (
                crate::localized_format!("是否删除： {}？", "Delete {}?", display_title(title)),
                if id == &room.scope.note {
                    crate::settings::tr("删除会结束此文件夹的共享，内容将进入回收站。", "Deleting ends sharing for this folder and moves its contents to Trash.")
                } else {
                    crate::settings::tr("此文件夹及其内容将从协作成员的列表移除，并进入回收站。", "The folder and its contents will be removed for collaborators and moved to Trash.")
                }.into(),
                crate::settings::text("删除"),
                true,
            ),
            #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
            Confirm::DeleteSharedDocument { title, .. } => (
                crate::localized_format!("是否删除： {}？", "Delete {}?", display_title(title)),
                crate::settings::tr("此文档将从协作成员的列表移除，并进入回收站。", "The document will be removed for collaborators and moved to Trash.").into(),
                crate::settings::text("删除"),
                true,
            ),
            Confirm::Delete { ids, batch, references } => (
                if *batch || ids.len() > 1 { crate::localized_count!(ids.len(), "是否删除所选的 {} 项？", "Delete the {} selected item?", "Delete the {} selected items?", ids.len()) } else { crate::localized_format!("是否删除： {}？", "Delete {}?", title_of(&ids[0])) },
                {
                    let mut message = if ids.iter().any(|id| crate::web_shared_route(id)) { crate::settings::tr(
                    "所选内容将移入回收站，所有共享成员都将看不到这些内容。", "The selected items will be moved to Trash and removed from view for every member.") }
                else if crate::WEB_LIBRARY { crate::settings::tr("所选内容将移入回收站，可以恢复。", "The selected items will be moved to Trash, where you can restore them.") }
                else { crate::settings::text("删除的内容将进入回收站，30 天后自动彻底删除") }.to_string();
                    if let Some(first) = references.first() {
                        let warning = if references.len() == 1 {
                            crate::localized_format!("《{}》引用了所选内容。删除后，其中的链接或内嵌表将暂时无法打开。", "“{}” references this content. Its link or embedded table will be unavailable after deletion.", first)
                        } else {
                            crate::localized_format!("《{}》等 {} 篇文档引用了所选内容。删除后，其中的链接或内嵌表将暂时无法打开。", "“{}” and other documents ({} in total) reference this content. Their links or embedded tables will be unavailable after deletion.", first, references.len())
                        };
                        message.push('\n');
                        message.push_str(&warning);
                    }
                    message
                },
                crate::settings::text("删除"),
                true,
            ),
            Confirm::Restore(id) if self.trash_kind(id).0 => (
                crate::settings::tr("恢复文件夹？", "Restore Folder?").into(),
                crate::settings::tr("文件夹及其内容将恢复到原位置。", "The folder and its contents will return to their original location.").into(),
                crate::settings::tr("恢复文件夹", "Restore Folder"), false),
            Confirm::Restore(_) => (crate::settings::text("确认恢复？").to_string(), crate::settings::text("确认后将恢复至原位置").to_string(), crate::settings::text("恢复"), false),
            Confirm::EmptyTrash(ids) => (
                crate::settings::text("确认清空回收站？").to_string(),
                crate::localized_count!(ids.len(), "回收站中的 {} 项将被彻底删除，无法恢复", "The {} item in the Trash will be deleted permanently. This cannot be undone.", "The {} items in the Trash will be deleted permanently. This cannot be undone.", ids.len()),
                crate::settings::text("清空"),
                true,
            ),
            Confirm::Purge(id) if self.trash_kind(id).0 => (
                crate::settings::tr("彻底删除文件夹？", "Permanently Delete Folder?").into(),
                crate::settings::tr("删除后，文件夹及其内容将无法恢复。", "The folder and its contents cannot be recovered.").into(),
                crate::settings::tr("彻底删除文件夹", "Permanently Delete Folder"), true),
            Confirm::Purge(_) => (crate::settings::text("确认彻底删除？").to_string(), crate::settings::text("彻底删除后，该页面及其子页面将无法恢复").to_string(), crate::settings::text("删除"), true),
            #[cfg(any(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync")))]
            Confirm::DiscardOfflineRecovery(_) => (
                crate::settings::tr("删除离线恢复副本？", "Delete Offline Recovery Copy?").into(),
                if crate::WEB_LIBRARY { crate::settings::tr("此副本将从此浏览器移除。", "This copy will be removed from this browser.") }
                else { crate::settings::tr("此副本将从这台 Mac 移除。", "This copy will be removed from this Mac.") }.into(),
                crate::settings::text("删除"), true,
            ),
            Confirm::Refs { show: false, .. } => (
                crate::settings::text("是否隐藏引用列表？").to_string(),
                crate::settings::text("选择隐藏后，协作者将无法查看本文的引用列表。如需重新显示，可点击文档右上角的更多按钮“...”，打开“显示引用列表”开关。").to_string(),
                crate::settings::text("隐藏"),
                false,
            ),
            Confirm::Refs { show: true, .. } => (crate::settings::text("是否显示引用列表？").to_string(), crate::settings::text("选择显示后，协作者可再次查看本文的引用列表。").to_string(), crate::settings::text("显示"), false),
            Confirm::EmptyTrashOf(_, name, n) => (
                crate::localized_format!("清空「{}」的回收站？", "Empty the Trash of “{}”?", name),
                format!("{} {}", crate::localized_count!(*n, "回收站中的 {} 项将被彻底删除，无法恢复。", "The {} item in its Trash will be deleted permanently. This cannot be undone.", "The {} items in its Trash will be deleted permanently. This cannot be undone.", *n),
                    crate::settings::tr("之后会检查哪些图片和附件不再被使用，由你决定是否移除。", "Afterwards, the pictures and attachments nothing uses any more are listed for you to remove.")),
                crate::settings::tr("清空", "Empty"),
                true,
            ),
            Confirm::ClearHistory(_, name, bytes) => (
                crate::localized_format!("清除「{}」的历史版本？", "Clear the version history of “{}”?", name),
                crate::localized_format!("云端会只保留这个文件夹现在的文件，旧版本和删掉的文件（{}）会立即删除，无法找回；各设备上的文件不受影响。", "The cloud keeps only the folder’s files as they are now; older versions and deleted files ({}) are removed at once and can’t be restored. Files on your devices are not affected.", crate::cloud::ui::size(*bytes)),
                crate::settings::tr("清除历史版本", "Clear History"),
                true,
            ),
            Confirm::PurgeLibrary(_, name) => (
                crate::localized_format!("永久删除「{}」？", "Delete “{}” permanently?", name),
                crate::settings::tr("云端的这个文件夹和它的历史版本会立即删除，无法找回；各设备上已有的文件不受影响。", "This folder and its version history are deleted from the cloud at once and can’t be restored. Files already on your devices are not affected.").to_string(),
                crate::settings::tr("永久删除", "Delete Permanently"),
                true,
            ),
            Confirm::RemoveUnused(_, files) => (
                crate::settings::text("清理未使用资源").to_string(),
                crate::localized_format!("{} 个文件（{}）将移到文档库的 .quiet/removed-assets 文件夹，{} 天后自动删除；在此之前可以从那里拖回 .assets。", "{} files ({}) will be moved to .quiet/removed-assets in the library and deleted after {} days; until then they can be dragged back to .assets.",
                    files.len(), crate::docinfo::format_size(files.iter().map(|(_, n)| n).sum()), crate::store::TRASH_DAYS),
                crate::settings::text("移出"),
                true,
            ),
            Confirm::Migrate(reason) => {
                use crate::store::{ConsentReason, DeviceHint, SyncService};
                let why = match reason {
                    ConsentReason::Synced(SyncService::Provider(p)) => crate::localized_format!("文档库在 {p} 同步的文件夹里。", "The library is in a folder synced by {p}. "),
                    ConsentReason::Synced(_) => crate::settings::tr("文档库在 iCloud 云盘里。", "The library is in iCloud Drive. ").to_string(),
                    ConsentReason::OtherDevice(DeviceHint::MissingFile(p)) => crate::localized_format!("这个文档库可能也在别的电脑上使用（单独打开过的文件 {p} 不在这台电脑上）。", "This library may also be used on another computer (a file opened on its own, {p}, isn't on this one). "),
                    ConsentReason::OtherDevice(DeviceHint::SyncCopy(n)) => crate::localized_format!("这个文档库可能也在别的电脑上使用（同步留下了 {n}）。", "This library may also be used on another computer (sync left {n} behind). "),
                    ConsentReason::Restored => crate::settings::tr("你之前把文档库恢复成了原来的存放方式。", "You went back to the old layout before. ").to_string(),
                };
                (
                    crate::settings::tr("把文档库改为真实文件夹？", "Move the library to real folders?").to_string(),
                    why + if cfg!(target_os = "macos") { crate::settings::tr(
                        "改完后，在访达里看到的文件夹和文件就是侧栏里的样子，文件以标题命名。别的电脑上的旧版 Quiet 打不开改过的文档库，请先把它们更新到最新版本。原来的文件会在文档库的 .quiet 文件夹里保留 30 天。",
                        "Afterwards, Finder shows the same folders and files as the sidebar, each file named by its title. Older versions of Quiet on other computers can't open the moved library, so update them first. The old files are kept in the library's .quiet folder for 30 days.") }
                    else if cfg!(target_os = "windows") { crate::settings::tr(
                        "改完后，在文件资源管理器里看到的文件夹和文件就是侧栏里的样子，文件以标题命名。别的电脑上的旧版 Quiet 打不开改过的文档库，请先把它们更新到最新版本。原来的文件会在文档库的 .quiet 文件夹里保留 30 天。",
                        "Afterwards, File Explorer shows the same folders and files as the sidebar, each file named by its title. Older versions of Quiet on other computers can't open the moved library, so update them first. The old files are kept in the library's .quiet folder for 30 days.") }
                    else { crate::settings::tr(
                        "改完后，在文件管理器里看到的文件夹和文件就是侧栏里的样子，文件以标题命名。别的电脑上的旧版 Quiet 打不开改过的文档库，请先把它们更新到最新版本。原来的文件会在文档库的 .quiet 文件夹里保留 30 天。",
                        "Afterwards, your file manager shows the same folders and files as the sidebar, each file named by its title. Older versions of Quiet on other computers can't open the moved library, so update them first. The old files are kept in the library's .quiet folder for 30 days.") },
                    crate::settings::tr("改用文件夹", "Move"),
                    false,
                )
            }
            Confirm::RemoveFolder(_, name) if crate::cloud::sync_first() => (
                crate::localized_format!("移除「{}」？", "Remove “{}”?", name),
                crate::settings::tr("它会从列表里去掉，文件不会删除，仍可以在「文件」App 的「我的 iPhone › Quiet」里找到。", "It leaves the list; nothing is deleted, and its files stay in the Files app under On My iPhone › Quiet.").to_string(),
                crate::settings::tr("移除", "Remove"),
                false,
            ),
            Confirm::RemoveFolder(_, name) => (
                crate::localized_format!("从侧栏移除「{}」？", "Remove “{}” from the sidebar?", name),
                crate::settings::tr("只是从侧栏去掉，文件夹里的文件不会删除。以后重新打开这个文件夹，置顶、历史版本和回收站都还在。", "It only leaves the sidebar; nothing in the folder is deleted. Open the folder again later and its pins, history and Trash are still there.").to_string(),
                crate::settings::tr("移除", "Remove"),
                false,
            ),
            Confirm::RemoveFromCloud(_, name) if crate::cloud::web_client() => (
                crate::localized_format!("从云端删除「{}」？", "Remove “{}” from the cloud?", name),
                crate::settings::tr("云端的这个文件夹会删除，所有设备都不再同步它，这个浏览器里的副本也会移除；其他设备上已有的文件会保留。30 天内可以在 设置 › 同步 里找回。", "The folder is removed from the cloud and stops syncing on all your devices; the copy in this browser goes too, and files already on your other devices stay. You can restore it in Settings › Sync for 30 days.").to_string(),
                crate::settings::tr("从云端删除", "Remove from Cloud"),
                true,
            ),
            Confirm::RemoveFromCloud(_, name) if crate::cloud::sync_first() => (
                crate::localized_format!("从云端删除「{}」？", "Remove “{}” from the cloud?", name),
                crate::settings::tr("云端的这个文件夹会删除，所有设备都不再同步它，这台设备上的副本也会移除；其他设备上已有的文件会保留。30 天内可以在 设置 › 同步 里找回。", "The folder is removed from the cloud and stops syncing on all your devices; the copy on this device goes too, and files already on your other devices stay. You can restore it in Settings › Sync for 30 days.").to_string(),
                crate::settings::tr("从云端删除", "Remove from Cloud"),
                true,
            ),
            Confirm::RemoveFromCloud(_, name) => (
                crate::localized_format!("从云端删除「{}」？", "Remove “{}” from the cloud?", name),
                crate::settings::tr("云端的这个文件夹会删除，别的电脑不再收到它的改动；这台电脑上的文件都会保留。30 天内可以在 设置 › 同步 里找回。", "The folder is removed from the cloud and your other computers stop getting its changes; the files on this computer stay. You can restore it in Settings › Sync for 30 days.").to_string(),
                crate::settings::tr("从云端删除", "Remove from Cloud"),
                true,
            ),
            Confirm::ClearBrowser(files) => {
                let names = files.iter().take(3).cloned().collect::<Vec<_>>().join(crate::settings::tr("、", ", "));
                let which = if files.len() > 3 { crate::localized_format!("{} 等 {} 个文件", "{} and others, {} files in all", names, files.len()) } else { names };
                (
                    crate::settings::tr("登录已失效", "You’ve been signed out").to_string(),
                    crate::localized_format!("这个浏览器里有改动还没上传到云端：{}。重新登录会接着上传；也可以先下载这些文件，再清除这个浏览器里的副本。", "Some changes in this browser haven’t reached the cloud: {}. Sign in again to upload them, or download these files and then clear this browser’s copies.", which),
                    crate::settings::tr("重新登录", "Sign in again"),
                    false,
                )
            }
            Confirm::DeleteAccount(email) if crate::cloud::sync_first() => (
                crate::settings::tr("注销账号？", "Delete your account?").to_string(),
                crate::localized_format!("{} 的账号和云端的所有文件夹、历史版本会立即删除，无法找回；用 Apple 登录的，也会解除对 Quiet 的授权。这台设备上的文件仍在「文件」App 里。", "The account {} and every folder and version in the cloud are deleted right away and can’t be restored; if you signed in with Apple, Quiet’s access is revoked too. Files on this device stay in the Files app.", email),
                crate::settings::tr("注销账号", "Delete Account"),
                true,
            ),
            Confirm::DeleteAccount(email) => (
                crate::settings::tr("注销账号？", "Delete your account?").to_string(),
                crate::localized_format!("{} 的账号和云端的所有文件夹、历史版本会立即删除，无法找回。这台电脑上的文件夹和文件都会保留。", "The account {} and every folder and version in the cloud are deleted right away and can’t be restored. Folders and files on this computer stay.", email),
                crate::settings::tr("注销账号", "Delete Account"),
                true,
            ),
            Confirm::RotateKey => (
                crate::settings::tr("更换服务器密钥？", "Change the server key?").to_string(),
                crate::settings::tr("旧的连接链接会立即失效，已经连接的设备不受影响。新的链接只显示一次。", "The old connection link stops working at once; devices already connected stay connected. The new link is shown only once.").to_string(),
                crate::settings::tr("更换密钥", "Change Key"),
                false,
            ),
            Confirm::Convert { markdown, losses, .. } => (
                if *markdown { crate::settings::tr("转换为 Markdown？", "Convert to Markdown?") } else { crate::settings::tr("转换为 Quiet 文档？", "Convert to a Quiet document?") }.to_string(),
                crate::localized_format!("转换后会丢失：{}。原文件会移到回收站，可以从那里恢复。", "Converting drops {}. The original file goes to the Trash, where you can restore it.",
                    losses.iter().map(|l| crate::docmenu::loss_label(*l)).collect::<Vec<_>>().join(crate::settings::tr("、", ", "))),
                crate::settings::tr("转换", "Convert"),
                false,
            ),
            Confirm::Import { what, target } => {
                let place = self.drop_place(target);
                let what_s = match what {
                    crate::app::DropImport::Files(p) if p.len() == 1 => crate::localized_format!("「{}」", "“{}”", p[0].file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()),
                    crate::app::DropImport::Files(p) => crate::localized_format!("这 {} 项", "these {} items", p.len()),
                    #[cfg(all(target_family = "wasm", feature = "web-sync"))]
                    crate::app::DropImport::Browser { count, .. } => crate::localized_count!(*count, "这 {} 项", "{} item", "these {} items", count),
                };
                (
                    crate::localized_format!("是否将{}导入到「{}」？", "Import {} into “{}”?", what_s, place),
                    crate::settings::tr("会复制一份到文档库里，原文件不会改动。", "A copy goes into the library; the original file is left as it is.").to_string(),
                    crate::settings::tr("导入", "Import"),
                    false,
                )
            }
            Confirm::AddFolder(ask) => {
                let name = ask[0].0.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let why = crate::localized_format!("这个文件夹里有 {} 多个文件。", "This folder holds more than {} files. ", crate::loading::grouped(fdl_core::shown::SURVEY_LIMIT));
                (
                    crate::localized_format!("添加「{}」？", "Add “{}”?", name),
                    why + crate::settings::tr("Quiet 只显示其中的 Markdown 文件和 Quiet 文档，不进入依赖、构建产物和 .gitignore 忽略的文件夹；添加后，文件夹里会多一个隐藏的 .quiet 文件夹。",
                        "Quiet shows only its Markdown files and Quiet documents, and skips dependencies, build output and what .gitignore leaves out. Adding it puts a hidden .quiet folder inside."),
                    crate::settings::tr("添加", "Add"),
                    false,
                )
            }
            Confirm::NewFolder(_) => (
                crate::settings::tr("新建文件夹", "New Folder").to_string(),
                if matches!(crate::cloud::Cloud::status(cx).account, fdl_core::remote::cloud::status::AccountState::SignedIn { .. }) { crate::settings::tr("文件夹在云端，登录这个账号的设备都会同步它。", "The folder is in the cloud; every device signed in to this account syncs it.") }
                else { crate::settings::tr("文件夹只保存在这个浏览器里。", "The folder is kept in this browser only.") }.to_string(),
                crate::settings::text("新建"),
                false,
            ),
            Confirm::SaveFailed => (
                crate::settings::text("文档保存失败").to_string(),
                crate::localized_format!("{}。可以重试或另存副本；重新载入将放弃未保存的修改并载入磁盘内容。", "{}. Retry or save a copy. Reload discards unsaved changes and loads the document from disk.", self.save_error()),
                crate::settings::text("重试"),
                false,
            ),
            #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
            Confirm::StartCloudTrial => (
                crate::settings::tr("开始 7 天试用？", "Start a 7-day trial?").into(),
                crate::settings::tr("确认后开始计时。同一 iCloud 账户的设备共用这 7 天。试用不会自动续费，本机文档库始终免费使用。",
                    "The trial starts when you confirm and is shared across devices on this iCloud account. It won’t renew automatically. The local library stays free to use.").into(),
                crate::settings::tr("开始试用", "Start Trial"),
                false,
            ),
            #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
            Confirm::SwitchCloudLibrary { cloud: true, .. } => (
                crate::settings::tr("开启 iCloud 同步？", "Enable iCloud sync?").into(),
                if cfg!(target_os = "ios") { crate::settings::tr("飞记将打开 iCloud 文档库，本机文档会保留。",
                    "Fei Notes will open your iCloud library and keep your local documents.").into() }
                else { crate::settings::tr("飞记将自动重启并打开 iCloud 文档库。本机文档会保留。",
                    "Fei Notes will restart and open your iCloud library. Your local documents will be kept on this Mac.").into() },
                crate::settings::tr("开启同步", "Enable Sync"),
                false,
            ),
            #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
            Confirm::SwitchCloudLibrary { cloud: false, .. } => (
                crate::settings::tr("关闭 iCloud 同步？", "Turn off iCloud sync?").into(),
                if cfg!(target_os = "ios") { crate::settings::tr("飞记将打开本机文档库，iCloud 文档和待上传的改动会保留。",
                    "Fei Notes will open your local library and keep your iCloud documents and pending changes.").into() }
                else { crate::settings::tr("飞记将自动重启并打开本机文档库。iCloud 文档和待上传的改动会保留。",
                    "Fei Notes will restart and open your local library. Your iCloud documents and pending changes are kept.").into() },
                crate::settings::tr("切换到本机", "Switch to Local"),
                true,
            ),
            #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
            Confirm::RestoreLibraryBackup(prepared) => backup_confirmation(prepared),
            #[cfg(any(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync")))]
            Confirm::CloudVersions { .. } => {
                #[cfg(all(target_family = "wasm", feature = "web-sync"))]
                if crate::browser_sync::cloud_read_only() {
                    return Some((
                        crate::settings::tr("iCloud 历史版本", "iCloud Version History").into(),
                        crate::settings::tr("选择一个版本查看正文。", "Choose a version to view its contents.").into(),
                        crate::settings::tr("查看版本", "View Version"),
                        false,
                    ));
                }
                (
                    crate::settings::tr("iCloud 历史版本", "iCloud Version History").into(),
                    crate::settings::tr("选择一个版本，恢复为一篇新的文档。", "Choose a version to restore as a new document.").into(),
                    crate::settings::tr("恢复副本", "Restore a Copy"),
                    false,
                )
            },
        })
    }

    /// The confirmation dialog: a modal (white, radius 16), a 15pt
    /// semibold title, one line of 13pt body, 取消 and the action button on
    /// the right.
    pub(crate) fn render_confirm(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let c = self.confirm.as_ref()?;
        let (title, body, action, danger) = self.confirmation_text(cx)?;
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        let copy_choice = if let Confirm::SwitchCloudLibrary { cloud: true, copy_local } = c {
            Some(div().id("confirm-copy-local").mt(px(14.)).flex().items_center().gap(px(8.))
                .cursor_pointer().text_size(px(13.)).line_height(px(20.))
                .child(crate::ui::checkbox(*copy_local))
                .child(ui_para(crate::settings::tr("同时复制本机文档到 iCloud", "Also copy local documents to iCloud")))
                .on_click(cx.listener(|w, _, _, cx| {
                    if let Some(Confirm::SwitchCloudLibrary { copy_local, .. }) = &mut w.confirm { *copy_local = !*copy_local; }
                    cx.notify();
                })))
        } else { None };
        #[cfg(not(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync")))]
        let copy_choice = None::<Stateful<Div>>;
        #[cfg(any(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync")))]
        let (version_list, ready) = if let Confirm::CloudVersions { versions, selected, .. } = c {
            let list = div().id("cloud-version-list").mt(px(12.)).max_h(px(220.)).overflow_y_scroll()
                .children(versions.iter().map(|(sequence, time, preview)| {
                    let sequence = *sequence;
                    let active = *selected == Some(sequence);
                    div().id(SharedString::from(format!("cloud-version-{sequence}"))).flex().items_center().gap(px(8.))
                        .px(px(8.)).py(px(6.)).rounded(px(8.)).cursor_pointer().hover(row_hover)
                        .child(crate::transfer::radio(active))
                        .child(div().flex_1().min_w_0().flex().flex_col().text_size(px(13.)).line_height(px(20.))
                            .child(time.clone())
                            .when(!preview.trim().is_empty(), |column| column
                                .child(div().truncate().text_size(px(12.)).text_color(Theme::text_caption()).child(preview.clone()))))
                        .on_click(cx.listener(move |w, _, _, cx| {
                            if let Some(Confirm::CloudVersions { selected, .. }) = &mut w.confirm { *selected = Some(sequence); cx.notify(); }
                        }))
                }));
            (Some(list), selected.is_some())
        } else { (None, true) };
        #[cfg(not(any(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync"))))]
        let (version_list, ready) = (None::<Stateful<Div>>, true);
        let attached = copy_choice.is_some() && cfg!(target_os = "macos");
        let no_ask = match c {
            Confirm::Refs { show: false, no_ask, .. } => Some(*no_ask),
            _ => None,
        };
        let ok = if danger { Button::destructive("confirm-ok") } else { Button::primary("confirm-ok") }.label(action).when(!danger, |b| b.autofocus())
            .when(cfg!(feature = "devtools"), |button| button.relative().child(self.home.track("qa-confirm-ok")));
        let max_width = px(if matches!(c, Confirm::SaveFailed) || version_list.is_some() { 520. } else { 400. });
        let width = (window.viewport_size().width - px(32.)).min(max_width);
        // The dialog holds focus while it is up (`sync_confirm_focus`): ↩ and Esc are its own keys.
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        let priority = if matches!(c, Confirm::EndSharing { .. }) { 6 } else { 3 };
        #[cfg(not(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync")))]
        let priority = 3;
        let dialog = Dialog::alert("confirm-dialog")
            .key_context("Confirm")
            .map(|d| crate::design::focus::trap(d, &self.confirm_focus))
            .on_action(cx.listener(move |w, _: &ConfirmOk, window, cx| {
                if crate::design::focus::on_button(window) { cx.propagate(); }
                else if danger { w.dismiss_confirm(cx); }
                else if ready { w.confirm_current(window, cx); }
            }))
            .on_action(cx.listener(|w, _: &ConfirmCancel, _, cx| w.dismiss_confirm(cx)))
            .w(width)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .title(title)
            .description(body)
            .children(version_list)
            .when_some(match c { Confirm::NewFolder(field) => Some(field.clone()), _ => None }, |d, field| {
                d.child(crate::design::Field::new("new-folder-name").child(div().flex_1().min_w_0().child(field)))
            })
            .footer(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(div().flex_1().children(no_ask.map(|on| {
                        crate::design::focus::focusable(div()
                            .id("confirm-no-ask")
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .cursor_control()
                            .on_click(cx.listener(|w, _, _, cx| {
                                if let Some(Confirm::Refs { no_ask, .. }) = &mut w.confirm {
                                    *no_ask = !*no_ask;
                                }
                                cx.notify();
                            }))
                            .child(Checkbox::new(on))
                            .child(ui_text(crate::settings::text("不再提示"))), 6.)
                    })))
                    .child(Button::outline("confirm-cancel").label(if matches!(c, Confirm::Migrate(_)) { crate::settings::tr("稍后", "Later") } else { crate::settings::text("取消") }).when(danger, |b| b.autofocus()).on_click(cx.listener(|w, _, _, cx| {
                        // 稍后 asks again in a week, not at every launch.
                        if matches!(w.confirm, Some(Confirm::Migrate(_))) { crate::settings::migrate_later(); }
                        w.dismiss_confirm(cx);
                    })))
                    .when(matches!(c, Confirm::ClearBrowser(_)), |d| {
                        d.child(Button::outline("confirm-download").label(crate::settings::tr("下载这些文件", "Download these files")).on_click(cx.listener(|_, _, _, cx| crate::cloud::Cloud::export_unsynced(cx))))
                        .child(Button::destructive("confirm-clear").label(crate::settings::tr("清除", "Clear")).on_click(cx.listener(|w, _, _, cx| {
                            w.confirm = None;
                            crate::cloud::Cloud::forget_browser(cx);
                            cx.notify();
                        })))
                    })
                    .when(matches!(c, Confirm::SaveFailed), |d| {
                        d.child(Button::outline("confirm-save-copy").label(crate::settings::tr("另存副本", "Save a copy")).on_click(cx.listener(|w, _, window, cx| {
                            w.save_failed_copy(window, cx);
                        })))
                        .child(Button::destructive("confirm-discard").label(crate::settings::tr("重新载入", "Reload")).on_click(cx.listener(|w, _, window, cx| {
                            w.confirm = None;
                            w.resolve_save_failed(false, window, cx);
                        })))
                    })
                    .child(ok.when(!ready, |b| b.opacity(0.45).cursor_default()).when(ready, |b| b.on_click(cx.listener(|w, _, window, cx| {
                        w.confirm_current(window,cx);
                    })))),
            );
        Some(
            deferred(
                crate::design::scrim()
                    .id("confirm-mask")
                    .when(attached, |d| d.items_start().pt(px(44.)))
                    .when(!attached, |d| d.items_center())
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(dialog),
            )
            .with_priority(priority)
            .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{RowIcon, TrashEntry, row_icon};
    use crate::store::{DocKind, Meta};

    fn entry(meta: Meta, icon: Option<&str>) -> TrashEntry {
        TrashEntry { id: "x".into(), title: "t".into(), icon: icon.map(Into::into), deleted: 0, parent: None, folder: meta.folder.is_some(), share_root: None, meta }
    }

    #[test]
    fn rows_show_what_they_were() {
        let folder = Meta { folder: Some("夹".into()), ..Default::default() };
        assert_eq!(row_icon(&entry(folder, None)), RowIcon::Glyph("folder"));
        assert_eq!(row_icon(&entry(Meta::default(), None)), RowIcon::Glyph("doc"));
        assert_eq!(row_icon(&entry(Meta::default(), Some("🌱"))), RowIcon::Emoji("🌱"));
        assert_eq!(row_icon(&entry(Meta { markdown: true, ..Default::default() }, None)), RowIcon::Glyph("doc-md"));
        assert_eq!(row_icon(&entry(Meta { kind: DocKind::Board, ..Default::default() }, None)), RowIcon::Glyph("board"));
        assert_eq!(row_icon(&entry(Meta { kind: DocKind::Table, ..Default::default() }, None)), RowIcon::Glyph("doc-table"));
    }
}
