// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// Copyright 2026 Fei Notes contributors. See LICENSES.md.

use super::view::{Editor, EditorEvent};
use crate::{model::{BlockId, BlockKind, CellRange}, settings::tr};
use std::collections::{HashMap, HashSet};
use fdl_core::fei_comments::{self as comments, Anchor, Change, CommentEvent};
use gpui::*;
use fdl_core::fei_comments::Thread;
use std::ops::Range;

#[cfg(not(target_os = "ios"))]
use crate::{design::{self, Textarea}, editor_ui::TipExt, input::{TextField, TextFieldEvent}};
#[cfg(not(target_os = "ios"))]
use gpui::prelude::FluentBuilder;
use crate::design::{Button, ButtonSize, MenuItem, MenuLabel, Popover};

const MAX_TEXT: usize = 8_000;

#[derive(Default)]
pub(super) struct Panel {
    pub(super) open: bool,
    #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
    shared_note: Option<String>,
    viewed: HashSet<String>,
    markers_hidden: bool,
    #[cfg(target_os = "ios")]
    located: Option<(String, std::time::Instant)>,
    resolved: bool,
    context: Option<BlockId>,
    paint: CommentPaint,
    selected: Option<String>,
    compose: Option<Compose>,
    #[cfg(not(target_os = "ios"))]
    field: Option<Entity<TextField>>,
    #[cfg(not(target_os = "ios"))]
    field_sub: Option<Subscription>,
    #[cfg(not(target_os = "ios"))]
    drafts: Vec<(Compose, String)>,
    #[cfg(target_os = "ios")]
    serial: u64,
    #[cfg(target_os = "ios")]
    published: String,
    #[cfg(target_os = "ios")]
    restore_native: u8,
}

#[derive(Default)]
struct CommentPaint {
    groups: HashMap<BlockId, Vec<String>>,
    text: HashMap<BlockId, Vec<Range<usize>>>,
    objects: HashSet<BlockId>,
    cells: HashMap<BlockId, HashSet<(usize, usize)>>,
}

#[derive(Clone, PartialEq, Eq)]
enum Compose {
    New(Vec<Anchor>),
    Reply(String),
    Edit(String, String),
}

fn author(create: bool) -> Option<String> {
    let mut prefs = crate::settings::prefs();
    if prefs.comment_author.is_empty() {
        if !create { return None; }
        prefs.comment_author = uuid::Uuid::new_v4().to_string();
        if let Err(error) = crate::settings::save(&prefs) {
            crate::logging::write(&format!("Could not save comment author: {error:#}"));
            return None;
        }
    }
    Some(prefs.comment_author)
}

fn quote(anchor: &[Anchor]) -> String {
    if anchor.is_empty() { return tr("全文批注", "Document annotation").into(); }
    anchor.iter().flat_map(|segment| segment.quote.chars().chain([' '])).take(180).collect::<String>().trim().to_owned()
}

/// Whole-object previews are meaningful even without text, including after deletion.
fn object_name(kind: &BlockKind) -> &'static str {
    match kind {
        BlockKind::Text => tr("正文块", "Paragraph"),
        BlockKind::Heading { .. } => tr("标题块", "Heading"),
        BlockKind::Bullet { .. } | BlockKind::Ordered { .. } => tr("列表项", "List item"),
        BlockKind::Todo { .. } => tr("待办", "To-do"),
        BlockKind::Code { lang, show_code: false, .. } if lang.eq_ignore_ascii_case("mermaid") => tr("流程图", "Diagram"),
        BlockKind::Code { .. } => tr("代码块", "Code block"),
        BlockKind::Quote => tr("引用", "Quote"),
        BlockKind::Callout { .. } => tr("高亮块", "Callout"),
        BlockKind::Divider => tr("分隔线", "Divider"),
        BlockKind::Image { .. } => tr("图片", "Image"),
        BlockKind::Table(_) => tr("整张表格", "Entire table"),
        BlockKind::Grid | BlockKind::Column { .. } => tr("分栏", "Columns"),
        BlockKind::SubPageList => tr("子文档列表", "Subdocuments"),
        BlockKind::Countdown(_) => tr("倒计时", "Countdown"),
        BlockKind::File(file) => match file.name.rsplit('.').next().unwrap_or("").to_ascii_lowercase().as_str() {
            "mov" | "mp4" | "m4v" | "webm" => tr("视频", "Video"),
            "mp3" | "wav" | "m4a" | "aac" | "ogg" | "flac" => tr("音频", "Audio"),
            _ => tr("附件", "Attachment"),
        },
        BlockKind::Board(_) => tr("画板", "Board"),
        BlockKind::DataTable(_) => tr("数据表", "Data table"),
        BlockKind::Raw { .. } => tr("内容块", "Content block"),
    }
}

fn spreadsheet_col(mut column: usize) -> String {
    let mut letters = Vec::new();
    loop {
        letters.push(b'A' + (column % 26) as u8);
        if column < 26 { break; }
        column = column / 26 - 1;
    }
    letters.into_iter().rev().map(char::from).collect()
}

impl Editor {
    pub(crate) fn comments_available(&self) -> bool {
        crate::FEI_NOTES && !self.preview && !self.table_file && !self.markdown
    }

    pub(super) fn can_comment(&self, _cx: &App) -> bool {
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        let writable = crate::cloud_sync::shared::can_edit_in(&self.library_root, _cx);
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        let writable = self.web_document_id.as_deref().map_or(!self.read_only, |id| crate::browser_sync::can_edit(id, &self.core.doc));
        #[cfg(not(any(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync"))))]
        let writable = !self.read_only;
        self.comments_available() && self.shared_read_only_hint.is_none() && writable
    }

    pub(crate) fn comment_markers_visible(&self) -> bool { !self.comments.markers_hidden }

    pub(crate) fn set_comment_markers_visible(&mut self, visible: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.comments.markers_hidden = !visible;
        if !visible && self.comments.context.is_some() {
            self.close_comments(window, cx);
        }
        cx.notify();
    }

    pub(super) fn toggle_fei_comments(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.comments_available() { return; }
        #[cfg(not(target_os = "ios"))]
        if self.comments.open && self.comments.context.is_none() { self.close_comments(window, cx); return; }
        self.comments.context = None;
        self.open_fei_comments(window, cx);
    }

