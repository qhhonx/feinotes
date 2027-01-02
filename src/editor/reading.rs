//! 阅读模式 and the 文档信息 row under the title.
//!
//! Reading mode: no handles, toolbars or header entries, no caret, and
//! nothing typed reaches the document, while selecting and copying still
//! work. Edits are refused at the key context ("EditorRO" binds only moving,
//! selecting, copying and Esc) and by skipping the input handler; anything a
//! click still manages to change is rolled back from a snapshot by
//! `reject_read_only_edit`, with a reminder toast.

use super::view::{Editor, EditorEvent};
use crate::store::InfoRow;
use crate::editor_ui::ToastKind;
use gpui::*;

fn read_only_hint() -> &'static str {
    crate::settings::tr("当前为阅读模式，请切换为编辑模式后重试", "Switch to editing mode to make changes.")
}

fn preview_hint() -> &'static str {
    crate::settings::tr("正在查看历史版本，返回当前版本后才能编辑", "Return to the current version to make changes.")
}


impl Editor {
    /// 版本历史: the document on screen is a snapshot, not the live one. The
    /// read-only rules are 阅读模式's; only the hint differs.
    pub fn set_preview(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.preview == on { return }
        self.datatables.database = None;
        self.preview = on;
        if on { self.discard_image_edit(cx); }
        cx.notify();
    }

