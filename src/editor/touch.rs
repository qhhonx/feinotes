//! Touch selection around the shared Core and the system edit menu.
use super::{core::{Pos, Selection}, view::Editor};
use crate::{editor_theme::Theme, model::BlockId};
use super::table::{CellSel, CellSelKind};
use gpui::*;
use std::cell::{Cell, RefCell};

/// A rendered horizontal scroller in GPUI editor coordinates.
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum HorizontalScroll { Table = 0, Code = 1, Database = 2, Board = 3 }

struct HorizontalViewport {
    bounds: Bounds<Pixels>,
    #[cfg(feature = "mobile-qa")]
    kind: HorizontalScroll,
    #[cfg(feature = "mobile-qa")]
    offset: Pixels,
}

thread_local! {
    static TABLE_CONTROLS: RefCell<Vec<(TableControl, Bounds<Pixels>)>> = const { RefCell::new(Vec::new()) };
    static HORIZONTAL_VIEWPORTS: RefCell<Vec<HorizontalViewport>> = const { RefCell::new(Vec::new()) };
}

pub(crate) fn clear_scroll_hitboxes() {
    HORIZONTAL_VIEWPORTS.with_borrow_mut(Vec::clear);
    DOCUMENT_SCROLL_HITBOX.set(None);
    MEDIA_GRIPS.set(None);
    CATALOGUE.set(None);
    DATABASE_DOCK_GRIP.set(None);
    TABLE_CONTROLS.with_borrow_mut(Vec::clear);
}

thread_local! {
    static NATIVE_SCROLL: Cell<bool> = const { Cell::new(false) };
    static SCROLL_METRICS: Cell<Option<[f32; 2]>> = const { Cell::new(None) };
    static DATABASE_DOCK_GRIP: Cell<Option<Bounds<Pixels>>> = const { Cell::new(None) };
    static CATALOGUE: Cell<Option<Bounds<Pixels>>> = const { Cell::new(None) };
    static MEDIA_GRIPS: Cell<Option<[Bounds<Pixels>; 4]>> = const { Cell::new(None) };
    static ACTIVE_DRAG: Cell<bool> = const { Cell::new(false) };
    static DOCUMENT_SCROLL_HITBOX: RefCell<Option<Hitbox>> = const { RefCell::new(None) };
}

#[unsafe(no_mangle)]
extern "C" fn fei_ios_enable_native_scroll(enabled: bool) {
    NATIVE_SCROLL.set(enabled);
    clear_native_scroll_layout();
}

pub(super) fn native_scroll_enabled() -> bool { NATIVE_SCROLL.get() }

pub(super) fn clear_native_scroll_layout() {
    SCROLL_METRICS.set(None);
    ACTIVE_DRAG.set(false);
    DOCUMENT_SCROLL_HITBOX.set(None);
    MEDIA_GRIPS.set(None);
    CATALOGUE.set(None);
    DATABASE_DOCK_GRIP.set(None);
    TABLE_CONTROLS.with_borrow_mut(Vec::clear);
}

#[unsafe(no_mangle)]
unsafe extern "C" fn fei_ios_native_scroll_metrics(out: *mut [f32; 2]) -> bool {
    let Some(out) = (unsafe { out.as_mut() }) else { return false; };
    let Some(metrics) = SCROLL_METRICS.get() else { return false; };
    *out = metrics;
    true
}

#[unsafe(no_mangle)]
extern "C" fn fei_ios_native_scroll_reserved() -> bool { ACTIVE_DRAG.get() }

pub(crate) fn document_scroll_at(position: Point<Pixels>, window: &Window) -> bool {
    NATIVE_SCROLL.get() && !direct_control_at(position) && DOCUMENT_SCROLL_HITBOX.with_borrow(|hitbox| {
        hitbox.as_ref().is_some_and(|hitbox| hitbox.should_handle_scroll_at(position, window))
    })
}