    #[cfg(target_os = "ios")]
    pub(crate) fn open_reply_notification(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.comments_available() || !self.threads_in_view().iter().any(|t| t.id == id) { return false; }
        self.comments.context = None;
        self.select_comment(id.to_string(),cx);
        self.open_fei_comments(window,cx);
        true
    }

    fn open_fei_comments(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.comments.open = true;
        #[cfg(target_os = "ios")]
        if self.comments.context.is_none() || self.comments.compose.is_some() { self.present_native_comments(cx); }
        cx.notify();
    }

    fn stable_comment_ids(&self) -> bool {
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        { crate::store::Store::sqlite_session() }
        #[cfg(not(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync")))]
        { crate::WEB_LIBRARY }
    }

    pub(crate) fn start_selection_comment(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_comment(cx) || self.marked.is_some() { return; }
        let anchor = Anchor::capture(&self.core, self.stable_comment_ids());
        self.begin_anchored_comment(anchor, window, cx);
    }

    fn block_anchor(&self, block: BlockId) -> Option<Anchor> {
        let block_ref = self.core.block(block)?;
        let name = object_name(&block_ref.kind);
        let detail = match &block_ref.kind {
            BlockKind::Image { caption, .. } | BlockKind::Code { caption, .. } => caption.clone(),
            BlockKind::File(file) => Some(file.name.clone()),
            _ if block_ref.kind.has_text() => Some(block_ref.text.plain_text()),
            _ => None,
        };
        let detail: String = detail.unwrap_or_default().trim().chars().take(110).collect();
        let label = if detail.is_empty() { name.into() } else { format!("{name} · {detail}") };
        Anchor::on_block(&self.core, block, label, self.stable_comment_ids())
    }

    pub(super) fn start_block_comment(&mut self, block: BlockId, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_comment(cx) || self.marked.is_some() { return; }
        let anchor = self.block_anchor(block).into_iter().collect();
        self.begin_anchored_comment(anchor, window, cx);
    }

    pub(super) fn start_cell_comment(&mut self, block: BlockId, range: CellRange, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_comment(cx) || self.marked.is_some() { return; }
        let stable = self.stable_comment_ids();
        if stable && let Some(table) = self.core.block_mut(block) && let BlockKind::Table(table) = &mut table.kind {
            table.init_axes();
        }
        let first = format!("{}{}", spreadsheet_col(range.left), range.top + 1);
        let last = format!("{}{}", spreadsheet_col(range.right), range.bottom + 1);
        let selection = if first == last { first } else { format!("{first}–{last}") };
        let quote = format!("{} · {selection}", tr("表格单元格", "Table cells"));
        let anchor = Anchor::on_cells(&self.core, block, range, quote, stable).into_iter().collect();
        self.begin_anchored_comment(anchor, window, cx);
    }

    pub(crate) fn comment_target_available(&self, cx: &App) -> bool {
        self.can_comment(cx) && (self.core.cell_sel.is_some() || self.core.in_block_mode()
            || self.board_open() || !self.core.sel.is_collapsed() || self.core.block(self.core.sel.head.block).is_some())
    }

    pub(crate) fn start_current_comment(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.comment_target_available(cx) || self.marked.is_some() { return; }
        if let Some(block) = self.open_board_block() {
            self.start_block_comment(block, window, cx);
        } else if let Some((block, range)) = self.core.cell_range() {
            self.start_cell_comment(block, range, window, cx);
        } else if self.core.in_block_mode() {
            let anchor = self.core.block_sel_ids().into_iter().filter_map(|id| self.block_anchor(id)).collect();
            self.begin_anchored_comment(anchor, window, cx);
        } else if !self.core.sel.is_collapsed() {
            self.start_selection_comment(window, cx);
        } else if let Some((table, row, column)) = self.core.cell_of(self.core.sel.head.block) {
            self.start_cell_comment(table, CellRange::span((row, column), (row, column)), window, cx);
        } else {
            self.start_block_comment(self.core.sel.head.block, window, cx);
        }
    }

    fn begin_anchored_comment(&mut self, anchor: Vec<Anchor>, window: &mut Window, cx: &mut Context<Self>) {
        if anchor.is_empty() { return; }
        self.core.sel = super::core::Selection::caret(self.core.sel.head);
        self.core.block_sel = None;
        self.core.cell_sel = None;
        self.menu = None;
        self.comments.selected = None;
        if !self.comments.open && !self.board_open() && !self.table_open() {
            self.comments.context = anchor.iter().find_map(|anchor| self.anchor_group(anchor));
        }
        self.begin_comment(Compose::New(anchor), "", window, cx);
    }

    #[cfg(not(target_os = "ios"))]
    fn park_comment_draft(&mut self, cx: &App) {
        let compose = self.comments.compose.take();
        let field = self.comments.field.take();
        self.comments.field_sub = None;
        if let Some((compose, field)) = compose.zip(field) {
            let text = field.read(cx).text.to_string();
            if !text.trim().is_empty() {
                self.comments.drafts.retain(|(previous, _)| previous != &compose);
                self.comments.drafts.push((compose, text));
            }
        }
    }

    fn switch_comment(&mut self, id: String, cx: &mut Context<Self>) {
        if self.comments.selected.as_ref() != Some(&id) {
            #[cfg(not(target_os = "ios"))]
            self.park_comment_draft(cx);
            self.comments.selected = Some(id);
        }
        cx.notify();
    }

    pub(super) fn close_comments(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        #[cfg(not(target_os = "ios"))]
        self.park_comment_draft(cx);
        self.comments.open = false;
        self.comments.viewed.clear();
        self.comments.selected = None;
        self.comments.compose = None;
        self.comments.context = None;
        #[cfg(target_os = "ios")]
        { self.comments.restore_native = 0; }
        #[cfg(not(target_os = "ios"))]
        {
            self.comments.field = None;
            self.comments.field_sub = None;
            crate::gpui_compat::focus(window, &self.focus, cx);
        }
        #[cfg(target_os = "ios")]
        let _ = window;
        cx.notify();
    }

