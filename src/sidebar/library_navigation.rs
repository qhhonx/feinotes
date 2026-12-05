//! Library scopes share the top-level folder heading's open and disclosure targets.
use super::*;
use crate::home::HomeTab;

impl Workspace {
    fn scope_heading(&self, tab: HomeTab, folded: bool, cx: &Context<Self>) -> Div {
        let key=match tab { HomeTab::Recent=>"library-personal",HomeTab::Starred=>"library-favorites", #[cfg(any(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync")))] HomeTab::Shared=>"library-shared", };
        let selected=self.browsing_tab()==tab && self.view==View::Home;
        div().h(px(row_height())).flex().items_center().rounded(px(ROW_R))
            .when(selected, |row| row.bg(selection_fill())).hover(|row| row.bg(hover()))
            .child(div().id(key).relative().pl(px(8.)).h(px(row_height())).flex().items_center().rounded(px(ROW_R)).cursor_pointer()
                .text_size(px(theme::ui_font())).font_weight(FontWeight::SEMIBOLD).text_color(section_color())
                .children(crate::devtools::row_probe(tab.library_title().to_owned())).child(tab.library_title())
                .on_click(cx.listener(move|w,_,window,cx|w.enter_library_scope(tab,window,cx))))
            .child(Self::section_trigger(match tab { HomeTab::Recent=>"fold-library-personal",HomeTab::Starred=>"fold-library-favorites",#[cfg(any(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync")))] HomeTab::Shared=>"fold-library-shared", },if folded {"chevron-right"}else{"chevron-down"})
                .on_click(cx.listener(move|w,_,_,cx|{match tab {
                    HomeTab::Recent=>{w.folded[1]= !w.folded[1];w.folder_drag.reset();},
                    HomeTab::Starred=>w.home.favorites_expanded= !w.home.favorites_expanded,
                    #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))] HomeTab::Shared=>{w.sharing.folded= !w.sharing.folded;w.sharing.sidebar.reset();},#[cfg(all(target_family = "wasm", feature = "web-sync"))] HomeTab::Shared=>w.web_shared_folded= !w.web_shared_folded,
                } cx.notify();}))).child(div().flex_1())
    }

    #[cfg(any(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync")))]
    fn shared_heading(&self,folded:bool,cx:&Context<Self>)->Div {
        self.scope_heading(HomeTab::Shared,folded,cx).when(self.home.shared_origin!=0, |d| {
            let label=if self.home.shared_origin==1 {crate::settings::tr("我发起的","Shared by me")} else {crate::settings::tr("我收到的","Shared with me")};
            d.child(div().id("sidebar-active-shared-filter").min_w_0().truncate().text_size(px(11.)).text_color(Theme::text_caption()).cursor_pointer()
                .child(label).on_click(cx.listener(|w,_,window,cx|w.enter_library_scope(HomeTab::Shared,window,cx))))
        })
    }

    pub(crate) fn favorite_batch(&self) -> bool {
        self.view == View::Home && self.home.tab == HomeTab::Starred && self.batch.is_some() && !self.shared_batch()
    }

    fn favorite_sidebar_rows(&mut self, entries: &[Entry], window: &mut Window, cx: &mut Context<Self>) -> Div {
        let now = web_time::Instant::now();
        let dt = self.home.favorite_frame.replace(now)
            .map_or(1. / 120., |last| now.duration_since(last).as_secs_f32().min(0.032));
        let pitch = row_height() + ROW_GAP;
        let mut rows = div().relative().w_full().flex_none().h(px(entries.len() as f32 * pitch)).overflow_hidden();
        let mut previous = std::mem::take(&mut self.home.favorite_positions);
        for (index, entry) in entries.iter().enumerate() {
            let target = [index as f32 * pitch];
            let mut spring = previous.remove(&entry.id).unwrap_or_else(|| crate::sidebar_drag::Spring::new(target));
            spring.target = target;
            if spring.step(dt) { window.request_animation_frame(); }
            rows = rows.child(div().absolute().left_0().right_0().top(px(spring.p[0]))
                .child(self.doc_row(entry, "favorite-link", 0, cx)));
            self.home.favorite_positions.insert(entry.id.clone(), spring);
        }
        rows
    }

    pub(super) fn library_groups(&mut self,window:&mut Window,cx:&mut Context<Self>)->Div {
        let entries = self.sorted_favorites(cx);
        let favorite_batch = self.favorite_batch();
        let heading = if favorite_batch {
            let ids = entries.iter().filter(|entry| self.web_batch_eligible(entry)).take(BATCH_LIMIT).map(|e| e.id.clone()).collect();
            self.batch_section(false, ids, cx)
        } else {
            self.scope_heading(HomeTab::Starred, !self.home.favorites_expanded, cx)
                .when(!entries.is_empty() && self.batch_available(), |d| d.child(Self::section_trigger("favorite-section-batch", "batch")
                    .tip(crate::settings::text("批量操作"), None)
                    .on_click(cx.listener(|w, _, window, cx| {
                        w.personal_action(window, cx, |w, window, cx| {
                            w.navigate_home(window, cx);
                            if w.view != View::Home { return; }
                            w.home.tab = HomeTab::Starred;
                            w.folder_current = None;
                            w.home.favorites_expanded = true;
                            w.begin_personal_batch();
                            w.row_menu = None;
                            cx.notify();
                        });
                    }))))
        };
        let mut groups = div().flex().flex_col().child(heading);
        if self.home.favorites_expanded {
            groups = groups.child(self.favorite_sidebar_rows(&entries, window, cx));
        } else {
            self.home.favorite_positions.clear();
            self.home.favorite_frame = None;
        }
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        if !crate::cloud_restore::local_only() {
            let head=if self.shared_batch() {
                let ids=cx.try_global::<crate::cloud_sync::activity::ActivityView>().into_iter().flat_map(|view|view.0.iter()).filter(|row|!row.room.scope.folder).take(BATCH_LIMIT).map(|row|row.room.scope.note.clone()).collect();
                self.batch_section(true,ids,cx)
            } else { self.shared_heading(self.sharing.folded,cx).child(self.section_batch_button(true,cx)).child(self.section_add_button(true,cx)) };
            groups=groups.child(div().h(px(12.)).flex_none()).child(head);
            if !self.sharing.folded { let entries=self.scope_sidebar_entries(cx); groups=groups.child(self.render_shared_sidebar_rows(entries,window,cx)); }
        }
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        if crate::browser_sync::restored_library().is_none() && (crate::browser_sync::cloud_connected() || crate::browser_sync::cloud_cached() || !crate::browser_sync::shared_entries().is_empty()) {
            let entries=self.scope_sidebar_entries(cx);
            let head=if self.shared_batch() {
                let tree=crate::tree::Tree::new(&entries);
                let ids=tree.rows(|id|self.expanded.contains(id)).iter().filter(|(e,_)|self.web_batch_eligible(e)).take(BATCH_LIMIT).map(|(e,_)|e.id.clone()).collect();
                self.batch_section(true,ids,cx)
            } else { self.shared_heading(self.web_shared_folded,cx)
                .when(crate::browser_sync::writable() && !entries.is_empty(),|d|d.child(self.section_batch_button(true,cx)))
                .when(crate::browser_sync::writable() || crate::browser_sync::invitation_preview(),|d|d.child(self.section_add_button(true,cx))) };
            groups=groups.child(div().h(px(12.)).flex_none()).child(head);
            if !self.web_shared_folded {self.web_shared_drag.shared_rows=Some(entries);groups=groups.child(self.with_sidebar(true,|w|w.render_folder_rows(window,cx)));}
        }
        let personal=if self.batch.is_some() && !self.shared_batch() && !favorite_batch { self.section(1,HomeTab::Recent.library_title(),cx) } else {self.scope_heading(HomeTab::Recent,self.folded[1],cx).child(self.section_batch_button(false,cx)).child(self.section_add_button(false,cx)) };
        groups=groups.child(div().h(px(12.)).flex_none()).child(personal);
        if !self.folded[1] { groups=groups.child(self.render_folder_rows(window,cx)); }
        groups
    }
}