/// Above the document rows and below floating editor controls. Both recognizers
/// use this hitbox, so an occluding popup keeps its own vertical scroll.
pub(super) fn native_scroll_surface() -> impl IntoElement {
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        |_, hitbox, window, _| {
            let id = hitbox.id;
            DOCUMENT_SCROLL_HITBOX.set(Some(hitbox));
            window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                if phase.capture() && NATIVE_SCROLL.get() && event.source == ScrollSource::Touch
                    && event.delta.pixel_delta(px(20.)).y != px(0.) && id.should_handle_scroll(window)
                {
                    cx.stop_propagation();
                }
            });
        },
    ).absolute().inset_0()
}

impl Editor {
    pub(crate) fn apply_native_scroll(&mut self, delta: f32, top: bool, cx: &mut Context<Self>) {
        if !NATIVE_SCROLL.get() || self.board_open() || self.table_open() { return; }
        self.reveal = None;
        self.autoscroll = false;
        if top {
            self.list.scroll_to(ListOffset { item_ix: 0, offset_in_item: px(0.) });
        } else {
            self.list.scroll_by(px(delta));
        }
        cx.notify();
    }
}


pub(super) fn record_horizontal_viewport(kind: HorizontalScroll, bounds: Bounds<Pixels>, scroll: &ScrollHandle, window: &Window) {
    if scroll.max_offset().x <= px(0.5) { return; }
    record_pan_region(kind, bounds.intersect(&scroll.bounds()), scroll.offset().x, window);
}

/// Painted content that owns a horizontal drag from touch-down, including at its scroll limits.
pub(crate) fn record_pan_region(_kind: HorizontalScroll, bounds: Bounds<Pixels>, _offset: Pixels, window: &Window) {
    let bounds = bounds.intersect(&window.content_mask().bounds);
    if bounds.size.width > px(0.) && bounds.size.height > px(0.) {
        HORIZONTAL_VIEWPORTS.with_borrow_mut(|viewports| viewports.push(HorizontalViewport {
            bounds,
            #[cfg(feature = "mobile-qa")]
            kind: _kind,
            #[cfg(feature = "mobile-qa")]
            offset: _offset,
        }));
    }
}

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(super) enum TablePart { Whole, Bar(bool, usize), Width(usize), Insert(bool), Delete(bool) }

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(super) struct TableControl(pub BlockId, pub TablePart);

pub(super) fn table_control(control: TableControl) -> impl IntoElement {
    canvas(|_, _, _| (), move |b, _, window, _| {
        let b = b.intersect(&window.content_mask().bounds);
        if b.size.width > px(0.) && b.size.height > px(0.) {
            TABLE_CONTROLS.with_borrow_mut(|items| items.push((control, b)));
        }
    }).absolute().inset_0()
}

fn table_at(p: Point<Pixels>) -> Option<TableControl> {
    TABLE_CONTROLS.with_borrow(|items| items.iter().rev().find(|(_, b)| b.contains(&p)).map(|(target, _)| *target))
}

pub(super) fn catalogue_target() -> impl IntoElement {
    canvas(|_, _, _| (), |bounds, _, window, _| {
        CATALOGUE.set(Some(bounds.intersect(&window.content_mask().bounds)));
    }).absolute().inset_0()
}

#[cfg(feature = "mobile-qa")]
pub(super) fn catalogue_bounds() -> Option<[f32; 4]> {
    CATALOGUE.get().map(|r| [r.left(), r.top(), r.size.width, r.size.height].map(f32::from))
}

/// The floating grip receives its own touch stream even when it sits on the navigation edge.
pub(crate) fn record_database_dock_grip(bounds: Bounds<Pixels>, window: &Window) {
    DATABASE_DOCK_GRIP.set(Some(bounds.intersect(&window.content_mask().bounds)));
}

fn direct_control_at(p: Point<Pixels>) -> bool {
    DATABASE_DOCK_GRIP.get().is_some_and(|b| b.contains(&p)) || CATALOGUE.get().is_some_and(|bounds| bounds.contains(&p)) || table_at(p).is_some() || MEDIA_GRIPS.get().is_some_and(|grips| grips.iter().any(|b| b.size.width > px(0.) && b.size.height > px(0.) && b.contains(&p)))
}