    fn begin_comment(&mut self, compose: Compose, _initial: &str, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_comment(cx) { return; }
        self.comments.resolved = false;
        #[cfg(not(target_os = "ios"))]
        {
            self.park_comment_draft(cx);
            let initial = self.comments.drafts.iter().position(|(saved, _)| saved == &compose)
                .map_or_else(|| _initial.to_owned(), |index| self.comments.drafts.remove(index).1);
            let field = cx.new(|cx| {
                let prompt = if matches!(compose, Compose::Reply(_)) { tr("输入回复", "Write a reply") } else { tr("输入批注", "Write an annotation") };
                let mut field = TextField::new(prompt, cx);
                field.max_len = Some(MAX_TEXT);
                field.multiline = true;
                field.wrap = true;
                field.set_text(&initial, cx);
                field
            });
            self.comments.field_sub = Some(cx.subscribe_in(&field, window, |editor, _, event, _, cx| match event {
                TextFieldEvent::Changed => cx.notify(),
                TextFieldEvent::Cancel => { editor.comments.compose = None; editor.comments.field = None; cx.notify(); }
                _ => {}
            }));
            crate::gpui_compat::focus(window, &field.focus_handle(cx), cx);
            self.comments.field = Some(field);
        }
        self.comments.compose = Some(compose);
        self.open_fei_comments(window, cx);
    }

    fn store_comment(&mut self, thread: Option<String>, change: Change, cx: &mut Context<Self>) -> bool {
        if !self.can_comment(cx) { return false; }
        let Some(author) = author(true) else { return false; };
        let id = uuid::Uuid::new_v4().to_string();
        #[cfg(target_os = "ios")]
        if thread.is_none() && self.comments.shared_note.is_some() {
            crate::ipad_notifications::request_permission();
            #[cfg(feature = "cloudkit-sync")]
            if let Some(room) = crate::cloud_sync::scope(&self.library_root,cx) {
                crate::ipad_notifications::watch_room(&crate::store::Store::root_dir(), &room.note);
            }
        }
        let thread = thread.unwrap_or_else(|| id.clone());
        let order = self.core.doc.fei_comments.values().map(|event| event.order).max().unwrap_or_default().saturating_add(1);
        let event = CommentEvent { thread: thread.clone(), order, time: crate::time::now(), author, change };
        std::sync::Arc::make_mut(&mut self.core.doc.fei_comments).insert(id, event);
        self.core.generation = self.core.generation.wrapping_add(1);
        if let Some(doc) = &mut self.ro_doc { doc.fei_comments = self.core.doc.fei_comments.clone(); }
        self.comments.selected = Some(thread);
        cx.emit(EditorEvent::CommentsChanged);
        cx.notify();
        true
    }

    fn resolve_comment(&mut self, id: String, resolved: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.store_comment(Some(id), Change::Resolve { resolved }, cx) { return; }
        #[cfg(not(target_os = "ios"))]
        self.park_comment_draft(cx);
        let group = self.comments.context;
        self.comments.selected = group.and_then(|group| comments::threads(&self.core.doc.fei_comments)
            .iter().find(|thread| self.thread_in_context(thread, group)).map(|thread| thread.id.to_owned()));
        if group.is_some() && self.comments.selected.is_none() {
            #[cfg(target_os = "ios")]
            unsafe { fei_ios_dismiss_comments(self.comments.serial); }
            self.close_comments(window, cx);
        }
        let message = if resolved { tr("批注已归档", "Annotation archived") } else { tr("批注已恢复", "Annotation restored") };
        self.toast_kind(crate::editor_ui::ToastKind::Success, message, cx);
    }

    fn submit_comment(&mut self, text: &str, cx: &mut Context<Self>) -> bool {
        let text = text.trim();
        if text.is_empty() || text.chars().count() > MAX_TEXT { return false; }
        let text = text.to_owned();
        let Some(compose) = self.comments.compose.clone() else { return false; };
        let (id, change) = match compose {
            Compose::New(anchor) => (None, Change::Start { anchor, text }),
            Compose::Reply(id) => (Some(id), Change::Reply { text }),
            Compose::Edit(id, message) => (Some(id), Change::Edit { message, text }),
        };
        if !self.store_comment(id, change, cx) { return false; }
        self.comments.compose = None;
        #[cfg(not(target_os = "ios"))]
        { self.comments.field = None; self.comments.field_sub = None; }
        true
    }

    #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
    pub(crate) fn set_shared_comment_note(&mut self, note: &str) { self.comments.shared_note = Some(note.to_owned()); }

    fn unread_replies(&self, _cx: &App) -> HashSet<String> {
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        if !self.core.doc.fei_comments.is_empty() && let Some(note) = &self.comments.shared_note {
            return crate::cloud_sync::unread_replies(&self.library_root, note, _cx).unwrap_or_default();
        }
        HashSet::new()
    }

    pub(crate) fn has_unread_replies(&self, cx: &App) -> bool {
        let pending = self.unread_replies(cx);
        !pending.is_empty() && self.threads_in_view().iter().any(|t| !t.resolved && t.messages.iter().any(|m| pending.contains(m.id)))
    }

    fn read_reply(&mut self, _message: &str, _cx: &mut Context<Self>) {
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        if self.comments.open && let Some(note) = &self.comments.shared_note {
            match crate::cloud_sync::read_reply(&self.library_root, note, _message, _cx) {
                Ok(true) => { self.comments.viewed.insert(_message.to_owned()); _cx.notify(); _cx.refresh_windows(); }
                Err(error) => crate::logging::write(&format!("Read comment reply: {error:#}")),
                Ok(false) => {}
            }
        }
    }

    fn reply_label(&self, id: &str, pending: &HashSet<String>, cx: &Context<Self>) -> Option<Div> {
        let unread = pending.contains(id);
        if !unread && !self.comments.viewed.contains(id) { return None; }
        let mut label = div().relative().text_size(px(11.)).text_color(crate::design::color::control_fill())
            .child(tr("新回复", "New reply"));
        if unread {
            let editor = cx.weak_entity();
            let message = id.to_owned();
            label = label.child(canvas(|_,_,_| (), move |bounds, _, window, cx| {
                if window.is_window_active() && bounds.intersects(&window.content_mask().bounds) {
                    window.defer(cx, move |_, cx| { let _ = editor.update(cx, |e, cx| e.read_reply(&message, cx)); });
                }
            }).absolute().inset_0());
        }
        Some(label)
    }

