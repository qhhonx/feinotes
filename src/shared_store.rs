//! 主页 the windows share: every top-level folder's library behind one
//! handle. A call about a document goes to the top-level folder it is in; a new one goes
//! into its folder's top-level folder, else the top-level folder of the document in front (`active`),
//! else the first top-level folder. Nothing here crosses top-level folders: moves and links stay
//! inside one (docs/design/workspaces.md, W6 / W7).

use crate::store::*;
use crate::model::Document;
use anyhow::Result;
use fdl_core::vfs::PathExt as _;
use fdl_core::home::{AddError, RenameError, TopFolder, Home};
use std::{cell::RefCell, path::{Path, PathBuf}, rc::Rc, sync::{atomic::{AtomicBool, Ordering}, Arc}};

struct Shared {
    ws: Home,
    active: Option<String>,
    /// Each top-level folder's entries and 回收站 as last listed, so a background writer's
    /// list (one top-level folder's) can stand in for that top-level folder among the others.
    entries: Vec<(String, Vec<Entry>)>,
    trash: Vec<(String, Vec<TrashEntry>)>,
    /// `Store::set_place_by_hand` for every top-level folder, also those opened later.
    place_by_hand: bool,
    /// The first listing is still running off the main thread (`loading`):
    /// listing here reads no document, and whether anything was listed
    /// (after a write) meanwhile.
    loading: bool,
    listed_meanwhile: bool,
    /// `begin_relist` until `end_relist`.
    relisting: bool,
    #[cfg(all(target_os = "macos", feature = "cloudkit-sync"))]
    clipper_destination: Option<Option<String>>,
}

#[derive(Clone)]
pub struct SharedStore {
    state: Rc<RefCell<Shared>>,
    file_task: Arc<AtomicBool>,
    initial_root: PathBuf,
    shared: bool,
    session: bool,
}
pub struct FileTaskGuard(Arc<AtomicBool>);

impl Drop for FileTaskGuard {
    fn drop(&mut self) { self.0.store(false, Ordering::Release); }
}

/// With two or more top-level folders, each shows as a row at the top of the sidebar's
/// tree, its own top level inside it; this is that row's id. Only the
/// window sees these rows: a library is handed its own top level (`None`).
const TOP_ROW: &str = "top:";
pub fn top_row(key: &str) -> String { format!("{TOP_ROW}{key}") }
/// The top-level folder whose row `id` is.
pub fn top_of_row(id: &str) -> Option<&str> { id.strip_prefix(TOP_ROW) }

/// Said when something needs a top-level folder and none is open (or can be).
pub fn no_folder() -> anyhow::Error { anyhow::anyhow!("{}", crate::settings::tr("还没有打开任何文件夹", "No folder is open yet")) }

impl gpui::Global for SharedStore {}
impl SharedStore {
    pub fn open() -> Result<Self> {
        if crate::FEI_NOTES {
            let store = Store::open()?;
            let shared = crate::in_shared_note();
            #[cfg(all(feature = "editor-panel-example", any(target_os = "ios", target_os = "macos")))]
            let store = crate::editor_example::prepare(store, shared);
            return Ok(Self::from_store(store, shared));
        }
        Ok(Self::with_workspace(Home::load()))
    }
    fn from_store(store: Store, shared: bool) -> Self { Self::new(Home::single(store), true, shared) }
    #[cfg(all(test, target_os = "macos", feature = "cloudkit-sync"))]
    pub(crate) fn for_test(store: Store) -> Self { Self::from_store(store, false) }
    #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
    pub(crate) fn from_shared_store(store: Store) -> Self { Self::from_store(store, true) }
    #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
    pub(crate) fn only_session_reference(&self) -> bool { Rc::strong_count(&self.state) == 1 }
    pub fn root(&self) -> &Path { &self.initial_root }
    pub fn is_shared(&self) -> bool { self.shared }
    pub fn document_root(&self, id: &str) -> PathBuf {
        if self.is_session() { return self.root().to_owned(); }
        self.top_of(id).and_then(|key| self.top_path(&key)).unwrap_or_else(Store::root_dir)
    }
    pub fn is_session(&self) -> bool { self.session }
    pub fn with_workspace(ws: Home) -> Self { Self::new(ws, false, false) }
    fn new(ws: Home, session: bool, shared: bool) -> Self {
        let root = ws.first().map_or_else(Store::root_dir, |r| r.path.clone());
        let s = Self {
            state: Rc::new(RefCell::new(Shared { ws, active: None, entries: vec![], trash: vec![], place_by_hand: true, loading: false, listed_meanwhile: false, relisting: false,
                #[cfg(all(target_os = "macos", feature = "cloudkit-sync"))]
                clipper_destination: None,
            })),
            file_task: Arc::new(AtomicBool::new(false)), initial_root: root, shared, session,
        };
        if !session {
            if let Some(r) = s.state.borrow().ws.first() { Store::set_active_dir(&r.path); }
            s.folders_changed();
        }
        s
    }
    /// After roots came or went: whether there is a root's look to use.
    fn folders_changed(&self) { crate::settings::set_has_folders(self.state.borrow().ws.first().is_some()); }
    pub fn file_task_busy(&self) -> bool { self.file_task.load(Ordering::Acquire) }
    pub fn begin_file_task(&self) -> Option<FileTaskGuard> {
        self.file_task.compare_exchange(false, true, Ordering::AcqRel, Ordering::Relaxed).is_ok().then(|| FileTaskGuard(self.file_task.clone()))
    }

    // ---- top-level folders