#[unsafe(no_mangle)]
extern "C" fn fei_ios_direct_control_at(x: f32, y: f32) -> bool { direct_control_at(point(px(x),px(y))) }

#[cfg(feature = "mobile-qa")]
pub(super) fn table_controls_probe() -> Vec<serde_json::Value> {
    TABLE_CONTROLS.with_borrow(|items| items.iter().map(|(TableControl(id, part), b)| serde_json::json!({
        "id":id.0,"part":format!("{part:?}"),"rect":[f32::from(b.left()),f32::from(b.top()),f32::from(b.size.width),f32::from(b.size.height)]
    })).collect())
}

#[unsafe(no_mangle)]
extern "C" fn fei_ios_horizontal_scroll_at(x: f32, y: f32) -> bool {
    let p = point(px(x), px(y));
    direct_control_at(p)
        || HORIZONTAL_VIEWPORTS.with_borrow(|viewports| viewports.iter().any(|v| v.bounds.contains(&p)))
}

#[cfg(feature = "mobile-qa")]
#[unsafe(no_mangle)]
unsafe extern "C" fn fei_ios_qa_horizontal_scroll(kind: u8, out: *mut [f32; 5]) -> bool {
    let Some(out) = (unsafe { out.as_mut() }) else { return false; };
    HORIZONTAL_VIEWPORTS.with_borrow(|viewports| {
        let Some(v) = viewports.iter().find(|v| v.kind as u8 == kind) else { return false; };
        let b = v.bounds;
        *out = [b.left().into(), b.top().into(), b.size.width.into(), b.size.height.into(), v.offset.into()];
        true
    })
}
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Default)]
pub(super) struct TouchState { media_resize: bool, table: Option<(TableControl, u64)>, block_drag: bool, drag: Option<Drag>, menu: Option<MenuStamp>, point: Point<Pixels> }
struct MenuStamp { serial: u64, generation: u64, selection: Selection, blocks: Option<super::core::BlockSel>, cells: Option<super::table_ops::CellSel> }
#[derive(Clone,Copy)]
enum Drag {
    Word { before: Selection, word: Selection, start: Point<Pixels> },
    Handle { before: Selection, fixed: Pos, offset: Point<Pixels> },
}
static SERIAL: AtomicU64 = AtomicU64::new(1);

impl Editor {
    pub(crate) fn select_word_at_caret(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.composing() || self.core.in_block_mode() || !self.core.sel.is_collapsed() { return; }
        let pos = self.core.sel.head;
        let Some(text) = self.core.text_of(pos.block) else { return };
        if text.text.is_empty() { return; }
        let word = super::core::word_at(&text.text,pos.offset);
        let Some((point,_)) = self.point_of(pos) else { return };
        crate::gpui_compat::focus(window,&self.focus,cx);
        self.set_caret(Pos::new(pos.block,word.start),false);
        self.core.sel.head = Pos::new(pos.block,word.end);
        self.present_touch_menu(point,cx);
        cx.notify();
    }

    pub(super) fn reset_touch_selection(&mut self) {
        self.reset_touch_gestures();
        self.invalidate_table_controls();
    }

    pub(super) fn reset_touch_gestures(&mut self) {
        self.touch.drag = None;
        if std::mem::take(&mut self.touch.media_resize) { self.cancel_image_resize(); self.cancel_file_resize(); }
        if self.touch.table.take().is_some() { self.tables.drag = None; self.tables.scrolled = None; self.toolbar_hidden = false; }
        ACTIVE_DRAG.set(false);
        if std::mem::take(&mut self.touch.block_drag) { self.block_drag = None; self.toolbar_hidden = false; }
        self.dragging = false;
        self.dismiss_touch_menu();
    }

    pub(super) fn dismiss_touch_menu(&mut self) {
        self.touch.menu = None;
        unsafe { fei_ios_dismiss_text_menu(); }
    }

