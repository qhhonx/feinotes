//! In-memory projection of accepted CloudKit shares into the desktop workspace.
use crate::{model::Document, store::{Entry, Meta, TrashEntry}, web_protocol::{ASSETS, CATALOGUE, Edit, Journal, NewEntry, State}};
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use sha2::{Digest, Sha256};
use std::{cell::RefCell, collections::{BTreeMap, BTreeSet}};

use crate::WEB_SHARED_PREFIX as ROUTE;

#[derive(Clone, serde::Deserialize, serde::Serialize)]
pub(crate) struct Scope {
    owner: String,
    root: String,
    folder: bool,
    #[serde(default)] pub(crate) owned: bool,
}

impl Scope {
    fn key(&self) -> String { format!("{:x}", Sha256::digest(format!("{}\0{}\0{}", self.owner, self.folder, self.root))) }
    fn root_route(&self) -> String { self.object_route(&self.root) }
    pub(crate) fn object_route(&self, object: &str) -> String { format!("{ROUTE}{}:{object}", self.key()) }
    pub(crate) fn route(&self) -> Option<String> {
        let route = self.root_route();
        LIBRARY.with(|slot| slot.borrow().entries.contains_key(&route)).then_some(route)
    }
}

#[derive(Clone, serde::Deserialize, serde::Serialize)]
pub(crate) struct Room {
    #[serde(flatten)] scope: Scope,
    edits: Vec<Edit>,
    #[serde(default, skip_serializing_if = "Option::is_none")] local_author: Option<String>,
    #[serde(default)] editable: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")] listing: Option<String>,
    #[serde(default)] listing_created: u64,
    #[serde(default)] listing_modified: u64,
}

#[derive(Default)]
struct RoomAuthors {
    local: Option<String>,
    notes: BTreeMap<String, Vec<crate::block_authors::Span>>,
}

#[derive(Default)]
struct Library {
    entries: BTreeMap<String, Entry>,
    rooms: BTreeMap<String, Journal>,
    authors: BTreeMap<String, RoomAuthors>,
    scopes: BTreeMap<String, Scope>,
    editable: BTreeSet<String>,
    staged_assets: BTreeMap<String, BTreeMap<String, String>>,
}

thread_local! { static LIBRARY: RefCell<Library> = RefCell::default(); }

pub(crate) use crate::web_shared_route as is_route;

pub(crate) fn entries() -> Vec<Entry> {
    LIBRARY.with(|slot| slot.borrow().entries.values().cloned().collect())
}

pub(crate) fn clear() { LIBRARY.with(|slot| *slot.borrow_mut() = Library::default()); }

pub(crate) fn owned_count() -> usize { LIBRARY.with(|slot| slot.borrow().scopes.values().filter(|scope| scope.owned).count()) }

pub(crate) fn is_owned(route: &str) -> bool {
    room_key(route).is_some_and(|(key, _)| LIBRARY.with(|slot| slot.borrow().scopes.get(key).is_some_and(|scope| scope.owned)))
}

pub(crate) fn can_leave(route: &str) -> bool {
    let Some((key, id)) = room_key(route) else { return false };
    LIBRARY.with(|slot| {
        let library = slot.borrow();
        library.scopes.get(key).is_some_and(|scope| !scope.owned && scope.root == id)
            && !library.editable.contains(key)
    })
}

pub(crate) fn forget_guest(scope: Scope) -> bool {
    let key = scope.key();
    let remaining = LIBRARY.with(|slot| {
        let library = slot.borrow();
        if scope.owned || !library.scopes.get(&key).is_some_and(|present| !present.owned)
            || library.editable.contains(&key) { return None }
        Some(library.scopes.iter().filter(|(id, _)| *id != &key).map(|(_, scope)| scope.clone()).collect())
    });
    remaining.is_some_and(retain)
}

pub(crate) fn owned_source(route: &str) -> Option<(String, String)> {
    let (key, id) = room_key(route)?;
    LIBRARY.with(|slot| {
        let library = slot.borrow();
        let scope = library.scopes.get(key).filter(|scope| scope.owned)?;
        Some((scope.root.clone(), id.to_owned()))
    })
}

pub(crate) fn prune_owned(roots: &BTreeMap<String, bool>) {
    let scopes = LIBRARY.with(|slot| slot.borrow().scopes.values()
        .filter(|scope| !scope.owned || roots.get(&scope.root) == Some(&scope.folder)).cloned().collect());
    retain(scopes);
}

pub(crate) fn retain(scopes: Vec<Scope>) -> bool {
    let keys: BTreeSet<_> = scopes.iter().map(Scope::key).collect();
    LIBRARY.with(|slot| {
        let mut library = slot.borrow_mut();
        let before = library.rooms.len();
        library.rooms.retain(|key, _| keys.contains(key));
        library.scopes.retain(|key, _| keys.contains(key));
        library.editable.retain(|key| keys.contains(key));
        library.entries.retain(|route, _| room_key(route).is_some_and(|(key, _)| keys.contains(key)));
        library.staged_assets.retain(|route, _| room_key(route).is_some_and(|(key, _)| keys.contains(key)));
        before != library.rooms.len()
    })
}

pub(crate) fn replace(rooms: Vec<Room>, mut preview: Option<&mut State>) -> (usize, bool) {
    LIBRARY.with(|slot| {
        let mut old = slot.borrow_mut();
        let mut library = Library::default();
        let mut failed = 0;
        let mut acknowledged = false;
        for room in rooms {
            let key = room.scope.key();
            let confirmed = confirmed_records(preview.as_deref(), &key, &room.edits);
            if project(room, &mut library, preview.as_deref(), Some(&old)).is_err() { failed += 1; continue; }
            if let Some(state) = preview.as_deref_mut() { acknowledged |= acknowledge_records(state, &key, &confirmed); }
        }
        for (route, assets) in std::mem::take(&mut old.staged_assets) {
            if room_key(&route).is_some_and(|(key, _)| library.can_edit(&route, key)) {
                library.staged_assets.insert(route, assets);
            }
        }
        *old = library;
        (failed, acknowledged)
    })
}

pub(crate) fn update_room(room: Room, route: &str, preview: Option<&mut State>) -> Result<bool> {
    let (key, _) = room_key(route).context("Invalid shared route")?;
    LIBRARY.with(|slot| {
        let mut library = slot.borrow_mut();
        let scope = library.scopes.get(key).context("Shared room is no longer open")?;
        ensure!(library.entries.contains_key(route) && room.scope.owned == scope.owned
            && room.scope.key() == key, "Unexpected shared readback scope");
        merge_room(room, key, &mut library, preview)
    })
}

pub(crate) fn merge_verified_room(room: Room, journal: &mut Journal, editing: bool, invitation: bool) -> Result<bool> {
    if invitation {
        ensure!(!room.scope.owned, "An invitation must refer to a participant's share");
    } else if room.scope.owned {
        ensure!(journal.owned_share_roots().get(&room.scope.root) == Some(&room.scope.folder),
            "The owned share must match the personal catalogue");
    }
    let key = room.scope.key();
    LIBRARY.with(|slot| {
        let mut library = slot.borrow_mut();
        ensure!(!library.scopes.get(&key).is_some_and(|scope| scope.owned != room.scope.owned),
            "Unexpected shared readback role");
        merge_room(room, &key, &mut library, editing.then_some(&mut journal.state))
    })
}

fn merge_room(room: Room, key: &str, library: &mut Library, preview: Option<&mut State>) -> Result<bool> {
    ensure!(!room.editable || preview.is_some(), "Unexpected editable shared readback");
    let confirmed = confirmed_records(preview.as_deref(), key, &room.edits);
    let mut next = Library::default();
    project(room, &mut next, preview.as_deref(), Some(library))?;
    let changed = preview.is_some_and(|state| acknowledge_records(state, key, &confirmed));
    library.entries.retain(|route, _| room_key(route).is_none_or(|(room, _)| room != key));
    if !next.editable.contains(key) {
        library.editable.remove(key);
        library.staged_assets.retain(|route, _| room_key(route).is_none_or(|(room, _)| room != key));
    }
    library.scopes.append(&mut next.scopes);
    library.editable.append(&mut next.editable);
    library.entries.append(&mut next.entries);
    library.rooms.append(&mut next.rooms);
    library.authors.append(&mut next.authors);
    Ok(changed)
}

fn confirmed_records(state: Option<&State>, key: &str, edits: &[Edit]) -> BTreeSet<String> {
    let Some(pending) = state.and_then(|state| state.shared_pending_edits.get(key)) else { return BTreeSet::new(); };
    let received: BTreeMap<_, _> = edits.iter().map(|edit| (&edit.id, edit)).collect();
    pending.iter().filter(|edit| received.get(&edit.id).is_some_and(|remote| remote.note == edit.note && remote.data == edit.data))
        .map(|edit| edit.id.clone()).collect()
}

fn acknowledge_records(state: &mut State, key: &str, ids: &BTreeSet<String>) -> bool {
    if ids.is_empty() { return false; }
    if let Some(transfer) = state.shared_moves.get_mut(key) { transfer.awaiting.retain(|id| !ids.contains(id)); }
    if let Some(pending) = state.shared_pending_edits.get_mut(key) {
        pending.retain(|edit| !ids.contains(&edit.id));
        if pending.is_empty() { state.shared_pending_edits.remove(key); }
    }
    true
}

pub(crate) fn pending_write_rooms(state: &State) -> Vec<String> {
    LIBRARY.with(|slot| slot.borrow().editable.iter().filter(|key|
        state.shared_pending_edits.get(*key).is_some_and(|edits| !edits.is_empty())).cloned().collect())
}

