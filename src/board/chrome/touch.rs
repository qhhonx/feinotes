//! Touch presentation for the same board tools, property controls and contextual actions.
#[cfg(any(target_os = "ios", all(target_family = "wasm", feature = "web-sync")))]
use super::tip::ExTip;
#[cfg(any(target_os = "ios", all(target_family = "wasm", feature = "web-sync")))]
use web_time::Instant;
#[cfg(any(target_os = "ios", all(target_family = "wasm", feature = "web-sync")))]
use super::*;
#[cfg(any(target_os = "ios", all(target_family = "wasm", feature = "web-sync")))]
use crate::board::action::{BoardAction, Tool};
#[cfg(any(target_os = "ios", all(target_family = "wasm", feature = "web-sync")))]
use crate::settings::tr;
#[cfg(any(target_os = "ios", all(target_family = "wasm", feature = "web-sync")))]
use std::{cell::Cell, rc::Rc, time::Duration};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum TouchPanel {
    #[cfg(any(target_os = "ios", all(target_family = "wasm", feature = "web-sync")))]
    Tools,
    Style,
}

#[cfg(any(target_os = "ios", all(target_family = "wasm", feature = "web-sync")))]
const EDGE: f32 = 8.;
#[cfg(any(target_os = "ios", all(target_family = "wasm", feature = "web-sync")))]
pub(super) fn dock_width(board_width: Pixels) -> f32 {
    (f32::from(board_width) - 2. * EDGE).clamp(44., 408.)
}

#[cfg(any(target_os = "ios", all(target_family = "wasm", feature = "web-sync")))]
const ROW_HEIGHT: f32 = 48.;
#[cfg(any(target_os = "ios", all(target_family = "wasm", feature = "web-sync")))]
const FOLDED_WIDTH: f32 = 36.;
#[cfg(any(target_os = "ios", all(target_family = "wasm", feature = "web-sync")))]
const GRIP_WIDTH: f32 = 24.;
#[cfg(any(target_os = "ios", all(target_family = "wasm", feature = "web-sync")))]
const IDLE_DELAY: Duration = Duration::from_secs(5);

#[derive(Default)]
pub(crate) struct TouchDock {
    #[cfg(any(target_os = "ios", all(target_family = "wasm", feature = "web-sync")))]
    drag: Option<DockDrag>,
    #[cfg(any(target_os = "ios", all(target_family = "wasm", feature = "web-sync")))]
    settling: Cell<Option<DockSettle>>,
    #[cfg(any(target_os = "ios", all(target_family = "wasm", feature = "web-sync")))]
    peek: Option<EdgePeek>,
}

// The persisted position stays folded until the user actually relocates or resets it.
#[cfg(any(target_os = "ios", all(target_family = "wasm", feature = "web-sync")))]
struct EdgePeek {
    activity: Rc<Cell<Instant>>,
    _timer: Task<()>,
}

impl TouchDock {
    pub(crate) fn note_input(&self) {
        #[cfg(any(target_os = "ios", all(target_family = "wasm", feature = "web-sync")))]
        if let Some(peek) = &self.peek { peek.activity.set(Instant::now()); }
    }
}

#[cfg(any(target_os = "ios", all(target_family = "wasm", feature = "web-sync")))]
fn peek_from_edge(me: &mut BoardView, cx: &mut Context<BoardView>) {
    let activity = Rc::new(Cell::new(Instant::now()));
    let timer = cx.spawn(async move |board, cx| {
        let mut delay = IDLE_DELAY;
        loop {
            cx.background_executor().timer(delay).await;
            let next = board.update(cx, |me, cx| {
                let peek = me.touch_dock.peek.as_ref()?;
                let busy = me.touch_dock.drag.is_some() || me.gesture.is_some() || me.touch_panel.is_some()
                    || me.menu.is_some() || pop(cx).is_some() || me.sliding() || me.help_open()
                    || me.text.is_some() || me.frame_name.is_some() || me.multi.is_some() || me.app.cropping_element_id.is_some();
                #[cfg(any(target_os = "ios", target_family = "wasm"))]
                let busy = busy || me.has_board_contact();
                if busy { return Some(IDLE_DELAY); }
                let remaining = IDLE_DELAY.saturating_sub(peek.activity.get().elapsed());
                if !remaining.is_zero() { return Some(remaining); }
                let from = DockGeometry::new(me);
                me.touch_dock.peek = None;
                settle(me, from, Point::default(), cx);
                cx.notify();
                None
            });
            match next { Ok(Some(remaining)) => delay = remaining, _ => break }
        }
    });
    me.touch_dock.peek = Some(EdgePeek { activity, _timer: timer });

}

