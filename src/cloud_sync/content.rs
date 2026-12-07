// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// Copyright 2026 Fei Notes contributors. See LICENSES.md.
//! Loro owns the ordered block tree and the characters inside each editable block.

use anyhow::{Context, Result, ensure};
use loro::cursor::Cursor;
use loro::{EncodedBlobMode, ExportMode, ImportStatus, LoroDoc, LoroMap, LoroText, LoroTree, StyleConfig, StyleConfigMap, TextDelta, TreeID, TreeParentId, VersionRange};
use std::collections::{HashMap, HashSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use crate::editor::core::{CloudTransfer, Pos, TITLE};
use crate::model::{Block, BlockId, BlockKind, ColorName, Document, Marks, RichText};
use crate::store::blocks::Payload;

#[path = "content/properties.rs"] mod properties;
#[path = "content/register.rs"] pub(super) mod register;

const STYLE: &str = "docxxml";
const SEED_PEER: u64 = 1;
const FIELDS: [&str; 9] = ["bold", "italic", "underline", "strike", "code", "link", "color", "background", "inline"];

pub fn local_assets(doc: &Document) -> HashSet<String> {
    doc.asset_sources().into_iter().chain(doc.cover.iter().map(|cover| cover.src.clone()))
        .filter(|src| src.starts_with("assets/") || src.starts_with("file://") || std::path::Path::new(src).is_absolute())
        .collect()
}

pub fn configured() -> LoroDoc {
    let doc = LoroDoc::new();
    let mut styles = StyleConfigMap::new();
    styles.insert(STYLE.into(), StyleConfig::new());
    for field in FIELDS { styles.insert(field.into(), StyleConfig::new()); }
    styles.insert(super::paragraphs::MARK.into(), StyleConfig::new());
    doc.config_text_style(styles);
    doc
}


/// Why a recoverable Loro import refused to keep the candidate document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportFailure {
    /// `LoroDoc::import` / `import_batch` returned `Err`.
    Rejected,
    /// Loro panicked (for example `counter should be continuous` in
    /// `loro-internal` when a same-peer update skips counters while its deps
    /// still resolve). On wasm with `panic = "abort"` that abort freezes the UI;
    /// callers must run under `panic = "unwind"` and treat this like a pending
    /// / conflicted import instead of propagating the panic.
    Panicked,
}

/// Sort snapshots before updates so a later update is not applied against a
/// still-empty oplog when the batch also carries a snapshot that would have
/// established the missing history.
pub fn order_import_blobs(bytes: &[Vec<u8>]) -> Vec<Vec<u8>> {
    let mut snapshots = Vec::new();
    let mut rest = Vec::new();
    for blob in bytes {
        match LoroDoc::decode_import_blob_meta(blob, false) {
            Ok(meta) if meta.mode.is_snapshot() => snapshots.push(blob.clone()),
            _ => rest.push(blob.clone()),
        }
    }
    snapshots.append(&mut rest);
    snapshots
}

/// True when some FastUpdates blob still starts past the running VV for a peer
/// after every snapshot in the batch has been accounted for. Loro normally parks
/// those as `pending`, but when deps happen to resolve it can panic with
/// `counter should be continuous` instead — callers should avoid feeding it.
pub fn import_has_peer_counter_gap(doc: &LoroDoc, bytes: &[Vec<u8>]) -> bool {
    let mut vv = doc.oplog_vv();
    let mut updates = Vec::new();
    for blob in bytes {
        let Ok(meta) = LoroDoc::decode_import_blob_meta(blob, false) else { continue };
        if meta.mode.is_snapshot() {
            vv.merge(&meta.partial_end_vv);
        } else if matches!(meta.mode, EncodedBlobMode::Updates | EncodedBlobMode::OutdatedRle) {
            updates.push(meta);
        }
    }
    let mut pending = updates;
    let mut progress = true;
    while progress {
        progress = false;
        let mut still = Vec::new();
        for meta in pending {
            let gap = meta.partial_start_vv.iter().any(|(peer, start)| {
                *start > vv.get(peer).copied().unwrap_or(0)
            });
            if gap {
                still.push(meta);
            } else {
                vv.merge(&meta.partial_end_vv);
                progress = true;
            }
        }
        pending = still;
    }
    !pending.is_empty()
}

fn pending_status_for(bytes: &[Vec<u8>]) -> ImportStatus {
    let mut pending = VersionRange::new();
    for blob in bytes {
        let Ok(meta) = LoroDoc::decode_import_blob_meta(blob, false) else { continue };
        for (peer, end) in meta.partial_end_vv.iter() {
            let start = meta.partial_start_vv.get(peer).copied().unwrap_or(0);
            if *end > start {
                pending.insert(*peer, start, *end);
            }
        }
    }
    ImportStatus { success: VersionRange::new(), pending: Some(pending).filter(|range| !range.is_empty()) }
}

/// Import `bytes` into `candidate`, catching Loro panics so wasm cannot abort.
///
/// On `ImportFailure` the candidate must be dropped (and may itself panic on
/// drop under older Loro — that is also caught). The caller should park the
/// original payloads as pending/conflict and keep the previous document.
pub fn import_batch_recoverable(
    candidate: LoroDoc,
    bytes: &[Vec<u8>],
) -> Result<(LoroDoc, ImportStatus), ImportFailure> {
    let ordered = order_import_blobs(bytes);
    if import_has_peer_counter_gap(&candidate, &ordered) {
        // Do not call Loro: a discontinuous same-peer counter can panic instead
        // of returning pending when deps still resolve.
        return Ok((candidate, pending_status_for(&ordered)));
    }
    let ordered_for_import = ordered;
    let failure = match catch_unwind(AssertUnwindSafe(|| candidate.import_batch(&ordered_for_import))) {
        Ok(Ok(status)) => return Ok((candidate, status)),
        Ok(Err(_)) => ImportFailure::Rejected,
        Err(_) => ImportFailure::Panicked,
    };
    // Loro can panic again while dropping a poisoned document.
    if catch_unwind(AssertUnwindSafe(|| drop(candidate))).is_err() {
        return Err(ImportFailure::Panicked);
    }
    Err(failure)
}

/// Single-blob variant used by the web journal checkpoint validation path.
#[allow(dead_code)] // called from `web_protocol` (wasm); native journal uses `with_replay_candidate`.
pub fn import_recoverable(candidate: LoroDoc, bytes: &[u8]) -> Result<(LoroDoc, ImportStatus), ImportFailure> {
    import_batch_recoverable(candidate, &[bytes.to_vec()])
}


pub fn open(snapshot: &[u8]) -> Result<LoroDoc> {
    let doc = configured();
    doc.import(snapshot)?;
    Ok(doc)
}

pub fn seed(content: &Document) -> Result<Vec<u8>> {
    validate_ids(content)?;
    let doc = configured();
    doc.set_peer_id(SEED_PEER)?;
    write_document(&doc, content, 0, false)?;
    doc.commit();
    write_comments(&doc, content)?;
    Ok(doc.export(ExportMode::Snapshot)?)
}

pub fn edit(doc: &LoroDoc, peer: u64, content: &Document) -> Result<Option<Vec<u8>>> {
    edit_with_transfer(doc, peer, content, None)
}