pub(crate) fn next_write_batch(personal: &mut Journal, room: Option<&str>) -> (Option<serde_json::Value>, bool) {
    LIBRARY.with(|slot| {
        let library = slot.borrow();
        let mut paused = false;
        for key in &library.editable {
            if room.is_some_and(|room| room != key) { continue; }
            let Some(edits) = personal.state.shared_pending_edits.get(key) else { continue; };
            let (Some(journal), Some(scope)) = (library.rooms.get(key), library.scopes.get(key)) else { continue; };
            let mut batch: Vec<_> = edits.iter().take_while(|edit| !journal.state.conflicts.contains_key(&edit.note)).take(20).collect();
            if let Some(transfer) = personal.state.shared_moves.get(key).filter(|transfer|
                batch.iter().any(|edit| transfer.awaiting.contains(&edit.id)))
                && let Some(reason) = personal.share_move_pause_reason(transfer, journal) {
                if let Some(first) = batch.iter().position(|edit| transfer.awaiting.contains(&edit.id)) { batch.truncate(first); }
                if transfer.paused.is_none() {
                    personal.state.shared_moves.get_mut(key).unwrap().paused = Some(reason);
                    paused = true;
                }
            }
            if !batch.is_empty() {
                let route = scope.root_route();
                let title = library.entries.get(&route).map(|entry| crate::settings::display_title(&entry.title));
                return (Some(serde_json::json!({"key":key,"scope":scope,"route":route,"title":title,"edits":batch})), paused);
            }
        }
        (None, paused)
    })
}

pub(crate) fn stage_owner_move(personal: &mut Journal, ids: &[String], route: &str) -> Result<()> {
    let (key, destination) = room_key(route).context("共享文件夹暂不可用")?;
    LIBRARY.with(|slot| {
        let library = slot.borrow();
        let scope = library.scopes.get(key).filter(|scope| scope.owned && scope.folder).context("目标不是自有共享文件夹")?;
        ensure!(library.can_create_in_folder(route, key), "此共享文件夹当前无法编辑");
        personal.stage_share_move(key, &library.rooms[key], &scope.root, destination, ids)
    })
}

pub(crate) fn finish_owner_move(personal: &mut Journal) -> Result<(bool, bool)> {
    LIBRARY.with(|slot| {
        let mut library = slot.borrow_mut();
        let ready: Vec<_> = personal.state.shared_moves.iter().filter_map(|(key, move_)| {
            (move_.ready() && library.editable.contains(key) && library.scopes.get(key).is_some_and(|scope| scope.owned)).then_some(key.clone())
        }).collect();
        let mut paused = false;
        for key in ready {
            let shared = &library.rooms[&key];
            let reason = personal.share_move_pause_reason(&personal.state.shared_moves[&key], shared);
            if let Some(reason) = reason {
                personal.state.shared_moves.get_mut(&key).unwrap().paused = Some(reason);
                paused = true;
                continue;
            }
            if personal.finish_share_move(&key, shared)? {
                library.refresh_shared_rows(&key, &personal.state)?;
                return Ok((true, paused));
            }
        }
        Ok((false, paused))
    })
}

pub(crate) fn route_scope(route: &str) -> Option<Scope> {
    let (key, _) = room_key(route)?;
    LIBRARY.with(|slot| {
        let library = slot.borrow();
        library.entries.contains_key(route).then(|| library.scopes.get(key).cloned()).flatten()
    })
}

fn project(room: Room, library: &mut Library, preview: Option<&State>, previous: Option<&Library>) -> Result<()> {
    let Room { scope, edits, local_author, editable, listing, listing_created, listing_modified } = room;
    let Scope { owner, root, folder, .. } = &scope;
    ensure!(!owner.is_empty() && owner.len() <= 256 && owner != "_defaultOwner"
        && !owner.chars().any(char::is_control), "Invalid share owner");
    ensure!(uuid::Uuid::parse_str(root).is_ok_and(|id| id.to_string() == *root)
        && ![CATALOGUE, ASSETS].contains(&root.as_str()), "Invalid share root");
    let key = scope.key();
    ensure!(!library.rooms.contains_key(&key), "Duplicate share");
    let editing = preview.filter(|_| editable);
    let pending = editing.and_then(|state| state.shared_pending_edits.get(&key)).map_or(&[][..], Vec::as_slice);
    ensure!(edits.iter().chain(pending).all(|edit| *folder || [root.as_str(), ASSETS, CATALOGUE].contains(&edit.note.as_str())),
        "Record outside shared document");

    let mut journal = Journal::new(State::default())?;
    journal.import(&edits, &[], None)?;
    let mut authors = RoomAuthors { local: local_author, ..Default::default() };
    for edit in edits.iter().filter(|edit| ![CATALOGUE, ASSETS].contains(&edit.note.as_str())) {
        if let Some(author) = edit.author.clone()
            && let Ok(bytes) = B64.decode(&edit.data)
        {
            use crate::block_authors::{Span, checkpoint};
            if let Ok((index, payload)) = crate::cloud_checkpoint::unpack(&bytes) {
                let spans = if payload.len() == bytes.len() { Span::original(payload, author).into_iter().collect() }
                    else { checkpoint(payload, index.authors, author) };
                authors.notes.entry(edit.note.clone()).or_default().extend(spans);
            }
        }
    }
    library.authors.insert(key.clone(), authors);

    let cloud_conflicts: BTreeSet<_> = journal.state.conflicts.keys().cloned().collect();
    if let Some(old) = previous.filter(|old| old.scopes.get(&key).is_some_and(|old_scope| old_scope.owned == scope.owned)
        && old.editable.contains(&key) == editing.is_some()) && let Some(room) = old.rooms.get(&key) {
        for id in &cloud_conflicts {
            if old.entries.contains_key(&format!("{ROUTE}{key}:{id}")) && let Ok(graph) = room.text_state(id) {
                journal.restore_shared_conflict_body(id, graph.fork(), None);
            }
        }
    }
    if !pending.is_empty() {
        let applicable: Vec<_> = pending.iter().filter(|edit| !cloud_conflicts.contains(&edit.note)).cloned().collect();
        journal.import(&applicable, &[], None)?;
        let local_conflicts: Vec<_> = journal.state.conflicts.keys().filter(|id| !cloud_conflicts.contains(*id)).cloned().collect();
        for id in &local_conflicts {
            let cloud = journal.text_state(id)?;
            let local = crate::web_conflict::received_graph(cloud, &journal.state.conflicts[id])?
                .context("The pending shared changes are incomplete")?;
            crate::web_protocol::content::render(&local)?;
            let received = B64.encode(cloud.export(loro::ExportMode::Snapshot)?);
            journal.restore_shared_conflict_body(id, local, Some(received));
        }
    }
    if let Some(state) = editing { journal.state.peer = state.peer.clone(); }
    journal.state.snapshots.clear();
    journal.state.received.clear();
    if !*folder { ensure!(journal.share_body_available(root), "Shared document is unavailable"); }
    let mut rows = if *folder {
        folder_rows(&journal, root, listing.is_some())?
    } else if let Some(title) = listing.filter(|_| journal.text_state(root).is_err()) {
        let title = if title.trim().is_empty() { crate::settings::tr("共享文档", "Shared document").into() } else { title };
        vec![Entry { id: root.clone(), meta: Meta::default(), title, icon: None,
            body: "".into(), note: None, top: String::new(), reminders: vec![], links: vec![] }]
    } else {
        let doc = journal.load_body(root)?;
        let meta = journal.meta(root).unwrap_or_default();
        vec![Entry { id: root.clone(), meta, title: doc.title.text.clone(), icon: doc.icon.clone(),
            body: doc.plain_text().into(), note: None, top: String::new(), reminders: vec![], links: doc.doc_links() }]
    };
    let pending_move = preview.and_then(|state| state.shared_moves.get(&key));
    for row in rows.drain(..).filter(|row| !pending_move.is_some_and(|transfer| transfer.includes(&row.id))) {
        let mut row = row;
        if row.id == *root && !*folder {
            if row.meta.created == 0 { row.meta.created = listing_created; }
            if row.meta.modified == 0 { row.meta.modified = listing_modified.max(row.meta.created); }
        }
        let row = visible_row(&key, root, editing.is_some(), row);
        library.entries.insert(row.id.clone(), row);
    }
    library.scopes.insert(key.clone(), scope);
    if editing.is_some() { library.editable.insert(key.clone()); }
    library.rooms.insert(key, journal);
    Ok(())
}

fn folder_rows(journal: &Journal, root: &str, include_unloaded: bool) -> Result<Vec<Entry>> {
    let mut rows = journal.workspace_rows(include_unloaded);
    ensure!(rows.iter().any(|row| row.id == root && row.meta.folder.is_some()), "Shared folder is unavailable");
    let subtree = crate::tree::Tree::new(&rows).subtree(root).into_iter().collect::<BTreeSet<_>>();
    rows.retain(|row| subtree.contains(&row.id) && (include_unloaded || row.meta.folder.is_some() || journal.load_body(&row.id).is_ok()));
    Ok(rows)
}

fn visible_row(key: &str, root: &str, editable: bool, mut row: Entry) -> Entry {
    let route = |id: &str| format!("{ROUTE}{key}:{id}");
    row.meta.parent = if row.id == root { None } else { row.meta.parent.as_deref().map(route) };
    row.id = route(&row.id);
    row.meta.share_root = Some(route(root));
    // Shared catalogue metadata may carry the owner's old reading mode.
    // The recipient's mode comes from local settings, while this flag gates access.
    row.meta.reading = !editable;
    row.meta.pinned = false;
    row.meta.starred = 0;
    row.meta.path = None;
    row.meta.rel.clear();
    row
}

fn room_key(route: &str) -> Option<(&str, &str)> { route.strip_prefix(ROUTE)?.split_once(':') }

