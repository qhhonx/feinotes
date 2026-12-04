//! Portable snapshots and read-only projection of a personal library.

use super::*;
use crate::model::{Block, BlockId};
use crate::store::{Trashed, blocks::Payload, sqlite_format};
use wasm_bindgen::prelude::*;

#[derive(Deserialize)]
struct StoredBlock { id: String, parent: Option<String>, payload: String }

#[derive(Deserialize)]
struct StoredDocument { header: String, blocks: Vec<StoredBlock> }

impl StoredDocument {
    fn decode(self) -> Result<Document> {
        let mut children: HashMap<Option<u64>, Vec<Block>> = HashMap::new();
        let mut seen = BTreeSet::new();
        for row in self.blocks {
            let id = row.id.parse::<i64>()? as u64;
            ensure!(seen.insert(id), "备份包含重复的内容块标识");
            let parent = row.parent.as_deref().map(str::parse::<i64>).transpose()?.map(|id| id as u64);
            children.entry(parent).or_default().push(serde_json::from_str::<Payload>(&row.payload)?.decode(BlockId(id))?);
        }
        fn project(children: &mut HashMap<Option<u64>, Vec<Block>>, parent: Option<u64>, depth: usize) -> Result<Vec<Block>> {
            let Some(mut blocks) = children.remove(&parent) else { return Ok(vec![]) };
            ensure!(depth <= 128, "备份的内容块嵌套过深");
            for block in &mut blocks { block.children = project(children, Some(block.id.0), depth + 1)?; }
            Ok(blocks)
        }
        let mut doc = docxml::parse(&self.header)?;
        doc.blocks = project(&mut children, None, 0)?;
        ensure!(children.is_empty() && !doc.blocks.is_empty(), "备份的内容块结构有误");
        Ok(doc)
    }
}

