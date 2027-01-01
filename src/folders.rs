use crate::app::{View, Workspace};
use crate::design::Pointer;
use crate::settings::{display_title, tr};
use crate::ui::{TipExt, TitleBarExt, icon, ui_text};
use gpui::{prelude::FluentBuilder, *};

#[derive(Clone, PartialEq)]
pub(crate) enum CreateTarget {
    Library(Option<String>),
    // Sidebar actions target the named section independently of the active page.
    PersonalSidebar(Option<String>),
    #[cfg(all(target_os = "macos", feature = "cloudkit-sync"))]
    SharedFolder { room: crate::cloud_sync::shared::Room, parent: String, section: crate::sidebar::SidebarSection },
    #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
    SharedSidebar,
    #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
    ShareNew,
    #[cfg(all(target_family = "wasm", feature = "web-sync"))]
    SidebarFolder { parent: String, anchor: String },
    #[cfg(all(target_family = "wasm", feature = "web-sync"))]
    Shared,
}

#[cfg(all(target_os = "macos", feature = "cloudkit-sync"))]
#[derive(Clone)]
pub(crate) enum SharedFolderCreation {
    Document,
    Folder(Option<String>),
}

/// What a 新建 row makes.
#[derive(Clone, Copy)]
enum Make { Doc, Markdown, Table, Board, Folder }

/// The 新建 menu's keyboard and its 导入 submenu (`render_create_menu`), afresh each time it opens.
#[derive(Default)]
pub(crate) struct CreateNav {
    /// 导入's submenu is open.
    sub: bool,
    /// The keyboard's row in the menu (the last is 导入), and in the submenu.
    sel: Option<usize>,
    sub_sel: Option<usize>,
    /// Where the 导入 row and the submenu were last painted.
    row: std::rc::Rc<std::cell::Cell<Option<Bounds<Pixels>>>>,
    sub_bounds: std::rc::Rc<std::cell::Cell<Option<Bounds<Pixels>>>>,
    /// The menu has the keys while it is open (Radix focuses `DropdownMenuContent`), then hands them back.
    focus: Option<FocusHandle>,
    back: Option<FocusHandle>,
    trigger: Option<SharedString>,
}

impl Workspace {
    pub(crate) fn can_create_in_shared_folder(&self, parent: Option<&str>, cx: &gpui::App) -> bool {
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        { crate::cloud_sync::shared::scope(&self.store, cx).is_some_and(|room| room.folder)
            && self.sharing_access(cx).is_some_and(|access| access.can_write())
            && !crate::cloud_sync::shared::editing_paused(&self.store, cx)
            && self.entries.iter().any(|e| Some(e.id.as_str()) == parent && e.meta.folder.is_some()) }
        #[cfg(not(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync")))]
        { let _ = (parent, cx); false }
    }

    /// 新建文档/Markdown under `parent` (None = top level), opened and focused.
    /// `markdown` picks the on-disk format; the choice is remembered for ⌘N.
    pub(crate) fn create_doc(&mut self, markdown: bool, parent: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.create_titled(markdown, parent, String::new(), window, cx);
    }

    /// `create_doc` with `title` already written in (a 快速笔记's 名称格式).
    pub(crate) fn create_titled(&mut self, markdown: bool, parent: Option<String>, title: String, window: &mut Window, cx: &mut Context<Self>) {
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        if !self.is_shared() && let Some(id) = parent.clone()
            && let Some(room) = crate::cloud_sync::shared::original::owner_room(&self.entries, &id) {
            #[cfg(target_os = "macos")]
            self.create_in_shared_sidebar(room, id, SharedFolderCreation::Document, crate::sidebar::SidebarSection::Personal, window, cx);
            #[cfg(target_os = "ios")]
            self.with_shared_document(room, window, cx, move |w, _, window, cx| w.create_doc(markdown, Some(id.clone()), window, cx));
            return;
        }
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        if parent.as_deref().is_some_and(|id| crate::web_shared_route(id) && !crate::browser_sync::can_create_in_shared_folder(id)) { return; }
        if self.is_shared() && !self.can_create_in_shared_folder(parent.as_deref(), cx) { return; }
        let markdown = markdown && !crate::FEI_NOTES;
        self.create_menu = None;
        // A 快速笔记 window's own note is written as always; it needs no list.
        if !self.quick_note && self.still_loading(cx) { return }
        let (m, p, t) = (markdown, parent.clone(), title.clone());
        if !self.save_before(cx, move |w, window, cx| w.create_titled(m, p.clone(), t.clone(), window, cx)) { return; }
        if crate::FEI_NOTES && !crate::WEB_LIBRARY && !markdown && !self.is_shared() && title.is_empty() && !self.quick_note {
            self.start_draft(parent, window, cx);
            return;
        }
        let file_before = self.store.track_file_changes();
        let doc = crate::model::Document { title: crate::model::RichText::plain(title), ..Default::default() };
        let made = if markdown { self.store.create_markdown_in(&doc, "", parent.as_deref()) }
            else { self.store.create_from_in(&doc, parent.as_deref()) };
        match made {
            Ok(id) => {
                self.search_open = false;
                self.doc_info = None;
                self.entries.set(self.store.list());
                self.sort();
                match &parent { Some(p) => { self.expanded.insert(p.clone()); } None => self.folded[1] = false }
                #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
                if self.is_shared() { self.sharing.expanded.extend(parent.iter().cloned()); }
                self.reveal_in_tree(&id);
                self.search.update(cx, |s, cx| s.set_text("", cx));
                self.open(&id, window, cx);
                if let Some(ed) = &self.editor { crate::gpui_compat::focus(window,&ed.read(cx).focus_handle(cx),cx); }
            }
            Err(e) => self.status = crate::app::SaveStatus::Failed(crate::localized_format!("新建失败：{}", "Could not create document: {}", crate::settings::diagnostic(&e.to_string()))),
        }
        self.set_pref(|p| p.last_new = if markdown { "markdown" } else { "doc" }.into(), cx);
        self.remember_files(file_before, crate::settings::tr(if markdown { "新建 Markdown" } else { "新建文档" }, if markdown { "New Markdown" } else { "New document" }));
        cx.notify();
    }

    /// 新建 › 画板: a standalone `.excalidraw` file in `parent`, opened at once.
    pub(crate) fn create_board(&mut self, parent: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        if parent.as_deref().is_some_and(crate::web_shared_route) { return; }
        #[cfg(all(target_os = "ios", feature = "cloudkit-sync"))]
        if !self.is_shared() && let Some(id) = parent.as_ref()
            && let Some(room) = crate::cloud_sync::shared::original::owner_room(&self.entries, id) {
            let id = id.clone();
            self.with_shared_document(room, window, cx, move |w, _, window, cx| w.create_board(Some(id.clone()), window, cx));
            return;
        }
        if self.is_shared() && (!cfg!(target_os = "ios") || !self.can_create_in_shared_folder(parent.as_deref(), cx)) { return; }
        self.create_menu = None;
        let p = parent.clone();
        if !self.save_before(cx, move |w, window, cx| w.create_board(p.clone(), window, cx)) { return; }
        let file_before = self.store.track_file_changes();
        match self.store.create_board_in(crate::settings::text("未命名画板"), &crate::whiteboard::Board::default(), parent.as_deref()) {
            Ok(id) => {
                self.search_open = false;
                self.doc_info = None;
                self.entries.set(self.store.list());
                self.sort();
                if let Some(p) = &parent { self.expanded.insert(p.clone()); }
                #[cfg(all(target_os = "ios", feature = "cloudkit-sync"))]
                if self.is_shared() { self.sharing.expanded.extend(parent.iter().cloned()); }
                self.reveal_in_tree(&id);
                self.search.update(cx, |s, cx| s.set_text("", cx));
                self.open(&id, window, cx);
            }
            Err(e) => self.status = crate::app::SaveStatus::Failed(crate::localized_format!("新建失败：{}", "Could not create document: {}", crate::settings::diagnostic(&e.to_string()))),
        }
        self.remember_files(file_before, tr("新建画板", "New board"));
        cx.notify();
    }