/// The editor stores original IDs. The route is used only to choose the library.
pub(crate) fn link_id<'a>(current: &str, route: &'a str) -> Option<&'a str> {
    match (room_key(current), room_key(route)) {
        (Some((scope, _)), Some((target_scope, id))) if scope == target_scope => Some(id),
        (None, None) => Some(route),
        _ => None,
    }
}

pub(crate) fn owned_entry(root: &str, id: &str) -> Option<Entry> {
    LIBRARY.with(|slot| slot.borrow().owned_entry(root, id).cloned())
}

pub(crate) fn owned_route(root: &str, id: &str) -> Option<String> {
    LIBRARY.with(|slot| slot.borrow().owned_entry(root, id).map(|entry| entry.id.clone()))
}

pub(crate) fn owned_folder_alias(id: &str, roots: &BTreeMap<String, bool>) -> Option<String> {
    LIBRARY.with(|slot| {
        let library = slot.borrow();
        let mut routes = library.scopes.values().filter(|scope| scope.owned && roots.get(&scope.root) == Some(&true))
            .filter_map(|scope| library.owned_entry(&scope.root, id).filter(|entry| entry.meta.folder.is_some()).map(|entry| &entry.id));
        let route = routes.next()?;
        routes.next().is_none().then(|| route.clone())
    })
}

pub(crate) fn overlay_personal_rows(rows: &mut Vec<Entry>) {
    LIBRARY.with(|slot| slot.borrow().overlay_personal_rows(rows));
}

impl Library {
    fn owned_entry(&self, root: &str, id: &str) -> Option<&Entry> {
        let mut rooms = self.scopes.iter().filter(|(_, scope)| scope.owned && scope.root == root);
        let (key, _) = rooms.next()?;
        if rooms.next().is_some() { return None; }
        self.entries.get(&format!("{ROUTE}{key}:{id}"))
    }

    fn overlay_personal_rows(&self, rows: &mut Vec<Entry>) {
        rows.retain(|row| {
            let Some(root) = row.meta.share_root.as_deref() else { return true };
            !self.scopes.iter().any(|(key, scope)| scope.owned && scope.folder && scope.root == root
                && self.owned_entry(root, root).is_some() && self.rooms[key].shared_removed(root, &row.id))
        });
        let mut indices: BTreeMap<_, _> = rows.iter().enumerate().map(|(index, row)| (row.id.clone(), index)).collect();
        let mut candidates = BTreeMap::<_, Vec<_>>::new();
        let mut raw_counts = BTreeMap::<_, usize>::new();
        for shared in self.entries.values() {
            let Some((key, id)) = room_key(&shared.id) else { continue };
            let Some(scope) = self.scopes.get(key).filter(|scope| scope.owned) else { continue };
            let Some(root) = indices.get(&scope.root).map(|index| &rows[*index]) else { continue };
            if root.meta.share_root.as_ref() != Some(&scope.root) || self.owned_entry(&scope.root, &scope.root).is_none() { continue; }
            *raw_counts.entry(id).or_default() += 1;
            candidates.entry(scope.root.as_str()).or_default().push(shared.clone());
        }
        for (root, children) in candidates {
            let mut visible = BTreeSet::new();
            for (shared, _) in crate::tree::Tree::new(&children).rows(|_| true) {
                let Some((_, id)) = room_key(&shared.id) else { continue };
                let parent = shared.meta.parent.as_deref().and_then(room_key).map(|(_, id)| id);
                if id != root && !parent.is_some_and(|id| visible.contains(id)) { continue; }
                if let Some(index) = indices.get(id) {
                    let row = &mut rows[*index];
                    if row.meta.share_root.as_deref() != Some(root) { continue; }
                    row.title = shared.title.clone();
                    row.icon = shared.icon.clone();
                    row.body = shared.body.clone();
                    row.links = shared.links.clone();
                    row.meta.folder = shared.meta.folder.clone();
                    row.meta.kind = shared.meta.kind.clone();
                    row.meta.refs_hidden = shared.meta.refs_hidden;
                    if id != root {
                        row.meta.parent = parent.map(str::to_owned);
                        row.meta.order = shared.meta.order;
                        row.meta.shared_order = shared.meta.shared_order.clone();
                    }
                } else if raw_counts.get(id) == Some(&1) {
                    let mut row = shared.clone();
                    row.id = id.to_owned();
                    row.meta.parent = parent.map(str::to_owned);
                    row.meta.share_root = Some(root.to_owned());
                    indices.insert(row.id.clone(), rows.len());
                    rows.push(row);
                } else { continue; }
                visible.insert(id);
            }
        }
    }

    fn can_edit(&self, route: &str, key: &str) -> bool {
        self.editable.contains(key) && self.entries.get(route).is_some_and(|entry| entry.meta.folder.is_none() && !entry.meta.reading)
    }

    fn can_set_refs(&self, route: &str, key: &str, id: &str) -> bool {
        self.can_edit(route, key) && self.rooms.get(key).is_some_and(|room| room.shared_refs_available(id))
    }

    fn set_refs_hidden(&mut self, route: &str, hidden: bool, state: &mut State) -> Result<()> {
        let (key, id) = room_key(route).context("共享文档暂不可用")?;
        ensure!(self.can_set_refs(route, key, id), "此共享文档暂不支持更改引用列表");
        let room = self.rooms.get_mut(key).context("共享文档暂不可用")?;
        room.set_shared_refs_hidden(id, hidden)?;
        if !room.state.outbox.is_empty() {
            state.shared_pending_edits.entry(key.into()).or_default().append(&mut room.state.outbox);
        }
        self.entries.get_mut(route).context("共享文档暂不可用")?.meta.refs_hidden = hidden;
        Ok(())
    }

    fn can_create_in_folder(&self, route: &str, key: &str) -> bool {
        self.editable.contains(key) && self.scopes.get(key).is_some_and(|scope| scope.folder)
            && self.entries.get(route).is_some_and(|entry| entry.meta.folder.is_some() && !entry.meta.reading)
    }

    fn move_root(&self, routes: &[String]) -> Option<&Entry> {
        let (key, _) = room_key(routes.first()?)?;
        let scope = self.scopes.get(key).filter(|scope| scope.folder && self.editable.contains(key))?;
        if !routes.iter().all(|route| room_key(route).is_some_and(|(room, id)| room == key && id != scope.root)
            && self.entries.get(route).is_some_and(|entry| !entry.meta.reading)) { return None; }
        self.entries.get(&format!("{ROUTE}{key}:{}", scope.root))
    }

    fn place_children(&mut self, routes: &[String], parent: &str, before: Option<&str>, reorder: bool, state: &mut State) -> Result<()> {
        self.move_root(routes).context("共享项目位置或编辑权限已变更")?;
        let (key, _) = room_key(&routes[0]).context("共享文件夹暂不可用")?;
        let parent_id = link_id(&routes[0], parent).context("只能在同一个共享文件夹内移动")?;
        ensure!(self.can_create_in_folder(parent, key), "目标位置暂不可用或为只读");
        let before = before.map(|anchor| {
            ensure!(self.entries.get(anchor).is_some_and(|row| row.meta.parent.as_deref() == Some(parent)),
                "目标位置已改变，请重试");
            link_id(&routes[0], anchor).context("只能在同一个共享文件夹内移动")
        }).transpose()?;
        let ids: Vec<_> = routes.iter().filter_map(|route| room_key(route).map(|(_, id)| id.to_owned())).collect();
        let room = self.rooms.get_mut(key).context("共享文件夹暂不可用")?;
        for id in room.place_shared_items(&ids, parent_id, before, reorder)? {
            if let Ok(after) = room.meta(&id) && let Some(row) = self.entries.get_mut(&format!("{ROUTE}{key}:{id}")) {
                row.meta.parent = after.parent.map(|parent| format!("{ROUTE}{key}:{parent}"));
                row.meta.order = after.order;
                row.meta.top_order = after.top_order;
                row.meta.shared_order = after.shared_order;
            }
        }
        if !room.state.outbox.is_empty() {
            state.shared_pending_edits.entry(key.into()).or_default().append(&mut room.state.outbox);
        }
        Ok(())
    }

    fn owner_trash(&self) -> Vec<TrashEntry> {
        self.scopes.iter().filter(|(_, scope)| scope.owned && scope.folder).flat_map(|(key, scope)| {
            self.rooms[key].shared_trash(&scope.root).into_iter().map(move |mut row| {
                row.id = format!("{ROUTE}{key}:{}", row.id);
                row.parent = row.parent.map(|parent| format!("{ROUTE}{key}:{parent}"));
                row
            })
        }).collect()
    }

    fn edit_owner_trash(&self, route: &str) -> bool {
        room_key(route).is_some_and(|(key, id)| self.editable.contains(key) && self.scopes.get(key).is_some_and(|scope| {
            scope.owned && scope.folder && self.rooms[key].is_shared_trash_root(&scope.root, id)
        }))
    }

    fn trash_children(&mut self, routes: &[String], state: &mut State) -> Result<()> {
        self.move_root(routes).context("共享项目位置或编辑权限已变更")?;
        let (key, _) = room_key(&routes[0]).context("共享文件夹暂不可用")?;
        let ids = routes.iter().filter_map(|route| room_key(route).map(|(_, id)| id.to_owned())).collect::<Vec<_>>();
        let scope = &self.scopes[key];
        self.rooms.get_mut(key).context("共享文件夹暂不可用")?.trash_shared_subtrees(&scope.root, &ids)?;
        self.refresh_trash_edit(key, state)
    }

    fn restore_child(&mut self, route: &str, state: &mut State) -> Result<()> {
        ensure!(self.edit_owner_trash(route), "共享项目暂不可用或为只读");
        let (key, id) = room_key(route).context("共享文件夹暂不可用")?;
        self.rooms.get_mut(key).context("共享文件夹暂不可用")?.restore_shared(&self.scopes[key].root, id)?;
        self.refresh_trash_edit(key, state)
    }