pub fn edit_with_transfer(doc: &LoroDoc, peer: u64, content: &Document, transfer: Option<CloudTransfer>) -> Result<Option<Vec<u8>>> {
    validate_ids(content)?;
    if doc.peer_id() != peer { doc.set_peer_id(peer)?; }
    let before = doc.oplog_vv();
    if let Some(transfer) = transfer { super::paragraphs::transfer(doc, transfer)?; }
    write_document(doc, content, 4, true)?;
    doc.commit();
    write_comments(doc, content)?;
    if doc.oplog_vv() == before { return Ok(None); }
    Ok(Some(doc.export(ExportMode::updates(&before))?))
}

pub(super) fn block_text(doc: &LoroDoc, id: BlockId) -> LoroText { doc.get_text(format!("block-{}", id.0)) }

pub(super) fn position_text(doc: &LoroDoc, block: BlockId) -> LoroText {
    if block == TITLE { doc.get_text("title") } else { block_text(doc, block) }
}

pub fn anchor(doc: &LoroDoc, pos: Pos) -> Option<Cursor> {
    super::paragraphs::anchor(doc, pos).ok().flatten()
}

pub fn resolve(doc: &LoroDoc, block: BlockId, cursor: &Cursor) -> Option<Pos> {
    super::paragraphs::resolve(doc, block, cursor).ok().flatten()
}

pub(super) fn value(map: &LoroMap, key: &str) -> Option<String> {
    map.get(key).and_then(|value| value.into_value().ok())
        .and_then(|value| value.as_string().map(|text| text.as_str().to_owned()))
}

pub(super) fn put(map: &LoroMap, key: &str, text: &str) -> Result<()> {
    if value(map, key).as_deref() != Some(text) { map.insert(key, text)?; }
    Ok(())
}

// Inline database objects move with their parent block. Keep each cell, row,
// field and view at a stable CRDT key just like a standalone database.
fn inline_containers(doc: &LoroDoc, id: BlockId) -> (loro::LoroMovableList, LoroMap) {
    (doc.get_movable_list(format!("inline-db-{}-order", id.0)), doc.get_map(format!("inline-db-{}-parts", id.0)))
}

fn write_inline(doc: &LoroDoc, block: &mut Block, meta: &LoroMap) -> Result<()> {
    use fdl_core::table::document::{self, Part};
    if let BlockKind::DataTable(r) = &mut block.kind && r.src.starts_with(document::INLINE) {
        let parts = document::unpack_inline(&r.src)?;
        let (order, map) = inline_containers(doc, block.id);
        super::table::order(&order, &parts.iter().map(|(id, _)| *id).collect::<Vec<_>>())?;
        let mut fields = properties::Fields::new();
        let decoded = parts.iter().map(|(_, raw)| Part::unpack(raw)).collect::<Result<Vec<_>>>()?;
        for part in &decoded { properties::add_field(&mut fields, part); }
        for ((id, raw), part) in parts.into_iter().zip(decoded) {
            if let Some(layout) = properties::layout(&part, &fields, true) {
                register::write(doc, &map, &id.to_string(), &raw, &layout)?;
            } else { register::replace(&map, &id.to_string(), &raw)?; }
        }
        // Inline-capable older clients already reconstruct the table from
        // the parts map. Keep their bootstrap source stable on cell edits.
        if let Some(previous) = value(meta, "shape") {
            let previous = serde_json::from_str::<Payload>(&previous)?.decode(block.id)?;
            if let BlockKind::DataTable(old) = previous.kind && old.src.starts_with(document::INLINE) {
                r.src = old.src;
            }
        }
    }
    Ok(())
}

fn project_inline(doc: &LoroDoc, block: &mut Block) -> Result<()> {
    if let BlockKind::DataTable(r) = &mut block.kind && r.src.starts_with(crate::table::document::INLINE) {
        let (order, map) = inline_containers(doc, block.id);
        if order.is_empty() { return Ok(()); }
        let mut seen = HashSet::new();
        let parts = super::table::axes(&order)?.into_iter().filter(|id| seen.insert(*id))
            .map(|id| {
                let key = id.to_string();
                let raw = value(&map, &key).context("Missing inline database part")?;
                Ok((id, register::read(doc, &map, &key, &raw)?))
            }).collect::<Result<_>>()?;
        r.src = crate::table::document::pack_inline(&parts)?;
    }
    Ok(())
}

struct TreeWrite<'a> {
    doc: &'a LoroDoc,
    tree: LoroTree,
    ids: HashMap<BlockId, TreeID>,
    aliases: HashMap<BlockId, BlockId>,
    live: HashSet<TreeID>,
    order: Vec<(Option<TreeID>, Vec<TreeID>)>,
    fine_tables: bool,
    fields: properties::Fields,
}

impl TreeWrite<'_> {
    fn visit(&mut self, blocks: &[Block], parent: Option<TreeID>) -> Result<()> {
        let mut siblings = Vec::with_capacity(blocks.len());
        for block in blocks {
            let id = if let Some(&id) = self.ids.get(&block.id) {
                if self.tree.parent(id) != Some(parent.into()) {
                    self.tree.mov(id, parent)?;
                }
                id
            } else {
                let id = self.tree.create(parent)?;
                self.tree.get_meta(id)?.insert("block", block.id.0.to_string())?;
                self.ids.insert(block.id, id);
                id
            };
            ensure!(self.live.insert(id), "Duplicate block identifier");
            siblings.push(id);
            let mut shape = block.without_children();
            shape.text = RichText::default();
            let meta = self.tree.get_meta(id)?;
            let storage = self.aliases.get(&block.id).copied().unwrap_or(block.id);
            // Keep writes and late operations in the original CRDT containers.
            if storage != block.id {
                ensure!(matches!(shape.kind, BlockKind::Table(_)) && block.text.is_empty(), ConflictingBlockShapes);
                shape.id = storage;
            }
            write_inline(self.doc, &mut shape, &meta)?;
            if self.fine_tables && matches!(shape.kind, BlockKind::Table(_)) {
                super::table::write(self.doc, &meta, &shape)?;
            } else {
                let raw = serde_json::to_string(&Payload::encode(&shape))?;
                let layout = match &shape.kind {
                    BlockKind::Board(_) => Some("board".into()),
                    BlockKind::Raw { tag, .. } if tag == fdl_core::table::document::TAG => {
                        fdl_core::table::document::Part::read(&shape).ok().and_then(|part| properties::layout(&part, &self.fields, false))
                    }
                    _ => None,
                };
                if let Some(layout) = layout { register::write(self.doc, &meta, "shape", &raw, &layout)?; }
                else { register::replace(&meta, "shape", &raw)?; }
            }
            if self.fine_tables { super::paragraphs::write(self.doc, storage, &block.text)?; }
            else { write_legacy(&block_text(self.doc, block.id), &block.text)?; }
            self.visit(&block.children, Some(id))?;
        }
        if !siblings.is_empty() { self.order.push((parent, siblings)); }
        Ok(())
    }
}

fn write_comments(doc: &LoroDoc, content: &Document) -> Result<()> {
    if content.fei_comments.is_empty() { return Ok(()); }
    let map = doc.get_map("fei-comments");
    for (id, event) in content.fei_comments.iter() {
        if map.get(id).is_none() { map.insert(id, serde_json::to_string(event)?)?; }
    }
    doc.set_next_commit_origin("sync-metadata/comments");
    doc.commit();
    Ok(())
}