    /// 新建 › 数据库: a standalone `.sqlite` file in `parent`, opened at once.
    pub(crate) fn create_table(&mut self, parent: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        if crate::WEB_LIBRARY || !(crate::DATATABLE || crate::FEI_NOTES) || self.is_shared() || parent.as_ref().is_some_and(|id| self.entries.iter().any(|e| &e.id == id && e.meta.share_root.is_some())) { return; }
        self.create_menu = None;
        let p = parent.clone();
        if !self.save_before(cx, move |w, window, cx| w.create_table(p.clone(), window, cx)) { return; }
        let file_before = self.store.track_file_changes();
        let result = self.store.create_table_in(crate::settings::text("未命名数据表"), &crate::table::blank_base(), parent.as_deref());
        match result {
            Ok(id) => {
                self.search_open = false;
                self.doc_info = None;
                self.entries.set(self.store.list());
                self.sort();
                self.reveal_in_tree(&id);
                self.search.update(cx, |s, cx| s.set_text("", cx));
                self.open(&id, window, cx);
            }
            Err(e) => self.status = crate::app::SaveStatus::Failed(crate::localized_format!("新建失败：{}", "Could not create document: {}", crate::settings::diagnostic(&e.to_string()))),
        }
        self.remember_files(file_before, tr("新建数据库", "New database"));
        cx.notify();
    }

    /// The 快捷新建 type for a document made under `parent`: Markdown in a
    /// folder where it is at home (`markdown_by_default`), as Settings say otherwise.
    pub(crate) fn quick_markdown(&self, parent: Option<&str>) -> bool {
        let dir = match parent.map(|p| (p, crate::shared_store::top_of_row(p))) {
            Some((_, Some(key))) => self.store.top_path(key),
            Some((p, None)) => self.store.folder_dir(Some(p)),
            None => self.store.folder_dir(None),
        };
        crate::settings::quick_new_markdown_in(dir.is_some_and(|d| fdl_core::markdown::markdown_by_default(&d)))
    }

    pub(crate) fn creation_parent(&self) -> Option<String> {
        if let Some(draft) = &self.draft { draft.parent.clone() }
        else if self.view == View::Folder { self.folder_current.clone() }
        else if self.view == View::Doc { self.current.as_ref().and_then(|id| self.entries.iter().find(|e| &e.id == id)).and_then(|e| e.meta.parent.clone()) }
        else { None }
    }

    pub(crate) fn open_folder(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        crate::browser_sync::action("cancel-shared-return");
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        if let Some(opened) = self.open_web_owned_original(id, window, cx) { return opened; }
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        self.cancel_shared_open();
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        if !self.is_shared() && crate::cloud_sync::shared::original::owner_room(&self.entries, id).is_some() {
            return self.try_open(id, window, cx);
        }
        // A folder with a 正文 has no page of its own: it is that document (#357).
        if let Some(note) = self.entries.iter().find(|e| e.id == id).and_then(|e| e.note.clone()) { return self.try_open(&note, window, cx); }
        let target = id.to_string();
        if !self.save_before(cx, move |w, window, cx| { w.open_folder(&target, window, cx); }) { return false; }
        self.remember_scroll(cx);
        self.remember_web_folder_scroll();
        self.web_directory_open = false;
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        crate::web_print::cancel();
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        self.close_sharing_for_navigation();
        self.draft = None;
        self.editor_sub = None;
        self.editor = None;
        // Left as when another page opens: what was written last stays a version (#488).
        if let Some(previous) = self.current.take() && self.document_peers(&previous, window, cx).is_empty() { self.store.forget_loaded(&previous); }
        if self.folder_current.as_deref() != Some(id) {
            self.reset_folder_scroll();
            if self.is_shared() || crate::ui::web_compact() { self.reset_home_folder_scroll(); }
        }
        self.restore_web_folder_scroll(id, window, cx);
        // Shown again: what was opened in it sorts by its latest visit; the folder itself holds its place.
        crate::folder_page::release_visits(Some(id));
        self.hold_visit(id);
        if let Some(meta) = { let _s = crate::devtools::span("folder-touch"); self.store.touch(id) } && self.entries.iter().any(|e| e.id == id) {
            self.edit_rows_everywhere(cx, |rows| if let Some(entry) = rows.iter_mut().find(|e| e.id == id) { entry.meta = meta; });
        }
        self.schedule_view_state(cx);
        if !crate::web_shared_route(id) {
            if self.is_shared() || crate::ui::web_compact() {
                if self.manual_home_sort() { self.prepare_home_manual_order(cx); }
            } else if self.manual_page_sort() { self.prepare_manual_order(false, cx); }
        }
        self.folder_current = Some(id.to_string());
        self.sidebar_entry = None;
        self.view = View::Folder;
        self.row_menu = None;
        self.create_menu = None;
        self.doc_menu = false;
        if (cfg!(target_os = "ios") || crate::ui::web_compact()) && !self.is_shared() {
            self.expanded.insert(id.to_string());
            self.reveal_in_tree(id);
        }
        crate::gpui_compat::focus(window, &self.focus, cx);
        cx.notify();
        true
    }

    pub(crate) fn can_create_folder(&self, target: &CreateTarget, cx: &App) -> bool {
        match target {
            CreateTarget::Library(parent) if self.is_shared() => self.can_create_in_shared_folder(parent.as_deref(), cx),
            CreateTarget::Library(parent) if self.view != View::Home || !self.home.shared() =>
                parent.as_ref().is_none_or(|id| self.entries.iter().any(|e| &e.id == id && e.meta.folder.is_some())),
            CreateTarget::PersonalSidebar(parent) => parent.as_ref().is_none_or(|id|
                self.folder_drag.personal_rows.as_deref().unwrap_or(&self.entries).iter().any(|e| &e.id == id && e.meta.folder.is_some())),
            #[cfg(all(target_os = "macos", feature = "cloudkit-sync"))]
            CreateTarget::SharedFolder { room, .. } => self.shared_sidebar_folder_writable(room, cx),
            #[cfg(all(target_family = "wasm", feature = "web-sync"))]
            CreateTarget::SidebarFolder { parent, .. } => crate::browser_sync::can_create_in_shared_folder(parent)
                || self.entries.iter().any(|entry| entry.id == *parent && entry.meta.folder.is_some() && !crate::web_shared_route(parent)),
            _ => false,
        }
    }

    #[cfg(all(target_os = "macos", feature = "cloudkit-sync"))]
    pub(crate) fn sidebar_create_target(&self, entry: &crate::store::Entry) -> CreateTarget {
        let personal = self.folder_drag.personal_rows.as_deref().unwrap_or(&self.entries);
        if entry.meta.share_root.is_some()
            && let Some(room) = crate::cloud_sync::shared::original::owner_room(personal, &entry.id) {
            return CreateTarget::SharedFolder { room, parent: entry.id.clone(), section: crate::sidebar::SidebarSection::Personal };
        }
        CreateTarget::PersonalSidebar(Some(entry.id.clone()))
    }