    fn purge_children(&mut self, routes: &[String], state: &mut State) -> Result<()> {
        let (key, _) = routes.first().and_then(|route| room_key(route)).context("共享文件夹暂不可用")?;
        ensure!(routes.iter().all(|route| room_key(route).is_some_and(|(other, _)| other == key) && self.edit_owner_trash(route)),
            "共享回收站内容或编辑权限已变更");
        let ids = routes.iter().filter_map(|route| room_key(route).map(|(_, id)| id.to_owned())).collect::<Vec<_>>();
        let room = self.rooms.get_mut(key).context("共享文件夹暂不可用")?;
        let removed = room.purge_shared(&self.scopes[key].root, &ids)?;
        if let Some(pending) = state.shared_pending_edits.get_mut(key) { pending.retain(|edit| !removed.contains(&edit.note)); }
        self.refresh_trash_edit(key, state)
    }

    fn refresh_shared_rows(&mut self, key: &str, state: &State) -> Result<()> {
        let room = self.rooms.get(key).context("共享文件夹暂不可用")?;
        let root = &self.scopes[key].root;
        let rows = folder_rows(room, root, true)?;
        self.entries.retain(|route, _| room_key(route).is_none_or(|(room, _)| room != key));
        for row in rows.into_iter().filter(|row| !state.shared_moves.get(key).is_some_and(|transfer| transfer.includes(&row.id))) {
            let row = visible_row(key, root, true, row);
            self.entries.insert(row.id.clone(), row);
        }
        Ok(())
    }

    fn refresh_trash_edit(&mut self, key: &str, state: &mut State) -> Result<()> {
        self.refresh_shared_rows(key, state)?;
        let room = self.rooms.get_mut(key).context("共享文件夹暂不可用")?;
        state.shared_pending_edits.entry(key.to_owned()).or_default().append(&mut room.state.outbox);
        Ok(())
    }

    fn create_in_folder(&mut self, parent: &str, title: String, document: Option<Document>, state: &mut State) -> Result<String> {
        let (key, parent_id) = room_key(parent).context("共享文件夹暂不可用")?;
        ensure!(self.can_create_in_folder(parent, key), "此共享文件夹为只读");
        let scope = &self.scopes[key];
        let room = self.rooms.get_mut(key).context("共享文件夹暂不可用")?;
        room.import_destination(Some(parent_id))?;
        let id = uuid::Uuid::new_v4().to_string();
        let meta = Meta { folder: document.is_none().then(|| title.clone()), parent: Some(parent_id.into()), ..Meta::default() };
        let body = document.as_ref().map(|doc| doc.plain_text()).unwrap_or_default();
        let icon = document.as_ref().and_then(|doc| doc.icon.clone());
        room.import_tree(vec![NewEntry { id: id.clone(), meta, document }], BTreeMap::new())?;
        let row = visible_row(key, &scope.root, true, Entry { id: id.clone(), meta: room.meta(&id)?,
            title, icon, body: body.into(), note: None, top: String::new(), reminders: vec![], links: vec![] });
        state.shared_pending_edits.entry(key.into()).or_default().append(&mut room.state.outbox);
        let route = row.id.clone();
        self.entries.insert(route.clone(), row);
        Ok(route)
    }

    fn rename_child(&mut self, route: &str, title: &str, state: &mut State) -> Result<Meta> {
        let (key, id) = room_key(route).context("共享项目暂不可用")?;
        ensure!(self.move_root(&[route.to_owned()]).is_some(), "此共享项目无法重命名");
        ensure!(!title.is_empty(), "请输入名称");
        let room = self.rooms.get_mut(key).context("共享项目暂不可用")?;
        let meta = room.rename(id, title)?;
        state.shared_pending_edits.entry(key.into()).or_default().append(&mut room.state.outbox);
        let entry = self.entries.get_mut(route).context("共享项目暂不可用")?;
        entry.title = title.into();
        entry.meta.folder = meta.folder;
        Ok(entry.meta.clone())
    }

    fn mark_sources(&self) -> BTreeMap<String, MarkSource> {
        let mut by_original = BTreeMap::new();
        for row in self.entries.values() {
            let Some((key, id)) = room_key(&row.id) else { continue; };
            let Some(scope) = self.scopes.get(key) else { continue; };
            by_original.entry(id).and_modify(|source| *source = None).or_insert(Some((&row.id, scope)));
        }
        by_original.into_iter().filter_map(|(id, source)| {
            let (route, scope) = source?;
            Some((route.clone(), MarkSource { id: id.into(),
                owned_root: scope.owned.then(|| scope.root.clone()),
                personal_document: scope.owned && !scope.folder && scope.root == id }))
        }).collect()
    }
}

pub(crate) struct MarkSource {
    pub(crate) id: String,
    pub(crate) owned_root: Option<String>,
    pub(crate) personal_document: bool,
}

pub(crate) fn mark_sources() -> BTreeMap<String, MarkSource> {
    LIBRARY.with(|slot| slot.borrow().mark_sources())
}

pub(crate) fn dedup_owned_shortcuts(mut rows: Vec<Entry>) -> Vec<Entry> {
    let visible_shares: BTreeSet<_> = rows.iter().filter_map(|entry| owned_source(&entry.id)).collect();
    rows.retain(|entry| is_route(&entry.id) || !entry.meta.share_root.as_ref()
        .is_some_and(|root| visible_shares.contains(&(root.clone(), entry.id.clone()))));
    rows
}

pub(crate) fn can_edit(route: &str) -> bool {
    room_key(route).is_some_and(|(key, _)| LIBRARY.with(|slot| slot.borrow().can_edit(route, key)))
}

pub(crate) fn can_set_refs(route: &str) -> bool {
    room_key(route).is_some_and(|(key, id)| LIBRARY.with(|slot| slot.borrow().can_set_refs(route, key, id)))
}

pub(crate) fn set_refs_hidden(route: &str, hidden: bool, state: &mut State) -> Result<()> {
    LIBRARY.with(|slot| slot.borrow_mut().set_refs_hidden(route, hidden, state))
}

pub(crate) fn can_create_in_folder(route: &str) -> bool {
    room_key(route).is_some_and(|(key, _)| LIBRARY.with(|slot| slot.borrow().can_create_in_folder(route, key)))
}

pub(crate) fn move_root(routes: &[String]) -> Option<(String, String)> {
    LIBRARY.with(|slot| slot.borrow().move_root(routes).map(|entry| (entry.id.clone(), entry.title.to_string())))
}

pub(crate) fn move_children(routes: &[String], target: &str, state: &mut State) -> Result<()> {
    LIBRARY.with(|slot| slot.borrow_mut().place_children(routes, target, None, false, state))
}

pub(crate) fn reorder_child(route: &str, parent: &str, before: Option<&str>, state: &mut State) -> Result<()> {
    LIBRARY.with(|slot| slot.borrow_mut().place_children(&[route.to_owned()], parent, before, true, state))
}

pub(crate) fn owner_trash() -> Vec<TrashEntry> { LIBRARY.with(|slot| slot.borrow().owner_trash()) }
pub(crate) fn edit_owner_trash(route: &str) -> bool { LIBRARY.with(|slot| slot.borrow().edit_owner_trash(route)) }
pub(crate) fn provides_linked_trash(root: &str, id: &str) -> bool {
    LIBRARY.with(|slot| {
        let library = slot.borrow();
        library.scopes.iter().any(|(key, scope)| scope.owned && scope.folder && scope.root == root
            && library.rooms[key].in_shared_folder(root, id))
    })
}
pub(crate) fn shared_trash_is_folder(route: &str) -> bool {
    let Some((key, id)) = room_key(route) else { return false };
    LIBRARY.with(|slot| slot.borrow().rooms.get(key).and_then(|room| room.meta(id).ok()).is_some_and(|meta| meta.folder.is_some()))
}
pub(crate) fn trash_children(routes: &[String], state: &mut State) -> Result<()> {
    LIBRARY.with(|slot| slot.borrow_mut().trash_children(routes, state))
}
pub(crate) fn restore_child(route: &str, state: &mut State) -> Result<()> {
    LIBRARY.with(|slot| slot.borrow_mut().restore_child(route, state))
}
pub(crate) fn purge_children(routes: &[String], state: &mut State) -> Result<()> {
    LIBRARY.with(|slot| slot.borrow_mut().purge_children(routes, state))
}

pub(crate) fn purge_owned_trash_groups(routes: &[String], state: &mut State) -> (usize, usize) {
    LIBRARY.with(|slot| {
        let mut library = slot.borrow_mut();
        let mut groups = BTreeMap::<_, Vec<_>>::new();
        for route in routes {
            if let Some((key, _)) = room_key(route).filter(|_| library.edit_owner_trash(route)) {
                groups.entry(key).or_default().push(route.clone());
            }
        }
        let removed: usize = groups.into_values().filter_map(|group| {
            library.purge_children(&group, state).ok().map(|()| group.len())
        }).sum();
        (removed, routes.len() - removed)
    })
}

pub(crate) fn create_in_folder(parent: &str, title: String, document: Option<Document>, state: &mut State) -> Result<String> {
    LIBRARY.with(|slot| slot.borrow_mut().create_in_folder(parent, title, document, state))
}

pub(crate) fn rename_child(route: &str, title: &str, state: &mut State) -> Result<Meta> {
    LIBRARY.with(|slot| slot.borrow_mut().rename_child(route, title, state))
}

pub(crate) fn stage_asset(route: &str, path: &str, bytes: &[u8]) -> Result<()> {
    LIBRARY.with(|slot| {
        let mut library = slot.borrow_mut();
        let (key, _) = room_key(route).context("文档暂不可用")?;
        ensure!(library.can_edit(route, key), "此共享文档为只读");
        library.staged_assets.entry(route.into()).or_default().insert(path.into(), B64.encode(bytes));
        Ok(())
    })
}