    /// The roots, in sidebar order: (key, name, path, error).
    pub fn top_folders(&self) -> Vec<(String, String, PathBuf, Option<String>)> {
        self.state.borrow().ws.folders.iter().map(|r: &TopFolder| (r.key.clone(), r.name(), r.path.clone(), r.error.clone())).collect()
    }
    pub fn add_folder(&self, dir: &Path) -> std::result::Result<String, AddError> { if self.is_session() { return Err(AddError::Other("当前文档库由飞记管理".into())); } let r = self.state.borrow_mut().ws.add(dir); self.folders_changed(); r }
    pub fn remove_folder(&self, key: &str) -> Result<()> {
        anyhow::ensure!(!self.is_session(), "当前文档库由飞记管理");
        let mut sh = self.state.borrow_mut();
        if let Some(s) = sh.ws.store(key) { let _ = s.flush_view_state(); }
        sh.ws.remove(key)?;
        if sh.active.as_deref() == Some(key) {
            sh.active = None;
            if let Some(r) = sh.ws.first() { Store::set_active_dir(&r.path); }
        }
        drop(sh);
        self.folders_changed();
        Ok(())
    }
    pub fn retry_folder(&self, key: &str) { self.state.borrow_mut().ws.retry(key) }
    /// The top-level folders the window shows: those open (one gone from the disk is not shown).
    pub fn shown_tops(&self) -> Vec<(String, String, PathBuf, Option<String>)> { self.top_folders().into_iter().filter(|r| r.3.is_none()).collect() }
    /// Each top-level folder against the disk: one whose folder is gone (no `.quiet/format.json`
    /// any more) closes and leaves the window; one gone before that is back opens again.
    /// The keys lost and found.
    pub fn check_presence(&self) -> (Vec<String>, Vec<String>) {
        if self.is_session() { return (vec![], vec![]); }
        let mut sh = self.state.borrow_mut();
        let here = |p: &Path| p.join(crate::store::INTERNAL).join("format.json").fs_exists();
        let lost: Vec<String> = sh.ws.folders.iter().filter(|r| r.store.is_some() && !here(&r.path)).map(|r| r.key.clone()).collect();
        let back: Vec<String> = sh.ws.folders.iter().filter(|r| r.store.is_none() && here(&r.path)).map(|r| r.key.clone()).collect();
        for k in &lost { sh.ws.lose(k, crate::settings::tr("文件夹不在原来的位置了", "The folder is no longer where it was").to_string()); sh.entries.retain(|(e, _)| e != k); }
        for k in &back { sh.ws.retry(k); }
        let back = back.into_iter().filter(|k| sh.ws.store(k).is_some()).collect();
        (lost, back)
    }
    /// The window's rows from what was last listed, without reading the disk.
    pub fn listed_rows(&self) -> Vec<Entry> {
        let all: Vec<Entry> = self.state.borrow().entries.iter().flat_map(|(_, v)| v.iter().cloned()).collect();
        self.with_top_rows(all)
    }
    /// 重命名 a top-level folder: its folder on disk (2.11). Ids and the key stay.
    pub fn rename_folder_top(&self, key: &str, name: &str) -> std::result::Result<PathBuf, RenameError> {
        if self.is_session() { return Err(RenameError::Fixed); }
        let mut sh = self.state.borrow_mut();
        let r = sh.ws.rename(key, name);
        // Writing `folders.json` points `active_dir` at the first top-level folder; the one in front stays in front.
        let front = sh.active.clone().and_then(|k| sh.ws.folder(&k).filter(|r| r.store.is_some()).map(|r| r.path.clone())).or_else(|| sh.ws.first().map(|r| r.path.clone()));
        if let Some(p) = front { Store::set_active_dir(&p); }
        r
    }
    pub fn can_rename_folder_top(&self, key: &str) -> bool { !self.is_session() && self.state.borrow().ws.can_rename(key) }
    /// Where a 快速笔记 goes: the root picked in Settings while it is open, else the first open one.
    pub fn quick_note_folder(&self) -> Option<String> {
        if self.is_session() { return None; }
        self.state.borrow().ws.quick_note_folder(&crate::settings::prefs().quick_note_folder).map(|r| r.key.clone())
    }
    pub fn top_path(&self, key: &str) -> Option<PathBuf> { self.state.borrow().ws.folder(key).map(|r| r.path.clone()) }
    /// The root `id` is in (a root's row: that root).
    pub fn can_manage(&self, id: &str) -> bool {
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        { crate::browser_sync::can_manage(id) }
        #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
        { top_of_row(id).is_none() }
    }

    pub fn top_of(&self, id: &str) -> Option<String> {
        if self.is_session() { return Some("session".into()); }
        if let Some(k) = top_of_row(id) { return Some(k.to_string()); }
        self.state.borrow_mut().ws.owner(id)
    }
    /// The root folder holding `path`, if one is open.
    pub fn folder_of_path(&self, path: &Path) -> Option<String> { self.state.borrow().ws.folder_of_path(path).map(|r| r.key.clone()) }

    /// The document in front is `id`: new ones without a folder go to its
    /// top-level folder, and images, 数据表 and 画板 resolve against it.
    /// True when that is another top-level folder than before (its look should take over).
    pub fn set_active(&self, id: &str) -> bool {
        let key = self.top_of(id);
        key.is_some_and(|k| self.set_active_top(&k))
    }
    /// `set_active` for root `key`; true when the root in front changed.
    pub fn set_active_top(&self, key: &str) -> bool {
        if self.is_session() { return false; }
        let mut sh = self.state.borrow_mut();
        let Some(path) = sh.ws.folder(key).filter(|r| r.store.is_some()).map(|r| r.path.clone()) else { return false };
        let changed = Store::root_dir() != path;
        Store::set_active_dir(&path);
        sh.active = Some(key.to_string());
        changed
    }
    /// The root things go to when nothing else says: the active one, else the first.
    pub fn active_top(&self) -> Option<String> {
        let sh = self.state.borrow();
        sh.active.clone().filter(|k| sh.ws.folder(k).is_some_and(|r| r.store.is_some())).or_else(|| sh.ws.first().map(|r| r.key.clone()))
    }

