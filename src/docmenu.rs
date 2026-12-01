//! The header "…" menu: page width, find & replace, move, pin, star,
//! 新建子文档, duplicate, 下载为 PDF / Markdown, 复制为 Markdown, 打印, document info,
//! 阅读模式, 显示引用列表 and 窗口保持在最前 switches, delete.

use crate::app::Workspace;
use crate::settings::display_title;
use crate::store::PageWidth;
use crate::design::{MenuItem, MenuSeparator, Popover, Switch, menu};
use crate::ui::TipExt;
use gpui::{prelude::FluentBuilder, *};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DocSub {
    Width,
    Theme,
    Download,
}

const MENU_W: f32 = 200.;
/// The menu's padding; a row's and a separator's heights (`design::menu`).
const ROW_H: f32 = menu::ROW_H;
const DIV_H: f32 = menu::SEP_H;
const PAD: f32 = menu::PAD;

/// Offset of item `k`'s row from the menu's top with `dividers` divider rows above it.
fn item_top(k: usize, dividers: usize) -> f32 {
    PAD + ROW_H * k as f32 + DIV_H * dividers as f32
}

/// A row; one whose submenu is open stays lit (`open`).
fn menu_item(id: &'static str, ic: &'static str, label: impl Into<SharedString>, sub: bool, open: bool) -> MenuItem {
    MenuItem::new(id).icon(ic).label(crate::settings::label(label.into())).submenu(sub).open(open)
}

/// An export submenu's text-only item.
pub(crate) fn sub_item(id: &'static str, label: &'static str) -> MenuItem {
    MenuItem::new(id).label(crate::settings::label(label))
}

pub(crate) fn export_title(board: bool) -> &'static str {
    if board { crate::settings::tr("导出画板", "Export board") }
    else { crate::settings::tr("导出文档", "Export document") }
}

pub(crate) fn export_format_label(markdown: bool) -> &'static str {
    if markdown { crate::settings::tr("导出为 Markdown", "Export as Markdown") }
    else { crate::settings::tr("导出为 PDF", "Export as PDF") }
}