#[derive(Deserialize)]
struct LocalEntry {
    id: String,
    meta: Meta,
    trash: Option<Trashed>,
    document: Option<StoredDocument>,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
enum Source {
    Cloud { snapshots: BTreeMap<String, String>, updates: Vec<Edit>, entries: Vec<LocalEntry> },
    Local { entries: Vec<LocalEntry>, #[serde(default)] settings: Settings },
}

#[derive(Deserialize)]
struct Version {
    id: String,
    name: String,
    label: Option<String>,
    text: String,
}

#[derive(Deserialize)]
struct Preview {
    source: Source,
    assets: BTreeMap<String, String>,
    versions: Vec<Version>,
}

fn prepare(input: Preview, restore_local: bool) -> Result<State> {
    let mut state = State { assets: input.assets, ..State::default() };
    let (mut journal, entries) = match input.source {
        Source::Cloud { snapshots, updates, entries } => {
            ensure!(!restore_local, "iCloud 备份暂只能预览");
            state.snapshots = snapshots;
            let mut journal = Journal::new(state)?;
            ensure!(updates.iter().all(|edit| edit.note != ASSETS), "备份中有无效的文档改动");
            journal.import(&updates, &[], None)?;
            (journal, entries)
        }
        Source::Local { entries, settings } => {
            state.settings = settings;
            (Journal::new(state)?, entries)
        }
    };
    let cat = content::configured();
    cat.set_peer_id(journal.state.peer.parse()?)?;
    let mut seen = BTreeSet::new();
    for LocalEntry { id, meta, trash, document } in entries {
        ensure!(uuid::Uuid::parse_str(&id).is_ok() && id != CATALOGUE && id != ASSETS && seen.insert(id.clone()),
            "备份的文档标识有误");
        let (meta, life) = trash.map_or((meta, Life::Live), |trash| {
            (trash.meta, Life::Trash { deleted: trash.deleted, root: trash.root })
        });
        if restore_local { ensure!(meta.share_root.is_none(), "该备份仍引用 iCloud 共享原文"); }
        if let Some(document) = document {
            let saved = document.decode()?;
            if restore_local { verify_backup_assets(&journal.state, &saved)?; }
            let matches = !journal.state.pending.contains_key(&id) && journal.docs.get(&id)
                .and_then(|doc| content::render(doc).ok()).is_some_and(|doc| doc == saved);
            // SQLite is the latest saved document even when the cloud journal
            // has not yet observed a newly created or locally edited document.
            if !matches {
                journal.docs.insert(id.clone(), content::open(&content::seed(&saved)?)?);
                journal.checkpoint(&id)?;
            }
        } else {
            ensure!(meta.folder.is_some(), "备份缺少文档正文");
        }
        let mut fields = Journal::catalogue_fields(&meta)?;
        fields.insert("life".into(), serde_json::to_value(life)?);
        cat.get_map("entries").insert(&id, true)?;
        let map = cat.get_map(format!("entry-{id}"));
        for (key, value) in fields { map.insert(&key, serde_json::to_string(&value)?)?; }
        journal.state.modified.insert(id.clone(), meta.modified);
        if meta.opened != 0 { journal.state.opened.insert(id, meta.opened); }
    }
    journal.docs.retain(|id, _| seen.contains(id));
    journal.state.snapshots.retain(|id, _| seen.contains(id));
    journal.state.pending.clear();
    journal.state.received.clear();
    cat.commit();
    journal.docs.insert(CATALOGUE.to_owned(), cat);
    journal.checkpoint(CATALOGUE)?;
    for Version { id, name, label, text } in input.versions {
        if !journal.docs.contains_key(&id) {
            ensure!(!restore_local, "备份含有无法定位的历史版本");
            continue;
        }
        let document = if name.ends_with(".xml") { docxml::parse(&text)? }
            else {
                ensure!(name.ends_with(".md"), "不支持此历史版本格式");
                let title = content::render(&journal.docs[&id])?.title.text;
                crate::markdown::parse_file(&text, &title, None)
            };
        if restore_local { verify_backup_assets(&journal.state, &document)?; }
        journal.state.history.add_backup_version(id, name, label, &document)?;
    }
    Ok(journal.state)
}

fn verify_backup_assets(state: &State, doc: &Document) -> Result<()> {
    for path in content::local_assets(doc).into_iter().filter(|path| path.starts_with("assets/")) {
        ensure!(state.assets.contains_key(&path), "备份缺少附件：{path}");
    }
    Ok(())
}

fn prepared_backup(raw: &str, restore_local: bool) -> Result<String, JsValue> {
    let to_json = || -> Result<String> {
        Ok(serde_json::to_string(&prepare(serde_json::from_str(raw)?, restore_local)?)?)
    };
    to_json().map_err(|error| JsValue::from_str(&error.to_string()))
}

#[wasm_bindgen]
pub fn prepare_mac_backup_preview(raw: &str) -> Result<String, JsValue> {
    prepared_backup(raw, false)
}

#[wasm_bindgen]
pub fn prepare_mac_backup_restore(raw: &str) -> Result<String, JsValue> {
    prepared_backup(raw, true)
}

#[derive(Serialize)]
struct BackupBody {
    header: String,
    title: String,
    icon: Option<String>,
    reminders: String,
    links: String,
    blocks: Vec<BackupBlock>,
    search: Vec<String>,
}

#[derive(Serialize)]
struct BackupBlock { id: String, parent: Option<String>, position: usize, payload: String }

impl BackupBody {
    fn encode(doc: &Document) -> Result<Self> {
        fn append(rows: &mut Vec<BackupBlock>, seen: &mut BTreeSet<u64>, blocks: &[Block], parent: Option<u64>) -> Result<()> {
            for (position, block) in blocks.iter().enumerate() {
                ensure!(block.id.0 != 0 && seen.insert(block.id.0), "文档包含无效或重复的内容块标识");
                rows.push(BackupBlock { id: (block.id.0 as i64).to_string(), parent: parent.map(|p| (p as i64).to_string()),
                    position, payload: serde_json::to_string(&Payload::encode(block))? });
                append(rows, seen, &block.children, Some(block.id.0))?;
            }
            Ok(())
        }
        let mut blocks = Vec::new();
        append(&mut blocks, &mut BTreeSet::new(), &doc.blocks, None)?;
        ensure!(!blocks.is_empty(), "文档正文没有内容块");
        Ok(Self { header: docxml::serialize_header(doc), title: doc.title.text.clone(), icon: doc.icon.clone(),
            reminders: serde_json::to_string(&doc.reminders())?, links: serde_json::to_string(&doc.doc_links())?,
            blocks, search: sqlite_format::search_fragments(doc) })
    }
}

#[derive(Serialize)]
struct BackupEntry { id: String, meta: String, trashed: bool, body: Option<BackupBody> }

#[derive(Serialize)]
struct LocalBackup<'a> {
    schema: [&'static str; 2],
    version: u32,
    entries: Vec<BackupEntry>,
    assets: BTreeMap<&'a String, &'a String>,
    history: BTreeMap<String, String>,
    settings: String,
    preferences: String,
}

struct BackupRow<'a> {
    id: String,
    meta: Meta,
    life: Life,
    source: &'a Journal,
}

#[derive(Deserialize)]
struct OwnedRoom {
    owner: String,
    root: String,
    folder: bool,
    owned: bool,
    edits: Vec<Edit>,
}

impl Journal {
    fn backup_rows(&self) -> Result<Vec<BackupRow<'_>>> {
        ensure!(self.state.pending.is_empty() && self.state.conflicts.is_empty() && self.state.held.is_empty()
            && self.state.shared_pending_edits.is_empty() && self.state.shared_moves.is_empty(),
            "当前文档库有尚待处理的改动，无法创建完整备份");
        let mut rows = vec![];
        for key in self.docs[CATALOGUE].get_map("entries").keys() {
            let id = key.to_string();
            if [CATALOGUE, ASSETS].contains(&id.as_str()) { continue; }
            let life = self.life(&id).context("文档目录状态不完整")?;
            if life == Life::Purged { continue; }
            ensure!(uuid::Uuid::parse_str(&id).is_ok_and(|uuid| uuid.to_string() == id), "文档标识无效");
            rows.push(BackupRow { meta: self.meta(&id)?, id, life, source: self });
        }
        Ok(rows)
    }

