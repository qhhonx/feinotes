//! Touch presentation of the document editor's current selection and commands.
mod document_options;
mod panel;
mod toolbar;
use super::{
    core::{Pos, Selection},
    menus::{self, SlashKind},
    overlays::at,
    view::Editor,
};
use crate::ui::TipExt;
use crate::{
    design::{Button, color},
    input::TextField,
    model::{BlockId, BlockKind, InlineKind},
    settings::tr,
};
use gpui::{prelude::FluentBuilder, *};
use serde_json::{Value, json};
use std::{cell::Cell, rc::Rc};

#[derive(Clone, Copy)]
struct CropGesture {
    start: Point<Pixels>,
    original: [f32; 4],
    horizontal: i8,
    vertical: i8,
}

#[derive(Default)]
pub(super) struct Controls {
    #[cfg(feature = "mobile-qa")]
    pub(super) hits: std::rc::Rc<std::cell::RefCell<std::collections::BTreeMap<String, [f32; 4]>>>,
    request: Option<Value>,
    route: String,
    page: String,
    field: Option<(String, Entity<TextField>)>,
    folded: bool,
    engaged: bool,
    // Coordinates are relative to the visible editor so rotation and the IME can resize it.
    dock: Option<(f32, f32)>,
    inputs: std::collections::HashMap<String,(Entity<TextField>, Subscription)>,
    grip_drag: Option<(Point<Pixels>, Point<Pixels>, bool)>,
    settle: Option<(web_time::Instant, Point<Pixels>, Pixels)>,
    hide_keyboard: bool,
    crop_gesture: Option<CropGesture>,
    slider: Option<String>,
    grip_position: Option<Point<Pixels>>,
    occluded: Rc<Cell<Pixels>>,
    bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    last_bottom: Option<Pixels>,
    format_row: bool,
    insert_row: bool,
}

impl Controls {
    pub(super) fn editing_container_style(&self) -> bool {
        self.request.as_ref().is_some_and(|request| request["namespace"] == "layout")
    }

    pub(super) fn contains(&self, p: Point<Pixels>) -> bool {
        crate::ui::document_touch_layout() && self.bounds.get().is_some_and(|b| b.contains(&p))
    }
    pub(super) fn inset(&self) -> Pixels {
        self.occluded.get()
    }
    pub(super) fn begin_editing(&mut self) {
        self.engaged = true;
        self.reset();
    }
    pub(super) fn reset(&mut self) {
        self.hide_keyboard = false;
        self.inputs.clear();
        self.request = None;
        self.page.clear();
        self.route.clear();
        self.field = None;
        self.crop_gesture = None;
        self.slider = None;
        self.format_row = false;
        self.insert_row = false;
    }
}

fn str_at<'a>(v: &'a Value, name: &str) -> &'a str {
    v[name].as_str().unwrap_or_default()
}
fn array(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or(&[])
}

fn touch_icon(name: &str, size: f32) -> Svg {
    if matches!(name,"share"|"braces") {
        crate::ui::icon(name, size, color::foreground())
    } else {
        crate::editor_ui::icon(name, size, color::foreground())
    }
}

