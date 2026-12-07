//! Browser journal uses the native v4 Loro content protocol without its SQLite transport.
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use loro::{ExportMode, LoroDoc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use crate::{docxml, model::{BlockKind, Document}, store::{DocKind, FileDelta, FileState, Meta, PageWidth, Settings, TrashEntry}};
use crate::cloud_checkpoint::{self, Anchor};
use crate::shared_folder_order::LocationRevisions;

#[path = "cloud_sync/content.rs"] pub mod content;
#[path = "cloud_sync/paragraphs.rs"] mod paragraphs;
#[path = "cloud_sync/table.rs"] mod table;
#[path = "web_history.rs"] mod history;
#[path = "web_backup.rs"] mod backup;
#[path = "web_legacy.rs"] mod legacy;
#[path = "web_share_move.rs"] pub(crate) mod share_move;

pub const CATALOGUE: &str = "00000000-0000-0000-0000-000000000001";
pub const ASSETS: &str = "00000000-0000-0000-0000-000000000002";
const SHARED_PREFERENCES: &str = "shared-personal-preferences";
const ASSET_CHUNK_BYTES: usize = 1024 * 1024;
type Location = (Option<String>, u64, Option<u64>);
pub(crate) const MAX_ASSET_BYTES: usize = 64 * ASSET_CHUNK_BYTES;
#[derive(Clone, Serialize, Deserialize)]
pub struct Edit {
    pub id: String,
    pub note: String,
    pub data: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) author: Option<crate::block_authors::Identity>,
}
fn make_edit(note: &str, data: &[u8]) -> Result<Edit> {
    ensure!(!data.is_empty() && data.len() <= 16 * 1024 * 1024, "CloudKit edit size limit");
    Ok(Edit { id: uuid::Uuid::new_v4().to_string(), note: note.into(), author: None, data: B64.encode(data) })
}
#[derive(Default)]
struct AssetBatch {
    files: BTreeMap<String, String>,
    edits: Vec<Edit>,
}
#[derive(Serialize, Deserialize)]
pub struct State {
    pub version: u8,
    pub peer: String,
    pub snapshots: BTreeMap<String, String>,
    pub outbox: Vec<Edit>,
    pub cursor: Option<String>,
    #[serde(default)] pub selected: Option<String>,
    #[serde(default)] pub pending: BTreeMap<String, Vec<String>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub conflicts: BTreeMap<String, Vec<String>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub conflict_copies: BTreeMap<String, BTreeMap<String, String>>,
    #[serde(default)] pub held: BTreeSet<String>,
    #[serde(default)] pub received: BTreeMap<String, String>,
    #[serde(default)] pub assets: BTreeMap<String, String>,
    #[serde(default)] pub modified: BTreeMap<String, u64>,
    #[serde(default)] pub opened: BTreeMap<String, u64>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub shared_organization: BTreeMap<String, SharedOrganization>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub shared_collections: BTreeMap<String, SharedCollection>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub shared_ranks: BTreeMap<String, u64>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub shared_pending_edits: BTreeMap<String, Vec<Edit>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) shared_moves: BTreeMap<String, share_move::PendingMove>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub shared_page_widths: BTreeMap<String, PageWidth>,
    #[serde(default)] pub settings: Settings,
    #[serde(default, skip_serializing_if = "history::History::is_empty")]
    pub(crate) history: history::History,
    #[serde(default)]
    cloud_history: Option<history::CloudHistory>,
}
#[derive(Default, Serialize, Deserialize)]
pub struct SharedOrganization {
    pub pinned: bool,
    pub starred: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub parent: Option<String>,
}
#[derive(Clone, Copy)]
pub(crate) enum SharedMark { Pin, Star }

impl SharedMark {
    fn preference_key(self, id: &str) -> String {
        let field = match self { Self::Pin => "pin", Self::Star => "star" };
        format!("{field}:{id}")
    }

    fn catalogue_key(self) -> &'static str { match self { Self::Pin => "pinned", Self::Star => "starred" } }

    pub(crate) fn local_value(self, state: &mut SharedOrganization, value: u64) {
        match self { Self::Pin => state.pinned = value != 0, Self::Star => state.starred = value }
    }
}
#[derive(Serialize, Deserialize)]
pub struct SharedCollection { pub title: String, pub parent: Option<String> }

impl Default for State {
    fn default() -> Self {
        let mut peer = [0u8; 8]; peer.copy_from_slice(&uuid::Uuid::new_v4().as_bytes()[..8]);
        Self { version: 1, peer: u64::from_le_bytes(peer).max(2).to_string(), snapshots: BTreeMap::new(),
            outbox: Vec::new(), cursor: None, selected: None, pending: BTreeMap::new(), conflicts: BTreeMap::new(), conflict_copies: BTreeMap::new(), held: BTreeSet::new(), received: BTreeMap::new(), assets: BTreeMap::new(), modified: BTreeMap::new(), opened: BTreeMap::new(),
            shared_organization: BTreeMap::new(), shared_collections: BTreeMap::new(), shared_ranks: BTreeMap::new(), shared_pending_edits: BTreeMap::new(),
            shared_page_widths: BTreeMap::new(), shared_moves: BTreeMap::new(),
            settings: Settings::default(), history: history::History::default(), cloud_history: Some(Default::default()) }
    }
}
pub struct Journal { pub state: State, docs: HashMap<String, LoroDoc>, location_revisions: RefCell<LocationRevisions> }
pub(crate) struct NewEntry {
    pub id: String,
    pub meta: Meta,
    pub document: Option<Document>,
}
// Keep the serialized variants identical to the native v4 catalogue.
#[derive(PartialEq, Serialize, Deserialize)]
enum Life { Live, Trash { deleted: u64, root: Option<String> }, Purged }
#[derive(Clone, Serialize)]
pub struct Entry { pub id: String, pub title: String, pub read_only: bool, pub reason: Option<String> }

impl Journal {
    pub fn new(mut state: State) -> Result<Self> {
        ensure!(state.version == 1, "Unsupported browser journal version");
        let _: u64 = state.peer.parse()?;
        // Earlier builds read checkpoints without indexing their history.
        if state.cloud_history.is_none() {
            state.cloud_history = Some(Default::default());
            state.cursor = None;
        }
        let mut result = Self { state, docs: HashMap::new(), location_revisions: RefCell::default() };
        for (id, bytes) in &result.state.snapshots {
            ensure!(uuid::Uuid::parse_str(id).is_ok(), "Invalid scope");
            result.docs.insert(id.clone(), content::open(&B64.decode(bytes)?)?);
        }
        result.doc(CATALOGUE)?;
        let pending = std::mem::take(&mut result.state.pending);
        for (id, bytes) in pending {
            let data = bytes.iter().map(|b| B64.decode(b)).collect::<Result<Vec<_>,_>>()?;
            result.replay_received(&id, data)?;
        }
        result.refresh_held();
        result.discard_deleted_bodies();
        Ok(result)
    }
    fn doc(&mut self, id: &str) -> Result<&LoroDoc> {
        if !self.docs.contains_key(id) { self.docs.insert(id.into(), content::configured()); }
        Ok(&self.docs[id])
    }
    fn checkpoint(&mut self, id: &str) -> Result<()> {
        let snapshot = self.docs[id].export(ExportMode::Snapshot)?;
        self.state.snapshots.insert(id.into(), B64.encode(snapshot)); Ok(())
    }
    fn queue(&mut self, note: &str, bytes: Vec<u8>) -> Result<()> {
        self.state.outbox.push(make_edit(note, &bytes)?);
        self.checkpoint(note)
    }
    fn life(&self, id: &str) -> Option<Life> {
        let cat = self.docs.get(CATALOGUE)?;
        cat.get_map("entries").get(id)?;
        if cat.get_map("purged-entries").get(id).is_some() { return Some(Life::Purged); }
        serde_json::from_str(&content::value(&cat.get_map(format!("entry-{id}")), "life")?).ok()
    }
    fn live(&self, id: &str) -> bool { self.life(id) == Some(Life::Live) }

    fn refresh_held(&mut self) {
        if self.state.pending.contains_key(CATALOGUE) { return; }
        // Native trash retains the body. Pending edits still apply to that ID,
        // while a purged or unknown ID must never be uploaded by the browser.
        self.state.held = self.state.held.iter().chain(self.state.outbox.iter().map(|e| &e.note)).chain(self.state.conflicts.keys())
            .filter(|id| id.as_str() != CATALOGUE && id.as_str() != ASSETS
                && !matches!(self.life(id), Some(Life::Live | Life::Trash { .. })))
            .cloned().collect();
    }
    pub(crate) fn withhold_upload(&self, id: &str) -> bool {
        self.state.held.contains(id) || self.state.conflicts.contains_key(id)
    }
    pub fn meta(&self, id: &str) -> Result<Meta> {
        let cat = self.docs.get(CATALOGUE).context("Missing catalogue")?;
        let map = cat.get_map(format!("entry-{id}"));
        let mut fields = BTreeMap::new();
        for k in map.keys() {
            if let Some(raw) = content::value(&map, &k) { fields.insert(k.to_string(), serde_json::from_str::<Value>(&raw)?); }
        }
        let (parent, order, root_order) = serde_json::from_value(fields.remove("location").unwrap_or(json!([null, 0, null])))?;
        let created = fields.get("created").and_then(Value::as_u64).unwrap_or(0);
        fields.insert("created".into(), json!(created));
        fields.insert("modified".into(), json!(self.state.modified.get(id).copied().unwrap_or(created)));
        let mut meta: Meta = serde_json::from_value(serde_json::to_value(fields)?)?;
        meta.parent = parent; meta.order = order; meta.top_order = root_order;
        meta.shared_order = if meta.parent.is_some() && LocationRevisions::has_ranks(cat) {
            let mut revisions = self.location_revisions.borrow_mut();
            revisions.update(cat)?;
            revisions.rank(cat, id)
        } else { None };
        meta.opened = self.state.opened.get(id).copied().unwrap_or(0);
        meta.path = None; meta.rel.clear();
        Ok(meta)
    }

