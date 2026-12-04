//! Forward physical pointer and keyboard input to the board's existing GPUI listeners.
use gpui::*;
use std::ffi::{CStr, c_char};

fn with_board(
    allow_read_only: bool,
    f: impl FnOnce(&Entity<crate::board::BoardView>, &mut Window, &mut App) -> bool,
) -> bool {
    super::APPLICATION.with(|slot| {
        slot.borrow().as_ref().is_some_and(|app| {
            app.update(|cx| {
                let Some(handle) = cx
                    .windows()
                    .into_iter()
                    .find(|w| w.downcast::<crate::app::Workspace>().is_some())
                else {
                    return false;
                };
                handle
                    .update(cx, |view, window, cx| {
                        let Ok(root) = view.downcast::<crate::app::Workspace>() else {
                            return false;
                        };
                        let Some(board) = root
                            .read(cx)
                            .editor
                            .as_ref()
                            .and_then(|ed| ed.read(cx).board_view())
                        else {
                            return false;
                        };
                        if !allow_read_only && board.read(cx).view_only {
                            return false;
                        }
                        f(&board, window, cx)
                    })
                    .unwrap_or(false)
            })
        })
    })
}

fn modifiers(flags: u32) -> Modifiers {
    Modifiers {
        shift: flags & (1 << 17) != 0,
        control: flags & (1 << 18) != 0,
        alt: flags & (1 << 19) != 0,
        platform: flags & (1 << 20) != 0,
        ..Default::default()
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn fei_ios_board_pointer(
    phase: u8,
    button: u8,
    x: f32,
    y: f32,
    clicks: u32,
    flags: u32,
) -> bool {
    with_board(false, |_, window, cx| {
        let position = point(px(x), px(y));
        let modifiers = modifiers(flags);
        let click_count = clicks.max(1) as usize;
        let button = match button {
            1 => Some(MouseButton::Left),
            2 => Some(MouseButton::Right),
            4 => Some(MouseButton::Middle),
            _ => None,
        };
        let input = match (phase, button) {
            (0, Some(button)) => PlatformInput::MouseDown(MouseDownEvent {
                position,
                modifiers,
                button,
                click_count,
                first_mouse: false,
            }),
            (1, pressed_button) => PlatformInput::MouseMove(MouseMoveEvent {
                position,
                modifiers,
                pressed_button,
            }),
            (2, Some(button)) => PlatformInput::MouseUp(MouseUpEvent {
                position,
                modifiers,
                button,
                click_count,
            }),
            _ => return false,
        };
        window.dispatch_event(input, cx);
        true
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn fei_ios_board_key(
    key: *const c_char,
    flags: u32,
    down: bool,
    held: bool,
) -> bool {
    if key.is_null() {
        return false;
    }
    let Ok(key) = (unsafe { CStr::from_ptr(key) }).to_str() else {
        return false;
    };
    with_board(false, |board, window, cx| {
        // Leave IME, frame names, font search and canvas text to their own responders.
        if !board.read(cx).focus_handle(cx).is_focused(window) {
            return false;
        }
        let modifiers = modifiers(flags);
        if key.is_empty() || window.modifiers() != modifiers {
            window.dispatch_event(
                PlatformInput::ModifiersChanged(ModifiersChangedEvent {
                    modifiers,
                    ..Default::default()
                }),
                cx,
            );
        }
        if key.is_empty() {
            return false;
        }
        let keystroke = Keystroke {
            key: key.into(),
            key_char: None,
            modifiers,
        };
        let event = if down {
            PlatformInput::KeyDown(KeyDownEvent {
                keystroke,
                is_held: held,
                prefer_character_input: false,
            })
        } else {
            PlatformInput::KeyUp(KeyUpEvent { keystroke })
        };
        let result = window.dispatch_event(event, cx);
        !result.propagate || result.default_prevented || key == "space"
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn fei_ios_board_two_fingers(phase: u8, x: f32, y: f32, next_x: f32, next_y: f32, scale: f32) -> bool {
    with_board(true, |board, window, cx| board.update(cx, |board, cx| {
        match phase {
            0 => return board.begin_two_finger_navigation(window, cx),
            1 => board.update_two_finger_navigation([x.into(), y.into()], [next_x.into(), next_y.into()], scale.into(), cx),
            2 => board.end_two_finger_navigation(),
            _ => return false,
        }
        true
    }))
}