    fn threads_in_view(&self) -> Vec<Thread<'_>> {
        let mut threads = comments::threads(&self.core.doc.fei_comments);
        if let Some(board) = self.open_board_block() {
            threads.retain(|thread| (self.board_file && thread.anchor.is_empty())
                || thread.anchor.iter().any(|anchor| anchor.object_block(&self.core) == Some(board)));
        }
        threads
    }

    fn anchor_reveal(&self, anchor: &Anchor) -> Option<super::render::Reveal> {
        use super::render::Reveal;
        if self.board_open() { return None; }
        if let Some(pos) = anchor.position(&self.core) { return Some(Reveal::Find(pos)); }
        let block = anchor.object_block(&self.core)?;
        if matches!(anchor.target, comments::Target::Cells { .. }) {
            let table = self.core.table(block)?;
            let (rows, columns) = anchor.object_cells(table)?;
            let (row, column) = table.origin(rows[0], columns[0]);
            if let Some(cell) = table.rows.get(row)?.get(column)?.blocks.first() {
                return Some(Reveal::Block(cell.id));
            }
        }
        Some(Reveal::Block(block))
    }

    fn select_comment(&mut self, id: String, cx: &mut Context<Self>) {
        let threads = self.threads_in_view();
        let Some(thread) = threads.iter().find(|t| t.id == id) else { return; };
        let reveal = thread.anchor.iter().find_map(|anchor| self.anchor_reveal(anchor));
        self.comments.resolved = thread.resolved;
        self.switch_comment(id, cx);
        if let Some(reveal) = reveal {
            self.reveal = Some((reveal, 0));
        }
        cx.notify();
    }

    #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
    pub(crate) fn handoff_comments(&self) -> Option<crate::handoff::CommentView> {
        use crate::handoff::CommentView;
        if !self.comments.open || !self.comments_available() { return None; }
        let thread = self.comments.selected.as_deref().and_then(|id| uuid::Uuid::parse_str(id).ok());
        match (self.comments.context, thread) {
            (Some(group), Some(thread)) => {
                let id = self.comments.selected.as_deref()?;
                let threads = comments::threads(&self.core.doc.fei_comments);
                let selected = threads.iter().find(|comment| comment.id == id)?;
                let anchor = selected.anchor.iter().position(|anchor| self.anchor_group(anchor) == Some(group))
                    .and_then(|index| u32::try_from(index).ok());
                Some(CommentView::Thread { thread, anchor })
            }
            (Some(_), None) => None,
            (None, thread) => Some(CommentView::List { thread, resolved: self.comments.resolved }),
        }
    }

    #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
    pub(crate) fn restore_handoff_comments(&mut self, view: crate::handoff::CommentView, cx: &mut Context<Self>) -> bool {
        use crate::handoff::CommentView;
        if !self.comments_available() { return false; }
        let threads = self.threads_in_view();
        let (context, selected, resolved) = match view {
            CommentView::Thread { thread, anchor } => {
                let id = thread.to_string();
                let Some(found) = threads.iter().find(|comment| comment.id == id && !comment.resolved) else { return false; };
                let group = anchor.and_then(|index| found.anchor.get(index as usize)).and_then(|anchor| self.anchor_group(anchor))
                    .or_else(|| found.anchor.iter().find_map(|anchor| self.anchor_group(anchor)));
                let Some(group) = group else { return false; };
                // The saved scroll and caret stay independent of the open comment.
                let context = (!self.board_open() && !self.table_open()).then_some(group);
                (context, Some(id), false)
            }
            CommentView::List { thread, resolved } => {
                let selected = thread.map(|id| id.to_string()).filter(|id| threads.iter().any(|comment| comment.id == id && comment.resolved == resolved));
                (None, selected, resolved)
            }
        };
        #[cfg(not(target_os = "ios"))]
        self.park_comment_draft(cx);
        self.comments.open = true;
        self.comments.compose = None;
        self.comments.context = context;
        self.comments.selected = selected;
        self.comments.resolved = resolved;
        #[cfg(target_os = "ios")]
        { self.comments.restore_native = 3; }
        cx.notify();
        true
    }

    fn anchor_group(&self, anchor: &Anchor) -> Option<BlockId> {
        let id = anchor.locate(&self.core).map(|(block, _)| block)
            .or_else(|| anchor.object_block(&self.core))?;
        if id == super::core::TITLE { return Some(id); }
        let path = self.core.path(id)?;
        let super::core::Seg::Child(index) = *path.first()? else { return None; };
        Some(self.core.doc.blocks.get(index)?.id)
    }

    pub(super) fn refresh_comment_groups(&mut self) {
        let mut paint = CommentPaint::default();
        if self.comments_available() && !self.board_open() {
            let threads = comments::threads(&self.core.doc.fei_comments);
            for thread in threads.iter().filter(|thread| !thread.resolved) {
                for group in thread.anchor.iter().filter_map(|anchor| self.anchor_group(anchor)) {
                    let members = paint.groups.entry(group).or_default();
                    if members.last().is_none_or(|id| id != thread.id) { members.push(thread.id.to_owned()); }
                }
            }
            let selected = threads.iter().find(|thread| self.comments.open && self.comments.selected.as_deref() == Some(thread.id));
            #[cfg(target_os = "ios")]
            let selected = selected.or_else(|| self.comments.located.as_ref().and_then(|(id, _)| threads.iter().find(|t| t.id == id)));
            let draft = match &self.comments.compose { Some(Compose::New(anchor)) => anchor.as_slice(), _ => &[] };
            for anchor in selected.into_iter().flat_map(|thread| thread.anchor).chain(draft) {
                if let Some((block, range)) = anchor.locate(&self.core) {
                    paint.text.entry(block).or_default().push(range);
                } else if let Some(block) = anchor.object_block(&self.core) {
                    if matches!(anchor.target, comments::Target::Cells { .. }) {
                        if let Some(table) = self.core.table(block)
                            && let Some((rows, columns)) = anchor.object_cells(table)
                        {
                            let cells = paint.cells.entry(block).or_default();
                            for row in rows {
                                for &column in &columns { cells.insert(table.origin(row, column)); }
                            }
                        }
                    } else {
                        paint.objects.insert(block);
                    }
                }
            }
        }
        self.comments.paint = paint;
    }

    pub(super) fn marked_comment_cells(&self, block: BlockId) -> HashSet<(usize, usize)> {
        self.comments.paint.cells.get(&block).cloned().unwrap_or_default()
    }

    pub(super) fn comment_object_outline(&self, block: BlockId) -> Option<Div> {
        (self.comments.paint.objects.contains(&block) && self.core.table(block).is_none())
            .then(|| div().absolute().inset_0().rounded(px(5.)).border_1()
                .border_color(crate::design::color::control_fill().opacity(0.7)))
    }

    pub(super) fn comment_marks_table(&self, block: BlockId) -> bool {
        self.comments.paint.objects.contains(&block)
    }

    fn marker_bounds(&self, block: BlockId) -> Option<Bounds<Pixels>> {
        let bounds = self.block_bounds.borrow().get(&block).copied()?;
        Some(Bounds::new(point(bounds.right() - px(6.), bounds.top() + px(4.)), size(px(25.), px(22.))))
    }

    fn comment_marker_area(&self, block: BlockId) -> (Pixels, Pixels, Pixels) {
        let compact = cfg!(target_os = "ios") || self.layout.content + self.layout.ml + self.layout.mr < 600.;
        if compact {
            // Each target stays in its own row when marked lines are close.
            let height = self.block_bounds.borrow().get(&block).map_or(px(22.), |bounds| bounds.size.height);
            (px(44.), height.clamp(px(15.), px(44.)), px(0.))
        } else {
            (px(25.), px(22.), px(4.))
        }
    }

    fn comment_marker_at(&self, position: Point<Pixels>) -> bool {
        !self.comments.markers_hidden && self.comments.paint.groups.keys().any(|&block| {
            let Some(mark) = self.marker_bounds(block) else { return false; };
            let (width, height, top) = self.comment_marker_area(block);
            Bounds::new(point(mark.right() - width, mark.top() - px(4.) + top), size(width, height)).contains(&position)
        })
    }

    pub(super) fn block_comment_marker(&self, block: BlockId, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.comments.markers_hidden { return None; }
        let members = self.comments.paint.groups.get(&block)?;
        let id = members.first()?.clone();
        let contextual = self.comments.context == Some(block);
        let active = contextual || (self.comments.context.is_none() && self.comments.open
            && self.comments.selected.as_ref().is_some_and(|id| members.contains(id)));
        let accent = crate::design::color::control_fill();
        let idle = crate::design::color::muted_foreground().opacity(0.55);
        let count = members.len();
        let label = crate::localized_count!(count, "{} 条批注", "{} comment", "{} comments", count);
        let (width, height, top) = self.comment_marker_area(block);
        let marker = div().id(("block-comments", block.0)).absolute().right(px(-19.)).top(top)
            .w(width).h(height).cursor_pointer().role(gpui::Role::Button).aria_label(label.clone())
            .tab_index(0).focus_visible(move |style| style.rounded(px(4.)).bg(accent.opacity(0.12)))
            .child(div().absolute().right(px(11.75)).top(px(7.5) - top)
                .w(px(1.5)).h(px(15.)).rounded_full().bg(if active { accent } else { idle }))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |editor, _, window, cx| {
                cx.stop_propagation();
                if contextual {
                    editor.close_comments(window, cx);
                } else {
                    editor.comments.context = Some(block);
                    #[cfg(not(target_os = "ios"))]
                    editor.park_comment_draft(cx);
                    editor.comments.selected = Some(id.clone());
                    editor.comments.resolved = false;
                    editor.comments.compose = None;
                    editor.open_fei_comments(window, cx);
                }
            }));
        #[cfg(not(target_os = "ios"))]
        let marker = marker.tip(&label, None);
        Some(marker.into_any_element())
    }

    pub(super) fn comment_marks(&self, id: BlockId) -> Vec<Range<usize>> {
        self.comments.paint.text.get(&id).cloned().unwrap_or_default()
    }

    fn thread_in_context(&self, thread: &Thread<'_>, block: BlockId) -> bool {
        !thread.resolved && thread.anchor.iter().any(|anchor| self.anchor_group(anchor) == Some(block))
    }

}