    // ---- routing

    /// `f` on the library `id` is in.
    fn on<R>(&self, id: &str, f: impl FnOnce(&mut Store) -> R) -> Option<R> {
        let mut sh = self.state.borrow_mut();
        if self.is_session() { return sh.ws.store("session").map(f); }
        match top_of_row(id) { Some(key) => sh.ws.store(key), None => sh.ws.store_of(id) }.map(f)
    }
    fn on_res<R>(&self, id: &str, f: impl FnOnce(&mut Store) -> Result<R>) -> Result<R> {
        self.on(id, f).unwrap_or_else(|| Err(anyhow::anyhow!("文档或文件夹不存在")))
    }
    /// `f` on the library a new entry in `parent` goes to, with `parent` as
    /// that library sees it (a top-level folder's own row is its top level).
    fn put<R>(&self, parent: Option<&str>, f: impl FnOnce(&mut Store, Option<&str>) -> Result<R>) -> Result<R> {
        if self.is_session() {
            let mut sh = self.state.borrow_mut();
            let by_hand = sh.place_by_hand;
            let store = sh.ws.store("session").ok_or_else(no_folder)?;
            store.set_place_by_hand(by_hand);
            return f(store, parent);
        }
        let (key, real) = match parent.and_then(top_of_row) { Some(k) => (Some(k.to_string()), None), None => (match parent { Some(p) => self.top_of(p), None => self.active_top() }, parent) };
        let mut sh = self.state.borrow_mut();
        let by_hand = sh.place_by_hand;
        let s = key.and_then(|k| sh.ws.store(&k)).ok_or_else(no_folder)?;
        s.set_place_by_hand(by_hand);
        f(s, real)
    }
    /// Whether new pages get a hand-order number: only under 手动排序.
    pub fn set_place_by_hand(&self, on: bool) { self.state.borrow_mut().place_by_hand = on; }
    /// `f` on the library `id` is in, else (no id) the active top-level folder's.
    pub fn with<R>(&self, id: Option<&str>, f: impl FnOnce(&mut Store) -> Result<R>) -> Result<R> {
        match id { Some(id) => self.on_res(id, f), None => self.put(None, |s, _| f(s)) }
    }
    /// `f` on every open top-level folder's library.
    pub fn each(&self, mut f: impl FnMut(&mut Store)) {
        for r in self.state.borrow_mut().ws.folders.iter_mut() { if let Some(s) = r.store.as_mut() { f(s); } }
    }