    pub(crate) fn new_folder(&mut self, target: CreateTarget, name: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        if self.still_loading(cx) { return }
        if !self.can_create_folder(&target, cx) { return; }
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        let retry_target = target.clone();
        let parent = match target {
            CreateTarget::PersonalSidebar(_) if self.is_shared() => {
                self.create_menu = None;
                self.personal_action(window, cx, move |w, window, cx| w.new_folder(target, name, window, cx));
                return;
            }
            CreateTarget::Library(parent) | CreateTarget::PersonalSidebar(parent) => parent,
            #[cfg(all(target_os = "macos", feature = "cloudkit-sync"))]
            CreateTarget::SharedFolder { room, parent, section } => {
                self.create_in_shared_sidebar(room, parent, SharedFolderCreation::Folder(name), section, window, cx);
                return;
            }
            #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
            CreateTarget::SharedSidebar | CreateTarget::ShareNew => return,
            #[cfg(all(target_family = "wasm", feature = "web-sync"))]
            CreateTarget::SidebarFolder { parent, .. } => Some(parent),
            #[cfg(all(target_family = "wasm", feature = "web-sync"))]
            CreateTarget::Shared => return,
        };
        #[cfg(all(target_os = "macos", feature = "cloudkit-sync"))]
        if let (Some(room), Some(id)) = (self.current_room(cx), parent.as_ref()) {
            self.create_in_shared_sidebar(room, id.clone(), SharedFolderCreation::Folder(name), self.shared_sidebar_section(), window, cx);
            return;
        }
        self.create_menu = None;
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        if !self.is_shared() && let Some(id) = parent.clone()
            && let Some(room) = crate::cloud_sync::shared::original::owner_room(&self.entries, &id) {
            #[cfg(target_os = "macos")]
            self.create_in_shared_sidebar(room, id, SharedFolderCreation::Folder(name), crate::sidebar::SidebarSection::Personal, window, cx);
            #[cfg(target_os = "ios")]
            self.with_shared_document(room, window, cx, move |w, _, window, cx| w.new_folder(CreateTarget::Library(Some(id)), name, window, cx));
            return;
        }
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        if let Some(id) = parent.as_deref().filter(|id| crate::web_shared_route(id)) {
            if !crate::browser_sync::can_create_in_shared_folder(id) { return; }
            let retry_name = name.clone();
            if !self.save_before(cx, move |w, window, cx| w.new_folder(retry_target, retry_name, window, cx)) { return; }
        }
        let file_before = self.store.track_file_changes();
        match self.store.create_folder(name.as_deref().unwrap_or_else(|| tr("未命名文件夹", "Untitled folder")), parent.as_deref()) {
            Ok(id) => {
                self.entries.set(self.store.list()); self.sort();
                if let Some(p) = parent { self.expanded.insert(p); }
                // Select and open the new folder (like 新建文档), then focus its name
                // field. open_folder focuses the pane, so start_rename must follow it.
                if self.open_folder(&id, window, cx) && name.is_none() {
                    self.start_rename(&id, window, cx);
                }
            }
            Err(e) => self.show_toast_kind(crate::ui::ToastKind::Error, &e.to_string(), cx),
        }
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        self.publish_shared_folder_change(cx);
        self.remember_files(file_before, crate::settings::tr("新建文件夹", "New folder"));
        cx.notify();
    }