    pub fn workspace_entries(&self) -> Vec<crate::store::Entry> {
        self.workspace_rows(false)
    }

    pub(crate) fn workspace_rows(&self, include_unloaded: bool) -> Vec<crate::store::Entry> {
        use crate::store::Entry as StoreEntry;
        if self.state.pending.contains_key(CATALOGUE) { return vec![]; }
        let Some(cat) = self.docs.get(CATALOGUE) else { return vec![]; };
        let mut rows = BTreeMap::new();
        for key in cat.get_map("entries").keys() {
            let id = key.to_string();
            if uuid::Uuid::parse_str(&id).is_err() || (!self.live(&id) && !self.state.held.contains(&id)) { continue; }
            let Ok(mut meta) = self.meta(&id) else { continue; };
            let mut row = if let Some(folder) = &meta.folder {
                StoreEntry { id: id.clone(), meta: meta.clone(), title: folder.clone(), icon: None,
                    body: "".into(), note: None, top: String::new(), reminders: vec![], links: vec![] }
            } else {
                let doc = self.docs.get(&id).and_then(|d| content::render(d).ok());
                if doc.is_none() && meta.share_root.is_none() && !include_unloaded { continue; }
                if self.state.held.contains(&id) { meta.parent = None; }
                // A Markdown file has no backing file in the browser. Board
                // documents retain their native catalogue kind.
                meta.markdown = false;
                let (title, icon, body, links) = doc.map_or_else(
                    || {
                        let known = content::value(&cat.get_map("list-titles"), &id);
                        let title = known.unwrap_or_else(|| {
                            let kind = if meta.share_root.is_some() { crate::settings::tr("共享文档", "Shared document") }
                                else { crate::settings::tr("文档", "Document") };
                            format!("{kind} · {}", &id[..8])
                        });
                        (title, None, "".into(), vec![])
                    },
                    |doc| (doc.title.text.clone(), doc.icon.clone(), doc.plain_text().into(), doc.doc_links()));
                StoreEntry { id: id.clone(), meta, title, icon, body, links, note: None, top: String::new(), reminders: vec![] }
            };
            if self.state.held.contains(&id) {
                row.title = format!("{} · 恢复副本", crate::settings::display_title(&row.title));
            }
            rows.insert(id, row);
        }
        // Preserve raw CRDT locations. Cut a cycle or an unavailable parent only in the visible tree.
        let mut roots = BTreeSet::new();
        for id in rows.keys() {
            let mut path: Vec<&String> = vec![];
            let mut current = id;
            while let Some(parent) = rows[current].meta.parent.as_ref() {
                if let Some(i) = path.iter().position(|&x| x == current) {
                    if let Some(root) = path[i..].iter().min() { roots.insert((*root).clone()); }
                    break;
                }
                path.push(current);
                if !rows.contains_key(parent) { roots.insert(current.clone()); break; }
                current = parent;
            }
        }
        for id in roots { if let Some(row) = rows.get_mut(&id) { row.meta.parent = None; } }
        rows.into_values().collect()
    }
    pub fn entries(&self) -> Vec<Entry> {
        self.workspace_entries().into_iter().filter(|row| row.meta.folder.is_none()).map(|row| {
            let reason = if self.state.held.contains(&row.id) { Some("原文档已移除，本地修改保留为恢复副本，可导出".into()) }
                else if self.state.pending.contains_key(&row.id) { Some("文档历史尚未完整下载，暂时只读".into()) }
                else { self.load(&row.id).ok().as_ref().and_then(unsupported) };
            Entry { id: row.id, title: crate::settings::display_title(&row.title), read_only: reason.is_some(), reason }
        }).collect()
    }
    pub(crate) fn live_meta(&self, id: &str) -> Result<Meta> {
        ensure!(self.live(id) && !self.state.held.contains(id) && !self.state.pending.contains_key(CATALOGUE), "文档不可用");
        self.meta(id)
    }

    fn personal_meta(&self, id: &str) -> Result<Meta> {
        let meta = self.live_meta(id)?;
        ensure!(meta.share_root.is_none(), "请在共享工作区管理此项目");
        Ok(meta)
    }

    pub fn can_manage(&self, id: &str) -> bool { self.personal_meta(id).is_ok() }

    pub(crate) fn owned_share_roots(&self) -> BTreeMap<String, bool> {
        if self.state.pending.contains_key(CATALOGUE) { return BTreeMap::new(); }
        self.docs[CATALOGUE].get_map("entries").keys().filter_map(|key| {
            if !self.live(&key) || [CATALOGUE, ASSETS].contains(&key.as_str()) || uuid::Uuid::parse_str(&key).is_err() { return None; }
            let meta = self.meta(&key).ok()?;
            (meta.share_root.as_deref() == Some(key.as_str())).then(|| (key.to_string(), meta.folder.is_some()))
        }).collect()
    }

    pub(crate) fn has_catalogue_entry(&self, id: &str) -> bool {
        self.docs[CATALOGUE].get_map("entries").get(id).is_some()
    }

    #[cfg(all(target_family = "wasm", feature = "web-sync"))]
    pub(crate) fn new_shared_root(id: &str, title: &str, kind: &str, owned: bool) -> Result<NewEntry> {
        let title = title.trim();
        ensure!(!title.is_empty() && title.encode_utf16().count() <= 120, "请输入共享项目名称");
        ensure!(uuid::Uuid::parse_str(id)?.get_version() == Some(uuid::Version::Random), "Invalid shared root");
        use crate::store::DocKind;
        let mut meta = Meta::default();
        let document = match kind {
            "document" => Some(Document { title: crate::model::RichText::plain(title), ..Default::default() }),
            "board" => {
                meta.kind = DocKind::Board;
                Some(crate::whiteboard::file_doc(Default::default(), title))
            }
            "folder" => { meta.folder = Some(title.into()); None }
            _ => anyhow::bail!("Invalid shared item type"),
        };
        if owned { meta.share_root = Some(id.into()); }
        Ok(NewEntry { id: id.into(), meta, document })
    }

    #[cfg(all(target_family = "wasm", feature = "web-sync"))]
    pub(crate) fn register_shared_root(&mut self, id: &str, title: &str, kind: &str, body: Option<Edit>) -> Result<()> {
        let NewEntry { mut meta, .. } = Self::new_shared_root(id, title, kind, true)?;
        self.validate_destination(None, None, false)?;
        if self.has_catalogue_entry(id) {
            let existing = self.live_meta(id)?;
            ensure!(existing.share_root == meta.share_root && existing.folder.is_some() == meta.folder.is_some()
                && existing.kind == meta.kind, "此共享项目已变更");
            return Ok(());
        }
        // The native private catalogue waits for a document body before
        // materializing a link. Reuse the original seed, including its CRDT
        // identities, as the owner's private recovery body.
        let body = match body {
            Some(edit) if kind != "folder" && edit.note == id => {
                let bytes = B64.decode(&edit.data)?;
                let doc = content::open(&bytes)?;
                ensure!(content::render(&doc)?.title.text == title.trim(), "Invalid shared root title");
                let snapshot = B64.encode(doc.export(ExportMode::Snapshot)?);
                Some((edit, doc, snapshot))
            }
            None if kind == "folder" => None,
            _ => anyhow::bail!("Invalid shared root body"),
        };
        let cat = self.docs[CATALOGUE].fork();
        cat.set_peer_id(self.state.peer.parse()?)?;
        let before = cat.oplog_vv();
        meta.created = crate::time::now();
        cat.get_map("entries").insert(id, true)?;
        cat.get_map("list-titles").insert(id, title.trim())?;
        let entry = cat.get_map(format!("entry-{id}"));
        for (key, value) in Self::catalogue_fields(&meta)? { entry.insert(&key, serde_json::to_string(&value)?)?; }
        entry.insert("life", serde_json::to_string(&Life::Live)?)?;
        self.commit_catalogue(cat, before)?;
        if let Some((edit, doc, snapshot)) = body {
            self.docs.insert(id.into(), doc);
            self.state.snapshots.insert(id.into(), snapshot);
            self.state.outbox.push(edit);
        }
        Ok(())
    }

    pub(crate) fn owned_shared_document(&self, id: &str) -> Option<Meta> {
        self.live_meta(id).ok().filter(|meta| meta.share_root.as_deref() == Some(id) && meta.folder.is_none())
    }

    pub(crate) fn shared_mark(&self, id: &str, mark: SharedMark) -> Option<u64> {
        let value = self.shared_preference(&mark.preference_key(id))?;
        // Current native favorites use milliseconds. Older imports can use seconds.
        Some(if matches!(mark, SharedMark::Star) && value >= 1_000_000_000_000 { value / 1000 } else { value })
    }

    fn shared_preference(&self, key: &str) -> Option<u64> {
        if self.state.pending.contains_key(CATALOGUE) { return None; }
        let map = self.docs[CATALOGUE].get_map(SHARED_PREFERENCES);
        serde_json::from_str(&content::value(&map, key).or_else(|| content::value(&map, &format!("legacy:{key}")))?).ok()
    }

    pub(crate) fn shared_rank(&self, id: &str) -> Option<u64> { self.shared_preference(&format!("rank:{id}")) }

    pub(crate) fn set_shared_mark(&mut self, id: &str, mark: SharedMark, value: u64) -> Result<()> {
        ensure!(!self.state.pending.contains_key(CATALOGUE), "文档目录尚未完整下载");
        let key = mark.preference_key(id);
        let value = if matches!(mark, SharedMark::Star) { value.saturating_mul(1000) } else { value };
        let encoded = serde_json::to_string(&value)?;
        if content::value(&self.docs[CATALOGUE].get_map(SHARED_PREFERENCES), &key).as_deref() == Some(encoded.as_str()) { return Ok(()); }
        let cat = self.docs[CATALOGUE].fork();
        cat.set_peer_id(self.state.peer.parse()?)?;
        let before = cat.oplog_vv();
        // A zero overrides a legacy mark even when that mark arrives later.
        cat.get_map(SHARED_PREFERENCES).insert(&key, encoded)?;
        self.commit_catalogue(cat, before)
    }

