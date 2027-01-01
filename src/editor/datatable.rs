//! 数据库 block: the table drawn in the page itself (`crate::table::TableView`,
//! editable where it is, as tall as its rows), and 全屏 over
//! the whole note pane the way a 画板 opens. In Fei Notes a new block stores
//! its table in the host document. Existing document and file references retain their source. A standalone
//! `.sqlite` file opens straight into the full view.

use super::render::R;
use super::view::{Editor, EditorEvent};
use crate::editor_theme::Theme;
use crate::model::{Block, BlockId, BlockKind};
use crate::table::{BaseState, TableEvent, TableRef, TableView};
use gpui::*;
use std::collections::HashMap;

#[derive(Default)]
pub struct DataTablesUi {
    pub(super) database: Option<(Entity<TableView>, Subscription)>,
    database_rev: u64,
    /// A view per 数据表 block of the page.
    views: HashMap<BlockId, (Entity<TableView>, Subscription)>,
    owned: HashMap<BlockId, (Subscription, u64)>,
    // Cache key: inline payload and write access, source document revision, or immutable asset.
    sources: HashMap<BlockId, (String, Option<u64>)>,
    /// The block shown over the whole pane.
    open: Option<BlockId>,
    /// A side being dragged: the block, where the press was, the width then, which side (+1 right, −1 left), the width now.
    resize: Option<(BlockId, f32, f32, f32, f32)>,
    /// The page was swapped under a standalone file's full view (版本历史): open its table again.
    reopen: bool,
}

/// The narrowest a table in a page can be dragged.
const MIN_W: f32 = 320.;

impl R<'_> {
    pub(super) fn datatable_block(&self, b: &Block, t: &TableRef, cx: &mut Context<Editor>) -> AnyElement {
        let id = b.id;
        let frame = || div().id(("datatable", id.0)).relative().w_full();
        // the drag ghost, and the frame before the view exists
        let Some(view) = self.ed.datatables.views.get(&id).map(|v| v.0.clone()).filter(|_| !self.ghost) else {
            return frame().h(px(t.height.min(160.))).border_1().border_color(Theme::line_border()).flex().items_center().justify_center()
                .text_size(px(13.)).text_color(Theme::text_placeholder())
                .child(if crate::FEI_NOTES && !self.ghost {
                    crate::settings::tr("无法读取内嵌数据表，请确认来源表或配套的 .sqlite 附件可用", "Embedded database unavailable. Check the source table or its companion .sqlite attachment.").to_owned()
                } else { crate::settings::label("数据库") }).into_any_element();
        };
        let covered = self.ed.datatables.open == Some(id);
        // the view is as tall as its rows (`TableView::render`); while it is full-pane, a gap of its height stays
        let h = view.read(cx).height;
        // as wide as the text column, or dragged wider (into the side margins, evenly) or narrower, centred on it
        let content = self.ed.content_width();
        let (bl, br) = self.ed.bleed();
        let max = content + 2. * bl.min(br);
        let dragging = self.ed.datatables.resize.filter(|r| r.0 == id).map(|r| r.4);
        let w = dragging.or(t.width).map(|w| w.clamp(MIN_W.min(content), max.max(content))).unwrap_or(content);
        // a side to drag: a bar shows under the pointer and while dragged
        let side = |dir: f32| { let g = if dir < 0. { "dt-side-l" } else { "dt-side-r" }; div().id(("datatable-side", (id.0 as usize) * 2 + (dir > 0.) as usize)).absolute().top_0().bottom_0().w(px(12.)).flex().justify_center()
            .when(dir < 0., |d| d.left(px(-14.))).when(dir > 0., |d| d.right(px(-14.)))
            .group(g).cursor(CursorStyle::ResizeLeftRight)
            .child(div().w(px(3.)).h_full().rounded_full().when(dragging.is_some(), |d| d.bg(Theme::primary())).when(dragging.is_none(), |d| d.group_hover(g, |s| s.bg(Theme::primary()))))
            .on_mouse_down(MouseButton::Left, cx.listener(move |e, ev: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                // a double click puts it back to the text column's width
                if ev.click_count >= 2 { e.set_table_width(id, None, window, cx); return; }
                e.datatables.resize = Some((id, f32::from(ev.position.x), w, dir, w));
                cx.notify();
            })) };
        frame()
            .w(px(w)).ml(px((content - w) / 2.))
            // clicks inside belong to the table, not to the page's caret
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .when(covered, |d| d.h(px(h)))
            .when(!covered, |d| d.child(view).when(!self.ed.read_only && !self.ed.preview, |d| d.child(side(-1.)).child(side(1.))))
            // the drag follows the pointer anywhere in the window and ends on release
            .when(dragging.is_some(), |d| {
                let (a, b) = (cx.weak_entity(), cx.weak_entity());
                d.child(canvas(|_, _, _| {}, move |_, _, window, _| {
                    window.on_mouse_event(move |ev: &MouseMoveEvent, phase, _, cx| if phase == DispatchPhase::Capture { let _ = a.update(cx, |e, cx| e.drag_table_width(f32::from(ev.position.x), (MIN_W.min(content), max.max(content)), cx)); });
                    window.on_mouse_event(move |_: &MouseUpEvent, phase, window, cx| if phase == DispatchPhase::Capture { let _ = b.update(cx, |e, cx| e.end_table_width(content, window, cx)); });
                }).absolute().size_full())
            })
            .into_any_element()
    }
}