#[derive(Clone, Copy)]
#[cfg(any(target_os = "ios", all(target_family = "wasm", feature = "web-sync")))]
struct DockDrag {
    #[cfg(any(target_os = "ios", all(target_family = "wasm", feature = "web-sync")))]
    start: Point<Pixels>,
    origin: Point<Pixels>,
    delta: Point<Pixels>,
    #[cfg(any(target_os = "ios", all(target_family = "wasm", feature = "web-sync")))]
    moved: bool,
    width: f32,
    sample: Instant,
    velocity: Point<Pixels>,
}

#[derive(Clone, Copy)]
#[cfg(any(target_os = "ios", all(target_family = "wasm", feature = "web-sync")))]
struct DockSettle {
    from: DockGeometry,
    velocity: Point<Pixels>,
    start: Instant,
}

#[derive(Clone, Copy)]
#[cfg(any(target_os = "ios", all(target_family = "wasm", feature = "web-sync")))]
struct DockGeometry {
    center: Point<Pixels>, // relative to the safe area
    area: Size<Pixels>,
    width: f32,
    #[cfg(any(target_os = "ios", all(target_family = "wasm", feature = "web-sync")))]
    folded: bool,
    #[cfg(any(target_os = "ios", all(target_family = "wasm", feature = "web-sync")))]
    right_edge: bool,
}

#[cfg(any(target_os = "ios", all(target_family = "wasm", feature = "web-sync")))]
impl DockGeometry {
    fn new(me: &BoardView) -> Self {
        let prefs = crate::settings::prefs();
        let (top, bottom) = crate::editor::editor_chrome_insets();
        let bounds = me.bounds.get().size;
        let area = size(bounds.width.max(px(1.)), (bounds.height - px(top + bottom)).max(px(1.)));
        let folded = prefs.board_dock_folded && me.touch_dock.peek.is_none();
        let width = if folded { FOLDED_WIDTH } else { dock_width(area.width) };
        let center = if let Some(drag) = me.touch_dock.drag {
            drag.origin + drag.delta
        } else if let Some([x, y]) = prefs.board_dock_center {
            point(area.width * x, area.height * y)
        } else {
            point(area.width / 2., area.height)
        };
        let width = me.touch_dock.drag.map_or(width, |d| d.width);
        let mut g = Self {
            center, area, width,
            #[cfg(any(target_os = "ios", all(target_family = "wasm", feature = "web-sync")))]
            folded,
            #[cfg(any(target_os = "ios", all(target_family = "wasm", feature = "web-sync")))]
            right_edge: prefs.board_dock_center.is_some_and(|p| p[0] == 1.),
        };
        g.clamp_to_area();
        if let Some(motion) = me.touch_dock.settling.get() {
            let spring = SpringConfig::new(460., 2. * 460_f32.sqrt(), 1.);
            let elapsed = motion.start.elapsed().as_secs_f32();
            let mut finished = true;
            let mut sample = |from: f32, to: f32, speed: f32| {
                let distance = to - from;
                let initial = if distance.abs() > 1. { (speed / distance).clamp(-4., 4.) * distance } else { 0. };
                let state = spring.step(SpringState { position: from, velocity: initial }, to, elapsed);
                finished &= spring.is_settled(state, to, 0.1);
                state.position
            };
            let dest = g;
            g.center.x = px(sample(motion.from.center.x.into(), dest.center.x.into(), motion.velocity.x.into()));
            g.center.y = px(sample(motion.from.center.y.into(), dest.center.y.into(), motion.velocity.y.into()));
            g.width = sample(motion.from.width, dest.width, 0.);
            if finished { me.touch_dock.settling.set(None); return dest; }
            g.clamp_to_area();
        }
        g
    }

    fn expansion(self) -> f32 {
        ((self.width - FOLDED_WIDTH) / (dock_width(self.area.width) - FOLDED_WIDTH)).clamp(0., 1.)
    }

    fn height(self) -> f32 { FOLDED_WIDTH + self.expansion() * (ROW_HEIGHT - FOLDED_WIDTH) }