    pub(crate) fn set_owned_share_mark(&mut self, id: &str, mark: SharedMark, value: u64) -> Result<()> {
        let meta = self.owned_shared_document(id).context("共享原文暂不可用")?;
        let current = match mark { SharedMark::Pin => u64::from(meta.pinned), SharedMark::Star => meta.starred };
        if current == value { return Ok(()); }
        let cat = self.docs[CATALOGUE].fork();
        cat.set_peer_id(self.state.peer.parse()?)?;
        let before = cat.oplog_vv();
        let fields = cat.get_map(format!("entry-{id}"));
        match mark {
            SharedMark::Pin => { fields.insert(mark.catalogue_key(), serde_json::to_string(&(value != 0))?)?; }
            SharedMark::Star if value == 0 => { fields.delete(mark.catalogue_key())?; }
            SharedMark::Star => { fields.insert(mark.catalogue_key(), serde_json::to_string(&value)?)?; }
        }
        self.commit_catalogue(cat, before)
    }

    pub fn update_meta(&mut self, id: &str, update: impl FnOnce(&mut Meta)) -> Result<()> {
        let old = self.personal_meta(id)?;
        let mut next = old.clone();
        update(&mut next);
        let old = Self::catalogue_fields(&old)?;
        let next = Self::catalogue_fields(&next)?;
        if old == next { return Ok(()); }
        let peer = self.state.peer.parse::<u64>()?;
        let cat = self.doc(CATALOGUE)?; cat.set_peer_id(peer)?;
        let before = cat.oplog_vv();
        let map = cat.get_map(format!("entry-{id}"));
        for key in old.keys().filter(|key| !next.contains_key(*key)) { map.delete(key)?; }
        for (key, value) in next { if old.get(&key) != Some(&value) { map.insert(&key, serde_json::to_string(&value)?)?; } }
        cat.commit();
        let update = cat.export(ExportMode::updates(&before))?;
        self.queue(CATALOGUE, update)
    }
    pub(crate) fn shared_refs_available(&self, id: &str) -> bool {
        self.live_meta(id).is_ok_and(|meta| meta.folder.is_none())
    }

    pub(crate) fn set_shared_refs_hidden(&mut self, id: &str, hidden: bool) -> Result<()> {
        let meta = self.live_meta(id)?;
        ensure!(meta.folder.is_none(), "共享文档暂不可用");
        if meta.refs_hidden == hidden { return Ok(()); }
        let cat = self.docs[CATALOGUE].fork();
        cat.set_peer_id(self.state.peer.parse()?)?;
        let before = cat.oplog_vv();
        cat.get_map(format!("entry-{id}")).insert("refs_hidden", serde_json::to_string(&hidden)?)?;
        self.commit_catalogue(cat, before)
    }

    fn catalogue_fields(meta: &Meta) -> Result<BTreeMap<String, Value>> {
        let mut fields: BTreeMap<String, Value> = serde_json::from_value(serde_json::to_value(meta)?)?;
        for key in ["opened", "modified", "path", "name", "parent", "order", "root_order"] { fields.remove(key); }
        fields.insert("location".into(), json!([meta.parent,meta.order,meta.top_order]));
        fields.insert("life".into(), serde_json::to_value(Life::Live)?);
        Ok(fields)
    }

    fn trashed(&self) -> BTreeMap<String, (u64, Option<String>)> {
        if self.state.pending.contains_key(CATALOGUE) { return BTreeMap::new(); }
        self.docs[CATALOGUE].get_map("entries").keys().filter_map(|key| match self.life(&key) {
            Some(Life::Trash { deleted, root }) => Some((key.to_string(), (deleted, root))),
            _ => None,
        }).collect()
    }

    pub fn list_trash(&self) -> Vec<TrashEntry> {
        let trashed = self.trashed();
        let titles = self.docs[CATALOGUE].get_map("list-titles");
        let mut rows: Vec<_> = trashed.iter().filter_map(|(id, (deleted, root))| {
            if root.as_ref().is_some_and(|parent| trashed.contains_key(parent)) { return None; }
            let meta = self.meta(id).ok()?;
            let doc = self.docs.get(id).and_then(|body| content::render(body).ok());
            let folder = meta.folder.is_some();
            let (title, icon) = match &meta.folder {
                Some(title) => (title.clone(), None),
                None => doc.map_or_else(|| (content::value(&titles, id).unwrap_or_default(), None),
                    |doc| (doc.title.text, doc.icon)),
            };
            Some(TrashEntry { id: id.clone(), title, icon, deleted: *deleted, folder, share_root: meta.share_root.clone(), parent: meta.parent.clone(), meta })
        }).collect();
        rows.sort_by(|a, b| b.deleted.cmp(&a.deleted).then_with(|| a.id.cmp(&b.id)));
        rows
    }

    pub(crate) fn in_shared_folder(&self, root: &str, id: &str) -> bool {
        if id == root { return false; }
        let mut current = id.to_owned();
        let mut seen = BTreeSet::new();
        while seen.insert(current.clone()) && self.life(&current).is_some() {
            let Some(parent) = self.meta(&current).ok().and_then(|meta| meta.parent) else { return false; };
            if parent == root { return true; }
            current = parent;
        }
        false
    }

    pub(crate) fn shared_trash(&self, root: &str) -> Vec<TrashEntry> {
        self.list_trash().into_iter().filter(|row| self.in_shared_folder(root, &row.id)).collect()
    }

    pub(crate) fn is_shared_trash_root(&self, root: &str, id: &str) -> bool {
        !self.state.pending.contains_key(CATALOGUE) && self.in_shared_folder(root, id)
            && matches!(self.life(id), Some(Life::Trash { root, .. })
                if root.as_deref().is_none_or(|group| !matches!(self.life(group), Some(Life::Trash { .. }))))
    }

    pub(crate) fn shared_removed(&self, root: &str, id: &str) -> bool {
        matches!(self.life(id), Some(Life::Trash { .. } | Life::Purged)) && self.in_shared_folder(root, id)
    }

    pub(crate) fn trash_shared_subtrees(&mut self, root: &str, ids: &[String]) -> Result<()> {
        ensure!(!self.state.pending.contains_key(CATALOGUE), "文档目录尚未完整下载");
        let positions = self.catalogue_positions();
        let selected: BTreeSet<_> = ids.iter().map(String::as_str).collect();
        for id in &selected {
            ensure!(self.in_shared_folder(root, id) && self.live(id), "共享项目暂不可用");
        }
        let mut groups = Vec::new();
        for (id, meta) in &positions {
            let mut group = selected.get(id.as_str()).copied();
            let mut parent = meta.parent.clone();
            let mut seen = BTreeSet::from([id.clone()]);
            while let Some(next) = parent {
                if next == root || !seen.insert(next.clone()) { break; }
                if let Some(ancestor) = selected.get(next.as_str()) { group = Some(*ancestor); }
                parent = self.live_meta(&next).ok().and_then(|meta| meta.parent);
            }
            if let Some(group) = group {
                groups.push((id.clone(), (group != id).then(|| group.to_owned())));
            }
        }
        self.trash_entries(&groups)
    }

    pub(crate) fn restore_shared(&mut self, root: &str, id: &str) -> Result<()> {
        ensure!(self.is_shared_trash_root(root, id), "回收站中没有此共享项目");
        let meta = self.meta(id)?;
        let parent = meta.parent.as_deref().filter(|parent| *parent == root || self.in_shared_folder(root, parent));
        ensure!(parent.and_then(|id| self.personal_meta(id).ok()).is_some_and(|meta| meta.folder.is_some()), "请先恢复上级文件夹。");
        ensure!(self.trashed().iter().filter(|(_, (_, group))| group.as_deref() == Some(id))
            .all(|(child, _)| self.in_shared_folder(root, child)), "不能恢复共享文件夹外的项目");
        self.restore(id)?;
        Ok(())
    }

    pub(crate) fn purge_shared(&mut self, root: &str, ids: &[String]) -> Result<BTreeSet<String>> {
        ensure!(ids.iter().all(|id| self.is_shared_trash_root(root, id)), "共享回收站内容已变更，请确认后重试");
        let removed: BTreeSet<_> = self.trashed().into_iter().filter_map(|(id, (_, group))| {
            (ids.contains(&id) || group.is_some_and(|group| ids.contains(&group))).then_some(id)
        }).collect();
        ensure!(removed.iter().all(|id| self.in_shared_folder(root, id)), "不能删除共享文件夹外的项目");
        self.purge_trash(ids)?;
        Ok(removed)
    }

    pub(crate) fn offline_recoveries(&self) -> Vec<(String, String)> {
        self.state.held.iter().filter_map(|id| {
            if self.life(id) != Some(Life::Purged) || self.meta(id).ok()?.share_root.is_some() { return None; }
            let doc = self.load(id).ok()?;
            Some((id.clone(), doc.title.text))
        }).collect()
    }

    pub(crate) fn resolve_offline_recovery(&mut self, id: &str, keep: bool) -> Result<Option<String>> {
        ensure!(self.state.held.contains(id) && self.life(id) == Some(Life::Purged), "离线恢复副本已不可用");
        let meta = self.meta(id)?;
        ensure!(meta.share_root.is_none(), "请在共享工作区管理此项目");
        let mut doc = self.load(id)?;
        let copy = if keep {
            ensure!(content::local_assets(&doc).iter().all(|path| self.state.assets.contains_key(path)),
                "离线恢复副本的附件尚未下载完整");
            let title = crate::settings::display_title(&doc.title.text);
            doc.title = crate::model::RichText::plain(crate::localized_format!("{} · 恢复副本", "{} · recovered", title));
            let copy = uuid::Uuid::new_v4().to_string();
            self.import_tree(vec![NewEntry { id: copy.clone(), meta: Meta { kind: meta.kind, ..Meta::default() },
                document: Some(doc) }], Default::default())?;
            Some(copy)
        } else { None };
        self.state.outbox.retain(|edit| edit.note != id);
        self.state.held.remove(id);
        self.discard_body(id);
        Ok(copy)
    }