use gpui::prelude::FluentBuilder;

impl Editor {
    #[cfg(all(target_os = "ios", feature = "mobile-qa"))]
    pub(crate) fn mobile_table_viewport_probe(&self, cx: &App) -> Option<serde_json::Value> {
        let tables = &self.datatables;
        let table = tables.database.as_ref().or_else(|| tables.open.and_then(|id| tables.views.get(&id)))?.0.read(cx);
        let controls: std::collections::BTreeMap<_,_> = table.anchors.borrow().iter().map(|(id,b)| (id.to_string(),
            [f32::from(b.center().x), f32::from(b.center().y), f32::from(b.size.width), f32::from(b.size.height)])).collect();
        let grid = table.state.read(cx).doc.base.table(table.table)?;
        let value = table.sel.and_then(|s| grid.record(s.head.0).map(|r| r.get(s.head.1)));
        Some(serde_json::json!({"tableControls":controls,"selectedValue":value}))
    }

    #[cfg(all(target_os = "macos", feature = "cloudkit-sync", feature = "devtools"))]
    pub(crate) fn qa_database_view(&self) -> Entity<TableView> {
        self.datatables.database.as_ref().expect("render the database first").0.clone()
    }

    pub(crate) fn database_writable(&self) -> bool {
        self.personal_database && !self.database_locked && !self.database_reading && !self.preview
    }

    pub(crate) fn apply_database(&mut self, base: &crate::table::Base, window: &mut Window, cx: &mut Context<Self>) -> anyhow::Result<()> {
        anyhow::ensure!(self.database_writable(), "Database is read-only");
        if self.capture_database(base, cx)? { self.changed_preserving_viewport(window, cx); }
        Ok(())
    }

    fn active_database_writable(&self) -> bool {
        self.database_writable() || (!self.read_only && !self.preview && !self.database_locked &&
            self.datatables.open.is_some_and(|id| self.datatables.owned.contains_key(&id)))
    }

    pub(crate) fn database_navigation_tool(&mut self, tool: &str, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(tool, "csv" | "md" | "copy-md") {
            if !self.personal_database || self.database_locked || self.preview { return; }
        } else if tool != "find" && !self.active_database_writable() { return; }
        let view = if self.personal_database { self.datatables.database.as_ref() }
            else { self.datatables.open.and_then(|id| self.datatables.views.get(&id)) };
        if let Some((view, _)) = view {
            #[cfg(target_os = "ios")]
            if matches!(tool, "csv" | "md") {
                if let Err(error) = view.update(cx, |v, cx| v.export_mobile_file(tool == "md", cx)) { self.toast_kind(crate::ui::ToastKind::Error, &error.to_string(), cx); }
                return;
            }
            view.update(cx, |v, cx| v.navigation_tool(tool, window, cx));
        }
    }

    #[cfg(target_os = "ios")]
    pub(crate) fn add_visible_database_record(&mut self, value: &str, window: &mut Window, cx: &mut Context<Self>) -> anyhow::Result<()> {
        anyhow::ensure!(self.database_writable(), "Database is read-only");
        let ids: (u64, u64) = serde_json::from_str(value)?;
        let Some((view, _)) = &self.datatables.database else { anyhow::bail!("Missing database grid"); };
        view.update(cx, |v, cx| v.add_from_navigation(ids, window, cx))
    }

    #[cfg(target_os = "ios")]
    pub(crate) fn apply_native_database(&mut self, base: &crate::table::Base, window: &mut Window, cx: &mut Context<Self>) -> anyhow::Result<()> {
        self.apply_database(base, window, cx)?;
        // The native record form changed the editor document outside TableView's undo stack.
        self.datatables.database = None;
        Ok(())
    }