fn tool_icon(key: &str) -> Option<&'static str> {
    Some(match key {
        "left" | "align-left" => "align-left",
        "center" | "align-center" => "align-center",
        "right" | "align-right" => "align-right",
        "vertical-top" => "valign-top",
        "vertical-middle" => "valign-middle",
        "vertical-bottom" => "valign-bottom",
        "callout" => "callout",
        "code" => "code",
        "cut" => "scissors",
        "copy" => "copy",
        "paste-after" => "file-text",
        "delete" => "trash-2",
        "quick-image" => "image",
        "quick-table" => "table",

        "quick-link" => "link",
        "insert-all" => "ellipsis",
        "bold" => "bold",
        "italic" => "italic",
        "underline" => "underline",
        "strike" => "strikethrough",
        "link" | "edit-link" => "link",
        "random" => "shuffle",
        "reset" => "restore",
        "file" | "quick-file" => "paperclip",
        "photos" | "image" => "image",
        "table" | "select-table" => "table",
        "divider" => "divider",
        "board" => "board",
        "insert-table-row" | "row-before" | "row-after" => "header-row",
        "insert-table-column" | "column-before" | "column-after" => "header-col",
        "quick-code" => "code",
        "quick-task" => "list-todo",
        "merge" => "merge-cells", "split" => "split-cells",
        "header-row" => "header-row", "header-column" => "header-col",
        "select-cell" | "direct" | "whole" => "layout-grid",
        "edit-cell" => "square-pen",
        "distribute" | "equalize" => "distribute-cols",
        "open" => "eye", "permission" => "view-settings",
        "wrap" => "wrap-text", "folded" => "code-fold-down", "notify" => "alarm-clock",
        "types" => "type", "alignment" => "align-center", "add-below" => "plus",
        "comment-block" => "caption", "stroke" => "button",
        "column-first" | "column-last" => "header-col",
        "range-up" | "up" => "caret-up", "range-down" | "down" => "caret-down",
        "range-done" | "submit" | "commit-field" => "check",
        "range" => "batch",
        "container" => "callout",
        "inline-code" => "code",
        "insert" => "plus",
        "block" => "batch",
        "open-linked-page" => "export",
        "select-word" => "baseline",
        "undo" | "panel-undo" => "undo",
        "keyboard" | "resume" => "keyboard",
        "properties" | "more" => "ellipsis",
        "crop" => "crop",
        "code-language" => "braces",
        "copy-code" => "copy",
        "wrap-code" => "wrap-text",
        "fold-code" => "code-fold-down",
        "edit-board" => "maximize",
        "select-row" => "header-row",
        "select-column" => "header-col",
        "back" => "chevron-left",
        "done" => "check",
        "open-preview" => "eye",
        "export" | "export-file" => if cfg!(target_os="ios") {"share"} else {"download"},
        "grip" => "grip-vertical",
        "todo" => "list-todo",
        "ordered" => "list-ordered",
        "bullet" => "list",
        "quote" => "quote",
        "index" => "list",
        "search" => "search",
        "outdent" => "indent-decrease",
        "indent" => "indent-increase",
        "text-colors" | "ink" => "baseline",
        "text-highlights" | "background-palette" | "fill" | "colors" => "palette",
        "extend-right" | "column-right" => "chevron-right",
        "extend-down" | "row-down" => "chevron-down",
        "column-left" => "chevron-left", "row-up" => "caret-up",
        "width-narrow" => "minus", "width-wide" => "plus",
        "delete-row" | "delete-column" | "delete-table" => "trash-2",
        "select-previous" => "caret-up", "select-next" => "caret-down", "deselect" => "x", "collapse" => "batch",
        "reset-size" => "image-reset",
        "cell-text" => "type", "cell-paragraph" => "align-left",
        "close" => "x",
        "heading1" => "heading-1",
        "heading2" => "heading-2",
        "heading3" => "heading-3",
        _ => return None,
    })
}

impl Editor {
    pub(super) fn touch_edit_allowed(&self, _cx: &App) -> bool {
        #[cfg(all(any(target_os = "ios", target_os = "macos"), feature = "cloudkit-sync"))]
        if !crate::cloud_sync::shared::can_edit_in(&self.library_root, _cx) {
            return false;
        }
        !self.read_only
    }

    pub(crate) fn mobile_context_object(&self) -> Option<String> {
        if self.read_only || self.core.cell_sel.is_some() {
            return None;
        }
        let selection = self.core.sel;
        let block = match self.core.block_sel {
            Some(range) if range.head == range.anchor => range.head,
            Some(_) => return None,
            None => selection.head.block,
        };
        let block_key = |kind: &str| Some(format!("{kind}:{}:0", block.0));
        match self.core.kind_of(block)? {
            BlockKind::Code { .. } => block_key("code"),
            BlockKind::File(_) => block_key("file-preview"),
            BlockKind::Board(_) => block_key("board"),
            BlockKind::Countdown(_) => block_key("countdown"),
            _ if self.core.block_sel.is_none() && selection.anchor.block == block => {
                let text = self.core.text_of(block)?;
                let start = selection.head.offset.min(selection.anchor.offset);
                let end = selection.head.offset.max(selection.anchor.offset);
                let len = super::core::EQUATION.len();
                let at = if text.text.get(start..)?.starts_with(super::core::EQUATION)
                    && (start == end || end - start == len)
                {
                    start
                } else if start == end && text.text.get(..start)?.ends_with(super::core::EQUATION) {
                    start - len
                } else {
                    return None;
                };
                let inline = text
                    .spans()
                    .find(|(range, _)| range.contains(&at))?
                    .1
                    .inline
                    .as_ref()?;
                let kind = match inline.kind {
                    InlineKind::File(_) => "file-preview",
                    InlineKind::Equation(_) => "equation",
                    InlineKind::Button(_) => "button",
                    InlineKind::Reminder(_) => "reminder",
                    _ => return None,
                };
                Some(format!("{kind}:{}:{at}", block.0))
            }
            _ => None,
        }
    }