fn divider() -> MenuSeparator { MenuSeparator::new() }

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

    fn close_doc_menu(&mut self, cx: &mut Context<Self>) {
        self.doc_menu = false;
        self.doc_sub = None;
        cx.notify();
    }

    pub fn set_page_width(&mut self, width: PageWidth, cx: &mut Context<Self>) {
        let Some(id) = self.current.clone() else { return };
        if let Some(e) = self.entries.edit().iter_mut().find(|e| e.id == id) {
            e.meta.width = width;
        }
        let _ = self.store.set_width(&id, width);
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

    /// Write "<标题> 副本" of `id` to the library; the caller refreshes the list.
    pub(crate) fn copy_doc(&mut self, id: &str, cx: &mut Context<Self>) -> Option<String> {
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
                || !entry.is_some_and(|e| e.meta.folder.is_none() && e.meta.kind != crate::store::DocKind::Table)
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
        let made = if table { self.store.copy_table(id, &doc.title.text) }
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

    #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
    pub(crate) fn recover_cloud_version(&mut self, id: String, cx: &mut Context<Self>) {
        self.close_doc_menu(cx);
        let versions = match crate::cloud_sync::versions(self.store.root(), &id, cx) {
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

    #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
    pub(crate) fn restore_cloud_version(&mut self, id: &str, sequence: i64, window: &mut Window, cx: &mut Context<Self>) {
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
            ed.update(cx, |e, cx| e.open_find(replace, window, cx));
        }
    }

    pub(crate) fn render_doc_menu(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if !self.doc_menu {
            return vec![];
        }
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
        #[cfg(not(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync")))]
        let show_share = false;
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        let show_local_copy = show_share && !self.is_shared() && crate::cloud_trial::available();
        #[cfg(not(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync")))]
        let show_local_copy = false;
        let pinned = entry.is_some_and(|e| e.meta.pinned);
        let starred = entry.is_some_and(|e| e.meta.starred > 0);
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        let (pinned,starred) = if shared {
            self.shared_child_marks(&id,cx).map(|(pin,star)| (pin,star>0))
                .or_else(|| self.shared_entries(cx).into_iter().find(|entry| entry.id == id).map(|entry| (entry.meta.pinned,entry.meta.starred>0)))
                .unwrap_or((pinned,starred))
        } else { (pinned,starred) };
        let width = entry.map(|e| e.meta.width).unwrap_or_default();
        let refs_shown = !entry.is_some_and(|e| e.meta.refs_hidden);
        // An open board isn't the page: no page width, find in its text or
        // editor shortcuts; a standalone board file has no Markdown or
        // references either
        let (board, board_file) = self.editor.as_ref().map_or((false, false), |e| { let e = e.read(cx); (e.board_open(), e.board_file) });
        let reading = self.reading();
        let on_top = self.on_top;
        let allow_theme = self.can_set_document_theme(cx);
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
        let child = !reading && !board_file && self.takes_children(&id);
        let child_id = id.clone();
        let marker_setting = self.editor.as_ref().filter(|ed| ed.read(cx).comments_available() && !board);
        let menu = Popover::new("doc-menu")
            .menu()
            .min_w(px(MENU_W))
            .child(menu_w())
            .on_mouse_down_out(cx.listener(move |w, ev: &MouseDownEvent, _, cx| {
                if sub_bounds.get().is_none_or(|b| !b.contains(&ev.position)) {
                    w.close_doc_menu(cx);
                }
            }))
            .when(!board, |d| d.child(
                menu_item("dm-width", "page-width", crate::settings::text("页宽设置"), true, sub == Some(DocSub::Width))
                    .on_hover(hover_sub(Some(DocSub::Width))),
            )
            .when(allow_theme, |d| d.child(
                menu_item("dm-theme", "type", crate::settings::tr("文档主题", "Document theme"), true, sub == Some(DocSub::Theme))
                    .on_hover(hover_sub(Some(DocSub::Theme)))
                    .on_click(cx.listener(|w, _, _, cx| { w.doc_sub = Some(DocSub::Theme); cx.notify(); })),
            ))
            .child(divider())
            .child(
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
                    show_share.then(|| {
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
            .child(
                menu_item("dm-download", "export",
                    if crate::FEI_NOTES { export_title(board_file) } else { crate::settings::text("下载为") },
                    true, sub == Some(DocSub::Download))
                    .on_hover(hover_sub(Some(DocSub::Download))),
            )
            .when(!board_file, |d| d.child(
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
            .when(!board, |d| d.child(divider())
            .child(
                menu_item("dm-shortcuts", "keyboard", crate::settings::text("快捷键"), false, false)
                    .on_hover(hover_sub(None))
                    .on_click(cx.listener(|w, _, _, cx| {
                        w.close_doc_menu(cx);
                        w.shortcuts = true;
                        cx.notify();
                    })),
            ));
        // hung from the measured button; not yet measured: not drawn yet
        let Some(b) = self.more_btn_bounds.get() else { return vec![] };
        let (at, _) = crate::design::hang(b, crate::design::Align::End, None);
        let (right, menu_top) = (at.x, at.y);
        // the menu scrolls when the window is short: submenus level with their rows where they are now
        let scrolled = window.use_keyed_state("doc-menu-scroll", cx, |_, _| ScrollHandle::new()).read(cx).clone();
        let mut out = vec![
            deferred(anchored().anchor(Anchor::TopRight).position(point(right, menu_top)).child(menu.fit(crate::design::room(point(right, menu_top), Anchor::TopRight)).scroll(&scrolled)))
                .with_priority(2)
                .into_any_element(),
        ];
        // Submenus open to the left, 4px from the menu, level with their item.
        let sub_at = point(right - px(self.doc_menu_w.get().unwrap_or(MENU_W) + 4.), px(0.));
        let item_top = |k: usize, d: usize| f32::from(menu_top) + f32::from(scrolled.offset().y) + item_top(k, d);
        let extra_rows = usize::from(allow_theme) + usize::from(show_share) + usize::from(show_local_copy) + usize::from(marker_setting.is_some());
        let hidden_actions = usize::from(!movable || reading) + usize::from(shared && (!editable || reading));
        let record = self.doc_sub_bounds.clone();
        record.set(None);
        let recorder = move || {
            let record = record.clone();
            canvas(move |b, _, _| record.set(Some(b)), |_, _, _, _| {}).absolute().inset_0()
        };
        // the items and dividers above a submenu's item that aren't shown
        let hidden = if board { (2, 2) } else { (0, 0) };
        let sub_el = match sub {
            Some(DocSub::Width) => Some((item_top(0, 0) - PAD, self.width_panel(width, cx).child(recorder()).into_any_element())),
            Some(DocSub::Theme) if allow_theme => {
                let panel = self.document_theme_panel(cx).child(recorder());
                Some((item_top(1, 0) - PAD, panel.into_any_element()))
            }
            Some(DocSub::Theme) => None,
            // Align the first export format with its parent row.
            Some(DocSub::Download) => Some((
                item_top(6 + extra_rows + usize::from(child) - hidden.0 - hidden_actions, 3 - hidden.1) - PAD,
                {
                    let pdf = id.clone();
                    Popover::new("dm-download-menu")
                        .menu()
                        .min_w(px(130.))
                        .child(recorder())
                        .when(crate::printing::SUPPORTED, |d| d.child(sub_item("dm-pdf", if crate::FEI_NOTES { export_format_label(false) } else { "PDF" }).on_click(cx.listener(move |w, _, window, cx| w.export_pdf(&pdf, window, cx)))))
                        .child(sub_item("dm-md", if crate::FEI_NOTES { export_format_label(true) } else { "Markdown" }).on_click(cx.listener(move |w, _, _, cx| w.open_export_md(&id, cx))))
                        .into_any_element()
                },
            )),
            None => None,
        };
        if let Some((top, el)) = sub_el {
            out.push(
                deferred(anchored().anchor(Anchor::TopRight).position(point(sub_at.x, px(top))).snap_to_window_with_margin(px(8.)).child(el))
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

    /// 为当前窗口选择合适页宽: 默认 / 较宽 / 全宽 cards. The panel takes its width from its
    /// contents (the caption, or three cards each as wide as its longest label) so no
    /// language wraps; the cards share it equally.
    fn width_panel(&self, current: PageWidth, cx: &mut Context<Self>) -> Popover {
        use crate::design::{color, geo};
        // A choice card: `primary` edge round the picked one, `accent` under the pointer.
        let card = |id: &'static str, label: &'static str, w: PageWidth, line: f32| {
            let on = w == current;
            let line_color = if on { color::foreground() } else { color::muted_foreground() };
            div()
                .id(id)
                .flex_1()
                .min_w(px(64.))
                .h(px(66.))
                .px(px(8.))
                .pt(px(4.))
                .flex()
                .flex_col()
                .items_center()
                .rounded(px(geo().button_r))
                .border_1()
                .border_color(if on { color::primary() } else { color::border() })
                .bg(color::popover())
                .cursor_pointer()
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
        Popover::new("dm-width-panel")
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
                div()
                    .w_full()
                    .flex()
                    .gap(px(12.))
                    .child(card("pw-standard", crate::settings::text("默认"), PageWidth::Standard, 20.))
                    .child(card("pw-wide", crate::settings::text("较宽"), PageWidth::Wide, 28.))
                    .child(card("pw-full", crate::settings::text("全宽"), PageWidth::Full, 38.)),
            )
    }
}