    fn clamp_to_area(&mut self) {
        let inset_x = px(EDGE + self.width / 2.).min(self.area.width / 2.);
        let inset_y = px(EDGE + self.height() / 2.).min(self.area.height / 2.);
        self.center.x = self.center.x.clamp(inset_x, self.area.width - inset_x);
        self.center.y = self.center.y.clamp(inset_y, self.area.height - inset_y);
    }

    #[cfg(any(target_os = "ios", all(target_family = "wasm", feature = "web-sync")))]
    fn panel_space(self) -> (bool, f32) {
        let above = self.center.y >= self.area.height / 2.;
        let space = if above { self.center.y } else { self.area.height - self.center.y };
        (above, (f32::from(space) - ROW_HEIGHT / 2. - 2. * EDGE).max(1.))
    }
}

#[cfg(any(target_os = "ios", all(target_family = "wasm", feature = "web-sync")))]
pub(super) fn selection_menu_position(me: &BoardView, x: Pixels) -> (Point<Pixels>, bool, f32) {
    let g = DockGeometry::new(me);
    let (above, room) = g.panel_space();
    let row_y = me.bounds.get().top() + px(crate::editor::editor_chrome_insets().0) + g.center.y;
    (point(x, row_y + px(if above { -30. } else { 30. })), above, room)
}

#[cfg(any(target_os = "ios", all(target_family = "wasm", feature = "web-sync")))]
fn settle(me: &BoardView, from: DockGeometry, velocity: Point<Pixels>, cx: &Context<BoardView>) {
    #[cfg(target_os = "ios")]
    let reduce = {
        unsafe extern "C" { fn fei_ios_board_reduce_motion() -> bool; }
        unsafe { fei_ios_board_reduce_motion() }
    };
    #[cfg(not(target_os = "ios"))]
    let reduce = cx.reduce_motion();
    if !reduce {
        me.touch_dock.settling.set(Some(DockSettle { from, velocity, start: Instant::now() }));
    }
    #[cfg(target_os = "ios")]
    let _ = cx;
}

#[cfg(any(target_os = "ios", all(target_family = "wasm", feature = "web-sync")))]
fn move_grip(me: &mut BoardView, pos: Point<Pixels>, phase: TouchPhase, cx: &mut Context<BoardView>) {
    let now = Instant::now();
    if phase == TouchPhase::Started {
        let g = DockGeometry::new(me);
        me.touch_dock.settling.set(None);
        me.touch_dock.drag = Some(DockDrag { start: pos, origin: g.center, delta: Point::default(),
            moved: false, width: g.width, sample: now, velocity: Point::default() });
        return;
    }
    let Some(mut drag) = me.touch_dock.drag else { return };
    let delta = pos - drag.start;
    let dt = now.duration_since(drag.sample).as_secs_f32();
    if dt > 0.1 {
        drag.velocity = Point::default();
    } else if dt > 0. && delta != drag.delta {
        drag.velocity = (delta - drag.delta) / dt;
    }
    drag.sample = now;
    drag.delta = delta;
    drag.moved |= drag.delta.magnitude() >= 6.;
    me.touch_dock.drag = Some(drag);
    if drag.moved || phase == TouchPhase::Ended {
        me.touch_panel = None;
        me.close_context_menu(cx);
        if pop(cx).is_some() { set_pop(None, cx); }
    }
    if phase != TouchPhase::Moved {
        let from = DockGeometry::new(me);
        me.touch_dock.drag = None;
        if phase == TouchPhase::Ended {
            let mut prefs = crate::settings::prefs();
            let temporary = me.touch_dock.peek.is_some();
            if !drag.moved && from.folded {
                peek_from_edge(me, cx);
            } else if temporary && drag.moved && drag.delta.magnitude() < 6. {
                me.touch_dock.note_input();
            } else {
                me.touch_dock.peek = None;
                if drag.moved {
                    let center = drag.origin + drag.delta;
                    let x = center.x / from.area.width;
                    let y = center.y / from.area.height;
                    let left = drag.delta.x <= px(-16.) && center.x - px(from.width / 2.) <= px(18.);
                    let right = drag.delta.x >= px(16.) && center.x + px(from.width / 2.) >= from.area.width - px(18.);
                    prefs.board_dock_folded = from.folded || left || right;
                    let x = if from.folded { if x < 0.5 { 0. } else { 1. } }
                        else if left { 0. } else if right { 1. } else { x.clamp(0., 1.) };
                    prefs.board_dock_center = Some([x, y.clamp(0., 1.)]);
                } else {
                    prefs.board_dock_center = None;
                    prefs.board_dock_folded = false;
                }
                if let Err(e) = crate::settings::save(&prefs) { log::warn!("Saving board toolbar position: {e}"); }
            }
        }
        settle(me, from, drag.velocity, cx);
    }
    cx.notify();
}