    pub fn adopt_listing(&self, entries: &[Entry]) {
        if self.is_session() { self.each(|s| s.adopt_listing(entries)); }
    }
    #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
    pub fn save_sqlite_with<T>(&mut self, id: &str, doc: &Document, sync: impl FnOnce(&rusqlite::Transaction<'_>, i64) -> Result<T>) -> Result<(Meta, T)> {
        self.on_res(id, |s| s.save_sqlite_with(id, doc, sync))
    }
    pub fn take_warnings(&self) -> Vec<String> { self.state.borrow_mut().ws.take_warnings() }
    #[cfg(all(target_family = "wasm", feature = "web-sync"))]
    pub fn list(&mut self) -> Vec<Entry> {
        { return crate::browser_sync::entries(); }
    }

    #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
    pub fn list(&mut self) -> Vec<Entry> {
        if self.is_session() { return self.on("", Store::list).unwrap_or_default(); }
        let all = {
            let mut sh = self.state.borrow_mut();
            let parse = !sh.loading;
            sh.listed_meanwhile |= !parse;
            let all = sh.ws.list_with(parse);
            let keys: Vec<String> = sh.ws.folders.iter().map(|r| r.key.clone()).collect();
            sh.entries = keys.into_iter().map(|k| { let v: Vec<Entry> = all.iter().filter(|e| e.top == k).cloned().collect(); (k, v) }).collect();
            all
        };
        self.with_top_rows(all)
    }
    /// The rows as last listed, each top-level folder's under its key, without reading the
    /// disk: for a view that only looks documents up (数据表's 笔记 cells).
    pub fn listed<R>(&self, f: impl FnOnce(&[(String, Vec<Entry>)]) -> R) -> R { f(&self.state.borrow().entries) }
    /// Bring a listed row up to date after a save made outside a window's own list, for `listed`'s readers.
    pub fn update_listed(&self, id: &str, f: impl FnOnce(&mut Entry)) {
        if let Some(e) = self.state.borrow_mut().entries.iter_mut().flat_map(|r| r.1.iter_mut()).find(|e| e.id == id) { f(e); }
    }
    /// The first listing goes off the main thread: until `end_loading`,
    /// `list` reads no document (one opened from the Finder still works).
    pub fn begin_loading(&self) { let mut sh = self.state.borrow_mut(); sh.loading = true; sh.listed_meanwhile = false; }
    /// Takes over each top-level folder's `tree_writer` that listed it; true
    /// when something was written (and listed) meanwhile, so a `list` is due.
    pub fn end_loading(&self, done: Vec<(String, Store)>) -> bool {
        let mut sh = self.state.borrow_mut();
        for (key, w) in done { if let Some(s) = sh.ws.store(&key) { s.adopt(w); } }
        sh.loading = false;
        std::mem::take(&mut sh.listed_meanwhile)
    }
    pub fn loading(&self) -> bool { self.state.borrow().loading }
    /// Writers to list top-level folders `keys` again off the main thread, each with
    /// its library's `Store::writes` now; `None` while another listing runs.
    pub fn begin_relist(&self, keys: &[String]) -> Option<Vec<(String, u64, Store)>> {
        let mut sh = self.state.borrow_mut();
        if self.is_session() || sh.relisting || sh.loading { return None }
        sh.relisting = true;
        Some(keys.iter().filter_map(|k| { let s = sh.ws.store(k)?; Some((k.clone(), s.writes(), s.tree_writer())) }).collect())
    }
    /// What the writers listed: taken over where nothing was written meanwhile, else
    /// that top-level folder is listed here. The window's rows.
    pub fn end_relist(&self, done: Vec<(String, u64, Store, Vec<Entry>)>) -> Vec<Entry> {
        self.state.borrow_mut().relisting = false;
        let mut out = None;
        for (key, n, w, entries) in done {
            let fresh = {
                let mut sh = self.state.borrow_mut();
                match sh.ws.store(&key) { Some(s) if s.writes() == n => { s.adopt(w); Some(entries) } Some(s) => Some(s.list()), None => None }
            };
            if let Some(e) = fresh { out = Some(self.replace_listed_entries(&key, e)); }
        }
        out.unwrap_or_else(|| { let all: Vec<Entry> = self.state.borrow().entries.iter().flat_map(|(_, v)| v.iter().cloned()).collect(); self.with_top_rows(all) })
    }
    /// A writer of top-level folder `key` done writing and listing (an import): its library
    /// takes over what it read and wrote, and every top-level folder's entries with `entries` for `key`.
    pub fn adopt_listed(&self, key: &str, writer: Store, entries: Vec<Entry>) -> Vec<Entry> {
        if self.is_session() { return self.clone().list(); }
        if let Some(s) = self.state.borrow_mut().ws.store(key) { s.adopt(writer); }
        self.replace_listed_entries(key, entries)
    }
    /// Whether top-level folders show as rows of the tree: always, one or many (主页 is the one root,
    /// every top-level folder a folder under it, with a page and a "+" of its own; 2026-11-25).
    pub fn top_rows(&self) -> bool { !self.is_session() && !self.state.borrow().ws.folders.is_empty() }
    /// `entries` as the window shows them: a row for each top-level folder, holding what is at its top level.
    fn with_top_rows(&self, mut entries: Vec<Entry>) -> Vec<Entry> {
        if !self.top_rows() { return entries; }
        for e in entries.iter_mut().filter(|e| e.meta.parent.is_none() && !e.meta.local() && !e.top.is_empty()) {
            e.meta.parent = Some(top_row(&e.top));
            // Its place at the top of its top-level folder, now that it sits in the top-level folder's row.
            e.meta.order = e.meta.top_order.unwrap_or(0);
        }
        // a top-level folder gone from the disk has no row (`check_presence`)
        for (i, (key, name, _, _)) in self.shown_tops().into_iter().enumerate() {
            let meta = Meta { folder: Some(name.clone()), top_order: Some(i as u64 + 1), ..Default::default() };
            entries.push(Entry { id: top_row(&key), meta, title: name, icon: None, body: Default::default(), reminders: vec![], links: vec![], note: None, top: key });
        }
        entries
    }
    /// A `Meta` a library hands back for `id`, as the window's rows hold it
    /// (`with_top_rows`): at a top-level folder's top level, under that top-level folder's row.
    pub fn as_row(&self, id: &str, mut m: Meta) -> Meta {
        if m.parent.is_none() && !m.local() && self.top_rows() && let Some(k) = self.top_of(id) {
            m.parent = Some(top_row(&k));
            m.order = m.top_order.unwrap_or(0);
        }
        m
    }
    /// `parent` as its library sees it: a top-level folder's row is that top-level folder's top level.
    pub fn real_parent<'a>(&self, parent: Option<&'a str>) -> Option<&'a str> { parent.filter(|p| top_of_row(p).is_none()) }
    /// Every top-level folder's entries, top-level folder `key`'s replaced by `fresh` (a background
    /// writer's list of that top-level folder).
    pub fn merge_entries(&self, key: &str, fresh: Vec<Entry>) -> Vec<Entry> {
        if self.is_session() { return fresh; }
        if let Some(store) = self.state.borrow_mut().ws.store(key) { store.adopt_listing(&fresh); }
        self.replace_listed_entries(key, fresh)
    }

    pub(crate) fn replace_listed_entries(&self, key: &str, mut fresh: Vec<Entry>) -> Vec<Entry> {
        for e in &mut fresh { e.top = key.to_string(); }
        let mut sh = self.state.borrow_mut();
        let order: Vec<String> = sh.ws.folders.iter().map(|r| r.key.clone()).collect();
        match sh.entries.iter_mut().find(|(k, _)| k == key) { Some((_, v)) => *v = fresh, None => sh.entries.push((key.to_string(), fresh)) }
        let mut out = vec![];
        for k in order { if let Some((_, v)) = sh.entries.iter().find(|(x, _)| *x == k) { out.extend(v.iter().cloned()); } }
        drop(sh);
        self.with_top_rows(out)
    }
    /// `merge_entries` for the 回收站.
    pub fn merge_trash(&self, key: &str, fresh: Vec<TrashEntry>) -> Vec<TrashEntry> {
        if self.is_session() { return fresh; }
        let mut sh = self.state.borrow_mut();
        let order: Vec<String> = sh.ws.folders.iter().map(|r| r.key.clone()).collect();
        match sh.trash.iter_mut().find(|(k, _)| k == key) { Some((_, v)) => *v = fresh, None => sh.trash.push((key.to_string(), fresh)) }
        let mut out = vec![];
        for k in order { if let Some((_, v)) = sh.trash.iter().find(|(x, _)| *x == k) { out.extend(v.iter().cloned()); } }
        out
    }
    #[cfg(all(target_family = "wasm", feature = "web-sync"))]
    pub fn load(&self, id: &str) -> Result<Document> {
        { return crate::browser_sync::load(id); }
    }