pub(crate) fn edit(route: &str, core: &crate::editor::core::Core, group: &mut Option<u64>, state: &mut State, mut assets: BTreeMap<String, Vec<u8>>, restore: bool) -> Result<(Meta, bool)> {
    LIBRARY.with(|slot| {
        let mut library = slot.borrow_mut();
        let (key, id) = room_key(route).context("文档暂不可用")?;
        ensure!(library.can_edit(route, key), "此共享文档为只读");
        let references = crate::web_protocol::content::local_assets(&core.doc);
        let room = library.rooms.get(key).context("共享区暂不可用")?;
        let now = crate::time::now_ms();
        let previous = if restore {
            let current = room.load_body(id)?;
            ensure!(crate::web_protocol::unsupported(&current).is_none(), "此文档暂时无法恢复到此版本");
            state.history.prepare(route, &current, now)?
        } else if state.history.automatic_due(route, now) {
            room.load_body(id).ok().and_then(|doc| state.history.prepare(route, &doc, now).ok().flatten())
        } else { None };
        let staged = library.staged_assets.get(route);
        let mut used_staged = Vec::new();
        assets.retain(|path, _| references.contains(path));
        for path in references {
            if room.state.assets.contains_key(&path) || assets.contains_key(&path) { continue; }
            let data = staged.and_then(|assets| assets.get(&path)).context("请在共享原文中使用已可访问的附件")?;
            assets.insert(path.clone(), B64.decode(data)?);
            used_staged.push(path);
        }
        let room = library.rooms.get_mut(key).context("共享区暂不可用")?;
        *group = room.edit_shared(id, core, *group, assets)?;
        let edits = std::mem::take(&mut room.state.outbox);
        let changed = !edits.is_empty();
        let modified = room.state.modified.get(id).copied();
        if changed && let Some(staged) = library.staged_assets.get_mut(route) {
            for path in used_staged { staged.remove(&path); }
        }
        let entry = library.entries.get_mut(route).context("文档暂不可用")?;
        if changed {
            if let Some(previous) = previous {
                state.history.append(route, previous, state.settings.history_limit());
            }
            state.shared_pending_edits.entry(key.into()).or_default().extend(edits);
            entry.title = core.doc.title.text.clone();
            entry.icon = core.doc.icon.clone();
            entry.body = core.doc.plain_text().into();
            if let Some(modified) = modified { entry.meta.modified = modified; }
        }
        Ok((entry.meta.clone(), changed))
    })
}

pub(crate) fn load(route: &str) -> Result<Document> {
    LIBRARY.with(|slot| {
        let library = slot.borrow();
        let (key, id) = room_key(route).context("Invalid share route")?;
        ensure!(library.entries.get(route).is_some_and(|row| row.meta.folder.is_none()), "Shared document is unavailable");
        library.rooms.get(key).context("Share is unavailable")?.load_body(id)
    })
}

pub(crate) fn needs_body(route: &str) -> bool {
    let Some((key, id)) = room_key(route) else { return false; };
    LIBRARY.with(|slot| {
        let library = slot.borrow();
        library.entries.get(route).is_some_and(|row| row.meta.folder.is_none())
            && library.rooms.get(key).is_some_and(|room| room.text_state(id).is_err())
    })
}

pub(crate) fn has_conflict(route: &str) -> bool {
    LIBRARY.with(|slot| slot.borrow().conflict_room(route).is_some())
}

pub(crate) fn conflict_versions(route: &str) -> Result<crate::web_conflict::ConflictVersions> {
    LIBRARY.with(|slot| {
        let library = slot.borrow();
        let (room, id) = library.conflict_room(route).context("Shared document is unavailable")?;
        room.shared_conflict_versions(id)
    })
}

impl Library {
    fn conflict_room<'a, 'b>(&'a self, route: &'b str) -> Option<(&'a Journal, &'b str)> {
        self.entries.get(route)?.meta.folder.is_none().then_some(())?;
        let (key, id) = room_key(route)?;
        let room = self.rooms.get(key)?;
        room.state.conflicts.contains_key(id).then_some((room, id))
    }
}

pub(crate) fn block_authors(route: &str, body: &Document) -> crate::block_authors::View {
    LIBRARY.with(|slot| {
        let library = slot.borrow();
        let (key, id) = room_key(route)?;
        let room = library.rooms.get(key)?;
        if !library.entries.contains_key(route) || room.state.conflicts.contains_key(id) { return None; }
        let authors = library.authors.get(key)?;
        let spans = authors.notes.get(id)?.clone();
        Some(crate::web_protocol::content::block_authors(room.text_state(id).ok()?, body, spans, authors.local.as_deref()))
    }).unwrap_or_default()
}

pub(crate) fn with_text_state<T>(route: &str, read: impl FnOnce(&str, &loro::LoroDoc) -> T) -> Option<T> {
    LIBRARY.with(|slot| {
        let library = slot.borrow();
        library.entries.get(route)?.meta.folder.is_none().then_some(())?;
        let (key, note) = room_key(route)?;
        let doc = library.rooms.get(key)?.text_state(note).ok()?;
        Some(read(note, doc))
    })
}

pub(crate) fn meta(route: &str) -> Option<Meta> {
    LIBRARY.with(|slot| slot.borrow().entries.get(route).map(|row| row.meta.clone()))
}

pub(crate) fn details(route: &str) -> Option<serde_json::Value> {
    LIBRARY.with(|slot| {
        let library = slot.borrow();
        let entry = library.entries.get(route)?;
        let title = &library.entries.get(entry.meta.share_root.as_deref()?)?.title;
        let (key, _) = room_key(route)?;
        let scope = library.scopes.get(key)?;
        Some(serde_json::json!({ "scope": scope, "title": crate::model::display_title(title), "route": route,
            "previewWritable": library.editable.contains(key), "isRoot": entry.meta.share_root.as_deref() == Some(route) }))
    })
}

pub(crate) fn presence_scope(route: &str) -> Option<String> {
    LIBRARY.with(|slot| {
        let library = slot.borrow();
        library.entries.get(route)?.meta.folder.is_none().then_some(())?;
        let (key, note) = room_key(route)?;
        let scope = library.scopes.get(key)?;
        Some(serde_json::json!({ "route": route, "scope": scope, "note": note }).to_string())
    })
}

pub(crate) fn link(route: &str, target: &str) -> Option<String> {
    let (key, _) = room_key(route)?;
    // Older Web edits could store a complete route instead of the document ID.
    let target = if is_route(target) { link_id(route, target)? } else { target };
    let scoped = format!("{ROUTE}{key}:{target}");
    LIBRARY.with(|slot| slot.borrow().entries.contains_key(&scoped)).then_some(scoped)
}

pub(crate) fn with_asset<T>(route: &str, path: &str, read: impl FnOnce(&str) -> T) -> Option<T> {
    LIBRARY.with(|slot| {
        let library = slot.borrow();
        library.entries.get(route)?;
        let (key, _) = room_key(route)?;
        let room = library.rooms.get(key)?;
        let encoded = room.state.assets.get(path).or_else(|| {
            if !library.can_edit(route, key) { return None; }
            library.staged_assets.get(route)?.get(path)
        })?;
        Some(read(encoded))
    })
}

pub(crate) fn asset(route: &str, path: &str) -> Option<String> { with_asset(route, path, str::to_owned) }

fn fixtures() -> Result<Vec<Room>> {
    use crate::web_protocol::NewEntry;
    let entry = |id: &str, parent: Option<&str>, folder: Option<&str>, xml: Option<&str>| -> Result<NewEntry> {
        Ok(NewEntry {
            id: id.into(),
            meta: Meta { folder: folder.map(str::to_owned), parent: parent.map(str::to_owned), ..Default::default() },
            document: xml.map(crate::docxml::parse).transpose()?,
        })
    };
    let doc = "68d680cc-3902-4d1c-9976-6972e28f6292".to_owned();
    use base64::{Engine, engine::general_purpose::STANDARD};
    let mut sample = crate::docxml::parse("<title>发布安排（共享）</title><p>这篇文档来自共享工作区。页面使用飞记的文档编辑器。</p><p>跨端协作检查：中文🙂选区能够跨端对齐。</p>")?;
    sample.blocks[1].id = crate::model::BlockId(0x1234_5678_9abc_def1);
    use crate::{block_authors::Identity, web_protocol::content};
    let graph = content::configured();
    let edit = |data, id: &str, name: &str, owner| Edit {
        id: uuid::Uuid::new_v4().to_string(), note: doc.clone(), data: STANDARD.encode(data),
        author: Some(Identity { id: id.repeat(16), name: Some(name.into()), owner }),
    };
    sample.blocks.push(crate::model::Block::text("周六早上九点布展。各摊位先领桌牌，再到入口集合。"));
    let rich = sample.blocks.len();
    sample.blocks.extend(crate::docxml::parse(include_str!("cloud_sync/author_highlights_fixture.xml"))?.blocks);
    let first = content::edit(&graph, 71, &sample)?.context("Missing initial demo author edit")?;
    sample.blocks[2].text = crate::model::RichText::plain("周六早上九点布展。各摊位先领桌牌，再到入口集合。记得带插线板。");
    sample.blocks.push(crate::model::Block::text("遇到下雨，签到台移到大厅内。"));
    let crate::model::BlockKind::Table(table) = &mut sample.blocks[rich + 1].kind else {
        anyhow::bail!("Expected fixture table");
    };
    table.rows[1][1].blocks[0].text = crate::model::RichText::plain("早班 · 周宁接班");
    let second = content::edit(&graph, 72, &sample)?.context("Missing second demo author edit")?;
    let edits = vec![edit(first, "10", "林夏", true), edit(second, "21", "周宁", false)];
    let mut folder = Journal::new(State::default())?;
    let root = "9ea7f251-1690-4835-9a51-0b140ef13a1c".to_owned();
    let sub = "b7abe0ad-9c58-4b68-84fa-59175769f7e0";
    folder.import_tree(vec![
        entry(&root, None, Some("设计交接（共享）"), None)?,
        entry(sub, Some(&root), Some("验收材料"), None)?,
        entry("9b4976fc-45d0-44cc-97b1-c71ee01fc2b9", Some(sub), None, Some("<title>布局验收清单</title><p>这是共享文件夹中的文档。</p>"))?,
        entry("6925df66-439b-4fe3-b09b-81556a60ca72", None, None, Some("<title>仅所有者可见</title><p>文件夹以外的内容。</p>"))?,
    ], BTreeMap::new())?;
    Ok(vec![
        Room { scope: Scope { owner: "_syntheticA".into(), root: doc, folder: false, owned: false }, edits, editable: false, listing: None, listing_created: 0, listing_modified: 0, local_author: None },
        Room { scope: Scope { owner: "_syntheticA".into(), root, folder: true, owned: false }, edits: folder.state.outbox, editable: false, listing: None, listing_created: 0, listing_modified: 0, local_author: None },
    ])
}