#[cfg(any(target_os = "ios", all(target_family = "wasm", feature = "web-sync")))]
fn grip(me: &BoardView, geometry: DockGeometry, cx: &Context<BoardView>) -> Stateful<Div> {
    let board = cx.entity().downgrade();
    let activity = me.touch_dock.peek.as_ref().map(|peek| peek.activity.clone());
    let expansion = geometry.expansion();
    let grip_width = FOLDED_WIDTH + (GRIP_WIDTH - FOLDED_WIDTH) * expansion;
    let input = canvas(move |b, w, _| {
        // Extend mostly toward the leading edge, clear of the first drawing tool.
        let x = b.right() - px(44.) + px(4.);
        let hit = Bounds::new(point(x, b.center().y - px(22.)), size(px(44.), px(44.)));
        w.insert_hitbox(hit, HitboxBehavior::Normal)
    }, move |_, hit, window, _| {
        // Observe input before a tool, canvas or menu consumes it. This never
        // claims an event and timers are only allocated for an edge peek.
        if let Some(activity) = activity {
            let down = activity.clone();
            window.on_mouse_event(move |_: &MouseDownEvent, phase, _, _| if phase.capture() { down.set(Instant::now()); });
            let up = activity.clone();
            window.on_mouse_event(move |_: &MouseUpEvent, phase, _, _| if phase.capture() { up.set(Instant::now()); });
            let touch = activity.clone();
            window.on_mouse_event(move |_: &TouchDragEvent, phase, _, _| if phase.capture() { touch.set(Instant::now()); });
            window.on_mouse_event(move |_: &ScrollEvent, phase, _, _| if phase.capture() { activity.set(Instant::now()); });
        }
        let touch = board.clone();
        window.on_mouse_event(move |ev: &TouchDragEvent, phase, w, cx| {
            if !phase.bubble() { return; }
            let _ = touch.update(cx, |me, cx| {
                if ev.phase == TouchPhase::Started {
                    if !hit.is_hovered(w) { return; }
                    w.prevent_default();
                } else if me.touch_dock.drag.is_none() { return; }
                move_grip(me, ev.position, ev.phase, cx);
                cx.stop_propagation();
            });
        });
        let mouse = board.clone();
        window.on_mouse_event(move |ev: &MouseMoveEvent, phase, _, cx| {
            if phase.bubble() && ev.pressed_button == Some(MouseButton::Left) {
                let _ = mouse.update(cx, |me, cx| if me.touch_dock.drag.is_some() {
                    move_grip(me, ev.position, TouchPhase::Moved, cx);
                    cx.stop_propagation();
                });
            }
        });
        window.on_mouse_event(move |ev: &MouseUpEvent, phase, _, cx| {
            if phase.bubble() && ev.button == MouseButton::Left {
                let _ = board.update(cx, |me, cx| if me.touch_dock.drag.is_some() {
                    move_grip(me, ev.position, TouchPhase::Ended, cx);
                    cx.stop_propagation();
                });
            }
        });
    }).absolute().inset_0();
    tool_icon("board-dock-grip", 44., false).w(px(grip_width)).h(px(geometry.height().min(44.))).children(probe(me, "dock-grip"))
        .child(crate::editor_ui::icon("grip-vertical", 19., style::on_surface()))
        .on_mouse_down(MouseButton::Left, cx.listener(|me, ev: &MouseDownEvent, _, cx| {
            move_grip(me, ev.position, TouchPhase::Started, cx);
            cx.stop_propagation();
        })).child(input)
}

#[cfg(any(target_os = "ios", all(target_family = "wasm", feature = "web-sync")))]
fn text_button(id: impl Into<ElementId>, label: &'static str, selected: bool) -> Stateful<Div> {
    tool_icon(id, 44., selected)
        .w_auto()
        .px(px(8.))
        .text_size(px(14.))
        .child(label)
}