    #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
    pub fn load(&self, id: &str) -> Result<Document> { self.on_res(id, |s| s.load(id)) }
    /// The file of `id` while it is still only in iCloud (#406).
    pub fn cloud_only(&self, id: &str) -> Option<std::path::PathBuf> { self.on(id, |s| s.cloud_only(id)).flatten() }
    #[cfg(all(target_family = "wasm", feature = "web-sync"))]
    pub fn load_for_edit(&self, id: &str, shared: bool) -> Result<Document> {
        { let _ = shared; return crate::browser_sync::load(id); }
    }

    #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
    pub fn load_for_edit(&self, id: &str, shared: bool) -> Result<Document> { self.on_res(id, |s| s.load_for_edit(id, shared)) }
    pub fn forget_loaded(&self, id: &str) { self.on(id, |s| s.forget_loaded(id)); }
    pub fn recover_later(&self, doc: &Document) -> Result<()> { self.put(None, |s, _| s.recover_later(doc)) }
    pub fn save(&mut self, id: &str, doc: &Document) -> Result<Meta> { self.on_res(id, |s| s.save(id, doc)).map(|m| self.as_row(id, m)) }
    pub fn create_from(&mut self, doc: &Document) -> Result<String> { self.create_from_in(doc, None) }
    #[cfg(all(target_family = "wasm", feature = "web-sync"))]
    pub fn size_of(&self, id: &str, doc: &Document) -> u64 {
        {
            let scope = crate::browser_shared::is_route(id).then_some(id);
            crate::docxml::serialize(doc).len() as u64 + doc.asset_sources().into_iter()
                .filter_map(|src| crate::browser_sync::asset_size(&src, scope)).sum::<u64>()
        }
    }

    #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
    pub fn size_of(&self, id: &str, doc: &Document) -> u64 { self.on(id, |s| s.size_of(id, doc)).unwrap_or(0) }
    #[cfg(all(target_family = "wasm", feature = "web-sync"))]
    pub fn list_trash(&mut self) -> Vec<TrashEntry> {
        { crate::browser_sync::list_trash() }
    }

    #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
    pub fn list_trash(&mut self) -> Vec<TrashEntry> {
        let mut sh = self.state.borrow_mut();
        let mut lists = vec![];
        for r in sh.ws.folders.iter_mut() { if let Some(s) = r.store.as_mut() { lists.push((r.key.clone(), s.list_trash())); } }
        let out = lists.iter().flat_map(|(_, v)| v.iter().cloned()).collect();
        sh.trash = lists;
        out
    }
    pub fn restore(&mut self, id: &str) -> Result<bool> {
        if self.is_session() { return self.on_res(id, |s| s.restore(id)); }
        let mut sh = self.state.borrow_mut();
        let s = sh.ws.folders.iter_mut().filter_map(|r| r.store.as_mut()).find_map(|s| s.trashed(id).then_some(s)).ok_or_else(|| anyhow::anyhow!("回收站里没有这篇文档"))?;
        s.restore(id)
    }
    /// The root whose 回收站 holds `id`.
    pub fn trash_top(&self, id: &str) -> Option<String> {
        if self.is_session() { return Some("session".into()); }
        self.state.borrow_mut().ws.folders.iter_mut().find_map(|r| r.store.as_mut().is_some_and(|s| s.trashed(id)).then(|| r.key.clone()))
    }
    #[cfg(all(target_family = "wasm", feature = "web-sync"))]
    pub fn set_width(&mut self, id: &str, width: PageWidth) -> Result<()> { self.update_meta(id, |m| m.width = width) }
    #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
    pub fn set_width(&mut self, id: &str, width: PageWidth) -> Result<()> { self.on_res(id, |s| s.set_width(id, width)) }
    #[cfg(all(target_family = "wasm", feature = "web-sync"))]
    pub fn update_meta(&mut self, id: &str, f: impl FnOnce(&mut Meta)) -> Result<()> {
        { return crate::browser_sync::update_meta(id, f); }
    }

    #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
    pub fn update_meta(&mut self, id: &str, f: impl FnOnce(&mut Meta)) -> Result<()> { self.on_res(id, |s| s.update_meta(id, f)) }
    #[cfg(all(target_family = "wasm", feature = "web-sync"))]
    pub fn set_catalogue(&mut self, id: &str, pinned: bool) -> Result<()> { self.update_meta(id, |m| m.catalogue_closed = !pinned) }
    #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
    pub fn set_catalogue(&mut self, id: &str, pinned: bool) -> Result<()> { self.on_res(id, |s| s.set_catalogue(id, pinned)) }
    /// 应用级 settings: this computer's, the same whatever root is in front.
    #[cfg(all(target_family = "wasm", feature = "web-sync"))]
    pub fn settings(&self) -> Settings {
        return crate::browser_sync::settings();
    }

    #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
    pub fn settings(&self) -> Settings { if self.is_session() { self.on("", |s| s.settings()).unwrap_or_default() } else { Store::app_settings() } }
    #[cfg(all(target_family = "wasm", feature = "web-sync"))]
    pub fn save_settings(&self, s: &Settings) -> Result<()> {
        return crate::browser_sync::save_settings(s);
    }