fn write_document(doc: &LoroDoc, content: &Document, jitter: u8, fine_tables: bool) -> Result<()> {
    // Older writers update the header for icons and covers. A separate key
    // lets them edit either without erasing a newer client's theme choice.
    let note = doc.get_map("note");
    if let Some(theme) = content.theme { put(&note, "document_theme", theme.id())?; }
    else if note.get("document_theme").is_some() { note.delete("document_theme")?; }
    // These upstream fields stay separate from Fei's collaboration events so
    // older product clients can write the note without replacing either.
    if let Some(props) = &content.props { put(&note, "document_properties", props)?; }
    else if note.get("document_properties").is_some() { note.delete("document_properties")?; }
    if content.comments.is_empty() {
        if note.get("document_comments").is_some() { note.delete("document_comments")?; }
    } else {
        let metadata = Document { comments: content.comments.clone(), blocks: vec![], ..Default::default() };
        put(&note, "document_comments", &crate::docxml::serialize(&metadata))?;
    }
    let header = Document { title: RichText::default(), icon: content.icon.clone(), cover: content.cover.clone(), blocks: vec![], ..Default::default() };
    register::write(doc, &note, "header", &crate::docxml::serialize_header(&header), "header")?;
    if fine_tables { super::paragraphs::write(doc, TITLE, &content.title)?; }
    else { write_legacy(&doc.get_text("title"), &content.title)?; }
    let tree = doc.get_tree("blocks");
    tree.enable_fractional_index(jitter);
    let aliases = table_aliases(doc, &tree)?;
    let mut alias_sources = HashMap::new();
    let mut ids = HashMap::new();
    let mut duplicates = false;
    for node in tree.get_nodes(false) {
        let raw = block_id(&tree, node.id)?;
        let key = aliases.get(&node.id).copied().unwrap_or(raw);
        if key != raw { alias_sources.insert(key, raw); }
        ids.entry(key).and_modify(|existing: &mut TreeID| {
            duplicates = true;
            *existing = (*existing).min(node.id);
        }).or_insert(node.id);
    }
    // Prefer a visible occurrence over an older copy under the undo root.
    if duplicates { ids.extend(visible_ids(doc, &tree, &aliases)?); }
    // Keep removed nodes under a hidden root so undo can reuse their identity.
    let trash = if let Some(id) = ids.remove(&BlockId(0)) { id } else {
        let id = tree.create(None)?;
        tree.get_meta(id)?.insert("block", "0")?;
        id
    };
    let mut fields = properties::Fields::new();
    for block in &content.blocks {
        if matches!(&block.kind, BlockKind::Raw { tag, .. } if tag == fdl_core::table::document::TAG)
            && let Ok(part) = fdl_core::table::document::Part::read(block) {
            properties::add_field(&mut fields, &part);
        }
    }
    let mut writer = TreeWrite { fields, doc, tree, ids, aliases: alias_sources, live: HashSet::new(), order: vec![], fine_tables };
    writer.visit(&content.blocks, None)?;
    let tree = writer.tree;
    for node in tree.get_nodes(false) {
        let parent_survives = match node.parent {
            TreeParentId::Node(parent) => writer.live.contains(&parent),
            _ => true,
        };
        if node.id != trash && !writer.live.contains(&node.id) && parent_survives { tree.mov(node.id, trash)?; }
    }
    for (parent, desired) in writer.order {
        let current = tree.children(parent).unwrap_or_default();
        let keep = retained_order(&current, &desired)?;
        for (pos, &id) in desired.iter().enumerate() {
            if keep.contains(&id) { continue; }
            if pos == 0 { tree.mov_to(id, parent, 0)?; }
            else { tree.mov_after(id, desired[pos - 1])?; }
        }
    }
    Ok(())
}

// Only move the complement of the longest still-ordered subsequence.
// Moving unaffected siblings would turn one drag into several concurrent moves.
pub(super) fn retained_order<T: Copy + Eq + std::hash::Hash>(current: &[T], desired: &[T]) -> Result<HashSet<T>> {
    let positions: HashMap<_, _> = current.iter().enumerate().map(|(i, &id)| (id, i)).collect();
    let mut tails: Vec<(usize, usize)> = vec![];
    let mut prev = vec![None; desired.len()];
    for (i, id) in desired.iter().enumerate() {
        let pos = *positions.get(id).context("Missing sibling in Loro tree")?;
        let at = tails.partition_point(|(end, _)| *end < pos);
        if at > 0 { prev[i] = Some(tails[at - 1].1); }
        if at == tails.len() { tails.push((pos, i)); }
        else { tails[at] = (pos, i); }
    }
    let mut keep = HashSet::new();
    let mut index = tails.last().map(|(_, i)| *i);
    while let Some(i) = index { keep.insert(desired[i]); index = prev[i]; }
    Ok(keep)
}

fn block_id(tree: &LoroTree, id: TreeID) -> Result<BlockId> {
    Ok(BlockId(value(&tree.get_meta(id)?, "block").context("Missing block identifier")?.parse()?))
}

#[derive(Debug)]
pub(super) struct ConflictingBlockShapes;

impl std::fmt::Display for ConflictingBlockShapes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Duplicate cloud block identifier with different shapes")
    }
}

impl std::error::Error for ConflictingBlockShapes {}

// Replicas can contain several tree nodes for one logical block. Their text
// is shared by block identifier. Only equivalent shapes can be projected once.
fn first_occurrence(doc: &LoroDoc, tree: &LoroTree, ids: &mut HashMap<BlockId, TreeID>, id: BlockId, node: TreeID) -> Result<bool> {
    if let Some(&first) = ids.get(&id) {
        let shape = value(&tree.get_meta(node)?, "shape").context("Missing block payload")?;
        let previous = value(&tree.get_meta(first)?, "shape");
        if previous.as_deref() != Some(shape.as_str()) {
            let error = anyhow::Error::new(ConflictingBlockShapes);
            #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
            if let Some(previous) = previous
                && let Ok(Some(left)) = super::table::branch_ids(doc, id, &previous)
                && let Ok(Some(right)) = super::table::branch_ids(doc, id, &shape)
                && !left.is_disjoint(&right)
            {
                return Err(error.context(super::diagnostics::RecoveryReason::OverlappingTableCellIds));
            }
            return Err(error);
        }
        return Ok(false);
    }
    ids.insert(id, node);
    Ok(true)
}

fn visible_ids(doc: &LoroDoc, tree: &LoroTree, aliases: &TableAliases) -> Result<HashMap<BlockId, TreeID>> {
    fn visit(doc: &LoroDoc, tree: &LoroTree, nodes: Vec<TreeID>, aliases: &TableAliases, ids: &mut HashMap<BlockId, TreeID>) -> Result<()> {
        for node in nodes {
            let raw = block_id(tree, node)?;
            if raw == TITLE { continue; }
            let id = aliases.get(&node).copied().unwrap_or(raw);
            first_occurrence(doc, tree, ids, id, node)?;
            visit(doc, tree, tree.children(node).unwrap_or_default(), aliases, ids)?;
        }
        Ok(())
    }
    let mut ids = HashMap::new();
    visit(doc, tree, tree.roots(), aliases, &mut ids)?;
    Ok(ids)
}