    fn render_product_create_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (target, pos) = self.create_menu.clone()?;
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        if matches!(&target, CreateTarget::Library(Some(id)) | CreateTarget::SidebarFolder { parent: id, .. }
            if crate::web_shared_route(id) && !crate::browser_sync::can_create_in_shared_folder(id)) { return None; }
        let can_create_folder = self.can_create_folder(&target, cx);
        let folder_target = target.clone();
        let personal = matches!(target, CreateTarget::PersonalSidebar(_));
        let row = |id: &'static str, glyph: &'static str, label: &'static str| {
            let kind = match glyph { "doc-md" => "markdown", "whiteboard" => "board", "table" => "datatable", other => other };
            crate::design::MenuItem::new(id).leading(img(format!("illus/kinds/{kind}.svg")).flex_none().size(px(crate::ui::navigation_icon_size(18.)))).label(label)
        };
        let menu = crate::design::Popover::new("create-items").menu().fit(crate::design::room(pos, Anchor::TopLeft)).min_w(px(crate::design::menu_w::SM))
            .keyboard(crate::docmenu::on_ws(cx, |w, cx| { w.create_menu = None; cx.notify(); }))
            .on_mouse_down_out(cx.listener(move |w, event: &MouseDownEvent, _, cx| {
                #[cfg(all(target_family = "wasm", feature = "web-sync"))]
                {
                    let is_trigger = |bounds: Bounds<Pixels>| point(bounds.left(), bounds.bottom() + px(4.)) == pos
                        && bounds.contains(&event.position);
                    let on_trigger = match &w.create_menu {
                        Some((CreateTarget::SidebarFolder { anchor, .. }, _)) =>
                            w.more_bounds.borrow().get(anchor).copied().is_some_and(is_trigger),
                        _ => ["create-sidebar", "accept-sidebar", "create-home", "create-folder"]
                            .into_iter().filter_map(|key| w.home.anchor(key)).any(is_trigger),
                    };
                    if on_trigger { return; }
                }
                let row_slot = match &w.create_menu {
                    Some((CreateTarget::PersonalSidebar(Some(id)), _)) => Some(format!("add-doc-false-{id}")),
                    #[cfg(all(target_os = "macos", feature = "cloudkit-sync"))]
                    Some((CreateTarget::SharedFolder { parent, section, .. }, _)) => {
                        let key = if *section == crate::sidebar::SidebarSection::Shared { "shared-folder" } else { "doc" };
                        Some(format!("add-{key}-false-{parent}"))
                    }
                    _ => None,
                };
                if row_slot.is_some_and(|slot| w.more_bounds.borrow().get(&slot).is_some_and(|bounds|
                    point(bounds.left(), bounds.bottom() + px(4.)) == pos && bounds.contains(&event.position))) { return; }
                let key = match &w.create_menu {
                    #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
                    Some((CreateTarget::SharedSidebar, _)) => "create-shared-sidebar",
                    #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
                    Some((CreateTarget::ShareNew, _)) => "create-home",
                    Some((CreateTarget::Library(None), _)) => "create-home",
                    Some((CreateTarget::Library(Some(_)), _)) => "create-folder",
                    _ => "create-sidebar",
                };
                if crate::WEB_LIBRARY || !w.home.anchor(key).is_some_and(|bounds| bounds.contains(&event.position)) { w.create_menu = None; cx.notify(); }
            }));
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        let sidebar_invite=target==CreateTarget::SharedSidebar;
        let menu = match target {
            #[cfg(all(target_family = "wasm", feature = "web-sync"))]
            CreateTarget::Shared => menu
                .when(crate::browser_sync::shared_creation(), |menu| menu.children([
                    ("document","new-shared-document","doc-md",tr("文档","Document")),
                    ("board","new-shared-board","whiteboard",tr("画板","Board")),
                    ("folder","new-shared-folder","folder",tr("文件夹","Folder")),
                ].into_iter().map(|(kind,id,glyph,label)| row(id,glyph,label)
                    .on_click(cx.listener(move |w, _, _, cx| {
                        w.create_menu = None; cx.notify(); crate::browser_sync::open_shared_create(kind);
                    })))))
                .when(!crate::browser_sync::shared_creation(), |menu| menu.child(crate::design::MenuItem::new("create-shared-app").icon("shared-document")
                    .label(tr("在飞记 App 中新建共享…","Create Shared Items in the Fei Notes App…"))
                    .on_click(cx.listener(|w, _, _, cx| {
                        w.create_menu = None; cx.notify(); crate::browser_sync::action("create-shared-app");
                    }))))
                .when(crate::browser_sync::invitation_preview(), |d| d.child(crate::design::MenuSeparator::new())
                    .child(crate::design::MenuItem::new("accept-shared-invite").icon("mail-check").label(tr("打开共享邀请", "Open shared invitation"))
                        .on_click(cx.listener(|w, _, _, cx| {
                            w.create_menu = None; cx.notify(); crate::browser_sync::action("invitation");
                        })))),
            #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
            CreateTarget::SharedSidebar | CreateTarget::ShareNew => menu.children([
                (crate::cloud_sync::shared::NewSharedItem::Document,"new-shared-document","doc",tr("文档","Document")),
                (crate::cloud_sync::shared::NewSharedItem::Board,"new-shared-board","whiteboard",tr("画板","Board")),
                (crate::cloud_sync::shared::NewSharedItem::Folder,"new-shared-folder","folder",tr("文件夹","Folder")),
            ].into_iter().map(|(kind,id,glyph,label)| {
                let sidebar = target == CreateTarget::SharedSidebar;
                row(id,glyph,label)
                    .on_click(cx.listener(move |w, _, window, cx| {
                        if sidebar {
                            #[cfg(target_os = "macos")]
                            w.open_new_shared_item(kind, window, cx);
                            #[cfg(target_os = "ios")]
                            w.personal_action(window, cx, move |w, window, cx| w.open_new_shared_item(kind, window, cx));
                        } else { w.new_and_share(kind, window, cx); }
                    }))
            })).child(crate::design::MenuSeparator::new())
                .child(crate::design::MenuItem::new("shared-menu-invitation").icon("mail-check").label(tr("接受邀请","Accept invitation"))
                    .on_click(cx.listener(move |w,_,window,cx| {
                        w.create_menu=None;
                        w.open_accept_invitation_from(if sidebar_invite {"create-shared-sidebar"} else {"create-home"},window,cx);
                    }))),
            #[cfg(all(target_os = "macos", feature = "cloudkit-sync"))]
            CreateTarget::SharedFolder { room, parent, section } => {
                if !can_create_folder { return None; }
                // Only offer imports into the active room, never into a different sidebar projection.
                let imports = if crate::cloud_sync::shared::scope(&self.store, cx) == Some(&room.scope) {
                    self.import_items(Some(parent.clone()), cx)
                } else { Vec::new() };
                menu.child(row("create-document", "doc", tr("文档", "Document")).on_click(cx.listener(move |w, _, window, cx|
                    w.create_in_shared_sidebar(room.clone(), parent.clone(), SharedFolderCreation::Document, section, window, cx))))
                    .child(row("create-folder", "folder", tr("文件夹", "Folder")).on_click(cx.listener(move |w, _, window, cx|
                        w.new_folder(folder_target.clone(), None, window, cx))))
                    .when(!imports.is_empty(), |d| d.child(crate::design::MenuSeparator::new()).children(imports))
            }
            target => {
                let parent = match target {
                    CreateTarget::Library(parent) | CreateTarget::PersonalSidebar(parent) => parent,
                    #[cfg(all(target_family = "wasm", feature = "web-sync"))]
                    CreateTarget::SidebarFolder { parent, .. } => Some(parent),
                    #[allow(unreachable_patterns)]
                    _ => unreachable!("product-specific targets are handled above"),
                };
                let imports = if (!self.is_shared() || (crate::FEI_MAC && !personal)) && !parent.as_deref().is_some_and(crate::web_shared_route)
                    && self.can_import_into(parent.as_deref()) { self.import_items(parent.clone(), cx) } else { Vec::new() };
                let table_parent = parent.clone();
                let (doc_parent, md_parent, board_parent) = (parent.clone(), parent.clone(), parent);
                let document = move |w: &mut Workspace, markdown, parent, window: &mut Window, cx: &mut Context<Self>| {
                    w.create_menu = None;
                    if personal { w.personal_action(window, cx, move |w, window, cx| w.create_doc(markdown, parent, window, cx)); }
                    else { w.create_doc(markdown, parent, window, cx); }
                };
                menu
                .child(row("create-document", "doc", tr("文档", "Document")).on_click(cx.listener(move |w, _, window, cx| document(w, false, doc_parent.clone(), window, cx))))
                .when(!crate::FEI_NOTES, |d| d.child(row("create-markdown", "doc-md", "Markdown").on_click(cx.listener(move |w, _, window, cx| document(w, true, md_parent.clone(), window, cx)))))
                .when((personal || !self.is_shared()) && !board_parent.as_deref().is_some_and(crate::web_shared_route), |d| d.child(row("create-board", "whiteboard", crate::settings::text("画板")).on_click(cx.listener(move |w, _, window, cx| {
                    w.create_menu = None;
                    let parent = board_parent.clone();
                    if personal { w.personal_action(window, cx, move |w, window, cx| w.create_board(parent, window, cx)); }
                    else { w.create_board(parent, window, cx); }
                }))))
                .when((crate::DATATABLE || crate::FEI_NOTES) && !crate::WEB_LIBRARY && !self.is_shared() && !table_parent.as_ref().is_some_and(|id| self.entries.iter().any(|e| &e.id == id && e.meta.share_root.is_some())), |d| {
                    let table_parent = table_parent.clone();
                    d.child(row("create-table", "table", crate::settings::text("数据表")).on_click(cx.listener(move |w, _, window, cx| {
                        w.create_menu = None;
                        w.create_table(table_parent.clone(), window, cx);
                    })))
                })
                .when(can_create_folder, |d| d.child(row("create-folder", "folder", tr("文件夹", "Folder")).on_click(cx.listener(move |w, _, window, cx| w.new_folder(folder_target.clone(), None, window, cx)))))
                .when(!imports.is_empty(), |d| d.child(crate::design::MenuSeparator::new()).children(imports))
            }
        };
        let menu = menu.fit(crate::design::room(pos, Anchor::TopLeft));
        Some(deferred(anchored().anchor(Anchor::TopLeft).position(pos).snap_to_window_with_margin(px(8.)).child(menu)).with_priority(3).into_any_element())
    }

    pub(crate) fn render_create_menu(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        use crate::design::{MenuItem, Popover, menu_w};
        let nav = &self.create_nav;
        let Some((target, pos)) = self.create_menu.clone() else {
            // closed by a click or a key: the keys go back where they were (Radix returns focus)
            if let (Some(f), Some(back)) = (&nav.focus, &nav.back) && f.is_focused(window) { window.focus(back, cx); }
            return None;
        };
        let CreateTarget::Library(parent) = &target else { return self.render_product_create_menu(cx); };
        let parent = parent.clone();
        if self.is_shared() || parent.as_deref().is_some_and(crate::web_shared_route)
            || nav.trigger.is_none() || !self.can_import_into(parent.as_deref())
            || !self.can_create_folder(&target, cx) {
            return self.render_product_create_menu(cx);
        }
        // A header "+" sits at the right edge, so its menu hangs by its right edge.
        let header_new = self.folder_page.anchor("create-folder").is_some_and(|b| crate::design::hang(b, crate::design::Align::End, None).0 == pos);
        // A phone's 新建 sits at the bottom right: its menu rises from it.
        let phone_new = self.folder_page.anchor("phone-new").is_some_and(|b| point(b.right(), b.top() - px(8.)) == pos);
        let corner = if header_new { Anchor::TopRight } else if phone_new { Anchor::BottomRight } else { Anchor::TopLeft };
        // Only a folder's "+" opens this menu: the sidebar's opens a folder straight away.

        let (sel, sub, n) = (nav.sel, nav.sub, self.create_list().len());
        let made = self.create_rows(parent.clone(), cx);
        // hovering 导入 opens its submenu, any other row shuts it (on the way to it, after the grace)
        let hover_sub = |open: bool| crate::design::sub_hover(cx.listener(move |w: &mut Workspace, hovered: &bool, _, cx| {
            if *hovered && w.create_nav.sub != open { w.create_nav.sub = open; w.create_nav.sub_sel = None; cx.notify(); }
        }));
        let (row_at, sub_at) = (nav.row.clone(), nav.sub_bounds.clone());
        if !sub { sub_at.set(None); }
        // The kinds to make, then one 导入 row whose submenu holds the ways to bring things in, into
        // the same place: the same rows each time it opens, whichever "+" opened it.
        let import = MenuItem::new("create-import")
            // the glyph in an 18pt slot, so its label lines up with the kinds' 18pt marks above
            .leading(div().flex_none().w(px(18.)).flex().justify_center().child(icon("import", 16., crate::design::color::foreground()))).label(tr("导入", "Import")).submenu(true).open(sub).selected(sel == Some(n))
            .child(canvas(move |b, _, _| row_at.set(Some(b)), |_, _, _, _| {}).absolute().inset_0())
            .on_hover(hover_sub(true))
            .on_click(cx.listener(|w, _, _, cx| { w.create_nav.sub = true; cx.notify(); }));
        let focus = nav.focus.clone();
        let menu = Popover::new("create-items").menu().fit(crate::design::room(pos, corner)).w(px(menu_w::SM))
            .when_some(focus, |d, f| d.track_focus(&f))
            .on_key_down(cx.listener(|w, ev: &KeyDownEvent, window, cx| if w.create_menu_key(&ev.keystroke.key, window, cx) { cx.stop_propagation(); }))
            .on_mouse_down_out(cx.listener(move |w, ev: &MouseDownEvent, _, cx| {
                if sub_at.get().is_none_or(|b| !b.contains(&ev.position)) { w.create_menu = None; cx.notify(); }
            }))
            .children(made.into_iter().enumerate().map(|(i, r)| r.selected(sel == Some(i)).on_hover(hover_sub(false))))
            .child(crate::design::MenuSeparator::new()).child(import);
        let mut out = div().child(deferred(anchored().anchor(corner).position(pos).snap_to_window_with_margin(px(8.)).child(menu)).with_priority(3));
        // `DropdownMenuSubContent`: beside the menu, its first row level with 导入; on the left where the right has no room
        if let (true, Some(row)) = (sub, nav.row.get()) {
            let record = nav.sub_bounds.clone();
            let sub_sel = nav.sub_sel;
            let rows = self.import_items(parent, cx).into_iter().enumerate().map(|(i, r)| r.selected(sub_sel == Some(i)));
            let menu = Bounds::new(point(row.left() - px(crate::design::menu::PAD), row.top() - px(crate::design::menu::PAD)), size(px(menu_w::SM), px(0.)));
            out = out.child(deferred(crate::design::beside(menu, 4., false).child(
                Popover::new("create-import-menu").menu().submenu().w(px(menu_w::MD))
                    .child(canvas(move |b, _, _| record.set(Some(b)), |_, _, _, _| {}).absolute().inset_0())
                    .children(rows)
            )).with_priority(3));
        }
        Some(out.into_any_element())
    }

    /// Opens the 新建 menu `menu` (None shuts it), its keys its own while it is open.
    pub(crate) fn set_create_menu(&mut self, menu: Option<(Option<String>, Point<Pixels>, SharedString)>, window: &mut Window, cx: &mut Context<Self>) {
        let nav = &mut self.create_nav;
        nav.trigger = menu.as_ref().map(|(_, _, trigger)| trigger.clone());
        self.create_menu = menu.map(|(parent, pos, _)| (CreateTarget::Library(parent), pos));
        (nav.sub, nav.sel, nav.sub_sel) = (false, None, None);
        if self.create_menu.is_some() {
            let f = nav.focus.get_or_insert_with(|| cx.focus_handle()).clone();
            if !f.is_focused(window) { nav.back = window.focused(cx); }
            window.focus(&f, cx);
        }
        cx.notify();
    }

    /// Shuts a row's menu, or the 新建 menu unless it has the keys (its own Esc shuts its submenu
    /// first): whether one was open.
    pub(crate) fn close_list_menus(&mut self, window: &Window, cx: &mut Context<Self>) -> bool {
        let create = self.create_menu.is_some() && !self.create_nav.focus.as_ref().is_some_and(|f| f.is_focused(window));
        // a row's menu with the keys shuts itself on Esc and gives the focus back (`Popover::keyboard`)
        let row = self.row_menu.is_some() && !crate::design::menu_has_focus(window);
        if !row && !create { return false; }
        if row { self.row_menu = None; }
        if create { self.create_menu = None; }
        cx.notify();
        true
    }

    /// The 新建 menu's keys (Radix's DropdownMenu): ↑ ↓ Home End move, ↩ or Space picks, → opens 导入's
    /// submenu, ← and Esc shut it, then Esc (or Tab) the menu.
    fn create_menu_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some((CreateTarget::Library(parent), _)) = self.create_menu.clone() else { return false };
        let (n, m) = (self.create_list().len(), crate::transfer::import_list().len());
        let step = |at: Option<usize>, len: usize| match key {
            "down" => Some(at.map_or(0, |i| (i + 1).min(len - 1))),
            "up" => Some(at.map_or(len - 1, |i| i.saturating_sub(1))),
            "home" => Some(0),
            _ => Some(len - 1),
        };
        let nav = &mut self.create_nav;
        match key {
            "up" | "down" | "home" | "end" => if nav.sub { nav.sub_sel = step(nav.sub_sel, m) } else { nav.sel = step(nav.sel, n + 1) },
            "right" if !nav.sub && nav.sel == Some(n) => (nav.sub, nav.sub_sel) = (true, Some(0)),
            "left" | "escape" if nav.sub => (nav.sub, nav.sub_sel, nav.sel) = (false, None, Some(n)),
            "escape" | "tab" => self.create_menu = None,
            "enter" | "space" => match (nav.sub, nav.sub_sel, nav.sel) {
                (true, Some(i), _) => { let pick = crate::transfer::import_list()[i].4; self.run_import(pick, parent, window, cx); }
                (false, _, Some(i)) if i == n => (nav.sub, nav.sub_sel) = (true, Some(0)),
                (false, _, Some(i)) => { let make = self.create_list()[i].3; self.make(make, parent, window, cx); }
                _ => {}
            },
            "left" | "right" => {}
            _ => return false,
        }
        cx.notify();
        true
    }

    /// The kinds the 新建 menu makes, in order: id, illustration, label, what it makes.
    fn create_list(&self) -> Vec<(&'static str, &'static str, &'static str, Make)> {
        vec![
            ("create-document", "doc", tr("文档", "Document"), Make::Doc),
            ("create-markdown", "markdown", "Markdown", Make::Markdown),
            // 数据库 above 画板 (the maintainer, 2026-11-25: the more finished of the two first).
            ("create-table", "datatable", crate::settings::text(if crate::FEI_NOTES { "数据表" } else { "数据库" }), Make::Table),
            ("create-board", "board", crate::settings::text("画板"), Make::Board),
            ("create-folder", "folder", tr("文件夹", "Folder"), Make::Folder),
        ].into_iter().filter(|(_, _, _, make)| match make {
            Make::Markdown => !crate::FEI_NOTES,
            Make::Table => !crate::WEB_LIBRARY,
            _ => true,
        }).collect()
    }

    /// Makes `make` in `parent` (from a click or the keyboard).
    fn make(&mut self, make: Make, parent: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        (self.row_menu, self.create_menu) = (None, None);
        match make {
            Make::Doc => self.create_doc(false, parent, window, cx),
            Make::Markdown => self.create_doc(true, parent, window, cx),
            Make::Table => self.create_table(parent, window, cx),
            Make::Board => self.create_board(parent, window, cx),
            Make::Folder => self.new_folder(CreateTarget::Library(parent), None, window, cx),
        }
    }

    /// 新建's rows, making things in `parent`.
    pub(crate) fn create_rows(&self, parent: Option<String>, cx: &mut Context<Self>) -> Vec<crate::design::MenuItem> {
        // each kind its own solid, coloured mark (assets/illus/kinds), so a glance tells them apart
        self.create_list().into_iter().map(|(id, kind, label, make)| {
            let parent = parent.clone();
            crate::design::MenuItem::new(id).leading(img(format!("illus/kinds/{kind}.svg")).flex_none().size(px(18.))).label(label)
                .on_click(cx.listener(move |w, _, window, cx| w.make(make, parent.clone(), window, cx)))
        }).collect()
    }

    /// A folder's path from its top-level folder, as its page's header shows it.
    pub(crate) fn folder_crumbs(&self, id: &str, fold: bool, cx: &mut Context<Self>) -> Div {
        let id = id.to_string();
        let title = self.entries.iter().find(|e| e.id == id).map(|e| display_title(&e.title)).unwrap_or_else(|| tr("文件夹", "Folder").to_string());
        // 我的文档 › … › parent › this folder; a long path folds its middle into "…".
        let sep = || div().mx(px(3.)).flex_none().child(icon("chevron-right", 12., crate::ui::crumb_ink()));
        // A top-level folder's own row (two or more top-level folders) is the first crumb, by name.
        let path: Vec<_> = self.ancestors(&id).into_iter().filter(|e| crate::shared_store::top_of_row(&e.id).is_none()).collect();
        // a long path folds its middle into a "…" that opens the folded crumbs
        // `fold` (a tight header): every crumb between the top-level folder and this one folds.
        let (from, to) = if fold { (0, path.len()) } else { (1, path.len().saturating_sub(1)) };
        let folds = if fold { !path.is_empty() } else { path.len() > 2 };
        let mut more = folds.then(|| {
            let hidden: Vec<Crumb> = path[from..to].iter().map(|e| (display_title(&e.title), Some(e.id.clone()))).collect();
            self.crumb_more("folder-crumb-more", hidden, false, cx)
        });
        let link = |key: String, label: String, target: Option<String>| {
            // the ring goes round the box, so the clipping is the label's own
            crate::design::focus::focusable(div().id(SharedString::from(format!("folder-crumb-{key}"))).no_drag().flex_none().max_w(px(220.)).px(px(4.)).rounded(px(6.))
                .cursor_control()
                .text_color(crate::ui::crumb_ink()).hover(|s| s.text_color(crate::ui::crumb_page()))
                .child(div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(ui_text(label).optical())), 6.)
                .on_click(cx.listener(move |w, _, window, cx| match &target { Some(t) => w.open(t, window, cx), None => w.open_document_crumb_root(false, window, cx) }))
        };
        // The path starts at its top-level folder, by that folder's name (W5).
        let root = self.entries.iter().find(|e| e.id == id).map(|e| e.top.clone()).unwrap_or_default();
        // The path starts at its top-level folder (W5).
        let first = link("top".into(), self.folder_name(&root), self.top_crumb(&root)).into_any_element();
        // A top-level folder's own page is the top-level folder: its name is the page's title, not a crumb before it.
        let own = crate::shared_store::top_of_row(&id).is_some();
        let home = link("home".into(), self.breadcrumb_library_title().to_owned(), None).into_any_element();
        let mut crumbs = div().min_w_0().overflow_hidden().flex().items_center().text_size(px(crate::ui::CRUMB_SIZE)).line_height(px(20.))
            .when(crate::FEI_NOTES, |d| d.child(home).child(sep()))
            .when(!own && !self.store.is_session() && !crate::WEB_LIBRARY, |d| d.child(first));
        for (i, e) in path.iter().enumerate() {
            if folds && i >= from && i < to {
                if let Some(m) = more.take() { crumbs = crumbs.child(sep()).child(m); }
                continue;
            }
            crumbs = crumbs.child(sep()).child(link(e.id.clone(), display_title(&e.title), Some(e.id.clone())));
        }
        crumbs.when(!own, |d| d.child(sep())).child(div().min_w_0().px(px(4.)).overflow_hidden().whitespace_nowrap().text_ellipsis()
            .text_color(crate::ui::crumb_page()).child(ui_text(title).optical()))
    }

    /// The folder shown when no page is picked (`View::Default`): the documents folder, else the first top-level folder.
    /// iOS: the top-level folder the window opens on (there is no page above them): the one read in
    /// last, else the first that syncs, else the default folder (`default_folder`).
    pub(crate) fn start_top(&self, cx: &App) -> Option<String> {
        let tops = self.store.shown_tops();
        let synced = |k: &str| cx.try_global::<crate::cloud::Cloud>().is_some_and(|_| crate::cloud::Cloud::folder(k, cx).is_some());
        let last = self.entries.iter().filter(|e| e.meta.opened > 0 && tops.iter().any(|t| t.0 == e.top)).max_by_key(|e| e.meta.opened).map(|e| e.top.clone());
        last.or_else(|| tops.iter().find(|t| synced(&t.0)).map(|t| t.0.clone())).map(|k| crate::shared_store::top_row(&k)).or_else(|| self.default_folder())
    }

    pub(crate) fn copy_folder(&mut self, id: &str, cx: &mut Context<Self>) -> Option<String> {
        let ids = crate::tree::Tree::new(&self.entries).subtree(id);
        let mut copied = std::collections::HashMap::<String, String>::new();
        for key in ids {
            let Some(entry) = self.entries.iter().find(|e| e.id == key).cloned() else { continue };
            let parent = entry.meta.parent.as_ref().map(|p| copied.get(p).cloned().unwrap_or_else(|| p.clone()));
            let result = if entry.meta.folder.is_some() {
                let title = if key == id { crate::localized_format!("{} 副本", "{} copy", entry.title) } else { entry.title };
                self.store.create_folder(&title, parent.as_deref())
            } else {
                self.store.load(&key).and_then(|doc| self.store.create_from(&doc)).and_then(|new| {
                    self.store.set_parent(&new, parent.as_deref())?;
                    self.store.set_width(&new, entry.meta.width)?;
                    Ok(new)
                })
            };
            match result {
                Ok(new) => { copied.insert(key, new); }
                Err(e) => { self.show_toast_kind(crate::ui::ToastKind::Error, &e.to_string(), cx); return None; }
            }
        }
        copied.remove(id)
    }

    /// The first top-level folder's page, shown as the window first opens (after 开始使用).
    pub(crate) fn show_first_folder(&mut self, cx: &mut Context<Self>) {
        let Some(key) = self.store.shown_tops().first().map(|r| r.0.clone()) else { return };
        let row = crate::shared_store::top_row(&key);
        self.folder_current = Some(row.clone());
        self.view = View::Folder;
        self.expanded.insert(row);
        cx.notify();
    }

    pub(crate) fn default_folder(&self) -> Option<String> {
        let tops = self.store.shown_tops();
        let docs = crate::store::Store::legacy_dir();
        tops.iter().find(|r| r.2 == docs).or(tops.first()).map(|r| crate::shared_store::top_row(&r.0))
    }

    pub(crate) fn create_menu_is_from(&self, trigger: &str) -> bool {
        self.create_menu.is_some() && self.create_nav.trigger.as_deref() == Some(trigger)
    }

    /// A folder's page: one header row (the path on the left, the actions on
    /// the right), then its contents in the view picked.
    pub(crate) fn render_folder(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let id = self.folder_current.clone().unwrap_or_default();
        if self.is_shared() || crate::web_shared_route(&id) || crate::ui::web_compact() {
            return self.render_product_folder(window, cx);
        }
        let header = self.topbar(&id, window, cx);
        let children = self.level_entries(Some(&id));
        // 瀑布流 lists the pictures too; until they are read it shows nothing rather than the wrong view
        let view = self.page_view(&id, &children, cx);
        // a phone's page (in 批量管理 here) has no 瀑布流
        if !self.phone(window) && view.is_none_or(|v| v == crate::masonry::PageView::Masonry) {
            let body = self.render_masonry(&id, &children, window, cx).unwrap_or_else(|| div().flex_1().into_any_element());
            return div().size_full().flex().flex_col().child(header).child(body).into_any_element();
        }
        // the grid scrolls right up to the header: its 8 above the cards is inside the list (`render_page_grid`),
        // not a band between, where a scrolling row was cut off 8 under the header
        // a phone's 批量管理 keeps the cards its page had (`shows_grid`)
        let grid = if self.phone(window) { self.shows_grid(window) } else { view == Some(crate::masonry::PageView::Grid) } && !children.is_empty();
        let body = if children.is_empty() && self.first_downloading(&id, cx) {
            // its folder still coming down (a first download): the grid's skeleton cards, not 还是空的
            let avail = (self.pane_w(window) - 48.).max(1.);
            let n = (((avail + 16.) / (200. + 16.)).floor() as usize).clamp(1, 6);
            let col_w = (avail - 16. * (n - 1) as f32) / n as f32;
            div().pt(px(8.)).px(px(24.)).child(self.skeleton_cards(n * 2, 0, n, col_w, col_w * 6. / 5., 16., window)).into_any_element()
        } else if children.is_empty() {
            crate::trash::empty_state("illus/empty-list.svg", tr("这个文件夹还是空的", "This folder is empty")).into_any_element()
        } else {
            let items = if grid { self.render_page_grid(&children, window, cx) } else { self.render_page_list(&children, cx) };
            self.page_keys(items, children.iter().map(|e| e.id.clone()).collect(), window, cx)
        };
        div().size_full().flex().flex_col().child(header).when(!grid, |d| d.child(div().h(px(8.)).flex_none())).child(body).into_any_element()
    }

    fn render_product_folder(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let id = self.folder_current.clone().unwrap_or_default();
        let web_shared = crate::web_shared_route(&id);
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        let shared_root = self.web_shared_breadcrumb(&id);
        #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
        let shared_root = web_shared;
        let title = self.entries.iter().find(|e| e.id == id).map(|e| display_title(&e.title)).unwrap_or_else(|| tr("文件夹", "Folder").to_string());
        let mobile = crate::ui::web_compact();
        let pane_w = window.viewport_size().width - px(if !mobile && self.sidebar_open { self.sidebar_w(window) } else { 0. });
        let compact = pane_w < px(620.);
        // 我的文档 › … › parent › this folder; a long path folds its middle into "…".
        let sep = || div().mx(px(if compact { 2. } else { 4. })).flex_none().child(icon("chevron-right", crate::ui::navigation_icon_size(12.), crate::ui::crumb_ink()));
        let link = |key: String, label: String, target: Option<String>| {
            crate::gpui_compat::flex_shrink(div().id(SharedString::from(format!("folder-crumb-{key}"))).no_drag())
                .min_w_0().max_w(px(220.)).px(px(4.)).rounded(px(6.))
                .overflow_hidden().whitespace_nowrap().text_ellipsis().cursor_pointer()
                .text_color(crate::ui::crumb_ink()).hover(|s| s.text_color(crate::ui::crumb_page()))
                .when(key == "home" && cfg!(all(target_os = "macos", feature = "devtools")), |d| {
                    d.relative().child(self.home.track("folder-breadcrumb-root"))
                })
                .when(compact, |d| d.tip(&label, None))
                .child(ui_text(label))
                .when(self.confirm.is_none(), crate::ui::web_focus_button)
                .on_click(cx.listener(move |w, _, window, cx| match &target { Some(t) => w.open(t, window, cx),
                    #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))] None if w.is_shared() => w.return_to_shared_list(window, cx),
                    #[cfg(all(target_family = "wasm", feature = "web-sync"))] None => w.show_web_library_root(shared_root, cx),
                    #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
                    None => w.show_view(View::Home, cx) }))
        };
        // A root's own row (two or more roots) is the first crumb, by name.
        let path: Vec<_> = self.ancestors(&id).into_iter().filter(|e| crate::shared_store::root_of_row(&e.id).is_none()).collect();
        // A root's own page is the root: its name is the page's title, not a crumb before it.
        let own = crate::shared_store::root_of_row(&id).is_some();
        let mut crumbs = div().min_w_0().mr(px(8.)).overflow_hidden().flex().items_center().text_size(px(crate::ui::navigation_font_size())).line_height(px(crate::ui::navigation_line_height()))
            .when(!mobile, |d| d.child(link("home".into(), if self.is_shared() || shared_root { tr("共享文档", "Shared documents") } else { tr("我的文档", "My documents") }.into(), None)));
        let folded = if compact && path.len() > 1 { 0..path.len() }
            else if path.len() > 2 { 1..path.len() - 1 } else { 0..0 };
        for (i, e) in path.iter().enumerate().filter(|_| !mobile) {
            if folded.contains(&i) {
                if i == folded.start {
                    let hidden = path[folded.clone()].iter().map(|e| (display_title(&e.title), Some(e.id.clone()))).collect();
                    crumbs = crumbs.child(sep()).child(self.crumb_more("folder-crumb-more", hidden, shared_root, cx));
                }
                continue;
            }
            crumbs = crumbs.child(sep()).child(link(e.id.clone(), display_title(&e.title), Some(e.id.clone())));
        }
        crumbs = crumbs.when(!mobile && !own, |d| d.child(sep())).child(div().min_w(px(42.)).px(px(4.)).overflow_hidden().whitespace_nowrap().text_ellipsis()
            .text_color(crate::ui::crumb_page()).child(ui_text(title)));
        let doc = id.clone();
        let header = self.library_topbar(crumbs, self.batch_available() && !self.is_shared() && !web_shared, window, cx);
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        let header = header.when(web_shared && !crate::browser_sync::is_collection(&id), |d| {
            let item = id.clone();
            d.child(self.web_shared_access("web-folder-members", item, window, false, cx))
        });
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        let header = if self.is_shared() {
            header.when_some(self.shared_access_button(window, cx), |d, share| {
                d.child(crate::ui::toolbar_group(div().flex_none().child(share)))
            })
        } else {
            let target = id.clone();
            header.child(self.anchor_share_control(crate::ui::header_icon("folder-create-share", "share").tip(tr("共享", "Share"), None)
                .on_click(cx.listener(move |w, _, window, cx| w.create_shared_note(&target,window,cx)))))
        };
        let writable = !web_shared && (!self.is_shared() || self.can_create_in_shared_folder(Some(&id), cx));
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        let writable = (writable && crate::browser_sync::writable()) || crate::browser_sync::can_create_in_shared_folder(&id);
        let header = header.when(writable, |header| header
            .when(!crate::WEB_LIBRARY && !crate::FEI_MAC, |d| d.child(self.place_button("folder-more", Some(id.clone()), cx)))
            .when(!mobile && !web_shared && !crate::FEI_MAC, |d| d.child(self.import_button("folder-import", Some(id.clone()), cx)))
            .child(crate::ui::header_icon("folder-new", "plus")
                .child(self.home.track("create-folder"))
                .selected(self.create_menu.as_ref().is_some_and(|(_, pos)| self.home.anchor("create-folder").is_some_and(|b| crate::design::hang(b, crate::design::Align::Start, None).0 == *pos)))
                .tip(tr("新建", "New"), Some(crate::shortcuts::hint("workspace::NewDoc", "⌘ + N")))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |w, ev: &ClickEvent, _, cx| { let pos = w.home.anchor("create-folder").map_or(ev.position(), |b| point(b.left(), b.bottom() + px(4.))); let p = Some(doc.clone()); w.create_menu = if w.create_menu.is_some() { None } else { Some((CreateTarget::Library(p), pos)) }; cx.notify(); }))));
        let children = self.level_entries(Some(&id));
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        let children = std::rc::Rc::new(children.iter().cloned().map(|mut entry| {
            if let Some((pinned, starred)) = self.shared_child_marks(&entry.id, cx) {
                entry.meta.pinned = pinned;
                entry.meta.starred = starred;
            }
            entry
        }).collect::<Vec<_>>());
        let header = if self.batch.is_some() {
            self.library_batch_bar(&children, window, cx).into_any_element()
        } else { header.into_any_element() };
        let body = if children.is_empty() {
            let empty = if self.home.tab == crate::home::HomeTab::Starred { tr("这里还没有收藏的文档", "Nothing starred here yet") } else { tr("这个文件夹还是空的", "This folder is empty") };
            crate::trash::empty_state("illus/empty-list.svg", empty).into_any_element()
        } else if self.home.grid { self.render_home_grid(&children, true, window, cx) } else { self.render_home_list(&children, true, cx) };
        div().size_full().flex().flex_col().child(header).child(div().h(px(8.)).flex_none()).child(body).into_any_element()
    }

    pub(crate) fn folder_row_menu(&self, m: crate::app::RowMenu, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let (doc, folder, rename, mv, del) = (m.id.clone(), m.id.clone(), m.id.clone(), m.id.clone(), m.id.clone());
        let personal = !self.is_shared() || !self.entries.iter().any(|e| e.id == m.id && e.meta.folder.is_some());
        let folder = if personal { CreateTarget::PersonalSidebar(Some(folder)) } else { CreateTarget::Library(Some(folder)) };
        let row = |id: &'static str, glyph: &'static str, label: &'static str| crate::design::MenuItem::new(id).icon(glyph).label(label);
        let pos = if m.pos.x < px(0.) { point(-m.pos.x, m.pos.y + px(22.)) } else { m.pos };
        let star_id=m.id.clone();
        let starred=self.entries.iter().find(|entry|entry.id==star_id).is_some_and(|entry|entry.meta.starred>0);
        let create = m.from.is_none() && m.pos.x >= px(0.);
        let page = m.from.as_deref() == Some(crate::folder_page::header::TB_MORE);
        let sort_sub = crate::folder_page::row_sort_sub();
        let sort = !self.is_shared() && !crate::web_shared_route(&m.id);
        let copy = m.id.clone();
        let tab = m.id.clone();
        let side = m.id.clone();
        let mut out = vec![deferred(anchored().anchor(m.corner).position(pos).snap_to_window_with_margin(px(8.)).child(crate::design::Popover::new("folder-row-menu").menu().min_w(px(190.))
            .on_mouse_down_out(cx.listener(|w, ev: &MouseDownEvent, _, cx| {
                if !crate::folder_page::in_sort_sub(ev.position) { w.row_menu = None; cx.notify(); }
            }))
            .on_mouse_move(self.sort_sub_shut(sort_sub.clone(), cx))
            .keyboard(crate::docmenu::on_ws(cx, |w, cx| { w.row_menu = None; cx.notify(); }))
            .when(page, |d| d.child(row("fr-batch", "batch", crate::settings::text("批量管理"))
                .on_click(cx.listener(|w, _, _, cx| { w.row_menu = None; w.batch = Some(vec![]); w.batch_top = None; cx.notify(); }))))
            .when(create, |d| d.child(row("fr-new-doc", "doc", tr("新建文档", "New document")).on_click(cx.listener(move |w, _, window, cx| { w.row_menu = None;
                let doc = doc.clone();
                if personal { w.personal_action(window, cx, move |w, window, cx| w.new_child(&doc, window, cx)); }
                else { w.new_child(&doc, window, cx); } }))))
            .when(create && self.can_create_folder(&folder, cx), |d| d.child(row("fr-new-folder", "folder", tr("新建文件夹", "New folder")).on_click(cx.listener(move |w, _, window, cx| { w.row_menu = None; w.new_folder(folder.clone(), None, window, cx); }))))
            .when(sort && !cfg!(target_os = "ios"), |d| d
                .child(row("fr-tab", "plus", tr("在新标签页中打开", "Open in New Tab"))
                    .on_click(cx.listener(move |w, _, window, cx| { w.row_menu = None; w.open_in_new_tab(&tab, true, window, cx); })))
                .child(row("fr-side", "page-width", tr("在右侧打开", "Open to the Side"))
                    .on_click(cx.listener(move |w, _, window, cx| { w.row_menu = None; w.open_to_side(&side, window, cx); }))))
            .child(row("fr-star",if starred {"star-off"} else {"star"},if starred {tr("取消收藏","Remove from favorites")} else {tr("收藏","Add to favorites")})
                .on_click(cx.listener(move |w,_,window,cx| {
                    let id=star_id.clone();
                    w.row_menu=None;
                    if personal {w.personal_action(window,cx,move|w,_,cx|w.toggle_star(&id,cx));} else {w.toggle_star(&id,cx);}
                })))
            .child(row("fr-rename", "square-pen", tr("重命名", "Rename")).on_click(cx.listener(move |w, _, window, cx| {
                let rename = rename.clone();
                if personal { w.personal_action(window, cx, move |w, window, cx| w.start_rename(&rename, window, cx)); }
                else { w.start_rename(&rename, window, cx); }
            })))
            .when(sort && self.store.can_manage(&m.id), |d| d.child(row("fr-copy", "copy", tr("创建副本", "Duplicate")).on_click(cx.listener(move |w, _, window, cx| {
                w.row_menu = None;
                w.duplicate_doc(&copy, window, cx);
            }))))
            .child(row("fr-move", "folder-input", tr("移动到", "Move to")).on_click(cx.listener(move |w, _, window, cx| {
                let ids = vec![mv.clone()];
                if personal { w.personal_action(window, cx, move |w, window, cx| w.open_move(ids, window, cx)); }
                else { w.open_move(ids, window, cx); }
            })))
            .children({
                #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
                { let target = m.id.clone(); (personal && self.personal_row_can_share(&target, cx)).then(|| row("share-folder", "share", tr("共享文件夹", "Share folder"))
                    .on_click(cx.listener(move |w, _, window, cx| { w.row_menu = None;
                        let target = target.clone();
                        w.personal_action(window, cx, move |w, window, cx| w.create_shared_note(&target, window, cx)); }))) }
                #[cfg(not(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync")))]
                { None::<crate::design::MenuItem> }
            })
            .children({
                #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
                {
                    let target = m.id.clone();
                    self.object_link_available(cx).then(|| row("fr-copy-object-link", "copy", tr("复制链接", "Copy Link"))
                        .on_click(cx.listener(move |w, _, _, cx| w.copy_object_link(&target, None, personal, cx))))
                }
                #[cfg(not(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync")))]
                { None::<crate::design::MenuItem> }
            })
            .when(crate::WEB_LIBRARY, |d| {
                #[cfg(all(target_family = "wasm", feature = "web-sync"))]
                {
                    let target = m.id.clone();
                    d.when(crate::browser_sync::cloud_connected(), |d| d.child(row("fr-copy-object-link", "copy", tr("复制链接", "Copy Link"))
                        .on_click(cx.listener(move |w, _, _, cx| {
                            w.row_menu = None; cx.notify(); crate::browser_sync::copy_object_link(&target);
                        }))))
                }
                #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
                d
            })
            .when(sort, |d| d.child(self.folder_sort_row("fr-sort", crate::settings::text("排序"), m.sub, sort_sub.clone(), cx)))
            .child(row("fr-delete", "bin", tr("删除", "Delete")).destructive(true)
                .on_click(cx.listener(move |w, _, window, cx| {
                    let id = del.clone();
                    if personal { w.personal_action(window, cx, move |w, _, cx| w.ask_delete(&id, cx)); }
                    else { w.ask_delete(&id, cx); }
                })))
            ))
            .with_priority(2).into_any_element()];
        if sort { out.extend(self.folder_sort_sub(&m.id, m.sub, sort_sub, cx)); }
        out
    }
}