    fn capture_database(&mut self, base: &crate::table::Base, _cx: &App) -> anyhow::Result<bool> {
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        if self.shared_database_room {
            anyhow::ensure!(crate::cloud_sync::shared::can_edit_in(&self.library_root, _cx), "This share is read-only");
        }
        anyhow::ensure!(self.database_writable(), "Database is read-only");
        let next = crate::table::document::encode(base, Some(&self.core.doc), &self.core.doc.title.text)?;
        if next == self.core.doc { return Ok(false); }
        self.core.replace_database(next);
        self.ro_doc = Some(self.core.doc.clone());
        Ok(true)
    }

    pub(super) fn product_database(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if self.datatables.database.is_none() {
            let Ok(base) = crate::table::document::decode(&self.core.doc) else {
                return div().child(crate::settings::tr("无法读取此版本的数据表", "Unsupported database version")).into_any_element()
            };
            let read_only = !self.database_writable();
            let state = cx.new(|_| BaseState::product(base, read_only));
            let view = cx.new(|cx| TableView::new(state.clone(), &TableRef::new(""), true, true, window, cx));
            self.datatables.database_rev = state.read(cx).doc.rev;
            let sub = cx.subscribe_in(&state, window, |e, state, _: &crate::table::DatabaseChanged, window, cx| {
                let rev = state.read(cx).doc.rev;
                if e.datatables.database_rev == rev { return; }
                let base = state.read(cx).doc.base.clone();
                if let Err(error) = e.apply_database(&base, window, cx) {
                    e.datatables.database = None;
                    e.toast_kind(crate::ui::ToastKind::Error, &error.to_string(), cx);
                } else { e.datatables.database_rev = rev; }
            });
            self.datatables.database = Some((view, sub));
        }
        self.datatables.database.as_ref().unwrap().0.clone().into_any_element()
    }

    fn capture_owned_table(&mut self, id: BlockId, state: &BaseState) -> anyhow::Result<bool> {
        if self.read_only || self.preview || self.database_locked { return Ok(false); }
        let Some((_, rev)) = self.datatables.owned.get_mut(&id) else { return Ok(false) };
        if *rev == state.doc.rev { return Ok(false); }
        let Some(BlockKind::DataTable(old)) = self.core.kind_of(id) else { return Ok(false) };
        let Some(key) = self.datatables.sources.get_mut(&id) else { return Ok(false) };
        if !old.src.starts_with(crate::table::document::INLINE) || old.src != key.0 { return Ok(false); }
        let src = crate::table::document::inline_source(&state.doc.base, Some(&old.src))?;
        let next = TableRef { src: src.clone(), ..old.clone() };
        let changed = self.core.set_table_ref(id, next);
        *rev = state.doc.rev;
        key.0 = src;
        Ok(changed)
    }