impl Editor {
    pub(super) fn comment_detail(&self, _window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        use super::render::Reveal;
        let group = self.comments.context?;
        let viewport = self.list.viewport_bounds();
        let blocks = self.block_bounds.borrow();
        let block = *blocks.get(&group)?;
        if block.bottom() <= viewport.top() || block.top() >= viewport.bottom() { return None; }
        let threads = comments::threads(&self.core.doc.fei_comments);
        let current = threads.iter().find(|t| Some(t.id) == self.comments.selected.as_deref() && self.thread_in_context(t, group));
        let anchors = match &self.comments.compose {
            Some(Compose::New(anchors)) => anchors.as_slice(),
            _ => current.map_or(&[][..], |t| t.anchor),
        };
        let source = anchors.iter().filter(|a| self.anchor_group(a) == Some(group)).find_map(|a| {
            let id = match self.anchor_reveal(a)? {
                Reveal::Block(id) | Reveal::BoardReturn(id, _) | Reveal::Keep(id, ..) => id,
                Reveal::Find(pos) | Reveal::Reading(pos, _) => pos.block,
                Reveal::Caret | Reveal::At(_) => return None,
            };
            blocks.get(&id).copied()
        }).unwrap_or(block);
        let pad = px(8.);
        let width = (viewport.size.width - pad * 2.).max(px(1.)).min(px(272.));
        let below = (viewport.bottom() - source.bottom() - pad * 2.).max(px(0.));
        let above = (source.top() - viewport.top() - pad * 2.).max(px(0.));
        let (y, corner, room) = if below >= px(220.) || below >= above {
            (source.bottom() + px(5.), gpui::Anchor::TopLeft, below)
        } else {
            (source.top() - px(5.), gpui::Anchor::BottomLeft, above)
        };
        // A board can fill the viewport. Keep its marker available even in that case.
        let (y, corner, room) = if room < px(72.) {
            (block.top().max(viewport.top()) + px(28.), gpui::Anchor::TopLeft, viewport.size.height - px(52.))
        } else { (y, corner, room) };
        let mut menu = Popover::new("comment-detail").menu().w(width).fit(f32::from(room.min(px(300.))))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .on_mouse_down_out(cx.listener(move |ed, ev: &MouseDownEvent, w, cx| {
                if ev.button == MouseButton::Left && !ed.comment_marker_at(ev.position) {
                    ed.close_comments(w, cx);
                    if viewport.contains(&ev.position) { w.prevent_default(); cx.stop_propagation(); }
                }
            }))
            .child(MenuLabel::new(quote(anchors)));
        if let Some(thread) = current {
            let own = author(false);
            let pending = self.unread_replies(cx);
            for message in &thread.messages {
                let by = if own.as_deref() == Some(message.author) { tr("你","You") } else { tr("协作者","Collaborator") };
                menu = menu.child(div().px(px(12.)).py(px(4.)).flex().flex_col().gap(px(2.))
                    .children(self.reply_label(message.id, &pending, cx))
                    .child(div().text_size(px(11.)).text_color(crate::design::color::muted_foreground()).child(by))
                    .child(div().text_size(px(14.)).text_color(crate::design::color::foreground()).child(message.text.to_owned())));
            }
            if (cfg!(target_os = "ios") || self.comments.compose.is_none()) && self.can_comment(cx) {
                let reply = thread.id.to_owned();
                let resolve = reply.clone();
                let size = if cfg!(target_os = "ios") { ButtonSize::Lg } else { ButtonSize::Sm };
                menu = menu.child(div().px(px(8.)).flex().items_center().gap(px(4.))
                    .child(Button::ghost("comment-reply").sized(size).label(tr("回复","Reply"))
                        .on_click(cx.listener(move |ed, _, w, cx| {
                            cx.stop_propagation();
                            if ed.comments.compose.is_none() { ed.begin_comment(Compose::Reply(reply.clone()), "", w, cx); }
                        })))
                    .child(Button::ghost("comment-resolve").sized(size).label(tr("归档","Archive"))
                        .on_click(cx.listener(move |ed, _, w, cx| {
                            cx.stop_propagation();
                            if ed.comments.compose.is_none() { ed.resolve_comment(resolve.clone(), true, w, cx); }
                        }))));
            }
        }
        #[cfg(not(target_os = "ios"))]
        if self.comments.compose.is_some() {
            menu = menu.child(div().px(px(12.)).pt(px(6.)).pb(px(8.))
                .children(self.comment_composer(_window, cx)));
        }
        for thread in threads.iter().filter(|t| self.thread_in_context(t, group) && Some(t.id) != self.comments.selected.as_deref()) {
            let id = thread.id.to_owned();
            menu = menu.child(MenuItem::new(SharedString::from(format!("comment-preview-{id}"))).label(quote(thread.anchor))
                .on_click(cx.listener(move |ed, _, _, cx| { cx.stop_propagation(); ed.switch_comment(id.clone(), cx); })));
        }
        let x = (block.right() - width).min(viewport.right() - width - pad).max(viewport.left() + pad);
        let origin = self.content_origin.get();
        Some(super::overlays::at(point(x - origin.x, y - origin.y), corner, menu))
    }
}

