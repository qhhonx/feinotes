//! 画板的界面外壳, after Excalidraw's `LayerUI.tsx` @ 3a317b5: the main menu
//! (top left, `MainMenu`), the tool bar (top center, `Toolbar.tsx`; no
//! `HintViewer` line under it), the styles panel (left,
//! `SelectedShapeActions`), the footer (zoom, undo / redo, help), the context
//! menu and the help dialog. Upstream decides what each piece contains, when
//! it shows and in what order; the looks are the app's design system
//! (`crate::design`, docs/design/DESIGN_SYSTEM.md): every floating piece is a
//! `Toolbar` or a `Popover` (the popover's face and edge), tools and options
//! `Toggle`s, actions ghost or outline `Button`s, the icons Nucleo's
//! (`assets/icons/`), but for the style options' pictures of what they draw
//! (fill, stroke, sloppiness, arrowheads …), which stay upstream's
//! (`assets/icons/excalidraw/`). The canvas itself keeps upstream's look
//! (`style.rs`). Differs: no collaboration, library, sidebars, AI, socials,
//! stats, zen / view mode, compact or mobile layouts; the main menu adds 退出,
//! and the top left keeps room for the window's traffic lights. Everything here
//! only reads `BoardView` and dispatches `BoardAction`s / `set_tool`.

#[cfg_attr(any(target_os = "ios", all(target_family = "wasm", feature = "web-sync")), path = "native/color_picker.rs")]
pub(crate) mod color_picker;
pub mod colors;
mod context_menu;
pub(super) mod controls;
mod help;
#[cfg_attr(any(target_os = "ios", all(target_family = "wasm", feature = "web-sync")), path = "native/menu.rs")]
mod menu;
#[cfg_attr(any(target_os = "ios", all(target_family = "wasm", feature = "web-sync")), path = "native/properties.rs")]
mod properties;
#[cfg_attr(any(target_os = "ios", all(target_family = "wasm", feature = "web-sync")), path = "native/style.rs")]
pub mod style;
mod tip;
#[cfg_attr(any(target_os = "ios", all(target_family = "wasm", feature = "web-sync")), path = "native/toolbar.rs")]
mod toolbar;
mod touch;
pub(crate) use touch::{TouchDock, TouchPanel};
#[cfg(any(target_os = "ios", all(target_family = "wasm", feature = "web-sync")))]
#[path = "native/hints.rs"]
mod hints;

use super::BoardView;
use crate::design;
use gpui::prelude::FluentBuilder;
use gpui::*;
use std::cell::RefCell;
use std::collections::HashMap;

/// The chrome's open popup (upstream `appState.openPopup` / `openMenu`; one
/// at a time).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Pop { Stroke, Background, StartArrowhead, EndArrowhead, Font, ExtraTools, MainMenu, CanvasBackground, ClearCanvas }

thread_local! {
    /// Chrome-only state, per board view: which popup is open.
    static POP: RefCell<HashMap<EntityId, Pop>> = RefCell::default();
}

pub(crate) fn pop(cx: &Context<BoardView>) -> Option<Pop> { POP.with(|p| p.borrow().get(&cx.entity_id()).copied()) }

pub(crate) fn set_pop(p: Option<Pop>, cx: &mut Context<BoardView>) {
    let id = cx.entity_id();
    POP.with(|m| match p { Some(p) => { m.borrow_mut().insert(id, p); } None => { m.borrow_mut().remove(&id); } });
    color_picker::popup_changed(p, cx);
    properties::font_popup_changed(p == Some(Pop::Font), cx);
    cx.notify();
}

/// The chrome as its own view, so GPUI keeps its layout and paint from the
/// last frame (`AnyView::cached`) while only the drawing changes: on a
/// pointer move that hovers or drags the selection (`BoardView::chrome_quiet`)
/// with the app state and the selected elements as they were (moves aside:
/// `BoardView::scope_unchanged`), it isn't told to redraw; every other
/// change to the board redraws it.
pub(crate) struct ChromeView {
    board: WeakEntity<BoardView>,
    /// The selection scope and app state it last redrew for.
    seen: Option<(super::ScopeStamp, super::app_state::AppState)>,
    _watch: Subscription,
}

impl ChromeView {
    pub(crate) fn new(board: &Entity<BoardView>, cx: &mut Context<Self>) -> Self {
        let watch = cx.observe(board, |me, board, cx| {
            let b = board.read(cx);
            let quiet = b.chrome_quiet.replace(false);
            let same = me.seen.as_ref().is_some_and(|(s, a)| *a == b.app && b.scope_unchanged(s));
            if quiet && same { return; }
            if !same { me.seen = Some((b.scope_stamp(), b.app.clone())); }
            cx.notify();
        });
        ChromeView { board: board.downgrade(), seen: None, _watch: watch }
    }
}

impl Render for ChromeView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(board) = self.board.upgrade() else { return div().into_any_element() };
        board.update(cx, |me, cx| render(me, window, cx).into_any_element())
    }
}