    pub(super) fn present_touch_menu(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let serial = SERIAL.fetch_add(1,Ordering::Relaxed);
        self.touch.point = position;
        self.touch.menu = Some(MenuStamp { serial,generation: self.core.generation,selection: self.core.sel,
            blocks: self.core.block_sel,cells: self.core.cell_sel });
        let (start,end) = self.core.ordered();
        let rect = self.point_of(start).zip(self.point_of(end)).map(|((a,ah),(b,bh))| {
            [f32::from(a.x.min(b.x)-px(10.)),f32::from(a.y.min(b.y)-px(12.)),
                f32::from((a.x-b.x).abs()+px(20.)),f32::from((a.y-b.y).abs()+ah.max(bh)+px(24.))]
        }).unwrap_or([f32::from(position.x),f32::from(position.y),1.,20.]);
        let handles: Vec<[f32;2]> = self.touch_handles().into_iter().map(|(first,p,h)|
            [f32::from(p.x),f32::from(p.y+if first { -px(5.) } else { h+px(5.) })]).collect();
        let tr = crate::settings::tr;
        let request = serde_json::json!({ "serial": serial,"x": f32::from(position.x),"y": f32::from(position.y),"rect": rect,"handles": handles,
            "editable": !self.read_only && crate::cloud_sync::shared::can_edit_in(&self.library_root,cx),"selected": !self.core.sel.is_collapsed() || self.core.in_block_mode() || self.core.cell_sel.is_some(),
            "canComment": self.can_comment(cx) && !self.core.sel.is_collapsed(),
            "labels": { "comment": tr("添加批注","Add comment"),"cut": tr("剪切","Cut"),"copy": tr("复制","Copy"),"paste": tr("粘贴","Paste"),
                "select-all": tr("全选","Select All"),"bold": tr("加粗","Bold"),"italic": tr("斜体","Italic"),"format":tr("更多样式…","More styles…") } });
        if let Ok(json) = std::ffi::CString::new(request.to_string()) { unsafe { fei_ios_present_text_menu(json.as_ptr()); } }
    }

    pub(crate) fn validate_touch_menu(&mut self, serial: u64, action: &str, cx: &App) -> bool {
        let Some(stamp) = self.touch.menu.take() else { return false };
        stamp.serial == serial && stamp.generation == self.core.generation && stamp.selection == self.core.sel && stamp.blocks == self.core.block_sel && stamp.cells == self.core.cell_sel
            && (matches!(action,"copy" | "select-all") || (action == "comment" && self.can_comment(cx)) || (!self.read_only && crate::cloud_sync::shared::can_edit_in(&self.library_root,cx)))
    }

    pub(crate) fn repeat_touch_menu(&mut self, cx: &mut Context<Self>) { self.present_touch_menu(self.touch.point,cx); }

