//! The header "…" menu: how the document is seen (page width, then the 阅读模式 and 打字机模式
//! switches, 专注模式, then 显示引用列表 and 窗口保持在最前), find & replace, move, pin, 新建子文档, 在新窗口中打开, duplicate,
//! 下载为 PDF / Markdown, 复制为 Markdown, 打印, document info, 版本历史, 历史评论, delete, 快捷键.

#[cfg(all(target_family = "wasm", feature = "web-sync"))]
use crate::theme::Theme;
#[cfg(all(target_family = "wasm", feature = "web-sync"))]
mod items;

use crate::app::Workspace;
use crate::settings::display_title;
use crate::store::PageWidth;
use crate::design::{MenuItem, MenuSeparator, Popover, Switch, menu};
use crate::design::Pointer;
use crate::ui::TipExt;
use gpui::{prelude::FluentBuilder, *};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DocSub {
    Theme,
    Width,
    Download,
}

const MENU_W: f32 = crate::design::menu_w::MD;
/// The menu's padding (`design::menu`): a submenu's first item sits this far below its top.
const PAD: f32 = menu::PAD;
const MENU_GAP: f32 = 6.;

thread_local! {
    /// Where the rows with a submenu were last painted, so the submenu levels with its row wherever
    /// the row is: no counting rows and dividers above it, and right after the menu scrolls.
    static ROWS: std::cell::RefCell<std::collections::HashMap<&'static str, Bounds<Pixels>>> = Default::default();
}

/// What a page's 「…」 holds, by what the page is: each kind its own list, nothing in it that the
/// page can't do. How the page is seen comes first (页宽, then the 阅读模式, 显示引用列表 and
/// 窗口保持在最前 switches: the user's order, 2026-11-25; 打字机模式 and 专注模式, a document's only, after 阅读模式),
/// then what is done to it.
#[derive(Clone, Copy, PartialEq)]
enum Item { Width, Theme, Read, Typewriter, ParagraphFocus, Focus, Refs, OnTop, Find, IndentAll, Move, Pin, Star, Child, Window, Copy, Convert, Share, CopyLink, AnnotationMarkers, Download, CopyMd, CopyPath, CopyRel, Print, Info, History, SyncHistory, Comments, Delete, Shortcuts, Rule, FeishuOpen, FeishuSync }

/// The page open: a document, one with a 画板 opened in its place, a 画板 file, a 数据库 file.
#[derive(Clone, Copy, PartialEq)]
enum Page { Doc, Board, BoardFile, Table }

fn items(page: Page, child: bool) -> Vec<Item> {
    use Item::*;
    let print: &[Item] = if crate::printing::SUPPORTED { &[Print, Rule] } else { &[] };
    let child: &[Item] = if child { &[Child] } else { &[] };
    let top: &[Item] = if crate::on_top::SUPPORTED { &[OnTop] } else { &[] };
    let top_rule: &[Item] = if crate::on_top::SUPPORTED { &[OnTop, Rule] } else { &[] };
    let list: Vec<&[Item]> = match page {
        // 在新窗口中打开 where the sidebar row's menu has it: after 新建子文档, before 创建副本
        Page::Doc => vec![&[Width, Theme, Read, Typewriter, ParagraphFocus, Focus, Refs], top, &[Rule, Find, IndentAll, Rule, Move, Pin, Star, Rule], child, &[Window, Copy, Convert, Share, CopyLink, AnnotationMarkers, Download, CopyMd, CopyPath, CopyRel, Rule], print, &[Info, History, SyncHistory, Comments, Rule, Delete, Rule, Shortcuts]],
        // a board isn't the page: no page width, no find in its text, its own shortcut help (`?`)
        Page::Board => vec![&[Read, Refs], top, &[Rule, Move, Pin, Star, Rule], child, &[Window, Copy, Download, CopyMd, CopyPath, CopyRel, Rule], print, &[Info, History, Rule, Delete]],
        // a board file: no Markdown, no reading mode or references either
        Page::BoardFile => vec![top_rule, &[Move, Pin, Star, Rule, Window, Copy, Share, CopyLink, Download, CopyPath, CopyRel, Rule], print, &[Info, History, Rule, Delete]],
        // a 数据库 file: the file's own things; finding, exporting and copying are the table's (its bar)
        Page::Table => vec![top_rule, &[Move, Pin, Star, Rule, Window, Copy, Download, CopyPath, CopyRel, Rule, History, Rule, Delete]],
    };
    // the web has one window (gpui_web): no 在新窗口中打开; nor a path another program can open (copy_path)
    list.concat().into_iter()
        .filter(|i| !(cfg!(target_family = "wasm") && matches!(i, Window | CopyPath | CopyRel)))
        .filter(|i| !(crate::FEI_NOTES && cfg!(target_os = "macos") && *i == IndentAll))
        .collect()
}

/// Records where the row `key` is painted (a submenu's row).
fn record_row(key: &'static str) -> impl IntoElement {
    canvas(move |b, _, _| ROWS.with(|m| { m.borrow_mut().insert(key, b); }), |_, _, _, _| {}).absolute().inset_0()
}

/// The top of the row `key` as last painted.
fn row_top(key: &'static str) -> Option<f32> { ROWS.with(|m| m.borrow().get(key).map(|b| f32::from(b.top()))) }

/// A row; one whose submenu is open stays lit (`open`).
fn menu_item(id: &'static str, ic: &'static str, label: impl Into<SharedString>, sub: bool, open: bool) -> MenuItem {
    MenuItem::new(id).icon(ic).label(crate::settings::label(label.into())).submenu(sub).open(open)
}

/// 下载为's text-only items.
pub(crate) fn sub_item(id: &'static str, label: &'static str) -> MenuItem {
    MenuItem::new(id).label(crate::settings::label(label))
}

fn divider() -> MenuSeparator { MenuSeparator::new() }

/// `f` on this window's workspace, for what a component calls without a view at hand (a keyboard
/// menu's `close`: `Popover::keyboard`).
pub(crate) fn on_ws(cx: &Context<Workspace>, f: impl Fn(&mut Workspace, &mut Context<Workspace>) + 'static) -> impl Fn(&mut Window, &mut App) + 'static {
    let ws = cx.entity().downgrade();
    move |_, cx| { let _ = ws.update(cx, |w, cx| f(w, cx)); }
}

pub(crate) fn export_title(board: bool) -> &'static str {
    if board { crate::settings::tr("导出画板", "Export board") }
    else { crate::settings::tr("导出文档", "Export document") }
}

pub(crate) fn export_format_label(markdown: bool) -> &'static str {
    if markdown { crate::settings::tr("导出为 Markdown", "Export as Markdown") }
    else { crate::settings::tr("导出为 PDF", "Export as PDF") }
}

pub(crate) fn theme_choices() -> Vec<(Option<crate::model::DocumentTheme>, String)> {
    let mut choices = vec![(None, crate::settings::tr("跟随默认", "Use default").into())];
    choices.extend(crate::themes::themes().iter().filter_map(|theme| {
        Some((Some(crate::model::DocumentTheme::parse(&theme.id)?), theme.name().to_owned()))
    }));
    choices
}

impl Workspace {
    pub(crate) fn can_set_document_theme(&self, cx: &App) -> bool {
        if !crate::FEI_NOTES || self.view != crate::app::View::Doc || self.preview.is_some()
            || self.editor.as_ref().is_none_or(|ed| { let ed = ed.read(cx); ed.read_only || ed.board_open() || ed.table_open() })
        { return false; }
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        if self.library_switching || self.is_shared() && (crate::cloud_sync::shared::editing_paused(&self.store, cx)
            || !self.sharing_access(cx).is_some_and(crate::cloud_sync::shared::Access::can_write)) { return false; }
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        if self.current.as_ref().zip(self.editor.as_ref()).is_none_or(|(id, ed)| !crate::browser_sync::can_edit(id, &ed.read(cx).core.doc)) { return false; }
        true
    }

    pub(crate) fn set_document_theme(&mut self, choice: Option<crate::model::DocumentTheme>, cx: &mut Context<Self>) {
        if !self.can_set_document_theme(cx) { return; }
        if let Some(ed) = &self.editor {
            ed.update(cx, |e, cx| {
                e.handoff_theme = None;
                if e.core.set_document_theme(choice) {
                    cx.emit(crate::editor::view::EditorEvent::Changed);
                }
                e.refresh_theme();
                cx.notify();
            });
        }
        self.close_doc_menu(cx);
    }


    fn writing_mode_items(&self, cx: &Context<Self>) -> [MenuItem; 2] {
        [
            MenuItem::new("dm-typewriter").editor_icon("valign-middle").label(crate::settings::tr("打字机模式", "Typewriter Mode"))
                .switch(crate::settings::typewriter())
                .on_click(cx.listener(|w, _, _, cx| { w.close_doc_menu(cx); w.toggle_typewriter(cx); })),
            MenuItem::new("dm-paragraph-focus").icon("text-search").label(crate::settings::tr("段落聚焦", "Paragraph Focus"))
                .switch(crate::settings::paragraph_focus())
                .on_click(cx.listener(|w, _, _, cx| { w.close_doc_menu(cx); w.toggle_paragraph_focus(cx); })),
        ]
    }

    pub(crate) fn close_doc_menu(&mut self, cx: &mut Context<Self>) {
        self.doc_menu = false;
        self.doc_sub = None;
        cx.notify();
    }

    pub fn set_page_width(&mut self, width: PageWidth, cx: &mut Context<Self>) {
        let Some(id) = self.current.clone() else { return };
        let shared = crate::web_shared_route(&id);
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        if shared && crate::browser_sync::writable()
            && let Err(error) = crate::browser_sync::set_shared_page_width(&id, width) {
            self.show_toast_kind(crate::ui::ToastKind::Error, &error.to_string(), cx);
            return;
        }
        if let Some(e) = self.entries.edit().iter_mut().find(|e| e.id == id) {
            e.meta.width = width;
        }
        if !shared { let _ = self.store.set_width(&id, width); }
        if let Some(ed) = &self.editor {
            ed.update(cx, |e, cx| {
                e.page_width = width;
                cx.notify();
            });
        }
        cx.notify();
    }

    /// The document as it stands: the open editor's copy, or the file on disk.
    pub(crate) fn doc_of(&mut self, id: &str, cx: &mut Context<Self>) -> Option<crate::model::Document> {
        if self.current.as_deref() == Some(id) {
            self.flush(cx);
            return self.editor.as_ref().map(|ed| ed.read(cx).core.doc.clone());
        }
        self.store.load(id).ok()
    }

    /// 创建副本: "<标题> 副本", opened right away.
    pub fn duplicate_doc(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.store.is_session() || crate::WEB_LIBRARY { return self.duplicate_product_doc(id, window, cx); }
        self.close_doc_menu(cx);
        self.row_menu = None;
        self.copy_docs(&[id.to_string()], true, crate::settings::tr("创建副本", "Duplicate"), window, cx);
    }

    fn duplicate_product_doc(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        {
            if let Some(copies) = self.copy_web_entries(&[id.to_owned()], cx)
                && let Some(copy) = copies.first()
                && !crate::web_shared_route(id) { self.open(copy, window, cx); }
            return;
        }
        #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
        {
        let file_before = self.store.track_file_changes();
        self.close_doc_menu(cx);
        self.row_menu = None;
        if let Some(new) = self.copy_doc(id, cx) {
            self.entries.set(self.store.list());
            self.sort();
            self.open(&new, window, cx);
            #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
            if self.is_shared() { self.publish_shared_folder_change(cx); }
        }
        self.remember_files(file_before, crate::settings::tr("创建副本", "Duplicate"));
        cx.notify();
        }
    }