#[cfg(not(any(target_os = "ios", all(target_family = "wasm", feature = "web-sync"))))]
pub fn render(me: &BoardView, window: &mut Window, cx: &mut Context<BoardView>) -> impl IntoElement {
    let panel = properties::render(me, window, cx);
    if panel.is_none() && matches!(pop(cx), Some(Pop::Stroke | Pop::Background | Pop::StartArrowhead | Pop::EndArrowhead | Pop::Font)) { set_pop(None, cx); }
    div().absolute().top_0().left_0().size_full().font_family(crate::theme::ui_family()).text_size(px(design::geo().text)).text_color(design::color::foreground())
        .child(menu::main_menu(me, window, cx))
        .child(toolbar::render(me, crate::theme::compact(f32::from(window.viewport_size().width)), cx))
        .when_some(panel, |d, p| d.child(p))
        .child(controls::footer(me, cx))
        .when_some(context_menu::render(me, window, cx), |d, m| d.child(m))
        .when(me.help_open(), |d| d.child(help::render(window, cx)))
        .when(pop(cx) == Some(Pop::ClearCanvas), |d| d.child(help::clear_canvas(window, cx)))
}

#[cfg(any(target_os = "ios", all(target_family = "wasm", feature = "web-sync")))]
pub fn render(me: &BoardView, window: &mut Window, cx: &mut Context<BoardView>) -> impl IntoElement {
    #[cfg(all(target_os = "ios", feature = "mobile-qa"))]
    me.qa_controls.borrow_mut().clear();
    let panel = if me.touch_layout { None } else { properties::render(me, window, cx) };
    if !me.touch_layout && panel.is_none() && matches!(pop(cx), Some(Pop::Stroke | Pop::Background | Pop::StartArrowhead | Pop::EndArrowhead | Pop::Font)) { set_pop(None, cx); }
    div().absolute().top_0().left_0().size_full().font_family(style::UI_FONT).text_color(style::text())
        .when(!me.touch_layout, |d| d.child(menu::main_menu(me, window, cx, None)))
        .when(me.touch_layout, |d| d.child(touch::render(me, window, cx)))
        .when(!me.touch_layout, |d| d.child(toolbar::render(me, window, cx)).child(controls::footer(me, cx)))
        .when_some(panel, |d, p| d.child(p))
        .when_some(context_menu::render(me, window, cx), |d, m| d.child(m))
        .when(me.help_open(), |d| d.child(help::render(window, cx)))
        .when(pop(cx) == Some(Pop::ClearCanvas), |d| d.child(help::clear_canvas(window, cx)))
}

// ---------------------------------------------------------------------------
// shared pieces
// ---------------------------------------------------------------------------

/// Presses on the chrome don't reach the canvas.
pub(crate) fn eat<E: InteractiveElement>(e: E) -> E {
    e.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
        .on_scroll(|_, _, cx| cx.stop_propagation())
}

/// A floating bar (the tool bar, the corners' buttons): `design::Toolbar`, the popover's face and
/// edge, 40 tall.
pub(crate) fn bar(id: impl Into<ElementId>) -> design::Toolbar { eat(design::Toolbar::new(id)) }

/// A floating panel (the styles, a picker): `design::Popover`'s face and edge.
pub(crate) fn panel(id: impl Into<ElementId>) -> design::Popover { eat(design::Popover::new(id)) }

/// An upstream picture of what a style option draws (`assets/icons/excalidraw/`).
pub(crate) fn picture(name: &str, size: f32, color: Hsla) -> Svg {
    svg().path(SharedString::from(format!("icons/excalidraw/{name}.svg"))).size(px(size)).flex_none().text_color(color)
}

/// A toolbar item's shortcut letter in its bottom right corner (upstream's
/// `.ToolIcon__keybinding`): 10pt `muted-foreground`.
pub(crate) fn keybinding(k: impl Into<SharedString>) -> Div {
    div().absolute().right(px(3.)).bottom(px(1.)).text_size(px(10.)).line_height(px(10.)).text_color(design::color::muted_foreground()).child(k.into())
}

/// A panel's section title (`text-xs`, `muted-foreground`), `label_gap` above its controls.
pub(crate) fn legend(t: &'static str) -> Div {
    let g = design::geo();
    div().mb(px(g.label_gap)).text_size(px(g.text_xs)).line_height(px(design::text::XS_LINE)).text_color(design::color::muted_foreground()).child(t)
}

/// Test builds expose the real laid-out controls to XCTest through the existing viewport probe.
fn probe(_me: &BoardView, _key: &'static str) -> Option<AnyElement> {
    #[cfg(all(target_os = "ios", feature = "mobile-qa"))]
    {
        let targets = _me.qa_controls.clone();
        Some(canvas(move |bounds, _, _| {
            let p = bounds.center();
            targets.borrow_mut().insert(_key.to_string(), [p.x.into(), p.y.into()]);
        }, |_, _, _, _| {}).absolute().inset_0().into_any_element())
    }
    #[cfg(not(all(target_os = "ios", feature = "mobile-qa")))]
    { None }
}