    pub(super) fn receive_touch_panel(&mut self, request: &Value, fallback: &str) -> bool {
        if !crate::ui::document_touch_layout() {
            return false;
        }
        let route = request["namespace"].as_str().unwrap_or(fallback);
        if self.touch_controls.route != route || self.touch_controls.request.is_none() {
            self.touch_controls.hide_keyboard = true;
            self.autoscroll = true;
            if self.reveal.is_none() {
                self.reveal = Some((super::render::Reveal::Caret, 0));
            }
            self.touch_controls.inputs.clear();
            self.touch_controls.page = request["initial"].as_str().unwrap_or("").to_string();
            self.touch_controls.field = None;
            #[cfg(target_os = "ios")]
            gpui_mobile::hide_keyboard();
        }
        self.touch_controls.route = route.to_string();
        self.touch_controls.request = Some(request.clone());
        true
    }

    fn touch_cell(&self) -> bool {
        self.core.cell_sel.is_some() || self.core.cell_of(self.core.sel.head.block).is_some()
    }

    fn touch_target(&self) -> BlockId {
        self.core
            .block_sel
            .map(|s| s.head)
            .unwrap_or(self.core.sel.head.block)
    }

    #[cfg(feature = "mobile-qa")]
    pub(super) fn touch_hit_probe(&self, key: String) -> AnyElement {
        let hits = self.touch_controls.hits.clone();
        canvas(move |bounds, window, _| {
            let b = bounds.intersect(&window.content_mask().bounds);
            if b.size.width > px(1.) && b.size.height > px(1.) {
                hits.borrow_mut().insert(key.clone(), [f32::from(b.left()), f32::from(b.top()),
                    f32::from(b.size.width), f32::from(b.size.height)]);
            }
        }, |_, _, _, _| {}).absolute().inset_0().into_any_element()
    }

    fn measured_control(&self, _key: String, button: impl IntoElement) -> AnyElement {
        #[cfg(feature = "mobile-qa")]
        { return div().relative().flex_none().child(button).child(self.touch_hit_probe(_key)).into_any_element(); }
        #[cfg(not(feature = "mobile-qa"))]
        button.into_any_element()
    }

    fn touch_format(&mut self, initial: &str, cx: &mut Context<Self>) {
        self.present_format_controls(Some(initial), cx);
    }

    fn touch_command(&mut self, key: &str, w: &mut Window, cx: &mut Context<Self>) {
        if key == "index" {
            self.present_object_list(cx);
            cx.notify();
            return;
        }
        if key == "search" {
            self.open_find(false, w, cx);
            return;
        }
        if !self.touch_edit_allowed(cx) || self.composing() {
            return;
        }
        match key {

            "format" => self.touch_controls.format_row = true,
            "back" => {
                self.touch_controls.format_row = false;
                self.touch_controls.insert_row = false;
            }
            "more" => self.touch_format("", cx),
            "insert" => self.touch_controls.insert_row = true,
            "slash-back" => self.slash = None,
            "insert-table-row" | "insert-table-column" => self.mobile_quick_insert(key,w,cx),
            "quick-task" | "quick-code" => {
                self.touch_controls.reset();
                self.mobile_quick_insert(if key == "quick-task" { "insert-checklist" } else { "insert-code" },w,cx);
            }
            "insert-all" => self.present_insert_controls(cx),
            "quick-image" | "quick-table" | "quick-file" | "quick-link" => {
                self.touch_controls.reset();
                self.run_slash(
                    match key {
                        "quick-image" => SlashKind::Image,
                        "quick-table" => SlashKind::Table,
                        "quick-file" => SlashKind::File,
                        _ => SlashKind::Link,
                    },
                    w,
                    cx,
                );
            }
            "select-word" => {
                let p = self.core.sel.head;
                if let Some(t) = self.core.text_of(p.block) {
                    let r = super::core::word_at(&t.text, p.offset);
                    self.set_caret(Pos::new(p.block, r.start), false);
                    self.core.sel.head = Pos::new(p.block, r.end);
                }
            }
            "undo" => self.on_undo(&super::keymap::Undo, w, cx),
            "keyboard" if Self::touch_keyboard_up(w) => {
                Self::hide_touch_keyboard(w);
            }
            "keyboard" => self.touch_resume(w, cx),
            "todo" => self.run_slash(SlashKind::Todo, w, cx),
            "link" => self.link_from_selection(w, cx),
            "bold" | "italic" | "underline" | "strike" | "text" | "heading1" | "heading2"
            | "heading3" => {
                self.apply_native_format(key, false, w, cx);
            }
            _ => self.touch_context_command(key, w, cx),
        }
        cx.notify();
    }

