//! The footer, after Excalidraw `footer/Footer.tsx`, `Actions.tsx`
//! (`ZoomActions`, `UndoRedoActions`) and `HelpButton.tsx` @ 3a317b5: bottom
//! left, 16 in, the zoom bar (zoom out, the zoom level, zoom in) and the
//! undo / redo bar 8 to its right; bottom right the help button. Looks: each a
//! `design::Toolbar` of ghost sm `Button`s (Nucleo's icons; the level 56 wide),
//! those that can't act now disabled, help `selected` while its dialog is
//! open. Differs: no minimap toggle or zen-mode exit.

use super::*;
use super::tip::ExTip;
use crate::board::action::BoardAction;
use crate::design::{Button, ButtonSize};
use crate::settings::tr;

pub(crate) fn footer(me: &BoardView, cx: &mut Context<BoardView>) -> impl IntoElement {
    let width = me.canvas().width as f32;
    let gap = 4.;
    let button = 36.;
    let stacked = cfg!(target_family = "wasm") && width < 5. * button + 60. + 2. * style::PADDING + 9.6;
    let tight = stacked && width < 4. * gap + 2. * button + 32.;
    let inset = if tight { gap } else if stacked { 2. * gap } else { style::PADDING };
    let controls_width = width - 2. * inset;
    let button_width = if tight { (controls_width / 2.).clamp(24., button) } else { button };
    let zoom_width = if tight { controls_width.clamp(32., 60.) } else if stacked {
        (controls_width - 2. * button).clamp(32., 60.)
    } else { 60. };
    let pct = format!("{}%", (me.viewport().zoom * 100.).round() as i64);
    let run = |a: BoardAction| cx.listener(move |me: &mut BoardView, _: &ClickEvent, window, cx| me.run(a.clone(), window, cx));
    let btn = |id: &'static str| Button::ghost(id).sized(ButtonSize::Sm);
    let out = btn("board-zoom-out").icon("minus").w(px(button_width))
        .ex_tip_up(tr("缩小", "Zoom out"), Some(&shortcut("CtrlOrCmd+-"))).on_click(run(BoardAction::ZoomOut));
    let reset = btn("board-zoom-reset").label(pct).w(px(zoom_width))
        .ex_tip_up(tr("重置缩放", "Reset zoom"), None).on_click(run(BoardAction::ResetZoom));
    let zoom_in = btn("board-zoom-in").icon("plus").w(px(button_width))
        .ex_tip_up(tr("放大", "Zoom in"), Some(&shortcut("CtrlOrCmd++"))).on_click(run(BoardAction::ZoomIn));
    let (u, r) = (me.can_undo(), me.can_redo());
    let undo = bar("board-history")
        .child(btn("board-undo").icon("arrow-undo").disabled(!u).when(u, |d| d.ex_tip_up(tr("撤销", "Undo"), Some(&shortcut("CtrlOrCmd+Z"))).on_click(run(BoardAction::Undo))))
        .child(btn("board-redo").icon("arrow-redo").disabled(!r).when(r, |d| d.ex_tip_up(tr("重做", "Redo"), Some(&shortcut("CtrlOrCmd+Shift+Z"))).on_click(run(BoardAction::Redo))));
    let open = me.help_open();
    let help = bar("board-help-bar").child(btn("board-help").icon("circle-question").has_popup().selected(open)
        // no tooltip over the open dialog
        .when(!open, |d| d.ex_tip_up(tr("帮助", "Help"), Some("?")))
        .on_click(cx.listener(|me, _, _, cx| { let open = !me.help_open(); me.set_help_open(open, cx) })));

    let inset = px(inset);
    let footer = div().absolute().left(inset).right(inset).bottom(inset).flex().gap(px(gap));
    if tight {
        return footer.flex_col().items_start()
            .child(bar("board-zoom-level").child(reset))
            .child(bar("board-zoom").child(out).child(zoom_in))
            .when(!me.view_only, |footer| footer.child(undo).child(help));
    }
    let zoom = bar("board-zoom").child(out).child(reset).child(zoom_in);
    if stacked {
        return footer.flex_col().items_start().child(zoom)
            .when(!me.view_only, |footer| footer.child(div().w_full().flex().justify_between().gap(px(gap)).child(undo).child(help)));
    }
    footer.items_center().child(zoom)
        .when(!me.view_only, |footer| footer.child(undo).child(div().flex_1()).child(help))
}
