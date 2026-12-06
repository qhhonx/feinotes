//! 画板 block: a static thumbnail in the page (the scene fit into the
//! block, painted by `board::render`); 编辑 or a double click opens the
//! board in the document's place (`crate::board::BoardView`), under the
//! app's header, whose breadcrumb leads back to the document. Closing writes
//! a changed scene back as one document step (`Core::set_board`). A
//! standalone `.excalidraw` file opens straight into the board.

use super::render::R;
use super::view::{Editor, EditorEvent};
use crate::board::render::{Painter, canvas_color, paint_fit};
use crate::board::{BoardEvent, BoardView};
use crate::editor_theme::Theme;
use crate::ui::TipExt;
use crate::model::{Block, BlockId, BlockKind};
use crate::whiteboard::Board;
use gpui::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

#[derive(Default)]
pub struct BoardUi {
    /// The open board: its block and view.
    open: Option<(BlockId, Entity<BoardView>, Subscription)>,
    /// The open board has written a change back (later ones join its undo step).
    saved_once: bool,
    /// The card position in the document viewport before entering the canvas.
    card_offset: Option<Pixels>,
    /// Thumbnail painters by block (their caches key on element versions).
    thumbs: RefCell<HashMap<BlockId, Rc<RefCell<Painter>>>>,
}

/// Room around the drawing in a thumbnail.
const PAD: f32 = 16.;

impl R<'_> {
    pub(super) fn board_block(&self, b: &Block, bd: &Arc<Board>, width: f32, cx: &mut Context<Editor>) -> AnyElement {
        let id = b.id;
        let painter = self.ed.boards.thumbs.borrow_mut().entry(id).or_default().clone();
        painter.borrow_mut().library_root = Some(self.ed.library_root.clone());
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        { painter.borrow_mut().web_shared_route = self.ed.web_shared_route.clone(); }
        let board = bd.clone();
        let empty = bd.elements.is_empty();
        let mobile = cfg!(target_os = "ios");
        // A narrow document scales the drawing down. Use its fitted height
        // for the inline preview; retain the authored height in the document.
        let mut height = bd.height;
        if mobile && width > 2. * PAD {
            let mut p = painter.borrow_mut();
            p.sync(bd);
            if let Some([x0,y0,x1,y1]) = p.content_bounds() {
                let scale = ((width - 2. * PAD) / (x1-x0).max(1.) as f32).min(1.);
                height = height.min((2. * PAD + (y1-y0) as f32 * scale).max(80.));
            }
        }
        let group = SharedString::from(format!("board-{}", id.0));
        let view_only = (crate::WEB_LIBRARY || cfg!(target_os = "ios")) && self.ed.read_only;
        // under the open board the thumbnail isn't seen: don't paint it every frame
        let covered = self.ed.boards.open.as_ref().is_some_and(|o| o.0 == id);
        let thumb = canvas(|_, _, _| {}, move |bounds, _, window, cx| if !covered { paint_fit(&mut painter.borrow_mut(), &board, bounds, PAD, window, cx) }).absolute().size_full();
        let chip = div()
            .h(px(if mobile { 24. } else { 28. })).px(px(if mobile { 6. } else { 10. }))
            .flex().items_center().gap(px(4.))
            .rounded(px(6.))
            .bg(crate::theme::raised(Theme::bg_body()))
            .border_1().border_color(Theme::line_border())
            .shadow(crate::theme::shadow_button())
            .text_size(px(13.)).text_color(Theme::text())
            .hover(|s| s.bg(Theme::fill_hover()))
            .child(crate::ui::icon("whiteboard", 14., Theme::icon()))
            .child(if view_only { crate::settings::tr("打开画板", "Open board").to_string() } else { crate::settings::label("编辑") });
        // Keep the original touch area while giving the visible chip less padding.
        let open_btn = if mobile {
            div().h(px(crate::mobile::control(28.))).px(px(4.)).flex().items_center().child(chip)
        } else { chip };
        let open_btn = open_btn
            .id(("board-open", id.0))
            .absolute().top(px(10.)).right(px(10.))
            .cursor_pointer()
            .when(!mobile, |d| d.invisible().group_hover(group.clone(), |s| s.visible()))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |e, _, window, cx| e.open_board(id, window, cx)));
        div()
            .id(("board", id.0))
            .group(group)
            .relative()
            .w_full()
            .h(px(height))
            .rounded(px(8.))
            .border_1()
            .border_color(Theme::line_border())
            .bg(canvas_color(bd))
            .overflow_hidden()
            .child(thumb)
            .when(empty, |d| d.child(div().absolute().size_full().flex().items_center().justify_center()
                .text_size(px(13.)).text_color(Theme::text_placeholder()).child(crate::settings::label("空画板"))))
            .when(!crate::ui::touch_editor_controls() || self.ed.read_only, |d| d.child(open_btn))
            .when(!mobile, |d| d.tip_above("双击打开画板", None).on_click(cx.listener(move |e, ev: &ClickEvent, window, cx| {
                if ev.click_count() >= 2 { e.open_board(id, window, cx); }
            })))
            .into_any_element()
    }
}