    pub fn trash_entries(&mut self, entries: &[(String, Option<String>)]) -> Result<()> {
        if entries.is_empty() { return Ok(()); }
        let deleted = crate::time::now();
        let mut changes = Vec::with_capacity(entries.len());
        for (id, root) in entries {
            self.personal_meta(id)?;
            changes.push((id.as_str(), Life::Trash { deleted, root: root.clone() }, false));
        }
        self.update_life(changes)
    }

    pub fn restore(&mut self, id: &str) -> Result<bool> {
        self.restore_group(id).map(|(moved, _)| moved)
    }

    fn restore_group(&mut self, id: &str) -> Result<(bool, Vec<(String, Meta)>)> {
        let trashed = self.trashed();
        ensure!(trashed.contains_key(id), "回收站中没有此项目");
        let mut moved = false;
        let mut changes = Vec::new();
        let mut restored = Vec::new();
        for key in trashed.keys().filter(|key| key.as_str() == id || trashed[*key].1.as_deref() == Some(id)) {
            let mut meta = self.meta(key)?;
            ensure!(meta.share_root.is_none(), "请在共享工作区恢复此项目");
            let move_to_root = key == id && meta.parent.as_deref().is_some_and(|parent| !self.can_manage(parent));
            moved |= move_to_root;
            if move_to_root { meta.parent = None; meta.order = 0; meta.top_order = None; }
            restored.push((key.clone(), meta));
            changes.push((key.as_str(), Life::Live, move_to_root));
        }
        self.update_life(changes)?;
        Ok((moved, restored))
    }

    pub(crate) fn restore_with_history(&mut self, id: &str) -> Result<(bool, Vec<FileDelta>)> {
        let (moved, restored) = self.restore_group(id)?;
        let changes = restored.into_iter().map(|(id, meta)| {
            let after = Some(self.file_state(&id, meta));
            FileDelta { id, before: None, after }
        }).collect();
        Ok((moved, changes))
    }

    pub(crate) fn trash_with_history(&mut self, entries: &[(String, Option<String>)]) -> Result<Vec<FileDelta>> {
        let changes = entries.iter().map(|(id, _)| {
            let before = Some(self.file_state(id, self.personal_meta(id)?));
            Ok(FileDelta { id: id.clone(), before, after: None })
        }).collect::<Result<Vec<_>>>()?;
        self.trash_entries(entries)?;
        if self.state.selected.as_ref().is_some_and(|id| entries.iter().any(|(removed, _)| removed == id)) {
            self.state.selected = None;
        }
        Ok(changes)
    }

    pub(crate) fn purge_trash(&mut self, ids: &[String]) -> Result<()> {
        ensure!(!self.state.pending.contains_key(CATALOGUE), "文档目录尚未完整下载");
        let trashed = self.trashed();
        let mut roots = BTreeSet::new();
        for id in ids {
            ensure!(!matches!(id.as_str(), CATALOGUE | ASSETS), "回收站内容无法识别");
            if self.life(id) == Some(Life::Purged) { continue; }
            ensure!(trashed.contains_key(id), "回收站内容已变更，请确认后重试");
            roots.insert(id.as_str());
        }
        let ids = trashed.into_iter().filter_map(|(id, (_, root))| {
            (roots.contains(id.as_str()) || root.as_deref().is_some_and(|root| roots.contains(root))).then_some(id)
        });
        self.purge_trashed_entries(ids)
    }

    pub(crate) fn clear_personal_trash(&mut self, ids: &[String]) -> Result<(usize, usize)> {
        ensure!(!self.state.pending.contains_key(CATALOGUE), "文档目录尚未完整下载");
        let trashed = self.trashed();
        let mut linked = BTreeSet::new();
        for (id, (_, root)) in &trashed {
            if self.meta(id)?.share_root.is_some() {
                linked.insert(id.as_str());
                if let Some(root) = root { linked.insert(root.as_str()); }
            }
        }
        let (personal, protected): (Vec<_>, Vec<_>) = ids.iter().filter(|id| trashed.contains_key(*id))
            .cloned().partition(|id| !linked.contains(id.as_str()));
        self.purge_trash(&personal)?;
        Ok((personal.len(), protected.len()))
    }

    pub(crate) fn expire_trash(&mut self, now: u64) -> Result<bool> {
        let cutoff = now.saturating_sub(crate::store::TRASH_DAYS * 86_400);
        let expired: Vec<_> = self.trashed().into_iter().filter_map(|(id, (deleted, _))| {
            (deleted <= cutoff && !self.withhold_upload(&id) && !self.state.pending.contains_key(&id)
                && self.meta(&id).is_ok_and(|meta| meta.share_root.is_none())).then_some(id)
        }).collect();
        if expired.is_empty() { return Ok(false); }
        self.purge_trashed_entries(expired.into_iter())?;
        Ok(true)
    }

    fn purge_trashed_entries(&mut self, ids: impl Iterator<Item = String>) -> Result<()> {
        let mut ids = ids.peekable();
        if ids.peek().is_none() { return Ok(()); }
        let cat = self.docs[CATALOGUE].fork();
        cat.set_peer_id(self.state.peer.parse()?)?;
        let before = cat.oplog_vv();
        let purged = cat.get_map("purged-entries");
        let mut removed = BTreeSet::new();
        for id in ids {
            ensure!(!matches!(id.as_str(), CATALOGUE | ASSETS), "回收站内容无法识别");
            ensure!(self.meta(&id)?.share_root.is_none(), "请在共享工作区管理此项目");
            if let Some(body) = self.docs.get(&id).filter(|_| !self.state.pending.contains_key(&id)) {
                purged.insert(&id, serde_json::to_string(&body.oplog_vv())?)?;
            } else { purged.insert(&id, true)?; }
            cat.get_map(format!("entry-{id}")).insert("life", serde_json::to_string(&Life::Purged)?)?;
            removed.insert(id);
        }
        self.commit_catalogue(cat, before)?;
        self.state.outbox.retain(|edit| !removed.contains(&edit.note));
        for id in removed {
            self.state.held.remove(&id);
            self.discard_body(&id);
        }
        Ok(())
    }

    fn discard_body(&mut self, id: &str) {
        self.docs.remove(id);
        self.state.snapshots.remove(id);
        self.state.pending.remove(id);
        self.state.conflicts.remove(id);
        self.state.conflict_copies.remove(id);
        self.state.opened.remove(id);
        self.state.modified.remove(id);
        self.state.history.purge(id);
        if let Some(history) = &mut self.state.cloud_history { history.purge(id); }
        if self.state.selected.as_deref() == Some(id) { self.state.selected = None; }
        self.state.settings.scroll_top.remove(id);
        self.state.settings.selections.remove(id);
    }

    fn discard_deleted_bodies(&mut self) {
        if self.state.pending.contains_key(CATALOGUE) { return; }
        let deleted: Vec<_> = self.docs[CATALOGUE].get_map("purged-entries").keys()
            .filter(|id| !matches!(id.as_str(), CATALOGUE | ASSETS) && !self.state.held.contains(id.as_str()))
            .map(|id| id.to_string()).collect();
        for id in deleted { self.discard_body(&id); }
    }

    fn update_life(&mut self, changes: Vec<(&str, Life, bool)>) -> Result<()> {
        // Keep a subtree lifecycle transition in one catalogue record. Only
        // install the fork after both the update and its snapshot serialize.
        let cat = self.docs[CATALOGUE].fork();
        cat.set_peer_id(self.state.peer.parse()?)?;
        let before = cat.oplog_vv();
        for (id, life, move_to_root) in changes {
            let map = cat.get_map(format!("entry-{id}"));
            map.insert("life", serde_json::to_string(&life)?)?;
            if move_to_root { map.insert("location", "[null,0,null]")?; }
        }
        self.commit_catalogue(cat, before)
    }

