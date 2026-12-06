//! SQLite storage for the CloudKit test library. Bodies retain the DocxXML
//! codec, and the search fields are persisted alongside the body in each row.

use super::*;
use super::legacy::{legacy_trash_body, rewrite_import_references};
use crate::model::{Block, BlockId};
use super::blocks::{Payload, assign_seed_ids};
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use std::{cell::OnceCell, path::Path, time::Duration};

pub const SQLITE_FILE: &str = "library.sqlite3";
use super::sqlite_format::{self, VERSION as SCHEMA_VERSION};

pub(super) struct Library {
    path: PathBuf,
    reader: OnceCell<Connection>,
    _session: Option<super::SessionLease>,
}

impl Clone for Library {
    fn clone(&self) -> Self { Self::new(self.path.clone()) }
}

impl Library {
    fn new(path: PathBuf) -> Self {
        let session = path.parent().and_then(|root| super::SESSION.lease(root));
        Self { path, reader: OnceCell::new(), _session: session }
    }

    pub(super) fn connect(&self) -> Result<Connection> {
        let db = Connection::open(&self.path)?;
        db.busy_timeout(Duration::from_secs(5))?;
        db.pragma_update(None, "synchronous", "FULL")?;
        Ok(db)
    }

    pub(super) fn read(&self) -> Result<&Connection> {
        if let Some(db) = self.reader.get() { return Ok(db); }
        let db = self.connect()?;
        Ok(self.reader.get_or_init(|| db))
    }
}

fn schema(db: &mut Connection) -> Result<()> {
    let version: u32 = db.pragma_query_value(None, "user_version", |row| row.get(0))?;
    anyhow::ensure!(matches!(version, 0 | 2..=SCHEMA_VERSION), "这个 SQLite 文档库由更新版本的 Quiet 创建");
    Store::ensure_sqlite_wal(db)?;
    if version == SCHEMA_VERSION { return Ok(()); }
    let tx = db.transaction()?;
    if version == 0 { tx.execute_batch(sqlite_format::LIBRARY)?; }
    tx.execute_batch(sqlite_format::SEARCH)?;
    tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    tx.commit()?;
    Ok(())
}

fn read_map<T: serde::de::DeserializeOwned>(db: &Connection, table: &str) -> Result<HashMap<String, T>> {
    let mut statement = db.prepare(&format!("SELECT id, meta FROM {table}"))?;
    let mut rows = statement.query([])?;
    let mut out = HashMap::new();
    while let Some(row) = rows.next()? {
        out.insert(row.get(0)?, serde_json::from_str::<T>(&row.get::<_, String>(1)?)?);
    }
    Ok(out)
}