    #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
    pub fn save_settings(&self, s: &Settings) -> Result<()> {
        if !self.is_session() { return Store::save_app_settings(s); }
        self.on_res("", |store| store.save_settings(s))?;
        #[cfg(all(target_os = "macos", feature = "cloudkit-sync"))]
        {
            self.state.borrow_mut().clipper_destination = Some(s.clipper_folder.as_ref().or(s.clipper_inbox.as_ref()).cloned());
        }
        Ok(())
    }
    #[cfg(all(target_os = "macos", feature = "cloudkit-sync"))]
    pub(crate) fn is_clipper_destination(&self, id: &str) -> bool {
        if self.is_shared() || !self.is_session() { return false; }
        if self.state.borrow().clipper_destination.is_none() {
            let settings = self.settings();
            self.state.borrow_mut().clipper_destination = Some(settings.clipper_folder.or(settings.clipper_inbox));
        }
        self.state.borrow().clipper_destination.as_ref().and_then(|id| id.as_deref()) == Some(id)
    }
    #[cfg(all(target_os = "macos", feature = "cloudkit-sync"))]
    pub(crate) fn refresh_clipper_destination(&self) { self.state.borrow_mut().clipper_destination = None; }
    /// 版本历史's snapshots kept per document: the root in front's (根级, 2.1).
    pub fn history_limit(&self) -> u32 { self.put(None, |s, _| Ok(s.settings().history_limit())).unwrap_or_else(|_| fdl_core::versions::default_history_limit()) }
    pub fn set_history_limit(&self, n: u32) -> Result<()> { self.put(None, |s, _| { let mut v = s.settings(); v.set_history_limit(n); s.save_settings(&v) }) }
    pub fn scroll_top(&self, id: &str) -> Option<(usize, f32)> { self.on(id, |s| s.scroll_top(id)).flatten() }
    pub fn flush_view_state(&self) -> Result<()> {
        let mut r = Ok(());
        self.each(|s| if let Err(e) = s.flush_view_state() { r = Err(e) });
        r
    }
    #[cfg(all(target_family = "wasm", feature = "web-sync"))]
    pub fn versions(&self, id: &str) -> Vec<fdl_core::versions::Version> {
        return crate::browser_sync::versions(id);
    }

    #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
    pub fn versions(&self, id: &str) -> Vec<fdl_core::versions::Version> {
        let mut versions = self.on(id, |s| s.versions(id)).unwrap_or_default();
        for v in &mut versions {
            if v.label.is_none() && fdl_core::versions::is_failed_edit(&v.name) {
                v.label = Some(crate::settings::tr("本机未保存的草稿", "Local unsaved draft").into());
            }
        }
        versions
    }
    #[cfg(all(target_family = "wasm", feature = "web-sync"))]
    pub fn version_diff(&self, id: &str, name: &str, baseline: Option<&str>) -> Result<Vec<fdl_core::diff::Line>> {
        return crate::browser_sync::version_diff(id, name, baseline);
    }

    #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
    pub fn version_diff(&self, id: &str, name: &str, baseline: Option<&str>) -> Result<Vec<fdl_core::diff::Line>> { self.on_res(id, |s| s.version_diff(id, name, baseline)) }
    #[cfg(all(target_family = "wasm", feature = "web-sync"))]
    pub fn version_document(&self, id: &str, name: &str) -> Result<Document> {
        return crate::browser_sync::version_document(id, name);
    }

    #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
    pub fn version_document(&self, id: &str, name: &str) -> Result<Document> { self.on_res(id, |s| s.version_document(id, name)) }
    #[cfg(all(target_family = "wasm", feature = "web-sync"))]
    pub fn set_version_label(&self, id: &str, name: &str, label: Option<&str>) -> Result<()> {
        return crate::browser_sync::set_version_label(id, name, label);
    }

    #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
    pub fn set_version_label(&self, id: &str, name: &str, label: Option<&str>) -> Result<()> { self.on_res(id, |s| s.set_version_label(id, name, label)) }
    #[cfg(all(target_family = "wasm", feature = "web-sync"))]
    pub fn delete_version(&self, id: &str, name: &str) -> Result<()> {
        return crate::browser_sync::delete_version(id, name);
    }

    #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
    pub fn delete_version(&self, id: &str, name: &str) -> Result<()> { self.on_res(id, |s| s.delete_version(id, name)) }
    #[cfg(all(target_family = "wasm", feature = "web-sync"))]
    pub fn restore_version(&self, id: &str, name: &str) -> Result<Document> {
        return crate::browser_sync::restore_version(id, name);
    }

    #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
    pub fn restore_version(&self, id: &str, name: &str) -> Result<Document> { self.on_res(id, |s| s.restore_version(id, name)) }
    #[cfg(all(target_family = "wasm", feature = "web-sync"))]
    pub fn save_version_now(&self, id: &str) -> Result<bool> {
        return crate::browser_sync::save_version(id);
    }

    #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
    pub fn save_version_now(&self, id: &str) -> Result<bool> { self.on_res(id, |s| s.save_version_now(id)) }
    #[cfg(all(target_family = "wasm", feature = "web-sync"))]
    pub fn rename(&mut self, id: &str, title: &str) -> Result<Meta> {
        { crate::browser_sync::rename(id, title) }
    }

    #[cfg(all(target_family = "wasm", feature = "web-sync"))]
    pub fn touch(&mut self, id: &str) -> Option<Meta> {
        { return crate::browser_sync::touch(id); }
    }

    #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
    pub fn touch(&mut self, id: &str) -> Option<Meta> { self.on(id, |s| s.touch(id)).flatten().map(|m| self.as_row(id, m)) }
    #[cfg(all(target_family = "wasm", feature = "web-sync"))]
    pub fn create_folder(&mut self, title: &str, parent: Option<&str>) -> Result<String> {
        { crate::browser_sync::create_folder(title, parent) }
    }

    #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
    pub fn create_folder(&mut self, title: &str, parent: Option<&str>) -> Result<String> { self.put(parent, |s, parent| s.create_folder(title, parent)) }
    pub fn accept_file_title(&self, id: &str, title: &str) -> Result<()> { self.on_res(id, |s| s.accept_file_title(id, title)) }
    #[cfg(all(target_family = "wasm", feature = "web-sync"))]
    pub fn initialize_manual_order(&mut self) -> Result<bool> {
        crate::browser_sync::initialize_manual_order().map(|()| true)
    }