    fn commit_catalogue(&mut self, cat: LoroDoc, before: loro::VersionVector) -> Result<()> {
        cat.commit();
        let bytes = cat.export(ExportMode::updates(&before))?;
        ensure!(!bytes.is_empty() && bytes.len() <= 16 * 1024 * 1024, "CloudKit edit size limit");
        let snapshot = cat.export(ExportMode::Snapshot)?;
        self.docs.insert(CATALOGUE.into(), cat);
        self.state.snapshots.insert(CATALOGUE.into(), B64.encode(snapshot));
        self.state.outbox.push(Edit { id: uuid::Uuid::new_v4().to_string(), note: CATALOGUE.into(), author: None, data: B64.encode(bytes) });
        Ok(())
    }
    pub(crate) fn shared_placements(&self) -> BTreeMap<String, crate::shared_placement::Placement> {
        let map = self.docs[CATALOGUE].get_map(crate::shared_placement::KEY);
        map.keys().filter_map(|key| {
            let value = serde_json::from_str(&content::value(&map, &key)?).ok()?;
            Some((key.to_string(), value))
        }).collect()
    }
    pub(crate) fn has_shared_collection(&self, id: &str) -> bool {
        let map = self.docs[CATALOGUE].get_map(crate::shared_placement::KEY);
        content::value(&map, id).and_then(|raw| serde_json::from_str::<crate::shared_placement::Placement>(&raw).ok())
            .is_some_and(|placement| placement.title.is_some())
    }
    pub(crate) fn save_shared_layout(&mut self, placements: &BTreeMap<String, crate::shared_placement::Placement>, ranks: &[(String, u64)]) -> Result<()> {
        ensure!(!self.state.pending.contains_key(CATALOGUE), "文档目录尚未完整下载");
        let previous = self.shared_placements();
        if &previous == placements && ranks.is_empty() { return Ok(()); }
        let cat = self.docs[CATALOGUE].fork();
        cat.set_peer_id(self.state.peer.parse()?)?;
        let before = cat.oplog_vv();
        let map = cat.get_map(crate::shared_placement::KEY);
        for (id, placement) in placements {
            if previous.get(id) != Some(placement) { map.insert(id, serde_json::to_string(placement)?)?; }
        }
        for id in previous.keys().filter(|id| !placements.contains_key(*id)) { map.delete(id)?; }
        let preferences = cat.get_map(SHARED_PREFERENCES);
        for (id, rank) in ranks { preferences.insert(&format!("rank:{id}"), serde_json::to_string(rank)?)?; }
        self.commit_catalogue(cat, before)
    }
    pub fn load(&self, id: &str) -> Result<Document> {
        ensure!(self.live(id) || self.state.held.contains(id), "This note has been removed or is unavailable");
        ensure!(!self.state.pending.contains_key(id) && !self.state.pending.contains_key(CATALOGUE), "Note history is still downloading");
        self.load_body(id)
    }
    pub(crate) fn share_body_available(&self, id: &str) -> bool {
        !self.state.pending.contains_key(CATALOGUE)
            && matches!(self.life(id), None | Some(Life::Live))
    }
    pub(crate) fn load_body(&self, id: &str) -> Result<Document> {
        content::render(self.text_state(id)?)
    }
    pub(crate) fn text_state(&self, id: &str) -> Result<&LoroDoc> {
        ensure!(!self.state.pending.contains_key(id), "Note history is still downloading");
        self.docs.get(id).context("Note content is still downloading")
    }
    pub fn read_only(&self, id: &str, doc: &Document) -> bool {
        !self.can_manage(id) || self.state.pending.contains_key(id) || unsupported(doc).is_some()
    }
    pub fn create(&mut self, xml: &str) -> Result<String> { self.create_document(docxml::parse(xml)?, None) }
    pub fn create_document(&mut self, mut doc: Document, parent: Option<&str>) -> Result<String> {
        self.validate_destination(None, parent, false)?;
        crate::store::blocks::assign_seed_ids(&mut doc);
        self.create_entry(parent, None, Some(content::seed(&doc)?))
    }

    pub fn create_folder(&mut self, title: &str, parent: Option<&str>) -> Result<String> {
        self.validate_destination(None, parent, true)?;
        self.create_entry(parent, Some(title.into()), None)
    }

    pub(crate) fn create_board(&mut self, title: &str, board: &crate::whiteboard::Board, parent: Option<&str>) -> Result<String> {
        self.validate_destination(None, parent, true)?;
        let id = uuid::Uuid::new_v4().to_string();
        self.import_tree(vec![NewEntry {
            id: id.clone(),
            meta: Meta { kind: DocKind::Board, parent: parent.map(str::to_owned), ..Meta::default() },
            document: Some(crate::whiteboard::file_doc(board.clone(), title)),
        }], BTreeMap::new())?;
        Ok(id)
    }

    pub(crate) fn import_destination(&self, parent: Option<&str>) -> Result<()> {
        self.validate_destination(None, parent, true)
    }

    /// Stage a document tree and its attachment records before publishing any
    /// of it to the in-memory journal, local snapshots, or upload queue.
    pub(crate) fn import_tree(&mut self, entries: Vec<NewEntry>, assets: BTreeMap<String, Vec<u8>>) -> Result<()> {
        let entries = entries.into_iter().map(|entry| (entry, Life::Live, None));
        self.import_entries(entries, assets)
    }

    fn import_entries(&mut self, entries: impl IntoIterator<Item = (NewEntry, Life, Option<u64>)>,
        assets: BTreeMap<String, Vec<u8>>) -> Result<()> {
        let mut entries = entries.into_iter().peekable();
        if entries.peek().is_none() && assets.is_empty() { return Ok(()); }
        let AssetBatch { files, mut edits } = self.prepare_assets(assets)?;
        if entries.peek().is_none() {
            self.state.outbox.extend(edits);
            self.state.assets.extend(files);
            return Ok(());
        }
        let mut documents = Vec::new();
        let mut snapshots = BTreeMap::new();
        let cat = self.docs[CATALOGUE].fork();
        cat.set_peer_id(self.state.peer.parse()?)?;
        let before = cat.oplog_vv();
        let now = crate::time::now();
        let mut timestamps = BTreeMap::new();
        for (NewEntry { id, mut meta, document }, life, modified) in entries {
            if let Some(mut doc) = document {
                cat.get_map("list-titles").insert(&id, doc.title.text.as_str())?;
                crate::store::blocks::assign_seed_ids(&mut doc);
                let seed = content::seed(&doc)?;
                let decoded = content::open(&seed)?;
                snapshots.insert(id.clone(), B64.encode(decoded.export(ExportMode::Snapshot)?));
                edits.push(make_edit(&id, &seed)?);
                documents.push((id.clone(), decoded));
            }
            cat.get_map("entries").insert(&id, true)?;
            let entry = cat.get_map(format!("entry-{id}"));
            if let Some(modified) = modified { timestamps.insert(id, modified); }
            else { meta.created = now; }
            let mut fields = Self::catalogue_fields(&meta)?;
            fields.insert("life".into(), serde_json::to_value(life)?);
            for (key,value) in fields { entry.insert(&key, serde_json::to_string(&value)?)?; }
        }
        cat.commit();
        edits.push(make_edit(CATALOGUE, &cat.export(ExportMode::updates(&before))?)?);
        snapshots.insert(CATALOGUE.into(), B64.encode(cat.export(ExportMode::Snapshot)?));
        self.docs.extend(documents);
        self.docs.insert(CATALOGUE.into(), cat);
        self.state.snapshots.extend(snapshots);
        self.state.outbox.extend(edits);
        self.state.assets.extend(files);
        self.state.modified.extend(timestamps);
        Ok(())
    }

    fn prepare_assets(&self, assets: BTreeMap<String, Vec<u8>>) -> Result<AssetBatch> {
        use sha2::{Digest, Sha256};
        let mut batch = AssetBatch::default();
        for (path, bytes) in assets {
            ensure!(path.starts_with("assets/") && path.len() <= 2048 && !path.contains("..") && !path.contains(':'), "Unsafe asset path");
            ensure!(bytes.len() <= MAX_ASSET_BYTES, "Invalid attachment size");
            let encoded = B64.encode(&bytes);
            if let Some(existing) = self.state.assets.get(&path) {
                ensure!(*existing == encoded, "Attachment path already holds different content");
                continue;
            }
            let digest = format!("{:x}", Sha256::digest(&bytes));
            for part in 0..bytes.len().max(1).div_ceil(ASSET_CHUNK_BYTES) {
                let start = part * ASSET_CHUNK_BYTES;
                let end = (start + ASSET_CHUNK_BYTES).min(bytes.len());
                let mut record = serde_json::to_vec(&json!({"path":path,"digest":digest,"size":bytes.len(),"part":part}))?;
                record.push(b'\n');
                record.extend_from_slice(&bytes[start..end]);
                batch.edits.push(make_edit(ASSETS, &record)?);
            }
            batch.files.insert(path, encoded);
        }
        Ok(batch)
    }

    fn create_entry(&mut self, parent: Option<&str>, folder: Option<String>, seed: Option<Vec<u8>>) -> Result<String> {
        let id = uuid::Uuid::new_v4().to_string();
        let mut title = None;
        if let Some(seed) = seed {
            let graph = content::open(&seed)?;
            title = Some(paragraphs::read(&graph, crate::editor::core::TITLE)?.text);
            self.docs.insert(id.clone(), graph);
            self.queue(&id, seed)?;
        }
        let peer = self.state.peer.parse::<u64>()?;
        let cat = self.doc(CATALOGUE)?; cat.set_peer_id(peer)?;
        let before = cat.oplog_vv();
        cat.get_map("entries").insert(&id, true)?;
        if let Some(title) = title { cat.get_map("list-titles").insert(&id, title.as_str())?; }
        let entry = cat.get_map(format!("entry-{id}"));
        let now = crate::time::now();
        let meta = Meta { folder, created: now, modified: now, parent: parent.map(str::to_owned), ..Meta::default() };
        for (key, val) in Self::catalogue_fields(&meta)? { entry.insert(&key, serde_json::to_string(&val)?)?; }
        cat.commit();
        let update = cat.export(ExportMode::updates(&before))?;
        self.queue(CATALOGUE, update)?;
        Ok(id)
    }

    fn validate_destination(&self, id: Option<&str>, parent: Option<&str>, folders_only: bool) -> Result<()> {
        ensure!(!self.state.pending.contains_key(CATALOGUE), "文档目录尚未完整下载");
        let mut seen = BTreeSet::new();
        let mut current = parent.map(str::to_owned);
        while let Some(key) = current {
            ensure!(id != Some(key.as_str()) && seen.insert(key.clone()), "不能移动到自身或其子目录");
            let meta = self.personal_meta(&key)?;
            ensure!(!folders_only || meta.folder.is_some(), "目标文件夹不存在");
            current = meta.parent;
        }
        Ok(())
    }

    pub fn set_parent(&mut self, id: &str, parent: Option<&str>) -> Result<Meta> {
        self.move_entries(&[id.into()], parent)?;
        self.meta(id)
    }