#[cfg(any(target_os = "ios", all(target_family = "wasm", feature = "web-sync")))]
fn tools_panel(me: &BoardView, cx: &mut Context<BoardView>) -> Stateful<Div> {
    let mut grid = div().id("board-tool-grid").grid().grid_cols(5).gap(px(4.));
    for tool in toolbar::MAIN.into_iter().chain(toolbar::EXTRA) {
        grid = grid.child(toolbar::tool_button(me, tool, true, cx).w_full());
    }
    let locked = me.tool_locked();
    grid.child(
        tool_icon("board-touch-tool-lock", 44., locked)
            .w_full()
            .child(icon(
                if locked { "locked" } else { "unlocked" },
                style::ICON,
                tool_icon_color(locked),
            ))
            .ex_tip(tr("绘制后保持所选工具", "Keep selected tool active"), None)
            .on_click(
                cx.listener(|me, _, window, cx| me.run(BoardAction::ToggleToolLock, window, cx)),
            ),
    )
}

#[cfg(any(target_os = "ios", all(target_family = "wasm", feature = "web-sync")))]
fn history(me: &BoardView, redo: bool, cx: &Context<BoardView>) -> Stateful<Div> {
    let (id, name, action, available) = if redo {
        ("board-touch-redo", "redo", BoardAction::Redo, me.can_redo())
    } else {
        ("board-touch-undo", "undo", BoardAction::Undo, me.can_undo())
    };
    tool_icon(id, 44., false)
        .children(probe(me, name))
        .child(icon(
            name,
            style::ICON,
            if available {
                style::text()
            } else {
                style::disabled()
            },
        ))
        .when(available, |d| {
            d.on_click(cx.listener(move |me, _, window, cx| me.run(action.clone(), window, cx)))
        })
}

#[cfg(any(target_os = "ios", all(target_family = "wasm", feature = "web-sync")))]
pub(super) fn viewport_controls(me: &BoardView, cx: &Context<BoardView>) -> Div {
    let run = |action: BoardAction| {
        cx.listener(move |me: &mut BoardView, _, window, cx| me.run(action.clone(), window, cx))
    };
    div()
        .flex()
        .items_center()
        .justify_between()
        .child(
            tool_icon("board-touch-zoom-out", 44., false)
                .child(icon("zoom-out", style::ICON, style::text()))
                .on_click(run(BoardAction::ZoomOut)),
        )
        .child(
            tool_icon("board-touch-reset-zoom", 44., false)
                .w_auto()
                .px(px(6.))
                .child(format!("{:.0}%", me.viewport().zoom * 100.))
                .on_click(run(BoardAction::ResetZoom)),
        )
        .child(
            tool_icon("board-touch-zoom-in", 44., false)
                .child(icon("zoom-in", style::ICON, style::text()))
                .on_click(run(BoardAction::ZoomIn)),
        )
}

