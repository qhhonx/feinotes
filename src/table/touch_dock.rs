//! Single movable command row. Expanded editors keep their own space above the keyboard.
use super::*;
use crate::ui::TipExt;
use web_time::Instant;

const GAP: f32 = 6.;
const HANDLE: f32 = 44.;

#[derive(Clone, Copy)]
struct Drag { start: Point<Pixels>, origin: Point<Pixels>, delta: Point<Pixels>, moved: bool }

#[derive(Clone, Copy)]
struct Frame { left: f32, top: f32, width: f32 }

#[derive(Default)]
pub(super) struct Dock {
    area: Rc<Cell<Size<Pixels>>>,
    drag: Option<Drag>,
    settle: Option<(Frame, Instant)>,
}

impl Dock {
    pub(super) fn reserves_space(&self) -> bool {
        let p = crate::settings::prefs();
        !p.table_dock_folded && p.table_dock_center.is_none_or(|xy| xy[1] > 0.94)
    }
}

fn frame(v: &TableView, size: Size<Pixels>) -> Frame {
    let p = crate::settings::prefs();
    let w = f32::from(size.width);
    let h = f32::from(size.height);
    let height = v.touch_height(48.);
    let width = if p.table_dock_folded { HANDLE } else { (w - GAP * 2.).min(560. * v.touch_scale()) }.clamp(1., w.max(1.));
    let [x,y] = p.table_dock_center.unwrap_or([0.5, 1.]);
    let center = v.dock.drag.map_or(point(px(x*w), px(y*h)), |d| d.origin + d.delta);
    let clamp = |value: f32, end: f32| value.clamp(GAP.min(end.max(0.)), end.max(0.));
    Frame { left: clamp(f32::from(center.x) - width/2., w-width-GAP), top: clamp(f32::from(center.y)-height/2., h-height-GAP), width }
}

fn animate(v: &TableView, end: Frame) -> Frame {
    let Some((start,time)) = v.dock.settle else { return end };
    let t = time.elapsed().as_secs_f32();
    if t > 0.32 { return end; }
    let decay = (1. + 24.*t) * (-24.*t).exp();
    let step = |a: f32, b: f32| b + (a-b)*decay;
    Frame { left: step(start.left,end.left), top: step(start.top,end.top), width: step(start.width,end.width) }
}

fn gesture(v: &mut TableView, pos: Point<Pixels>, phase: TouchPhase, cx: &mut Context<TableView>) {
    let size = v.dock.area.get();
    if size.width <= px(0.) || size.height <= px(0.) { return; }
    if phase == TouchPhase::Started {
        let f = animate(v, frame(v,size));
        v.dock.settle = None;
        v.dock.drag = Some(Drag { start: pos, origin: point(px(f.left + f.width/2.), px(f.top + v.touch_height(48.)/2.)), delta: Point::default(), moved: false });
        return;
    }
    let Some(mut drag) = v.dock.drag else { return };
    drag.delta = pos - drag.start;
    drag.moved |= drag.delta.magnitude() >= 6.;
    v.dock.drag = Some(drag);
    if phase != TouchPhase::Moved {
        let from = frame(v,size);
        v.dock.drag = None;
        if phase == TouchPhase::Ended {
            let mut prefs = crate::settings::prefs();
            let center = drag.origin + drag.delta;
            if drag.moved {
                let x = center.x / size.width;
                let left = drag.delta.x < px(-16.) && center.x - px(from.width/2.) <= px(18.);
                let right = drag.delta.x > px(16.) && center.x + px(from.width/2.) >= size.width - px(18.);
                prefs.table_dock_folded |= left || right;
                let x = if prefs.table_dock_folded { if x < 0.5 { 0. } else { 1. } } else { x.clamp(0.,1.) };
                prefs.table_dock_center = Some([x,(center.y / size.height).clamp(0.,1.)]);
            } else if prefs.table_dock_folded {
                prefs.table_dock_folded = false;
            } else {
                prefs.table_dock_center = None;
            }
            if let Err(err) = crate::settings::save(&prefs) { log::warn!("Saving table toolbar position: {err}"); }
        }
        if !cx.reduce_motion() { v.dock.settle = Some((from,Instant::now())); }
    }
    cx.notify();
}