    /// A view for every 数据表 block of the page; views of blocks that are gone are dropped.
    pub(super) fn sync_tables(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // a build without 数据库: no view ever opens its file; the block stays a placeholder
        if !crate::FEI_NOTES && (!crate::DATATABLE || self.read_only || self.preview) { return; }
        let mut blocks: Vec<(BlockId, TableRef)> = vec![];
        self.core.doc.for_each_block(|b| if let BlockKind::DataTable(t) = &b.kind { blocks.push((b.id, t.clone())) });
        if blocks.is_empty() && self.datatables.views.is_empty() { return; }
        self.datatables.owned.retain(|id, _| blocks.iter().any(|b| b.0 == *id));
        self.datatables.sources.retain(|id, _| blocks.iter().any(|b| b.0 == *id));
        self.datatables.views.retain(|id, _| blocks.iter().any(|b| b.0 == *id));
        let lost = self.datatables.open.is_some_and(|id| !self.datatables.views.contains_key(&id) && !blocks.iter().any(|b| b.0 == id)) || std::mem::take(&mut self.datatables.reopen);
        if lost { self.datatables.open = None; }
        // a standalone file's page was replaced (a version previewed, or back): its table fills the pane again
        if lost && self.table_file && let Some(&(id, _)) = blocks.first() { cx.defer_in(window, move |e, window, cx| e.open_table(id, window, cx)); }
        let root = self.library_root.clone();
        for (id, t) in blocks {
            let state = if crate::FEI_NOTES {
                let target = crate::table::referenced_document(&t.src);
                let store = self.embedded_store.as_ref().filter(|s| !self.database_locked && !s.is_shared() && s.root() == root);
                let modified = target.and_then(|doc| store.and_then(|s| s.with(Some(doc), |s| Ok(s.personal_database_modified(doc))).ok().flatten()));
                let owned = t.src.starts_with(crate::table::document::INLINE);
                let writable = owned && !self.read_only && !self.preview && !self.database_locked;
                let key = (t.src.clone(), if owned { Some(u64::from(writable)) } else { modified });
                if self.datatables.sources.get(&id) == Some(&key) { continue; }
                self.datatables.sources.insert(id, key);
                self.datatables.views.remove(&id);
                self.datatables.owned.remove(&id);
                let base = if owned { crate::table::document::inline_base(&t.src).ok() } else if let Some(doc) = target {
                    modified.and_then(|_| store?.load(doc).ok()).and_then(|d| crate::table::document::decode(&d).ok())
                } else {
                    #[cfg(not(target_family = "wasm"))]
                    let base = crate::table::embedded_asset(&root, &t.src)
                        .filter(|path| crate::table::sqlite::is_table_file(path))
                        .and_then(|path| crate::table::sqlite::load(&path).ok());
                    #[cfg(target_family = "wasm")]
                    let base = None;
                    base
                };
                let Some(base) = base else {
                    if self.datatables.open == Some(id) { self.datatables.open = None; }
                    continue;
                };
                let state = cx.new(|_| BaseState::product(base, !writable));
                if writable {
                    let sub = cx.subscribe_in(&state, window, move |e, state, _: &crate::table::DatabaseChanged, window, cx| {
                        if !e.datatables.views.get(&id).is_some_and(|(v, _)| v.read(cx).state == *state) { return; }
                        match e.capture_owned_table(id, state.read(cx)) {
                            Ok(true) => e.changed_preserving_viewport(window, cx),
                            Err(err) => e.toast_kind(crate::ui::ToastKind::Error, &err.to_string(), cx),
                            _ => (),
                        }
                    });
                    self.datatables.owned.insert(id, (sub, state.read(cx).doc.rev));
                }
                state
            } else {
                if self.datatables.views.contains_key(&id) { continue; }
                #[cfg(not(target_family = "wasm"))]
                let Some(path) = crate::table::resolve_file(&root, &t.src) else { continue };
                #[cfg(target_family = "wasm")]
                let path = root.join(&t.src);
                BaseState::open(&path, cx)
            };
            let standalone = self.table_file;
            let full = standalone || self.datatables.open == Some(id);
            let view = cx.new(|cx| TableView::new(state, &t, full, standalone, window, cx));
            let sub = cx.subscribe_in(&view, window, move |e, view, ev: &TableEvent, window, cx| match ev {
                TableEvent::Expand => {
                    if !cfg!(target_os = "ios") && let Some(doc) = e.linked_table(id) {
                        if e.can_open_table_source(doc) { cx.emit(EditorEvent::OpenDoc(doc.to_owned())); }
                    } else { e.open_table(id, window, cx); }
                },
                TableEvent::Close => e.close_table(window, cx),
                // which table and view shows: the block remembers
                TableEvent::Shown => {
                    let Some(BlockKind::DataTable(old)) = e.core.block(id).map(|b| b.kind.clone()) else { return };
                    let (table, shown) = view.read(cx).shown(cx);
                    let new = TableRef { src: old.src.clone(), table, view: shown, height: view.read(cx).height, width: old.width };
                    if !e.read_only && !e.preview && !e.table_file && e.core.set_table_ref(id, new) { e.changed_preserving_viewport(window, cx); }
                }
                // 笔记 cells: the workspace opens, lists and keeps the notes
                TableEvent::OpenNote(doc) => cx.emit(EditorEvent::OpenDoc(doc.clone())),
                TableEvent::LibraryChanged => cx.emit(EditorEvent::LibraryChanged),
                TableEvent::NoteSaved(n) => cx.emit(EditorEvent::NoteSaved(n.clone())),
                TableEvent::Toast(msg) => e.toast_kind(crate::ui::ToastKind::Info, msg, cx),
            });
            self.datatables.views.insert(id, (view, sub));
        }
    }

    fn linked_table(&self, id: BlockId) -> Option<&str> {
        let BlockKind::DataTable(t) = &self.core.block(id)?.kind else { return None; };
        crate::table::referenced_document(&t.src)
    }