    fn read_only_hint(&self) -> &'static str {
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        if self.web_shared_route.as_deref().is_some_and(|route| !crate::browser_sync::can_edit(route, &self.core.doc)) {
            return crate::settings::tr("你仅有查看权限", "You have view-only access.");
        }
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        if !self.preview && crate::browser_sync::cloud_cached() && crate::browser_sync::cloud_read_only() {
            return crate::settings::tr("iCloud 文档库为只读预览", "The iCloud library is read-only.");
        }
        if self.preview { preview_hint() } else { self.shared_read_only_hint.unwrap_or_else(read_only_hint) }
    }

    #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
    pub(crate) fn set_shared_access(&mut self, reading: bool, paused: bool, writable: bool, cx: &mut Context<Self>) {
        self.shared_read_only_hint = if paused {
            Some(crate::settings::tr("协作已暂停，请检查 iCloud 状态", "Collaboration is paused. Check iCloud status."))
        } else if !writable {
            Some(crate::settings::tr("你仅有查看权限", "You have view-only access."))
        } else { None };
        self.set_read_only(reading || self.shared_read_only_hint.is_some(), cx);
    }

    /// A change asked for while the page is read-only: 阅读模式 offers 编辑 (as the "E" key does); a
    /// 版本历史 snapshot has no editing to switch to, only 返回当前.
    pub(super) fn read_only_toast(&mut self, cx: &mut Context<Self>) {
        let t = if self.preview {
            crate::design::Toast::new(ToastKind::Info, crate::settings::tr("正在查看历史版本", "Viewing an earlier version"))
                .description(crate::settings::tr("返回当前版本后可以编辑", "Return to the current version to edit"))
        } else if self.read_only_hint() != read_only_hint() {
            crate::design::Toast::new(ToastKind::Info, self.read_only_hint())
        } else {
            let me = cx.entity().downgrade();
            crate::design::Toast::new(ToastKind::Info, crate::settings::tr("当前为阅读模式", "Reading mode is on"))
                .action(crate::settings::tr("开始编辑", "Edit"), move |_, cx| { let _ = me.update(cx, |_, cx| cx.emit(EditorEvent::Mode(false))); })
        };
        self.toast_with(t, cx);
    }

    pub fn set_read_only(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.personal_database && self.database_reading != on { self.datatables.database = None; cx.notify(); }
        self.database_reading = on;
        let on = on || self.personal_database || (self.table_file && !crate::DATATABLE);
        if self.read_only == on {
            return;
        }
        #[cfg(target_os = "ios")]
        {
            self.reset_touch_selection();
            self.mobile_block_picking = false;
        }
        #[cfg(any(target_os = "macos", all(target_family = "wasm", feature = "web-sync")))]
        if on { self.cancel_background_composition(cx); }
        self.read_only = on;
        #[cfg(target_os = "ios")]
        if self.board_file { self.sync_standalone_board_access(cx); }
        if on {
            if !(cfg!(target_os = "ios") && self.board_file) { self.discard_open_board(); }
            self.discard_image_edit(cx);
            if let Some(find) = &mut self.find { find.replace = false; }
        }
        // Vim's Insert ends here (its undo step closes); reading mode has no Vim.
        if on && self.vim.mode == fdl_core::editor::vim::VimMode::Insert { self.vim.enter_normal(&mut self.core); }
        self.ro_doc = on.then(|| self.core.doc.clone());
        self.core.break_coalescing();
        self.menu = None;
        self.slash = None;
        self.take_marked_text();
        self.hover = None;
        self.img.hover = None;
        self.gap_hover = None;
        self.tables.insert = None;
        self.hide_link_card(cx);
        if on {
            self.core.clear_block_sel();
            self.core.cell_sel = None;
        }
        cx.notify();
    }

    /// Called for every `Changed` the editor emits: in reading mode an edited
    /// document goes back to the snapshot (folding and renaming are allowed,
    /// they are kept in the snapshot as they happen) and true is returned.
    pub fn reject_read_only_edit(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.read_only {
            return false;
        }
        let Some(doc) = self.ro_doc.clone() else { return false };
        if doc == self.core.doc {
            return false;
        }
        self.core.restore(doc);
        self.read_only_toast(cx);
        cx.notify();
        true
    }

    /// Folding in reading mode: let it through the snapshot.
    pub(super) fn keep_read_only_fold(&mut self) {
        if let Some(doc) = &mut self.ro_doc {
            *doc = self.core.doc.clone();
        }
    }

    /// The sidebar renamed the document: the title is not an edit here.
    pub(super) fn keep_read_only_title(&mut self) {
        if let Some(doc) = &mut self.ro_doc {
            doc.title = self.core.doc.title.clone();
        }
    }

    /// Keys nothing is bound to in reading mode: a plain E switches to
    /// editing (the 编辑模式 shortcut "E"), typing gets the reminder.
    pub(super) fn read_only_key(&mut self, ev: &KeyDownEvent, cx: &mut Context<Self>) {
        let k = &ev.keystroke;
        let m = k.modifiers;
        if m.platform || m.control || m.function {
            // ⌘ with an editing key (Ctrl off the Mac), the other of the two not held
            let other = if crate::shortcuts::mac() { m.control } else { m.platform };
            if crate::shortcuts::secondary(&m) && !other && matches!(k.key.as_str(), "v" | "x" | "z" | "b" | "i" | "u" | "k") {
                self.read_only_toast(cx);
            }
            return;
        }
        if k.key == "e" && !m.shift && !m.alt {
            cx.stop_propagation();
            #[cfg(all(target_family = "wasm", feature = "web-sync"))]
            if self.web_shared_route.is_some() || (crate::browser_sync::cloud_cached() && crate::browser_sync::cloud_read_only()) {
                self.toast_kind(ToastKind::Info, self.read_only_hint(), cx);
                return;
            }
            if let Some(hint) = self.shared_read_only_hint { self.toast_kind(ToastKind::Info, hint, cx); }
            else { cx.emit(EditorEvent::Mode(false)); }
            return;
        }
        let typing = k.key_char.as_ref().is_some_and(|c| !c.is_empty()) || matches!(k.key.as_str(), "enter" | "backspace" | "delete" | "tab");
        if typing {
            cx.stop_propagation();
            self.read_only_toast(cx);
        }
    }

    // ---- 文档信息 row

    fn set_info(&mut self, info: InfoRow, cx: &mut Context<Self>) {
        self.info = info;
        cx.emit(EditorEvent::Info(info));
        cx.notify();
    }

    pub(super) fn show_info(&mut self, cx: &mut Context<Self>) {
        let info = InfoRow { hidden: false, ..self.info };
        self.set_info(info, cx);
    }

}