    fn touch_keyboard_up(w: &Window) -> bool {
        #[cfg(target_os = "ios")]
        {
            let _ = w;
            gpui_mobile::keyboard_height() > 1.
        }
        #[cfg(not(target_os = "ios"))]
        {
            w.viewport_size().height - w.fully_visible_bounds().bottom() > px(72.)
        }
    }

    fn hide_touch_keyboard(w: &Window) {
        #[cfg(target_os = "ios")]
        {
            let _ = w;
            gpui_mobile::hide_keyboard();
        }
        #[cfg(not(target_os = "ios"))]
        w.dismiss_virtual_keyboard();
    }

    fn touch_resume(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let format = self.touch_controls.route == "format" || self.touch_controls.format_row;
        self.touch_close(false, w, cx);
        self.touch_controls.format_row = format;
        self.touch_controls.engaged = true;
        let (_, end) = self.core.ordered();
        self.set_caret(end, false);
        crate::gpui_compat::focus(w, &self.focus, cx);
        #[cfg(target_os = "ios")]
        gpui_mobile::show_keyboard();
        w.request_virtual_keyboard();
    }

    fn touch_context_command(&mut self, key: &str, w: &mut Window, cx: &mut Context<Self>) {
        let id = self.touch_target();
        match key {
            "block" if self.mobile_block_picking || self.core.block_sel.is_some() => {
                self.present_block_controls(id, cx)
            }
            "block" => self.begin_mobile_block_picking(Some(id), cx),
            "callout-emoji" => {
                if let Some(key) = self.mobile_enclosing_container() {
                    self.mobile_object_shortcut(Some(&format!("callout-emoji|{key}")),w,cx);
                }
            }
            "container" | "callout-properties" => {
                if let Some(obj) = self.mobile_enclosing_container() {
                    self.open_context_object(Some(&obj), w, cx);
                }
            }
            "edit-link" | "open-linked-page" => self.mobile_quick_insert(key,w,cx),
            "range-up" | "range-down" => self.move_picked_mobile_blocks(key == "range-down", w, cx),
            "range-done" => self.finish_mobile_block_picking(cx),
            "select-row" | "select-column" => {
                self.present_table_controls(cx);
                if let Some(serial) = self.touch_serial() {
                    self.mobile_table_action(serial, key, w, cx);
                }
            }
            "properties"
                if self.mobile_block_picking
                    || self
                        .mobile_context_object()
                        .is_some_and(|k| k.starts_with("board:")) =>
            {
                self.present_block_controls(id, cx)
            }
            "properties" if self.touch_cell() => self.present_table_controls(cx),
            "crop" => {
                if let Some(id) = self.active_image(true) {
                    self.open_mobile_crop(id, w, cx);
                }
            }
            "properties" if self.active_image(true).is_some() => {
                self.open_native_image(self.active_image(true).unwrap(), w, cx)
            }
            "properties" => {
                if let Some(obj) = self.mobile_context_object() {
                    self.open_context_object(Some(&obj), w, cx);
                } else {
                    self.present_block_controls(id, cx);
                }
            }
            _ => {
                if let Some(obj) = self.mobile_context_object() {
                    if let Some(min) = key.strip_prefix("timer-").and_then(|s| s.parse().ok()) {
                        self.mobile_timer_preset(&obj, min, w, cx);
                    } else {
                        self.mobile_object_shortcut(Some(&format!("{key}|{obj}")), w, cx);
                    }
                }
            }
        }
    }
    pub(super) fn touch_serial(&self) -> Option<u64> {
        self.touch_controls.request.as_ref()?["serial"].as_u64()
    }