pub(crate) fn demo() -> Result<String> { Ok(serde_json::to_string(&fixtures()?)?) }

pub(crate) fn demo_owned(editing: bool) -> Result<String> {
    use crate::web_protocol::NewEntry;
    let entry = |id: &str, parent: Option<&str>, folder: Option<&str>, link: Option<&str>, xml: Option<&str>| -> Result<NewEntry> {
        Ok(NewEntry {
            id: id.into(), meta: Meta {
                folder: folder.map(str::to_owned), parent: parent.map(str::to_owned), share_root: link.map(str::to_owned), ..Default::default()
            }, document: xml.map(crate::docxml::parse).transpose()?,
        })
    };
    let doc = "67208872-00f0-4609-8fe0-020bb5037d88";
    let folder = "f73955f1-0032-4b60-bd89-750281083b75";
    let child = "b2c446e0-51b5-425f-8344-ca86b4e0a1da";
    let mut personal = Journal::new(State::default())?;
    personal.import_tree(vec![
        entry(doc, None, None, Some(doc), Some("<title>共享前标题</title><p>这是旧的个人缓存。</p>"))?,
        entry(folder, None, Some("旧文件夹名称"), Some(folder), None)?,
        entry(child, Some(folder), None, Some(folder), None)?,
    ], BTreeMap::new())?;
    let mut single = Journal::new(State::default())?;
    single.import_tree(vec![entry(doc, None, None, None, Some("<title>发布计划</title><p>共享原文的最新正文。两个入口打开同一篇文档。</p>"))?], BTreeMap::new())?;
    let mut nested = Journal::new(State::default())?;
    let mut shared_tree = vec![
        entry(folder, None, Some("项目交接"), None, None)?,
        entry(child, Some(folder), None, None, Some("<title>交接清单</title><p>正文来自共享文件夹。</p>"))?,
    ];
    if editing {
        let materials = "f8f981d6-f4d8-4325-9fb7-53626b3624cc";
        shared_tree.push(entry(materials, Some(folder), Some("交接材料"), None, None)?);
        shared_tree.push(entry("8e6bf253-de46-46e2-bf85-db1b8924c59a", Some(materials), None, None,
            Some("<title>材料索引</title><p>验收材料的索引。</p>"))?);
    }
    nested.import_tree(shared_tree, BTreeMap::new())?;
    let mut rooms = vec![
        Room { scope: Scope { owner: "_syntheticOwner".into(), root: doc.into(), folder: false, owned: true }, edits: single.state.outbox, editable: editing, listing: None, listing_created: 0, listing_modified: 0, local_author: None },
        Room { scope: Scope { owner: "_syntheticOwner".into(), root: folder.into(), folder: true, owned: true }, edits: nested.state.outbox, editable: editing, listing: None, listing_created: 0, listing_modified: 0, local_author: None },
    ];
    if editing {
        let mut received = fixtures()?;
        received[0].editable = true;
        rooms.extend(received);
    }
    Ok(serde_json::json!({ "library": serde_json::to_string(&personal.state)?, "rooms": rooms }).to_string())
}

fn conflict_fixture() -> Result<(State, Room)> {
    let original = crate::web_protocol_checks::park_document_conflict()?;
    let id = original.conflicts.keys().next().context("Missing fixture conflict")?.clone();
    let local = Journal::new(original)?;
    let remote = crate::web_conflict::received_graph(local.text_state(&id)?, &local.state.conflicts[&id])?
        .context("Missing received branch")?;
    let scope = Scope { owner: "_syntheticConflictOwner".into(), root: id.clone(), folder: false, owned: false };
    let mut state = State::default();
    state.peer = local.state.peer;
    state.shared_pending_edits.insert(scope.key(), local.state.outbox.into_iter().filter(|edit| edit.note == id).collect());
    let edits = vec![Edit { id: uuid::Uuid::new_v4().to_string(), note: id, author: None, data: B64.encode(remote.export(loro::ExportMode::Snapshot)?) }];
    Ok((state, Room { scope, edits, editable: true, listing: None, listing_created: 0, listing_modified: 0, local_author: None }))
}

pub(crate) fn demo_conflict() -> Result<String> {
    let (state, room) = conflict_fixture()?;
    Ok(serde_json::json!({ "library": serde_json::to_string(&state)?, "rooms": [room] }).to_string())
}

fn verify_conflict() -> Result<()> {
    let (mut state, room) = conflict_fixture()?;
    let id = room.scope.root.as_str();
    let key = room.scope.key();
    let route = format!("{ROUTE}{key}:{id}");
    let mut active = Library::default();
    project(room.clone(), &mut active, Some(&state), None)?;
    let (journal, _) = active.conflict_room(&route).context("Missing shared conflict")?;
    let parked_received = &journal.state.conflicts[id];
    let received = crate::web_conflict::received_graph(journal.text_state(id)?, parked_received)?.context("Missing shared remote version")?;
    ensure!(crate::web_protocol::content::render(&received)?.plain_text().contains("iCloud 单元格"), "Remote shared branch lost its content");
    ensure!(journal.load_body(id)?.plain_text().contains("本机单元格"), "Shared conflict erased the local working version");
    ensure!(active.can_edit(&route, &key) && state.shared_pending_edits[&key].len() == 1 && state.outbox.is_empty(), "Shared writes escaped their room");

    let mut readonly = Library::default();
    let mut current = room.clone();
    current.editable = false;
    project(current.clone(), &mut readonly, Some(&state), Some(&active))?;
    ensure!(readonly.conflict_room(&route).is_none() && readonly.rooms[&key].load_body(id)?.plain_text().contains("iCloud 单元格"),
        "A read-only reload exposed the writable preview's pending local content");

    current.edits.append(state.shared_pending_edits.get_mut(&key).unwrap());
    let mut projected = Library::default();
    project(current.clone(), &mut projected, None, Some(&readonly))?;
    ensure!(projected.conflict_room(&route).is_some() && projected.rooms[&key].load_body(id)?.plain_text().contains("iCloud 单元格"),
        "Still-authorized received conflict lost the last readable body");

    let mut different = Library::default();
    current.scope.owner = "_differentOwner".into();
    ensure!(project(current, &mut different, None, Some(&readonly)).is_err(), "A different owner inherited the previous share's conflict material");
    ensure!(different.conflict_room(&route).is_none(), "A different share exposed the original route");
    Ok(())
}

fn verify_reference_visibility() -> Result<()> {
    let mut room = fixtures()?.into_iter().find(|room| room.scope.folder).context("Missing shared folder fixture")?;
    let key = room.scope.key();
    let child = "9b4976fc-45d0-44cc-97b1-c71ee01fc2b9";
    let route = format!("{ROUTE}{key}:{child}");
    let mut state = State::default();
    let mut viewer = Library::default();
    project(room.clone(), &mut viewer, Some(&state), None)?;
    ensure!(viewer.set_refs_hidden(&route, true, &mut state).is_err(), "Viewer changed shared reference visibility");
    ensure!(state.shared_pending_edits.is_empty(), "Viewer queued a change");

    room.editable = true;
    let mut editor = Library::default();
    project(room.clone(), &mut editor, Some(&state), None)?;
    let before = editor.rooms[&key].load_body(child)?;
    editor.set_refs_hidden(&route, true, &mut state)?;
    editor.set_refs_hidden(&route, true, &mut state)?;
    let pending = &state.shared_pending_edits[&key];
    ensure!(pending.len() == 1 && pending[0].note == crate::web_protocol::CATALOGUE && state.outbox.is_empty(),
        "Shared reference visibility escaped its catalogue and queue");
    ensure!(editor.entries[&route].meta.refs_hidden && editor.rooms[&key].load_body(child)? == before,
        "Changing reference visibility modified the body or did not update the editor's catalogue");

    let mut reader = Library::default();
    room.editable = false;
    project(room.clone(), &mut reader, Some(&state), None)?;
    ensure!(!reader.entries[&route].meta.refs_hidden, "Reader saw an unconfirmed editor change");
    let mut other = room.clone();
    other.scope.owner = "_syntheticReferenceOtherOwner".into();
    let other_route = format!("{ROUTE}{}:{child}", other.scope.key());
    let mut confirmed = Library::default();
    project(other, &mut confirmed, None, None)?;
    room.edits.extend(pending.iter().cloned());
    project(room, &mut confirmed, None, None)?;
    ensure!(confirmed.entries[&route].meta.refs_hidden && !confirmed.entries[&other_route].meta.refs_hidden,
        "Confirmed reference visibility failed to reach readers or crossed room scopes");
    ensure!(confirmed.set_refs_hidden(&route, false, &mut state).is_err() && state.shared_pending_edits[&key].len() == 1,
        "A revoked editor could queue a new reference change");
    Ok(())
}