    pub(crate) fn export_local_backup(&self) -> Result<String> {
        let rows = self.backup_rows()?;
        ensure!(rows.iter().all(|row| row.meta.share_root.is_none()), "当前库包含 iCloud 共享原文，无法创建本地备份");
        self.encode_backup(rows, &self.state.assets)
    }

    fn encode_backup(&self, rows: Vec<BackupRow<'_>>, assets: &BTreeMap<String, String>) -> Result<String> {
        let verify_assets = |doc: &Document| -> Result<()> {
            for path in content::local_assets(doc).into_iter().filter(|path| path.starts_with("assets/")) {
                ensure!(assets.contains_key(&path), "备份缺少附件：{path}");
            }
            Ok(())
        };
        let mut members = BTreeMap::new();
        let mut entries = Vec::new();
        let mut ids = BTreeSet::new();
        for BackupRow { id, meta, life, source } in rows {
            ensure!(ids.insert(id.clone()), "备份含有重复的文档标识");
            let body = if meta.folder.is_some() { None } else {
                let doc = source.load_body(&id)?;
                verify_assets(&doc)?;
                Some(BackupBody::encode(&doc)?)
            };
            let (meta, trashed) = match life {
                Life::Live => (serde_json::to_string(&meta)?, false),
                Life::Trash { deleted, root } => (serde_json::to_string(&Trashed { meta, deleted, root })?, true),
                Life::Purged => unreachable!(),
            };
            let history = if trashed { "history-trash" } else { "history" };
            for version in source.state.history.versions(&id) {
                let doc = source.state.history.document(&id, &version.name)?;
                verify_assets(&doc)?;
                let name = version.name.strip_suffix(".md").map(|base| format!("{base}.xml")).unwrap_or(version.name);
                let path = format!(".quiet/{history}/{id}/{name}");
                ensure!(members.insert(path.clone(), docxml::serialize(&doc)).is_none(), "备份包含重复的历史版本");
                if let Some(label) = version.label { members.insert(format!("{path}.name"), label); }
            }
            entries.push(BackupEntry { id, meta, trashed, body });
        }
        Ok(serde_json::to_string(&LocalBackup {
            schema: [sqlite_format::LIBRARY, sqlite_format::SEARCH], version: sqlite_format::VERSION,
            // Keep completed files only. The journal also retains chunks for sync retries.
            entries, assets: assets.iter().filter(|(path, _)| path.starts_with("assets/")).collect(), history: members,
            settings: serde_json::to_string(&self.state.settings)?,
            preferences: serde_json::to_string(&crate::settings::prefs())?,
        })?)
    }