    /// 转换为 Markdown / 转换为 Quiet 文档 (#312): asks first, listing it,
    /// when the other format cannot keep something.
    pub fn ask_convert(&mut self, id: &str, markdown: bool, window: &mut Window, cx: &mut Context<Self>) {
        if crate::FEI_NOTES || self.is_shared() { return; }
        self.close_doc_menu(cx);
        self.row_menu = None;
        if self.current.as_deref() == Some(id) {
            let retry = id.to_string();
            if !self.save_before(cx, move |w, window, cx| w.ask_convert(&retry, markdown, window, cx)) { return; }
        }
        if !self.document_peers(id, window, cx).is_empty() {
            self.show_toast_kind(crate::ui::ToastKind::Error, crate::settings::tr("请先关闭正在编辑这篇文档的其他窗口，再转换", "Close the other windows editing this document first, then convert it"), cx);
            return;
        }
        // (Markdown's front matter goes over as the page's 属性.)
        let losses = if !markdown { vec![] } else {
            match self.store.load(id) {
                Ok(doc) => crate::markdown::losses(&doc),
                Err(e) => return self.convert_failed(&e, cx),
            }
        };
        if losses.is_empty() { return self.convert_doc(id, markdown, window, cx); }
        self.confirm = Some(crate::app::Confirm::Convert { id: id.to_string(), markdown, losses });
        cx.notify();
    }

    /// The conversion itself; the open document is reopened in its new format.
    pub(crate) fn convert_doc(&mut self, id: &str, markdown: bool, window: &mut Window, cx: &mut Context<Self>) {
        if crate::FEI_NOTES || self.is_shared() { return; }
        if self.store.file_task_busy() || self.file_history.busy || self.tree_writes_pending() { return; }
        let open = self.current.as_deref() == Some(id);
        if open {
            let retry = id.to_string();
            if !self.save_before(cx, move |w, window, cx| w.convert_doc(&retry, markdown, window, cx)) { return; }
        }
        if let Err(e) = self.store.convert(id, markdown) { return self.convert_failed(&e, cx); }
        if open {
            self.save_task = None;
            self.unsaved = false;
            self.current = None;
            self.editor = None;
            self.editor_sub = None;
        }
        let (entries, trash) = (self.store.list(), self.store.list_trash());
        self.sync_peers(cx, &entries, Some(&trash));
        self.entries.set(entries);
        self.trash = trash;
        self.sort();
        if open {
            let view = self.view;
            self.open(id, window, cx);
            self.view = view;
        }
        let warnings = self.store.take_warnings();
        if warnings.is_empty() { self.show_toast(if markdown { crate::settings::tr("已转换为 Markdown", "Converted to Markdown") } else { crate::settings::tr("已转换为 Quiet 文档", "Converted to a Quiet document") }, cx); }
        else { self.show_toast_kind(crate::ui::ToastKind::Error, &warnings.iter().map(|s| crate::settings::diagnostic(s)).collect::<Vec<_>>().join(crate::settings::tr("；", "; ")), cx); }
        cx.notify();
    }

    fn convert_failed(&mut self, e: &anyhow::Error, cx: &mut Context<Self>) {
        let msg = crate::localized_format!("转换失败：{}", "Could not convert document: {}", crate::settings::diagnostic(&e.to_string()));
        self.show_toast_kind(crate::ui::ToastKind::Error, &msg, cx);
        self.status = crate::app::SaveStatus::Failed(msg);
        cx.notify();
    }