use gpui::prelude::FluentBuilder;

impl Editor {
    pub(super) fn discard_open_board(&mut self) { self.boards.open = None; self.boards.card_offset = None; }

    #[cfg(all(target_family = "wasm", feature = "web-sync"))]
    pub(super) fn retain_board_preview(&mut self, next: &super::core::Core, cx: &mut Context<Self>) -> bool {
        let Some((id, view, _)) = &self.boards.open else { return false; };
        if !view.read(cx).read_only { return false; }
        let Some(BlockKind::Board(board)) = next.block(*id).map(|block| &block.kind) else { return false; };
        view.update(cx, |view, cx| view.replace_preview(board, cx));
        true
    }

    fn can_edit_board(&self, _cx: &App) -> bool {
        if self.read_only || self.preview { return false; }
        #[cfg(all(target_os = "ios", feature = "cloudkit-sync"))]
        return crate::cloud_sync::shared::can_edit_in(&self.library_root, _cx);
        #[cfg(not(all(target_os = "ios", feature = "cloudkit-sync")))]
        true
    }

    pub(super) fn open_board(&mut self, id: BlockId, window: &mut Window, cx: &mut Context<Self>) {
        let view_only = (crate::WEB_LIBRARY || cfg!(target_os = "ios")) && self.read_only;
        if view_only || self.can_edit_board(cx) { self.open_board_view(id, view_only, window, cx); }
    }

    fn open_board_view(&mut self, id: BlockId, view_only: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(BlockKind::Board(bd)) = self.core.block(id).map(|b| b.kind.clone()) else { return };
        if self.board_open() || self.preview || (!view_only && !self.can_edit_board(cx)) { return; }
        if self.comments.open { self.close_comments(window, cx); }
        #[cfg(target_os = "ios")]
        {
            self.dismiss_touch_menu();
            gpui_mobile::hide_keyboard();
        }
        let view = cx.new(|cx| {
            let mut view = BoardView::new(bd, self.library_root.clone(), window, cx);
            view.read_only = crate::WEB_LIBRARY && view_only;
            view.view_only = view_only;
            if view_only { view.painter.borrow_mut().screen_frame_names = false; }
            view
        });
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        view.update(cx, |view, _| {
            view.painter.borrow_mut().web_shared_route = self.web_shared_route.clone();
            view.export_name = crate::settings::display_title(&self.core.doc.title.text);
        });
        let sub = cx.subscribe_in(&view, window, move |e, view, ev: &BoardEvent, window, cx| {
            if !e.boards.open.as_ref().is_some_and(|(_, open, _)| open.entity_id() == view.entity_id()) { return; }
            match ev {
                BoardEvent::Close => e.close_board((!view.read(cx).view_only).then(|| view.read(cx).board()), window, cx),
                // Saved as it's edited: one document undo step per board session.
                BoardEvent::Changed if !view.read(cx).view_only && e.can_edit_board(cx) => {
                    if e.core.set_board(id, Arc::unwrap_or_clone(view.read(cx).board()), e.boards.saved_once) {
                        e.boards.saved_once = true;
                        e.changed_preserving_viewport(window, cx);
                    }
                }
                BoardEvent::Changed => {}
                // The document's toast is hidden under an open board.
                BoardEvent::Toast(msg) => {
                    let (ws, msg) = (window.root::<crate::app::Workspace>().flatten(), msg.clone());
                    cx.defer(move |cx| { if let Some(ws) = ws { ws.update(cx, |ws, cx| ws.show_toast_kind(crate::editor_ui::ToastKind::Info, &msg, cx)); } });
                }
            }
        });
        self.boards.saved_once = false;
        self.boards.card_offset = (!self.board_file).then(|| self.block_bounds.borrow().get(&id).copied()
            .map(|bounds| bounds.top() - self.usable_viewport().top())).flatten();
        self.menu = None;
        self.slash = None;
        view.update(cx, |v, cx| v.focus(window, cx));
        self.boards.open = Some((id, view, sub));
        cx.notify();
    }