#[cfg(any(target_os = "ios", all(target_family = "wasm", feature = "web-sync")))]
pub(super) fn render(me: &BoardView, window: &mut Window, cx: &mut Context<BoardView>) -> Div {
    let bounds = me.bounds.get().size;
    let g = DockGeometry::new(me);
    let (above, room) = g.panel_space();
    if me.touch_dock.settling.get().is_some() { window.request_animation_frame(); }
    let width = dock_width(g.area.width);
    let progress = g.expansion();
    let dock = island("board-touch-dock", 0.).absolute().px(px(4. * progress)).py(px(2. * progress))
        .left(g.center.x - px(g.width / 2.)).w(px(g.width))
        .when(above, |d| d.bottom(g.area.height - g.center.y - px(g.height() / 2.)))
        .when(!above, |d| d.top(g.center.y - px(g.height() / 2.)))
        .flex().flex_col();
    let handle = grip(me, g, cx);
    if g.folded && progress == 0. { return div().absolute().inset_0().child(dock.child(handle)); }
    let selected = !me.app.selected_element_ids.is_empty();
    let style_available = properties::available(me, cx);
    let panel = me.touch_panel.map(|p| match p {
        TouchPanel::Style if !style_available => TouchPanel::Tools,
        p => p,
    });
    let preferred = if style_available {
        TouchPanel::Style
    } else {
        TouchPanel::Tools
    };
    let mut row = div().flex().justify_between().items_center().w(px(width - 8. - GRIP_WIDTH));
    let slots = ((width - 8. - GRIP_WIDTH) / 44.).floor() as usize;
    // Reserve the last position for the panel, even in a narrow split view.
    let quick = [
        Tool::Selection,
        Tool::Rectangle,
        Tool::FreeDraw,
        Tool::Arrow,
        Tool::Text,
    ];
    let finishing = me.multi.is_some() || me.app.cropping_element_id.is_some();
    if finishing {
        row = row.child(
            text_button("board-touch-finish", tr("完成", "Done"), false).on_click(
                cx.listener(|me, _, window, cx| crate::board::keys::enter(me, window, cx)),
            ),
        );
    }
    let slots = slots.saturating_sub(usize::from(finishing));
    let selection_menu = selected && panel.is_none();
    // Grip, main menu, paired history and the panel switch are pinned.
    let reserved = 4 + usize::from(selection_menu);
    for tool in quick.into_iter().take(slots.saturating_sub(reserved)) {
        row = row.child(toolbar::tool_button(me, tool, true, cx));
    }
    if selection_menu {
        row = row.child(tool_icon("board-selection-actions", 44., me.menu.is_some())
            .children(probe(me, "selection-actions"))
            .child(icon("dots", style::ICON, style::text()))
            .ex_tip(tr("选区操作", "Selection actions"), None)
            .on_click(cx.listener(move |me, ev: &ClickEvent, _, cx| {
                set_pop(None, cx);
                me.menu = Some(crate::board::ContextMenuTarget::SelectionToolbar(ev.position().x));
                cx.notify();
            })));
    }
    row = row.child(history(me, false, cx)).child(history(me, true, cx))
        .child(menu::main_menu(me, window, cx, Some((above, room))));
    row = row.child(
        tool_icon("board-touch-panel", 44., panel.is_some())
            .children(probe(me, "full-panel"))
            .child(icon(
                if above == panel.is_some() { "collapse-down" } else { "collapse-up" },
                style::ICON,
                tool_icon_color(panel.is_some()),
            ))
            .ex_tip(tr("完整面板", "Full panel"), None)
            .on_click(cx.listener(move |me, _, _, cx| {
                me.touch_panel = if panel.is_some() {
                    None
                } else {
                    Some(preferred)
                };
                me.close_context_menu(cx);
                set_pop(None, cx);
            })),
    );
    let mut dock = dock;
    // Clip sideways against the docked edge. The full-size buttons and their
    // selection fills keep their height and spacing throughout the transition.
    let commands = div().id("board-dock-row").flex_1().min_w_0()
        .h(px(44.)).flex().items_center()
        .when(progress < 1., |d| d.overflow_hidden().when(g.right_edge, |d| d.justify_end()))
        .when(progress == 1. && slots < reserved, |d| d.overflow_x_scroll()).child(row.flex_none());
    let row = div().flex().items_center().h(px(g.height() - 4. * progress)).child(handle).child(commands);
    let mut row = Some(row);
    if !above { dock = dock.children(row.take()); }
    if let Some(active) = panel {
        let mut tabs = div().flex().items_center();
        for (tab, id, label) in [
            (TouchPanel::Tools, "tools", tr("工具", "Tools")),
            (TouchPanel::Style, "style", tr("样式", "Style")),
        ] {
            if tab == TouchPanel::Style && !style_available {
                continue;
            }
            tabs = tabs.child(
                text_button(id, label, active == tab)
                    .children(probe(me, id))
                    .flex_1()
                    .on_click(cx.listener(move |me, _, _, cx| {
                        me.touch_panel = Some(tab);
                        set_pop(None, cx);
                    })),
            );
        }
        let content = match active {
            TouchPanel::Tools => tools_panel(me, cx).into_any_element(),
            TouchPanel::Style => {
                properties::render(me, window, cx).unwrap_or_else(|| div().into_any_element())
            }
        };
        let max_height = (bounds.height * 0.46)
            .min(px(316.))
            .min(px((room - 44.).max(1.)));
        dock = dock.child(tabs).child(
            div()
                .id(("board-touch-scroll", active as usize))
                .max_h(max_height)
                .overflow_y_scroll()
                .p(px(4.))
                .child(content),
        );
    }
    div().absolute().inset_0().child(dock.children(row))
}