#[cfg(not(target_os = "ios"))]
impl Editor {
    pub(super) fn comment_panel(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.comments.open || self.comments.context.is_some() || !self.comments_available() { return None; }
        let threads = self.threads_in_view();
        let enabled = self.can_comment(cx);
        let active = threads.iter().filter(|t| !t.resolved).count();
        let own = author(false);
        let mut list = div().id("comment-list").flex_1().min_h_0().overflow_y_scroll().flex().flex_col().gap(px(10.)).p(px(12.));
        let pending = self.unread_replies(cx);
        for thread in threads.iter().filter(|t| t.resolved == self.comments.resolved) {
            list = list.child(self.comment_card(thread, own.as_deref(), &pending, enabled, window, cx)).child(design::Separator::new());
        }
        if self.comments.compose.is_none() && !threads.iter().any(|t| t.resolved == self.comments.resolved) {
            list = list.child(div().text_color(design::color::muted_foreground()).py(px(16.)).child(
                if self.comments.resolved { tr("暂无已归档批注", "No archived annotations") }
                else { tr("暂无当前批注", "No current annotations") }));
        }
        let composer = if let Some(Compose::New(anchor)) = &self.comments.compose {
            Some(design::Card::new("new-thread").mx(px(12.)).my(px(8.)).p(px(12.)).gap(px(8.))
                .child(div().text_color(design::color::muted_foreground()).child(quote(anchor)))
                .children(self.comment_composer(window, cx)))
        } else { None };
        let filter = |id, label, resolved| design::Segment::new(id, label)
            .selected(self.comments.resolved == resolved).on_click(cx.listener(move |e, _, _, cx| {
                e.park_comment_draft(cx);
                e.comments.resolved = resolved;
                e.comments.selected = None;
                cx.notify();
            }));
        Some(Popover::new("comments-panel").absolute().right(px(8.)).top(px(8.)).bottom(px(8.))
            .w(px(crate::history::DRAWER_W)).max_w_full().flex().flex_col().overflow_hidden()
            .text_color(design::color::foreground()).text_size(px(13.))
            .child(div().flex_none().p(px(12.)).flex().items_center().gap(px(8.))
                .child(div().flex_1().font_weight(FontWeight::SEMIBOLD).child(format!("{} ({active})", tr("批注", "Annotations"))))
                .when(enabled, |d| d.child(Button::ghost("new-comment").icon("plus")
                    .tip(if self.board_open() { tr("批注画板", "Comment on board") } else { tr("添加全文批注", "Add document annotation") }, None)
                    .on_click(cx.listener(|e, _, window, cx| {
                        if e.board_open() { e.start_current_comment(window, cx); }
                        else { e.begin_comment(Compose::New(vec![]), "", window, cx); }
                    }))))
                .child(Button::close("close-comments").on_click(cx.listener(|e, _, window, cx| e.close_comments(window, cx)))))
            .child(div().px(px(14.)).pb(px(8.)).child(design::Segmented::new()
                .child(filter("active-comments", tr("当前", "Current"), false))
                .child(filter("resolved-comments", tr("已归档", "Archived"), true))))
            .child(design::Separator::new()).children(composer).child(list).into_any_element())
    }