    pub(crate) fn can_open_table_source(&self, doc: &str) -> bool {
        !self.database_locked && self.embedded_store.as_ref().is_some_and(|store| !store.is_shared()
            && store.root() == self.library_root && store.with(Some(doc), |s| Ok(s.personal_database_modified(doc).is_some())).unwrap_or(false))
    }

    #[cfg(target_os = "ios")]
    pub(crate) fn open_table_source(&self) -> Option<&str> {
        let block = self.datatables.open?;
        let doc = self.linked_table(block)?;
        self.datatables.views.contains_key(&block).then_some(doc)
    }

    fn drag_table_width(&mut self, x: f32, (lo, hi): (f32, f32), cx: &mut Context<Self>) {
        let Some(r) = self.datatables.resize.as_mut() else { return };
        // both sides move: the table stays centred on the text column
        r.4 = (r.2 + 2. * r.3 * (x - r.1)).clamp(lo, hi);
        cx.notify();
    }

    fn end_table_width(&mut self, content: f32, window: &mut Window, cx: &mut Context<Self>) {
        let Some((id, _, w0, _, w)) = self.datatables.resize.take() else { return };
        if (w - w0).abs() < 1. { cx.notify(); return; }
        // back within a few points of the column: the column's width again
        self.set_table_width(id, ((w - content).abs() > 4.).then_some(w.round()), window, cx);
    }

    /// A 数据库 block's width (None: the text column's), as one undo step.
    fn set_table_width(&mut self, id: BlockId, width: Option<f32>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(BlockKind::DataTable(old)) = self.core.block(id).map(|b| b.kind.clone()) else { return };
        if self.core.set_table_ref(id, TableRef { width, ..old }) { self.changed(window, cx); }
        cx.notify();
    }