    #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
    pub fn initialize_manual_order(&mut self) -> Result<bool> {
        // SQLite hand order is already durable; shared ranks belong to the collaboration catalogue.
        // FORMAT 6 initialization only applies to file-backed top-level folders.
        if self.is_session() { return Ok(false); }
        let mut r = Ok(false);
        self.each(|s| match s.initialize_manual_order() { Err(e) => r = Err(e), Ok(true) => if let Ok(changed) = &mut r { *changed = true }, Ok(false) => {} });
        r
    }
    /// One journal of file changes across every top-level folder.
    pub fn track_file_changes(&mut self) -> FileChanges {
        let mut sh = self.state.borrow_mut();
        let mut stores = sh.ws.folders.iter_mut().filter_map(|r| r.store.as_mut());
        let Some(first) = stores.next() else { return FileChanges::none() };
        let changes = first.track_file_changes();
        for s in stores { s.share_file_changes(&changes); }
        changes
    }
    /// A copy of the library `id` is in (else the active top-level folder's) and its
    /// top-level folder's key, for writes off the main thread; what it lists afterwards
    /// goes back through `merge_entries`.
    pub fn tree_writer(&self, id: Option<&str>) -> Option<(String, Store)> {
        if self.is_session() { return self.top_writer("session").map(|s| ("session".into(), s)); }
        let key = match id { Some(id) => self.top_of(id), None => self.active_top() }?;
        let mut sh = self.state.borrow_mut();
        let w = sh.ws.store(&key)?.tree_writer();
        Some((key, w))
    }
    /// `tree_writer` for a write of the tree made ahead on screen (`tree_writes.rs`), with
    /// its library's `Store::writes` now, for `adopt_written`.
    pub fn tree_writer_at(&self, id: &str) -> Option<(String, u64, Store)> {
        if self.is_session() { return None; }
        let key = self.top_of(id)?;
        let mut sh = self.state.borrow_mut();
        let s = sh.ws.store(&key)?;
        Some((key, s.writes(), s.tree_writer()))
    }
    /// That writer done and listed: its library takes it over when nothing was written
    /// here meanwhile, else lists itself (reading what the writer left). The window's rows.
    pub fn adopt_written(&self, key: &str, n: u64, writer: Store, entries: Vec<Entry>) -> Vec<Entry> {
        let fresh = match self.state.borrow_mut().ws.store(key) { Some(s) if s.writes() == n => { s.adopt(writer); entries } Some(s) => s.list(), None => entries };
        self.merge_entries(key, fresh)
    }
    /// `tree_writer` for root `key`.
    pub fn top_writer(&self, key: &str) -> Option<Store> { self.state.borrow_mut().ws.store(key).map(|s| s.tree_writer()) }
    #[cfg(all(target_family = "wasm", feature = "web-sync"))]
    pub fn set_parent(&mut self, id: &str, parent: Option<&str>) -> Result<Meta> {
        { crate::browser_sync::set_parent(id, parent) }
    }

    #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
    pub fn set_parent(&mut self, id: &str, parent: Option<&str>) -> Result<Meta> {
        self.same_top(id, parent)?;
        let parent = self.real_parent(parent);
        self.on_res(id, |s| s.set_parent(id, parent)).map(|m| self.as_row(id, m))
    }
    #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
    pub fn rename(&mut self, id: &str, title: &str) -> Result<Meta> { self.on_res(id, |s| s.rename(id, title)).map(|m| self.as_row(id, m)) }
    /// A drop in the tree, inside one top-level folder.
    pub fn move_in_tree(&mut self, id: &str, parent: Option<&str>, before: Option<&str>) -> Result<()> {
        self.same_top(id, parent)?;
        let (parent, before) = (self.real_parent(parent), self.real_parent(before));
        self.on_res(id, |s| s.move_in_tree(id, parent, before))
    }
    #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
    pub fn reorder_shared_item(&mut self, id: &str, parent: &str, before: Option<&str>) -> Result<()> {
        self.on_res(id, |s| s.reorder_shared_item(id, parent, before))
    }
    /// Moves stay inside a root for now (W7).
    pub fn same_top(&self, id: &str, parent: Option<&str>) -> Result<()> {
        if self.is_session() { return Ok(()); }
        // With roots as rows, the very top is no root's: nothing goes there.
        let stray = parent.is_none() && self.top_rows();
        if stray || parent.is_some_and(|p| self.top_of(p) != self.top_of(id)) { anyhow::bail!("{}", crate::settings::tr("暂不支持在文件夹之间移动", "Moving between folders isn't supported yet")); }
        Ok(())
    }
    #[cfg(all(target_family = "wasm", feature = "web-sync"))]
    pub fn set_starred(&mut self, id: &str, on: bool) -> Result<u64> {
        let starred = if on { crate::time::now() } else { 0 };
        if crate::web_shared_route(id) {
            crate::browser_sync::set_share_mark(id, crate::web_protocol::SharedMark::Star, starred)?;
        } else if !crate::browser_sync::set_owned_document_mark(id, crate::web_protocol::SharedMark::Star, starred)? {
            self.update_meta(id, |meta| meta.starred = starred)?;
        }
        Ok(starred)
    }

    #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
    pub fn set_starred(&mut self, id: &str, on: bool) -> Result<u64> { self.on_res(id, |s| s.set_starred(id, on)) }
    #[cfg(all(target_family = "wasm", feature = "web-sync"))]
    pub fn set_pinned(&mut self, id: &str, pinned: bool) -> Result<()> {
        if crate::web_shared_route(id) {
            crate::browser_sync::set_share_mark(id, crate::web_protocol::SharedMark::Pin, u64::from(pinned))
        } else if crate::browser_sync::set_owned_document_mark(id, crate::web_protocol::SharedMark::Pin, u64::from(pinned))? {
            Ok(())
        } else {
            self.update_meta(id, |meta| meta.pinned = pinned)
        }
    }