    #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
    pub(super) fn handoff_board_position(&self, cx: &App) -> Option<(BlockId, [f64; 2], f64, Vec<String>)> {
        let (id, view, _) = self.boards.open.as_ref()?;
        let view = view.read(cx);
        let (canvas, viewport) = (view.canvas(), view.viewport());
        if canvas.width <= 0. || canvas.height <= 0. { return None; }
        let center = [canvas.width / (2. * viewport.zoom) - viewport.scroll_x,
            canvas.height / (2. * viewport.zoom) - viewport.scroll_y];
        let ids = &view.app.selected_element_ids;
        let selected = if !self.read_only && ids.len() <= 32 && ids.iter().map(String::len).sum::<usize>() <= 512 { ids.iter().cloned().collect() } else { Vec::new() };
        Some((*id, center, viewport.zoom, selected))
    }

    #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
    pub(super) fn restore_handoff_board(&mut self, id: BlockId, center: [f64; 2], zoom: f64, selected: &[String], window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.boards.open.as_ref().is_some_and(|(open, _, _)| *open != id) { self.close_open_board(window, cx); }
        if !self.board_open() { self.open_board_view(id, !self.can_edit_board(cx), window, cx); }
        let Some((open, view, _)) = &self.boards.open else { return false; };
        if *open != id { return false; }
        let editable = self.can_edit_board(cx);
        view.update(cx, |view, cx| {
            view.clear_selection();
            if editable && selected.iter().all(|id|view.scene.get_non_deleted_element(id).is_some()) {
                view.app.selected_element_ids = selected.iter().cloned().collect();
            }
            view.handoff_viewport = Some((center, zoom));
            cx.notify();
        });
        true
    }