    /// A standalone 数据库: its one table fills the pane at once.
    pub fn open_table_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.table_file || self.datatables.open.is_some() { return }
        self.sync_tables(window, cx);
        if let Some(id) = self.core.doc.blocks.iter().find(|b| matches!(b.kind, BlockKind::DataTable(_))).map(|b| b.id) { self.open_table(id, window, cx); }
    }

    pub(super) fn open_table(&mut self, id: BlockId, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_tables(window, cx);
        let Some(view) = self.datatables.views.get(&id).map(|v| v.0.clone()) else { return };
        self.menu = None;
        self.slash = None;
        self.datatables.open = Some(id);
        view.update(cx, |v, cx| { v.full = true; v.focus(window, cx); cx.notify(); });
        cx.notify();
    }

    /// Leave the full view for the page (a standalone file is left altogether).
    fn close_table(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.datatables.open.take() else { return };
        if let Some(view) = self.datatables.views.get(&id).map(|v| v.0.clone()) { view.update(cx, |v, cx| { v.finish(window, cx); v.full = v.standalone; cx.notify(); }); }
        if self.table_file { cx.emit(EditorEvent::Leave); } else { window.focus(&self.focus, cx); }
        cx.notify();
    }

    /// The header's breadcrumb: back from a block's full view to its page.
    pub fn close_open_table(&mut self, window: &mut Window, cx: &mut Context<Self>) { if !self.table_file { self.close_table(window, cx); } }

    pub fn table_open(&self) -> bool { self.datatables.open.is_some() }

    pub(crate) fn editing_table_value(&self, cx: &App) -> bool {
        self.datatables.views.values().chain(self.datatables.database.iter())
            .any(|(view, _)| view.read(cx).editing_value())
    }

    pub fn commit_tables(&mut self, cx: &mut Context<Self>) -> anyhow::Result<bool> {
        self.save_tables(true, cx)
    }

    /// Capture committed revisions on every save. Only finish the input when leaving the page.
    pub(crate) fn save_tables(&mut self, finish: bool, cx: &mut Context<Self>) -> anyhow::Result<bool> {
        let save = if finish { TableView::commit_pending } else { TableView::save_in_use };
        for (view, _) in self.datatables.views.values() { view.update(cx, save); }
        let mut inline_changed = false;
        for id in self.datatables.owned.keys().copied().collect::<Vec<_>>() {
            if let Some((view, _)) = self.datatables.views.get(&id) {
                let state = view.read(cx).state.clone();
                inline_changed |= self.capture_owned_table(id, state.read(cx))?;
            }
        }
        let Some((view, _)) = &self.datatables.database else { return Ok(inline_changed) };
        view.update(cx, save);
        let state = view.read(cx).state.read(cx);
        let rev = state.doc.rev;
        if self.datatables.database_rev == rev { return Ok(inline_changed); }
        let base = state.doc.base.clone();
        let changed = self.capture_database(&base, cx)?;
        self.datatables.database_rev = rev;
        Ok(changed || inline_changed)
    }

    #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
    pub(crate) fn embedded_handoff_view(&self, cx: &App) -> Option<crate::handoff::EmbeddedTableView> {
        if !self.table_block_open() { return None; }
        let block = self.datatables.open?;
        let view = self.datatables.views.get(&block)?.0.read(cx);
        Some(crate::handoff::EmbeddedTableView { block, source: self.linked_table(block).and_then(|doc| uuid::Uuid::parse_str(doc).ok()), table: view.table, view: view.view,
            record: view.expanded, scroll: [view.scroll.x, view.scroll.y] })
    }

    #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
    pub(crate) fn restore_embedded_handoff(&mut self, shown: crate::handoff::EmbeddedTableView, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.preview || self.personal_database || !matches!(self.core.block(shown.block).map(|b| &b.kind),
            Some(BlockKind::DataTable(t)) if match shown.source {
                Some(source) => self.linked_table(shown.block).is_some_and(|doc| uuid::Uuid::parse_str(doc).ok() == Some(source) && self.can_open_table_source(doc)),
                None => t.src.starts_with(crate::table::document::INLINE) || crate::table::asset_reference(&t.src),
            }) { return false; }
        self.sync_tables(window, cx);
        let Some((view, _)) = self.datatables.views.get(&shown.block) else { return false };
        let restored = view.update(cx, |v, cx| {
            let base = &v.state.read(cx).doc.base;
            let Some(t) = base.table(shown.table).filter(|t| t.view(shown.view).is_some()) else { return false; };
            v.expanded = shown.record.filter(|id| t.record(*id).is_some());
            v.table = shown.table;
            v.view = shown.view;
            v.scroll = point(shown.scroll[0].clamp(0., 1e8), shown.scroll[1].clamp(0., 1e8));
            true
        });
        if restored { self.open_table(shown.block, window, cx); }
        restored
    }

    /// ⌘F with a 数据库 in front: its own 查找 (the table full-pane, a database file's page, or a table
    /// in the page holding the keys), as the page's is for its text. False: the page's find is meant.
    pub fn find_in_table(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let view = self.datatables.open.and_then(|id| self.datatables.views.get(&id))
            .or_else(|| self.datatables.views.values().find(|v| v.0.focus_handle(cx).contains_focused(window, cx)))
            .map(|v| v.0.clone());
        let Some(view) = view else { return false };
        view.update(cx, |v, cx| v.open_find(window, cx));
        true
    }

    /// The open table belongs to the page (not a standalone file).
    pub fn table_block_open(&self) -> bool { self.datatables.open.is_some() && !self.table_file }

    pub(super) fn table_el(&self) -> Option<AnyElement> {
        let id = self.datatables.open?;
        let view = self.datatables.views.get(&id)?.0.clone();
        Some(self.with_object_attribution(id, view.into_any_element()))
    }

    /// A table in the page holds the keyboard: the page's own shortcuts stand aside.
    pub(super) fn tables_focused(&self, window: &Window, cx: &App) -> bool {
        self.datatables.views.values().any(|v| v.0.focus_handle(cx).contains_focused(window, cx))
    }

    /// The page has the keys: its text, a 数据库 in it or full-pane, its 画板, or anything open over them
    /// (a cell being edited, a dialog). ⌘Z / ⌘⇧Z are then this document's own, never the folders'.
    pub fn holds_focus(&self, window: &Window, cx: &App) -> bool {
        self.focus.contains_focused(window, cx) || self.tables_focused(window, cx)
            || self.board_view().is_some_and(|b| b.read(cx).focus.contains_focused(window, cx))
    }

    /// The page is about to be replaced by another copy of itself (a version previewed, or back to
    /// now): its views go, so the next ones read the file the new page points at.
    pub fn reset_tables(&mut self) {
        self.datatables.owned.clear();
        self.datatables.sources.clear();
        self.datatables.views.clear();
        if self.datatables.open.take().is_some() { self.datatables.reopen = true; }
    }

    /// A standalone table's file moved (its page was renamed).
    pub fn table_file_at(&mut self, path: &std::path::Path, cx: &mut Context<Self>) {
        if !self.table_file { return }
        for (view, _) in self.datatables.views.values() { let state = view.read(cx).state.clone(); state.update(cx, |s, cx| s.moved(path, cx)); }
    }

}