    pub(super) fn touch_close(&mut self, submit: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.find.is_some() {
            self.close_find(w, cx);
        }
        if submit && self.touch_controls.field.is_some() {
            self.touch_activate("commit-field", None, w, cx);
        }
        if let Some(serial) = self.touch_serial() {
            match self.touch_controls.route.as_str() {
                "object" => self.mobile_object_command(
                    serial,
                    if submit {
                        "object-submit"
                    } else {
                        "object-close"
                    },
                    None,
                    w,
                    cx,
                ),
                "link" => {
                    if submit {
                        self.submit_link(w, cx)
                    } else {
                        self.close_link_panel(w, cx)
                    }
                }
                "table" => self.close_table_controls(serial),
                "block" if !submit => self.cancel_mobile_block_controls(serial, cx),
                _ => {}
            }
        }
        if submit
            && (self.touch_controls.route == "object"
                && self.format_menu.is_some()
                && self
                    .touch_controls
                    .request
                    .as_ref()
                    .is_some_and(|v| v["error"].as_str().is_some())
                || self.touch_controls.route == "link"
                    && matches!(self.menu, Some(super::view::Menu::Link { .. })))
        {
            cx.notify();
            return;
        }
        self.slash = None;
        self.menu = None;
        self.format_menu = None;
        self.touch_controls.reset();
        cx.notify();
    }
    fn touch_activate(
        &mut self,
        key: &str,
        value: Option<&str>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(index) = key.strip_prefix("slash/").and_then(|s| s.parse::<usize>().ok()) {
            // Resolve the visible candidate while the IME still owns its marked query.
            if self.read_only || self.slash.is_none() || !self.slash_results().contains(&index) {
                return;
            }
            if self.composing() {
                let Some(range) = self.slash.as_ref().and_then(|s| self.slash_marked_range(s)) else { return };
                self.core.sel = Selection::caret(Pos::new(self.core.sel.head.block, range.end));
                self.take_marked_text();
            }
            self.run_slash(menus::SLASH_ITEMS[index].kind, w, cx);
            cx.notify();
            return;
        }
        if self.composing() { return; }
        if self.read_only
            && !matches!(key, "close" | "resume")
            && !matches!(key, "find/next" | "find/previous")
            && self.touch_controls.route != "objects"
        {
            return;
        }
        let route = self.touch_controls.route.clone();
        if let Some(minutes)=key.strip_prefix("preset/").and_then(|n|n.parse::<u8>().ok()).filter(|n|[5,15,30].contains(n)) {
            if route=="object" && self.touch_controls.request.as_ref().is_some_and(|r|r["kind"]=="countdown") {
                for (field,n) in [("days",0),("hours",0),("minutes",minutes),("seconds",0)] {
                    self.touch_panel_action(&route,field,Some(&n.to_string()),w,cx);
                }
                cx.notify();
            }
            return;
        }
        if key == "panel-undo" {
            self.on_undo(&super::keymap::Undo, w, cx);
            if route == "format" {
                let page = self.touch_controls.page.clone();
                self.touch_format(&page, cx);
            }
            return;
        }
        if key == "close" {
            self.touch_close(false, w, cx);
            return;
        }
        if key == "resume" {
            self.touch_resume(w, cx);
            return;
        }
        if key == "submit" {
            self.touch_close(true, w, cx);
            return;
        }
        if let Some(page) = key.strip_prefix("page/") {
            if page=="language" { self.lang_field.update(cx,|f,cx|f.set_text("",cx)); }
            self.touch_controls.page = page.into();
            self.touch_controls.field = None;
            cx.notify();
            return;
        }
        if let Some(field) = key.strip_prefix("input/") {
            if self.touch_controls.field.is_some() { self.touch_activate("commit-field",None,w,cx); }
            let value = value.unwrap_or("").to_owned();
            let input = cx.new(|cx| {
                let mut f = TextField::new(if field == "source" {"LaTeX"} else {""}, cx);
                f.multiline = field == "source";
                f.set_text(&value, cx);
                f
            });
            self.touch_controls.field = Some((field.into(), input.clone()));
            let handle = input.read(cx).focus_handle(cx);
            crate::gpui_compat::focus(w, &handle, cx);
            #[cfg(target_os = "ios")]
            gpui_mobile::show_keyboard();
            w.request_virtual_keyboard();
            cx.notify();
            return;
        }
        if key == "commit-field" {
            if let Some((field, input)) = self.touch_controls.field.take() {
                let text = input.read(cx).text.clone();
                self.touch_activate(&field, Some(&text), w, cx);
            }
            return;
        }
        if self.touch_option_action(key, value, w, cx) {
            return;
        }
        if route == "format" {
            if key == "link" {
                self.touch_controls.reset();
                self.link_from_selection(w, cx);
            } else if self.apply_native_format(key, false, w, cx) {
                let page = self.touch_controls.page.clone();
                self.touch_format(&page, cx);
                if key.starts_with("text-color:") || key.starts_with("highlight:") { self.touch_controls.page.clear(); }
            }
        } else {
            self.touch_panel_action(&route, key, value, w, cx);
        }
        cx.notify();
    }