    pub(crate) fn move_entries(&mut self, ids: &[String], parent: Option<&str>) -> Result<Vec<FileDelta>> {
        if ids.is_empty() { return Ok(vec![]); }
        for id in ids {
            self.personal_meta(id)?;
            self.validate_destination(Some(id), parent, true)?;
        }
        // A location update appends the item without overwriting concurrent sibling moves.
        let mut order = self.docs[CATALOGUE].get_map("entries").keys().filter_map(|key| {
            if !self.live(&key) { return None; }
            let meta = self.meta(&key).ok()?;
            (meta.parent.as_deref() == parent).then_some(if parent.is_some() { meta.order } else { meta.top_order.unwrap_or(0) })
        }).max().unwrap_or(0);
        let mut locations = Vec::with_capacity(ids.len());
        for id in ids {
            order = order.checked_add(1).context("文件夹排序超出范围")?;
            locations.push((id.clone(), (parent.map(str::to_owned), if parent.is_some() { order } else { 0 }, parent.is_none().then_some(order))));
        }
        self.save_locations(locations)
    }

    pub(crate) fn place_shared_items(&mut self, ids: &[String], parent: &str, before: Option<&str>, reorder: bool) -> Result<Vec<String>> {
        let mut entries: BTreeMap<_, _> = self.catalogue_positions().into_iter().collect();
        for id in ids {
            let source = entries.get(id).context("共享项目位置已变更")?;
            ensure!(!reorder || source.parent.as_deref() == Some(parent), "目标位置已改变，请重试");
            self.validate_destination(Some(id), Some(parent), true)?;
        }
        let mut ranks = BTreeMap::new();
        let mut locations: Vec<(String, Location)> = Vec::new();
        for id in ids {
            let source = &entries[id];
            let moved = source.parent.as_deref() != Some(parent);
            let siblings = || entries.iter().filter(|(key, meta)| key.as_str() != id && meta.parent.as_deref() == Some(parent))
                .map(|(key, meta)| (key.as_str(), meta));
            let planned = fdl_core::store::shared_folder_rank_changes(id, source, siblings(), before, moved)?;
            if moved {
                let order = siblings().map(|(_, meta)| meta.order).fold(source.order, u64::max)
                    .checked_add(1).context("文件夹排序超出范围")?;
                let entry = entries.get_mut(id).unwrap();
                entry.parent = Some(parent.to_owned());
                entry.order = order;
                entry.top_order = None;
                locations.push((id.clone(), (entry.parent.clone(), order, None)));
            }
            for (key, rank) in planned {
                entries.get_mut(&key).unwrap().shared_order = Some(rank.clone());
                ranks.insert(key, rank);
            }
        }
        if ranks.is_empty() { return Ok(vec![]); }
        let cat = self.docs[CATALOGUE].fork();
        cat.set_peer_id(self.state.peer.parse()?)?;
        let version = cat.oplog_vv();
        for (id, location) in locations { cat.get_map(format!("entry-{id}")).insert("location", serde_json::to_string(&location)?)?; }
        cat.commit();
        let mut revisions = self.location_revisions.borrow().clone();
        revisions.update(&cat)?;
        for (id, rank) in &ranks { revisions.write(&cat, id, rank)?; }
        self.commit_catalogue(cat, version)?;
        Ok(ranks.into_keys().collect())
    }

    fn catalogue_positions(&self) -> Vec<(String, Meta)> {
        self.docs[CATALOGUE].get_map("entries").keys().filter_map(|id| {
            if matches!(id.as_str(), CATALOGUE | ASSETS) || uuid::Uuid::parse_str(&id).is_err() || !self.live(&id) { return None; }
            Some((id.to_string(), self.meta(&id).ok()?))
        }).collect()
    }

    pub(crate) fn reorder_personal(&mut self, id: &str, anchor: &str, position: crate::tree::DropPosition) -> Result<Vec<FileDelta>> {
        use crate::tree::DropPosition::{After, Before, Into};
        let source = self.personal_meta(id)?;
        let target = self.personal_meta(anchor)?;
        let parent = match position {
            Into => Some(anchor),
            _ if id == anchor => return Ok(vec![]),
            _ => target.parent.as_deref(),
        };
        self.validate_destination(Some(id), parent, true)?;
        let mut siblings = self.catalogue_positions().into_iter().filter(|(_, meta)| meta.parent.as_deref() == parent).collect::<Vec<_>>();
        siblings.sort_by(|(a, left), (b, right)| (left.place(), a).cmp(&(right.place(), b)));
        let previous = siblings.iter().position(|(key, _)| key == id);
        if let Some(index) = previous { siblings.remove(index); }
        let index = match position {
            Into => siblings.len(),
            Before | After => siblings.iter().position(|(key, _)| key == anchor)
                .context("目标位置已改变，请重试")? + usize::from(matches!(position, After)),
        };
        if source.parent.as_deref() == parent && previous == Some(index) { return Ok(vec![]); }
        siblings.insert(index, (id.to_owned(), source));
        self.save_locations(Self::numbered_locations(parent, siblings))
    }

    pub(crate) fn initialize_manual_order(&mut self) -> Result<()> {
        ensure!(!self.state.pending.contains_key(CATALOGUE), "文档目录尚未完整下载");
        let initialized = self.state.settings.home_manual_initialized;
        let mut groups = BTreeMap::<Option<String>, Vec<(String, Meta)>>::new();
        for (id, meta) in self.catalogue_positions() { groups.entry(meta.parent.clone()).or_default().push((id, meta)); }
        let locations = groups.into_iter().flat_map(|(parent, mut siblings)| {
            if initialized && siblings.iter().all(|(_, meta)| meta.place().0) { return vec![]; }
            siblings.sort_by(|(a, left), (b, right)| (left.place(), a).cmp(&(right.place(), b)));
            Self::numbered_locations(parent.as_deref(), siblings)
        }).collect();
        self.write_locations(locations)?;
        self.state.settings.home_manual_initialized = true;
        Ok(())
    }

    fn numbered_locations(parent: Option<&str>, siblings: Vec<(String, Meta)>) -> Vec<(String, Location)> {
        siblings.into_iter().enumerate().filter_map(|(index, (id, old))| {
            let rank = index as u64 + 1;
            let positional_order = if parent.is_some() { rank } else { old.order };
            let root_order = parent.is_none().then_some(rank);
            (old.parent.as_deref() != parent || old.order != positional_order || old.top_order != root_order)
                .then(|| (id, (parent.map(str::to_owned), positional_order, root_order)))
        }).collect()
    }

    fn write_locations(&mut self, locations: Vec<(String, Location)>) -> Result<()> {
        if locations.is_empty() { return Ok(()); }
        let cat = self.docs[CATALOGUE].fork();
        cat.set_peer_id(self.state.peer.parse()?)?;
        let before = cat.oplog_vv();
        for (id, location) in locations { cat.get_map(format!("entry-{id}")).insert("location", serde_json::to_string(&location)?)?; }
        self.commit_catalogue(cat, before)
    }

    fn save_locations(&mut self, locations: Vec<(String, Location)>) -> Result<Vec<FileDelta>> {
        let mut changes = Vec::with_capacity(locations.len());
        let mut updates = Vec::with_capacity(locations.len());
        for (id, location) in locations.into_iter().collect::<BTreeMap<_, _>>() {
            let old = self.meta(&id)?;
            if (&old.parent, old.order, old.top_order) == (&location.0, location.1, location.2) { continue; }
            let before = self.file_state(&id, old);
            let after = FileState { parent: location.0.clone(), order: location.1, top_order: location.2, ..before.clone() };
            changes.push(FileDelta { id: id.clone(), before: Some(before), after: Some(after) });
            updates.push((id, location));
        }
        self.write_locations(updates)?;
        Ok(changes)
    }

    fn file_state(&self, id: &str, meta: Meta) -> FileState {
        let title = meta.folder.clone().or_else(|| self.load_body(id).ok().map(|doc| doc.title.text)).unwrap_or_default();
        FileState::from_meta(title, &meta)
    }

    pub(crate) fn apply_location_history(&mut self, changes: &[FileDelta], redo: bool) -> Result<()> {
        ensure!(!self.state.pending.contains_key(CATALOGUE), "文档目录尚未完整下载");
        let mut locations = BTreeMap::new();
        for change in changes {
            let (before, after) = (change.before.as_ref(), change.after.as_ref());
            let (from, to) = (if redo { before.zip(after) } else { after.zip(before) }).context("此项文件操作暂时无法撤销或重做")?;
            let id = &change.id;
            ensure!(self.live(id) && from.title == to.title && from.folder == to.folder, "文件状态已改变，未执行撤销或重做");
            let current = self.meta(id)?;
            ensure!((current.folder.is_some(), &current.parent, current.order, current.top_order) == (from.folder, &from.parent, from.order, from.top_order),
                "文件位置已被其他操作改变，未执行撤销或重做");
            ensure!(current.share_root.is_none() || from.parent == to.parent, "请在共享工作区管理此项目");
            locations.insert(id.clone(), (to.parent.clone(), to.order, to.top_order));
        }
        for (id, (target, _, _)) in &locations {
            let mut visited = BTreeSet::from([id.clone()]);
            let mut parent = target.clone();
            while let Some(id) = parent {
                ensure!(visited.insert(id.clone()), "目标层级包含循环");
                let meta = self.personal_meta(&id).context("原文件夹已不存在，未改变层级")?;
                ensure!(meta.folder.is_some(), "原文件夹已不存在，未改变层级");
                parent = locations.get(&id).map_or(meta.parent, |location| location.0.clone());
            }
        }
        self.write_locations(locations.into_iter().collect())
    }