/// Where a breadcrumb goes: the default page (None), or a page or folder by id.
pub(crate) type Crumb = (String, Option<String>);

#[derive(Clone)]
pub(crate) struct CrumbMenu {
    key: &'static str,
    items: Vec<Crumb>,
    shared_root: bool,
    return_focus: Option<FocusHandle>,
}

impl Workspace {
    pub(crate) fn dismiss_crumb_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(menu) = self.crumb_menu.take() else { return false };
        if let Some(focus) = menu.return_focus { crate::gpui_compat::focus(window, &focus, cx); }
        cx.notify();
        true
    }

    pub(crate) fn open_document_crumb_root(&mut self, _shared_root: bool, window: &mut Window, cx: &mut Context<Self>) {
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        { let _ = window; self.show_web_library_root(_shared_root, cx); }
        #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
        self.navigate_breadcrumb_library(window, cx);
    }

    /// The measured BreadcrumbEllipsis trigger and its hidden folders.
    pub(crate) fn crumb_more(&self, key: &'static str, hidden: Vec<Crumb>, shared_root: bool, cx: &Context<Self>) -> crate::design::focus::Focusable {
        let path = hidden.iter().map(|c| c.0.as_str()).collect::<Vec<_>>().join(" / ");
        let open = self.crumb_menu.as_ref().is_some_and(|menu| menu.key == key);
        crate::design::focus::focusable(div().id(key).no_drag().relative().flex_none().size(px(20.)).flex().items_center().justify_center().rounded(px(4.)).cursor_control()
            .text_color(crate::ui::crumb_ink()).hover(|s| s.text_color(crate::ui::crumb_page())).when(open, |d| d.text_color(crate::ui::crumb_page()))
            .child(self.home.track(key)).child("…")
            .when(!open, |d| d.tip(&path, None)), 4.)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |w, _, window, cx| {
                if w.home.anchor(key).is_none() { return; }
                if open {
                    w.dismiss_crumb_menu(window, cx);
                } else {
                    let return_focus = window.focused(cx);
                    w.crumb_menu = Some(CrumbMenu { key, items: hidden.clone(), shared_root, return_focus });
                    crate::gpui_compat::focus(window, &w.focus, cx);
                    cx.notify();
                }
            }))
    }

    /// Use the same popover and rows for folded document and folder paths.
    pub(crate) fn render_crumb_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let CrumbMenu { key, items, shared_root, .. } = self.crumb_menu.clone()?;
        let bounds = self.home.anchor(key)?;
        let (pos, corner) = crate::design::hang(bounds, crate::design::Align::Start, None);
        let menu = crate::design::Popover::new("crumb-menu").menu().fit(crate::design::room(pos, corner)).min_w(px(180.)).max_w(px(320.))
            .on_mouse_down_out(cx.listener(move |w, event: &MouseDownEvent, _, cx| {
                if w.home.anchor(key).is_some_and(|b| b.contains(&event.position)) { return; }
                w.crumb_menu = None;
                cx.notify();
            }))
            .keyboard(crate::docmenu::on_ws(cx, |w, cx| { w.crumb_menu = None; cx.notify(); }))
            .children(items.into_iter().enumerate().map(|(i, (label, target))| crate::design::MenuItem::new(("crumb-item", i)).label(label)
                .on_click(cx.listener(move |w, _, window, cx| {
                    w.crumb_menu = None;
                    if let Some(target) = &target { w.open(target, window, cx); }
                    else { w.open_document_crumb_root(shared_root, window, cx); }
                    cx.notify();
                }))));
        Some(deferred(anchored().anchor(corner).position(pos).snap_to_window_with_margin(px(8.)).child(menu)).with_priority(3).into_any_element())
    }

    /// Where a path's top-level folder crumb goes: its own page when it has one, else the default page.
    pub(crate) fn top_crumb(&self, key: &str) -> Option<String> {
        let row = crate::shared_store::top_row(key);
        self.entries.iter().any(|e| e.id == row).then_some(row)
    }
}