pub(crate) fn verify() -> Result<()> {
    let mut library = Library::default();
    let mut rooms = fixtures()?;
    let first = rooms.remove(0);
    let other_owner = Room { scope: Scope { owner: "_syntheticB".into(), root: first.scope.root.clone(), folder: false, owned: true }, edits: first.edits.clone(), editable: false, listing: None, listing_created: 0, listing_modified: 0, local_author: None };
    let root = first.scope.root.clone();
    project(first, &mut library, None, None)?;
    project(other_owner, &mut library, None, None)?;
    project(rooms.remove(0), &mut library, None, None)?;
    ensure!(library.entries.len() == 5, "Shared folder leaked a record outside its subtree");
    ensure!(library.entries.values().filter(|row| row.meta.parent.is_none()).count() == 3, "Shares with the same ID were merged");
    let owned = library.owned_entry(&root, &root).context("Missing owner alias")?;
    let (key, _) = room_key(&owned.id).unwrap();
    ensure!(library.scopes[key].owner == "_syntheticB", "Owner alias resolved a guest room");
    let marks = library.mark_sources();
    ensure!(!marks.values().any(|source| source.id == root), "An ambiguous native mark escaped its owner scope");
    ensure!(marks.values().any(|source| source.id == "9b4976fc-45d0-44cc-97b1-c71ee01fc2b9"), "Nested shared marks lost the original document ID");
    for row in library.entries.values() {
        ensure!(row.meta.reading && row.meta.path.is_none(), "A shared document was marked writable");
        if let Some(parent) = &row.meta.parent {
            ensure!(library.entries.get(parent).is_some_and(|parent| parent.meta.folder.is_some()), "Shared ancestry was lost");
        }
        if row.meta.folder.is_none() {
            let (key, id) = room_key(&row.id).context("Missing shared route")?;
            let doc = library.rooms[key].load_body(id)?;
            ensure!(doc.title.text == row.title && !doc.plain_text().is_empty(), "Shared body did not open");
        }
    }
    let legacy_reading = library.entries.values().find(|row| row.meta.folder.is_none()).context("Missing shared document")?.clone();
    ensure!(!visible_row("test-recipient", &root, true, legacy_reading).meta.reading,
        "An old reading flag blocked a recipient with write access");
    verify_reference_visibility()?;
    verify_folder_creation()?;
    verify_shared_trash()?;
    verify_conflict()?;
    Ok(())
}

pub(crate) fn verify_move_into_owned_share() -> Result<()> {
    use crate::{editor::core::Core, model::RichText};
    let fixture: serde_json::Value = serde_json::from_str(&demo_owned(true)?)?;
    let rooms: Vec<Room> = serde_json::from_value(fixture["rooms"].clone())?;
    let room = rooms.into_iter().find(|room| room.scope.folder && room.scope.owned).context("Expected owned folder")?;
    let key = room.scope.key();
    let root = &room.scope.root;
    let mut shared = Journal::new(State::default())?;
    shared.import(&room.edits, &[], None)?;
    let mut personal = Journal::new(serde_json::from_str(fixture["library"].as_str().context("Missing personal library")?)?)?;
    let folder = personal.create_folder("Move original folder", None)?;
    let path = "assets/transfer/check.txt";
    let file = "same attachment bytes";
    let id = personal.create_document(crate::docxml::parse(&format!("<title>Original</title><p>Private only before move</p><figure view-type=\"Card\"><source path=\"{path}\" name=\"check.txt\"/></figure>"))?, Some(&folder))?;
    personal.import_tree(vec![], [(path.into(), file.as_bytes().to_vec())].into())?;
    let mut visible = Core::new(personal.load(&id)?);
    visible.doc.blocks[0].text = RichText::plain("Current original body");
    personal.edit(&id, &visible, None)?;
    let before = personal.load(&id)?;
    personal.state.outbox.clear();
    let reopen = |journal: &Journal| Journal::new(serde_json::from_str(&serde_json::to_string(&journal.state)?)?);

    ensure!(personal.stage_share_move(&key, &shared, root, &id, &[folder.clone()]).is_err()
        && personal.state.shared_moves.is_empty() && personal.state.shared_pending_edits.is_empty(), "Invalid destination left a partial move");
    personal.stage_share_move(&key, &shared, root, root, &[folder.clone(), id.clone()])?;
    ensure!(personal.meta(&folder)?.parent.is_none() && personal.meta(&id)?.share_root.is_none() && personal.state.outbox.is_empty(),
        "Staging changed the private catalogue before the shared write");
    ensure!(personal.stage_share_move(&key, &shared, root, root, &[id.clone()]).is_err(), "Duplicate movement was accepted");
    let edits = personal.state.shared_pending_edits[&key].clone();
    ensure!(edits.first().is_some_and(|edit| edit.note == ASSETS) && edits.last().is_some_and(|edit| edit.note == CATALOGUE), "Shared catalogue was queued before its content");
    let bytes = B64.decode(&edits.iter().find(|edit| edit.note == id).context("Missing body")?.data)?;
    let visible_snapshot = crate::web_protocol::content::open(&bytes)?;
    ensure!(crate::web_protocol::content::render(&visible_snapshot)? == before && visible_snapshot.oplog_vv().iter().count() == 1,
        "The shared seed changed the body or retained private editing history");

    let first = &edits[..edits.len() - 1];
    shared.import(first, &[], Some("body-and-asset".into()))?;
    let confirmed = confirmed_records(Some(&personal.state), &key, first);
    acknowledge_records(&mut personal.state, &key, &confirmed);
    personal = reopen(&personal)?;
    ensure!(shared.live_meta(&folder).is_err() && !personal.finish_share_move(&key, &shared)?
        && personal.load(&id)? == before && personal.state.outbox.is_empty(), "Interruption exposed an incomplete shared folder or switched the source link");

    let last = &edits[edits.len() - 1..];
    let mut tampered = last[0].clone();
    tampered.data = String::new();
    ensure!(confirmed_records(Some(&personal.state), &key, &[tampered]).is_empty()
        && confirmed_records(Some(&personal.state), "other-scope", last).is_empty(), "An unrelated receipt confirmed the move");
    shared.import(last, &[], Some("catalogue".into()))?;
    let confirmed = confirmed_records(Some(&personal.state), &key, last);
    acknowledge_records(&mut personal.state, &key, &confirmed);
    personal = reopen(&personal)?;
    let mut competing = reopen(&personal)?;
    let mut edited = Core::new(competing.load(&id)?);
    edited.doc.blocks[0].text = RichText::plain("Further personal edits");
    competing.edit(&id, &edited, None)?;
    ensure!(competing.finish_share_move(&key, &shared).is_err() && competing.meta(&id)?.share_root.is_none()
        && competing.load(&id)?.plain_text().contains("Further personal edits"), "Move erased a concurrent private update");
    let mut removed = reopen(&shared)?;
    removed.trash_shared_subtrees(root, std::slice::from_ref(&folder))?;
    ensure!(personal.finish_share_move(&key, &removed).is_err() && personal.meta(&folder)?.parent.is_none(),
        "Move linked to a removed shared destination");
    ensure!(personal.finish_share_move(&key, &shared)? && !personal.finish_share_move(&key, &shared)?, "Finish was incomplete or repeated");
    ensure!(personal.state.shared_pending_edits.is_empty() && personal.state.shared_moves.is_empty()
        && personal.state.outbox.len() == 1 && personal.state.outbox[0].note == CATALOGUE, "Source link did not publish as one catalogue edit");
    ensure!(personal.meta(&id)?.share_root.as_deref() == Some(root.as_str()) && personal.meta(&id)?.parent.as_deref() == Some(folder.as_str())
        && shared.live_meta(&folder)?.parent.as_deref() == Some(root.as_str())
        && shared.load(&id)? == before && shared.state.assets[path] == B64.encode(file), "Successful movement changed the original ID, tree, body or attachment");
    Ok(())
}