    fn touch_panel_action(
        &mut self,
        route: &str,
        key: &str,
        value: Option<&str>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(serial) = self.touch_serial() else {
            return;
        };
        match route {
            "table" => self.mobile_table_action(serial, key, w, cx),
            "block" | "layout" => self.mobile_block_action(serial, key, w, cx),
            "object" => {
                if key=="language" && value.is_some() { self.touch_controls.page.clear(); }
                let payload = json!({"key":key,"value":value.unwrap_or("")}).to_string();
                self.mobile_object_command(
                    serial,
                    if value.is_some() {
                        "object-edit"
                    } else {
                        "object-action"
                    },
                    Some(&payload),
                    w,
                    cx,
                );
            }
            "link" => match key {
                "url" => self
                    .link_field
                    .update(cx, |f, cx| f.set_text(value.unwrap_or(""), cx)),
                "text" => self
                    .link_text_field
                    .update(cx, |f, cx| f.set_text(value.unwrap_or(""), cx)),
                "remove" => {
                    self.mobile_link_command(serial, "link-remove", None, w, cx);
                    self.touch_controls.reset();
                }
                _ => {}
            },
            "insert" => {
                self.touch_controls.reset();
                self.mobile_insert_action(serial, key, w, cx);
            }
            "attachments" => self.mobile_attachment_action(serial, key, cx),
            "objects" if key == "index-scope" => {
                if let Some(r) = self.touch_controls.request.as_mut() {
                    r["index_attachments"] = json!(value == Some("files"));
                }
            }
            "objects" => self.mobile_object_open(serial, key, w, cx),
            _ => {}
        }
        if matches!(
            route,
            "object" | "block" | "layout" | "objects" | "attachments"
        ) && self.format_menu.is_none()
        {
            self.touch_controls.reset();
        }
    }

    fn prepare_object_inputs(&mut self, request:&Value, w:&mut Window, cx:&mut Context<Self>) {
        let serial = self.touch_serial();
        for field in array(&request["fields"]) {
            let kind = str_at(field,"kind");
            if !matches!(kind,"number"|"text"|"url"|"multiline") || field["enabled"]==false {continue;}
            let key = str_at(field,"key");
            let value = str_at(field,"value");
            if let Some((input,_))=self.touch_controls.inputs.get(key) {
                if input.read(cx).text != value && !input.read(cx).is_focused(w) {
                    input.update(cx,|f,cx| f.set_text(value,cx));
                }
                continue;
            }
            let input = cx.new(|cx| {
                let mut f = TextField::new(str_at(field,"title").to_string(),cx);
                f.multiline = kind=="multiline";
                f.wrap = f.multiline;
                if kind == "number" && request["kind"] == "countdown" {
                    f.align = crate::model::Align::Center;
                }
                f.set_text(value,cx);
                f
            });
            let id = key.to_string();
            let sub = cx.subscribe_in(&input,w,move |ed, field, ev:&crate::input::TextFieldEvent,w,cx| {
                if ed.touch_serial()!=serial || ed.touch_controls.route!="object" {return;}
                if matches!(ev,crate::input::TextFieldEvent::Changed) {
                    let value = field.read(cx).text.clone();
                    ed.touch_panel_action("object",&id,Some(&value),w,cx);
                    cx.notify();
                }
            });
            self.touch_controls.inputs.insert(key.to_owned(),(input,sub));
        }
    }

