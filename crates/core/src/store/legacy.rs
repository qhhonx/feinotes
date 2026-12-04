use super::*;

pub(super) fn rewrite_import_references(doc: &mut Document, source: &mut impl FnMut(&mut String) -> Result<()>,
    ids: &HashMap<String, String>) -> Result<()> {
    use crate::model::{Block, BlockKind, InlineKind, RichText};
    fn rich(text: &mut RichText, source: &mut impl FnMut(&mut String) -> Result<()>,
        ids: &HashMap<String, String>) -> Result<()> {
        for run in &mut text.runs {
            let Some(inline) = &mut run.marks.inline else { continue; };
            match &mut inline.kind {
                InlineKind::File(file) if file.src_kind == "path" => {
                    source(&mut file.src)?;
                    *inline = docxml::to_inline(InlineKind::File(file.clone()));
                }
                InlineKind::DocLink(link) if ids.contains_key(&link.id) => {
                    link.id = ids[&link.id].clone();
                    *inline = docxml::to_inline(InlineKind::DocLink(link.clone()));
                }
                _ => {}
            }
        }
        Ok(())
    }
    fn visit(blocks: &mut [Block], source: &mut impl FnMut(&mut String) -> Result<()>,
        ids: &HashMap<String, String>) -> Result<()> {
        for block in blocks {
            match &mut block.kind {
                BlockKind::Board(board) => {
                    for file in std::sync::Arc::make_mut(board).files.values_mut() {
                        if let Some(path) = &mut file.path { source(path)?; }
                    }
                }
                BlockKind::DataTable(t) => {
                    if let Some(id) = crate::table::referenced_document(&t.src) {
                        if let Some(new) = ids.get(id) { t.src = format!("{}{new}", crate::table::DOCUMENT_REF); }
                    } else if crate::table::asset_reference(&t.src) { source(&mut t.src)?; }
                }
                BlockKind::Image { src, .. } => source(src)?,
                BlockKind::File(file) if file.src_kind == "path" => source(&mut file.src)?,
                BlockKind::Table(table) => {
                    for cell in table.rows.iter_mut().flatten() { visit(&mut cell.blocks, source, ids)?; }
                }
                _ => {}
            }
            rich(&mut block.text, source, ids)?;
            visit(&mut block.children, source, ids)?;
        }
        Ok(())
    }
    if let Some(cover) = &mut doc.cover { source(&mut cover.src)?; }
    rich(&mut doc.title, source, ids)?;
    visit(&mut doc.blocks, source, ids)
}

pub(super) fn legacy_trash_body(snapshot: &Store, id: &str, meta: &Meta) -> Result<(Document, String)> {
    let text = crate::vfs::read_to_string(snapshot.trash_path(id))?;
    Ok(if meta.kind == DocKind::Board {
        (crate::whiteboard::parse_file(&text, meta.name.as_deref().unwrap_or_default())?, String::new())
    } else if meta.markdown {
        let title = meta.name.as_deref().unwrap_or_default();
        (crate::markdown::parse_file(&text, title, None), crate::markdown::front_matter(&text).0.to_owned())
    } else { (docxml::parse(&text)?, String::new()) })
}

#[cfg(all(target_family = "wasm", feature = "sync-model"))]
pub struct LegacyItem {
    pub id: String,
    pub meta: Meta,
    pub document: Option<Document>,
    pub deleted: Option<(u64, Option<String>)>,
}

#[cfg(all(target_family = "wasm", feature = "sync-model"))]
impl Store {
    /// Open the browser's isolated, in-memory copy using the same file-store
    /// reader as Mac. The original directory is only read by the file picker.
    pub fn read_legacy_stage(root: &Path) -> Result<Vec<LegacyItem>> {
        let marker_path = root.join(INTERNAL).join("format.json");
        let folders = marker_path.fs_is_file();
        let marker: FormatMarker = serde_json::from_slice(&crate::vfs::read(
            if folders { marker_path } else { root.join("format.json") }
        )?)?;
        anyhow::ensure!((folders && marker.format == FORMAT) || (!folders && (1..FORMAT).contains(&marker.format)),
            "无法迁移此版本的 Quiet.md 文档库");
        let index = root.join(if folders { INTERNAL } else { "" }).join("index.json");
        if index.fs_is_file() {
            let bytes = crate::vfs::read(&index)?;
            if folders {
                let index: DiskIndex = serde_json::from_slice(&bytes)?;
                let mut ids = HashSet::new();
                for (path, entry) in index {
                    let dir = path.ends_with('/');
                    let path = path.strip_suffix('/').unwrap_or(&path);
                    if path.split('/').any(|p| p.is_empty() || p.starts_with('.')) ||
                        (!dir && DocKind::of_name(path).is_none()) { continue; }
                    anyhow::ensure!(ids.insert(entry.id.clone()) && valid_legacy_id(&entry.id),
                        "Quiet.md 文档库的文档标识重复或无效");
                    anyhow::ensure!(safe_legacy_path(Path::new(path)), "Quiet.md 文档库索引路径无效");
                    if dir { crate::vfs::create_dir_all(root.join(path))?; }
                    else { anyhow::ensure!(root.join(path).fs_is_file(), "Quiet.md 文档库中有缺少内容的文档"); }
                }
            } else {
                let index: HashMap<String, Meta> = serde_json::from_slice(&bytes)?;
                anyhow::ensure!(index.keys().all(|id| valid_legacy_id(id)), "Quiet.md 文档库的文档标识无效");
            }
        } else {
            anyhow::ensure!(folders, "所选文件夹不是完整的 Quiet.md 文档库");
        }

        if folders && marker.format == 6 { meta::validate_import_shards(root)?; }
        let mut store = Self::open_at(root.to_path_buf())?;
        store.index.retain(|_, meta| !meta.local());
        let entries = store.list();
        anyhow::ensure!(store.warnings.is_empty() && store.index.len() == entries.len(),
            "无法完整读取 Quiet.md 文档库");
        let mut items = Vec::new();
        for entry in entries {
            let document = if entry.meta.folder.is_none() { Some(store.load(&entry.id)?) } else { None };
            items.push(LegacyItem { id: entry.id, meta: entry.meta, document, deleted: None });
        }
        for (id, trash) in &store.trash {
            anyhow::ensure!(valid_legacy_id(id) && !trash.meta.local(), "Quiet.md 回收站的文档标识无效");
            let document = if trash.meta.folder.is_none() { Some(legacy_trash_body(&store, id, &trash.meta)?.0) } else { None };
            items.push(LegacyItem { id: id.clone(), meta: trash.meta.clone(), document,
                deleted: Some((trash.deleted, trash.root.clone())) });
        }
        Ok(items)
    }
}

#[cfg(all(target_family = "wasm", feature = "sync-model"))]
fn valid_legacy_id(id: &str) -> bool {
    uuid::Uuid::parse_str(id).is_ok_and(|uuid| uuid.hyphenated().to_string().eq_ignore_ascii_case(id))
}

#[cfg(all(target_family = "wasm", feature = "sync-model"))]
fn safe_legacy_path(path: &Path) -> bool {
    use std::path::Component;
    !path.fs_is_absolute() && path.components().all(|part| matches!(part, Component::Normal(_)))
}

#[cfg(all(target_family = "wasm", feature = "sync-model"))]
impl LegacyItem {
    pub fn rewrite_assets(&mut self, mut source: impl FnMut(&mut String) -> Result<()>) -> Result<()> {
        if let Some(doc) = &mut self.document { rewrite_import_references(doc, &mut source, &HashMap::new())?; }
        Ok(())
    }
}