    fn comment_card(&self, thread: &Thread<'_>, own: Option<&str>, pending: &HashSet<String>, enabled: bool, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let id = thread.id.to_owned();
        let locate = id.clone();
        let resolve = id.clone();
        let reply = id.clone();
        let resolved = thread.resolved;
        let selected = self.comments.selected.as_deref() == Some(thread.id);
        let contextual = self.comments.context.is_some();
        let mut card = div().id(SharedString::from(id.clone())).flex().flex_col().gap(px(8.))
            .child(div().flex().items_center().gap(px(4.))
                .child(Button::ghost("comment-anchor").sized(ButtonSize::Xs).min_w_0().flex_1().justify_start().selected(selected)
                    .child(div().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().child(quote(thread.anchor)))
                    .disabled(!thread.anchor.iter().any(|anchor| self.anchor_reveal(anchor).is_some()))
                    .on_click(cx.listener(move |e, _, _, cx| e.select_comment(locate.clone(), cx))))
                .when(enabled, |d| d.child(Button::ghost("comment-resolution").sized(ButtonSize::Xs)
                    .label(if resolved { tr("恢复批注", "Restore annotation") } else { tr("归档", "Archive") })
                    .on_click(cx.listener(move |e, _, window, cx| { e.resolve_comment(resolve.clone(), !resolved, window, cx); })))));
        for message in &thread.messages {
            let edited = if message.edited { tr(" · 已编辑", " · Edited") } else { "" };
            let me = own == Some(message.author);
            let (_, month, day, hour, minute) = crate::time::civil(message.time);
            let target = message.id.to_owned();
            let edit = target.clone();
            let thread_id = id.clone();
            let delete_from = id.clone();
            let body = message.text.to_owned();
            card = card.child(div().flex().flex_col().gap(px(2.))
                .children(self.reply_label(message.id, pending, cx))
                .child(div().flex().items_center().gap(px(4.))
                    .child(div().min_w_0().flex_1().text_size(px(12.)).text_color(design::color::muted_foreground())
                        .child(format!("{} · {month:02}/{day:02} {hour:02}:{minute:02}{edited}", if me { tr("你", "You") } else { tr("协作者", "Collaborator") })))
                    .when(me && enabled && !resolved, |d| d
                        .child(Button::ghost(SharedString::from(format!("comment-edit-{edit}"))).sized(ButtonSize::Xs).label(tr("编辑", "Edit"))
                            .on_click(cx.listener(move |e, _, window, cx| e.begin_comment(Compose::Edit(thread_id.clone(), edit.clone()), &body, window, cx))))
                        .child(Button::ghost(SharedString::from(format!("comment-delete-{target}"))).sized(ButtonSize::Xs).label(tr("删除", "Delete"))
                            .on_click(cx.listener(move |e, _, _, cx| { e.store_comment(Some(delete_from.clone()), Change::Delete { message: target.clone() }, cx); })))))
                .children(message.text.lines().map(|line| div().min_w_0().child(line.to_owned()))));
        }
        let composing = match &self.comments.compose {
            Some(Compose::Reply(thread) | Compose::Edit(thread, _)) => thread == &id,
            _ => false,
        };
        if composing {
            card = card.children(self.comment_composer(window, cx));
        } else if enabled && !resolved {
            let reply_button = if contextual { Button::ghost("comment-reply").justify_start() } else { Button::outline("comment-reply") };
            let has_draft = self.comments.drafts.iter().any(|(entry, _)| matches!(entry, Compose::Reply(thread) if thread == &id));
            let label = if has_draft { tr("继续回复", "Continue reply") } else { tr("回复", "Reply") };
            card = card.child(reply_button.sized(ButtonSize::Xs).label(label)
                .on_click(cx.listener(move |e, _, window, cx| e.begin_comment(Compose::Reply(reply.clone()), "", window, cx))));
        }
        if contextual {
            card.p(px(6.)).into_any_element()
        } else {
            card.px(px(2.)).py(px(4.)).into_any_element()
        }
    }

    fn comment_composer(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let label = match self.comments.compose.as_ref()? {
            Compose::New(_) => tr("添加", "Add"),
            Compose::Reply(_) => tr("回复", "Reply"),
            Compose::Edit(..) => tr("保存", "Save"),
        };
        let field = self.comments.field.clone()?;
        let blank = field.read(cx).text.trim().is_empty();
        Some(div().flex().flex_col().gap(px(6.))
            .child(Textarea::new("comment-input").focused(field.read(cx).is_focused(window)).child(field.clone()))
            .child(div().flex().justify_end().gap(px(4.))
                .child(Button::ghost("cancel-comment").sized(ButtonSize::Xs).label(tr("取消", "Cancel"))
                    .on_click(cx.listener(|e, _, _, cx| { e.comments.compose = None; e.comments.field = None; e.comments.field_sub = None; cx.notify(); })))
                .child(Button::primary("submit-comment").sized(ButtonSize::Xs).label(label).disabled(blank)
                    .on_click(cx.listener(move |e, _, _, cx| { let text = field.read(cx).text.clone(); e.submit_comment(&text, cx); }))))
            .into_any_element())
    }
}