    /// A standalone 画板: open its board at once (the file holds just the one).
    pub fn open_board_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.board_file || self.boards.open.is_some() { return }
        if let Some(id) = self.core.doc.blocks.iter().find(|b| matches!(b.kind, BlockKind::Board(_))).map(|b| b.id) {
            if cfg!(target_os = "ios") { self.open_board_view(id, !self.can_edit_board(cx), window, cx); }
            else { self.open_board(id, window, cx); }
        }
    }

    #[cfg(target_os = "ios")]
    pub(super) fn sync_standalone_board_access(&mut self, cx: &mut Context<Self>) {
        if let Some((_, view, _)) = &self.boards.open {
            let view_only = !self.can_edit_board(cx);
            view.update(cx, |v, cx| { v.view_only = view_only; cx.notify(); });
        }
    }

    #[cfg(target_os = "ios")]
    pub(crate) fn finish_mobile_board_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((id, view, _)) = self.boards.open.as_ref() && self.board_file && !view.read(cx).view_only {
            let (id, view) = (*id, view.clone());
            view.update(cx, |v, cx| v.finish_pending(window, cx));
            if self.core.set_board(id, Arc::unwrap_or_clone(view.read(cx).board()), self.boards.saved_once) {
                self.boards.saved_once = true;
                self.changed_preserving_viewport(window, cx);
            }
        }
    }

    /// Leaves the board, writing `board` back when it changed (one undo step);
    /// a standalone file is left altogether.
    pub(super) fn close_board(&mut self, board: Option<Arc<Board>>, window: &mut Window, cx: &mut Context<Self>) {
        let Some((id, ..)) = self.boards.open.take() else { return };
        if self.comments.open { self.close_comments(window, cx); }
        if let Some(bd) = board && self.can_edit_board(cx) && self.core.set_board(id, Arc::unwrap_or_clone(bd), self.boards.saved_once) {
            self.changed_preserving_viewport(window, cx);
        }
        #[cfg(target_os = "ios")]
        gpui_mobile::hide_keyboard();
        if self.board_file {
            cx.emit(EditorEvent::Leave);
        } else {
            if let Some(y) = self.boards.card_offset.take() {
                self.reveal = Some((super::render::Reveal::BoardReturn(id, y), 0));
            }
            crate::gpui_compat::focus(window, &self.focus, cx);
        }
        cx.notify();
    }

    /// The open board is in the middle of something (a drag, a text): a
    /// change from outside waits.
    pub fn board_busy(&self, cx: &App) -> bool { self.boards.open.as_ref().is_some_and(|o| o.1.read(cx).busy()) }

    /// The document was replaced (a change from outside, 重新载入, a sibling
    /// window's edit): the open board follows its block, keeping where it
    /// looks. `at`: the open board's place among the old document's boards,
    /// for when the block's id changed with the reading.
    pub(super) fn follow_open_board(&mut self, at: Option<usize>, cx: &mut Context<Self>) {
        let Some((id, view, _)) = &mut self.boards.open else { return };
        let boards = self.core.units().iter().filter_map(|u| match self.core.block(u.id).map(|b| &b.kind) { Some(BlockKind::Board(bd)) => Some((u.id, bd.clone())), _ => None }).collect::<Vec<_>>();
        let found = boards.iter().find(|b| b.0 == *id).or_else(|| at.and_then(|i| boards.get(i))).cloned();
        match found {
            Some((now, bd)) => { *id = now; view.update(cx, |v, cx| v.reload(&bd, cx)); }
            // its block is gone: back to the document (a standalone file always has its board)
            None => self.boards.open = None,
        }
    }

    /// The open board's place among the document's boards.
    pub(super) fn open_board_at(&self) -> Option<usize> {
        let (id, ..) = self.boards.open.as_ref()?;
        self.core.units().iter().filter(|u| matches!(self.core.block(u.id).map(|b| &b.kind), Some(BlockKind::Board(_)))).position(|u| u.id == *id)
    }

    /// A board is open (in place of the document).
    pub fn board_open(&self) -> bool { self.boards.open.is_some() }

    pub(super) fn open_board_block(&self) -> Option<BlockId> { self.boards.open.as_ref().map(|(id, ..)| *id) }

    #[cfg(target_os = "ios")]
    pub(crate) fn close_mobile_board(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((_, view, _)) = &self.boards.open {
            view.update(cx, |view, cx| view.close(window, cx));
        }
    }

    /// The open board's view (the harness drops files on it).
    #[cfg(any(feature = "devtools", target_os = "ios", all(target_family = "wasm", feature = "web-sync")))]
    pub fn board_view(&self) -> Option<Entity<BoardView>> { self.boards.open.as_ref().map(|o| o.1.clone()) }

    /// The open board, filling the note pane under the app's header.
    pub(super) fn board_el(&self) -> Option<AnyElement> {
        let (id, view, _) = self.boards.open.as_ref()?;
        Some(self.with_object_attribution(*id, view.clone().into_any_element()))
    }

    /// Leaves the open board for the document it's in (the header's
    /// breadcrumb); a standalone file has nothing to go back to.
    pub fn close_open_board(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.board_file { return }
        let Some((_, view, _)) = self.boards.open.as_ref() else { return };
        let view = view.clone();
        view.update(cx, |v, cx| v.finish_pending(window, cx));
        let board = (!view.read(cx).view_only).then(|| view.read(cx).board());
        self.close_board(board, window, cx);
    }

    /// The open board belongs to the document (not a standalone file).
    pub fn board_block_open(&self) -> bool { self.boards.open.is_some() && !self.board_file }
}

#[cfg(target_os = "ios")]
impl Editor {
    #[cfg(feature = "mobile-qa")]
    pub(crate) fn mobile_board_probe(&self) -> Option<String> {
        let (id, ..) = self.boards.open.as_ref()?;
        let BlockKind::Board(board) = &self.core.block(*id)?.kind else { return None; };
        let elements: Vec<_> = board.elements.iter().map(|e| (&e.id, e.ty().as_str(), e.x, e.y, e.width, e.height)).collect();
        Some(serde_json::json!({"elements":elements}).to_string())
    }

    #[cfg(feature = "mobile-qa")]
    pub(crate) fn mobile_board_viewport_probe(&self, cx: &App) -> Option<serde_json::Value> {
        let (_, view, _) = self.boards.open.as_ref()?;
        let view = view.read(cx);
        let viewport = view.viewport();
        let canvas = view.canvas();
        let selected: Vec<_> = view.selected_elements().into_iter().map(|e| &e.id).collect();
        Some(serde_json::json!({
            "elements":view.scene.non_deleted_elements().map(|e| (&e.id,e.x,e.y,e.width,e.height,e.ty().as_str())).collect::<Vec<_>>(),
            "selected":selected,
            "boardControls":*view.qa_controls.borrow(),
            "canUndo":view.can_undo(), "canRedo":view.can_redo(),
            "viewport":[viewport.scroll_x,viewport.scroll_y,viewport.zoom],
            "canvas":[canvas.offset_left,canvas.offset_top,canvas.width,canvas.height]
        }))
    }
}