pub fn render(doc: &LoroDoc) -> Result<Document> { Ok(project(doc)?.0) }

#[cfg(any(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync")))]
pub(crate) fn block_authors(doc: &LoroDoc, body: &Document, spans: Vec<crate::block_authors::Span>, local: Option<&str>) -> crate::block_authors::View {
    let tree = doc.get_tree("blocks");
    let nodes = table_aliases(doc, &tree).and_then(|aliases| visible_ids(doc, &tree, &aliases)).unwrap_or_default();
    crate::block_authors::project(doc, body, spans, local,
        |id, text| super::paragraphs::character_ids(doc, id, text),
        |block| {
            if let Some(id) = super::table::insertion(doc, block.id) { return Some(id); }
            let node = nodes.get(&block.id)?;
            let meta = tree.get_meta(*node).ok()?;
            let shape = value(&meta, "shape")?;
            let stored = serde_json::from_str::<Payload>(&shape).ok()?.decode(block.id).ok()?;
            (std::mem::discriminant(&stored.kind) == std::mem::discriminant(&block.kind)).then(|| node.id())
        })
}


pub(super) fn project(doc: &LoroDoc) -> Result<(Document, bool)> {
    fn read_nodes(doc: &LoroDoc, tree: &LoroTree, aliases: &TableAliases, ids: &mut HashMap<BlockId, TreeID>,
        nodes: Vec<TreeID>) -> Result<Vec<Block>> {
        let mut out = vec![];
        for node in nodes {
            let raw = block_id(tree, node)?;
            if raw == TITLE { continue; }
            let id = aliases.get(&node).copied().unwrap_or(raw);
            let first = first_occurrence(doc, tree, ids, id, node)?;
            let mut children = read_nodes(doc, tree, aliases, ids, tree.children(node).unwrap_or_default())?;
            if !first {
                // Retain distinct descendants contributed under the other occurrence.
                out.append(&mut children);
                continue;
            }
            let meta = tree.get_meta(node)?;
            let shape = value(&meta, "shape").context("Missing block payload")?;
            let shape = register::read(doc, &meta, "shape", &shape)?;
            let mut block = serde_json::from_str::<Payload>(&shape)?.decode(raw)?;
            project_inline(doc, &mut block)?;
            if matches!(block.kind, BlockKind::Table(_)) {
                super::table::render(doc, &shape, &mut block)?;
            }
            block.id = id;
            block.text = super::paragraphs::read(doc, raw)?;
            let nests = block.kind.nests() || matches!(block.kind, BlockKind::Quote | BlockKind::Callout { .. } | BlockKind::Column { .. });
            if nests {
                block.children = children;
                out.push(block);
            } else if matches!(block.kind, BlockKind::Grid) {
                let mut columns = vec![];
                let mut detached = vec![];
                for child in children {
                    if matches!(child.kind, BlockKind::Column { .. }) { columns.push(child); }
                    else { detached.push(child); }
                }
                if columns.len() > 1 {
                    block.children = columns;
                    out.push(block);
                } else {
                    out.extend(columns.into_iter().flat_map(|column| column.children));
                }
                out.extend(detached);
            } else {
                // A concurrent kind change can leave children below a leaf.
                // Keep their content visible as siblings.
                out.push(block);
                out.append(&mut children);
            }
        }
        Ok(out)
    }
    let note = doc.get_map("note");
    let header = value(&note, "header").context("Missing note header")?;
    let mut target = crate::docxml::parse(&register::read(doc, &note, "header", &header)?)?;
    target.theme = value(&note, "document_theme").as_deref().and_then(crate::model::DocumentTheme::parse);
    target.props = value(&note, "document_properties");
    if let Some(comments) = value(&note, "document_comments") {
        target.comments = crate::docxml::parse(&comments)?.comments;
    }
    let comments = doc.get_map("fei-comments");
    target.fei_comments = std::sync::Arc::new(comments.keys().filter_map(|id| {
        let event = serde_json::from_str(&value(&comments, id.as_str())?).ok()?;
        Some((id.to_string(), event))
    }).collect());
    target.title = super::paragraphs::read(doc, TITLE)?;
    let tree = doc.get_tree("blocks");
    let aliases = table_aliases(doc, &tree)?;
    target.blocks = read_nodes(doc, &tree, &aliases, &mut HashMap::new(), tree.roots())?;
    if target.blocks.is_empty() { target.blocks.push(Block::text("")); }
    if !aliases.is_empty() { validate_ids(&target)?; }
    Ok((target, !aliases.is_empty()))
}

fn style(marks: &Marks) -> Option<String> {
    if *marks == Marks::default() { return None; }
    let mut token = RichText::default();
    token.push(if marks.inline.is_some() { "\u{fffc}" } else { "x" }, marks.clone());
    Some(crate::docxml::serialize_inline(&token))
}

fn fields(marks: &Marks) -> [Option<&str>; 9] {
    [
        marks.bold.then_some("1"), marks.italic.then_some("1"), marks.underline.then_some("1"),
        marks.strike.then_some("1"), marks.code.then_some("1"), marks.link.as_deref(),
        marks.text_color.as_ref().map(|color| color.0.as_str()),
        marks.bg_color.as_ref().map(|color| color.0.as_str()),
        marks.inline.as_ref().map(|inline| inline.xml.as_str()),
    ]
}

pub(super) fn read(text: &LoroText) -> Result<RichText> {
    let mut rich = RichText::default();
    for delta in text.to_delta() {
        let TextDelta::Insert { insert, attributes } = delta else { anyhow::bail!("Invalid Loro text") };
        let format = attributes.as_ref().and_then(|attrs| attrs.get(STYLE)).and_then(|value| value.as_string());
        let mut marks = match format {
            Some(xml) => crate::docxml::parse_inline(xml.as_str())?.spans().next()
                .map_or_else(Marks::default, |(_, marks)| marks.clone()),
            None => Marks::default(),
        };
        if let Some(attributes) = attributes {
            for field in FIELDS {
                let Some(raw) = attributes.get(field).and_then(|value| value.as_string()) else { continue };
                // An empty value explicitly clears a mark from the legacy style.
                let value = raw.strip_prefix('+');
                match field {
                    "bold" => marks.bold = value.is_some(),
                    "italic" => marks.italic = value.is_some(),
                    "underline" => marks.underline = value.is_some(),
                    "strike" => marks.strike = value.is_some(),
                    "code" => marks.code = value.is_some(),
                    "link" => marks.link = value.map(str::to_owned),
                    "color" => marks.text_color = value.map(|s| ColorName(s.into())),
                    "background" => marks.bg_color = value.map(|s| ColorName(s.into())),
                    "inline" => marks.inline = if let Some(xml) = value {
                        crate::docxml::parse_inline(xml)?.spans().next().and_then(|(_, marks)| marks.inline.clone())
                    } else { None },
                    _ => unreachable!(),
                }
            }
        }
        // A concurrent formatting op may span an inserted character. Inline
        // objects must still occupy exactly one object-replacement character.
        if marks.inline.is_some() && insert.chars().any(|ch| ch != '\u{fffc}') {
            for ch in insert.chars() {
                let current = if ch == '\u{fffc}' { marks.clone() } else { Marks { inline: None, ..marks.clone() } };
                rich.push(ch.encode_utf8(&mut [0; 4]), current);
            }
        } else {
            rich.push(&insert, marks);
        }
    }
    Ok(rich)
}