    fn touch_long_press(&mut self, event: &LongPressEvent, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        match event.phase {
            TouchPhase::Started => {
                if window.default_prevented() || !bounds.contains(&event.start_position) { return; }
                #[cfg(target_os="ios")]
                if !self.read_only && !self.composing() {
                    let point=event.start_position;
                    let container=self.block_bounds.borrow().iter().filter_map(|(id,b)| {
                        let kind=self.core.kind_of(*id)?;
                        if !matches!(kind,crate::model::BlockKind::Grid|crate::model::BlockKind::Callout{..}|crate::model::BlockKind::Quote|crate::model::BlockKind::Divider|crate::model::BlockKind::DataTable(_)|crate::model::BlockKind::SubPageList) || !b.contains(&point) {return None}
                        let edge=(point.x-b.left()).min(b.right()-point.x).min(point.y-b.top()).min(b.bottom()-point.y);
                        (edge<=px(10.) || matches!(kind,crate::model::BlockKind::Divider)).then_some((*id,b.size.height))
                    }).min_by(|a,b|f32::from(a.1).total_cmp(&f32::from(b.1))).map(|p|p.0);
                    if let Some(id)=container {
                        self.present_block_controls(id,cx);
                        window.prevent_default(); cx.stop_propagation(); return
                    }
                }
                if let Some(id) = self.touch_block_handle_at(event.start_position,window,cx) {
                    self.dismiss_touch_menu();
                    self.press_handle(id,event.start_position);
                    self.touch.block_drag = true;
                    window.capture_long_press(&cx.entity());
                    window.prevent_default();
                    cx.stop_propagation();
                    return;
                }
                if self.menu.is_some() || self.slash.is_some() || self.pos_at(event.start_position).is_none() { return; }
                let before = self.core.sel;
                self.link_ui.click = None;
                self.dismiss_touch_menu();
                let Some(pos) = self.pos_at(event.start_position) else { return };
                let Some(text) = self.core.text_of(pos.block) else { return };
                let word = super::core::word_at(&text.text,pos.offset);
                crate::gpui_compat::focus(window,&self.focus,cx);
                self.core.clear_block_sel();
                self.set_caret(Pos::new(pos.block,word.start),false);
                self.core.sel.head = Pos::new(pos.block,word.end);
                self.dragging = false;
                self.touch.drag = Some(Drag::Word { before,word: self.core.sel,start: event.start_position });
                self.toolbar_hidden = true;
                window.capture_long_press(&cx.entity());
                window.prevent_default();
                cx.stop_propagation();
            }
            TouchPhase::Moved if window.has_long_press_capture(&cx.entity()) => {
                if self.touch.block_drag {
                    self.block_drag_move(event.position,true,window,cx);
                    cx.stop_propagation();
                    return;
                }
                if let Some(Drag::Word { word,start,.. }) = self.touch.drag {
                    if (event.position-start).magnitude() > 5. {
                        if let Some(pos) = self.pos_at(event.position) {
                            let units = self.core.units();
                            let order = |p: Pos| (units.iter().position(|unit| unit.id == p.block).unwrap_or(0),p.offset);
                            let fixed = if order(pos) < order(word.anchor) { word.head } else { word.anchor };
                            if order(pos) < order(word.anchor) || order(pos) > order(word.head) { self.touch_extend(fixed,pos,cx); }
                        }
                    }
                }
                cx.stop_propagation();
            }
            TouchPhase::Ended if window.has_long_press_capture(&cx.entity()) && self.touch.block_drag => {
                self.touch.block_drag = false;
                self.block_drag_move(event.position,true,window,cx);
                self.end_block_drag(Some(event.position),window,cx);
                cx.stop_propagation();
            }
            TouchPhase::Ended if window.has_long_press_capture(&cx.entity()) && matches!(self.touch.drag,Some(Drag::Word { .. })) => {
                self.touch.drag = None;
                self.dragging = false;
                self.present_touch_menu(event.position,cx);
                cx.notify();
                cx.stop_propagation();
            }
            TouchPhase::Cancelled => {
                if std::mem::take(&mut self.touch.block_drag) { self.cancel_block_drag(cx); }
                self.cancel_touch_drag(cx);
            }
            _ => {}
        }
    }

    fn touch_extend(&mut self, fixed: Pos, pos: Pos, cx: &mut Context<Self>) {
        if self.core.cell_of(fixed.block) != self.core.cell_of(pos.block) { return; }
        self.core.sel = Selection { anchor: fixed,head: pos };
        self.core.pending_marks = None;
        self.toolbar_hidden = true;
        cx.notify();
    }

    fn cancel_touch_drag(&mut self, cx: &mut Context<Self>) {
        if let Some(drag) = self.touch.drag.take() {
            self.core.sel = match drag { Drag::Word { before,.. } | Drag::Handle { before,.. } => before };
            self.dragging = false;
            self.dismiss_touch_menu();
            cx.notify();
        }
    }

    fn touch_handles(&self) -> Vec<(bool,Point<Pixels>,Pixels)> {
        if self.core.sel.is_collapsed() || self.core.in_block_mode() || self.core.cell_sel.is_some() { return vec![]; }
        let (start,end) = self.core.ordered();
        [(true,start),(false,end)].into_iter().filter_map(|(first,pos)| self.point_of(pos).map(|(p,h)| (first,p,h))).collect()
    }

    pub(super) fn can_touch_table(&self, id: BlockId, cx: &App) -> bool {
        !self.read_only && self.menu.is_none() && self.slash.is_none() && !self.mobile_block_picking
            && self.mobile_table_target().is_some_and(|t| t.0 == id)
            && crate::cloud_sync::shared::can_edit_in(&self.library_root, cx)
    }