    /// 创建副本 of each of `ids` ("<标题> 副本", beside it; a folder with
    /// everything in it, `Store::duplicate`), written off the window's thread
    /// as 删除 is: the copies show when they are on disk, from the list read
    /// back, one step of 撤销 (`label`) for them all. 上层优先: what a picked
    /// folder holds is copied once, with it. `open`: the copy is opened then.
    pub(crate) fn copy_docs(&mut self, ids: &[String], open: bool, label: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        if self.store.file_task_busy() || self.file_history.busy { return; }
        let later = ids.to_vec();
        if self.after_tree_writes(move |w, window, cx| w.copy_docs(&later, open, label, window, cx)) { return; }
        // What is copied is what is on disk: the open document and the 数据库 are written first.
        crate::table::flush_all(cx);
        let retry = ids.to_vec();
        if !self.save_before(cx, move |w, window, cx| w.copy_docs(&retry, open, label, window, cx)) { return; }
        if self.store.is_session() || crate::WEB_LIBRARY {
            let picked = crate::tree::Tree::new(&self.entries).outermost(ids);
            #[cfg(all(target_family = "wasm", feature = "web-sync"))]
            let copies = self.copy_web_entries(&picked, cx).unwrap_or_default();
            #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
            let copies = {
                let journal = self.store.track_file_changes();
                let copies: Vec<_> = picked.iter().filter_map(|id| self.copy_doc(id, cx)).collect();
                self.entries.set(self.store.list());
                self.sort();
                self.sync_sub_pages(cx);
                self.remember_files(journal, label);
                #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
                if self.is_shared() && !copies.is_empty() { self.publish_shared_folder_change(cx); }
                copies
            };
            self.batch = None;
            self.row_menu = None;
            if open && let [copy] = &copies[..] { self.open(copy, window, cx); }
            cx.notify();
            return;
        }
        let ids = crate::tree::Tree::new(&self.entries).outermost(ids);
        let current = self.current.clone().zip(self.editor.as_ref().map(|e| e.read(cx).core.doc.title.text.clone()));
        let mut writers: Vec<(String, u64, crate::store::Store, Vec<(String, String)>)> = vec![];
        for id in ids.iter().filter(|id| crate::shared_store::top_of_row(id).is_none()) {
            // the editor's title for the open document: the list may not have caught up with it
            let title = match &current { Some((c, t)) if c == id => t.clone(), _ => self.entries.iter().find(|e| &e.id == id).map(|e| e.title.clone()).unwrap_or_default() };
            let job = (id.clone(), crate::localized_format!("{} 副本", "{} copy", display_title(&title)));
            let Some(key) = self.store.top_of(id) else { continue };
            match writers.iter_mut().find(|(k, _, _, _)| *k == key) {
                Some((_, _, _, v)) => v.push(job),
                // with the window's count of writes: the window's library takes the writer over afterwards
                None => if let Some((k, n, w)) = self.store.writers(std::slice::from_ref(&key)).pop() { writers.push((k, n, w, vec![job])); },
            }
        }
        if writers.is_empty() { return; }
        let Some(task_guard) = self.store.begin_file_task() else { return };
        let keys = self.sidebar_keys(window, cx);
        let task = cx.background_executor().spawn(async move {
            let (mut made, mut errors, mut changes, mut listed) = (vec![], vec![], vec![], vec![]);
            for (key, n, mut writer, jobs) in writers {
                let journal = writer.track_file_changes();
                for (id, title) in jobs {
                    match writer.duplicate(&id, &title) {
                        Ok(new) => made.push(new),
                        Err(e) => errors.push(crate::localized_format!("创建副本失败：{}", "Could not duplicate document: {}", crate::settings::diagnostic(&e.to_string()))),
                    }
                }
                errors.extend(writer.take_warnings().iter().map(|s| crate::settings::diagnostic(s)));
                let list = writer.list();
                changes.extend(journal.take());
                listed.push((key, n, writer, list));
            }
            (made, errors, changes, listed)
        });
        self.batch = None;
        self.row_menu = None;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let (made, errors, changes, listed) = task.await;
            let _ = this.update_in(cx, move |w, window, cx| {
                let mut entries = None;
                // the window's library takes the writer over (as a move's or an undo's): the copy opens
                // from its row at once, not only after the library is next read
                for (key, n, writer, list) in listed { entries = Some(w.store.adopt_written(&key, n, writer, list)); }
                if let Some(entries) = entries {
                    w.sync_peers(cx, &entries, None);
                    w.entries.set(entries);
                    w.sort();
                }
                w.remember_file_changes(changes, label);
                w.sync_sub_pages(cx);
                if !errors.is_empty() {
                    let msg = errors.join("；");
                    w.show_toast_kind(crate::ui::ToastKind::Error, &msg, cx);
                    w.status = crate::app::SaveStatus::Failed(msg);
                }
                // the copy is on disk and the window's: the task is over, so opening it (`save_before`) isn't held back
                drop(task_guard);
                if open && let [new] = &made[..] { w.reveal_in_tree(new); w.open_beside(new, keys, window, cx); }
                cx.notify();
            });
        }).detach();
    }

    /// Write "<标题> 副本" of `id` to the library; the caller refreshes the list.
    #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
    pub(crate) fn copy_doc(&mut self, id: &str, cx: &mut Context<Self>) -> Option<String> {
        if crate::web_shared_route(id) { return None; }
        let entry = self.entries.iter().find(|e| e.id == id);
        let row = self.row_of(id);
        let parent = self.entries.iter().find(|e| e.id == row).filter(|e| !e.meta.local()).and_then(|e| e.meta.parent.clone());
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        if self.is_shared() {
            use crate::cloud_sync::shared;
            let room = self.current_room(cx)?;
            let items = crate::tree::Tree::new(&self.entries).subtree(&room.scope.note);
            if !room.scope.folder || id == room.scope.note || !items.iter().any(|item| item == id)
                || !parent.as_ref().is_some_and(|parent| items.contains(parent))
                || !entry.is_some_and(|e| e.meta.folder.is_none() && !e.meta.database && e.meta.kind != crate::store::DocKind::Table)
                || !self.sharing_access(cx).is_some_and(shared::Access::can_write)
                || shared::editing_paused(&self.store, cx) { return None; }
        }
        if entry.is_some_and(|e| e.meta.folder.is_some()) { return self.copy_folder(id, cx); }
        let destination = if self.is_shared() { parent.as_deref() } else { None };
        let mut doc = self.doc_of(id, cx)?;
        let title = crate::localized_format!("{} 副本", "{} copy", display_title(&doc.title.text));
        doc.title = crate::model::RichText::plain(title);
        let width = self.entries.iter().find(|e| e.id == id).map(|e| e.meta.width).unwrap_or_default();
        // A Markdown file copies as Markdown, into the library even from a 本机文件.
        // A 画板 copies as a 画板.
        let board = self.entries.iter().find(|e| e.id == id).filter(|e| e.meta.kind == crate::store::DocKind::Board)
            .map(|_| doc.blocks.iter().find_map(|b| match &b.kind { crate::model::BlockKind::Board(bd) => Some(bd.clone()), _ => None }).unwrap_or_default());
        let table = self.entries.iter().any(|e| e.id == id && e.meta.kind == crate::store::DocKind::Table);
        if table { crate::table::flush_all(cx); }
        let made = if table { self.store.duplicate(id, &doc.title.text) }
            else if let Some(board) = board { self.store.create_board_in(&doc.title.text, &board, destination) }
            else if self.store.is_markdown(id) { let front = self.store.front_matter_of(id); self.store.create_markdown_in(&doc, &front, destination) }
            else { self.store.create_from_in(&doc, destination) };
        match made {
            Ok(new) => {
                let _ = self.store.set_width(&new, width);
                // A document with children is copied alone, beside its folder.
                if !self.is_shared() && let Some(parent) = parent { let _ = self.store.set_parent(&new, Some(&parent)); }
                Some(new)
            }
            Err(e) => {
                self.status = crate::app::SaveStatus::Failed(crate::localized_format!("创建副本失败：{}", "Could not duplicate document: {}", crate::settings::diagnostic(&e.to_string())));
                None
            }
        }
    }

    #[cfg(any(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync")))]
    pub(crate) fn recover_cloud_version(&mut self, id: String, cx: &mut Context<Self>) {
        self.close_doc_menu(cx);
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        let available = crate::cloud_sync::versions(self.store.root(), &id, cx);
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        let available = crate::browser_sync::cloud_versions(&id);
        let versions = match available {
            Ok(versions) if !versions.is_empty() => versions,
            Ok(_) => {
                self.show_toast(crate::settings::tr("暂无 iCloud 历史版本", "No iCloud versions yet"), cx);
                return;
            }
            Err(error) => {
                self.status = crate::app::SaveStatus::Failed(error.to_string());
                return;
            }
        };
        self.confirm = Some(crate::app::Confirm::CloudVersions { id, versions, selected: None });
        cx.notify();
    }

    #[cfg(any(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync")))]
    pub(crate) fn restore_cloud_version(&mut self, id: &str, sequence: i64, window: &mut Window, cx: &mut Context<Self>) {
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        let made = {
            if !self.flush(cx) { return; }
            crate::browser_sync::restore_cloud_version(id, sequence)
        };
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        let made = crate::cloud_sync::version(self.store.root(), id, sequence, cx).and_then(|(mut doc, front)| {
            let title = crate::localized_format!("{} · 恢复副本", "{} · recovered", display_title(&doc.title.text));
            doc.title = crate::model::RichText::plain(title);
            if self.store.is_markdown(id) { self.store.create_markdown(&doc, &front) }
            else { self.store.create_from(&doc) }
        });
        match made {
            Ok(new) => {
                self.entries.set(self.store.list());
                self.sort();
                self.open(&new, window, cx);
            }
            Err(error) => { self.status = crate::app::SaveStatus::Failed(error.to_string()); }
        }
    }

    #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
    fn copy_to_local_library(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_shared() { return; }
        self.close_doc_menu(cx);
        if !self.flush(cx) { return; }
        #[cfg(target_os = "ios")]
        let source = self.store.root().to_path_buf();
        #[cfg(target_os = "ios")]
        let lease = crate::store::Store::session_lease(&source);
        cx.spawn_in(window, async move |this, cx| {
            let result = cx.background_executor().spawn(async move {
                #[cfg(target_os = "ios")]
                { let _lease = lease; crate::cloud_restore::copy_note_to_local(&source,&id) }
                #[cfg(not(target_os = "ios"))]
                crate::cloud_restore::copy_note_to_local(&id)
            }).await;
            let _ = this.update_in(cx, |w, _, cx| match result {
                Ok(_) => w.show_toast(crate::settings::tr("已复制到本机文档库。可在 iCloud 同步设置中切换到本机。",
                    "Copied to your local library. Switch to it in iCloud Sync settings."), cx),
                Err(error) => w.show_toast_kind(crate::ui::ToastKind::Error, &crate::settings::diagnostic(&error.to_string()), cx),
            });
        }).detach();
    }

    /// 查找和替换 (also ⌘F / ⌘⇧H).
    pub fn find_in_doc(&mut self, replace: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.close_doc_menu(cx);
        // the document's text is hidden under an open board
        if self.editor.as_ref().is_some_and(|e| e.read(cx).board_open()) { return; }
        if let Some(ed) = &self.editor {
            ed.update(cx, |e, cx| {
                if e.personal_database {
                    if !replace { e.database_navigation_tool("find", window, cx); }
                    return;
                }
                #[cfg(not(target_os = "ios"))]
                if !replace && e.find_in_table(window, cx) { return; }
                e.open_find(replace, window, cx);
            });
        }
    }

    #[cfg(all(target_family = "wasm", feature = "web-sync"))]
    fn render_web_doc_menu(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        use items::{Item, Page, items};
        use crate::settings::{text, tr};
        let Some(entry) = self.current.as_ref().and_then(|id| self.entries.iter().find(|entry| &entry.id == id)) else { return vec![]; };
        let editor = self.editor.as_ref().map(|ed| ed.read(cx));
        let page = editor.map_or(Page::Doc, |ed| {
            if ed.table_file { Page::Table } else if ed.board_file { Page::BoardFile } else if ed.board_open() { Page::Board } else { Page::Doc }
        });
        let shared = crate::web_shared_route(&entry.id);
        let manageable = self.store.can_manage(&entry.id);
        let readonly = editor.is_some_and(|ed| ed.read_only);
        let has_editor = editor.is_some();
        let refs_editable = crate::browser_sync::reference_target(entry).is_some();
        let width = (page == Page::Doc && (shared || manageable)).then(|| editor.map_or(entry.meta.width, |ed| ed.page_width));
        let show_width = width.is_some() && self.doc_sub == Some(DocSub::Width);
        let show_download = self.doc_sub == Some(DocSub::Download);
        let reading_toggle = !crate::settings::feishu() && self.web_can_switch_shared_mode(cx);
        let cloud_history = !shared && page == Page::Doc && crate::browser_sync::cloud_cached()
            && (manageable || crate::browser_sync::cloud_read_only());
        let history = matches!(page, Page::Doc | Page::Table)
            && if shared { !readonly && crate::browser_sync::can_use_history(&entry.id) } else { manageable };
        let mut share_actions = if shared { self.web_share_actions(entry, false, cx) } else { vec![] };
        let sub = |target| cx.listener(move |w, hovered: &bool, _, cx| {
            if *hovered && w.doc_sub != target { w.doc_sub = target; cx.notify(); }
        });
        let action = |id, icon, label| menu_item(id, icon, label, false, false).on_hover(sub(None));
        let mut rows: Vec<AnyElement> = vec![];
        let mut rule = false;
        let child = manageable && !shared && self.takes_children(&entry.id);
        for item in items(page, child, entry.meta.folder.is_none(), false) {
            let id = entry.id.clone();
            let mut group = vec![];
            match item {
                Item::Rule => { rule = true; continue; }
                Item::Width if width.is_some() => group.push(menu_item("dm-width", "page-width", text("页宽设置"), true, show_width)
                    .child(self.home.track("doc-menu-width")).on_hover(sub(Some(DocSub::Width)))
                    .on_click(cx.listener(|w, _, _, cx| { w.doc_sub = Some(DocSub::Width); cx.notify(); }))),
                Item::Read if reading_toggle => group.push(action("dm-shared-reading", "eye-open", tr("阅读模式", "Reading mode"))
                    .switch(self.reading()).on_click(cx.listener(|w, _, window, cx| w.set_mode(!w.reading(), window, cx)))),
                Item::WritingModes if self.writing_modes_available(cx) => {
                    group.extend(self.writing_mode_items(cx));
                }
                Item::Refs if refs_editable => {
                    let shown = !entry.meta.refs_hidden;
                    group.push(action("dm-refs", "list", text("显示引用列表")).switch(shown)
                        .on_click(cx.listener(move |w, _, _, cx| w.ask_refs(!shown, cx))));
                }
                Item::Find => group.push(action("dm-find", "text-search", if readonly { tr("查找", "Find") } else { tr("查找和替换", "Find and replace") })
                    .on_click(cx.listener(|w, _, window, cx| w.find_in_doc(false, window, cx)))),
                Item::Move if shared => {
                    if !share_actions.is_empty() && std::mem::take(&mut rule) && !rows.is_empty() { rows.push(divider().into_any_element()); }
                    rows.append(&mut share_actions);
                    if self.can_view_block_authors(cx) {
                        rows.push(action("dm-block-authors", "shared-document", self.block_author_action_label())
                            .child(self.home.track("doc-menu-block-authors"))
                            .on_click(cx.listener(|w, _, _, cx| {
                                w.close_doc_menu(cx);
                                w.toggle_block_authors(cx);
                            })).into_any_element());
                    }
                    continue;
                }
                Item::Move if manageable => group.push(action("dm-move", "folder-input", text("移动到"))
                    .on_click(cx.listener(move |w, _, window, cx| { w.close_doc_menu(cx); w.open_move(vec![id.clone()], window, cx); }))),
                Item::Pin if manageable && !shared => {
                    let (icon, label) = if entry.meta.pinned { ("pin-off", text("从“置顶”移除")) } else { ("pin", text("添加到“置顶”")) };
                    group.push(action("dm-pin", icon, label).on_click(cx.listener(move |w, _, _, cx| { w.toggle_pin(&id, cx); w.close_doc_menu(cx); })));
                }
                Item::Star if manageable && !shared => {
                    let (icon, label) = if entry.meta.starred > 0 { ("star-off", text("取消收藏")) } else { ("star", text("添加到收藏")) };
                    group.push(action("dm-star", icon, label).on_click(cx.listener(move |w, _, _, cx| w.toggle_star(&id, cx))));
                }
                Item::Copy if manageable && !shared => group.push(action("dm-copy", "copy", text("创建副本"))
                    .on_click(cx.listener(move |w, _, window, cx| w.duplicate_doc(&id, window, cx)))),
                Item::Child if child => group.push(action("dm-child", "plus", tr("新建子文档", "New child page"))
                    .on_click(cx.listener(move |w, _, window, cx| { w.close_doc_menu(cx); w.new_child(&id, window, cx); }))),
                Item::Download if !shared || page == Page::Doc => {
                    group.push(menu_item("dm-download", "export", text("下载为"), true, show_download)
                        .child(self.home.track("doc-menu-download")).on_hover(sub(Some(DocSub::Download)))
                        .on_click(cx.listener(|w, _, _, cx| { w.doc_sub = Some(DocSub::Download); cx.notify(); })));
                    if !shared {
                        if crate::browser_sync::cloud_connected() {
                            let object = id.clone();
                            group.push(action("dm-copy-object-link", "copy", tr("复制链接", "Copy Link"))
                                .on_click(cx.listener(move |w, _, _, cx| { w.close_doc_menu(cx); crate::browser_sync::copy_object_link(&object); })));
                        }
                        group.push(action("dm-recovery", "export", tr("导出恢复副本", "Export recovery copy"))
                            .on_click(cx.listener(|w, _, _, cx| { w.close_doc_menu(cx); crate::browser_sync::action("recovery"); })));
                    }
                }
                Item::CopyMd if has_editor => group.push(action("dm-copy-md", "doc-md", text("复制为 Markdown"))
                    .on_click(cx.listener(|w, _, _, cx| {
                        w.close_doc_menu(cx);
                        if let Some(ed) = w.editor.clone() {
                            ed.update(cx, |ed, cx| ed.copy_markdown(cx));
                            w.show_toast(text("已复制为 Markdown"), cx);
                        }
                    }))),
                Item::Print => group.push(action("dm-print", "printer", text("打印"))
                    .on_click(cx.listener(move |w, _, _, cx| w.print_web_document(&id, cx)))),
                Item::Info => group.push(action("dm-info", "info", text("文档信息"))
                    .on_click(cx.listener(|w, _, window, cx| w.open_doc_info(window, cx)))),
                Item::History => {
                    if history {
                        let target = id.clone();
                        group.push(action("dm-history", "restore", tr("版本历史", "Version history"))
                            .on_click(cx.listener(move |w, _, window, cx| w.open_history(&target, window, cx))));
                    }
                    if cloud_history {
                        group.push(action("dm-sync-history", "restore", tr("iCloud 历史版本", "iCloud Version History"))
                            .on_click(cx.listener(move |w, _, _, cx| w.recover_cloud_version(id.clone(), cx))));
                    }
                }
                Item::Delete if manageable && !shared => group.push(action("dm-delete", "bin", text("删除"))
                    .text_color(Theme::danger()).on_click(cx.listener(move |w, _, _, cx| w.ask_delete(&id, cx)))),
                Item::Shortcuts => group.push(action("dm-shortcuts", "keyboard", text("快捷键"))
                    .on_click(cx.listener(|w, _, _, cx| { w.close_doc_menu(cx); w.shortcuts = true; cx.notify(); }))),
                _ => {}
            }
            if item == Item::Width && self.can_set_document_theme(cx) {
                group.push(menu_item("dm-theme", "type", tr("文档主题", "Document theme"), true, self.doc_sub == Some(DocSub::Theme))
                    .child(self.home.track("doc-menu-theme")).on_hover(sub(Some(DocSub::Theme)))
                    .on_click(cx.listener(|w, _, _, cx| { w.doc_sub = Some(DocSub::Theme); cx.notify(); })));
            }
            if group.is_empty() { continue; }
            if std::mem::take(&mut rule) && !rows.is_empty() { rows.push(divider().into_any_element()); }
            rows.extend(group.into_iter().map(IntoElement::into_any_element));
        }

        let scrolled = window.use_keyed_state("web-doc-menu-scroll", cx, |_, _| ScrollHandle::new()).read(cx).clone();
        let sub_bounds = self.doc_sub_bounds.clone();
        sub_bounds.set(None);
        let menu_w = self.doc_menu_w.clone();
        let record_w = menu_w.clone();
        let menu = Popover::new("doc-menu").menu().min_w(px(menu::width_for_font(MENU_W)))
            .child(canvas(move |b, _, _| record_w.set(Some(f32::from(b.size.width))), |_, _, _, _| {}).absolute().inset_0())
            .on_mouse_down_out(cx.listener(move |w, ev: &MouseDownEvent, _, cx| {
                if sub_bounds.get().is_none_or(|b| !b.contains(&ev.position)) { w.close_doc_menu(cx); }
            }))
            .children(rows);
        let anchor = self.more_btn_bounds.get();
        let right = anchor.map_or(window.viewport_size().width - px(8.), |b| b.right());
        let top = anchor.map_or(px(crate::ui::navigation_height(crate::ui::web_compact())), |b| b.bottom() + px(MENU_GAP));
        let pos = point(right, top);
        let mut out = vec![deferred(anchored().anchor(Anchor::TopRight).position(pos)
            .snap_to_window_with_margin(px(menu::EDGE))
            .child(menu.fit(crate::design::room(pos, Anchor::TopRight)).scroll(&scrolled)))
            .with_priority(2).into_any_element()];
        let submenu = if let Some(width) = width.filter(|_| show_width) {
            self.home.anchor("doc-menu-width").map(|row| (row.top() - px(PAD), self.width_panel(width, cx).into_any_element()))
        } else if self.doc_sub == Some(DocSub::Theme) && self.can_set_document_theme(cx) {
            self.home.anchor("doc-menu-theme").map(|row| (row.top() - px(PAD), self.document_theme_panel(cx).into_any_element()))
        } else if show_download && let Some(row) = self.home.anchor("doc-menu-download") {
            let (markdown, xml) = (entry.id.clone(), entry.id.clone());
            Some((row.top() - px(PAD), Popover::new("dm-download-menu").menu().min_w(px(152.))
                .when(page == Page::Doc, |d| d.child(sub_item("dm-md", "Markdown").on_click(cx.listener(move |w, _, _, cx| w.open_export_md(&markdown, cx)))))
                .child(sub_item("dm-xml", "DocxXML").on_click(cx.listener(move |w, _, _, cx| w.download_docxml(&xml, cx))))
                .into_any_element()))
        } else { None };
        if let Some((y, panel)) = submenu {
            let record = self.doc_sub_bounds.clone();
            let panel = div().relative().child(panel).child(canvas(move |b, _, _| record.set(Some(b)), |_, _, _, _| {}).absolute().inset_0());
            out.push(deferred(anchored().anchor(Anchor::TopRight).position(point(right - px(menu_w.get().unwrap_or_else(|| menu::width_for_font(MENU_W)) + 4.), y))
                .snap_to_window_with_margin(px(8.)).child(panel)).with_priority(2).into_any_element());
        }
        out
    }

    fn render_product_doc_menu(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if !self.doc_menu {
            return vec![];
        }
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        if crate::WEB_LIBRARY { return self.render_web_doc_menu(window, cx); }
        let Some(id) = self.current.clone() else { return vec![] };
        let entry = self.entries.iter().find(|e| e.id == id);
        let shared = self.is_shared();
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        let editable = !shared || (self.sharing_access(cx).is_some_and(crate::cloud_sync::shared::Access::can_write)
            && !crate::cloud_sync::shared::editing_paused(&self.store,cx));
        #[cfg(not(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync")))]
        let editable = true;
        let movable = !shared;
        #[cfg(all(target_os = "macos", feature = "cloudkit-sync"))]
        let movable = movable || editable && self.current_room(cx).is_some_and(|room| room.scope.folder);
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        let show_share = !shared && !crate::cloud_restore::local_only() && entry.is_some_and(|entry| !entry.meta.local());
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        let show_local_copy = show_share && !self.is_shared() && crate::cloud_trial::available();
        let pinned = entry.is_some_and(|e| e.meta.pinned);
        let starred = entry.is_some_and(|e| e.meta.starred > 0);
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        let (pinned,starred) = if shared {
            self.shared_child_marks(&id,cx).map(|(pin,star)| (pin,star>0))
                .or_else(|| self.shared_entries(cx).into_iter().find(|entry| entry.id == id).map(|entry| (entry.meta.pinned,entry.meta.starred>0)))
                .unwrap_or((pinned,starred))
        } else { (pinned,starred) };
        let width = entry.map(|e| e.meta.width).unwrap_or_default();
        let on_top = self.on_top;
        let refs_shown = !entry.is_some_and(|e| e.meta.refs_hidden);
        // An open board isn't the page: no page width, find in its text or
        // editor shortcuts; a standalone board file has no Markdown or
        // references either
        let (board, board_file) = self.editor.as_ref().map_or((false, false), |e| { let e = e.read(cx); (e.board_open(), e.board_file) });
        let database = self.editor.as_ref().is_some_and(|e| e.read(cx).personal_database);
        let export_database = self.editor.as_ref().is_some_and(|e| {
            let e = e.read(cx);
            e.personal_database && !e.database_locked && !e.preview
        });
        let reading = self.reading();
        let allow_theme = !database && self.can_set_document_theme(cx);
        let sub = self.doc_sub;
        let hover_sub = |s: Option<DocSub>| {
            cx.listener(move |w: &mut Workspace, hovered: &bool, _, cx| {
                if *hovered && w.doc_sub != s {
                    w.doc_sub = s;
                    cx.notify();
                }
            })
        };
        let sub_bounds = self.doc_sub_bounds.clone();
        // The menu follows its longest translation (#225); its rendered width
        // (from the previous frame — a submenu only opens after one) places
        // the submenus that open to its left.
        let menu_w_record = self.doc_menu_w.clone();
        let menu_w = move || {
            let record = menu_w_record.clone();
            canvas(move |b, _, _| record.set(Some(f32::from(b.size.width))), |_, _, _, _| {}).absolute().inset_0()
        };
        let (pin_id, star_id, mv_id, del_id, dup_id, print_id) = (id.clone(), id.clone(), id.clone(), id.clone(), id.clone(), id.clone());
        let rename = id.clone();
        // 新建子文档 (#357): under a document of the library.
        let child = !reading && !board_file && !database && self.takes_children(&id);
        let child_id = id.clone();
        let marker_setting = self.editor.as_ref().filter(|ed| ed.read(cx).comments_available() && !database && !board);
        let menu = Popover::new("doc-menu")
            .menu()
            .min_w(px(menu::width_for_font(MENU_W)))
            .child(menu_w())
            .on_mouse_down_out(cx.listener(move |w, ev: &MouseDownEvent, _, cx| {
                if sub_bounds.get().is_none_or(|b| !b.contains(&ev.position)) {
                    w.close_doc_menu(cx);
                }
            }))
            .when(!database && !board, |d| d.child(
                menu_item("dm-width", "page-width", crate::settings::text("页宽设置"), true, sub == Some(DocSub::Width))
                    .child(self.home.track("doc-menu-width"))
                    .on_hover(hover_sub(Some(DocSub::Width))),
            ))
            .when(allow_theme, |d| d.child(
                menu_item("dm-theme", "type", crate::settings::tr("文档主题", "Document theme"), true, sub == Some(DocSub::Theme))
                    .child(self.home.track("doc-menu-theme")).on_hover(hover_sub(Some(DocSub::Theme)))
                    .on_click(cx.listener(|w, _, _, cx| { w.doc_sub = Some(DocSub::Theme); cx.notify(); })),
            ))
            .when(self.writing_modes_available(cx), |d| d.children(self.writing_mode_items(cx)))
            // (a board file has no reading mode or references)
            .when(!crate::FEI_NOTES && !board_file && editable, |d| d.child(
                menu_item("dm-read", "eye-open", crate::settings::text("阅读模式"), false, false)
                    .switch(reading)
                    .on_hover(hover_sub(None))
                    .on_click(cx.listener(move |w, _, window, cx| {
                        #[cfg(target_os = "ios")]
                        w.close_doc_menu(cx);
                        w.set_mode(!reading, window, cx);
                    })),
            ).child(
                menu_item("dm-refs", "list", crate::settings::text("显示引用列表"), false, false)
                    .switch(refs_shown)
                    .on_hover(hover_sub(None))
                    .on_click(cx.listener(move |w, _, _, cx| {
                        #[cfg(target_os = "ios")]
                        w.close_doc_menu(cx);
                        w.ask_refs(!refs_shown, cx);
                    })),
            ))
            .when(crate::on_top::SUPPORTED, |d| d.child(
                menu_item("dm-on-top", crate::on_top::ICON, crate::settings::tr("窗口保持在最前", "Keep Window on Top"), false, false)
                    .description(crate::settings::tr("窗口会一直显示在其他应用的窗口之上", "Keep this window above other apps"))
                    .switch(self.on_top)
                    .on_hover(hover_sub(None))
                    .on_click(cx.listener(|w, _, window, cx| w.set_on_top(!w.on_top, window, cx))),
            ))
            .when(crate::on_top::SUPPORTED || !board || !board_file && editable, |d| d.child(divider()))
            .when(!board, |d| d.child(
                menu_item("dm-find", "text-search", if editable && !reading { crate::settings::text("查找和替换") } else { crate::settings::tr("查找", "Find") }, false, false)
                    .on_hover(hover_sub(None))
                    .on_click(cx.listener(|w, _, window, cx| w.find_in_doc(false, window, cx))),
            )
            .child(divider()))
            .when(movable && !reading, |d| d.child(
                menu_item("dm-move", "folder-input", crate::settings::text("移动到"), false, false)
                    .when(cfg!(feature = "devtools"), |d| d.relative().child(self.home.track("qa-document-move")))
                    .on_hover(hover_sub(None))
                    .on_click(cx.listener(move |w, _, window, cx| {
                        w.close_doc_menu(cx);
                        if !w.reading() { w.open_move(vec![mv_id.clone()], window, cx); }
                    })),
            ))
            .when(shared && editable && !reading, |d| d.child(
                menu_item("dm-rename", "square-pen", crate::settings::tr("重命名", "Rename"), false, false)
                    .on_hover(hover_sub(None)).on_click(cx.listener(move |w, _, window, cx| {
                        w.close_doc_menu(cx);
                        if !w.reading() { w.start_rename(&rename,window,cx); }
                    })),
            ))
            .child(
                menu_item(
                    "dm-pin",
                    if pinned { "pin-off" } else { "pin" },
                    if pinned { crate::settings::text("从“置顶”移除") } else { crate::settings::text("添加到“置顶”") },
                    false,
                    false,
                )
                .on_hover(hover_sub(None))
                .on_click(cx.listener(move |w, _, _, cx| {
                    #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
                    if w.is_shared() && w.shared_list_room(&pin_id,cx).is_some() {
                        w.toggle_shared_organization(&pin_id,true,cx);
                        w.close_doc_menu(cx);
                        return;
                    }
                    w.toggle_pin(&pin_id, cx);
                    w.close_doc_menu(cx);
                })),
            )
            .child(
                menu_item("dm-star", if starred { "star-off" } else { "star" }, if starred { crate::settings::text("取消收藏") } else { crate::settings::text("添加到收藏") }, false, false)
                    .on_hover(hover_sub(None))
                    .on_click(cx.listener(move |w, _, _, cx| {
                        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
                        if w.is_shared() && w.shared_list_room(&star_id,cx).is_some() {
                            w.toggle_shared_organization(&star_id,false,cx);
                            w.close_doc_menu(cx);
                            return;
                        }
                        w.toggle_star(&star_id, cx);
                    })),
            )
            .child(divider())
            .when(child, |d| d.child(
                menu_item("dm-child", "plus", crate::settings::tr("新建子文档", "New child page"), false, false)
                    .on_hover(hover_sub(None))
                    .on_click(cx.listener(move |w, _, window, cx| { w.close_doc_menu(cx); if !w.reading() { w.new_child(&child_id, window, cx); } })),
            ))
            .when(!shared, |d| d.child(
                menu_item("dm-copy", "copy", crate::settings::text("创建副本"), false, false)
                    .on_hover(hover_sub(None))
                    .on_click(cx.listener(move |w, _, window, cx| w.duplicate_doc(&dup_id, window, cx))),
            ))
            .children({
                #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
                {
                    let note = id.clone();
                    show_local_copy.then(|| menu_item("dm-copy-local", "copy", crate::settings::tr("复制到本机文档库", "Copy to Local Library"), false, false)
                        .on_hover(hover_sub(None)).on_click(cx.listener(move |w, _, window, cx| w.copy_to_local_library(note.clone(), window, cx))))
                }
                #[cfg(not(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync")))]
                { None::<MenuItem> }
            })
            .children({
                #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
                {
                    let note = id.clone();
                    (show_share && (!database || self.personal_row_can_share(&note, cx))).then(|| {
                        menu_item("dm-create-share", "share", if board_file { crate::settings::tr("共享画板", "Share board") } else { crate::settings::tr("共享文档", "Share document") }, false, false)
                            .on_hover(hover_sub(None))
                            .on_click(cx.listener(move |w, _, window, cx| {
                                w.close_doc_menu(cx);
                                w.create_shared_note(&note, window, cx);
                            }))
                    })
                }
                #[cfg(not(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync")))]
                { None::<MenuItem> }
            })
            .children({
                #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
                {
                    let target = id.clone();
                    self.object_link_available(cx).then(|| menu_item("dm-copy-object-link", "copy",
                        crate::settings::tr("复制链接", "Copy Link"), false, false)
                        .on_hover(hover_sub(None))
                        .on_click(cx.listener(move |w, _, _, cx| w.copy_object_link(&target, None, !w.is_shared(), cx))))
                }
                #[cfg(not(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync")))]
                { None::<MenuItem> }
            })
            .when(self.can_view_block_authors(cx), |d| d.child(
                menu_item("dm-block-authors", "shared-document", crate::settings::tr("显示作者", "Show Authors"), false, false)
                    .child(Switch::new(self.showing_block_authors()))
                    .child(self.home.track("doc-menu-block-authors"))
                    .on_hover(hover_sub(None))
                    .on_click(cx.listener(|w, _, _, cx| {
                        w.close_doc_menu(cx);
                        w.toggle_block_authors(cx);
                    })),
            ))
            .children(marker_setting
                .map(|ed| {
                    let visible = ed.read(cx).comment_markers_visible();
                    menu_item("dm-comment-markers", "message-square", crate::settings::tr("显示批注", "Show annotations"), false, false)
                        .child(Switch::new(visible)).on_hover(hover_sub(None))
                        .on_click(cx.listener(move |w, _, window, cx| {
                            w.close_doc_menu(cx);
                            if let Some(ed) = &w.editor { ed.update(cx, |e, cx| e.set_comment_markers_visible(!visible, window, cx)); }
                        }))
                }))
            .when(!database || export_database, |d| d.child(
                menu_item("dm-download", "export",
                    if database { crate::settings::tr("导出数据表", "Export database") } else if crate::FEI_NOTES { export_title(board_file) } else { crate::settings::text("下载为") },
                    true, sub == Some(DocSub::Download))
                    .child(self.home.track("doc-menu-download"))
                    .on_hover(hover_sub(Some(DocSub::Download))),
            ))
            .when(!database && !board_file, |d| d.child(
                menu_item("dm-copy-md", "doc-md", crate::settings::text("复制为 Markdown"), false, false)
                    .on_hover(hover_sub(None))
                    .on_click(cx.listener(|w, _, _, cx| {
                        w.close_doc_menu(cx);
                        if let Some(ed) = w.editor.clone() {
                            ed.update(cx, |e, cx| e.copy_markdown(cx));
                            w.show_toast(crate::settings::text("已复制为 Markdown"), cx);
                        }
                    })),
            ))
            .child(divider())
            .when(!(cfg!(target_os = "macos") && crate::FEI_NOTES) && crate::printing::SUPPORTED, |d| d.child(
                menu_item("dm-print", "printer", crate::settings::text("打印"), false, false)
                    .on_hover(hover_sub(None))
                    .on_click(cx.listener(move |w, _, window, cx| w.print_doc(&print_id, window, cx))),
            ).child(divider()))
            .child(
                menu_item("dm-info", "info", crate::settings::text("文档信息"), false, false)
                    .on_hover(hover_sub(None))
                    .on_click(cx.listener(|w, _, window, cx| w.open_doc_info(window, cx))),
            )
            .when(editable, |d| d.child(
                menu_item("dm-history", "restore", crate::settings::tr("版本历史", "Version history"), false, false)
                    .on_hover(hover_sub(None))
                    .on_click(cx.listener(|w, _, window, cx| {
                        w.close_doc_menu(cx);
                        if let Some(id) = w.current.clone() { w.open_history(&id, window, cx) }
                    })),
            ))
            .children({
                #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
                {
                    let note = id.clone();
                    (!board_file && editable && !crate::cloud_restore::local_only()).then(|| {
                        menu_item("dm-sync-history", "restore", crate::settings::tr("iCloud 历史版本", "iCloud Version History"), false, false)
                            .on_hover(hover_sub(None))
                            .on_click(cx.listener(move |w, _, _, cx| w.recover_cloud_version(note.clone(), cx)))
                    })
                }
                #[cfg(not(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync")))]
                { None::<MenuItem> }
            })
            .child(divider())
            // (a board file has no reading mode or references)
            .when(!crate::FEI_NOTES && !board_file && editable, |d| d.child(
                menu_item("dm-read", "eye-open", crate::settings::text("阅读模式"), false, false)
                    .child(Switch::new(reading))
                    .on_hover(hover_sub(None))
                    .on_click(cx.listener(move |w, _, window, cx| {
                        w.close_doc_menu(cx);
                        w.set_mode(!reading, window, cx);
                    })),
            ).child(
                menu_item("dm-refs", "list", crate::settings::text("显示引用列表"), false, false)
                    .child(Switch::new(refs_shown))
                    .on_hover(hover_sub(None))
                    .on_click(cx.listener(move |w, _, _, cx| {
                        w.close_doc_menu(cx);
                        w.ask_refs(!refs_shown, cx);
                    })),
            ))
            .when(crate::on_top::SUPPORTED, |d| d.child(
                menu_item("dm-on-top", crate::on_top::ICON, crate::settings::tr("窗口保持在最前", "Keep Window on Top"), false, false)
                    .child(Switch::new(on_top))
                    .tip_right(crate::settings::tr("窗口会一直显示在其他应用的窗口之上", "Stays above other apps' windows"), None)
                    .on_hover(hover_sub(None))
                    .on_click(cx.listener(move |w, _, window, cx| {
                        w.close_doc_menu(cx);
                        w.set_on_top(!on_top, window, cx);
                    })),
            ))
            .when(!shared && !reading && (!board_file || crate::on_top::SUPPORTED), |d| d.child(divider()))
            .when(!shared && !reading, |d| d.child(
                menu_item("dm-delete", "bin", crate::settings::text("删除"), false, false)
                    .on_hover(hover_sub(None))
                    .on_click(cx.listener(move |w, _, _, cx| { if !w.reading() { w.ask_delete(&del_id, cx); } })),
            ))
            // (a board has its own shortcut help, `?`)
            .when(!database && !board, |d| d.child(divider())
            .child(
                menu_item("dm-shortcuts", "keyboard", crate::settings::text("快捷键"), false, false)
                    .on_hover(hover_sub(None))
                    .on_click(cx.listener(|w, _, _, cx| {
                        w.close_doc_menu(cx);
                        w.shortcuts = true;
                        cx.notify();
                    })),
            ));
        let vw = window.viewport_size().width;
        let btn = self.more_btn_bounds.get();
        let right = btn.map_or(vw - px(120.), |b| b.right());
        let menu_top = btn.map_or(px(60.), |b| b.bottom() + px(MENU_GAP));
        let mut out = vec![
            deferred(anchored().anchor(Anchor::TopRight).position(point(right, menu_top))
                .child(menu.fit(crate::design::room(point(right, menu_top), Anchor::TopRight))))
                .with_priority(2)
                .into_any_element(),
        ];
        // Submenus open to the left, 4px from the menu, level with their item.
        let sub_at = point(right - px(self.doc_menu_w.get().unwrap_or_else(|| menu::width_for_font(MENU_W)) + 4.), px(0.));
        let record = self.doc_sub_bounds.clone();
        record.set(None);
        let recorder = move || {
            let record = record.clone();
            canvas(move |b, _, _| record.set(Some(b)), |_, _, _, _| {}).absolute().inset_0()
        };
        // the items and dividers above a submenu's item that aren't shown
        let sub_el = match sub {
            Some(DocSub::Theme) if !allow_theme => None,
            Some(DocSub::Theme) => self.home.anchor("doc-menu-theme").map(|row| (row.top() - px(PAD), self.document_theme_panel(cx).child(recorder()).into_any_element())),
            Some(DocSub::Width) => self.home.anchor("doc-menu-width").map(|row| (row.top() - px(PAD), self.width_panel(width, cx).child(recorder()).into_any_element())),
            Some(DocSub::Download) => self.home.anchor("doc-menu-download").map(|row| (
                row.top() - px(PAD),
                {
                    let pdf = id.clone();
                    Popover::new("dm-download-menu")
                        .menu()
                        .min_w(px(130.))
                        .child(recorder())
                        .when(export_database, |d| d.children([
                            ("dm-csv", "csv", crate::settings::text("导出为 CSV")),
                            ("dm-table-md", "md", export_format_label(true)),
                        ].into_iter().map(|(item, command, title)| sub_item(item, title).on_click(cx.listener(move |w, _, window, cx| {
                            w.close_doc_menu(cx);
                            if let Some(ed) = &w.editor { ed.update(cx, |e, cx| e.database_navigation_tool(command, window, cx)); }
                        })))))
                        .when(!database && crate::printing::SUPPORTED, |d| d.child(sub_item("dm-pdf", if crate::FEI_NOTES { export_format_label(false) } else { "PDF" }).on_click(cx.listener(move |w, _, window, cx| w.export_pdf(&pdf, window, cx)))))
                        .when(!database, |d| d.child(sub_item("dm-md", if crate::FEI_NOTES { export_format_label(true) } else { "Markdown" }).on_click(cx.listener(move |w, _, _, cx| w.open_export_md(&id, cx)))))
                        .into_any_element()
                },
            )),
            None => None,
        };
        if let Some((top, el)) = sub_el {
            out.push(
                deferred(anchored().anchor(Anchor::TopRight).position(point(sub_at.x, top)).snap_to_window_with_margin(px(8.)).child(el))
                    .with_priority(2)
                    .into_any_element(),
            );
        }
        out
    }

    fn document_theme_panel(&self, cx: &mut Context<Self>) -> Popover {
        let current = self.editor.as_ref().and_then(|ed| ed.read(cx).core.doc.theme);
        Popover::new("dm-theme-menu").menu().min_w(px(150.))
            .children(theme_choices().into_iter().map(|(choice, title)| {
                MenuItem::new(choice.map_or("default", |theme| theme.id())).label(title).checked(current == choice)
                    .on_click(cx.listener(move |w, _, _, cx| w.set_document_theme(choice, cx)))
            }))
    }

    pub(crate) fn render_doc_menu(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if cfg!(target_os = "ios") || crate::WEB_LIBRARY || self.is_shared() {
            return self.render_product_doc_menu(window, cx);
        }
        if !self.doc_menu {
            return vec![];
        }
        let Some(id) = self.current.clone() else { return vec![] };
        let entry = self.entries.iter().find(|e| e.id == id);
        let pinned = entry.is_some_and(|e| e.meta.pinned);
        let starred = entry.is_some_and(|e| e.meta.starred > 0);
        let width = entry.map(|e| e.meta.width).unwrap_or_default();
        let refs_shown = !entry.is_some_and(|e| e.meta.refs_hidden);
        // which list the 「…」 shows (`items`)
        let page = self.editor.as_ref().map_or(Page::Doc, |e| { let e = e.read(cx); if e.table_file { Page::Table } else if e.board_file { Page::BoardFile } else if e.board_open() { Page::Board } else { Page::Doc } });
        let reading = self.reading();
        if crate::theme::compact(f32::from(window.viewport_size().width)) {
            return vec![self.render_doc_sheet(&id, (pinned, refs_shown, reading), (page != Page::Doc, matches!(page, Page::BoardFile | Page::Table)), window, cx)];
        }
        let typewriter = crate::settings::typewriter();
        let on_top = self.on_top;
        let focus = self.focus_mode.switch();
        let sub = self.doc_sub;
        let hover_sub = |s: Option<DocSub>| {
            crate::design::sub_hover(cx.listener(move |w: &mut Workspace, hovered: &bool, _, cx| {
                if *hovered && w.doc_sub != s {
                    w.doc_sub = s;
                    cx.notify();
                }
            }))
        };
        let sub_bounds = self.doc_sub_bounds.clone();
        let (pin_id, mv_id, del_id, dup_id, print_id) = (id.clone(), id.clone(), id.clone(), id.clone(), id.clone());
        // 新建子文档 (#357): under a document of the library.
        // not on iOS: child pages stay low-key there (the sheet below leaves it out too)
        let child = !reading && matches!(page, Page::Doc | Page::Board) && !cfg!(mobile) && self.takes_children(&id);
        let allow_theme = page == Page::Doc && self.can_set_document_theme(cx);
        let markers = self.editor.as_ref().filter(|e| e.read(cx).comments_available()).map(|e| e.read(cx).comment_markers_visible());
        let paragraph_focus = crate::settings::paragraph_focus();
        let writing = self.writing_modes_available(cx);
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        let share = !crate::cloud_restore::local_only() && entry.is_some_and(|entry| !entry.meta.local());
        #[cfg(not(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync")))]
        let share = false;
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        let link = self.object_link_available(cx);
        #[cfg(not(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync")))]
        let link = false;
        let mut list = items(page, child);
        list.retain(|item| match item {
            Item::Theme => allow_theme,
            Item::Convert => !crate::FEI_NOTES && !self.is_shared() && !reading,
            Item::Typewriter | Item::ParagraphFocus => writing,
            Item::Star => crate::FEI_NOTES,
            Item::Share | Item::SyncHistory => share,
            Item::CopyLink => link,
            Item::AnnotationMarkers => markers.is_some(),
            Item::CopyPath | Item::CopyRel => self.store.file_path(&id).is_some(),
            Item::Comments => !crate::FEI_NOTES,
            Item::Move | Item::Delete | Item::IndentAll => !reading,
            Item::Print => !(crate::FEI_NOTES && cfg!(target_os = "macos")),
            Item::Download if page == Page::Table => self.editor.as_ref().is_some_and(|e| {
                let e = e.read(cx);
                e.personal_database && !e.database_locked && !e.preview
            }),
            _ => true,
        });
        list.dedup_by(|a, b| *a == Item::Rule && *b == Item::Rule);
        // linked to Feishu (a folder synced with it, or 从飞书链接新建): 在飞书中打开, 立即同步, before 文档信息
        let feishu = entry.and_then(|e| e.meta.feishu.clone()).filter(|l| !l.url.is_empty() || !l.obj.is_empty());
        if feishu.is_some() && let Some(at) = list.iter().position(|i| *i == Item::Info) { list.splice(at..at, [Item::FeishuOpen, Item::FeishuSync, Item::Rule]); }
        let feishu_url = feishu.map(|l| l.url).unwrap_or_default();
        let feishu_doc = (self.store.top_of(&id).unwrap_or_default(), id.clone());
        let child_id = id.clone();
        let window_id = id.clone();
        // → opens a row's submenu from the keyboard, as the pointer resting on it does
        let open_sub = |s: DocSub| on_ws(cx, move |w, cx| { w.doc_sub = Some(s); cx.notify(); });
        let mut menu = Popover::new("doc-menu")
            .menu()
            .keyboard(on_ws(cx, |w, cx| w.close_doc_menu(cx)))
            .w(px(MENU_W))
            .on_mouse_down_out(cx.listener(move |w, ev: &MouseDownEvent, _, cx| {
                if sub_bounds.get().is_none_or(|b| !b.contains(&ev.position)) {
                    w.close_doc_menu(cx);
                }
            }));
        for item in &list {
            let (pin_id, mv_id, del_id, dup_id, print_id, child_id, window_id) = (pin_id.clone(), mv_id.clone(), del_id.clone(), dup_id.clone(), print_id.clone(), child_id.clone(), window_id.clone());
            menu = menu.child(match item {
                Item::Theme => menu_item("dm-theme", "type", crate::settings::tr("文档主题", "Document theme"), true, sub == Some(DocSub::Theme))
                    .child(record_row("dm-theme")).opens(open_sub(DocSub::Theme))
                    .on_hover(hover_sub(Some(DocSub::Theme))).into_any_element(),
                Item::ParagraphFocus => menu_item("dm-paragraph-focus", "text-search", crate::settings::tr("段落聚焦", "Paragraph Focus"), false, false)
                    .switch(paragraph_focus).on_hover(hover_sub(None))
                    .on_click(cx.listener(move |w, _, _, cx| w.set_paragraph_focus(!paragraph_focus, false, cx))).into_any_element(),
                Item::Star => {
                    let id = id.clone();
                    menu_item("dm-star", if starred { "star-off" } else { "star" }, if starred { crate::settings::text("取消收藏") } else { crate::settings::text("添加到收藏") }, false, false)
                        .on_hover(hover_sub(None)).on_click(cx.listener(move |w, _, _, cx| {
                            w.toggle_star(&id, cx);
                            w.close_doc_menu(cx);
                        })).into_any_element()
                }
                Item::Share => {
                    #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
                    {
                        let id = id.clone();
                        menu_item("dm-share", "share", crate::settings::tr("共享文档", "Share document"), false, false)
                            .on_hover(hover_sub(None)).on_click(cx.listener(move |w, _, window, cx| {
                                w.close_doc_menu(cx);
                                w.create_shared_note(&id, window, cx);
                            })).into_any_element()
                    }
                    #[cfg(not(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync")))]
                    div().into_any_element()
                }
                Item::CopyLink => {
                    #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
                    {
                        let id = id.clone();
                        menu_item("dm-copy-object-link", "copy", crate::settings::tr("复制链接", "Copy Link"), false, false)
                            .on_hover(hover_sub(None)).on_click(cx.listener(move |w, _, _, cx| {
                                w.copy_object_link(&id, None, true, cx);
                            })).into_any_element()
                    }
                    #[cfg(not(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync")))]
                    div().into_any_element()
                }
                Item::AnnotationMarkers => menu_item("dm-comment-markers", "message-square", crate::settings::tr("显示批注", "Show annotations"), false, false)
                    .switch(markers.unwrap_or(false)).on_hover(hover_sub(None)).on_click(cx.listener(move |w, _, window, cx| {
                        if let Some(editor) = &w.editor { editor.update(cx, |e, cx| e.set_comment_markers_visible(!markers.unwrap_or(false), window, cx)); }
                    })).into_any_element(),
                Item::SyncHistory => {
                    #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
                    {
                        let id = id.clone();
                        menu_item("dm-sync-history", "restore", crate::settings::tr("iCloud 历史版本", "iCloud Version History"), false, false)
                            .on_hover(hover_sub(None)).on_click(cx.listener(move |w, _, _, cx| w.recover_cloud_version(id.clone(), cx))).into_any_element()
                    }
                    #[cfg(not(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync")))]
                    div().into_any_element()
                }
                Item::Rule => divider().into_any_element(),
                Item::Width => menu_item("dm-width", "page-width", crate::settings::text("页宽设置"), true, sub == Some(DocSub::Width))
                    .child(record_row("dm-width"))
                    .opens(open_sub(DocSub::Width))
                    .on_hover(hover_sub(Some(DocSub::Width))).into_any_element(),
                // switch rows keep the menu open (`MenuItem::switch`): the click flips, nothing else
                Item::Read => menu_item("dm-read", "eye-open", crate::settings::text("阅读模式"), false, false)
                    .switch(reading)
                    .on_hover(hover_sub(None))
                    .on_click(cx.listener(move |w, _, window, cx| w.set_mode(!reading, window, cx))).into_any_element(),
                Item::Typewriter => menu_item("dm-typewriter", crate::typewriter::ICON, crate::settings::tr("打字机模式", "Typewriter Mode"), false, false)
                    .switch(typewriter)
                    .tip_right(crate::settings::tr("正在写的一行停在窗口中间", "Keeps the line you write in the middle"), Some(crate::shortcuts::hint("workspace::ToggleTypewriter", if cfg!(target_os = "macos") { "⌘ + Control + T" } else { "Alt + Shift + T" })))
                    .on_hover(hover_sub(None))
                    .on_click(cx.listener(move |w, _, _, cx| w.set_typewriter(!typewriter, false, cx))).into_any_element(),
                Item::Refs => menu_item("dm-refs", "list", crate::settings::text("显示引用列表"), false, false)
                    .switch(refs_shown)
                    .on_hover(hover_sub(None))
                    .on_click(cx.listener(move |w, _, _, cx| w.ask_refs(!refs_shown, cx))).into_any_element(),
                Item::OnTop => menu_item("dm-on-top", crate::on_top::ICON, crate::settings::tr("窗口保持在最前", "Keep Window on Top"), false, false)
                    .switch(on_top)
                    .tip_right(crate::settings::tr("窗口会一直显示在其他应用的窗口之上", "Stays above other apps' windows"), None)
                    .on_hover(hover_sub(None))
                    .on_click(cx.listener(move |w, _, window, cx| w.set_on_top(!on_top, window, cx))).into_any_element(),
                Item::Focus => menu_item("dm-focus", crate::focus::ICON, crate::settings::tr("专注模式", "Focus Mode"), false, false)
                    .switch(focus)
                    .tip_right(crate::settings::tr("只留正文，鼠标移到顶部可退出", "Just the page; point at the top to exit"), Some(crate::focus::hint()))
                    .on_hover(hover_sub(None))
                    .on_click(cx.listener(|w, _, _, cx| w.focus_switch(cx))).into_any_element(),
                Item::Find => menu_item("dm-find", "text-search", crate::settings::text("查找和替换"), false, false)
                    .on_hover(hover_sub(None))
                    .on_click(cx.listener(|w, _, window, cx| w.find_in_doc(false, window, cx))).into_any_element(),
                Item::Move => menu_item("dm-move", "folder-input", crate::settings::text("移动到"), false, false)
                    .on_hover(hover_sub(None))
                    .on_click(cx.listener(move |w, _, window, cx| {
                        w.close_doc_menu(cx);
                        w.open_move(vec![mv_id.clone()], window, cx);
                    })).into_any_element(),
                Item::Pin => menu_item("dm-pin", if pinned { "pin-off" } else { "pin" }, if pinned { crate::settings::text("从“置顶”移除") } else { crate::settings::text("添加到“置顶”") }, false, false)
                    .on_hover(hover_sub(None))
                    .on_click(cx.listener(move |w, _, _, cx| {
                        w.toggle_pin(&pin_id, cx);
                        w.close_doc_menu(cx);
                    })).into_any_element(),
                Item::Child => menu_item("dm-child", "plus", crate::settings::tr("新建子文档", "New child page"), false, false)
                    .on_hover(hover_sub(None))
                    .on_click(cx.listener(move |w, _, window, cx| { w.close_doc_menu(cx); w.new_child(&child_id, window, cx); })).into_any_element(),
                // as the sidebar row's: from a main window a window of its own, sized and with the sidebar as
                // this one; from a document's own window, the window showing it comes forward (`show_document`)
                Item::Window => menu_item("dm-window", "copy", crate::settings::text("在新窗口中打开"), false, false)
                    .on_hover(hover_sub(None))
                    .on_click(cx.listener(move |w, _, window, cx| {
                        w.close_doc_menu(cx);
                        let (id, opener, main) = (window_id.clone(), w.opener(window), w.frame == crate::quick_note::Frame::Main);
                        cx.defer(move |cx| if main { crate::quick_note::open_document(Some(id), opener, cx) } else { crate::quick_note::show_document(id, None, cx) });
                    })).into_any_element(),
                Item::Copy => menu_item("dm-copy", "copy", crate::settings::text("创建副本"), false, false)
                    .on_hover(hover_sub(None))
                    .on_click(cx.listener(move |w, _, window, cx| w.duplicate_doc(&dup_id, window, cx))).into_any_element(),
                Item::Download => menu_item("dm-download", "export", if page == Page::Table {
                    crate::settings::tr("导出数据表", "Export database")
                } else if crate::FEI_NOTES { export_title(page == Page::BoardFile) } else { crate::settings::text("下载为") }, true, sub == Some(DocSub::Download))
                    .child(record_row("dm-download"))
                    .opens(open_sub(DocSub::Download))
                    .on_hover(hover_sub(Some(DocSub::Download))).into_any_element(),
                Item::Convert => {
                    let id = print_id.clone();
                    let markdown = !self.store.is_markdown(&id);
                    menu_item("dm-convert", "doc-md", if markdown {
                        crate::settings::tr("转换为 Markdown", "Convert to Markdown")
                    } else {
                        crate::settings::tr("转换为 Quiet 文档", "Convert to Quiet document")
                    }, false, false).on_hover(hover_sub(None))
                      .on_click(cx.listener(move |w, _, window, cx| w.ask_convert(&id, markdown, window, cx))).into_any_element()
                }
                Item::CopyMd => menu_item("dm-copy-md", "doc-md", crate::settings::text("复制为 Markdown"), false, false)
                    .on_hover(hover_sub(None))
                    .on_click(cx.listener(|w, _, _, cx| {
                        w.close_doc_menu(cx);
                        if let Some(ed) = w.editor.clone() {
                            ed.update(cx, |e, cx| e.copy_markdown(cx));
                            w.show_toast(crate::settings::text("已复制为 Markdown"), cx);
                        }
                    })).into_any_element(),
                // 复制路径 / 复制相对路径 (#549), as the sidebar row's: the file, for an AI tool to open
                Item::CopyPath | Item::CopyRel => {
                    let (rel, id) = (*item == Item::CopyRel, print_id.clone());
                    let (key, label) = if rel { ("dm-copy-rel", crate::settings::tr("复制相对路径", "Copy Relative Path")) } else { ("dm-copy-path", crate::settings::tr("复制路径", "Copy Path")) };
                    menu_item(key, "copy", label, false, false)
                        .on_hover(hover_sub(None))
                        .on_click(cx.listener(move |w, _, _, cx| { w.close_doc_menu(cx); w.copy_path(&id, rel, cx); })).into_any_element()
                }
                Item::Print => menu_item("dm-print", "printer", crate::settings::text("打印"), false, false)
                    .on_hover(hover_sub(None))
                    .on_click(cx.listener(move |w, _, window, cx| w.print_doc(&print_id, window, cx))).into_any_element(),
                Item::IndentAll => menu_item("dm-indent-all", "indent-increase", crate::settings::text("全文首行缩进"), false, false)
                    .on_hover(hover_sub(None))
                    .on_click(cx.listener(|w, _, window, cx| {
                        w.close_doc_menu(cx);
                        if let Some(ed) = w.editor.clone() {
                            ed.update(cx, |e, cx| e.indent_all_paragraphs(window, cx));
                        }
                    })).into_any_element(),
                Item::FeishuOpen => { let url = feishu_url.clone(); menu_item("dm-feishu-open", "ft-link", crate::settings::tr("在飞书中打开", "Open in Feishu"), false, false)
                    .on_hover(hover_sub(None))
                    .on_click(cx.listener(move |w, _, _, cx| { w.close_doc_menu(cx); if !url.is_empty() { cx.open_url(&url) } })).into_any_element() }
                Item::FeishuSync => { let (top, doc) = feishu_doc.clone(); menu_item("dm-feishu-sync", "cloud", crate::settings::tr("立即同步", "Sync Now"), false, false)
                    .on_hover(hover_sub(None))
                    .on_click(cx.listener(move |w, _, _, cx| { w.close_doc_menu(cx); w.flush(cx); crate::feishu::Feishu::sync_doc(&top, &doc, cx); })).into_any_element() }
                Item::Info => menu_item("dm-info", "info", crate::settings::text("文档信息"), false, false)
                    .on_hover(hover_sub(None))
                    .on_click(cx.listener(|w, _, window, cx| w.open_doc_info(window, cx))).into_any_element(),
                Item::History => menu_item("dm-history", "restore", crate::settings::tr("版本历史", "Version history"), false, false)
                    .on_hover(hover_sub(None))
                    .on_click(cx.listener(|w, _, window, cx| {
                        w.close_doc_menu(cx);
                        if let Some(id) = w.current.clone() { w.open_history(&id, window, cx) }
                    })).into_any_element(),
                // 历史评论 (飞书's, right after 历史记录): the page's solved comments
                Item::Comments => menu_item("dm-comments", "comment", crate::settings::tr("历史评论", "Comment history"), false, false)
                    .on_hover(hover_sub(None))
                    .on_click(cx.listener(|w, _, _, cx| {
                        w.close_doc_menu(cx);
                        if let Some(ed) = w.editor.clone() { ed.update(cx, |e, cx| e.toggle_history(cx)); }
                    })).into_any_element(),
                Item::Delete => menu_item("dm-delete", "bin", crate::settings::text("删除"), false, false)
                    .on_hover(hover_sub(None))
                    .on_click(cx.listener(move |w, _, _, cx| w.ask_delete(&del_id, cx))).into_any_element(),
                Item::Shortcuts => menu_item("dm-shortcuts", "keyboard", crate::settings::text("快捷键"), false, false)
                    .on_hover(hover_sub(None))
                    .on_click(cx.listener(|w, _, _, cx| {
                        w.close_doc_menu(cx);
                        w.shortcuts = true;
                        cx.notify();
                    })).into_any_element(),
            });
        }
        // hung from the measured button; not yet measured: not drawn yet
        let Some(b) = self.more_btn_bounds.get() else { return vec![] };
        let (at, _) = crate::design::hang(b, crate::design::Align::End, None);
        let (right, menu_top) = (at.x, at.y);
        let mut out = vec![
            deferred(anchored().anchor(Anchor::TopRight).position(point(right, menu_top)).child(menu.fit(crate::design::room(point(right, menu_top), Anchor::TopRight))))
                .with_priority(2)
                .into_any_element(),
        ];
        // Submenus open to the left, 4px from the menu, level with their item; on the right when
        // the left has no room (`design::beside`).
        let record = self.doc_sub_bounds.clone();
        record.set(None);
        let recorder = move || {
            let record = record.clone();
            canvas(move |b, _, _| record.set(Some(b)), |_, _, _, _| {}).absolute().inset_0()
        };
        let ws = cx.entity().downgrade();
        let shut_sub = move || { let ws = ws.clone(); move |_: &mut Window, cx: &mut App| { let _ = ws.update(cx, |w, cx| { w.doc_sub = None; cx.notify(); }); } };
        let sub_el = match sub {
            Some(DocSub::Theme) if allow_theme => row_top("dm-theme").map(|top| (top - PAD,
                self.document_theme_panel(cx).submenu().keyboard(shut_sub()).child(recorder()).into_any_element())),
            Some(DocSub::Theme) => None,
            // each levels its first item with its row, where the row was last painted
            Some(DocSub::Width) => row_top("dm-width").map(|top| (top - PAD, self.width_panel(width, cx).submenu().keyboard(shut_sub()).child(recorder()).into_any_element())),
            // Level the submenu's first item with 下载为.
            Some(DocSub::Download) => row_top("dm-download").map(|top| (
                top - PAD,
                {
                    let pdf = id.clone();
                    Popover::new("dm-download-menu")
                        .menu().submenu().keyboard(shut_sub()).w(px(crate::design::menu_w::SM)).child(recorder())
                        .when(page == Page::Table, |d| d
                            .child(sub_item("dm-export-csv", "CSV").on_click(cx.listener(|w, _, window, cx| {
                                w.close_doc_menu(cx);
                                if let Some(e) = &w.editor { e.update(cx, |e, cx| e.database_navigation_tool("csv", window, cx)); }
                            })))
                            .child(sub_item("dm-export-markdown", "Markdown").on_click(cx.listener(|w, _, window, cx| {
                                w.close_doc_menu(cx);
                                if let Some(e) = &w.editor { e.update(cx, |e, cx| e.database_navigation_tool("md", window, cx)); }
                            }))))
                        .when(page != Page::Table, |d| d
                            .when(crate::printing::SUPPORTED, |d| d.child(sub_item("dm-pdf", export_format_label(false)).on_click(cx.listener(move |w, _, window, cx| w.export_pdf(&pdf, window, cx)))))
                            .when(page != Page::BoardFile, |d| d.child(sub_item("dm-md", export_format_label(true)).on_click(cx.listener(move |w, _, _, cx| w.open_export_md(&id, cx))))))
                        .into_any_element()
                },
            )),
            None => None,
        };
        if let Some((top, el)) = sub_el {
            out.push(
                deferred(crate::design::beside(Bounds::new(point(right - px(MENU_W), px(top)), size(px(MENU_W), px(0.))), 4., true).child(el))
                    .with_priority(2)
                    .into_any_element(),
            );
        }
        out
    }

    /// A phone's "…": as iOS presents more actions, a sheet up from the
    /// bottom edge (it scrolls on a short screen) instead of a tall menu off
    /// the button. The everyday four (置顶, 收藏, 查找, 移动到) are tiles on top,
    /// the rest grouped rows, 删除 red and last; 页宽设置 (a phone's page is
    /// its width), 打印 and 快捷键 (no keyboard) aren't offered.
    fn render_doc_sheet(&self, id: &str, (pinned, refs_shown, reading): (bool, bool, bool), (board, board_file): (bool, bool), window: &Window, cx: &mut Context<Self>) -> AnyElement {
        use crate::design::{color, icon, R};
        let t = crate::settings::text;
        let tile = |tid: &'static str, glyph: &'static str, label: SharedString, on: bool| {
            div().id(tid).flex_1().min_w_0().h(px(72.)).flex().flex_col().items_center().justify_center().gap(px(6.))
                .rounded(px(R)).bg(color::muted()).cursor_pointer().active(|s| s.bg(color::accent()))
                .child(icon(glyph, 22., if on { color::primary() } else { color::foreground() }))
                .child(div().max_w_full().px(px(4.)).truncate().text_size(px(13.)).text_color(color::foreground()).child(label))
        };
        let row = |rid: &'static str, glyph: &'static str, label: SharedString, danger: bool| {
            let fg = if danger { color::destructive() } else { color::foreground() };
            div().id(rid).h(px(48.)).px(px(16.)).flex().items_center().gap(px(12.)).cursor_pointer().active(|s| s.bg(color::accent()))
                .child(icon(glyph, 22., fg))
                .child(div().flex_1().min_w_0().truncate().text_size(px(17.)).text_color(fg).child(label))
        };
        let card = |rows: Vec<AnyElement>| {
            let n = rows.len();
            div().w_full().flex_none().flex().flex_col().rounded(px(R)).overflow_hidden().bg(color::muted())
                .children(rows.into_iter().enumerate().flat_map(move |(i, r)| {
                    let sep = (i + 1 < n).then(|| div().ml(px(50.)).h(px(0.5)).bg(color::border()).into_any_element());
                    std::iter::once(r).chain(sep)
                }))
                .into_any_element()
        };
        let (pin_id, mv_id, del_id, dup_id, child_id, md_id) = (id.to_string(), id.to_string(), id.to_string(), id.to_string(), id.to_string(), id.to_string());
        let mut tiles = vec![
            tile("ds-pin", if pinned { "pin-off" } else { "pin" }, if pinned { t("从“置顶”移除") } else { crate::settings::tr("置顶", "Pin") }.into(), pinned)
                .on_click(cx.listener(move |w, _, _, cx| { w.toggle_pin(&pin_id, cx); w.close_doc_menu(cx); })).into_any_element(),
        ];
        if !board { tiles.push(tile("ds-find", "text-search", crate::settings::tr("查找", "Find").into(), false)
            .on_click(cx.listener(|w, _, window, cx| w.find_in_doc(false, window, cx))).into_any_element()); }
        tiles.push(tile("ds-move", "folder-input", t("移动到").into(), false)
            .on_click(cx.listener(move |w, _, window, cx| { w.close_doc_menu(cx); w.open_move(vec![mv_id.clone()], window, cx); })).into_any_element());
        let mut make = vec![];
        // 新建子文档 is the desktop's (child pages kept low-key, for Feishu's documents)
        if !board_file && !cfg!(mobile) && self.takes_children(id) {
            make.push(row("ds-child", "plus", crate::settings::tr("新建子文档", "New child page").into(), false)
                .on_click(cx.listener(move |w, _, window, cx| { w.close_doc_menu(cx); w.new_child(&child_id, window, cx); })).into_any_element());
        }
        make.push(row("ds-copy", "copy", t("创建副本").into(), false)
            .on_click(cx.listener(move |w, _, window, cx| w.duplicate_doc(&dup_id, window, cx))).into_any_element());
        if !board_file {
            make.push(row("ds-copy-md", "doc-md", t("复制为 Markdown").into(), false)
                .on_click(cx.listener(|w, _, _, cx| {
                    w.close_doc_menu(cx);
                    if let Some(ed) = w.editor.clone() { ed.update(cx, |e, cx| e.copy_markdown(cx)); w.show_toast(crate::settings::text("已复制为 Markdown"), cx); }
                })).into_any_element());
        }
        make.push(row("ds-export-md", "export", crate::settings::tr("导出 Markdown", "Export Markdown").into(), false)
            .on_click(cx.listener(move |w, _, _, cx| { w.close_doc_menu(cx); w.open_export_md(&md_id, cx); })).into_any_element());
        // Phones and tablets: the document's file to the share sheet (AirDrop, Messages, another app).
        if cfg!(mobile) && let Some(path) = self.store.file_path(id) {
            make.push(row("ds-share", "share", crate::settings::tr("分享…", "Share…").into(), false)
                .on_click(cx.listener(move |w, _, _, cx| { w.close_doc_menu(cx); cx.open_with_system(&path); })).into_any_element());
        }
        let about = vec![
            row("ds-info", "info", t("文档信息").into(), false)
                .on_click(cx.listener(|w, _, window, cx| w.open_doc_info(window, cx))).into_any_element(),
            row("ds-history", "restore", crate::settings::tr("版本历史", "Version history").into(), false)
                .on_click(cx.listener(|w, _, window, cx| { w.close_doc_menu(cx); if let Some(id) = w.current.clone() { w.open_history(&id, window, cx) } })).into_any_element(),
        ];
        let switches = (!board_file).then(|| vec![
            row("ds-read", "eye-open", t("阅读模式").into(), false).child(crate::design::Switch::new(reading))
                .on_click(cx.listener(move |w, _, window, cx| { crate::phone::haptic(crate::phone::Haptic::Selection); w.close_doc_menu(cx); w.set_mode(!reading, window, cx); })).into_any_element(),
            row("ds-refs", "list", t("显示引用列表").into(), false).child(crate::design::Switch::new(refs_shown))
                .on_click(cx.listener(move |w, _, _, cx| { crate::phone::haptic(crate::phone::Haptic::Selection); w.close_doc_menu(cx); w.ask_refs(!refs_shown, cx); })).into_any_element(),
        ]);
        let delete = vec![row("ds-delete", "bin", t("删除").into(), true)
            .on_click(cx.listener(move |w, _, _, cx| { w.close_doc_menu(cx); w.ask_delete(&del_id, cx); })).into_any_element()];
        let body = div().id("doc-sheet-body").min_h_0().overflow_y_scroll().px(px(16.)).pb(px(16.)).flex().flex_col().gap(px(16.))
            .child(div().w_full().flex_none().flex().gap(px(8.)).children(tiles))
            .child(card(make))
            .child(card(about))
            .children(switches.map(card))
            .child(card(delete))
            .into_any_element();
        let title: SharedString = self.entries.iter().find(|e| e.id == id).map(|e| display_title(&e.title).to_string()).unwrap_or_default().into();
        crate::settings::phone_sheet("doc-sheet", title, false, body, |w, _, cx| w.close_doc_menu(cx), window, cx)
    }

    /// 为当前窗口选择合适页宽: 默认 / 较宽 / 全宽 cards. The panel takes its width from its
    /// contents (the caption, or three equal cards each as wide as the longest label) so no
    /// language wraps or runs into a card's edge; the cards share it equally.
    fn width_panel(&self, current: PageWidth, cx: &mut Context<Self>) -> Popover {
        use crate::design::{color, geo};
        // A choice card: the focus ring round the picked one, `accent` under the pointer.
        let card = |id: &'static str, label: &'static str, w: PageWidth, line: f32| {
            let on = w == current;
            let line_color = if on { color::foreground() } else { color::muted_foreground() };
            div()
                .id(id)
                .min_w(px(64.))
                .h(px(66.))
                .px(px(8.))
                .pt(px(4.))
                .flex()
                .flex_col()
                .items_center()
                .rounded(px(geo().button_r))
                .border_1()
                // the picked card wears the focus ring (shadcn: a `ring` edge and a 3pt `ring/50`
                // halo), as a field with the keyboard in it does; not a thin near-black line
                .border_color(if on { color::ring() } else { color::border() })
                .when(on, |d| d.shadow(vec![crate::design::shadow::ring(color::focus_ring(), 3.)]))
                .bg(color::popover())
                .cursor_control()
                .when(!on, |d| d.hover(|s| s.bg(color::accent())))
                .child(
                    div()
                        .w(px(46.))
                        .h(px(28.))
                        .pt(px(7.))
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(2.))
                        .rounded(px(2.))
                        .bg(color::muted())
                        .children((0..4).map(move |_| div().w(px(line)).h(px(2.)).flex_none().bg(line_color))),
                )
                .child(
                    div()
                        .mt(px(6.))
                        .whitespace_nowrap()
                        .text_size(px(geo().text_xs))
                        .line_height(px(18.))
                        .text_color(if on { color::foreground() } else { color::muted_foreground() })
                        .child(crate::settings::label(label)),
                )
                .on_click(cx.listener(move |ws, _, _, cx| ws.set_page_width(w, cx)))
        };
        // ← → pick the width before or after (a radio group's arrows: the pick follows the keys)
        let order = [PageWidth::Standard, PageWidth::Wide, PageWidth::Full];
        let at = order.iter().position(|w| *w == current).unwrap_or(0);
        Popover::new("dm-width-panel")
            .on_key_down(cx.listener(move |ws, ev: &KeyDownEvent, _, cx| {
                let to = match ev.keystroke.key.as_str() { "left" | "up" => at.checked_sub(1), "right" | "down" => (at + 1 < order.len()).then_some(at + 1), _ => return };
                if let Some(i) = to { ws.set_page_width(order[i], cx); }
                cx.stop_propagation();
            }))
            .relative()
            .min_w(px(238.))
            .p(px(16.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(
                div()
                    .whitespace_nowrap()
                    .text_size(px(geo().text_xs))
                    .line_height(px(18.))
                    .text_color(color::muted_foreground())
                    .child(crate::settings::text("为当前窗口选择合适页宽")),
            )
            .child(
                // three equal columns, each at least as wide as the longest label (CSS: an `fr`
                // track sized without room to fill takes its widest item's max-content)
                div()
                    .w_full()
                    .grid()
                    .grid_cols_min_content(3)
                    .gap(px(12.))
                    .child(card("pw-standard", crate::settings::text("默认"), PageWidth::Standard, 20.))
                    .child(card("pw-wide", crate::settings::text("较宽"), PageWidth::Wide, 28.))
                    .child(card("pw-full", crate::settings::text("全宽"), PageWidth::Full, 38.)),
            )
    }
}

