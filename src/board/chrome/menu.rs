//! The main menu and the dropdown pieces, after Excalidraw
//! `main-menu/MainMenu.tsx`, `main-menu/DefaultItems.tsx` and
//! `dropdownMenu/*` @ 3a317b5: the hamburger (`.main-menu-trigger`) opens a
//! menu in the app's look (`design::Popover`, `MenuItem`: icon, text,
//! shortcut). The default items we support: 帮助 and 重置画布
//! (with its confirm dialog) and the canvas background (`ChangeCanvasBackground`).
//! Web downloads the whole canvas as SVG or Excalidraw. The app header
//! above the board has the way back and the document menu.

use super::*;
use crate::board::action::BoardAction;
use crate::settings::tr;
use crate::design::{self, MenuItem, MenuSeparator, Popover};

/// `DropdownMenuContent`: the app's menu (`design::Popover`).
pub(crate) fn dropdown(id: impl Into<ElementId>) -> Popover {
    eat(Popover::new(id).menu().max_w(px(320.)))
}

/// `DropdownMenuItem`: a menu row with the upstream icon and the shortcut at
/// the end; the current choice selected.
pub(crate) fn dropdown_item(id: impl Into<ElementId>, icon_name: Option<&str>, label: impl Into<SharedString>, shortcut: Option<String>, selected: bool) -> MenuItem {
    MenuItem::new(id).selected(selected)
        .when_some(icon_name, |d, n| d.leading(icon(n, 16., if selected { design::color::foreground() } else { design::color::muted_foreground() })))
        .label(label)
        .when_some(shortcut, |d, k| d.shortcut(k))
}

/// `DropdownMenuSeparator`.
pub(crate) fn dropdown_separator() -> MenuSeparator { MenuSeparator::new() }

/// Top left (`.excalidraw-ui-top-left`): the hamburger and its menu.
pub(crate) fn main_menu(me: &BoardView, window: &mut Window, cx: &mut Context<BoardView>, dock: Option<(bool, f32)>) -> impl IntoElement {
    let open = matches!(pop(cx), Some(Pop::MainMenu | Pop::CanvasBackground));
    let trigger = if dock.is_some() { tool_icon("board-main-menu", 44., open) } else { filled_button("board-main-menu", open).w(px(style::LG_BUTTON)) };
    let trigger = trigger.relative().children(probe(me, "menu"))
        .child(icon("hamburger", style::ICON, if dock.is_some() { tool_icon_color(open) } else { style::text() }))
        .on_click(cx.listener(move |me, _, _, cx| {
            // The outside press can clear the popup before this click arrives.
            me.close_context_menu(cx);
            me.touch_panel = None;
            set_pop(if open { None } else { Some(Pop::MainMenu) }, cx);
        }));
    // the board sits in the note pane, under the app's header (which names it)
    let mut col = div().when(dock.is_some(), |d| d.relative().flex_none().size(px(44.)))
        .when(dock.is_none(), |d| d.absolute().top(px(style::TOP_PADDING)).left(px(style::PADDING))).child(trigger);
    if open {
        let run = |a: BoardAction| cx.listener(move |me: &mut BoardView, _: &ClickEvent, window, cx| { set_pop(None, cx); me.run(a.clone(), window, cx) });
        let menu = dropdown("board-main-menu-list").min_w(px(232.)).max_w(px(320.))
            .on_mouse_down_out(cx.listener(|_, _, _, cx| if pop(cx) == Some(Pop::MainMenu) { set_pop(None, cx) }))
            .when(cfg!(target_os = "ios"), |d| {
                let desktop = !me.touch_layout;
                let mut menu = d.fit(dock.map(|(_, room)| room).unwrap_or_else(|| (f32::from(me.bounds.get().size.height) - 80.).max(80.))).child(div().px(px(8.)).text_size(px(12.)).child(tr("画板布局", "Board layout")));
                for (id, label, choice) in [("board-layout-touch", tr("触控布局", "Touch"), false), ("board-layout-desktop", tr("键鼠布局", "Keyboard and mouse"), true)] {
                    menu = menu.child(dropdown_item(id, None, label, None, desktop == choice).checked(desktop == choice).children(probe(me, id))
                        .on_click(cx.listener(move |me, _, _, cx| {
                            let mut prefs = crate::settings::prefs();
                            prefs.board_desktop_controls = choice;
                            if let Err(error) = crate::settings::save(&prefs) { log::warn!("Saving board controls: {error}"); }
                            me.touch_dock = TouchDock::default();
                            me.touch_layout = !choice;
                            me.touch_panel = None;
                            me.close_context_menu(cx);
                            set_pop(None, cx);
                        })));
                }
                menu.child(dropdown_separator())
            })
            .when(me.touch_layout, |d| {
                let mut d = d.child(touch::viewport_controls(me, cx))
                    .child(dropdown_item("board-fit-all", None, tr("适合画布", "Fit drawing"), None, false).on_click(run(BoardAction::ZoomToFit)));
                if !me.app.selected_element_ids.is_empty() {
                    d = d.child(dropdown_item("board-fit-selected", None, tr("适合选区", "Fit selection"), None, false).on_click(run(BoardAction::ZoomToSelection)));
                }
                context_menu::append_items(d.child(dropdown_separator()), me, false, cx).child(dropdown_separator())
            })
            .child(dropdown_item("board-mm-help", Some("help"), tr("帮助", "Help"), Some("?".into()), false).on_click(run(BoardAction::ShowHelp)))
            // (upstream shows it on an empty canvas too)
            .child(dropdown_item("board-mm-clear", Some("trash"), tr("重置画布", "Reset the canvas"), None, false)
                .on_click(cx.listener(|_, _, _, cx| set_pop(Some(Pop::ClearCanvas), cx))))
            // `ChangeCanvasBackground`: 12 below the separator, a 14px label
            // (4 below, 8 in) over the picker 10 in
            .child(dropdown_separator())
            .child(div().mt(px(12.)).flex().flex_col()
                .child(div().mb(px(4.)).ml(px(8.)).text_size(px(14.)).line_height(style::lh(14.)).text_color(style::on_surface()).child(tr("画布背景", "Canvas background")))
                .child(div().px(px(10.)).child(super::color_picker::color_picker(me.touch_layout, "board-canvas-bg", None, Pop::CanvasBackground, Some(me.app_state().view_background_color.clone()),
                    super::colors::CANVAS_BACKGROUND_PICKS, BoardAction::ViewBackgroundColor, me.elements(), window, cx))));
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        let menu = {
            use super::super::download::Format;
            let save = |format: Format| cx.listener(move |me: &mut BoardView, _: &ClickEvent, window, cx| {
                set_pop(None, cx);
                me.download_board(format, window, cx);
            });
            menu.child(dropdown_separator())
                .child(dropdown_item("board-mm-svg", Some("download"), Format::Svg.label(), None, false).on_click(save(Format::Svg)))
                .child(dropdown_item("board-mm-excalidraw", Some("download"), Format::Excalidraw.label(), None, false).on_click(save(Format::Excalidraw)))
        };
        // below the trigger, left edges aligned (`sideOffset` 8)
        let above = dock.is_some_and(|(above, _)| above);
        let origin = div().absolute().left_0().when(above, |d| d.top(px(-8.)))
            .when(!above, |d| d.top(px(if dock.is_some() { 52. } else { style::LG_BUTTON + 8. })));
        col = col.child(origin.child(deferred(anchored().anchor(if above { Anchor::BottomLeft } else { Anchor::TopLeft })
            .snap_to_window_with_margin(px(8.)).child(menu)).with_priority(3)));
    }
    col
}
