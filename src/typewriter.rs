//! Desktop and Web writing modes, adapted from Quiet's typewriter and paragraph focus.
use crate::app::{View, Workspace};
use gpui::*;

actions!(workspace, [ToggleTypewriter, ToggleParagraphFocus]);

pub(crate) const SUPPORTED: bool = cfg!(any(target_os = "macos", target_family = "wasm"));

pub(crate) fn bind_keys(cx: &mut App) {
    // Browser shortcuts overlap with tab recovery and fullscreen. Use the document menu on Web.
    if cfg!(target_os = "macos") {
        cx.bind_keys([KeyBinding::new("cmd-shift-t", ToggleTypewriter, None),
            KeyBinding::new("cmd-shift-f", ToggleParagraphFocus, None)]);
    }
}

impl Workspace {
    pub(crate) fn writing_modes_available(&self, cx: &App) -> bool {
        SUPPORTED && self.view == View::Doc && self.preview.is_none()
            && self.editor.as_ref().is_some_and(|ed| {
                let ed = ed.read(cx);
                !ed.read_only && !ed.board_open() && !ed.table_open()
            })
    }

    pub(crate) fn toggle_typewriter(&mut self, cx: &mut Context<Self>) {
        if !self.writing_modes_available(cx) { return }
        let on = !crate::settings::typewriter();
        self.set_pref(|p| p.typewriter = on, cx);
        if on && crate::settings::typewriter() && let Some(ed) = &self.editor {
            ed.update(cx, |ed, cx| {
                ed.reveal_caret_viewport();
                cx.notify();
            });
        }
    }

    pub(crate) fn toggle_paragraph_focus(&mut self, cx: &mut Context<Self>) {
        if self.writing_modes_available(cx) {
            self.set_pref(|p| p.paragraph_focus = !p.paragraph_focus, cx);
        }
    }
}