    pub(super) fn table_touch_action(&mut self, target: TableControl, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_touch_table(target.0, cx) { return; }
        let cols = match target.1 { TablePart::Insert(cols) | TablePart::Delete(cols) => cols, _ => return };
        let kind = if cols { CellSelKind::Cols } else { CellSelKind::Rows };
        if !self.core.cell_sel.is_some_and(|s| s.table == target.0 && s.kind == kind) { return; }
        let Some((_, range)) = self.core.cell_range() else { return };
        use super::table_actions::TableAction;
        let command = if matches!(target.1, TablePart::Insert(_)) {
            TableAction::Insert { table: target.0, cols, at: if cols { range.right + 1 } else { range.bottom + 1 } }
        } else { TableAction::DeleteSelected };
        self.table_action(command, window, cx);
    }

    fn touch_handle_drag(&mut self, event: &TouchDragEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.phase == TouchPhase::Started && !window.default_prevented()
            && let Some(target) = table_at(event.start_position)
            && self.can_touch_table(target.0, cx)
        {
            self.dismiss_touch_menu();
            self.touch.table = Some((target, self.core.generation));
            match target.1 {
                TablePart::Bar(cols, index) => self.bar_down(target.0, cols, index, event.start_position, false, window, cx),
                TablePart::Width(col) => {
                    if let Some(w0) = self.core.table(target.0).and_then(|t| t.col_widths.get(col)).copied() {
                        self.tables.drag = Some(super::table::Drag::Resize { table: target.0, col, x0: event.start_position.x.into(), w0, live: w0 });
                    }
                }
                TablePart::Whole => {
                    self.core.select_cells(CellSel { table: target.0, anchor: (0, 0), head: (0, 0), kind: CellSelKind::Table });
                    cx.notify();
                }
                TablePart::Insert(_) | TablePart::Delete(_) => {}
            }
            ACTIVE_DRAG.set(true);
            window.prevent_default();
            cx.stop_propagation();
            return;
        }
        if let Some((target, generation)) = self.touch.table {
            let valid = generation == self.core.generation && self.can_touch_table(target.0, cx);
            if event.phase == TouchPhase::Cancelled || !valid {
                self.tables.drag = None;
                self.tables.scrolled = None;
                self.toolbar_hidden = false;
                self.touch.table = None;
                ACTIVE_DRAG.set(false);
                cx.notify();
            } else if matches!(event.phase, TouchPhase::Moved | TouchPhase::Ended) {
                if self.tables.drag.is_some() { self.table_drag_move(event.position, true, window, cx); }
                if event.phase == TouchPhase::Ended {
                    self.touch.table = None;
                    ACTIVE_DRAG.set(false);
                    self.end_table_drag(window, cx);
                    // Structural selection owns the completed gesture. On landscape
                    // iPad the text keyboard can otherwise cover its adjacent actions.
                    if matches!(target.1, TablePart::Bar(..) | TablePart::Whole) && self.core.cell_sel.is_some() {
                        gpui_mobile::hide_keyboard();
                    }
                    if table_at(event.position) == Some(target) && (event.position-event.start_position).magnitude() <= 10. {
                        self.table_touch_action(target, window, cx);
                    }
                }
            }
            cx.stop_propagation();
            return;
        }
        if event.phase == TouchPhase::Started && !window.default_prevented()
            && let Some((id, grips)) = self.touch_media_grips(window, cx)
            && let Some(i) = grips.iter().position(|b| b.size.width > px(0.) && b.size.height > px(0.) && b.contains(&event.start_position))
        {
            self.start_touch_media_resize(id, i, event.start_position, window, cx);
            self.touch.media_resize = self.resizing_image();
            if self.touch.media_resize {
                ACTIVE_DRAG.set(true);
                window.prevent_default();
                cx.stop_propagation();
                return;
            }
        }
        if self.touch.media_resize {
            match event.phase {
                TouchPhase::Moved => self.resize_to(event.position, false, cx),
                TouchPhase::Ended => {
                    self.resize_to(event.position, false, cx);
                    self.touch.media_resize = false;
                    ACTIVE_DRAG.set(false);
                    self.end_resize(window, cx);
                }
                TouchPhase::Cancelled => {
                    self.touch.media_resize = false;
                    ACTIVE_DRAG.set(false);
                    self.cancel_image_resize();
                    self.cancel_file_resize();
                    cx.notify();
                }
                TouchPhase::Started => {}
            }
            cx.stop_propagation();
            return;
        }
        match event.phase {
            TouchPhase::Started if !window.default_prevented() => {
                let candidate = self.touch_handles().into_iter().map(|(first,p,h)| {
                    let knob = point(p.x,p.y+if first { -px(5.) } else { h+px(5.) });
                    (first,p,h,(knob-event.start_position).magnitude())
                }).filter(|(_,_,_,distance)| *distance <= 22.).min_by(|a,b| a.3.total_cmp(&b.3));
                if let Some((first,p,h,_)) = candidate {
                    self.link_ui.click = None;
                    let (start,end) = self.core.ordered();
                    let caret = point(p.x,p.y+h/2.);
                    self.dismiss_touch_menu();
                    self.core.break_coalescing();
                    self.touch.drag = Some(Drag::Handle { before: self.core.sel,fixed: if first { end } else { start },offset: event.start_position-caret });
                    window.prevent_default();
                    cx.stop_propagation();
                }
            }
            TouchPhase::Moved => {
                if let Some(Drag::Handle { fixed,offset,.. }) = self.touch.drag {
                    if let Some(pos) = self.pos_at(event.position-offset) { self.touch_extend(fixed,pos,cx); }
                    cx.stop_propagation();
                }
            }
            TouchPhase::Ended => {
                if matches!(self.touch.drag,Some(Drag::Handle { .. })) {
                    self.touch.drag = None;
                    self.present_touch_menu(event.position,cx);
                    cx.notify();
                    cx.stop_propagation();
                }
            }
            TouchPhase::Cancelled => self.cancel_touch_drag(cx),
            _ => {}
        }
    }
}