    pub(super) fn render_touch_controls(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        #[cfg(feature = "mobile-qa")]
        self.touch_controls.hits.borrow_mut().clear();
        if self.dragging {
            return None;
        }
        if let Some(super::view::Menu::Emoji { target:target @ super::emoji_picker::EmojiTarget::Callout(_), selected }) = self.menu {
            return self.emoji_picker(target, selected, w, cx);
        }
        let option_title = self.touch_option_title();
        let sheet =
            self.slash.is_some() || self.touch_controls.request.is_some() || option_title.is_some();
        let viewport = self.list.viewport_bounds();
        let mut visible = viewport.intersect(&w.fully_visible_bounds());
        if !sheet {
            // The embedded iPhone editor can extend beneath the home indicator.
            // Its host and the GPUI viewport can both report keyboard occlusion.
            let (top, bottom) = super::render::editor_chrome_insets();
            let host = Bounds::from_corners(
                point(viewport.left(), viewport.top() + px(top)),
                point(viewport.right(), viewport.bottom() - px(bottom)),
            );
            visible = visible.intersect(&host);
        }
        if visible.size.width < px(48.) || visible.size.height < px(44.) {
            return None;
        }
        if std::mem::take(&mut self.touch_controls.hide_keyboard) { Self::hide_touch_keyboard(w); }
        let width = (visible.size.width - px(16.)).clamp(px(44.), px(540.));
        let actions = self.quick_actions();
        let side_margin = if visible.size.width >= px(414.) { px(20.) } else { px(12.) };
        let quick_limit = (visible.size.width - side_margin * 2.).clamp(px(44.), px(540.));
        let quick_width = quick_limit.min(px(46. + actions.iter().map(|(k,_)| if k.starts_with("timer-") { 64. } else { 44. }).sum::<f32>() + if self.read_only { 0. } else { 88. }));

        if self.touch_controls.last_bottom != Some(visible.bottom()) {
            if self.touch_controls.engaged {
                self.autoscroll = true;
            }
            self.touch_controls.last_bottom = Some(visible.bottom());
        }
        let mut bar_width = if self.touch_controls.folded {
            px(36.)
        } else {
            quick_width
        };
        let default = point(
            visible.center().x - bar_width / 2.,
            visible.bottom() - px(12.),
        );
        let mut origin = self
            .touch_controls
            .grip_position
            .or_else(|| {
                self.touch_controls.dock.map(|(horizontal, ratio)| {
                    point(
                        visible.left() + px(6.) + (visible.size.width-bar_width-px(12.)).max(px(0.)) * horizontal,
                        visible.top()
                            + px(50.)
                            + (visible.size.height - px(56.)).max(px(0.)) * ratio,
                    )
                })
            })
            .unwrap_or(default);
        if let Some((start, from, from_width)) = self.touch_controls.settle {
            let t = start.elapsed().as_secs_f32() * 25.;
            #[cfg(target_os="ios")]
            let reduced = {unsafe extern "C" { fn fei_ios_board_reduce_motion()->bool; } unsafe {fei_ios_board_reduce_motion()}};
            #[cfg(not(target_os="ios"))]
            let reduced = cx.reduce_motion();
            if t < 8. && !reduced {
                let remaining = (1. + t) * (-t).exp();
                origin = origin + (from - origin) * remaining;
                bar_width += (from_width - bar_width) * remaining;
                w.request_animation_frame();
            } else { self.touch_controls.settle = None; }
        }
        let face = if self.slash.is_some() {
            let filtered = !self.slash_query().is_empty();
            let mut choices = div().id("touch-slash-results").flex_1().min_w_0().flex().items_center().overflow_x_scroll();
            for (i,index) in self.slash_results().into_iter().enumerate() {
                let item = &menus::SLASH_ITEMS[index];
                choices = choices.child(self.panel_button(&format!("slash/{index}"),crate::settings::text(item.label),None,
                    filtered && self.slash.as_ref().is_some_and(|s| s.selected == i),true,&Value::Null,cx));
            }
            div().occlude().w(width).h(px(50.)).rounded_full().border_1().border_color(color::border()).bg(color::popover())
                .flex().items_center().px(px(4.)).child(self.touch_row_button("slash-back","返回",false,cx)).child(choices)
                .child(self.touch_row_button("undo","撤销",false,cx)).child(self.touch_row_button("keyboard","键盘",false,cx)).into_any_element()
        } else if sheet {
            let request = self
                .touch_controls
                .request
                .as_ref()
                .cloned()
                .unwrap_or_default();
            if self.touch_controls.route=="object" { self.prepare_object_inputs(&request,w,cx); }
            let language_picker = request["kind"] == "code" && self.touch_controls.page == "language";
            let title = if language_picker { tr("选择代码语言","Choose code language") } else { option_title.unwrap_or_else(|| str_at(&request,"title")) };
            let mut header = div().flex().items_center().gap(px(4.));
            if !self.touch_controls.page.is_empty() {
                header = header.child(self.panel_button(
                    "page/",
                    "‹",
                    None,
                    false,
                    true,
                    &Value::Null,
                    cx,
                ));
            }
            header = header
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .child(title.to_string())
                        .when_some(
                            request["context"].as_str().filter(|s| !s.is_empty()),
                            |d, v| {
                                d.child(
                                    div()
                                        .text_xs()
                                        .text_color(color::muted_foreground())
                                        .child(v.to_string()),
                                )
                            },
                        ),
                )
                .when(request["live"]==true || !matches!(self.touch_controls.route.as_str(),"link"|"object"), |h| h.child(self.panel_button(
                    "panel-undo","撤销",None,false,self.core.can_undo(),&Value::Null,cx)))
                .when(matches!(self.touch_controls.route.as_str(),"format"|"table"), |h|h.child(self.panel_button("resume","键盘",None,false,true,&Value::Null,cx)));
            if self.touch_controls.route == "link" || self.touch_controls.route == "object" && request["live"] != true || self.touch_controls.field.is_some() {
                header = header.child(self.panel_button(
                    "submit",
                    "完成",
                    None,
                    false,
                    true,
                    &Value::Null,
                    cx,
                ));
            }
            header = header.child(self.panel_button(
                "close",
                "关闭",
                None,
                false,
                true,
                &Value::Null,
                cx,
            ));
            let body_height = (visible.size.height * 0.48 - px(if language_picker { 92. } else { 44. })).clamp(px(48.),px(300.));
            let mut body = div()
                .id("touch-document-sheet-body")
                .flex()
                .flex_col()
                .gap(px(4.))
                .when(request["kind"] != "image-crop", |body| body.overflow_y_scroll())
                .max_h(body_height)
                .when(language_picker, |body| body.h(body_height));
            if self.touch_controls.route == "link" {
                for (key, title, f) in [
                    ("text", tr("文字","Text"), &self.link_text_field),
                    ("url", tr("地址","URL"), &self.link_field),
                ] {
                    if key == "text" && request["text_editable"] == false {
                        continue;
                    }
                    body = body.child(div().w_full().flex().items_center().gap(px(8.)).child(div().w(px(56.)).flex_none().child(Self::section_title(title)))
                        .child(div().flex_1().min_w_0().child(self.measured_control(format!("link-field/{key}"),Self::touch_field_surface(f.clone())))));
                }
            } else if let Some((_, input)) = &self.touch_controls.field
                && !request["fields"].is_array() {
                body = body.child(self.measured_control("field-editor".into(), Self::touch_field_surface(input.clone())))
                    .child(self.panel_button("commit-field","应用",None,false,true,&Value::Null,cx));
            } else if self.touch_controls.route == "objects" {
                body = body.children(self.touch_index(&request, w, cx));
            } else if option_title.is_some() {
                body = body.children(self.touch_options(cx));
            } else if language_picker {
                if let Some(field) = array(&request["fields"]).iter().find(|f| f["key"]=="language") {
                    let options = array(&field["options"]);
                    for opt in options {
                        let lang = str_at(opt,"value").to_owned();
                        let selected = field["value"]==lang;
                        #[cfg(feature = "mobile-qa")]
                        let probe = self.touch_hit_probe(format!("language-option/{lang}"));
                        let row = div().id(SharedString::from(format!("language-option-{lang}"))).w_full().h(px(44.)).flex_none()
                            .flex().items_center().justify_between().px(px(10.)).border_b_1().border_color(color::border())
                            .child(lang.clone()).when(selected,|r|r.child(touch_icon("check",17.)))
                            .on_mouse_down(MouseButton::Left,|_,w,cx| {w.prevent_default();cx.stop_propagation();})
                            .on_click(cx.listener(move |ed,_,w,cx| {cx.stop_propagation();ed.touch_activate("language",Some(&lang),w,cx);}));
                        #[cfg(feature = "mobile-qa")]
                        let row = row.relative().child(probe);
                        body=body.child(row);
                    }
                    if options.is_empty() {body=body.child(Self::section_title(tr("没有匹配的语言","No matching languages")));}
                }
            } else if request["fields"].is_array() {
                body = body.children(self.object_fields(&request, cx));
            } else if self.touch_controls.route == "format" {
                body = body.children(self.format_groups(&request, cx));
            } else if self.touch_controls.route == "table" {
                body = body.children(self.table_groups(&request, cx));
            } else {
                body = body.children(self.panel_groups(&request, cx));
            }
            if let Some(msg) = request["error"].as_str() {
                body = body.child(msg.to_string());
            }
            div()
                .id("touch-document-sheet")
                .occlude()
                .w(width)
                .px(px(12.))
                .pb(px(8.))
                .rounded_xl()
                .border_1()
                .border_color(color::border())
                .bg(color::popover())
                .text_color(color::foreground())
                .text_size(px(15.))
                .child(header)
                .when(language_picker, |d| {
                    let search = Self::search_surface(self.lang_field.clone());
                    #[cfg(feature = "mobile-qa")]
                    let search = search.relative().child(self.touch_hit_probe("language-query".into()));
                    d.child(search)
                })
                .child(body)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .into_any_element()
        } else {
            self.touch_quick_row(bar_width, quick_width, visible, origin, actions, cx)
        };
        let position = if sheet {
            point(visible.center().x - width / 2., visible.bottom() - px(6.))
        } else {
            origin
        };
        let occluded = self.touch_controls.occluded.clone();
        let bounds = self.touch_controls.bounds.clone();
        let limit = visible.bottom();
        let editor = cx.weak_entity();
        let measure = canvas(
            move |b, _, cx| {
                bounds.set(Some(b));
                let height = if limit - b.bottom() < px(15.) {
                    (limit - b.top()).max(px(0.))
                } else {
                    px(0.)
                };
                if (occluded.replace(height) - height).abs() > px(1.) {
                    let editor = editor.clone();
                    cx.defer(move |cx| {
                        let _ = editor.update(cx, |ed, cx| {
                            if ed.touch_controls.engaged {
                                ed.autoscroll = true;
                                cx.notify();
                            }
                        });
                    });
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        Some(at(
            self.rel(position),
            Anchor::BottomLeft,
            div().relative().child(face).child(measure),
        ))
    }
}