    pub(crate) fn apply_lifecycle_history(&mut self, changes: &[FileDelta], redo: bool) -> Result<()> {
        let Some(first) = changes.first() else { return Ok(()); };
        ensure!(!self.state.pending.contains_key(CATALOGUE), "文档目录尚未完整下载");
        let added = first.before.is_none();
        let restoring = redo == added;
        let items: BTreeMap<_, _> = changes.iter().map(|change| {
            ensure!(change.before.is_none() == added && change.after.is_some() == added, "无法识别此批文档操作");
            Ok((change.id.as_str(), change.before.as_ref().or(change.after.as_ref()).context("无法识别此批文档")?))
        }).collect::<Result<_>>()?;
        ensure!(items.len() == changes.len(), "无法识别此批文档");

        // Resolve all group roots before changing the catalogue. On restore the
        // entire group must still be in Trash, with its original destination.
        let deleted = crate::time::now();
        let mut updates = Vec::with_capacity(items.len());
        for (&id, expected) in &items {
            let meta = self.meta(id)?;
            ensure!(meta.share_root.is_none() && !self.state.held.contains(id) && !self.state.conflicts.contains_key(id),
                "文档正在共享或需要处理，未执行操作");
            ensure!((meta.folder.is_some(), &meta.parent, meta.order, meta.top_order) ==
                (expected.folder, &expected.parent, expected.order, expected.top_order),
                "文件位置已被其他操作改变，未执行撤销或重做");
            let mut root = None;
            let mut parent = expected.parent.as_deref();
            let mut seen = BTreeSet::from([id]);
            while let Some(next) = parent {
                ensure!(seen.insert(next), "目标层级包含循环");
                if let Some(folder) = items.get(next) {
                    ensure!(folder.folder, "原文件夹已不存在，未改变层级");
                    root = Some(next.to_owned());
                    parent = folder.parent.as_deref();
                } else {
                    ensure!(!restoring || self.personal_meta(next).is_ok_and(|folder| folder.folder.is_some()),
                        "原文件夹已不存在，未改变层级");
                    break;
                }
            }
            if restoring {
                ensure!(matches!(self.life(id), Some(Life::Trash { root: old_root, .. }) if old_root == root)
                    && (expected.folder || self.docs.contains_key(id)), "文档已不在回收站或尚未下载完整");
            } else {
                ensure!(self.live(id), "文件状态已改变，未执行撤销");
            }
            let life = if restoring { Life::Live } else { Life::Trash { deleted, root } };
            updates.push((id, life, false));
        }
        if restoring {
            ensure!(!self.trashed().iter().any(|(id, (_, root))|
                !items.contains_key(id.as_str()) && root.as_deref().is_some_and(|id| items.contains_key(id))),
                "回收站中的删除分组已变化，未执行操作");
        } else {
            ensure!(!self.catalogue_positions().iter().any(|(id, meta)|
                !items.contains_key(id.as_str()) && meta.parent.as_deref().is_some_and(|id| items.contains_key(id))),
                "文件夹里有后来新增的内容，未执行操作");
        }
        self.update_life(updates)?;
        if !restoring && self.state.selected.as_deref().is_some_and(|id| items.contains_key(id)) {
            self.state.selected = None;
        }
        Ok(())
    }

    pub fn rename(&mut self, id: &str, title: &str) -> Result<Meta> {
        if self.personal_meta(id)?.folder.is_some() {
            self.update_meta(id, |meta| meta.rename_folder(title))?;
        } else {
            let doc = self.load(id)?;
            let mut core = crate::editor::core::Core::new(doc);
            if core.doc.title.text != title {
                core.checkpoint(crate::editor::core::EditKind::Other);
                core.doc.title = crate::model::RichText::plain(title);
                self.edit(id, &core, None)?;
            }
        }
        self.meta(id)
    }
    pub fn edit(&mut self, id: &str, core: &crate::editor::core::Core, saved_group: Option<u64>) -> Result<Option<u64>> {
        ensure!(self.live(id) && !self.read_only(id, &core.doc), "This document was removed or is read-only. Export your unsynced changes before continuing");
        self.edit_document(id, core, saved_group, None, false)
    }

    // A room may predate its catalogue entry. The caller supplies a checked,
    // writable room and a document that belongs to that room's visible tree.
    pub(crate) fn edit_shared(&mut self, id: &str, core: &crate::editor::core::Core, saved_group: Option<u64>,
        assets: BTreeMap<String, Vec<u8>>) -> Result<Option<u64>> {
        ensure!(self.share_body_available(id) && !self.state.pending.contains_key(id), "共享文档尚未同步完整");
        let prepared = if assets.is_empty() { None } else { Some(self.prepare_assets(assets)?) };
        self.edit_document(id, core, saved_group, prepared, true)
    }

    pub(crate) fn edit_with_assets(&mut self, id: &str, core: &crate::editor::core::Core, saved_group: Option<u64>,
        assets: BTreeMap<String, Vec<u8>>) -> Result<Option<u64>> {
        ensure!(self.live(id) && !self.read_only(id, &core.doc), "This document was removed or is read-only. Export your unsynced changes before continuing");
        let prepared = self.prepare_assets(assets)?;
        self.edit_document(id, core, saved_group, Some(prepared), false)
    }

    fn edit_document(&mut self, id: &str, core: &crate::editor::core::Core, saved_group: Option<u64>, assets: Option<AssetBatch>, shared: bool) -> Result<Option<u64>> {
        ensure!(unsupported(&core.doc).is_none(), "This document contains unsupported content; read-only");
        let peer = self.state.peer.parse()?;
        let now = crate::time::now_ms();
        let previous = if !shared && self.state.history.automatic_due(id, now) {
            self.load(id).ok().and_then(|doc| self.state.history.prepare(id, &doc, now).ok().flatten())
        } else { None };
        let mut updates = vec![]; let mut group = saved_group;
        let live = self.docs.get(id).context("文档暂不可用")?;
        let title_changed = paragraphs::read(live, crate::editor::core::TITLE)?.text != core.doc.title.text;
        let steps = core.cloud_save_steps(saved_group);
        // A later step can reject duplicate IDs after an earlier step generated an update.
        let staged = shared || assets.is_some() || steps.len() > 1;
        let doc = if staged { live.fork() } else { live.clone() };
        for step in steps {
            if let Some(update) = content::edit_with_transfer(&doc, peer, step.body, step.transfer)? { updates.push(make_edit(id, &update)?); }
            group = step.group;
        }
        if updates.is_empty() { return Ok(group); }
        let snapshot = B64.encode(doc.export(ExportMode::Snapshot)?);
        if title_changed && self.live(id) {
            let cat = self.docs[CATALOGUE].fork();
            cat.set_peer_id(peer)?;
            let before = cat.oplog_vv();
            cat.get_map("list-titles").insert(id, core.doc.title.text.as_str())?;
            self.commit_catalogue(cat, before)?;
        }
        if staged { self.docs.insert(id.into(), doc); }
        if let Some(AssetBatch { files, edits }) = assets {
            self.state.assets.extend(files);
            self.state.outbox.extend(edits);
        }
        self.state.outbox.extend(updates);
        self.state.snapshots.insert(id.into(), snapshot);
        self.state.modified.insert(id.into(), now / 1000);
        if let Some(previous) = previous { self.state.history.append(id, previous, self.state.settings.history_limit()); }
        Ok(group)
    }