pub(super) fn paint(entity: &Entity<Editor>, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    if NATIVE_SCROLL.get() {
        let ed = entity.read(cx);
        let viewport = ed.list.viewport_bounds();
        let offset = -ed.list.scroll_px_offset_for_scrollbar().y;
        let maximum = ed.list.max_offset_for_scrollbar().y;
        SCROLL_METRICS.set((viewport.size.height > px(0.)).then_some([offset.into(), maximum.into()]));
        ACTIVE_DRAG.set(ed.touch.media_resize || ed.touch.table.is_some() || ed.touch.drag.is_some() || ed.touch.block_drag || ed.dragging);
        MEDIA_GRIPS.set(ed.touch_media_grips(window, cx).map(|(_, grips)| grips));
    }
    if entity.read(cx).mobile_block_picking { return; }
    if window.last_input_was_touch() && entity.read(cx).focus.is_focused(window) {
        let viewport = entity.read(cx).list.viewport_bounds();
        for (first,p,h) in entity.read(cx).touch_handles() {
            let knob = point(p.x,p.y+if first { -px(5.) } else { h+px(5.) });
            if viewport.contains(&knob) {
                window.paint_quad(fill(Bounds::new(point(p.x-px(1.),p.y),size(px(2.),h)),Theme::caret()));
                window.paint_quad(fill(Bounds::new(knob-point(px(5.),px(5.)),size(px(10.),px(10.))),Theme::caret()).corner_radii(px(5.)));
            }
        }
    }
    let e = entity.clone();
    window.on_mouse_event(move |event: &LongPressEvent,phase,window,cx| {
        if phase.bubble() { e.update(cx,|ed,cx| ed.touch_long_press(event,bounds,window,cx)); }
    });
    let e = entity.clone();
    window.on_mouse_event(move |event: &TouchDragEvent,phase,window,cx| {
        if phase.bubble() { e.update(cx,|ed,cx| ed.touch_handle_drag(event,window,cx)); }
    });
}

unsafe extern "C" {
    fn fei_ios_present_text_menu(json: *const std::ffi::c_char);
    fn fei_ios_dismiss_text_menu();
}