fn write_map<T: Serialize>(db: &Connection, table: &str, map: &HashMap<String, T>) -> Result<()> {
    let mut existing = db.prepare(&format!("SELECT id FROM {table}"))?;
    let ids = existing.query_map([], |row| row.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
    let mut delete = db.prepare(&format!("DELETE FROM {table} WHERE id = ?1"))?;
    for id in ids.into_iter().filter(|id| !map.contains_key(id)) { delete.execute([id])?; }
    let mut write = db.prepare(&format!("INSERT INTO {table} VALUES (?1, ?2)
        ON CONFLICT (id) DO UPDATE SET meta = excluded.meta WHERE meta <> excluded.meta"))?;
    for (id, meta) in map { write.execute(params![id, serde_json::to_string(meta)?])?; }
    Ok(())
}

fn document(db: &Connection, id: &str, trashed: bool) -> Result<(Document, i64)> {
    let (header, revision): (String, i64) = db.query_row("SELECT header, revision FROM library_documents WHERE id = ?1 AND trashed = ?2",
        params![id, trashed], |row| Ok((row.get(0)?, row.get(1)?)))?;
    let mut query = db.prepare("SELECT block, parent, payload FROM library_blocks WHERE document = ?1 ORDER BY parent, position")?;
    let mut rows = query.query([id])?;
    let mut children: HashMap<Option<i64>, Vec<Block>> = HashMap::new();
    while let Some(row) = rows.next()? {
        let payload: Payload = serde_json::from_str(&row.get::<_, String>(2)?)?;
        children.entry(row.get(1)?).or_default().push(payload.decode(BlockId(row.get::<_, i64>(0)? as u64))?);
    }
    fn attach(children: &mut HashMap<Option<i64>, Vec<Block>>, parent: Option<i64>) -> Vec<Block> {
        let mut blocks = children.remove(&parent).unwrap_or_default();
        for b in &mut blocks { b.children = attach(children, Some(b.id.0 as i64)); }
        blocks
    }
    let mut doc = docxml::parse(&header)?;
    doc.blocks = attach(&mut children, None);
    anyhow::ensure!(children.is_empty() && !doc.blocks.is_empty(), "Invalid stored block tree");
    Ok((doc, revision))
}

fn write_document(db: &Connection, id: &str, trashed: bool, doc: &Document, front: &str) -> Result<i64> {
    let header = docxml::sqlite_header(doc);
    let previous: Option<(String, String, i64)> = db.query_row(
        "SELECT header, front, revision FROM library_documents WHERE id = ?1 AND trashed = ?2",
        params![id, trashed], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional()?;
    let existing = db.prepare("SELECT block FROM library_blocks WHERE document = ?1")?
        .query_map([id], |r| r.get::<_, i64>(0))?.collect::<rusqlite::Result<std::collections::HashSet<_>>>()?;
    let mut seen = std::collections::HashSet::new();
    let mut upsert = db.prepare("INSERT INTO library_blocks VALUES (?1, ?2, ?3, ?4, ?5)
        ON CONFLICT (document, block) DO UPDATE SET parent = excluded.parent, position = excluded.position, payload = excluded.payload
        WHERE library_blocks.parent IS NOT excluded.parent OR library_blocks.position <> excluded.position
            OR library_blocks.payload <> excluded.payload")?;
    fn write_blocks(stmt: &mut rusqlite::Statement<'_>, id: &str, blocks: &[Block], parent: Option<i64>,
        seen: &mut std::collections::HashSet<i64>) -> Result<bool> {
        let mut changed = false;
        for (pos, block) in blocks.iter().enumerate() {
            anyhow::ensure!(block.id.0 != 0 && seen.insert(block.id.0 as i64), "Duplicate block identifier");
            changed |= stmt.execute(params![id, block.id.0 as i64, parent, pos as i64, serde_json::to_string(&Payload::encode(block))?])? != 0;
            changed |= write_blocks(stmt, id, &block.children, Some(block.id.0 as i64), seen)?;
        }
        Ok(changed)
    }
    let mut changed = write_blocks(&mut upsert, id, &doc.blocks, None, &mut seen)?;
    for block in existing.difference(&seen) {
        db.execute("DELETE FROM library_blocks WHERE document = ?1 AND block = ?2", params![id, block])?;
        changed = true;
    }
    if let Some((old_header, old_front, version)) = &previous
        && !changed && old_header == &header && old_front == front { return Ok(*version); }
    let revision = previous.map_or(1, |(_, _, version)| version + 1);
    write_search_blocks(db, id, doc)?;
    db.execute("INSERT INTO library_documents VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
        ON CONFLICT (id) DO UPDATE SET header = excluded.header, front = excluded.front, title = excluded.title,
        icon = excluded.icon, plain = excluded.plain, reminders = excluded.reminders, links = excluded.links, revision = excluded.revision",
        params![id, trashed, header, front, doc.title.text, doc.icon, "",
            serde_json::to_string(&doc.reminders())?, serde_json::to_string(&doc.doc_links())?, revision])?;
    Ok(revision)
}

fn write_search_blocks(db: &Connection, id: &str, doc: &Document) -> Result<()> {
    let mut query = db.prepare("SELECT fragment FROM library_search_blocks WHERE document = ?1 ORDER BY position")?;
    let previous = query.query_map([id], |row| row.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
    let fragments = sqlite_format::search_fragments(doc);
    let mut upsert = db.prepare("INSERT INTO library_search_blocks VALUES (?1, ?2, ?3)
        ON CONFLICT (document, position) DO UPDATE SET fragment = excluded.fragment")?;
    for (position, part) in fragments.iter().enumerate().filter(|(i, part)| previous.get(*i) != Some(*part)) {
        upsert.execute(params![id, position as i64, part])?;
    }
    if previous.len() > fragments.len() {
        db.execute("DELETE FROM library_search_blocks WHERE document = ?1 AND position >= ?2",
            params![id, fragments.len() as i64])?;
    }
    Ok(())
}

fn write_meta(db: &Connection, id: &str, meta: &Meta) -> Result<()> {
    db.execute("INSERT OR REPLACE INTO library_entries VALUES (?1, ?2)", params![id, serde_json::to_string(meta)?])?;
    Ok(())
}

fn move_document(db: &Connection, id: &str, to_trash: bool) -> Result<()> {
    anyhow::ensure!(db.execute("UPDATE library_documents SET trashed = ?2 WHERE id = ?1 AND trashed <> ?2",
        params![id, to_trash])? == 1, "文档不存在：{id}");
    Ok(())
}

fn set_value(db: &Connection, key: &str, value: &[u8]) -> Result<()> {
    db.execute("INSERT OR REPLACE INTO library_values VALUES (?1, ?2)", params![key, value])?;
    Ok(())
}

fn get_value(db: &Connection, key: &str) -> Result<Option<Vec<u8>>> {
    Ok(db.query_row("SELECT value FROM library_values WHERE key = ?1", [key], |row| row.get(0)).optional()?)
}

fn clipper_settings(db: &Connection) -> Result<ClipperSettings> {
    get_value(db, "settings")?.map(|bytes| serde_json::from_slice(&bytes).map_err(Into::into))
        .unwrap_or_else(|| Ok(ClipperSettings::default()))
}

fn personal_clipper_path(index: &HashMap<String, Meta>, id: &str, localized_inbox: Option<&str>) -> Option<String> {
    let mut names = Vec::new();
    let mut visited = HashSet::new();
    let mut current = Some(id);
    while let Some(id) = current {
        let meta = index.get(id)?;
        if meta.share_root.is_some() || !visited.insert(id) { return None; }
        let name = meta.folder.as_deref()?;
        names.push(localized_inbox.filter(|_| meta.has_system_clipper_title(id)).unwrap_or(name));
        current = meta.parent.as_deref();
    }
    names.reverse();
    Some(names.join(" / "))
}

fn migrate_clipper_title(meta: &mut Meta, id: &str) {
    if meta.clipper_inbox_title.is_some() || meta.share_root.is_some() { return; }
    let Some(name) = &meta.folder else { return };
    meta.clipper_inbox_title = Some(match name.as_str() {
        "剪存收件箱" | "Clip Inbox" => ClipperInboxTitle::System { id: id.into(), name: name.clone() },
        _ => ClipperInboxTitle::Custom,
    });
}

fn front_matter(db: &Connection, id: &str, trashed: bool) -> Result<String> {
    Ok(db.query_row("SELECT front FROM library_documents WHERE id = ?1 AND trashed = ?2",
        params![id, trashed], |row| row.get(0)).optional()?.unwrap_or_default())
}

// Older Quiet versions wrote absolute asset paths. A staged copy carries
// the bytes under assets/, so rewrite the reference before creating a seed.
fn portable_legacy_assets(doc: &mut Document, root: &Path, prefix: Option<&Path>) -> Result<()> {
    rewrite_import_references(doc, &mut |src| {
        if let Some(path) = portable_asset_path(root, src)? {
            let suffix = path.strip_prefix("assets").or_else(|_| path.strip_prefix(ASSETS))?;
            *src = prefix.map_or(path.clone(), |prefix| prefix.join(suffix))
                .to_string_lossy().into_owned();
        }
        Ok(())
    }, &HashMap::new())
}

fn portable_asset_path(root: &Path, src: &str) -> Result<Option<PathBuf>> {
    let path = Path::new(src.strip_prefix("file://").unwrap_or(src));
    if !path.is_absolute() && !path.starts_with("assets") && !path.starts_with(ASSETS) { return Ok(None); }
    let relative = if path.is_absolute() {
        path.ancestors().find(|candidate| candidate.file_name().is_some_and(|p| p == "assets" || p == ASSETS))
            .and_then(|base| path.strip_prefix(base).ok()).map(|suffix| if root.join(ASSETS).is_dir() { Path::new(ASSETS).join(suffix) } else { Path::new("assets").join(suffix) })
    } else if path.starts_with(ASSETS) && !root.join(ASSETS).is_dir() { Some(Path::new("assets").join(path.strip_prefix(ASSETS)?)) }
    else { Some(path.to_path_buf()) };
    let path = relative
        .filter(|relative| relative.components().all(|part| matches!(part, std::path::Component::Normal(_))))
        .filter(|relative| export_path_in(root, &relative.to_string_lossy()).is_some())
        .with_context(|| format!("文档库缺少附件：{src}"))?;
    Ok(Some(path))
}

fn stage_copy_assets(doc: &mut Document, source: &Path, stage: &Path, prefix: &Path,
    ids: &HashMap<String, String>) -> Result<()> {
    rewrite_import_references(doc, &mut |src| {
        if let Some(path) = portable_asset_path(source, src)? {
            let suffix = path.strip_prefix("assets").or_else(|_| path.strip_prefix(ASSETS))?;
            let staged = stage.join(suffix);
            if !staged.is_file() {
                let input = export_path_in(source, &path.to_string_lossy()).context("无法读取本机附件")?;
                std::fs::create_dir_all(staged.parent().context("附件目录无效")?)?;
                copy_legacy_item(&input, &staged)?;
            }
            *src = prefix.join(suffix).to_string_lossy().into_owned();
        }
        Ok(())
    }, ids)
}

fn copy_legacy_item(source: &Path, destination: &Path) -> Result<()> {
    use std::fs;
    let metadata = fs::symlink_metadata(source)?;
    if metadata.is_dir() {
        fs::create_dir(destination)?;
        for entry in fs::read_dir(source)? {
            let entry = entry?;
            copy_legacy_item(&entry.path(), &destination.join(entry.file_name()))?;
        }
    } else {
        anyhow::ensure!(metadata.is_file(), "Quiet.md 文档库含有无法导入的文件：{}", source.display());
        let size = fs::copy(source, destination)?;
        let after = fs::metadata(source)?;
        anyhow::ensure!(size == metadata.len() && after.len() == metadata.len() && after.modified()? == metadata.modified()?,
            "Quiet.md 文档库在复制时发生变化，请退出 Quiet.md 后重试");
    }
    Ok(())
}

impl Store {
    pub fn initialize_local_sqlite(root: &Path) -> Result<()> {
        Self::initialize_empty_sqlite(root, b"local-only\n")
    }

    /// An isolated library starts empty and receives only its shared note.
    pub fn initialize_shared_sqlite(root: &Path, account: &str) -> Result<()> {
        Self::initialize_empty_sqlite(root, format!("{account}\nshared\n").as_bytes())
    }

    fn initialize_empty_sqlite(root: &Path, marker: &[u8]) -> Result<()> {
        let _lock = lock_root(root)?;
        let mut db = Library::new(root.join(SQLITE_FILE)).connect()?;
        schema(&mut db)?;
        if let Some(existing) = get_value(&db, "restored")? {
            anyhow::ensure!(existing == marker, "文档库与当前存储模式不匹配");
        } else {
            set_value(&db, "restored", marker)?;
        }
        std::fs::create_dir_all(root.join("assets"))?;
        write_atomic(&root.join(".cloud-restore-ready"), marker)
    }

    pub fn show_shared_note(db: &Connection, id: &str, front: &str, registered: u64, kind: DocKind) -> Result<bool> {
        let database = kind == DocKind::Doc && Self::has_database_marker(db, id)?;
        if let Some(raw) = db.query_row("SELECT meta FROM library_entries WHERE id = ?1", [id], |row| row.get::<_, String>(0)).optional()? {
            let mut meta: Meta = serde_json::from_str(&raw)?;
            if meta.folder.is_some() || meta.kind != DocKind::Doc || (kind == DocKind::Doc && (!database || meta.database)) { return Ok(false); }
            meta.kind = kind;
            meta.database = database;
            write_meta(db, id, &meta)?;
            return Ok(true);
        }
        if !db.query_row("SELECT EXISTS(SELECT 1 FROM library_documents WHERE id = ?1 AND trashed = 0)", [id], |row| row.get::<_, bool>(0))? {
            return Ok(false);
        }
        write_meta(db, id, &Meta { created: registered, modified: registered, markdown: !front.is_empty(), kind, database, ..Default::default() })?;
        Ok(true)
    }

    /// The catalogue flag can be absent after an edit by an older client.
    pub fn has_database_marker(db: &Connection, id: &str) -> Result<bool> {
        Ok(db.query_row("SELECT EXISTS(SELECT 1 FROM library_blocks WHERE document=?1 AND parent IS NULL
            AND position=0 AND json_extract(payload,'$.xml') GLOB '<fei-database-*')", [id], |r| r.get(0))?)
    }

    /// Read a body for the sync journal, including bodies in the trash.
    pub fn read_sync_body(db: &Connection, id: &str, trashed: bool) -> Result<(Document, i64, String)> {
        let (doc, revision) = document(db, id, trashed)?;
        Ok((doc, revision, front_matter(db, id, trashed)?))
    }

    /// Called inside the journal transaction so CRDT state and the index can
    /// never get ahead of the body. A purge retains history in the journal.
    pub fn write_sync_body(db: &Connection, id: &str, trashed: bool, doc: &Document, front: &str) -> Result<i64> {
        db.execute("UPDATE library_documents SET trashed = ?2 WHERE id = ?1 AND trashed <> ?2", params![id, trashed])?;
        write_document(db, id, trashed, doc, front)
    }

    pub fn remove_sync_body(db: &Connection, id: &str) -> Result<()> {
        db.execute("DELETE FROM library_blocks WHERE document = ?1", [id])?;
        db.execute("DELETE FROM library_search_blocks WHERE document = ?1", [id])?;
        db.execute("DELETE FROM library_documents WHERE id = ?1", [id])?;
        Ok(())
    }
}

impl Store {
    /// Stage and rebase a shared recovery's attachments before publishing its body.
    pub fn stage_recovery_assets(doc: &mut Document, source: &Path, stage: &Path, prefix: &Path,
        original: &str, copy: &str) -> Result<()> {
        stage_copy_assets(doc, source, stage, prefix, &HashMap::from([(original.to_owned(), copy.to_owned())]))
    }

    pub fn set_sqlite_session_root(root: PathBuf) -> Result<()> {
        super::SESSION.select(root, true)
    }

    pub fn open_sqlite_at(root: PathBuf) -> Result<Self> {
        let sqlite = Library::new(root.join(SQLITE_FILE));
        let mut db = sqlite.connect()?;
        let version: u32 = db.pragma_query_value(None, "user_version", |row| row.get(0))?;
        anyhow::ensure!(matches!(version, 2..=SCHEMA_VERSION), "SQLite 文档库版本不受支持");
        anyhow::ensure!(get_value(&db, "restored")?.is_some(), "SQLite 文档库尚未初始化");
        if version != SCHEMA_VERSION { schema(&mut db)?; }
        else { Self::ensure_sqlite_wal(&db)?; }
        let index = read_map(&db, "library_entries")?;
        let trash = read_map(&db, "library_trash")?;
        let key = library_key(&root);
        let mut store = Self { sqlite: Some(sqlite), checked: Default::default(), writes: Default::default(), name_later: Default::default(), here: Default::default(), clean_due: None, flat: true, migrated: None, batch: Default::default(), file_changes: vec![], top_dir: root, index, foreign: Default::default(), trash, warnings: vec![],
            loaded: Default::default(), written: Default::default(), copied: Default::default(), comment_seen: Default::default(), parsed: HashMap::new(), view: Default::default(),
            inodes: Default::default(), inodes_due: Default::default(), tables_kept: Default::default(), outside: Default::default(), v4_stars: Default::default(),
            v5: false, me: Default::default(), clock: Default::default(), seen: Default::default(), merged: Default::default(), key, place_by_hand: true, v6: false, seen_trash: Default::default(), purging: Default::default(), synced: Default::default() };
        store.restore_recoveries();
        Ok(store)
    }

    /// VACUUM INTO produces a portable rollback-journal database. An active
    /// library must use WAL even when its schema is already current.
    pub fn ensure_sqlite_wal(db: &Connection) -> Result<()> {
        let mode: String = db.pragma_query_value(None, "journal_mode", |row| row.get(0))?;
        if mode == "wal" { return Ok(()); }
        let mode: String = db.query_row("PRAGMA journal_mode=WAL", [], |row| row.get(0))?;
        anyhow::ensure!(mode == "wal", "SQLite 文档库无法启用 WAL 日志");
        Ok(())
    }

    /// Read an old library via a staged copy and add it in one transaction.
    /// Imported attachment names are scoped to this import.
    pub fn import_legacy_copy(root: &Path, source: &Path) -> Result<usize> {
        let source = source.canonicalize()?;
        let root = root.canonicalize()?;
        anyhow::ensure!(!root.starts_with(&source) && !source.starts_with(&root), "请选择单独存放的 Quiet.md 文档库");
        Self::check_file_root(&source)?;
        let named_files = source.join(INTERNAL).join("format.json").is_file();
        anyhow::ensure!(named_files || (source.join("format.json").is_file() && source.join("index.json").is_file()),
            "所选文件夹不是 Quiet.md 文档库");
        let batch = uuid::Uuid::new_v4().to_string();
        let stage = root.join(format!(".legacy-import-{batch}"));
        std::fs::create_dir(&stage)?;
        let prefix = Path::new("assets").join(format!("legacy-{batch}"));
        let assets = root.join(&prefix);
        let result = (|| {
            if named_files {
                for e in std::fs::read_dir(&source)? {
                    let e = e?;
                    let name = e.file_name();
                    if name == ".lock" { continue; }
                    copy_legacy_item(&e.path(), &stage.join(name))?;
                }
            } else {
                for name in ["format.json", "index.json", "index.json.bak", "docs", "trash", "assets"] {
                    let path = source.join(name);
                    if std::fs::symlink_metadata(&path).is_ok() { copy_legacy_item(&path, &stage.join(name))?; }
                }
                let _: FormatMarker = serde_json::from_slice(&std::fs::read(stage.join("format.json"))?)?;
            }
            let mut snapshot = Self::open_at_as(stage.clone(), &library_key(&stage))?;
            snapshot.index.retain(|_, meta| !meta.local());
            snapshot.save_index()?;
            let entries = snapshot.list();
            anyhow::ensure!(snapshot.warnings.is_empty(), "无法完整读取 Quiet.md 文档库：{}", snapshot.warnings.join("；"));
            let entries: Vec<_> = entries.into_iter().filter(|entry| !entry.meta.local()).collect();
            anyhow::ensure!(snapshot.index.iter().filter(|(_, meta)| !meta.local()).count() == entries.len(),
                "Quiet.md 文档库索引中有找不到的文档");
            let _lock = lock_root(&root)?;
            let mut db = Library::new(root.join(SQLITE_FILE)).connect()?;
            anyhow::ensure!(get_value(&db, "restored")?.is_some(), "文档库尚未初始化");
            let tx = db.transaction()?;
            for id in entries.iter().map(|entry| &entry.id).chain(snapshot.trash.keys()) {
                anyhow::ensure!(uuid::Uuid::parse_str(id).is_ok(), "Quiet.md 文档库中的文档标识无效");
                let exists: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM library_entries WHERE id = ?1
                    UNION ALL SELECT 1 FROM library_trash WHERE id = ?1
                    UNION ALL SELECT 1 FROM library_documents WHERE id = ?1)", [id], |r| r.get(0))?;
                anyhow::ensure!(!exists, "当前文档库已有同一份文档。请检查是否已导入此 Quiet.md 文档库。");
            }
            for entry in &entries {
                if entry.meta.folder.is_none() {
                    let mut doc = snapshot.load(&entry.id)?;
                    portable_legacy_assets(&mut doc, &stage, Some(&prefix))?;
                    write_document(&tx, &entry.id, false, &doc, &snapshot.front_matter_of(&entry.id))?;
                }
                write_meta(&tx, &entry.id, &entry.meta)?;
            }
            for (id, trashed) in &snapshot.trash {
                if trashed.meta.folder.is_none() {
                    let (mut doc, front) = legacy_trash_body(&snapshot, id, &trashed.meta)?;
                    portable_legacy_assets(&mut doc, &stage, Some(&prefix))?;
                    write_document(&tx, id, true, &doc, &front)?;
                }
                tx.execute("INSERT INTO library_trash VALUES (?1, ?2)", params![id, serde_json::to_string(trashed)?])?;
            }
            let source_assets = Self::assets_in(&stage);
            if source_assets.is_dir() { std::fs::rename(source_assets, &assets)?; }
            if let Err(error) = tx.commit() {
                let _ = std::fs::remove_dir_all(&assets);
                return Err(error.into());
            }
            Ok(entries.len() + snapshot.trash.len())
        })();
        let _ = std::fs::remove_dir_all(&stage);
        result
    }

    /// Copy from the separate local library without rewriting existing cloud notes.
    /// The ID map is committed with the copies, so retries can safely skip them.
    pub fn copy_local_library(root: &Path, source: &Path) -> Result<usize> {
        use std::fs;
        let source = source.canonicalize()?;
        let root = root.canonicalize()?;
        anyhow::ensure!(!root.starts_with(&source) && !source.starts_with(&root), "请选择独立的本机文档库");
        let input = Library::new(source.join(SQLITE_FILE)).connect()?;
        let snapshot = input.unchecked_transaction()?;
        anyhow::ensure!(get_value(&snapshot, "restored")?.as_deref() == Some(b"local-only\n"), "来源不是本机文档库");
        let live: HashMap<String, Meta> = read_map(&snapshot, "library_entries")?;
        let trash: HashMap<String, Trashed> = read_map(&snapshot, "library_trash")?;

        let _lock = lock_root(&root)?;
        let mut output = Library::new(root.join(SQLITE_FILE)).connect()?;
        let tx = output.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        anyhow::ensure!(get_value(&tx, "restored")?.is_some_and(|marker| marker != b"local-only\n"),
            "目标 iCloud 文档库尚未准备好");
        let mut ids: HashMap<String, String> = get_value(&tx, "local-copy-ids")?
            .map(|value| serde_json::from_slice(&value)).transpose()?.unwrap_or_default();
        let fresh: Vec<_> = live.into_iter().map(|(id, meta)| (id, meta, None))
            .chain(trash.into_iter().map(|(id, Trashed { meta, deleted, root })| (id, meta, Some((deleted, root)))))
            .filter(|(id, meta, _)| !meta.local() && !ids.contains_key(id)).collect();
        if fresh.is_empty() { return Ok(0); }
        let count = fresh.len();
        for (id, _, _) in &fresh {
            anyhow::ensure!(ids.insert(id.clone(), uuid::Uuid::new_v4().to_string()).is_none(), "来源文档有重复标识");
        }

        let batch = format!("local-copy-{}", uuid::Uuid::new_v4());
        let prefix = Path::new("assets").join(&batch);
        let stage = root.join(format!(".{batch}"));
        let assets = root.join(&prefix);
        let result = (|| {
            for (source_id, mut meta, trash) in fresh {
                let id = &ids[&source_id];
                meta.parent = meta.parent.and_then(|parent| ids.get(&parent).cloned());
                if meta.folder.is_none() {
                    let (mut doc, _, front) = Self::read_sync_body(&snapshot, &source_id, trash.is_some())?;
                    stage_copy_assets(&mut doc, &source, &stage, &prefix, &ids)?;
                    write_document(&tx, id, trash.is_some(), &doc, &front)?;
                }
                if let Some((deleted, root)) = trash {
                    let value = Trashed { meta, deleted, root: root.and_then(|root| ids.get(&root).cloned()) };
                    tx.execute("INSERT INTO library_trash VALUES (?1, ?2)", params![id, serde_json::to_string(&value)?])?;
                } else {
                    tx.execute("INSERT INTO library_entries VALUES (?1, ?2)", params![id, serde_json::to_string(&meta)?])?;
                }
            }
            set_value(&tx, "local-copy-ids", &serde_json::to_vec(&ids)?)?;
            if stage.is_dir() { fs::rename(&stage, &assets)?; }
            if let Err(error) = tx.commit() {
                let _ = fs::remove_dir_all(&assets);
                return Err(error.into());
            }
            Ok(count)
        })();
        if stage.is_dir() { let _ = fs::remove_dir_all(&stage); }
        result
    }

    /// Retain a cached shared note in the personal Trash before ending access.
    /// The source remains untouched; repeated attempts at one revision reuse the copy.
    pub fn archive_note_to_trash(root: &Path, source: &Path, id: &str) -> Result<String> {
        use std::fs;
        let source = source.canonicalize()?; let root = root.canonicalize()?;
        anyhow::ensure!(root != source, "Recovery requires a different library");
        let input = Library::new(source.join(SQLITE_FILE)).connect()?;
        let snapshot = input.unchecked_transaction()?;
        let mut meta: Meta = serde_json::from_str(&snapshot.query_row("SELECT meta FROM library_entries WHERE id = ?1", [id], |row| row.get::<_, String>(0))?)?;
        let (mut doc, revision, front) = Self::read_sync_body(&snapshot, id, false)?;
        let _lock = lock_root(&root)?;
        let mut output = Library::new(root.join(SQLITE_FILE)).connect()?;
        let tx = output.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        anyhow::ensure!(get_value(&tx, "restored")?.is_some(), "Personal recovery library is not ready");
        let key = format!("shared-trash-{id}-{revision}");
        if let Some(existing) = get_value(&tx, &key)?.and_then(|value| String::from_utf8(value).ok())
            && tx.query_row("SELECT EXISTS(SELECT 1 FROM library_documents WHERE id = ?1)", [&existing], |row| row.get::<_, bool>(0))?
        { return Ok(existing); }
        let new = uuid::Uuid::new_v4().to_string();
        let batch = format!("shared-recovery-{new}"); let prefix = Path::new("assets").join(&batch);
        let stage = root.join(format!(".{batch}")); let assets = root.join(&prefix);
        meta.parent = None; meta.share_root = None; meta.top_order = None; meta.order = 0; meta.opened = 0; meta.pinned = false; meta.starred = 0;
        let result = (|| {
            stage_copy_assets(&mut doc, &source, &stage, &prefix, &HashMap::from([(id.to_owned(), new.clone())]))?;
            write_document(&tx, &new, true, &doc, &front)?;
            let trash = Trashed { meta, deleted: now(), root: None };
            tx.execute("INSERT INTO library_trash VALUES (?1, ?2)", params![new, serde_json::to_string(&trash)?])?;
            set_value(&tx, &key, new.as_bytes())?;
            if stage.is_dir() { fs::rename(&stage, &assets)?; }
            if let Err(error) = tx.commit() { let _ = fs::remove_dir_all(&assets); return Err(error.into()); }
            Ok(new)
        })();
        if stage.is_dir() { let _ = fs::remove_dir_all(&stage); }
        result
    }

    /// Read an existing cached document without opening or migrating its library.
    pub fn read_cached_note(root: &Path, id: &str) -> Result<Document> {
        let input = Library::new(root.join(SQLITE_FILE)).connect()?;
        Ok(Self::read_sync_body(&input, id, false)?.0)
    }

    /// Copy one shared note into the personal library with new document and asset identities.
    pub fn copy_note_to_personal(root: &Path, source: &Path, id: &str, title: &str) -> Result<String> {
        Self::copy_cached_note(root, source, id, Some(title))
    }

    /// Copy a cached note and its local attachments into the separate offline library.
    pub fn copy_note_to_local(root: &Path, source: &Path, id: &str) -> Result<String> {
        Self::copy_cached_note(root, source, id, None)
    }

    fn copy_cached_note(root: &Path, source: &Path, id: &str, title: Option<&str>) -> Result<String> {
        use std::fs;
        let source = source.canonicalize()?;
        let root = root.canonicalize()?;
        anyhow::ensure!(root != source && (title.is_some() || (!root.starts_with(&source) && !source.starts_with(&root))), "请选择独立的文档库");
        let input = Library::new(source.join(SQLITE_FILE)).connect()?;
        let snapshot = input.unchecked_transaction()?;
        let meta: String = snapshot.query_row("SELECT meta FROM library_entries WHERE id = ?1", [id], |r| r.get(0))?;
        let mut meta: Meta = serde_json::from_str(&meta)?;
        anyhow::ensure!(meta.folder.is_none() && !meta.local(), "只能复制已保存的文档");
        meta.parent = None;
        meta.top_order = None;
        meta.order = 0;
        meta.opened = 0;
        meta.pinned = false;
        meta.starred = 0;
        meta.reading = false;
        meta.created = now();
        meta.modified = meta.created;
        let (mut doc, _, front) = Self::read_sync_body(&snapshot, id, false)?;
        if let Some(title) = title { doc.title = crate::model::RichText::plain(title); }

        let _lock = lock_root(&root)?;
        let mut output = Library::new(root.join(SQLITE_FILE)).connect()?;
        let tx = output.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        anyhow::ensure!(if title.is_some() { get_value(&tx, "restored")?.is_some() } else { get_value(&tx, "restored")?.as_deref() == Some(b"local-only\n") }, "目标文档库尚未就绪");
        let new = uuid::Uuid::new_v4().to_string();
        let batch = format!("local-copy-{new}");
        let prefix = Path::new("assets").join(&batch);
        let stage = root.join(format!(".{batch}"));
        let assets = root.join(&prefix);
        let result = (|| {
            stage_copy_assets(&mut doc, &source, &stage, &prefix, &HashMap::from([(id.to_owned(), new.clone())]))?;
            write_document(&tx, &new, false, &doc, &front)?;
            write_meta(&tx, &new, &meta)?;
            if stage.is_dir() { fs::rename(&stage, &assets)?; }
            if let Err(error) = tx.commit() {
                let _ = fs::remove_dir_all(&assets);
                return Err(error.into());
            }
            Ok(new)
        })();
        if stage.is_dir() { let _ = fs::remove_dir_all(&stage); }
        result
    }

    /// Import the verified CloudKit snapshot once. Publishing is idempotent
    /// across a crash between moving assets, committing SQLite, and cleanup.
    pub fn initialize_sqlite(root: &Path) -> Result<()> {
        let _lock = lock_root(root)?;
        let mut db = Library::new(root.join(SQLITE_FILE)).connect()?;
        schema(&mut db)?;
        let source = root.join(".restore-source");
        if get_value(&db, "restored")?.is_none() {
            let marker = std::fs::read(source.join(".cloud-restore-ready"))?;
            let mut snapshot = Self::open_at(source.clone())?;
            let entries = snapshot.list();
            let assets = root.join("assets");
            let source_assets = Self::assets_in(&source);
            if source_assets.exists() {
                anyhow::ensure!(!assets.exists(), "恢复目标已有附件目录");
                std::fs::rename(source_assets, &assets)?;
            }
            std::fs::create_dir_all(assets)?;
            let tx = db.transaction()?;
            for entry in entries.into_iter().filter(|e| !e.meta.local()) {
                if entry.meta.folder.is_none() {
                    let mut doc = snapshot.load(&entry.id)?;
                    portable_legacy_assets(&mut doc, root, Some(Path::new("assets")))?;
                    assign_seed_ids(&mut doc);
                    write_document(&tx, &entry.id, false, &doc, &snapshot.front_matter_of(&entry.id))?;
                }
                write_meta(&tx, &entry.id, &entry.meta)?;
            }
            for (id, trashed) in &snapshot.trash {
                if trashed.meta.folder.is_none() {
                    let (mut doc, front) = legacy_trash_body(&snapshot, id, &trashed.meta)?;
                    portable_legacy_assets(&mut doc, root, Some(Path::new("assets")))?;
                    assign_seed_ids(&mut doc);
                    write_document(&tx, id, true, &doc, &front)?;
                }
            }
            write_map(&tx, "library_trash", &snapshot.trash)?;
            set_value(&tx, "restored", &marker)?;
            tx.commit()?;
        }
        let marker = get_value(&db, "restored")?.context("Missing restored account")?;
        if !root.join(".cloud-restore-ready").exists() {
            write_atomic(&root.join(".cloud-restore-ready"), &marker)?;
        }
        if source.exists() { std::fs::remove_dir_all(source)?; }
        Ok(())
    }

    pub fn sqlite_session() -> bool { super::SESSION.sqlite() }

    /// Keep the selected root stable while a service owns its library.
    pub fn session_lease(root: &Path) -> Option<super::SessionLease> { super::SESSION.lease(root) }

    pub fn session_quiescent(expected: &Path) -> Result<bool> { super::SESSION.quiescent(expected) }

    /// Called after closing the editor, stores and sync runtime. Validation
    /// failure or a retained owner leaves the selected library unchanged.
    pub fn switch_sqlite_session_root(expected: &Path, root: PathBuf) -> Result<()> {
        anyhow::ensure!(root.is_absolute(), "Select an absolute library path");
        drop(Self::open_sqlite_at(root.clone())?);
        super::SESSION.replace(expected, root)
    }

    pub(crate) fn shared_folder_root(&self) -> Result<Option<String>> {
        let descriptor = match std::fs::read(self.top_dir.join("shared-note.json")) {
            Ok(bytes) => serde_json::from_slice::<serde_json::Value>(&bytes)?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        let scope = &descriptor["scope"];
        Ok(scope["folder"].as_bool().unwrap_or(false).then(|| scope["note"].as_str().map(str::to_owned)).flatten())
    }

    pub(super) fn check_shared_writer(&self, structural_target: Option<&str>) -> Result<()> {
        if !self.top_dir.join("shared-note.json").is_file() { return Ok(()); }
        let library = self.sqlite.as_ref().context("Shared database unavailable")?;
        let db = library.read()?;
        let descriptor: serde_json::Value = serde_json::from_slice(&std::fs::read(self.top_dir.join("shared-note.json"))?)?;
        let scope = &descriptor["scope"];
        self.check_room_write_access(db, scope)?;
        if scope["folder"].as_bool() == Some(true) && structural_target.is_some() {
            anyhow::ensure!(structural_target != scope["note"].as_str(), "请从共享菜单管理顶层文件夹 / Manage the root from the sharing menu");
        }
        Ok(())
    }

    fn check_room_write_access(&self, db: &Connection, scope: &serde_json::Value) -> Result<()> {
        let access: Option<Vec<u8>> = db.query_row("SELECT value FROM state WHERE key='shared_access'", [], |r| r.get(0)).optional()?;
        let writable = match access {
            Some(raw) => matches!(serde_json::from_slice::<String>(&raw)?.as_str(), "owner" | "readWrite"),
            None => scope["owner"].is_null(),
        };
        anyhow::ensure!(writable && !self.top_dir.join("shared-note-ended").exists(), "共享访问为只读 / This share is read-only");
        Ok(())
    }

    pub fn sqlite_setting(key: &str) -> Result<Option<Vec<u8>>> {
        get_value(&Library::new(Self::root_dir().join(SQLITE_FILE)).connect()?, key)
    }

    pub fn write_sqlite_setting(key: &str, value: &[u8]) -> Result<()> {
        set_value(&Library::new(Self::root_dir().join(SQLITE_FILE)).connect()?, key, value)
    }

    pub fn write_sqlite_settings(settings: &[(&str, &[u8])]) -> Result<()> {
        let mut db = Library::new(Self::root_dir().join(SQLITE_FILE)).connect()?;
        let tx = db.transaction()?;
        for (key, value) in settings { set_value(&tx, key, value)?; }
        tx.commit()?;
        Ok(())
    }

    pub(super) fn refresh_sqlite(&mut self) -> Result<()> {
        let db = self.sqlite.as_ref().unwrap().read()?;
        self.index = read_map(db, "library_entries")?;
        self.trash = read_map(db, "library_trash")?;
        Ok(())
    }

    pub(super) fn save_sqlite_index(&self) -> Result<()> {
        let mut db = self.sqlite.as_ref().unwrap().connect()?;
        let tx = db.transaction()?;
        write_map(&tx, "library_entries", &self.index)?;
        tx.commit()?;
        Ok(())
    }

    pub(super) fn load_sqlite_doc(&self, id: &str, baseline: bool) -> Result<Document> {
        let db = self.sqlite.as_ref().unwrap().read()?;
        let tx = db.unchecked_transaction()?;
        let (doc, revision) = document(&tx, id, false)?;
        tx.commit()?;
        if baseline { self.loaded.borrow_mut().insert(id.to_string(), revision.to_string()); }
        Ok(doc)
    }

    pub(super) fn sqlite_size(&self, id: &str) -> Result<u64> {
        Ok(self.sqlite.as_ref().unwrap().read()?.query_row(
            "SELECT length(CAST(header AS BLOB)) + (SELECT coalesce(sum(length(CAST(payload AS BLOB))), 0)
                FROM library_blocks WHERE document = ?1) FROM library_documents WHERE id = ?1", [id], |r| r.get::<_, i64>(0))? as u64)
    }

    pub(super) fn accept_sqlite_title(&self, id: &str, title: &str) -> Result<()> {
        let Some(previous) = self.loaded.borrow().get(id).and_then(|r| r.parse::<i64>().ok()) else { return Ok(()) };
        let db = self.sqlite.as_ref().unwrap().read()?;
        let (actual, revision): (String, i64) = db.query_row("SELECT title, revision FROM library_documents WHERE id = ?1 AND trashed = 0",
            [id], |r| Ok((r.get(0)?, r.get(1)?)))?;
        if actual == title && revision == previous + 1 {
            self.loaded.borrow_mut().insert(id.to_string(), revision.to_string());
        }
        Ok(())
    }

    /// Older writers cached @mentions but omitted live database embeds. Verify
    /// candidate blocks when confirming deletion, without rewriting old notes.
    pub fn linked_database_parents(&self, targets: &HashSet<String>) -> Result<HashSet<String>> {
        let mut parents = HashSet::new();
        let Some(sqlite) = &self.sqlite else { return Ok(parents); };
        let db = sqlite.read()?;
        let mut query = db.prepare("SELECT b.document, b.block, b.payload FROM library_blocks b
            JOIN library_documents d ON d.id=b.document AND d.trashed=0
            WHERE instr(b.payload, 'fei-database:')>0")?;
        let mut rows = query.query([])?;
        while let Some(row) = rows.next()? {
            let id: String = row.get(0)?;
            if targets.contains(&id) || parents.contains(&id) { continue; }
            let payload: Payload = serde_json::from_str(&row.get::<_, String>(2)?)?;
            let block = payload.decode(BlockId(row.get::<_, i64>(1)? as u64))?;
            let doc = Document { blocks: vec![block], ..Default::default() };
            if doc.doc_links().iter().any(|link| targets.contains(&link.target)) { parents.insert(id); }
        }
        Ok(parents)
    }

    pub(super) fn list_sqlite(&self) -> Result<Vec<Entry>> {
        let db = self.sqlite.as_ref().unwrap().read()?;
        let tx = db.unchecked_transaction()?;
        let mut entries = vec![];
        {
            let mut fragments = tx.prepare("SELECT fragment FROM library_search_blocks WHERE document = ?1 ORDER BY position")?;
            let mut stmt = tx.prepare("SELECT id, title, icon, plain, reminders, links FROM library_documents WHERE trashed = 0 ORDER BY id")?;
            let mut rows = stmt.query([])?;
            while let Some(row) = rows.next()? {
                let id: String = row.get(0)?;
                let Some(meta) = self.index.get(&id) else { continue };
                // Existing notes keep their old cache until their first write.
                let mut body: String = row.get(3)?;
                if body.is_empty() {
                    let mut parts = fragments.query([&id])?;
                    while let Some(part) = parts.next()? { body.push_str(part.get_ref(0)?.as_str()?); }
                }
                entries.push(Entry { id, meta: meta.clone(), title: row.get(1)?, icon: row.get(2)?, body: body.into(),
                    reminders: serde_json::from_str(&row.get::<_, String>(4)?)?, links: serde_json::from_str(&row.get::<_, String>(5)?)?, note: None, top: String::new() });
            }
        }
        tx.commit()?;
        for (id, meta) in &self.index {
            if let Some(title) = &meta.folder {
                entries.push(Entry { id: id.clone(), meta: meta.clone(), title: title.clone(), icon: None, body: Default::default(), reminders: vec![], links: vec![], note: None, top: String::new() });
            } else if meta.local() && let Ok(doc) = self.load(id) {
                entries.push(Entry { id: id.clone(), meta: meta.clone(), title: doc.title.text.clone(), icon: doc.icon.clone(), body: doc.plain_text().into(),
                    reminders: doc.reminders(), links: doc.doc_links(), note: None, top: String::new() });
            }
        }
        entries.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(entries)
    }

    pub(super) fn sqlite_manages(&self, id: &str) -> bool {
        self.sqlite.is_some() && !self.index.get(id).is_some_and(Meta::local)
    }

    pub(super) fn sqlite_front(&self, id: &str) -> Result<String> {
        front_matter(self.sqlite.as_ref().unwrap().read()?, id, false)
    }

    /// Body, index and the caller's sync changes either all commit or all roll back.
    pub fn save_sqlite_with<T>(&mut self, id: &str, doc: &Document, sync: impl FnOnce(&Transaction<'_>, i64) -> Result<T>) -> Result<(Meta, T)> {
        let _lock = self.begin_write()?;
        anyhow::ensure!(self.sqlite_manages(id), "This document is outside the SQLite library");
        self.save_sqlite_locked(id, doc, None, None, sync)
    }

    pub(super) fn save_sqlite_locked<T>(&mut self, id: &str, doc: &Document, meta: Option<Meta>, front: Option<&str>,
        sync: impl FnOnce(&Transaction<'_>, i64) -> Result<T>) -> Result<(Meta, T)> {
        let mut db = self.sqlite.as_ref().unwrap().connect()?;
        let tx = db.transaction()?;
        let linked: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM library_entries WHERE id=?1 AND json_extract(meta,'$.share_root') IS NOT NULL)", [id], |row| row.get(0))?;
        anyhow::ensure!(!linked, "请重新打开这篇共享文档以继续编辑 / Reopen this shared document to edit");
        let revision = tx.query_row("SELECT revision FROM library_documents WHERE id = ?1 AND trashed = 0",
            [id], |row| row.get(0)).optional()?.unwrap_or(0);
        if let Some(previous) = self.loaded.borrow().get(id) {
            anyhow::ensure!(previous.parse::<i64>().ok() == Some(revision), "文档已被另一个实例修改，未覆盖内容");
        }
        let previous = if revision > 0 { Some(document(&tx, id, false)?.0) } else { None };
        let front = match front { Some(value) => value.to_owned(), None => front_matter(&tx, id, false)? };
        let now = now();
        let mut meta = meta.or_else(|| self.index.get(id).cloned()).unwrap_or(Meta { created: now, ..Default::default() });
        if meta.markdown { meta.name = Some(doc.title.text.trim().to_string()); }
        if meta.database || crate::table::document::is_database(doc) || previous.as_ref().is_some_and(crate::table::document::is_database) {
            let descriptor = self.top_dir.join("shared-note.json");
            if descriptor.exists() {
                let room: serde_json::Value = serde_json::from_slice(&std::fs::read(descriptor)?)?;
                let scope = &room["scope"];
                anyhow::ensure!(scope["folder"].as_bool() != Some(true) && scope["note"].as_str() == Some(id)
                    && previous.as_ref().is_some_and(crate::table::document::is_database),
                    "Only the original standalone database can be edited in this share");
                self.check_room_write_access(&tx, scope)?;
            }
            let persisted_parent: Option<Option<String>> = tx.query_row("SELECT json_extract(meta,'$.parent') FROM library_entries WHERE id=?1", [id], |row| row.get(0)).optional()?;
            let mut at = persisted_parent.unwrap_or_else(|| meta.parent.clone());
            let mut seen = std::collections::HashSet::new();
            while let Some(parent) = at {
                anyhow::ensure!(seen.insert(parent.to_owned()), "Invalid folder hierarchy");
                let raw: String = tx.query_row("SELECT meta FROM library_entries WHERE id=?1", [parent], |r| r.get(0)).context("Missing database folder")?;
                let folder: Meta = serde_json::from_str(&raw)?;
                anyhow::ensure!(folder.share_root.is_none(), "Shared databases are read-only");
                at = folder.parent;
            }
            crate::table::document::decode(doc)?;
            meta.database = true;
        }
        meta.modified = now;
        let written = write_document(&tx, id, false, doc, &front)?;
        write_meta(&tx, id, &meta)?;
        let result = sync(&tx, revision)?;
        tx.commit()?;
        self.index.insert(id.to_string(), meta.clone());
        self.loaded.borrow_mut().insert(id.to_string(), written.to_string());
        if written != revision && let Some(previous) = previous {
            let text = if meta.markdown { crate::markdown::write_file(&previous, &front, None) } else { docxml::serialize(&previous) };
            let ext = if meta.markdown { "md" } else { "xml" };
            if let Err(error) = crate::versions::snapshot(&self.history_base(), id, ext, &text, crate::time::now_ms(), self.settings().history_limit(), false) {
                self.warnings.push(format!("Could not keep a previous version: {error}"));
            }
        }
        Ok((meta, result))
    }

    pub(super) fn delete_sqlite(&mut self, id: &str, root: Option<&str>) -> Result<()> {
        self.trash_sqlite_entries(&[(id.to_owned(), root.map(str::to_owned))])
    }

    /// Trash a folder and its descendants in one SQLite transaction.
    pub fn trash_sqlite_folder(&mut self, id: &str) -> Result<()> {
        let _lock = self.begin_write()?;
        self.check_shared_writer(Some(id))?;
        anyhow::ensure!(self.index.get(id).is_some_and(|meta| meta.folder.is_some()), "Folder no longer exists");
        let mut items = vec![(id.to_owned(), None)];
        let mut seen = std::collections::HashSet::from([id.to_owned()]);
        let mut next = 0;
        while next < items.len() {
            let parent = items[next].0.clone();
            for (child, _) in self.index.iter().filter(|(_, meta)| meta.parent.as_deref() == Some(&parent)) {
                anyhow::ensure!(seen.insert(child.clone()), "Invalid folder cycle");
                items.push((child.clone(), Some(id.to_owned())));
            }
            next += 1;
        }
        self.trash_sqlite_entries(&items)
    }

    fn trash_sqlite_entries(&mut self, items: &[(String, Option<String>)]) -> Result<()> {
        let mut db = self.sqlite.as_ref().context("SQLite library unavailable")?.connect()?;
        let tx = db.transaction()?;
        let mut deleted = Vec::with_capacity(items.len());
        for (id, root) in items {
            let meta = self.index.get(id).cloned().context("文档不存在")?;
            let trashed = Trashed { meta, deleted: now(), root: root.clone() };
            let before = self.file_state(id);
            if trashed.meta.folder.is_none() { move_document(&tx, id, true)?; }
            tx.execute("INSERT INTO library_trash VALUES (?1, ?2)", params![id, serde_json::to_string(&trashed)?])?;
            tx.execute("DELETE FROM library_entries WHERE id = ?1", [id])?;
            deleted.push((id, trashed, before));
        }
        tx.commit()?;
        for (id, trashed, before) in deleted {
            self.trash.insert(id.clone(), trashed);
            self.index.remove(id);
            self.loaded.borrow_mut().remove(id);
            crate::versions::move_to_trash(&self.history_base(), id);
            self.record_file_change(id, before);
        }
        Ok(())
    }

    pub(super) fn restore_sqlite(&mut self, id: &str) -> Result<bool> {
        let parent = self.trash.get(id).and_then(|t| t.meta.parent.as_deref());
        let moved = parent.is_some_and(|p| !self.index_has(p));
        let mut db = self.sqlite.as_ref().unwrap().connect()?;
        let tx = db.transaction()?;
        let mut restored = vec![];
        for k in self.trash_group(id) {
            let Some(trash) = self.trash.get(&k) else { continue };
            anyhow::ensure!(!self.index.contains_key(&k), "文档库已存在同名文档，未覆盖：{k}");
            let mut meta = trash.meta.clone();
            if k == id && moved { meta.parent = None; }
            if meta.folder.is_none() { move_document(&tx, &k, false)?; }
            write_meta(&tx, &k, &meta)?;
            tx.execute("DELETE FROM library_trash WHERE id = ?1", [&k])?;
            restored.push((k, meta));
        }
        tx.commit()?;
        for (k, meta) in restored {
            self.trash.remove(&k);
            self.index.insert(k.clone(), meta);
            crate::versions::restore_from_trash(&self.history_base(), &k);
            self.record_file_change(&k, None);
        }
        Ok(moved)
    }

    pub fn purge_sqlite_trash_groups(&mut self, ids: &[String], record: impl FnOnce(&Transaction<'_>, &[String]) -> Result<()>) -> Result<()> {
        let _lock = self.begin_write()?;
        self.check_shared_writer(None)?;
        let mut grouped: Vec<_> = ids.iter().filter(|id| self.trash.contains_key(*id)).flat_map(|id| self.trash_group(id)).collect();
        grouped.sort();
        grouped.dedup();
        self.purge_sqlite_with(grouped, record)
    }

    pub(super) fn purge_sqlite(&mut self, ids: Vec<String>) -> Result<()> {
        self.purge_sqlite_with(ids, |_, _| Ok(()))
    }

    fn purge_sqlite_with(&mut self, ids: Vec<String>, record: impl FnOnce(&Transaction<'_>, &[String]) -> Result<()>) -> Result<()> {
        let mut db = self.sqlite.as_ref().unwrap().connect()?;
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        record(&tx, &ids)?;
        for id in &ids {
            if tx.execute("DELETE FROM library_documents WHERE id = ?1 AND trashed = 1", [id])? != 0 {
                tx.execute("DELETE FROM library_blocks WHERE document = ?1", [id])?;
                tx.execute("DELETE FROM library_search_blocks WHERE document = ?1", [id])?;
            }
            tx.execute("DELETE FROM library_trash WHERE id = ?1", [id])?;
        }
        tx.commit()?;
        for id in ids { self.trash.remove(&id); crate::versions::purge(&self.history_base(), &id); }
        Ok(())
    }

    pub(super) fn list_sqlite_trash(&mut self, can_write: bool) -> Result<Vec<TrashEntry>> {
        let cutoff = now().saturating_sub(TRASH_DAYS * 86_400);
        if can_write {
            let expired: Vec<_> = self.trash.iter().filter(|(_, t)| t.deleted <= cutoff && t.meta.share_root.is_none()).map(|(id, _)| id.clone()).collect();
            if !expired.is_empty() { self.purge_sqlite(expired)?; }
        }
        let db = self.sqlite.as_ref().unwrap().read()?;
        let mut entries = vec![];
        for (id, trashed) in self.trash.iter().filter(|(_, t)| t.root.as_ref().is_none_or(|r| !self.trash.contains_key(r))) {
            let (title, icon) = if let Some(name) = &trashed.meta.folder { (name.clone(), None) }
            else { db.query_row("SELECT title, icon FROM library_documents WHERE id = ?1 AND trashed = 1", [id], |row| Ok((row.get(0)?, row.get(1)?)))? };
            entries.push(TrashEntry { id: id.clone(), title, icon, folder: trashed.meta.folder.is_some(),
                deleted: trashed.deleted, parent: trashed.meta.parent.clone(), share_root: trashed.meta.share_root.clone(), meta: trashed.meta.clone() });
        }
        entries.sort_by(|a, b| b.deleted.cmp(&a.deleted).then_with(|| a.id.cmp(&b.id)));
        Ok(entries)
    }

    pub(super) fn load_sqlite_settings(&self) -> Result<Settings> {
        let data = get_value(self.sqlite.as_ref().unwrap().read()?, "settings")?;
        data.map(|bytes| serde_json::from_slice(&bytes).map_err(Into::into)).unwrap_or_else(|| Ok(Settings::default()))
    }

    pub(super) fn save_sqlite_settings(&self, settings: &Settings) -> Result<()> {
        let tx = Transaction::new_unchecked(self.sqlite.as_ref().unwrap().read()?, TransactionBehavior::Immediate)?;
        // Window and reading state can arrive after a clip changed the route.
        let clipper = clipper_settings(&tx)?;
        let settings = Settings { clipper_inbox: clipper.clipper_inbox, clipper_folder: clipper.clipper_folder, ..settings.clone() };
        set_value(&tx, "settings", &serde_json::to_vec(&settings)?)?;
        Ok(tx.commit()?)
    }

    pub fn clipper_settings(&self) -> Result<ClipperSettings> {
        clipper_settings(self.sqlite.as_ref().context("Clipping requires a SQLite library")?.read()?)
    }

    pub fn migrate_clipper_inbox_title(&mut self) -> Result<()> {
        let Some(id) = self.clipper_settings()?.clipper_inbox else { return Ok(()) };
        if self.index.get(&id).is_some_and(|m| m.clipper_inbox_title.is_none() && m.folder.is_some() && m.share_root.is_none()) {
            self.update_meta(&id, |meta| migrate_clipper_title(meta, &id))?;
        }
        Ok(())
    }

    pub fn clipper_destinations(&self, localized_inbox: &str) -> Result<(ClipperSettings, Vec<(String, String)>)> {
        let db = self.sqlite.as_ref().context("Clipping requires a SQLite library")?.read()?;
        let tx = db.unchecked_transaction()?;
        let settings = clipper_settings(&tx)?;
        let index = read_map(&tx, "library_entries")?;
        let folders = index.keys().filter_map(|id| Some((personal_clipper_path(&index, id, Some(localized_inbox))?, id.clone()))).collect();
        tx.commit()?;
        Ok((settings, folders))
    }

    pub fn set_clipper_folder(&mut self, folder: Option<String>) -> Result<()> {
        self.update_clipper_settings(|settings, index| {
            anyhow::ensure!(folder.as_deref().is_none_or(|id| personal_clipper_path(index, id, None).is_some()), "Clip destination folder is no longer available");
            settings.clipper_folder = folder;
            Ok(())
        })
    }

    /// Resolve the route from folder metadata without listing or decoding documents.
    pub fn resolve_clipper_destination(&mut self, inbox_name: &str) -> Result<String> {
        let (id, created) = self.update_clipper_settings(|settings, index| {
            if let Some(id) = settings.clipper_folder.as_deref().filter(|id| personal_clipper_path(index, id, None).is_some()) {
                return Ok((id.to_owned(), false));
            }
            settings.clipper_folder = None;
            if let Some(id) = settings.clipper_inbox.as_deref().filter(|id| personal_clipper_path(index, id, None).is_some()) {
                return Ok((id.to_owned(), false));
            }
            let mut marked = index.iter().filter(|(id, meta)| meta.clipper_destination && personal_clipper_path(index, id, None).is_some());
            let (id, created) = if let Some((id, _)) = marked.next() {
                anyhow::ensure!(marked.next().is_none(), "Choose a clip destination in Settings");
                (id.clone(), false)
            } else {
                let id = uuid::Uuid::new_v4().to_string();
                let t = now();
                let clipper_inbox_title = Some(ClipperInboxTitle::System { id: id.clone(), name: inbox_name.into() });
                index.insert(id.clone(), Meta { folder: Some(inbox_name.into()), clipper_inbox_title, created: t, modified: t, ..Default::default() });
                (id, true)
            };
            settings.clipper_inbox = Some(id.clone());
            Ok((id, created))
        })?;
        if created { self.record_file_change(&id, None); }
        Ok(id)
    }

    /// Persist the route and synchronized marker together, including a newly created inbox.
    fn update_clipper_settings<T>(&mut self, update: impl FnOnce(&mut ClipperSettings, &mut HashMap<String, Meta>) -> Result<T>) -> Result<T> {
        let _lock = self.begin_write()?;
        let mut db = self.sqlite.as_ref().context("Clipping requires a SQLite library")?.connect()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut index: HashMap<String, Meta> = read_map(&tx, "library_entries")?;
        let previous = clipper_settings(&tx)?;
        let mut settings = previous.clone();
        let result = update(&mut settings, &mut index)?;
        let destination = settings.destination().filter(|id| personal_clipper_path(&index, id, None).is_some());
        for (id, meta) in &mut index {
            let mark = Some(id.as_str()) == destination;
            let migrate = Some(id) == settings.clipper_inbox.as_ref() && meta.clipper_inbox_title.is_none();
            if migrate { migrate_clipper_title(meta, id); }
            if mark != meta.clipper_destination || migrate && meta.clipper_inbox_title.is_some() {
                meta.clipper_destination = mark;
                write_meta(&tx, id, meta)?;
            }
        }
        if settings != previous {
            let mut prefs: serde_json::Map<String, serde_json::Value> = get_value(&tx, "settings")?
                .map(|bytes| serde_json::from_slice(&bytes)).transpose()?.unwrap_or_default();
            for (key, folder) in [("clipper_inbox", settings.clipper_inbox), ("clipper_folder", settings.clipper_folder)] {
                if let Some(id) = folder { prefs.insert(key.into(), id.into()); }
                else { prefs.remove(key); }
            }
            set_value(&tx, "settings", &serde_json::to_vec(&prefs)?)?;
        }
        tx.commit()?;
        self.index = index;
        Ok(result)
    }

    pub(super) fn finish_sqlite_history(&self, index: &HashMap<String, Meta>, trash: &HashMap<String, Trashed>,
        moves: &[(String, bool)], titles: &[(String, String)]) -> Result<()> {
        let mut db = self.sqlite.as_ref().unwrap().connect()?;
        let tx = db.transaction()?;
        for (id, to_trash) in moves { move_document(&tx, id, *to_trash)?; }
        for (id, title) in titles {
            let (mut doc, _) = document(&tx, id, false)?;
            doc.title = crate::model::RichText::plain(title);
            write_document(&tx, id, false, &doc, &front_matter(&tx, id, false)?)?;
        }
        write_map(&tx, "library_entries", index)?;
        write_map(&tx, "library_trash", trash)?;
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Temp(PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
    }


    fn isolated_sqlite(label: &str) -> Result<Temp> {
        let temp = Temp(std::env::temp_dir().join(format!("quiet-{label}-{}", uuid::Uuid::new_v4())));
        let stage = temp.0.join(".restore-source");
        std::fs::create_dir_all(&stage)?;
        std::fs::write(stage.join(".cloud-restore-ready"), "synthetic account\n")?;
        Store::initialize_sqlite(&temp.0)?;
        Ok(temp)
    }

    #[test]
    fn blank_product_database_keeps_the_first_edit_and_identity_after_reopen() -> Result<()> {
        use crate::table::{Base, Value, document};
        let temp = isolated_sqlite("blank-product-database")?;
        let mut store = Store::open_sqlite_at(temp.0.clone())?;
        let title = "Untitled data table";
        let id = store.create_table_in(title, &Base::blank_named(1, title, "Text"), None)?;
        let doc = store.load(&id)?;
        let mut base = document::decode(&doc)?;
        let table = &mut base.tables[0];
        assert!(table.records.iter().all(|r| r.cells.is_empty()));
        let field = table.fields[0].id;
        let row = table.records[0].id;
        let value = Value::Text("First entry".into());
        table.records[0].set(field, value.clone());
        store.save(&id, &document::encode(&base, Some(&doc), title)?)?;
        drop(store);
        let reopened = Store::open_sqlite_at(temp.0.clone())?;
        let saved = document::decode(&reopened.load(&id)?)?;
        assert_eq!(saved.tables[0].record(row).unwrap().get(field), &value);
        Ok(())
    }

    #[test]
    fn linked_database_survives_trash_restore_with_legacy_link_cache() -> Result<()> {
        let temp = isolated_sqlite("database-referrers")?;
        let mut store = Store::open_sqlite_at(temp.0.clone())?;
        let base = crate::table::document::reading_list()?;
        let table = store.create_table_in("阅读清单", &base, None)?;
        let other = store.create_table_in("阅读清单", &base, None)?;
        let doc = docxml::parse(&format!(r#"<title>读书笔记</title><p><cite type="doc" doc-id="{other}" file-type="docx">阅读清单</cite></p><datatable src="fei-database:{table}"/>"#))?;
        let guide = store.create_from(&doc)?;
        let original = store.load(&table)?;
        let ids = HashSet::from([table.clone()]);
        let cached = store.load(&guide)?.doc_links();
        assert!(cached.iter().any(|l| l.target == table && l.block == 1));
        assert!(cached.iter().any(|l| l.target == other && l.block == 0));
        store.sqlite.as_ref().unwrap().connect()?.execute("UPDATE library_documents SET links='[]' WHERE id=?1", [&guide])?;
        assert_eq!(store.linked_database_parents(&ids)?, HashSet::from([guide.clone()]));
        store.delete(&table, None)?;
        drop(store);
        let mut store = Store::open_sqlite_at(temp.0.clone())?;
        assert!(store.personal_database_modified(&table).is_none());
        assert!(store.load(&guide)?.doc_links().iter().any(|l| l.target == table));
        store.restore(&table)?;
        assert!(store.personal_database_modified(&table).is_some());
        assert_eq!(store.load(&table)?, original);
        store.delete(&guide, None)?;
        assert!(store.linked_database_parents(&ids)?.is_empty());
        Ok(())
    }

    #[test]
    fn embedded_database_guide_import_preserves_companion_and_ordinary_table() -> Result<()> {
        let source = isolated_sqlite("embedded-source")?;
        let library = isolated_sqlite("embedded-target")?;
        let guide = source.0.join("数据库/guide.xml");
        std::fs::create_dir_all(guide.parent().unwrap())?;
        std::fs::create_dir_all(source.0.join(".quiet"))?;
        let relative = ".assets/guides/tables/reading-week-zh.sqlite";
        let companion = source.0.join(relative);
        std::fs::create_dir_all(companion.parent().unwrap())?;
        std::fs::write(&companion, include_bytes!("../../tests/fixtures/database/reading-week-zh.sqlite"))?;
        std::fs::write(&guide, include_str!("../../tests/fixtures/database/guide-zh.xml"))?;
        let mut store = Store::open_sqlite_at(library.0.clone())?;
        let id = store.import(&guide)?;
        drop(store);
        drop(source);
        let store = Store::open_sqlite_at(library.0.clone())?;
        let doc = store.load(&id)?;
        assert!(!crate::table::document::is_database(&doc));
        assert!(doc.blocks.iter().any(|b| matches!(b.kind, crate::model::BlockKind::Table(_))));
        let reference = doc.blocks.iter().find_map(|b| match &b.kind {
            crate::model::BlockKind::DataTable(t) => Some(t), _ => None
        }).expect("guide contains a database block");
        assert!(doc.asset_sources().contains(&reference.src));
        let file = crate::table::embedded_asset(&library.0, &reference.src).unwrap();
        let base = crate::table::sqlite::load(&file)?;
        let (table, view) = crate::table::shown(&base, reference).unwrap();
        assert_eq!((&table.name[..], &view.name[..], table.records.len()), ("本周阅读", "全部", 4));
        assert!(table.records.iter().any(|r| table.title(r) == "深度工作"));
        assert!(crate::table::embedded_asset(&library.0, "assets/../library.sqlite").is_none());
        Ok(())
    }

    #[test]
    fn personal_database_rechecks_shared_ancestors_and_room_at_save() -> Result<()> {
        let temp = isolated_sqlite("database-permissions")?;
        let mut store = Store::open_sqlite_at(temp.0.clone())?;
        let folder = store.create_folder("Folder", None)?;
        let id = store.create_table_in("QA", &crate::table::Base::blank(0), Some(&folder))?;
        let original = store.load_for_edit(&id, false)?;
        let mut changed = original.clone();
        changed.title = crate::model::RichText::plain("Denied");
        let db = store.sqlite.as_ref().unwrap().connect()?;
        db.execute("UPDATE library_entries SET meta=json_set(meta,'$.share_root',?1) WHERE id=?1", [&folder])?;
        assert!(store.save_editor(&id, &changed).is_err());
        db.execute("UPDATE library_entries SET meta=json_remove(meta,'$.share_root') WHERE id=?1", [&folder])?;
        std::fs::write(temp.0.join("shared-note.json"), "{}")?;
        assert!(store.save_editor(&id, &changed).is_err());
        assert_eq!(store.load(&id)?, original);
        Ok(())
    }

    #[test]
    fn shared_move_undo_restores_parent_and_sibling_position() -> Result<()> {
        let temp = isolated_sqlite("shared-move-history")?;
        let mut store = Store::open_sqlite_at(temp.0.clone())?;
        let root = store.create_folder("Shared", None)?;
        let first = store.create_folder("First", Some(&root))?;
        let moving = store.create_folder("Moving", Some(&root))?;
        let last = store.create_folder("Last", Some(&root))?;
        store.sqlite.as_ref().unwrap().read()?.execute_batch("CREATE TABLE state (key TEXT PRIMARY KEY, value BLOB NOT NULL)")?;
        std::fs::write(temp.0.join("shared-note.json"), serde_json::to_vec(&serde_json::json!({
            "scope": { "note": root, "folder": true }
        }))?)?;
        store.reorder_shared_item(&first, &root, Some(&last))?;
        store.reorder_shared_item(&moving, &root, Some(&last))?;
        let original_rank = store.index[&moving].shared_order.clone().context("Missing original rank")?;

        let before = store.track_file_changes();
        store.set_parent(&moving, Some(&last))?;
        let destination_rank = store.index[&moving].shared_order.clone();
        assert_ne!(destination_rank.as_ref(), Some(&original_rank));
        let changes = before.take();
        assert_eq!(changes.len(), 1);
        store.apply_file_history(&changes, false)?;
        assert_eq!(store.index[&moving].parent.as_deref(), Some(root.as_str()));
        assert_eq!(store.index[&moving].shared_order.as_ref(), Some(&original_rank));
        store.apply_file_history(&changes, true)?;
        assert_eq!(store.index[&moving].parent.as_deref(), Some(last.as_str()));
        assert_eq!(store.index[&moving].shared_order, destination_rank);
        Ok(())
    }

    #[test]
    fn document_theme_is_independent_and_survives_reopening() -> Result<()> {
        use crate::model::DocumentTheme;
        let temp = isolated_sqlite("document-theme")?;
        let mut store = Store::open_sqlite_at(temp.0.clone())?;
        let mut first = Document::default();
        let a = store.create_from(&first)?;
        let b = store.create_from(&Document::default())?;
        first.theme = Some(DocumentTheme::Craft);
        store.save(&a, &first)?;
        drop(store);
        let mut store = Store::open_sqlite_at(temp.0.clone())?;
        assert_eq!(store.load(&a)?.theme, Some(DocumentTheme::Craft));
        assert_eq!(store.load(&b)?.theme, None);
        first.theme = None;
        store.save(&a, &first)?;
        drop(store);
        assert_eq!(Store::open_sqlite_at(temp.0.clone())?.load(&a)?.theme, None);
        Ok(())
    }

    #[test]
    fn sqlite_board_preserves_scene_search_history_trash_and_import_assets() -> Result<()> {
        let temp = isolated_sqlite("board")?;
        let mut store = Store::open_sqlite_at(temp.0.clone())?;
        let board = crate::whiteboard::Board::from_file(include_str!("../../tests/fixtures/board/all-elements.excalidraw"))?;
        let folder = store.create_folder("Boards", None)?;
        let id = store.create_board_in("Synthetic board", &board, Some(&folder))?;
        assert_eq!(store.kind(&id), DocKind::Board);
        assert_eq!(store.index[&id].parent.as_deref(), Some(folder.as_str()));
        let original = store.load_for_edit(&id, false)?;
        assert_eq!(crate::whiteboard::board_of(&original).unwrap().scene_json(), board.scene_json());
        assert!(original.plain_text().contains(&board.plain_text()));
        store.save_version_now(&id)?;
        let version = store.versions(&id)[0].name.clone();
        let mut changed = original.clone();
        changed.title = crate::model::RichText::plain("Renamed board");
        store.save(&id, &changed)?;
        let restored = store.restore_version(&id, &version)?;
        assert_eq!(docxml::serialize(&restored), docxml::serialize(&original));
        store.save(&id, &restored)?;
        store.delete(&id, None)?;
        store.restore(&id)?;
        drop(store);
        let store = Store::open_sqlite_at(temp.0.clone())?;
        assert_eq!(store.kind(&id), DocKind::Board);
        assert_eq!(docxml::serialize(&store.load(&id)?), docxml::serialize(&original));
        assert!(!store.versions(&id).is_empty());
        let mut imported = original.clone();
        let mut file = crate::board::types::FileData { id: "asset".into(), mime_type: "image/png".into(), data_url: None,
            path: Some(".assets/pic.png".into()), created: 1, last_retrieved: None, version: None, extra: Default::default() };
        let crate::model::BlockKind::Board(scene) = &mut imported.blocks[0].kind else { unreachable!() };
        std::sync::Arc::make_mut(scene).files.insert("asset".into(), file.clone());
        rewrite_import_references(&mut imported, &mut |src| { *src = src.replace(".assets/", "assets/legacy-test/"); Ok(()) }, &HashMap::new())?;
        file.path = Some("assets/legacy-test/pic.png".into());
        assert_eq!(crate::whiteboard::board_of(&imported).unwrap().files["asset"], file);
        assert!(imported.asset_sources().contains(&file.path.unwrap()));
        Ok(())
    }

    #[test]
    fn shared_copy_to_personal_preserves_assets_and_rolls_back_missing_files() -> Result<()> {
        use crate::model::{Block, BlockKind, FileBlock, FileView, RichText};
        let target = isolated_sqlite("shared-personal-copy")?;
        let source = target.0.join("shared-session"); std::fs::create_dir_all(&source)?;
        Store::initialize_shared_sqlite(&source, "synthetic account")?;
        std::fs::create_dir_all(source.join("assets/files"))?;
        std::fs::write(source.join("assets/files/sample.txt"), b"independent copy")?;
        let doc = Document { title: RichText::plain("shared source"), blocks: vec![Block::new(BlockKind::File(FileBlock {
            src_kind: "path".into(), src: "assets/files/sample.txt".into(), name: "sample.txt".into(), view: FileView::Card, preview: Default::default(),
        }), RichText::default())], ..Default::default() };
        let mut input = Store::open_sqlite_at(source.clone())?; let id = input.create_from(&doc)?;
        let copy = Store::copy_note_to_personal(&target.0, &source, &id, "personal copy")?;
        assert_ne!(copy, id);
        let mut output = Store::open_sqlite_at(target.0.clone())?; let copied = output.load(&copy)?;
        assert_eq!(copied.title.text, "personal copy");
        let BlockKind::File(file) = &copied.blocks[0].kind else { panic!("attachment preserved") };
        assert_ne!(file.src, "assets/files/sample.txt");
        assert_eq!(std::fs::read(target.0.join(&file.src))?, b"independent copy");
        assert_eq!(Store::read_cached_note(&source, &id)?, doc);
        std::fs::remove_file(source.join("assets/files/sample.txt"))?;
        assert!(Store::copy_note_to_personal(&target.0, &source, &id, "failed copy").is_err());
        assert_eq!(output.list().len(), 1); assert!(output.list_trash().is_empty());
        assert_eq!(Store::read_cached_note(&source, &id)?, doc);
        Ok(())
    }

    #[test]
    fn shared_recovery_is_idempotent_and_keeps_attachments_in_personal_trash() -> Result<()> {
        use crate::model::{Block, BlockKind, FileBlock, FileView, RichText};
        let source = isolated_sqlite("shared-recovery-source")?; let target = isolated_sqlite("shared-recovery-target")?;
        std::fs::create_dir_all(source.0.join("assets/files"))?;
        std::fs::write(source.0.join("assets/files/sample.txt"), b"recover this attachment")?;
        let doc = Document { title: RichText::plain("shared recovery"), blocks: vec![Block::new(BlockKind::File(FileBlock {
            src_kind: "path".into(), src: "assets/files/sample.txt".into(), name: "sample.txt".into(), view: FileView::Card, preview: Default::default(),
        }), RichText::default())], ..Default::default() };
        let mut input = Store::open_sqlite_at(source.0.clone())?; let id = input.create_from(&doc)?;
        let copy = Store::archive_note_to_trash(&target.0, &source.0, &id)?;
        assert_eq!(Store::archive_note_to_trash(&target.0, &source.0, &id)?, copy);
        let mut recovered = Store::open_sqlite_at(target.0.clone())?;
        assert!(recovered.list().is_empty()); assert_eq!(recovered.list_trash().len(), 1);
        recovered.restore(&copy)?;
        assert!(recovered.list().iter().any(|entry| entry.id == copy));
        let body = recovered.load(&copy)?;
        let BlockKind::File(file) = &body.blocks[0].kind else { panic!("file attachment preserved") };
        assert_eq!(std::fs::read(target.0.join(&file.src))?, b"recover this attachment");
        assert_eq!(input.load(&id)?, doc);
        std::fs::remove_file(source.0.join("assets/files/sample.txt"))?;
        let fresh = isolated_sqlite("shared-recovery-missing-asset")?;
        assert!(Store::archive_note_to_trash(&fresh.0, &source.0, &id).is_err());
        assert!(Store::open_sqlite_at(fresh.0.clone())?.list_trash().is_empty());
        Ok(())
    }

    #[test]
    fn format4_import_preserves_source_links_tree_trash_and_assets() -> Result<()> {
        check_file_import(4)
    }

    #[test]
    fn format5_import_preserves_source_links_tree_trash_and_assets() -> Result<()> {
        check_file_import(5)
    }

    #[test]
    fn format6_import_preserves_source_links_tree_trash_and_assets() -> Result<()> {
        check_file_import(6)
    }

    fn check_file_import(format: u32) -> Result<()> {
        let temp = isolated_sqlite("file-import")?;
        let input = Temp(std::env::temp_dir().join(format!("quiet-file-source-{}", uuid::Uuid::new_v4())));
        let mut source = super::super::tests::STAY_4.with(|four| super::super::tests::STAY_5.with(|five| {
            let old_four = four.replace(format == 4);
            let old_five = five.replace(format == 5);
            let result = Store::open_at(input.0.clone());
            four.set(old_four);
            five.set(old_five);
            result
        }))?;
        assert_eq!(Store::format_at(&input.0), format);
        let folder = source.create_folder("目录", None)?;
        let target = source.create_from(&docxml::parse("<title>目标</title><p>target</p>")?)?;
        let xml = format!("<title>链接和附件</title><p><cite type=\"doc\" doc-id=\"{target}\">目标</cite></p><figure><source path=\".assets/files/test.txt\" name=\"附件\"/></figure>");
        let id = source.create_from_in(&docxml::parse(&xml)?, Some(&folder))?;
        let deleted = source.create_markdown(&docxml::parse("<title>已删</title><p>旧版本</p>")?, "---\nstatus: draft\n---\n")?;
        source.delete(&deleted, None)?;
        std::fs::create_dir_all(input.0.join(".assets/files"))?;
        std::fs::write(input.0.join(".assets/files/test.txt"), "合成附件")?;
        let index_files = || -> Result<std::collections::BTreeMap<PathBuf, Vec<u8>>> {
            let paths = match format {
                4 => vec![input.0.join(".quiet/index.json")],
                5 => vec![meta::dir(&input.0).join(format!("{}.json", source.me.id))],
                _ => std::fs::read_dir(meta::dir(&input.0).join(&source.me.id))?
                    .map(|entry| entry.map(|entry| entry.path())).collect::<std::io::Result<Vec<_>>>()?,
            };
            assert!(!paths.is_empty());
            paths.into_iter().map(|path| Ok((path.clone(), std::fs::read(path)?))).collect()
        };
        let index = index_files()?;
        let body = std::fs::read(source.file_path(&id).unwrap())?;
        assert_eq!(Store::import_legacy_copy(&temp.0, &input.0)?, 4);
        assert!(Store::import_legacy_copy(&temp.0, &input.0).is_err());
        assert_eq!(Store::format_at(&input.0), format);
        assert_eq!(index_files()?, index);
        assert_eq!(std::fs::read(source.file_path(&id).unwrap())?, body);
        let mut store = Store::open_sqlite_at(temp.0.clone())?;
        assert_eq!(store.list().len(), 3);
        let doc = store.load(&id)?;
        assert_eq!(doc.doc_links()[0].target, target);
        assert_eq!(store.index[&id].parent.as_deref(), Some(folder.as_str()));
        let asset = &doc.asset_sources()[0];
        assert!(asset.starts_with("assets/legacy-"));
        assert_eq!(std::fs::read_to_string(temp.0.join(asset))?, "合成附件");
        store.restore(&deleted)?;
        assert!(store.front_matter_of(&deleted).contains("status: draft"));
        assert_eq!(store.load(&deleted)?.plain_text(), "旧版本");
        assert!(store.file_path(&id).is_none());
        Ok(())
    }

    #[test]
    fn sqlite_versions_and_gestures_keep_transactions_and_revisions() -> Result<()> {
        let temp = isolated_sqlite("versions")?;
        let mut store = Store::open_sqlite_at(temp.0.clone())?;
        let folder = store.create_folder("目录", None)?;
        let journal = store.track_file_changes();
        let id = store.create_from_in(&docxml::parse("<title>原题</title><p>原文</p>")?, Some(&folder))?;
        let delta = journal.take();
        let before = store.load_for_edit(&id, false)?;
        let stable = before.blocks[0].id;
        let mut changed = before.clone(); changed.blocks[0].text = crate::model::RichText::plain("新版");
        assert!(store.save_sqlite_with(&id, &changed, |_, _| -> Result<()> { anyhow::bail!("injected failure") }).is_err());
        assert_eq!(store.load(&id)?.blocks[0].text.text, "原文");
        assert!(store.versions(&id).is_empty());
        store.save(&id, &changed)?;
        assert_eq!(store.load(&id)?.blocks[0].id, stable);
        let versions = store.versions(&id);
        assert_eq!(versions.len(), 1);
        assert_eq!(store.version_document(&id, &versions[0].name)?.blocks[0].text.text, "原文");
        let restore = store.restore_version(&id, &versions[0].name)?;
        store.save(&id, &restore)?;
        assert_eq!(store.load(&id)?.blocks[0].text.text, "原文");
        // Undo creation / redo must move the freshest body, never the original snapshot.
        store.apply_file_history(&delta, false)?;
        assert!(!store.index.contains_key(&id));
        store.apply_file_history(&delta, true)?;
        assert_eq!(store.load(&id)?.blocks[0].text.text, "原文");
        let mut other = Store::open_sqlite_at(temp.0.clone())?;
        let _ = store.load_for_edit(&id, false)?;
        let mut external = other.load(&id)?; external.title = crate::model::RichText::plain("别处改题");
        other.save(&id, &external)?;
        assert!(store.save(&id, &restore).is_err());
        assert_eq!(store.load(&id)?.title.text, "别处改题");
        let markdown = crate::markdown::parse_file("# Markdown\n\n正文\n\n![图](assets/images/pixel.png)\n", "Markdown", None);
        let md = store.create_markdown(&markdown, "---\nkind: test\n---\n")?;
        store.save_version_now(&md)?;
        let md_version = store.versions(&md)[0].name.clone();
        assert!(store.version_text(&md, &md_version)?.contains("kind: test"));
        for snapshot in [store.version_document(&md, &md_version)?, store.restore_version(&md, &md_version)?] {
            assert_eq!(snapshot.title.text, "Markdown");
            assert!(snapshot.plain_text().contains("正文"));
            assert_eq!(snapshot.asset_sources(), markdown.asset_sources());
        }
        store.delete(&md, None)?;
        assert!(store.versions(&md).is_empty());
        store.restore(&md)?;
        assert_eq!(store.versions(&md).len(), 1);
        store.delete(&md, None)?; store.purge(&md)?;
        assert!(crate::versions::list(&store.history_base(), &md, true).is_empty());
        Ok(())
    }

    #[test]
    fn opening_existing_library_restores_wal_without_touching_notes() -> Result<()> {
        let temp = Temp(std::env::temp_dir().join(format!("quiet-wal-upgrade-{}", uuid::Uuid::new_v4())));
        std::fs::create_dir(&temp.0)?;
        Store::initialize_local_sqlite(&temp.0)?;
        let mut store = Store::open_sqlite_at(temp.0.clone())?;
        let id = store.create_from(&Document { title: crate::model::RichText::plain("本机笔记"), ..Default::default() })?;
        let expected = store.load(&id)?;
        drop(store);
        let path = temp.0.join(SQLITE_FILE);
        let mode = |db: &Connection| -> rusqlite::Result<String> {
            db.pragma_query_value(None, "journal_mode", |row| row.get(0))
        };
        for initialize in [false, true] {
            let db = Connection::open(&path)?;
            assert_eq!(db.query_row("PRAGMA journal_mode=DELETE", [], |row| row.get::<_, String>(0))?, "delete");
            drop(db);
            if initialize { Store::initialize_local_sqlite(&temp.0)?; }
            let store = Store::open_sqlite_at(temp.0.clone())?;
            assert_eq!(store.load(&id)?, expected);
            assert_eq!(mode(&Connection::open(&path)?)?, "wal");
        }
        Ok(())
    }

    #[test]
    fn copies_local_library_once_with_new_ids_and_intact_references() -> Result<()> {
        let temp = Temp(std::env::temp_dir().join(format!("quiet-local-copy-{}", uuid::Uuid::new_v4())));
        let source = temp.0.join("local");
        let target = temp.0.join("cloud");
        let stage = target.join(".restore-source");
        std::fs::create_dir_all(&source)?;
        std::fs::create_dir_all(&stage)?;
        std::fs::write(stage.join(".cloud-restore-ready"), "test account\n")?;
        Store::open_at(stage)?;
        Store::initialize_local_sqlite(&source)?;
        Store::initialize_sqlite(&target)?;
        let mut local = Store::open_sqlite_at(source.clone())?;
        let folder = local.create_folder("本机目录", None)?;
        let linked = local.create_from(&docxml::parse("<title>本机被引用</title><p>目标正文</p>")?)?;
        local.set_parent(&linked, Some(&folder))?;
        let note = local.create_markdown(&docxml::parse(&format!(
            "<title>本机笔记</title><p>正文<cite type=\"doc\" doc-id=\"{linked}\" file-type=\"docx\">本机被引用</cite></p><figure><source path=\"assets/files/a.txt\" name=\"a.txt\"/></figure>"))?,
            "---\nstatus: draft\n---\n")?;
        local.set_parent(&note, Some(&folder))?;
        let discarded = local.create_from(&docxml::parse("<title>本机回收站</title><p>删除前正文</p>")?)?;
        local.delete(&discarded, None)?;
        let db = Connection::open(target.join(SQLITE_FILE))?;
        let existing = docxml::parse("<title>云端已有笔记</title><p>不得覆盖</p>")?;
        write_document(&db, &linked, false, &existing, "")?;
        write_meta(&db, &linked, &Meta::default())?;

        assert!(Store::copy_local_library(&target, &source).is_err());
        assert_eq!(db.query_row("SELECT count(*) FROM library_entries", [], |row| row.get::<_, i64>(0))?, 1);
        std::fs::create_dir_all(source.join("assets/files"))?;
        std::fs::write(source.join("assets/files/a.txt"), b"local attachment bytes")?;
        assert_eq!(Store::copy_local_library(&target, &source)?, 4);
        assert_eq!(Store::copy_local_library(&target, &source)?, 0);

        let mut cloud = Store::open_sqlite_at(target.clone())?;
        assert_eq!(cloud.load(&linked)?.plain_text(), existing.plain_text());
        let entries = cloud.list();
        let folder_copy = entries.iter().find(|entry| entry.title == "本机目录").unwrap();
        let link_copy = entries.iter().find(|entry| entry.title == "本机被引用").unwrap();
        let note_copy = entries.iter().find(|entry| entry.title == "本机笔记").unwrap();
        assert_ne!(link_copy.id, linked);
        assert_eq!(note_copy.meta.parent.as_ref(), Some(&folder_copy.id));
        let copied = cloud.load(&note_copy.id)?;
        assert_eq!(copied.doc_links()[0].target, link_copy.id);
        assert_eq!(cloud.front_matter_of(&note_copy.id), "---\nstatus: draft\n---\n");
        assert_eq!(std::fs::read(target.join(&copied.asset_sources()[0]))?, b"local attachment bytes");
        assert_eq!(cloud.list_trash()[0].title, "本机回收站");
        assert_eq!(local.load(&note)?.doc_links()[0].target, linked);
        assert_eq!(local.list_trash()[0].id, discarded);

        let offline_id = Store::copy_note_to_local(&source, &target, &note_copy.id)?;
        assert_ne!(offline_id, note_copy.id);
        let mut offline = Store::open_sqlite_at(source.clone())?;
        let entry = offline.list().into_iter().find(|entry| entry.id == offline_id).unwrap();
        assert!(entry.meta.parent.is_none() && entry.meta.markdown && !entry.meta.reading);
        assert_eq!(offline.front_matter_of(&offline_id), "---\nstatus: draft\n---\n");
        let offline_note = offline.load(&offline_id)?;
        assert_eq!(offline_note.plain_text(), copied.plain_text());
        assert_eq!(std::fs::read(source.join(&offline_note.asset_sources()[0]))?, b"local attachment bytes");
        std::fs::remove_file(target.join(&copied.asset_sources()[0]))?;
        assert!(Store::copy_note_to_local(&source, &target, &note_copy.id).is_err());
        assert_eq!(Store::open_sqlite_at(source)?.list().len(), offline.list().len());
        Ok(())
    }

    #[test]
    fn imports_a_legacy_copy_without_overwriting_or_altering_it() -> Result<()> {
        let temp = Temp(std::env::temp_dir().join(format!("quiet-import-{}", uuid::Uuid::new_v4())));
        let root = temp.0.join("current");
        let stage = root.join(".restore-source");
        std::fs::create_dir_all(&stage)?;
        std::fs::write(stage.join(".cloud-restore-ready"), "test account\n")?;
        Store::initialize_sqlite(&root)?;

        let legacy_root = temp.0.join("legacy");
        std::fs::create_dir_all(legacy_root.join("docs"))?;
        save_json(&legacy_root.join("format.json"), &FormatMarker { format: 3, id: String::new() })?;
        let mut legacy = Store::open_at(legacy_root)?;
        let folder = legacy.create_folder("旧库目录", None)?;
        let id = legacy.create_from(&docxml::parse("<title>正文</title><p>原来的笔记</p><figure><source path=\"/old/Quiet.md/assets/files/test.txt\" name=\"test.txt\"/></figure>")?)?;
        legacy.set_parent(&id, Some(&folder))?;
        let archived = legacy.create_markdown(&docxml::parse("<title>已删除</title><p>旧稿</p>")?, "---\nstatus: draft\n---\n")?;
        legacy.delete(&archived, None)?;
        std::fs::create_dir_all(legacy.top_dir.join("assets/files"))?;
        std::fs::write(legacy.top_dir.join("assets/files/test.txt"), "附件原件")?;
        let original_index = std::fs::read(legacy.top_dir.join("index.json"))?;

        assert_eq!(Store::import_legacy_copy(&root, &legacy.top_dir)?, 3);
        assert!(Store::import_legacy_copy(&root, &legacy.top_dir).is_err());
        assert_eq!(std::fs::read(legacy.top_dir.join("index.json"))?, original_index);
        let mut store = Store::open_sqlite_at(root.clone())?;
        let entries = store.list();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries.iter().find(|entry| entry.id == id).unwrap().meta.parent.as_deref(), Some(folder.as_str()));
        let doc = store.load(&id)?;
        assert!(doc.plain_text().contains("原来的笔记"));
        let sources = doc.asset_sources();
        assert_eq!(std::fs::read_to_string(root.join(&sources[0]))?, "附件原件");
        let db = store.sqlite.as_ref().unwrap().connect()?;
        assert!(Store::read_sync_body(&db, &archived, true)?.2.contains("status: draft"));
        Ok(())
    }

    #[test]
    #[ignore = "requires an independently staged old library"]
    fn verifies_a_real_legacy_copy() -> Result<()> {
        let source = PathBuf::from(std::env::var_os("QUIET_LEGACY_QA_COPY").context("Set QUIET_LEGACY_QA_COPY to a temporary copy")?).canonicalize()?;
        anyhow::ensure!(source.parent() == Some(Path::new("/private/tmp")) &&
            source.file_name().is_some_and(|name| name.to_string_lossy().starts_with("quiet-legacy-copy-")),
            "Use a temporary legacy copy");
        let temp = Temp(std::env::temp_dir().join(format!("quiet-real-import-{}", uuid::Uuid::new_v4())));
        let stage = temp.0.join(".restore-source");
        std::fs::create_dir_all(&stage)?;
        std::fs::write(stage.join(".cloud-restore-ready"), "test account\n")?;
        Store::initialize_sqlite(&temp.0)?;
        let count = Store::import_legacy_copy(&temp.0, &source)?;
        assert!(Store::import_legacy_copy(&temp.0, &source).is_err());
        // The independently staged source can be opened by the old backend
        // after import and still contains the same document bodies.
        let mut legacy = Store::open_at(source.clone())?;
        legacy.index.retain(|_, meta| !meta.local());
        legacy.save_index()?;
        let entries = legacy.list();
        let mut imported = Store::open_sqlite_at(temp.0.clone())?;
        assert_eq!(count, entries.len() + legacy.trash.len());
        assert_eq!(entries.len(), imported.list().len());
        assert_eq!(serde_json::to_value(&legacy.index)?, serde_json::to_value(&imported.index)?);
        assert_eq!(serde_json::to_value(&legacy.trash)?, serde_json::to_value(&imported.trash)?);
        let db = imported.sqlite.as_ref().unwrap().connect()?;
        let mut files = 0;
        for (id, meta, trashed) in entries.iter().map(|entry| (&entry.id, &entry.meta, false))
            .chain(legacy.trash.iter().map(|(id, entry)| (id, &entry.meta, true))) {
            if meta.folder.is_some() { continue; }
            let (mut before, front) = if trashed { legacy_trash_body(&legacy, id, meta)? }
                else { (legacy.load(id)?, legacy.front_matter_of(id)) };
            let (after, _, imported_front) = Store::read_sync_body(&db, id, trashed)?;
            portable_legacy_assets(&mut before, &source, None)?;
            let original = before.asset_sources();
            let copied = after.asset_sources();
            assert_eq!(original.len(), copied.len());
            for (original, copied) in original.iter().zip(&copied) {
                if original.starts_with("assets/") {
                    assert_eq!(std::fs::read(source.join(original))?, std::fs::read(temp.0.join(copied))?);
                    files += 1;
                }
            }
            let mut imported_dirs = std::fs::read_dir(temp.0.join("assets"))?;
            if let Some(directory) = imported_dirs.next() {
                let prefix = Path::new("assets").join(directory?.file_name());
                portable_legacy_assets(&mut before, &source, Some(&prefix))?;
            }
            anyhow::ensure!(docxml::serialize(&before) == docxml::serialize(&after), "Changed document body for {id}");
            assert_eq!(front, imported_front, "Changed front matter for {id}");
        }
        eprintln!("LEGACY_COPY_VERIFIED entries={} trash={} attachment_references={files}", entries.len(), legacy.trash.len());
        Ok(())
    }

    #[test]
    fn imports_once_and_commits_body_search_and_sync_together() -> Result<()> {
        let root = Temp(std::env::temp_dir().join(format!("quiet-sqlite-{}", uuid::Uuid::new_v4())));
        let source = root.0.join(".restore-source");
        let mut legacy = Store::open_at(source.clone())?;
        let folder = legacy.create_folder("双机验收", None)?;
        let note = docxml::parse("<title>初始标题</title><p>海盐橙子</p><p>第二段</p>")?;
        let id = legacy.create_markdown(&note, "---\nstatus: draft\n---\n")?;
        legacy.set_parent(&id, Some(&folder))?;
        legacy.set_starred(&id, true)?;
        std::fs::write(source.join(".cloud-restore-ready"), "test account\n")?;
        std::fs::create_dir_all(Store::assets_in(&source).join("files"))?;
        std::fs::write(Store::assets_in(&source).join("files/test.txt"), "本地附件")?;
        drop(legacy);
        Store::initialize_sqlite(&root.0)?;
        Store::initialize_sqlite(&root.0)?;
        let mut store = Store::open_sqlite_at(root.0.clone())?;
        let initial = store.list().into_iter().find(|e| e.id == id).context("Initial index row")?;
        assert_eq!(initial.meta.parent.as_deref(), Some(folder.as_str()));
        assert!(initial.meta.markdown && initial.meta.starred > 0 && initial.body.contains("海盐橙子"));
        assert!(store.front_matter_of(&id).contains("status: draft"));
        assert_eq!(std::fs::read_to_string(root.0.join("assets/files/test.txt"))?, "本地附件");
        let db = store.sqlite.as_ref().unwrap().connect()?;
        db.execute("CREATE TABLE test_queue (edit TEXT)", [])?;
        db.execute_batch("CREATE TABLE test_block_writes (block INTEGER);
            CREATE TRIGGER test_block_updates AFTER UPDATE ON library_blocks BEGIN INSERT INTO test_block_writes VALUES (new.block); END;
            CREATE TABLE test_search_writes (position INTEGER);
            CREATE TRIGGER test_search_updates AFTER UPDATE ON library_search_blocks BEGIN INSERT INTO test_search_writes VALUES (new.position); END;")?;
        let mut edited = store.load_for_edit(&id, false)?;
        edited.title = crate::model::RichText::plain("新标题");
        edited.blocks[0].text = docxml::parse_inline("<strong>蓝鲸地图</strong>")?;
        let result: Result<(Meta, ())> = store.save_sqlite_with(&id, &edited, |tx, _| {
            tx.execute("INSERT INTO test_queue VALUES ('rolled back')", [])?;
            anyhow::bail!("simulated sync failure")
        });
        assert!(result.is_err());
        assert_eq!(store.load(&id)?.title.text, "初始标题");
        assert!(store.list().iter().any(|e| e.id == id && e.body.contains("海盐橙子")));
        assert_eq!(db.query_row("SELECT count(*) FROM test_queue", [], |r| r.get::<_, u32>(0))?, 0);
        store.save_sqlite_with(&id, &edited, |tx, _| {
            tx.execute("INSERT INTO test_queue VALUES ('committed')", [])?;
            Ok(())
        })?;
        drop(store);
        let mut store = Store::open_sqlite_at(root.0.clone())?;
        assert_eq!(store.load(&id)?, edited);
        assert_eq!(db.query_row("SELECT block FROM test_block_writes", [], |r| r.get::<_, i64>(0))?, edited.blocks[0].id.0 as i64);
        assert_eq!(db.query_row("SELECT count(*) FROM test_block_writes", [], |r| r.get::<_, u32>(0))?, 1);
        let search_positions: Vec<i64> = db.prepare("SELECT position FROM test_search_writes")?
            .query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        assert_eq!(search_positions, [0]);
        assert!(store.list().iter().any(|e| e.id == id && &*e.body == "蓝鲸地图\n第二段"));
        assert_eq!(db.query_row("SELECT count(*) FROM test_queue", [], |r| r.get::<_, u32>(0))?, 1);

        let changes = store.track_file_changes();
        store.delete(&id, None)?;
        assert_eq!(store.list_trash()[0].title, "新标题");
        let changes = changes.take();
        store.tree_writer().apply_file_history(&changes, false)?;
        assert!(store.list().iter().any(|e| e.id == id && e.body.contains("蓝鲸地图")));
        store.tree_writer().apply_file_history(&changes, true)?;
        assert_eq!(store.list_trash().len(), 1);
        store.restore(&id)?;
        assert!(store.list_trash().is_empty());
        assert!(store.front_matter_of(&id).contains("status: draft"));
        for name in [".restore-source", "Library", "docs", "trash", "index.json", "format.json", "settings.json"] {
            assert!(!root.0.join(name).exists(), "Found an unexpected file-based store entry: {name}");
        }
        Ok(())
    }

    #[test]
    fn old_search_cache_survives_upgrade_until_the_note_is_edited() -> Result<()> {
        let root = Temp(std::env::temp_dir().join(format!("quiet-search-upgrade-{}", uuid::Uuid::new_v4())));
        std::fs::create_dir(&root.0)?;
        Store::initialize_local_sqlite(&root.0)?;
        let mut store = Store::open_sqlite_at(root.0.clone())?;
        let note = docxml::parse("<title>索引验收</title><p>首段</p><blockquote><p>引用</p></blockquote>
            <table><tbody><tr><td><p>单元格 <latex>x</latex></p></td></tr></tbody></table><p>末段</p>")?;
        let id = store.create_from(&note)?;
        let expected = "首段\n引用\n单元格 x\n末段";
        assert_eq!(note.plain_text(), expected);
        let db = store.sqlite.as_ref().unwrap().connect()?;
        db.execute("UPDATE library_documents SET plain = ?1 WHERE id = ?2", params![expected, id])?;
        db.execute_batch("DROP TABLE library_search_blocks; PRAGMA user_version = 4;")?;
        drop((store, db));

        let mut store = Store::open_sqlite_at(root.0.clone())?;
        assert_eq!(&*store.list()[0].body, expected);
        let db = store.sqlite.as_ref().unwrap().connect()?;
        assert_eq!(db.query_row("SELECT count(*) FROM library_search_blocks", [], |r| r.get::<_, u32>(0))?, 0);
        let mut edited = store.load_for_edit(&id, false)?;
        edited.blocks.remove(0);
        store.save(&id, &edited)?;
        assert_eq!(&*store.list()[0].body, "引用\n单元格 x\n末段");
        assert_eq!(db.query_row("SELECT plain FROM library_documents WHERE id = ?1", [&id], |r| r.get::<_, String>(0))?, "");
        store.delete(&id, None)?;
        store.purge(&id)?;
        assert_eq!(db.query_row("SELECT count(*) FROM library_search_blocks", [], |r| r.get::<_, u32>(0))?, 0);
        Ok(())
    }
}