    pub(crate) fn versions(&self, id: &str) -> Vec<fdl_core::versions::Version> {
        if !self.live(id) { return vec![]; }
        self.state.history.versions(id)
    }
    pub(crate) fn version_document(&self, id: &str, name: &str) -> Result<Document> {
        ensure!(self.live(id), "文档暂不可用");
        self.state.history.document(id, name)
    }
    pub(crate) fn save_version(&mut self, id: &str) -> Result<bool> {
        self.personal_meta(id)?;
        let doc = self.load(id)?;
        let Some(version) = self.state.history.prepare(id, &doc, crate::time::now_ms())? else { return Ok(false); };
        self.state.history.append(id, version, self.state.settings.history_limit());
        Ok(true)
    }
    pub(crate) fn set_version_label(&mut self, id: &str, name: &str, label: Option<&str>) -> Result<()> {
        self.personal_meta(id)?;
        self.state.history.label(id, name, label)
    }
    pub(crate) fn delete_version(&mut self, id: &str, name: &str) -> Result<()> {
        self.personal_meta(id)?;
        self.state.history.remove(id, name);
        Ok(())
    }
    pub(crate) fn restore_version(&mut self, id: &str, name: &str) -> Result<Document> {
        let chosen = self.version_document(id, name)?;
        let current = self.load(id)?;
        ensure!(!self.read_only(id, &current) && unsupported(&chosen).is_none(), "此文档暂时无法恢复到此版本");
        if current == chosen { return Ok(current); }
        let now = crate::time::now_ms();
        let recovery = self.state.history.prepare(id, &current, now)?;
        let doc = self.docs.get(id).context("文档暂不可用")?.fork();
        let Some(data) = content::edit(&doc, self.state.peer.parse()?, &chosen)? else { return Ok(current); };
        ensure!(data.len() <= 16 * 1024 * 1024, "CloudKit edit size limit");
        let snapshot = B64.encode(doc.export(ExportMode::Snapshot)?);
        let materialized = content::render(&doc)?;
        if let Some(recovery) = recovery { self.state.history.append(id, recovery, self.state.settings.history_limit()); }
        self.docs.insert(id.into(), doc);
        self.state.snapshots.insert(id.into(), snapshot);
        self.state.modified.insert(id.into(), now / 1000);
        self.state.outbox.push(Edit { id: uuid::Uuid::new_v4().to_string(), note: id.into(), author: None, data: B64.encode(data) });
        Ok(materialized)
    }
    /// Validate all bytes before updating the durable cursor. The caller snapshots
    /// and restores the journal on any failure, then atomically persists the result.
    pub fn import(&mut self, edits: &[Edit], uploaded: &[String], cursor: Option<String>) -> Result<()> {
        use sha2::{Digest, Sha256};
        let mut batches: BTreeMap<String, Vec<Vec<u8>>> = BTreeMap::new();
        let confirmed = {
            let queued: BTreeMap<_, _> = self.state.outbox.iter().map(|edit| (edit.id.as_str(), edit)).collect();
            let mut confirmed = BTreeSet::new();
            for edit in edits {
                if let Some(local) = queued.get(edit.id.as_str()) {
                    ensure!(local.note == edit.note && local.data == edit.data, "CloudKit record differs from the queued local change");
                    confirmed.insert(edit.id.as_str());
                }
            }
            confirmed
        };
        for edit in edits {
            ensure!(uuid::Uuid::parse_str(&edit.id).is_ok() && uuid::Uuid::parse_str(&edit.note).is_ok(), "Invalid CloudKit record ID");
            let bytes = B64.decode(&edit.data)?;
            ensure!(!bytes.is_empty() && bytes.len() <= 16 * 1024 * 1024, "Invalid CloudKit edit size");
            let digest = format!("{:x}", Sha256::digest(&bytes));
            if let Some(old) = self.state.received.get(&edit.id) {
                ensure!(*old == digest, "Immutable CloudKit record changed");
                if edit.note == ASSETS || !cloud_checkpoint::wrapped(&bytes) { continue; }
            }
            if edit.note == ASSETS { self.ingest_asset(&bytes)?; }
            else {
                let (index, body) = cloud_checkpoint::unpack(&bytes)?;
                let payload = if body.len() == bytes.len() { bytes } else {
                    ensure!(index.records.len() <= 160 && index.records.iter().all(|id|
                        id != &edit.id && uuid::Uuid::parse_str(id).is_ok()), "Invalid checkpoint coverage");
                    let (snapshot, status) = content::import_recoverable(content::configured(), body)
                        .map_err(|_| anyhow::anyhow!("Incomplete cloud checkpoint"))?;
                    ensure!(status.pending.is_none(), "Incomplete cloud checkpoint");
                    let version = snapshot.oplog_vv();
                    ensure!(version == LoroDoc::decode_import_blob_meta(body, true)?.partial_end_vv
                        && index.versions.iter().all(|anchor| version.includes_vv(&anchor.version)), "Incomplete cloud checkpoint");
                    if edit.note != CATALOGUE {
                        self.state.cloud_history.get_or_insert_with(Default::default).record(&edit.note, &snapshot, index.versions);
                    }
                    body.to_vec()
                };
                batches.entry(edit.note.clone()).or_default().push(payload);
            }
            self.state.received.insert(edit.id.clone(), digest);
        }
        for (id, mut bytes) in batches {
            if id != CATALOGUE && !self.state.pending.contains_key(CATALOGUE)
                && self.life(&id) == Some(Life::Purged) && !self.withhold_upload(&id)
                && !self.state.outbox.iter().any(|edit| edit.note == id) { continue; }
            // Older pending/conflict payloads are predecessors of this page's
            // edits. Prepend them so same-peer counters stay continuous when
            // Loro applies the batch (append order used to feed gaps first).
            if let Some(older) = self.state.pending.get(&id).or_else(|| self.state.conflicts.get(&id)) {
                let mut combined = older.iter().map(|b| B64.decode(b)).collect::<Result<Vec<_>,_>>()?;
                combined.append(&mut bytes);
                bytes = combined;
            }
            self.replay_received(&id, bytes)?;
        }
        self.state.outbox.retain(|edit| !uploaded.contains(&edit.id) && !confirmed.contains(edit.id.as_str()));
        self.state.cursor = cursor;
        self.refresh_held();
        self.discard_deleted_bodies();
        Ok(())
    }
    pub(crate) fn retry_document_conflict(&mut self, id: &str) -> Result<()> {
        let bytes = self.state.conflicts.get(id).context("This document no longer needs recovery")?
            .iter().map(|data| B64.decode(data)).collect::<Result<Vec<_>, _>>()?;
        self.replay_received(id, bytes)?;
        self.refresh_held();
        self.discard_deleted_bodies();
        Ok(())
    }
    pub(crate) fn restore_shared_conflict_body(&mut self, id: &str, doc: LoroDoc, received: Option<String>) {
        self.docs.insert(id.into(), doc);
        if let Some(snapshot) = received { self.state.conflicts.insert(id.into(), vec![snapshot]); }
    }
    fn replay_received(&mut self, id: &str, bytes: Vec<Vec<u8>>) -> Result<()> {
        let candidate = self.docs.get(id).map_or_else(content::configured, LoroDoc::fork);
        let before = candidate.oplog_vv();
        let imported = match content::import_batch_recoverable(candidate, &bytes) {
            Ok((candidate, imported)) => (candidate, imported),
            Err(failure) => {
                // Loro rejected or panicked (e.g. discontinuous counters). Keep the
                // previous document and park payloads so sync can retry without
                // aborting the wasm module.
                log::warn!("web iCloud import for {id} recovered from {failure:?}");
                let keep_conflict = self.state.conflicts.contains_key(id);
                let queued = bytes.iter().map(|data| B64.encode(data)).collect();
                if keep_conflict {
                    self.state.pending.remove(id);
                    self.state.conflicts.insert(id.into(), queued);
                } else {
                    self.state.pending.insert(id.into(), queued);
                }
                return Ok(());
            }
        };
        let (candidate, imported) = imported;
        let incomplete = imported.pending.is_some();
        let conflict = id != CATALOGUE && !incomplete
            && content::render(&candidate).is_err_and(|error| error.is::<content::ConflictingBlockShapes>());
        if conflict || incomplete {
            let keep_conflict = conflict || self.state.conflicts.contains_key(id);
            let queued = bytes.iter().map(|data| B64.encode(data)).collect();
            if keep_conflict {
                // Retain the last readable document and exclude its edits from upload.
                self.state.pending.remove(id);
                self.state.conflicts.insert(id.into(), queued);
            } else {
                self.state.pending.insert(id.into(), queued);
            }
            return Ok(());
        }
        let snapshot = candidate.export(ExportMode::Snapshot)?;
        if id != CATALOGUE && candidate.oplog_vv() != before {
            let (tips, recovery) = cloud_checkpoint::archive_frontiers(&candidate, &before, &bytes)?;
            let latest = candidate.oplog_frontiers();
            let mut anchors = Vec::new();
            if !before.is_empty() { anchors.push(Anchor { version: before, recovery }); }
            for tips in tips.into_iter().filter(|tips| *tips != latest) {
                let version = candidate.frontiers_to_vv(&tips).context("Missing iCloud history")?;
                anchors.push(Anchor { version, recovery });
            }
            self.state.cloud_history.get_or_insert_with(Default::default).record(id, &candidate, anchors);
        }
        self.docs.insert(id.into(), candidate);
        self.state.snapshots.insert(id.into(), B64.encode(snapshot));
        self.state.conflicts.remove(id);
        self.state.pending.remove(id);
        if id != CATALOGUE { self.state.modified.insert(id.into(), crate::time::now()); }
        Ok(())
    }
    fn ingest_asset(&mut self, bytes: &[u8]) -> Result<()> {
        use sha2::{Digest, Sha256};
        let split = bytes.iter().position(|b| *b==b'\n').context("Invalid asset header")?;
        let header: Value = serde_json::from_slice(&bytes[..split])?;
        let path = header["path"].as_str().context("Missing asset path")?;
        ensure!(path.starts_with("assets/") && !path.contains("..") && !path.contains(':') && path.len() <= 2048, "Unsafe asset path");
        let size = header["size"].as_u64().context("Missing asset size")? as usize;
        let part = header["part"].as_u64().context("Missing asset part")? as usize;
        let digest = header["digest"].as_str().context("Missing asset digest")?;
        ensure!(size <= 64*1024*1024 && digest.len()==64 && digest.bytes().all(|b| b.is_ascii_hexdigit()), "Invalid asset");
        let count = size.max(1).div_ceil(1024*1024);
        ensure!(part < count && bytes.len()-split-1 == size.saturating_sub(part*1024*1024).min(1024*1024), "Invalid asset chunk");
        let key = format!("chunk:{digest}:{size}:{part}");
        self.state.assets.insert(key, B64.encode(&bytes[split+1..]));
        let chunks = (0..count).map(|p| self.state.assets.get(&format!("chunk:{digest}:{size}:{p}")).map(|s| B64.decode(s)).transpose()).collect::<Result<Vec<_>,_>>()?;
        if chunks.iter().all(Option::is_some) {
            let full = chunks.into_iter().flatten().flatten().collect::<Vec<_>>();
            ensure!(format!("{:x}",Sha256::digest(&full))==digest, "Attachment checksum mismatch");
            self.state.assets.insert(path.into(), B64.encode(full));
        }
        Ok(())
    }

    pub(crate) fn cloud_versions(&self, id: &str) -> Result<Vec<(i64, String, String)>> {
        self.personal_meta(id)?;
        let archive = self.state.cloud_history.as_ref().context("Missing iCloud history")?;
        Ok(archive.list(id, self.text_state(id)?))
    }

    pub(crate) fn cloud_version(&self, id: &str, sequence: i64) -> Result<Document> {
        self.personal_meta(id)?;
        let archive = self.state.cloud_history.as_ref().context("Missing iCloud history")?;
        archive.document(id, sequence, self.text_state(id)?)
    }

    pub(crate) fn restore_cloud_version(&mut self, id: &str, sequence: i64) -> Result<String> {
        let mut doc = self.cloud_version(id, sequence)?;
        ensure!(content::local_assets(&doc).iter().all(|path| self.state.assets.contains_key(path)),
            "{}", crate::settings::tr("此版本的附件尚未同步，请联网后重试。", "The attachments for this version are still syncing. Try again when online."));
        let title = crate::settings::display_title(&doc.title.text);
        doc.title = crate::model::RichText::plain(crate::localized_format!("{} · 恢复副本", "{} · recovered", title));
        self.create_document(doc, None)
    }
}

pub fn unsupported(doc: &Document) -> Option<String> {
    let mut unsupported = false;
    // An unknown imported block still has no editor. The other native kinds
    // use the same CRDT structure and editor commands as the Mac.
    doc.for_each_block(|b| { if matches!(b.kind, BlockKind::Raw { .. }) { unsupported=true; } });
    unsupported.then(|| "此文档包含暂不支持编辑的内容，已按只读模式打开".into())
}