    fn export_cloud_copy(&self, rooms: &BTreeMap<String, (bool, Journal)>) -> Result<String> {
        let mut assets: BTreeMap<_, _> = self.state.assets.iter().filter(|(path, _)| path.starts_with("assets/"))
            .map(|(path, data)| (path.clone(), data.clone())).collect();
        let mut rows = vec![];
        let mut originals = BTreeMap::new();
        for mut row in self.backup_rows()? {
            let Some(root) = row.meta.share_root.take() else { rows.push(row); continue; };
            ensure!(rooms.contains_key(&root), "共享原文尚未完整载入");
            if row.id == root { originals.insert(root, row); }
        }
        for (root, (folder, source)) in rooms {
            let mut original = originals.remove(root).context("缺少共享原文的个人文档条目")?;
            original.source = source;
            if *folder {
                let children = source.backup_rows()?;
                let parents: BTreeMap<_, _> = children.iter().map(|row| (row.id.clone(), row.meta.parent.clone())).collect();
                let belongs = |id: &str| {
                    let mut id = id;
                    for _ in 0..=128 {
                        if id == root { return true; }
                        let Some(Some(parent)) = parents.get(id) else { return false; };
                        id = parent;
                    }
                    false
                };
                for mut row in children {
                    ensure!(belongs(&row.id), "共享文件夹含有无法定位的文档");
                    row.meta.share_root = None;
                    if row.id == *root {
                        ensure!(row.meta.folder.is_some() && row.life == Life::Live, "共享文件夹已变更");
                        original.meta.folder = row.meta.folder;
                    } else {
                        rows.push(row);
                    }
                }
                ensure!(parents.contains_key(root), "共享文件夹目录不完整");
            }
            for (path, data) in source.state.assets.iter().filter(|(path, _)| path.starts_with("assets/")) {
                let target = assets.entry(path.clone()).or_insert_with(|| data.clone());
                ensure!(target == data, "备份中有冲突的附件路径");
            }
            rows.push(original);
        }
        self.encode_backup(rows, &assets)
    }
}

/// Build a portable copy without changing the loaded workspace or its CloudKit records.
#[wasm_bindgen]
pub fn export_cloud_library_copy(state: &str, edits: &str, rooms: &str, owner: &str) -> Result<String, JsValue> {
    let copy = || -> Result<String> {
        let mut private = Journal::new(serde_json::from_str(state)?)?;
        ensure!(private.state.outbox.is_empty(), "请先完成 iCloud 同步");
        private.import(&serde_json::from_str::<Vec<Edit>>(edits)?, &[], None)?;
        let expected = private.owned_share_roots();
        let mut projected = BTreeMap::new();
        for room in serde_json::from_str::<Vec<OwnedRoom>>(rooms)? {
            ensure!(room.owned && room.owner == owner && expected.get(&room.root) == Some(&room.folder), "导出包含其它账户的共享");
            let mut journal = Journal::new(State::default())?;
            journal.import(&room.edits, &[], None)?;
            ensure!(projected.insert(room.root, (room.folder, journal)).is_none(), "导出包含重复的共享");
        }
        ensure!(expected.len() == projected.len(), "共享原文尚未完整载入");
        private.export_cloud_copy(&projected)
    };
    copy().map_err(|error| JsValue::from_str(&error.to_string()))
}