/// `Island`: island background, `--shadow-island`, radius 8, padding
/// `padding × --space-factor`.
#[cfg(any(target_os = "ios", all(target_family = "wasm", feature = "web-sync")))]
pub(crate) fn island(id: impl Into<ElementId>, padding: f32) -> Stateful<Div> {
    eat(div().id(id).occlude().bg(style::island_bg()).shadow(style::shadow_island()).rounded(px(style::RADIUS_LG)).p(px(padding * style::SPACE)))
}

/// An upstream icon (`assets/icons/excalidraw/`).
#[cfg(any(target_os = "ios", all(target_family = "wasm", feature = "web-sync")))]
pub(crate) fn icon(name: &str, size: f32, color: Hsla) -> Svg {
    svg().path(SharedString::from(format!("icons/excalidraw/{name}.svg"))).size(px(size)).flex_none().text_color(color)
}

/// `.ToolIcon` in the tool bar (`.App-toolbar-container .ToolIcon__icon`):
/// `--lg-button-size`, radius 8; hover `--button-hover-bg`; pressed adds the
/// `--button-active-border` ring; checked `--color-surface-primary-container`
/// with the icon in `--color-on-primary-container`.
#[cfg(any(target_os = "ios", all(target_family = "wasm", feature = "web-sync")))]
pub(crate) fn tool_icon(id: impl Into<ElementId>, size: f32, checked: bool) -> Stateful<Div> {
    div().id(id).flex_none().relative().size(px(size)).flex().items_center().justify_center().rounded(px(style::RADIUS_LG)).cursor_pointer()
        .when(checked, |d| d.bg(style::surface_primary_container()))
        .when(!checked, |d| d.hover(|s| s.bg(style::button_hover_bg())))
        .active(|s| s.bg(style::button_hover_bg()).border_1().border_color(style::button_active_border()))
}

#[cfg(any(target_os = "ios", all(target_family = "wasm", feature = "web-sync")))]
pub(crate) fn tool_icon_color(checked: bool) -> Hsla { if checked { style::on_primary_container() } else { style::text() } }

/// `.ToolIcon__keybinding`: bottom 2, right 3, 10px, `--keybinding-color`.
#[cfg(any(target_os = "ios", all(target_family = "wasm", feature = "web-sync")))]
pub(crate) fn native_keybinding(k: impl Into<SharedString>, checked: bool) -> Div {
    div().absolute().right(px(3.)).bottom(px(2.)).text_size(px(10.)).line_height(px(10.))
        .text_color(if checked { style::on_primary_container() } else { style::keybinding() }).child(k.into())
}

/// `outlineButtonIconStyles` in the styles panel (`.buttonList label`):
/// 32px, radius 8, `--button-bg` (transparent border); hover
/// `--button-hover-bg`; pressed `--color-primary-darkest` border; checked
/// `--color-surface-primary-container` with `--color-on-primary-container`.
#[cfg(any(target_os = "ios", all(target_family = "wasm", feature = "web-sync")))]
pub(crate) fn outline_button(id: impl Into<ElementId>, checked: bool) -> Stateful<Div> {
    div().id(id).flex_none().size(px(style::DEFAULT_BUTTON)).flex().items_center().justify_center().rounded(px(style::RADIUS_LG)).border_1().cursor_pointer()
        .when(checked, |d| d.bg(style::surface_primary_container()).border_color(style::surface_primary_container()))
        .when(!checked, |d| d.bg(style::panel_button_bg()).border_color(transparent_black()).hover(|s| s.bg(style::panel_button_hover_bg())))
        .active(|s| s.border_color(style::primary_darkest()))
}

/// `filledButtonOnCanvas` + `outlineButtonStyles` (`.help-icon`,
/// `.main-menu-trigger`): `--lg-button-size`, `--color-surface-low` with a 1px
/// `--color-surface-lowest` ring; hover `--button-hover-bg`; pressed
/// `--color-brand-active` ring.
#[cfg(any(target_os = "ios", all(target_family = "wasm", feature = "web-sync")))]
pub(crate) fn filled_button(id: impl Into<ElementId>, open: bool) -> Stateful<Div> {
    eat(div().id(id).occlude().flex_none().h(px(style::LG_BUTTON)).min_w(px(style::LG_BUTTON)).flex().items_center().justify_center().gap(px(8.))
        .rounded(px(style::RADIUS_LG)).cursor_pointer().shadow(style::ring(style::surface_lowest()))
        .bg(if open { style::button_hover_bg() } else { style::surface_low() })
        .hover(|s| s.bg(style::button_hover_bg()))
        .active(|s| s.shadow(style::ring(style::brand_active()))))
}

/// The key names upstream's `getShortcutKey` writes ("Cmd+Shift+Z").
pub(crate) fn shortcut(s: &str) -> String {
    use crate::settings::tr;
    let mac = cfg!(target_os = "macos");
    s.split('+').map(|k| match k {
        "CtrlOrCmd" => if mac { "Cmd" } else { "Ctrl" },
        "Alt" => if mac { "Option" } else { "Alt" },
        "Enter" => tr("回车键", "Enter"),
        "Space" => tr("空格", "Space"),
        k => k,
    }).collect::<Vec<_>>().join("+")
}