pub(super) fn write(text: &LoroText, desired: &RichText) -> Result<()> {
    if &read(text)? == desired { return Ok(()); }
    text.update(&desired.text, Default::default()).map_err(|_| anyhow::anyhow!("Loro text diff timed out"))?;
    let current = read(text)?;
    write_marks(text, 0, &current, desired)?;
    ensure!(&read(text)? == desired, "DocxXML rich text could not be represented exactly");
    Ok(())
}

pub(super) fn write_marks(text: &LoroText, at: usize, current: &RichText, desired: &RichText) -> Result<()> {
    ensure!(current.text == desired.text, "Missing iCloud text");
    let mut existing = current.spans().peekable();
    let mut offset = at;
    for (wanted, marks) in desired.spans() {
        let fields = fields(marks);
        let mut start = wanted.start;
        while start < wanted.end {
            let (range, current) = existing.peek().context("Missing iCloud text range")?;
            let end = range.end.min(wanted.end);
            let next = offset + desired.text[start..end].chars().count();
            for ((key, old), new) in FIELDS.into_iter().zip(self::fields(current)).zip(fields) {
                if old != new {
                    let value = new.map_or_else(String::new, |value| format!("+{value}"));
                    text.mark(offset..next, key, value)?;
                }
            }
            if range.end == end { existing.next(); }
            start = end;
            offset = next;
        }
    }
    Ok(())
}

fn write_legacy(text: &LoroText, desired: &RichText) -> Result<()> {
    if &read(text)? == desired { return Ok(()); }
    text.update(&desired.text, Default::default()).map_err(|_| anyhow::anyhow!("Loro text diff timed out"))?;
    let mut present = Vec::with_capacity(text.len_unicode());
    for delta in text.to_delta() {
        let TextDelta::Insert { insert, attributes } = delta else { anyhow::bail!("Invalid Loro text") };
        let format = attributes.and_then(|mut attrs| attrs.remove(STYLE))
            .and_then(|value| value.as_string().map(|xml| xml.to_string()));
        present.extend(std::iter::repeat_n(format, insert.chars().count()));
    }
    let mut from = 0;
    for (bytes, marks) in desired.spans() {
        let format = style(marks);
        let to = from + desired.text[bytes].chars().count();
        let mut pos = from;
        while pos < to {
            if present[pos] == format { pos += 1; continue; }
            let start = pos;
            while pos < to && present[pos] != format { pos += 1; }
            if let Some(xml) = &format { text.mark(start..pos, STYLE, xml.as_str())?; }
            else { text.unmark(start..pos, STYLE)?; }
        }
        from = to;
    }
    ensure!(&read(text)? == desired, "DocxXML rich text could not be represented exactly");
    Ok(())
}


fn validate_ids(doc: &Document) -> Result<()> {
    let mut used = HashSet::from([TITLE]);
    let mut valid = true;
    doc.for_each_block(|block| valid &= used.insert(block.id));
    ensure!(valid, ConflictingBlockShapes);
    Ok(())
}

type TableAliases = HashMap<TreeID, BlockId>;