/// What 转换为 Markdown would drop, as the confirmation lists it.
pub(crate) fn loss_label(l: crate::markdown::Loss) -> &'static str {
    use crate::markdown::Loss::*;
    use crate::settings::tr;
    match l {
        IconCover => tr("文档图标和封面", "document icon and cover"),
        Colors => tr("文字颜色和背景色", "text and background colors"),
        LineBreaks => tr("段内换行", "line breaks within a paragraph"),
        Align => tr("对齐方式", "alignment"),
        Indent => tr("缩进", "indentation"),
        HeadingNumbers => tr("标题自动编号", "heading numbering"),
        DeepHeadings => tr("七到九级标题", "headings below level 6"),
        CodeOptions => tr("代码块名称和自动换行", "code block names and wrapping"),
        Callout => tr("高亮块", "callouts"),
        Grid => tr("分栏", "columns"),
        Table => tr("表格的合并单元格、单元格背景和格内排版", "merged cells, cell colors and layout inside table cells"),
        ImageSize => tr("图片尺寸和裁剪", "image sizes and cropping"),
        Files => tr("文件和视频卡片", "file and video cards"),
        Objects => tr("提及、日期提醒和按钮", "mentions, date reminders and buttons"),
        Board => tr("画板", "whiteboards"),
        DataTable => tr("数据表", "data tables"),
        Countdown => tr("倒计时", "countdowns"),
        SubPages => tr("子页面列表", "subpage lists"),
        Unknown => tr("无法识别的内容（如书签、电子表格）", "content Quiet doesn't recognize (bookmarks, sheets …)"),
        FrontMatter => tr("文件开头的 YAML 信息（front matter）", "the YAML front matter at the top of the file"),
    }
}

#[cfg(test)]
mod menu_tests {
    use super::{items, Item, Page};

    #[test]
    fn indent_all_is_not_a_fei_mac_document_action() {
        let list = items(Page::Doc, false);
        assert_eq!(list.contains(&Item::IndentAll), !(crate::FEI_NOTES && cfg!(target_os = "macos")));
        assert!(list.contains(&Item::Find) && list.contains(&Item::Move));
    }
}