    #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
    pub fn set_pinned(&mut self, id: &str, pinned: bool) -> Result<()> { self.on_res(id, |s| s.set_pinned(id, pinned)) }
    pub fn is_markdown(&self, id: &str) -> bool { self.on(id, |s| s.is_markdown(id)).unwrap_or(false) }
    pub fn kind(&self, id: &str) -> crate::store::DocKind { self.on(id, |s| s.kind(id)).unwrap_or_default() }
    pub fn create_markdown(&mut self, doc: &Document, front: &str) -> Result<String> { self.put(None, |s, _| s.create_markdown(doc, front)) }
    pub fn create_markdown_in(&mut self, doc: &Document, front: &str, parent: Option<&str>) -> Result<String> { self.put(parent, |s, parent| s.create_markdown_in(doc, front, parent)) }
    #[cfg(all(target_family = "wasm", feature = "web-sync"))]
    pub fn create_from_in(&mut self, doc: &Document, parent: Option<&str>) -> Result<String> {
        { return crate::browser_sync::create_document(doc, parent); }
    }

    #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
    pub fn create_from_in(&mut self, doc: &Document, parent: Option<&str>) -> Result<String> { self.put(parent, |s, parent| s.create_from_in(doc, parent)) }
    /// A child page of document `id` (#357): `id` becomes its folder's 正文, in its own top-level folder.
    pub fn create_child(&mut self, id: &str, doc: &Document) -> Result<String> { self.on_res(id, |s| s.create_child(id, doc)) }
    /// A top-level folder's own row is a folder, never a 正文: it takes no child page this way.
    pub fn can_have_children(&self, id: &str) -> bool { top_of_row(id).is_none() && self.on(id, |s| s.can_have_children(id)).unwrap_or(false) }
    #[cfg(all(target_family = "wasm", feature = "web-sync"))]
    pub fn create_board_in(&mut self, title: &str, board: &crate::whiteboard::Board, parent: Option<&str>) -> Result<String> {
        { crate::browser_sync::create_board(title, board, parent) }
    }

    #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
    pub fn create_board_in(&mut self, title: &str, board: &crate::whiteboard::Board, parent: Option<&str>) -> Result<String> { self.put(parent, |s, parent| s.create_board_in(title, board, parent)) }
    #[cfg(not(target_family = "wasm"))]
    pub fn create_table_in(&mut self, title: &str, base: &crate::table::Base, parent: Option<&str>) -> Result<String> { self.put(parent, |s, parent| s.create_table_in(title, base, parent)) }
    #[cfg(not(target_family = "wasm"))]
    pub fn copy_table(&mut self, src: &str, title: &str) -> Result<String> { self.on_res(src, |s| s.copy_table(src, title)) }
    #[cfg(target_family = "wasm")]
    pub fn create_table_in(&mut self, _title: &str, _base: &crate::table::Base, _parent: Option<&str>) -> Result<String> { anyhow::bail!("unsupported") }
    #[cfg(target_family = "wasm")]
    pub fn copy_table(&mut self, _src: &str, _title: &str) -> Result<String> { anyhow::bail!("unsupported") }
    #[cfg(not(target_family = "wasm"))]
    pub fn copy_table_version(&mut self, src: &str, name: &str, title: &str) -> Result<String> { self.on_res(src, |s| s.copy_table_version(src, name, title)) }
    #[cfg(target_family = "wasm")]
    pub fn copy_table_version(&mut self, _src: &str, _name: &str, _title: &str) -> Result<String> { anyhow::bail!("unsupported") }
    #[cfg(not(target_family = "wasm"))]
    pub fn snapshot_table(&self, id: &str, force: bool) -> Result<bool> { self.on_res(id, |s| s.snapshot_table(id, force)) }
    #[cfg(target_family = "wasm")]
    pub fn snapshot_table(&self, _id: &str, _force: bool) -> Result<bool> { Ok(false) }
    pub fn front_matter_of(&self, id: &str) -> String { self.on(id, |s| s.front_matter_of(id)).unwrap_or_default() }
    /// A Markdown file opened where it is: in the top-level folder holding it, else kept
    /// with the active top-level folder's 本机文件.
    pub fn open_local(&mut self, path: &Path) -> Result<String> {
        let key = self.folder_of_path(path).or_else(|| self.active_top()).ok_or_else(no_folder)?;
        let mut sh = self.state.borrow_mut();
        sh.ws.store(&key).ok_or_else(no_folder)?.open_local(path)
    }
    pub fn local_path(&self, id: &str) -> Option<PathBuf> { self.on(id, |s| s.local_path(id)).flatten() }
    /// A folder on disk; `None` the active top-level folder itself.
    pub fn folder_dir(&self, id: Option<&str>) -> Option<PathBuf> {
        match id { Some(id) => self.on(id, |s| s.folder_dir(Some(id))).flatten(), None => self.active_top().and_then(|k| self.top_path(&k)) }
    }
    pub fn file_path(&self, id: &str) -> Option<PathBuf> { self.on(id, |s| s.file_path(id)).flatten() }
    /// Every open top-level folder by key, for the 2 s look.
    pub fn top_keys_dirs(&self) -> Vec<(String, PathBuf)> { if self.is_session() { return vec![]; } self.state.borrow().ws.folders.iter().filter(|r| r.store.is_some()).map(|r| (r.key.clone(), r.path.clone())).collect() }
    /// Every open root folder, for what scans them all (unused images, wiki links).
    pub fn top_dirs(&self) -> Vec<PathBuf> { self.state.borrow().ws.folders.iter().filter(|r| r.store.is_some()).map(|r| r.path.clone()).collect() }
    pub fn roots(&self) -> Vec<(String, String, PathBuf, Option<String>)> { self.top_folders() }
    pub fn can_rename_root(&self, key: &str) -> bool { self.can_rename_folder_top(key) }

}

pub fn root_of_row(id: &str) -> Option<&str> { top_of_row(id) }
