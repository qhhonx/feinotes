//! Shared controls for the library home and folder headers.

use super::{HomeSort, HomeTab, SortDir};
use crate::app::{View, Workspace};
use crate::design::{Align, Button, ButtonSize, MenuItem, MenuLabel, MenuSeparator, Popover, hang};
use crate::settings::tr;
use crate::store::Entry;
use crate::theme::Theme;
use crate::ui::{TipExt, TitleBarExt};
use gpui::{prelude::FluentBuilder, *};

impl Workspace {
    pub(crate) fn dismiss_library_view_menu(&mut self, cx: &mut Context<Self>) -> bool {
        if !matches!(self.view, View::Home | View::Folder) || self.search_open || self.confirm.is_some() {
            return false;
        }
        if !std::mem::take(&mut self.home.sort_menu) { return false; }
        cx.notify();
        true
    }

    pub(crate) fn library_topbar(&self, title: impl IntoElement, can_batch: bool, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let mobile = crate::ui::web_compact();
        let icon_btn = |id, icon| crate::ui::header_icon(id, icon).when(mobile, |d| d.size(px(crate::ui::compact_navigation_action_size())));
        let search = icon_btn("tb-search", "search")
            .tip(tr("搜索文档", "Search documents"), Some(crate::shortcuts::hint("workspace::FocusSearch", "⌘ + J")))
            .on_click(cx.listener(|w, _, window, cx| w.open_search(window, cx)));
        let right = div().relative().flex_none().flex().items_center().gap(px(2.))
            .child(search).child(self.library_actions(can_batch, mobile, false, window, cx));
        let left = div().relative().min_w_0().overflow_hidden().flex().items_center().child(title)
            .children({
                #[cfg(any(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync")))]
                { (self.view == View::Home && self.home.shared() && self.batch.is_none()).then(|| self.shared_source_tabs(cx).ml(px(if mobile {4.} else {16.}))) }
                #[cfg(not(any(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync"))))]
                { None::<crate::design::Segmented> }
            });
        crate::trash::page_header_with(self, left, 18., cx).child(div().w(px(if mobile { 2. } else { 16. })).flex_none()).child(right)
    }

    pub(crate) fn library_actions(&self, can_batch: bool, mobile: bool, labeled: bool, window: &Window, cx: &mut Context<Self>) -> Div {
        let view_open = self.home.sort_menu;
        let compact = window.viewport_size().width - px(if self.sidebar_open { self.sidebar_w(window) } else { 0. }) < px(680.);
        let batch = || crate::ui::header_icon("tb-batch", "batch").tip(crate::settings::text("批量管理"), None)
            .when(labeled && !compact, |d| d.w_auto().px(px(8.)).gap(px(6.)).text_size(px(13. + crate::theme::navigation_offset()))
                .child(crate::settings::text("批量管理")))
            .on_click(cx.listener(|w, _, _, cx| w.begin_topbar_batch(cx)));
        let display = crate::ui::header_icon("home-view", if mobile { "ellipsis" } else { "sort-down" })
            .when(mobile, |d| d.size(px(crate::ui::compact_navigation_action_size()))).relative().selected(view_open).child(self.home.track("home-view"))
            .when(!mobile && !compact, |d| d.w_auto().px(px(8.)).gap(px(6.)).text_size(px(13. + crate::theme::navigation_offset())).child(crate::settings::label(self.active_library_order(cx).label())))
            .when(!view_open, |d| d.tip(if mobile { tr("更多", "More") } else { tr("排序", "Sort by") }, None))
            .when(mobile, |d| d.on_click(cx.listener(move |w, _, _, cx| {
                w.home.sort_menu = !view_open;
                cx.notify();
            })))
            .when(!mobile, |d| d.on_mouse_down(MouseButton::Left, cx.listener(move |w, _, window, cx| {
                cx.stop_propagation();
                if !view_open { crate::gpui_compat::focus(window, &w.focus, cx); }
                w.home.sort_menu = !view_open;
                cx.notify();
            })));
        div().relative().flex_none().flex().items_center().gap(px(2.))
            .when(can_batch && !mobile, |d| d.child(batch()))
            .when(mobile || !self.fixed_library_order(), |d| d.child(display))
            .when(!mobile, |d| d.child(self.view_switch(cx).ml(px(8.))))
            .when(mobile, |d| d.child(crate::ui::header_icon("compact-view-mode", if self.home.grid { "view-grid" } else { "view-list" }).size(px(crate::ui::compact_navigation_action_size()))
                .tip(if self.home.grid { tr("切换为列表视图", "View as List") } else { tr("切换为宫格视图", "View as Gallery") }, None)
                .on_click(cx.listener(|w, _, _, cx| {
                    w.home.grid = !w.home.grid;
                    w.save_home();
                    cx.notify();
                }))))
    }