fn verify_shared_trash() -> Result<()> {
    let mut fixture = fixtures()?.remove(1);
    fixture.editable = true;
    fixture.scope.owned = true;
    let key = fixture.scope.key();
    let root = format!("{ROUTE}{key}:{}", fixture.scope.root);
    let document = format!("{ROUTE}{key}:{}", "9b4976fc-45d0-44cc-97b1-c71ee01fc2b9");
    let mut initial = Library::default();
    let mut state = State::default();
    project(fixture.clone(), &mut initial, Some(&state), None)?;
    let folder = initial.entries[&document].meta.parent.clone().context("Missing shared parent")?;
    let folder_ids = std::slice::from_ref(&folder);
    let doc_ids = std::slice::from_ref(&document);
    ensure!(initial.trash_children(&[root.clone()], &mut state).is_err(), "Trash allowed the root of a share");
    initial.trash_children(folder_ids, &mut state)?;
    ensure!(!initial.entries.contains_key(&folder) && !initial.entries.contains_key(&document), "Trash left a visible shared descendant");
    let trash = initial.owner_trash();
    ensure!(trash.len() == 1 && trash[0].id == folder && trash[0].parent.as_ref() == Some(&root), "A shared subtree split into separate Trash entries");
    ensure!(!initial.edit_owner_trash(&document), "A dependent child was editable as a separate Trash item");
    let mut replay = Library::default();
    project(fixture.clone(), &mut replay, Some(&state), None)?;
    replay.restore_child(&folder, &mut state)?;
    ensure!(replay.entries[&document].meta.parent.as_ref() == Some(&folder) && replay.owner_trash().is_empty(), "Restore lost the original shared folder or document ID");
    replay.trash_children(doc_ids, &mut state)?;
    replay.trash_children(folder_ids, &mut state)?;
    ensure!(replay.owner_trash().len() == 2 && replay.restore_child(&document, &mut state).is_err(), "Restore moved a shared child outside a trashed parent");
    replay.restore_child(&folder, &mut state)?;
    replay.restore_child(&document, &mut state)?;
    replay.trash_children(folder_ids, &mut state)?;
    let original_document = room_key(&document).context("Missing shared document route")?.1;
    let pending_body = fixture.edits.iter().find(|edit| edit.note == original_document).context("Missing shared body edit")?.clone();
    state.shared_pending_edits.get_mut(&key).unwrap().push(Edit { id: uuid::Uuid::new_v4().to_string(), ..pending_body });
    replay.purge_children(folder_ids, &mut state)?;
    ensure!(replay.owner_trash().is_empty() && !replay.entries.contains_key(&document), "Purge left a live shared document or Trash item");
    ensure!(state.outbox.is_empty() && state.shared_pending_edits[&key].len() == 8 && state.shared_pending_edits[&key].iter().all(|edit| edit.note == CATALOGUE),
        "Lifecycle edits changed the personal catalogue, or a permanently deleted body remained queued");
    let mut old_client = Library::default();
    project(fixture.clone(), &mut old_client, Some(&state), None)?;
    ensure!(old_client.owner_trash().is_empty() && !old_client.entries.contains_key(&document), "Old records resurrected a permanently deleted document");
    fixture.edits.extend(state.shared_pending_edits[&key][..7].iter().cloned());
    fixture.editable = false;
    let mut readonly = Library::default();
    project(fixture.clone(), &mut readonly, Some(&state), None)?;
    ensure!(readonly.owner_trash().len() == 1 && !readonly.edit_owner_trash(&folder), "Read-only owner received a writable Trash item");
    ensure!(readonly.restore_child(&folder, &mut state).is_err() && readonly.purge_children(folder_ids, &mut state).is_err(), "Read-only owner changed a Trash item");
    fixture.scope.owned = false;
    fixture.editable = true;
    let mut guest = Library::default();
    project(fixture, &mut guest, Some(&State::default()), None)?;
    ensure!(guest.owner_trash().is_empty() && !guest.edit_owner_trash(&folder), "A participant received the owner's Trash controls");
    Ok(())
}

fn verify_folder_creation() -> Result<()> {
    let mut room = fixtures()?.remove(1);
    let key = room.scope.key();
    let root = format!("{ROUTE}{key}:{}", room.scope.root);
    let mut state = State::default();
    let mut writable = Library::default();
    room.editable = true;
    let source_edits = room.edits.clone();
    let scope = room.scope.clone();
    project(room, &mut writable, Some(&state), None)?;
    let folder = writable.create_in_folder(&root, "验收目录".into(), None, &mut state)?;
    let doc = crate::docxml::parse("<title>验收文档</title><p>共享正文</p>")?;
    let id = writable.create_in_folder(&folder, doc.title.text.clone(), Some(doc), &mut state)?;
    writable.rename_child(&folder, "已命名目录", &mut state)?;
    let mut rename_state = State::default();
    rename_state.shared_pending_edits = state.shared_pending_edits.clone();
    let mut renamed = Library::default();
    project(Room { scope: scope.clone(), edits: source_edits.clone(), editable: true, listing: None, listing_created: 0, listing_modified: 0, local_author: None },
        &mut renamed, Some(&rename_state), None)?;
    renamed.rename_child(&id, "已命名文档", &mut rename_state)?;
    let mut synced = source_edits.clone();
    synced.extend(rename_state.shared_pending_edits[&key].iter().cloned());
    let mut reader = Library::default();
    project(Room { scope: scope.clone(), edits: synced, editable: false, listing: None, listing_created: 0, listing_modified: 0, local_author: None }, &mut reader, None, None)?;
    ensure!(reader.entries[&id].title == "已命名文档"
        && reader.rooms[&key].load_body(room_key(&id).unwrap().1)?.plain_text().contains("共享正文"),
        "The reader did not receive the renamed document and its original body");
    ensure!(reader.rename_child(&id, "只读不能改名", &mut rename_state).is_err(),
        "A read-only member could rename a shared child");
    let outside = format!("{ROUTE}{key}:6925df66-439b-4fe3-b09b-81556a60ca72");
    ensure!(writable.create_in_folder(&outside, "不可见".into(), None, &mut state).is_err(), "Creation escaped the visible subtree");
    ensure!(writable.create_in_folder(&id, "非文件夹".into(), None, &mut state).is_err(), "A document was used as a folder");
    ensure!(state.shared_pending_edits[&key].len() == 4 && state.outbox.is_empty(), "Changes were not isolated to one shared zone");
    let mut replay = Library::default();
    project(Room { scope: scope.clone(), edits: source_edits.clone(), editable: true, listing: None, listing_created: 0, listing_modified: 0, local_author: None }, &mut replay, Some(&state), None)?;
    ensure!(replay.entries[&folder].title == "已命名目录" && replay.entries[&id].meta.parent.as_deref() == Some(folder.as_str()),
        "Reload lost the shared child");
    ensure!(replay.rooms[&key].load_body(room_key(&id).unwrap().1)?.plain_text().contains("共享正文"), "Reload lost the shared body");
    let source = std::slice::from_ref(&id);
    let parent_before = Some(folder.as_str());
    ensure!(replay.place_children(source, &outside, None, false, &mut state).is_err(), "Move escaped the visible subtree");
    let other = fixtures()?.remove(0);
    let foreign = format!("{ROUTE}{}:{}", other.scope.key(), other.scope.root);
    project(other, &mut replay, None, None)?;
    ensure!(replay.place_children(source, &foreign, None, false, &mut state).is_err(), "Move escaped the original share");
    ensure!(replay.place_children(std::slice::from_ref(&folder), &folder, None, false, &mut state).is_err(), "Move allowed a cycle");
    ensure!(replay.place_children(source, &folder, Some(&root), true, &mut state).is_err(), "Move placed a child beside the shared root");
    ensure!(replay.entries[&id].meta.parent.as_deref() == parent_before && state.shared_pending_edits[&key].len() == 4,
        "Rejected moves altered a projected location or upload queue");
    replay.place_children(source, &root, None, false, &mut state)?;
    ensure!(replay.entries[&id].meta.parent.as_deref() == Some(root.as_str()), "Move to the shared root did not update the projection");
    let queued = state.shared_pending_edits.get(&key).context("The shared move was not queued")?;
    ensure!(queued.len() == 5 && queued.last().is_some_and(|edit| edit.note == CATALOGUE) && state.outbox.is_empty(), "Move changed the body or the personal catalogue");
    let previous_rank = replay.entries[&id].meta.shared_order.clone().context("Shared move wrote no cross-client rank")?;
    replay.place_children(source, &root, Some(&folder), true, &mut state)?;
    let rank = replay.entries[&id].meta.shared_order.clone().context("Shared reorder projected no rank")?;
    ensure!(rank < previous_rank && state.shared_pending_edits[&key].len() == 6 && state.outbox.is_empty(),
        "Sibling reorder did not queue exactly one shared catalogue edit");
    replay.place_children(source, &root, Some(&folder), true, &mut state)?;
    ensure!(state.shared_pending_edits[&key].len() == 6, "A repeated placement queued another edit");
    let mut moved = Library::default();
    let owned_scope = Scope { owned: true, ..scope.clone() };
    project(Room { scope: owned_scope, edits: source_edits.clone(), editable: true, listing: None, listing_created: 0, listing_modified: 0, local_author: None }, &mut moved, Some(&state), None)?;
    ensure!(moved.entries[&id].meta.parent.as_deref() == Some(root.as_str()) && moved.entries[&id].meta.shared_order.as_ref() == Some(&rank),
        "Reload lost the moved location or sibling rank");
    let mut personal_root = moved.entries[&root].clone();
    personal_root.id = scope.root.clone();
    personal_root.meta.share_root = Some(scope.root.clone());
    let mut aliases = vec![personal_root];
    moved.overlay_personal_rows(&mut aliases);
    let (_, document) = room_key(&id).context("Missing document route")?;
    ensure!(aliases.iter().any(|row| row.id == document && row.meta.parent.as_deref() == Some(&scope.root) && row.meta.shared_order.as_ref() == Some(&rank)),
        "The owner's My Documents entry did not reflect the shared location");
    let mut remote = source_edits.clone();
    remote.extend(state.shared_pending_edits[&key].iter().cloned());
    let mut participant = Library::default();
    project(Room { scope: scope.clone(), edits: remote, editable: false, listing: None, listing_created: 0, listing_modified: 0, local_author: None }, &mut participant, None, None)?;
    let projected: Vec<_> = participant.entries.values().cloned().collect();
    let order = crate::tree::Tree::new(&projected).children(Some(&root)).iter().map(|row| row.id.as_str()).collect::<Vec<_>>();
    ensure!(order.iter().position(|entry| *entry == id) < order.iter().position(|entry| *entry == folder)
        && participant.entries[&id].meta.shared_order.as_ref() == Some(&rank), "Reader did not see the writer's sibling order");
    let mut readonly = Library::default();
    project(Room { scope, edits: source_edits, editable: false, listing: None, listing_created: 0, listing_modified: 0, local_author: None }, &mut readonly, Some(&state), None)?;
    ensure!(!readonly.entries.contains_key(&id), "Read-only projection replayed local writes without write permission");
    ensure!(readonly.create_in_folder(&root, "只读".into(), None, &mut state).is_err(), "Read-only folder accepted a write");
    ensure!(readonly.place_children(source, &root, None, false, &mut state).is_err(), "Read-only folder accepted a move");
    Ok(())
}