#[cfg(target_os = "ios")]
impl Editor {
    #[cfg(feature = "mobile-qa")]
    pub(crate) fn preview_current_reply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.comments.selected.clone() {
            self.begin_comment(Compose::Reply(id), "", window, cx);
        }
    }

    fn native_comments(&self, cx: &App) -> String {
        use serde_json::json;
        let own = author(false);
        let context = self.comments.context;
        let pending = self.unread_replies(cx);
        let threads = self.threads_in_view().into_iter()
            .filter(|thread| context.is_none_or(|block| self.thread_in_context(thread, block)))
            .map(|thread| json!({
            "id": thread.id, "quote": quote(thread.anchor), "resolved": thread.resolved,
            "locatable": thread.anchor.iter().any(|anchor| self.anchor_reveal(anchor).is_some()),
            "messages": thread.messages.into_iter().map(|item| {
                let mine = own.as_deref() == Some(item.author);
                json!({"id": item.id, "text": item.text, "time": item.time, "mine": mine, "edited": item.edited,
                    "unread": pending.contains(item.id), "new_reply": pending.contains(item.id) || self.comments.viewed.contains(item.id),
                    "author": if mine { tr("你","You") } else { tr("协作者","Collaborator") }})
            }).collect::<Vec<_>>(),
        })).collect::<Vec<_>>();
        let compose = match &self.comments.compose {
            Some(Compose::New(anchor)) => Some(json!({"quote": quote(anchor), "title": tr("添加批注", "Add annotation")})),
            Some(Compose::Reply(id)) => threads.iter().find(|t| t["id"].as_str() == Some(id.as_str()))
                .map(|t| json!({"quote": t["quote"], "title": tr("回复批注","Reply to annotation"), "thread": id})),
            _ => None,
        };
        let source = context.and_then(|block| self.marker_bounds(block)).map(|bounds| {
            [f32::from(bounds.center().x), f32::from(bounds.center().y)]
        });
        let board = self.open_board_block().and_then(|id| self.core.kind_of(id)).map(object_name);
        let new_label = if board.is_some() { tr("添加画板批注", "Add board annotation") } else { tr("添加全文批注", "Add document annotation") };
        json!({"serial": self.comments.serial, "current": self.comments.selected, "writable": self.can_comment(cx),
            "new_quote": board,
            "threads": threads, "compose": compose, "contextual": context.is_some(), "source": source, "resolved": self.comments.resolved,
            "labels": {
                "all":tr("全部批注","All annotations"), "title":tr("批注","Annotations"), "active":tr("当前","Current"), "resolved":tr("已归档","Archived"),
                "new":new_label, "none":tr("暂无当前批注","No current annotations"), "new_reply":tr("新回复","New reply"), "none_resolved":tr("暂无已归档批注","No archived annotations"),
                "close":tr("关闭批注","Close annotations"), "add":tr("添加","Add"), "reply_title":tr("回复批注","Reply to annotation"), "edit_title":tr("编辑批注","Edit annotation"), "edit_reply":tr("编辑回复","Edit reply"), "reply_input":tr("输入回复","Write a reply"), "cancel":tr("取消","Cancel"), "reply":tr("回复","Reply"),
                "edit":tr("编辑","Edit"), "delete":tr("删除","Delete"), "resolve":tr("归档","Archive"),
                "reopen":tr("恢复批注","Restore annotation"), "jump":tr("定位原文","Locate in document"),
                "input":tr("输入批注","Write an annotation"), "save":tr("保存","Save"), "edited":tr("已编辑","Edited"),
            }}).to_string()
    }

    fn present_native_comments(&mut self, cx: &App) {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        self.comments.serial = NEXT.fetch_add(1, Ordering::Relaxed);
        let json = self.native_comments(cx);
        if let Ok(value) = std::ffi::CString::new(json.as_str()) {
            self.comments.published = json;
            self.dismiss_touch_menu();
            unsafe { fei_ios_present_comments(value.as_ptr()); }
        }
    }

    pub(super) fn publish_native_comments(&mut self, window: &mut Window, cx: &App) {
        if !self.comments.open { return; }
        if self.comments.context.is_some() && self.comments.compose.is_none() { self.comments.restore_native = 0; return; }
        if self.comments.restore_native > 0 {
            self.comments.restore_native -= 1;
            if self.comments.restore_native > 0 && self.comments.context.is_some_and(|group| self.marker_bounds(group).is_none()) {
                window.request_animation_frame();
                return;
            }
            self.comments.restore_native = 0;
            self.present_native_comments(cx);
            return;
        }
        let json = self.native_comments(cx);
        if self.comments.published == json { return; }
        if let Ok(value) = std::ffi::CString::new(json.as_str()) {
            self.comments.published = json;
            unsafe { fei_ios_update_comments(value.as_ptr()); }
        }
    }

    pub(crate) fn native_comment_action(&mut self, serial: u64, data: &str, window: &mut Window, cx: &mut Context<Self>) {
        if !self.comments.open || self.comments.serial != serial { return; }
        #[derive(serde::Deserialize)]
        struct Request { action: String, thread: Option<String>, message: Option<String>, text: Option<String> }
        let Ok(request) = serde_json::from_str::<Request>(data) else { return; };
        match request.action.as_str() {
            "read-reply" => { if let Some(message) = request.message { self.read_reply(&message, cx); } }
            "close" => { self.close_comments(window, cx); return; }
            "jump" => {
                self.close_comments(window, cx);
                if let Some(id) = request.thread {
                    let started = std::time::Instant::now();
                    self.select_comment(id.clone(), cx);
                    self.comments.located = Some((id, started));
                    cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(std::time::Duration::from_secs(3)).await;
                        let _ = this.update(cx, |ed, cx| {
                            if ed.comments.located.as_ref().is_some_and(|(_, time)| *time == started) {
                                ed.comments.located = None;
                                cx.notify();
                            }
                        });
                    }).detach();
                }
                self.comments.selected = None;
                return;
            }
            "all" => {
                self.comments.context = None;
                cx.notify();
            }
            "filter" if self.comments.context.is_none() => {
                self.comments.resolved = request.text.as_deref() == Some("resolved");
                self.comments.selected = None;
                cx.notify();
            }
            "select" => {
                if let Some(id) = request.thread {
                    let context = self.comments.context;
                    let valid = self.threads_in_view().iter().any(|thread| {
                        thread.id == id && context.map_or(thread.resolved == self.comments.resolved, |block| self.thread_in_context(thread, block))
                    });
                    if valid { self.switch_comment(id, cx); }
                }
            }
            _ if !self.can_comment(cx) => return,
            "new" => {
                if !matches!(self.comments.compose, Some(Compose::New(_))) {
                    let anchor = self.open_board_block().and_then(|id| self.block_anchor(id)).into_iter().collect();
                    self.comments.compose = Some(Compose::New(anchor));
                }
                self.submit_comment(request.text.as_deref().unwrap_or(""), cx);
            }
            "cancel" => {
                if self.comments.context.is_some() && self.comments.selected.is_none() {
                    self.close_comments(window, cx);
                } else { self.comments.compose = None; cx.notify(); }
            }
            action => {
                let Some(id) = request.thread else { return; };
                let threads = self.threads_in_view();
                let Some(thread) = threads.iter().find(|thread| thread.id == id) else { return; };
                let resolved = thread.resolved;
                match action {
                    "resolve" => self.resolve_comment(id, !resolved, window, cx),
                    "reply" if !resolved => {
                        self.comments.compose = Some(Compose::Reply(id));
                        self.submit_comment(request.text.as_deref().unwrap_or(""), cx);
                    }
                    "edit" | "delete" if !resolved => {
                        let Some(message) = request.message else { return; };
                        let own = author(false);
                        if !thread.messages.iter().any(|item| item.id == message && Some(item.author) == own.as_deref()) { return; }
                        if action == "edit" {
                            self.comments.compose = Some(Compose::Edit(id, message));
                            self.submit_comment(request.text.as_deref().unwrap_or(""), cx);
                        } else { self.store_comment(Some(id), Change::Delete { message }, cx); }
                    }
                    _ => {}
                }
            }
        }
        self.publish_native_comments(window, cx);
    }
}

#[cfg(target_os = "ios")]
unsafe extern "C" {
    fn fei_ios_dismiss_comments(serial: u64);
    fn fei_ios_present_comments(json: *const std::ffi::c_char);
    fn fei_ios_update_comments(json: *const std::ffi::c_char);
}