    fn begin_topbar_batch(&mut self, cx: &mut Context<Self>) {
        if !self.batch_available() { return; }
        let shared = self.view == View::Home && self.home.shared();
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        if shared { self.begin_web_shared_batch(cx); return; }
        self.begin_personal_batch();
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        { self.sharing.batch = shared; }
        let _ = shared;
        self.row_menu = None;
        self.home.sort_menu = false;
        cx.notify();
    }

    pub(crate) fn library_batch_bar(&self, entries: &[Entry], window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let sel = self.batch.as_deref().unwrap_or(&[]);
        let main = window.viewport_size().width - px(if !crate::ui::web_compact() && self.sidebar_open { self.sidebar_w(window) } else { 0. });
        let compact = main < px(640.);
        let text_btn = |id: &'static str, ic: &'static str, label: &'static str, enabled: bool| {
            crate::ui::navigation_button(id, ic, if compact { 32. } else { 28. }).no_drag().disabled(!enabled)
                .when(!compact, |d| d.w_auto().text_size(px(crate::ui::navigation_font_size())).label(crate::settings::label(label)))
                .when(compact, |d| d.tip(label, None))
        };
        let ids: Vec<String> = entries.iter().filter(|e| self.web_batch_eligible(e) && (!self.shared_batch() || e.meta.folder.is_none()))
            .take(crate::sidebar::BATCH_LIMIT).map(|e| e.id.clone()).collect();
        let n = sel.len();
        let copy = n > 0 && self.batch_can_copy();
        let all = n > 0 && ids.iter().all(|id| sel.contains(id));
        use crate::sidebar::{Check, checkbox};
        let left = div().flex().items_center().min_w_0()
            .child(div().id("home-batch-all").no_drag().flex_none().ml(px(4.)).size(px(crate::ui::navigation_icon_size(crate::design::geo().checkbox))).cursor_pointer().group("home-batch-all")
                .child(checkbox(if all { Check::On } else if n > 0 { Check::Partial } else { Check::Off }, false))
                .tip(crate::settings::text("全选"), None)
                .on_click(cx.listener(move |w, _, _, cx| { w.batch = Some(if all { vec![] } else { ids.clone() }); cx.notify(); })))
            .child(div().ml(px(10.)).text_size(px(crate::theme::ui_font())).line_height(px(24. + crate::theme::navigation_offset())).font_weight(FontWeight::SEMIBOLD)
                .text_color(Theme::text()).whitespace_nowrap().child(crate::localized_format!("已选 {n} 项", "Selected: {n}")));
        let right = div().flex_none().flex().items_center().gap(px(2.))
            // The sidebar's 批量操作 actions: 创建副本 | 移动到 | 删除.
            .child(text_btn("home-batch-copy", "copy", crate::settings::text("创建副本"), copy)
                .when(copy, |d| d.on_click(cx.listener(|w, _, _, cx| w.batch_copy(cx)))))
            .when(self.batch_can_move(cx), |d| d.child(text_btn("home-batch-move", "folder-input", crate::settings::text("移动到"), n > 0).ml(px(4.))
                .when(n > 0, |d| d.on_click(cx.listener(|w, _, window, cx| w.batch_move(window, cx))))))
            .children({
                #[cfg(all(target_family = "wasm", feature = "web-sync"))]
                { self.shared_batch().then(|| {
                    let leave = self.web_batch_can_leave();
                    text_btn("home-batch-leave", "bin", crate::settings::tr("离开所选共享…", "Leave selected shares…"), leave)
                        .ml(px(4.)).when(leave, |d| d.on_click(cx.listener(|w, _, _, cx| w.web_leave_batch(cx))))
                }) }
                #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
                { None::<Stateful<Div>> }
            })
            .when(!crate::WEB_LIBRARY || !self.shared_batch() && !self.batch_contains_shared(cx), |d| d.child(
                text_btn("home-batch-delete", "bin", crate::settings::text("删除"), n > 0).ml(px(4.))
                    .when(n > 0, |d| d.on_click(cx.listener(|w, _, window, cx| w.ask_batch_delete(window, cx))))))
            .child(Button::secondary("home-batch-exit").sized(ButtonSize::Sm).h(px(crate::design::geo().button_sm_h + crate::theme::navigation_offset())).text_size(px(crate::ui::navigation_font_size())).no_drag().ml(px(6.)).label(tr("完成", "Done"))
                .tip(crate::settings::text("退出批量操作"), None)
                .on_click(cx.listener(|w, _, _, cx| { w.batch = None; w.row_menu = None; cx.notify(); })));
        crate::trash::page_header_with(self, left, 18., cx).child(right)
    }

    /// The view and sort choices used by both library pages.
    pub(crate) fn render_home_menus(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if !matches!(self.view, View::Home | View::Folder) || !self.home.sort_menu || self.batch.is_some() {
            return vec![];
        }
        let Some(bounds) = self.home.anchor("home-view") else { return vec![] };
        let mobile = crate::ui::web_compact();
        let mut menu = Popover::new("view-menu").menu().min_w(px(220.))
            .on_mouse_down_out(cx.listener(|w, _, _, cx| { w.home.sort_menu = false; cx.notify(); }));
        if mobile {
            let parent = self.folder_current.clone().filter(|_| self.view == View::Folder);
            let local = !self.home.shared() && !parent.as_deref().is_some_and(crate::web_shared_route);
            #[cfg(all(target_family = "wasm", feature = "web-sync"))]
            if local && crate::browser_sync::writable() {
                let (at, _) = hang(bounds, Align::End, None);
                menu = menu.child(MenuItem::new("compact-web-import").icon("import").label(tr("导入…", "Import…"))
                    .on_click(cx.listener(move |w, _, _, cx| {
                        w.home.sort_menu = false;
                        w.import_menu = Some((parent.clone(), at));
                        cx.notify();
                    })));
            }
            #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
            let _ = local;
            menu = menu.when(self.batch_available(), |d| d.child(MenuItem::new("compact-web-batch").icon("batch")
                .label(tr("批量管理", "Manage documents"))
                .on_click(cx.listener(|w, _, _, cx| w.begin_topbar_batch(cx)))));
        }
        // Shared folder rows keep the order projected by the sharing layer.
        if !self.fixed_library_order() {
            if mobile { menu = menu.child(MenuSeparator::new()).child(MenuLabel::new(tr("排序", "Sort by"))); }
            menu = self.library_sort_rows(menu, cx);
        }
        let (pos, corner) = hang(bounds, Align::End, None);
        vec![deferred(anchored().anchor(corner).position(pos).snap_to_window_with_margin(px(8.))
            .child(menu.fit(crate::design::room(pos, corner)))).with_priority(2).into_any_element()]
    }

    fn fixed_library_order(&self) -> bool {
        self.view == View::Folder && (self.is_shared() || self.folder_current.as_deref().is_some_and(crate::web_shared_route))
    }

    fn library_sort_rows(&self, mut menu: Popover, cx: &mut Context<Self>) -> Popover {
        let selected_order = self.active_library_order(cx);
        #[cfg(all(target_os = "ios", feature = "cloudkit-sync"))]
        let selected_order = if self.home.shared() { self.shared_order(&self.shared_collection_entries(cx)) } else { selected_order };
        for (index, order) in [HomeSort::Manual, HomeSort::Visited, HomeSort::Modified, HomeSort::Created, HomeSort::Title, HomeSort::Kind].into_iter().enumerate() {
            if self.home.tab == HomeTab::Starred && order == HomeSort::Manual { continue; }
            let g = SharedString::from(format!("home-order-{index}"));
            menu = menu.child(MenuItem::new(g).label(crate::settings::label(order.label())).checked(selected_order == order)
                .on_click(cx.listener(move |w, _, _, cx| w.home_sort_by(order, cx))));
        }
        // 升序 / 降序 belongs to the automatic orders only.
        if selected_order.directional() {
            menu = menu.child(MenuSeparator::new());
            for (index, dir) in [SortDir::Asc, SortDir::Desc].into_iter().enumerate() {
                menu = menu.child(MenuItem::new(SharedString::from(format!("home-dir-{index}"))).label(dir.label()).checked(self.home.direction() == dir)
                    .on_click(cx.listener(move |w, _, _, cx| {
                        w.home.set_direction(dir);
                        w.save_home();
                        w.home.sort_menu = false;
                        w.home.grid_scroll.scroll_to_item(0, ScrollStrategy::Top);
                        w.home.folder_grid_scroll.scroll_to_item(0, ScrollStrategy::Top);
                        w.home.list_scroll.set_offset(point(px(0.), px(0.)));
                        w.home.folder_list_scroll.set_offset(point(px(0.), px(0.)));
                        cx.notify();
                    })));
            }
        }
        let manual = selected_order == HomeSort::Manual;
        menu = menu.child(MenuSeparator::new()).child(
            MenuItem::new("home-folders-first")
                .label(crate::settings::tr("文件夹优先", "Folders first"))
                .checked(self.home.current_folders_first() && !manual)
                .disabled(manual)
                .on_click(cx.listener(|w, _, _, cx| { if w.active_library_order(cx) == HomeSort::Manual { return; } w.home.toggle_current_folders_first(); w.save_home(); w.home.sort_menu = false; cx.notify(); })),
        );
        menu
    }
}