pub(super) fn render(v: &TableView, commands: AnyElement, window: &mut Window, cx: &Context<TableView>) -> Div {
    let area = v.dock.area.clone();
    let size = area.get();
    let size = if size.width > px(0.) { size } else { window.viewport_size() };
    let f = animate(v,frame(v,size));
    if v.dock.settle.is_some_and(|(_, start)| start.elapsed().as_secs_f32() < 0.32) { window.request_animation_frame(); }
    let observer = cx.weak_entity();
    let measure = canvas(move |b, window, _| {
        if area.replace(b.size) != b.size { window.refresh(); }
    }, |_, _, _, _| {}).absolute().inset_0();
    let events = canvas(|b,window,_| window.insert_hitbox(b,HitboxBehavior::Normal), move |bounds, hit, window,_| {
        // The workspace resets native gesture regions at the start of paint, after every prepaint.
        #[cfg(target_os = "ios")]
        crate::editor::touch_native::record_database_dock_grip(bounds, window);
        #[cfg(not(target_os = "ios"))]
        let _ = bounds;
        let touch = observer.clone();
        window.on_mouse_event(move |ev: &TouchDragEvent, phase, w,cx| {
            if !phase.bubble() { return; }
            let _ = touch.update(cx, |v,cx| {
                if ev.phase == TouchPhase::Started {
                    if !hit.is_hovered(w) { return; }
                    w.prevent_default();
                } else if v.dock.drag.is_none() { return; }
                gesture(v,ev.position,ev.phase,cx);
                cx.stop_propagation();
            });
        });
        let mouse = observer.clone();
        window.on_mouse_event(move |ev: &MouseMoveEvent, phase,_,cx| {
            if phase.bubble() && ev.pressed_button == Some(MouseButton::Left) {
                let _ = mouse.update(cx,|v,cx| if v.dock.drag.is_some() { gesture(v,ev.position,TouchPhase::Moved,cx); cx.stop_propagation(); });
            }
        });
        window.on_mouse_event(move |ev: &MouseUpEvent, phase,_,cx| {
            if phase.bubble() && ev.button == MouseButton::Left {
                let _ = observer.update(cx,|v,cx| if v.dock.drag.is_some() { gesture(v,ev.position,TouchPhase::Ended,cx); cx.stop_propagation(); });
            }
        });
    }).absolute().inset_0();
    let grip = div().id("tb-dock-grip").relative().flex_none().w(px(HANDLE)).h_full().flex().items_center().justify_center()
        .aria_label(crate::settings::tr("拖动工具栏", "Move toolbar")).tip_above(crate::settings::tr("拖动工具栏", "Move toolbar"), None)
        .child(icon("grip-vertical", 18., Theme::icon())).child(v.anchor("tb-dock-grip"))
        .on_mouse_down(MouseButton::Left, cx.listener(|v,ev: &MouseDownEvent,w,cx| {
            w.prevent_default(); gesture(v,ev.position,TouchPhase::Started,cx); cx.stop_propagation();
        })).child(events);
    div().absolute().inset_0().child(measure).child(div().absolute().left(px(f.left)).top(px(f.top)).w(px(f.width)).h(px(v.touch_height(48.)))
        .occlude().bg(crate::design::color::popover()).rounded(px(crate::design::geo().menu_r)).shadow(crate::design::shadow::popover())
        .flex().items_center().child(grip).when(!crate::settings::prefs().table_dock_folded, |d| d.child(div().flex_1().min_w_0().overflow_hidden().child(commands))))
}