// A table's wire namespace is its original ID and exact legacy shape.
// Derive a second editor ID from tree provenance, without copying cells or
// changing either namespace. Concurrent repairs then emit no competing ops.
fn table_aliases(doc: &LoroDoc, tree: &LoroTree) -> Result<TableAliases> {
    use sha2::{Digest, Sha256};
    let mut raw_ids = HashMap::new();
    let mut groups: HashMap<BlockId, Vec<TreeID>> = HashMap::new();
    for node in tree.get_nodes(true) {
        let id = match block_id(tree, node.id) {
            Ok(id) => id,
            Err(_) if tree.is_node_deleted(&node.id)? => continue,
            Err(error) => return Err(error),
        };
        if id == TITLE { continue; }
        if let Some(&first) = raw_ids.get(&id) {
            groups.entry(id).or_insert_with(|| vec![first]).push(node.id);
        } else { raw_ids.insert(id, node.id); }
    }
    let mut aliases = HashMap::new();
    let mut used = HashSet::new();
    for (&id, nodes) in &groups {
        let [a, b] = nodes.as_slice() else { continue };
        let second = *a.max(b);
        let shape_a = value(&tree.get_meta(*a)?, "shape").context("Missing block payload")?;
        let shape_b = value(&tree.get_meta(*b)?, "shape").context("Missing block payload")?;
        if shape_a == shape_b || nodes.iter().any(|node| tree.children(*node).is_some_and(|children| !children.is_empty()))
            || !super::paragraphs::read(doc, id)?.is_empty() { continue; }
        let Ok(Some(keys_a)) = super::table::branch_ids(doc, id, &shape_a) else { continue };
        let Ok(Some(keys_b)) = super::table::branch_ids(doc, id, &shape_b) else { continue };
        if !keys_a.is_disjoint(&keys_b) || keys_a.iter().chain(&keys_b).any(|block| raw_ids.contains_key(block)) { continue; }
        let mut digest = Sha256::new();
        digest.update(b"fei-table-logical-id-v1");
        digest.update(second.peer.to_be_bytes());
        digest.update(second.counter.to_be_bytes());
        digest.update(id.0.to_be_bytes());
        let hash = digest.finalize();
        let bits = u64::from_be_bytes(hash[..8].try_into().unwrap());
        let alias = BlockId((bits & ((1 << 61) - 1)) | (1 << 60));
        ensure!(!raw_ids.contains_key(&alias) && used.insert(alias), ConflictingBlockShapes);
        aliases.insert(second, alias);
    }
    Ok(aliases)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::docxml;
    use crate::store::blocks::assign_seed_ids;

    fn fixture(xml: &str) -> Result<Document> {
        let mut doc = docxml::parse(xml)?;
        assign_seed_ids(&mut doc);
        Ok(doc)
    }

    #[test]
    fn document_theme_merges_with_an_independent_body_edit_and_resets() -> Result<()> {
        let base = crate::model::Document::default();
        let bytes = seed(&base)?;
        let left = open(&bytes)?;
        let right = open(&bytes)?;
        let mut styled = base.clone();
        styled.theme = Some(crate::model::DocumentTheme::Obsidian);
        let styled_update = edit(&left, 101, &styled)?.unwrap();
        let mut typed = base;
        typed.title = RichText::plain("A concurrent edit");
        let typed_update = edit(&right, 102, &typed)?.unwrap();
        left.import(&typed_update)?;
        right.import(&styled_update)?;
        typed.theme = styled.theme;
        assert_eq!(render(&left)?, typed);
        assert_eq!(render(&right)?, typed);
        typed.theme = None;
        right.import(&edit(&left, 101, &typed)?.unwrap())?;
        assert_eq!(render(&right)?.theme, None);
        Ok(())
    }

    #[test]
    fn comments_merge_across_replicas_and_body_undo() -> Result<()> {
        use fdl_core::fei_comments::{Change, CommentEvent, threads};
        let initial = fixture("<title>Comment Merge</title><p>Original body</p>")?;
        let left = open(&seed(&initial)?)?;
        let mut source = render(&left)?;
        let add = |doc: &mut Document, id: &str, peer: &str, order, change| {
            std::sync::Arc::make_mut(&mut doc.fei_comments).insert(id.into(), CommentEvent {
                thread: "thread".into(), order, time: order, author: peer.into(), change,
            });
        };
        add(&mut source, "thread", "left", 1, Change::Start { anchor: vec![], text: "Initial".into() });
        edit(&left, 11, &source)?.context("Missing comment update")?;
        let right = open(&left.export(ExportMode::Snapshot)?)?;
        let mut left_note = render(&left)?;
        let mut right_note = render(&right)?;
        add(&mut left_note, "z-left", "left", 2, Change::Reply { text: "Left".into() });
        left_note.theme = Some(crate::model::DocumentTheme::Obsidian);
        add(&mut right_note, "a-right", "right", 2, Change::Reply { text: "Right".into() });
        right_note.blocks[0].text = RichText::plain("Right edited body");
        let left_delta = edit(&left, 11, &left_note)?.context("Missing left update")?;
        let right_delta = edit(&right, 22, &right_note)?.context("Missing right update")?;
        left.import(&right_delta)?;
        right.import(&left_delta)?;
        let merged = render(&left)?;
        assert_eq!(merged, render(&right)?);
        assert_eq!(merged.theme, Some(crate::model::DocumentTheme::Obsidian));
        assert_eq!(threads(&merged.fei_comments)[0].messages.iter().map(|m| m.text).collect::<Vec<_>>(), ["Initial", "Right", "Left"]);
        assert_eq!(merged.blocks[0].text.text, "Right edited body");

        let mut history = super::super::history::History::new(left, 32)?;
        let mut core = crate::editor::core::Core::new(merged);
        core.checkpoint(crate::editor::core::EditKind::Other);
        core.doc.blocks[0].text = RichText::plain("Temporary body change");
        add(&mut core.doc, "another", "left", 3, Change::Reply { text: "Surviving undo".into() });
        history.save(&core, 32)?;
        assert!(history.apply(false)?);
        let undone = render(&history.doc)?;
        assert_eq!(undone.blocks[0].text.text, "Right edited body");
        assert_eq!(undone.theme, Some(crate::model::DocumentTheme::Obsidian));
        assert_eq!(threads(&undone.fei_comments)[0].messages.last().unwrap().text, "Surviving undo");
        Ok(())
    }

    #[test]
    fn attachment_preview_layout_survives_replica_merge_and_reopen() -> Result<()> {
        use crate::model::{Align, FilePreviewLayout};
        let initial = fixture(r#"<title>Attachment layout</title><p>Original text</p><figure view-type="Preview"><source path="assets/files/portrait.mp4" name="portrait.mp4"/></figure>"#)?;
        let snapshot = seed(&initial)?;
        let left = open(&snapshot)?;
        let right = open(&snapshot)?;
        let mut core = crate::editor::core::Core::new(render(&left)?);
        let layout = FilePreviewLayout { width: Some(280), height: Some(295), align: Some(Align::Right) };
        let id = core.doc.blocks[1].id;
        assert!(core.set_file_preview_layout(id, layout));
        let update = edit(&left, 12, &core.doc)?.context("Missing attachment layout update")?;
        let mut remote = render(&right)?;
        remote.blocks[0].text = RichText::plain("Independent remote edit");
        let text_update = edit(&right, 19, &remote)?.context("Missing remote text update")?;
        left.import(&text_update)?;
        right.import(&update)?;
        let merged = render(&left)?;
        assert_eq!(merged, render(&right)?);
        assert_eq!(merged.blocks[0].text.text, "Independent remote edit");
        assert!(matches!(&merged.blocks[1].kind, BlockKind::File(file) if file.preview == layout));
        let reopened = render(&open(&left.export(ExportMode::Snapshot)?)?)?;
        assert_eq!(reopened, merged);
        let xml = docxml::serialize(&reopened);
        assert!(xml.contains(r#"preview-width="280" preview-height="295" preview-align="right""#));
        assert!(crate::markdown::export(&reopened, &crate::markdown::Options { in_place: true, ..Default::default() }).text.contains("assets/files/portrait.mp4"));
        assert_eq!(local_assets(&reopened), HashSet::from(["assets/files/portrait.mp4".into()]));
        Ok(())
    }

    #[test]
    fn independent_seed_replicas_merge_single_character_changes() -> Result<()> {
        let xml = "<title>测试</title><p>海盐<strong>蓝鲸</strong>天空</p>";
        let left = open(&seed(&fixture(xml)?)?)?;
        let right = open(&seed(&fixture(xml)?)?)?;
        let mut a = render(&left)?;
        let mut b = render(&right)?;
        a.blocks[0].text.replace(0..3, &RichText::plain("岩"));
        let from = b.blocks[0].text.text.find('天').unwrap();
        b.blocks[0].text.replace(from..from + 3, &RichText::plain("晴"));
        let a_update = edit(&left, 12, &a)?.context("left update")?;
        let b_update = edit(&right, 19, &b)?.context("right update")?;
        left.import(&b_update)?;
        right.import(&a_update)?;
        let a = render(&left)?;
        assert_eq!(a, render(&right)?);
        assert_eq!(a.blocks[0].text.text, "岩盐蓝鲸晴空");
        assert!(docxml::serialize(&a).contains("<b>蓝鲸</b>"));
        Ok(())
    }

    #[test]
    fn selection_follows_its_text_through_a_remote_insert_and_block_move() -> Result<()> {
        let initial = fixture("<title>计划</title><p>开头🙂保留结尾</p><p>另一段</p>")?;
        let block = initial.blocks[0].id;
        let snapshot = seed(&initial)?;
        let local = open(&snapshot)?;
        let remote = open(&snapshot)?;
        let start = anchor(&local, Pos::new(block, "开头🙂".len())).context("selection start")?;
        let end = anchor(&local, Pos::new(block, "开头🙂保留".len())).context("selection end")?;
        let title = anchor(&local, Pos::new(TITLE, "计".len())).context("title cursor")?;
        let mut updated = initial;
        updated.title.replace(0..0, &RichText::plain("新"));
        updated.blocks[0].text.replace(0..0, &RichText::plain("新增👩‍💻"));
        updated.blocks.swap(0, 1);
        local.import(&edit(&remote, 19, &updated)?.context("remote edit")?)?;
        let start = resolve(&local, block, &start).context("resolved start")?;
        let end = resolve(&local, block, &end).context("resolved end")?;
        assert_eq!(resolve(&local, TITLE, &title), Some(Pos::new(TITLE, "新计".len())));
        let merged = render(&local)?;
        assert_eq!(merged.blocks[1].id, block);
        assert_eq!(&merged.blocks[1].text.text[start.offset..end.offset], "保留");
        Ok(())
    }

    #[test]
    fn cursor_survives_removal_of_its_character() -> Result<()> {
        let initial = fixture("<p>甲🙂乙</p>")?;
        let block = initial.blocks[0].id;
        let snapshot = seed(&initial)?;
        let local = open(&snapshot)?;
        let remote = open(&snapshot)?;
        let cursor = anchor(&local, Pos::new(block, "甲".len())).context("cursor")?;
        let mut updated = initial;
        updated.blocks[0].text.replace("甲".len().."甲🙂".len(), &RichText::default());
        local.import(&edit(&remote, 19, &updated)?.context("remote edit")?)?;
        assert_eq!(resolve(&local, block, &cursor), Some(Pos::new(block, "甲".len())));
        Ok(())
    }

    #[test]
    fn move_insert_delete_and_text_edits_converge() -> Result<()> {
        let initial = fixture("<p>原段落</p><p>删除我</p><blockquote><p>引用</p></blockquote>")?;
        let id = initial.blocks[0].id;
        let state = seed(&initial)?;
        let left = open(&state)?;
        let right = open(&state)?;
        let mut a = initial.clone();
        let moved = a.blocks.remove(0);
        a.blocks.remove(0);
        a.blocks[0].children.push(moved);
        a.blocks.push(Block::text("回车后的新段"));
        let mut b = initial;
        b.blocks[0].text.replace(0..3, &RichText::plain("新"));
        let a_update = edit(&left, 12, &a)?.context("left update")?;
        let b_update = edit(&right, 19, &b)?.context("right update")?;
        left.import(&b_update)?;
        right.import(&a_update)?;
        let doc = render(&left)?;
        assert_eq!(doc, render(&right)?);
        assert_eq!(doc.blocks.len(), 2);
        assert_eq!(doc.blocks[0].children[1].id, id);
        assert_eq!(doc.blocks[0].children[1].text.text, "新段落");
        assert_eq!(doc.blocks[1].text.text, "回车后的新段");
        Ok(())
    }

    #[test]
    fn undo_resurrects_same_block_with_its_text() -> Result<()> {
        let initial = fixture("<p>一</p><p>二</p>")?;
        let loro = open(&seed(&initial)?)?;
        let mut removed = initial.clone();
        removed.blocks.remove(0);
        edit(&loro, 12, &removed)?;
        assert_eq!(render(&loro)?, removed);
        edit(&loro, 12, &initial)?;
        assert_eq!(render(&loro)?, initial);
        Ok(())
    }

    #[test]
    fn inline_objects_and_complex_blocks_round_trip() -> Result<()> {
        let xml = include_str!("../../crates/core/tests/fixtures/all-blocks.xml");
        let initial = fixture(xml)?;
        let loro = open(&seed(&initial)?)?;
        assert_eq!(docxml::serialize(&render(&loro)?), docxml::serialize(&initial));
        Ok(())
    }

    #[test]
    fn owned_table_remains_in_its_parent_and_merges_offline_cell_edits() -> Result<()> {
        use crate::table::{Base, TableRef, Value, document};
        let src = document::inline_source(&Base::blank(123), None)?;
        let mut host = fixture("<p>Before</p><p>After</p>")?;
        host.blocks.insert(1, Block::new(BlockKind::DataTable(TableRef::new(src)), RichText::default()));
        let wire = docxml::serialize(&host);
        let parsed = docxml::parse(&wire)?;
        assert_eq!(docxml::serialize(&parsed), wire);
        assert!(!document::is_database(&parsed));
        let snap = seed(&host)?;
        let a = open(&snap)?;
        let b = open(&snap)?;
        let change = |replica: &LoroDoc, peer, row: usize, text: &str| -> Result<Vec<u8>> {
            let mut doc = render(replica)?;
            let BlockKind::DataTable(r) = &mut doc.blocks[1].kind else { unreachable!() };
            let mut base = document::inline_base(&r.src)?;
            let t = &mut base.tables[0];
            t.records[row].set(t.fields[0].id, Value::Text(text.into()));
            r.src = document::inline_source(&base, Some(&r.src))?;
            edit(replica, peer, &doc)?.context("cell update")
        };
        let au = change(&a, 11, 0, "first")?;
        let bu = change(&b, 12, 1, "second")?;
        a.import(&bu)?;
        b.import(&au)?;
        let restored = render(&open(&a.export(ExportMode::Snapshot)?)?)?;
        assert_eq!(restored, render(&b)?);
        assert_eq!(restored.blocks.len(), 3);
        let BlockKind::DataTable(r) = &restored.blocks[1].kind else { unreachable!() };
        let base = document::inline_base(&r.src)?;
        let t = &base.tables[0];
        assert_eq!(t.records[0].get(t.fields[0].id), &Value::Text("first".into()));
        assert_eq!(t.records[1].get(t.fields[0].id), &Value::Text("second".into()));
        Ok(())
    }

    #[test]
    fn board_scene_and_independent_paragraph_edits_merge_without_losing_assets() -> Result<()> {
        let mut board = crate::whiteboard::Board::from_file(include_str!("../../crates/core/tests/fixtures/board/all-elements.excalidraw"))?;
        let file = board.files.get_mut("file1").unwrap();
        file.data_url = None;
        file.path = Some("assets/boards/synthetic.png".into());
        let mut initial = crate::whiteboard::file_doc(board, "Board sync");
        initial.blocks.push(Block::text("Original paragraph"));
        assign_seed_ids(&mut initial);
        let left = open(&seed(&initial)?)?;
        let right = open(&seed(&initial)?)?;
        let mut a = render(&left)?;
        let mut b = render(&right)?;
        let BlockKind::Board(scene) = &mut a.blocks[0].kind else { unreachable!() };
        std::sync::Arc::make_mut(scene).elements[0].x += 37.;
        let expected = scene.scene_json();
        b.blocks[1].text = RichText::plain("Edited on another device");
        let au = edit(&left, 12, &a)?.context("board update")?;
        let bu = edit(&right, 13, &b)?.context("paragraph update")?;
        left.import(&bu)?;
        right.import(&au)?;
        let merged = render(&left)?;
        assert_eq!(crate::whiteboard::board_of(&merged).unwrap().scene_json(), expected);
        assert_eq!(merged.blocks[1].text.text, "Edited on another device");
        assert!(local_assets(&merged).contains("assets/boards/synthetic.png"));
        assert_eq!(merged, render(&right)?);
        Ok(())
    }
}

#[cfg(test)]
mod author_highlights_tests {
    use super::*;
    use crate::{block_authors::{BlockAuthors, Identity, Span, checkpoint}, model::Block};

    #[test]
    fn author_highlights_cover_block_types_and_keep_cell_authorship_when_moved() -> Result<()> {
        let graph = configured();
        let mut body = crate::docxml::parse(include_str!("author_highlights_fixture.xml"))?;
        assert!(body.blocks.iter().any(|block| matches!(&block.kind, BlockKind::Board(board) if board.elements.len() == 2)));
        body.title = RichText::plain("周末市集");
        let a = Identity { id: "a".repeat(32), name: Some("林夏".into()), owner: true };
        let b = Identity { id: "b".repeat(32), name: Some("周宁".into()), owner: false };
        let first = edit(&graph, 71, &body)?.and_then(|bytes| Span::original(&bytes, a))
            .context("New tables must keep their author's update interval")?;
        let mut table_id = None;
        let mut inline_id = None;
        body.for_each_block(|block| {
            if matches!(block.kind, BlockKind::Table(_)) { table_id = Some(block.id); }
            if block.text.runs.iter().filter(|run| run.marks.inline.is_some()).count() == 6 {
                inline_id = Some(block.id);
            }
        });
        let table_id = table_id.context("Fixture table")?;
        let inline_id = inline_id.context("Fixture inline objects")?;
        let table_block = body.blocks.iter_mut().find(|block| block.id == table_id).context("Fixture table block")?;
        let BlockKind::Table(table) = &mut table_block.kind else { unreachable!() };
        let cell_id = table.rows[1][1].blocks[0].id;
        let attachment = table.rows[1][1].blocks.pop().context("Fixture cell attachment")?;
        let attachment_id = attachment.id;
        assert!(matches!(attachment.kind, BlockKind::File(_)));
        table.rows[1][1].blocks[0].text = RichText::plain("早班 · 周宁接班");
        table.rows[1][0].blocks.push(attachment);
        let moved = body.blocks.remove(2);
        body.blocks.push(moved);
        let second = edit(&graph, 72, &body)?.and_then(|bytes| Span::original(&bytes, b))
            .context("Expected second author interval")?;

        // Verify the document obtained from sync, including merged cells and
        // content which is stored separately from the document tree.
        let projected = render(&graph)?;
        let marks = block_authors(&graph, &projected, vec![first, second], None);
        assert!(matches!(&marks[&TITLE], BlockAuthors::Text(p) if p.authors[0].name.as_deref() == Some("林夏")));
        assert!(matches!(&marks[&inline_id], BlockAuthors::Text(p)
            if p.text.matches('\u{fffc}').count() == 6 && p.marks == vec![(0..p.text.len(), 0)]));
        assert!(matches!(&marks[&cell_id], BlockAuthors::Text(p)
            if p.authors.iter().map(|author| author.name.as_deref()).eq([Some("林夏"), Some("周宁")])));
        assert!(matches!(&marks[&attachment_id], BlockAuthors::Insertion { author, .. }
            if author.name.as_deref() == Some("林夏")));
        projected.for_each_block(|block| {
            if block.kind.has_text() && block.text.is_empty() { return; }
            let entry = marks.get(&block.id).unwrap_or_else(|| panic!("Missing attribution for {:?}", block.kind));
            if !block.kind.has_text() {
                assert!(matches!(entry, BlockAuthors::Insertion { author, .. } if author.name.as_deref() == Some("林夏")));
            }
        });
        let legacy = open(&seed(&body)?)?;
        assert!(block_authors(&legacy, &body, vec![], None).is_empty());
        Ok(())
    }

    #[test]
    fn author_highlights_follow_surviving_characters_through_split_join_and_compaction() -> Result<()> {
        let graph = configured();
        let block = Block::text("草稿🙂");
        let head = block.id;
        let mut body = Document { blocks: vec![block], ..Default::default() };
        let author = |n: &str| Identity { id: n.repeat(32), name: Some(format!("Editor {n}")), owner: n == "a" };
        let a = edit(&graph, 71, &body)?.context("Missing initial edit")?;
        body.blocks[0].text = RichText::plain("草稿🙂追加");
        let b = edit(&graph, 72, &body)?.context("Missing second edit")?;
        let spans = vec![Span::original(&a, author("a")).context("Missing first author")?,
            Span::original(&b, author("b")).context("Missing second author")?];
        let read = |body: &Document| block_authors(&graph, body, spans.clone(), None);
        let cut = "草稿🙂".len();
        let view = read(&body);
        let BlockAuthors::Text(marked) = &view[&head] else { panic!("Expected paragraph attribution"); };
        assert_eq!(marked.marks, vec![(0..cut, 0), (cut..body.blocks[0].text.len(), 1)]);
        assert_ne!(marked.authors[0].color(), marked.authors[1].color());
        assert_eq!(marked.authors[0].name.as_deref(), Some("Editor a"));

        body.blocks[0].text = RichText::plain("草稿🙂");
        body.blocks.push(Block::text("追加"));
        let tail = body.blocks[1].id;
        edit_with_transfer(&graph, 73, &body, Some(CloudTransfer::Split { at: Pos::new(head, cut), tail }))?;
        let split = read(&body);
        let BlockAuthors::Text(marked) = &split[&tail] else { panic!("Expected split paragraph attribution"); };
        assert_eq!(marked.authors[0].name.as_deref(), Some("Editor b"));

        body.blocks.pop();
        body.blocks[0].text = RichText::plain("草稿🙂追加");
        edit_with_transfer(&graph, 73, &body, Some(CloudTransfer::Join { head, tail }))?;
        let bytes = graph.export(ExportMode::Snapshot)?;
        assert!(Span::original(&bytes, author("a")).is_none(), "A snapshot has no single editor");
        assert!(checkpoint(&bytes, spans.clone(), author("b")).is_empty(), "Only an owner checkpoint can carry attribution");
        let compacted = checkpoint(&bytes, spans.clone(), author("a"));
        assert!(block_authors(&open(&bytes)?, &body, compacted, None) == read(&body));
        body.blocks[0].text = RichText::plain("不同的本地内容");
        assert!(read(&body).is_empty(), "A stale projection cannot annotate different text");
        Ok(())
    }
}


#[cfg(test)]
mod import_recovery_tests {
    use super::*;
    use loro::{ExportMode, IdSpan};

    fn sample_history() -> (LoroDoc, Vec<u8>, Vec<u8>) {
        let doc = LoroDoc::new();
        doc.set_peer_id(10).unwrap();
        doc.get_text("t").insert(0, "hello").unwrap();
        doc.commit();
        let after_hello = doc.oplog_vv();
        doc.get_text("t").insert(5, " world").unwrap();
        doc.commit();
        let end = *doc.oplog_vv().get(&10).unwrap();
        let prefix = doc.export(ExportMode::updates_in_range(&[IdSpan::new(10, 0, 5)])).unwrap();
        let gap = doc.export(ExportMode::updates_in_range(&[IdSpan::new(10, 7, end)])).unwrap();
        let _ = after_hello;
        (doc, prefix, gap)
    }

    #[test]
    fn peer_counter_gap_is_detected_before_loro_import() {
        let (_doc, prefix, gap) = sample_history();
        let local = configured();
        local.import(&prefix).unwrap();
        assert!(import_has_peer_counter_gap(&local, &[gap]));
        assert!(!import_has_peer_counter_gap(&local, &[prefix]));
    }

    #[test]
    fn recoverable_import_parks_gap_without_poisoning_candidate() {
        let (_doc, prefix, gap) = sample_history();
        let local = configured();
        local.import(&prefix).unwrap();
        let before = local.oplog_vv();
        let (candidate, status) = import_batch_recoverable(local, &[gap]).expect("gap must not panic");
        assert!(status.pending.is_some(), "gapped updates must surface as pending");
        assert_eq!(candidate.oplog_vv(), before, "candidate VV stays unchanged when parked");
    }

    #[test]
    fn recoverable_import_applies_continuous_updates() {
        let (doc, _prefix, _gap) = sample_history();
        let all = doc.export(ExportMode::all_updates()).unwrap();
        let (candidate, status) = import_batch_recoverable(configured(), &[all]).unwrap();
        assert!(status.pending.is_none());
        assert_eq!(candidate.get_text("t").to_string(), "hello world");
    }

    #[test]
    fn snapshots_are_ordered_before_updates() {
        let (doc, prefix, _gap) = sample_history();
        let snap = doc.export(ExportMode::Snapshot).unwrap();
        let ordered = order_import_blobs(&[prefix.clone(), snap.clone()]);
        assert_eq!(ordered[0], snap);
        assert_eq!(ordered[1], prefix);
    }
}

#[cfg(test)]
#[path = "content/granular_tests.rs"] mod granular_tests;
