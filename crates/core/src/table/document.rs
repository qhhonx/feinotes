//! A database in the block-backed product library. Each independently editable
//! object has its own stable block. Legacy XML readers preserve these elements.
use super::{Base, Field, Record, Table, Value, View};
use crate::model::{Block, BlockKind, Document, RichText};
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

pub const TAG: &str = "fei-database-v1";

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub enum Part {
    Schema(u64, String, u64),
    Field(u64, Field),
    View(u64, View),
    Row(u64, Record),
    Cell(u64, u64, u64, Value),
}

impl Part {
    fn key(&self) -> (u8, u64, u64, u64) {
        match self {
            Self::Schema(t, ..) => (0, *t, 0, 0),
            Self::Field(t, f) => (1, *t, f.id, 0),
            Self::View(t, v) => (2, *t, v.id, 0),
            Self::Row(t, r) => (3, *t, r.id, 0),
            Self::Cell(t, r, f, _) => (4, *t, *r, *f),
        }
    }

    pub fn read(block: &Block) -> Result<Self> {
        let BlockKind::Raw { tag, xml } = &block.kind else { anyhow::bail!("Unexpected database content") };
        ensure!(tag == TAG && block.children.is_empty(), "Unsupported database version");
        Self::from_xml(xml)
    }

    fn from_xml(xml: &str) -> Result<Self> {
        let data = xml.strip_prefix("<fei-database-v1>").and_then(|s| s.strip_suffix("</fei-database-v1>"))
            .context("Invalid database element")?;
        Self::unpack(data)
    }

    pub fn unpack(data: &str) -> Result<Self> { Ok(serde_json::from_slice(&STANDARD.decode(data)?)?) }

    pub fn pack(&self) -> Result<String> {
        // Views contain unordered sets. Peers reconstructing the same view
        // must produce identical XML and inline sources after a merge.
        if let Self::View(_, view) = self && (view.opts.hidden.len() > 1 || view.opts.folded.len() > 1) {
            let mut value = serde_json::to_value(self)?;
            let opts = &mut value["View"][1]["opts"];
            for key in ["hidden", "folded"] {
                if let Some(items) = opts[key].as_array_mut() { items.sort_by_cached_key(serde_json::Value::to_string); }
            }
            return Ok(STANDARD.encode(serde_json::to_vec(&value)?));
        }
        Ok(STANDARD.encode(serde_json::to_vec(self)?))
    }

    pub fn block(&self) -> Result<Block> {
        let data = self.pack()?;
        Ok(Block::new(BlockKind::Raw { tag: TAG.into(), xml: format!("<{TAG}>{data}</{TAG}>") }, RichText::default()))
    }
}

/// Visit file references without changing block identities or re-encoding untouched cells.
/// Returning a replacement is used by import/export. A read-only visitor returns None.
pub(crate) fn map_file_sources(kind: &BlockKind, f: &mut dyn FnMut(&str) -> Option<String>) -> Option<BlockKind> {
    fn rewrite(payload: &str, f: &mut dyn FnMut(&str) -> Option<String>) -> Option<String> {
        let mut part: Part = serde_json::from_slice(&STANDARD.decode(payload).ok()?).ok()?;
        let mut changed = false;
        let mut visit = |value: &mut Value| {
            if let Value::Files(files) = value {
                for file in files {
                    if let Some(path) = f(&file.path) && path != file.path { file.path = path; changed = true; }
                }
            }
        };
        match &mut part {
            Part::Cell(_, _, _, value) => visit(value),
            Part::Row(_, row) => row.cells.values_mut().for_each(visit),
            _ => return None,
        }
        if !changed { return None; }
        Some(STANDARD.encode(serde_json::to_vec(&part).ok()?))
    }
    match kind {
        BlockKind::Raw { tag, xml } if tag == TAG => {
            let payload = xml.strip_prefix("<fei-database-v1>")?.strip_suffix("</fei-database-v1>")?;
            rewrite(payload, f).map(|new| BlockKind::Raw { tag: tag.clone(), xml: format!("<{TAG}>{new}</{TAG}>") })
        }
        BlockKind::DataTable(table) if table.src.starts_with(INLINE) => {
            let mut parts = unpack_inline(&table.src).ok()?;
            let mut changed = false;
            for (_, payload) in &mut parts {
                if let Some(new) = rewrite(payload, f) { *payload = new; changed = true; }
            }
            if !changed { return None; }
            let mut table = table.clone();
            table.src = pack_inline(&parts).ok()?;
            Some(BlockKind::DataTable(table))
        }
        _ => None,
    }
}

pub fn is_database(doc: &Document) -> bool {
    doc.blocks.iter().any(|b| matches!(&b.kind, BlockKind::Raw { tag, .. } if tag.starts_with("fei-database-")))
}

/// Keep both block identity and exact bytes for unchanged values, including
/// unordered view settings. Materialize empty cells too, so two offline writers
/// filling the same empty slot address the same existing Loro object.
pub fn encode(base: &Base, previous: Option<&Document>, title: &str) -> Result<Document> {
    ensure!(!base.tables.is_empty(), "Database has no tables");
    let mut old = HashMap::new();
    if let Some(doc) = previous {
        for b in &doc.blocks {
            let p = Part::read(b)?;
            ensure!(old.insert(p.key(), (p, b)).is_none(), "Duplicate database identity");
        }
    }
    // Concurrently adding a column and a row leaves their intersecting cell
    // unmaterialized. Both replicas must later assign that slot the same id.
    let salt = previous.and_then(|d| d.blocks.first()).map(|b| b.id.0);
    let mut block_ids = std::collections::HashSet::new();
    let mut blocks = Vec::new();
    let mut push = |p: Part| -> Result<()> {
        let block = match old.remove(&p.key()) {
            Some((before, b)) if before == p => b.clone(),
            Some((_, b)) => Block { id: b.id, ..p.block()? },
            None => {
                let mut block = p.block()?;
                if let (Some(seed), Part::Cell(table, row, field, _)) = (salt, &p) {
                    let mut hash = 0xcbf29ce484222325_u64;
                    for byte in [seed, *table, *row, *field].into_iter().flat_map(u64::to_le_bytes) {
                        hash = (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3);
                    }
                    block.id = crate::model::BlockId((hash & 0x3fff_ffff_ffff_ffff) | (1 << 62));
                }
                block
            }
        };
        ensure!(block_ids.insert(block.id), "Duplicate database block identity");
        blocks.push(block);
        Ok(())
    };
    for t in &base.tables {
        push(Part::Schema(t.id, t.name.clone(), t.next_auto))?;
        for field in &t.fields { push(Part::Field(t.id, field.clone()))?; }
        for view in &t.views { push(Part::View(t.id, view.clone()))?; }
        for r in &t.records {
            push(Part::Row(t.id, Record { cells: HashMap::new(), ..r.clone() }))?;
            for f in t.fields.iter().filter(|f| !f.ty.computed()) {
                push(Part::Cell(t.id, r.id, f.id, r.get(f.id).clone()))?;
            }
        }
    }
    Ok(Document { title: RichText::plain(title), blocks, ..previous.cloned().unwrap_or_default() })
}

pub fn decode(doc: &Document) -> Result<Base> {
    let mut base = Base::default();
    let mut parts = Vec::with_capacity(doc.blocks.len());
    let mut seen = std::collections::HashSet::new();
    for b in &doc.blocks {
        let p = Part::read(b)?;
        ensure!(seen.insert(p.key()), "Duplicate database identity");
        if let Part::Schema(id, name, next_auto) = &p {
            base.tables.push(Table { id: *id, name: name.clone(), next_auto: *next_auto, ..Table::default() });
        }
        parts.push(p);
    }
    ensure!(!base.tables.is_empty(), "Missing database schema");
    let mut cells = Vec::new();
    let mut rows = HashMap::new();
    for p in parts {
        let Some(t) = base.table_mut(p.key().1) else { continue };
        match p {
            Part::Schema(..) => (),
            Part::View(_, v) => t.views.push(v),
            Part::Field(_, f) => t.fields.push(f),
            Part::Row(_, r) => { rows.insert((t.id, r.id), t.records.len()); t.records.push(r); }
            Part::Cell(_, r, f, val) => cells.push((t.id, r, f, val)),
        }
    }
    for (id, r, f, val) in cells {
        let t = base.table_mut(id).unwrap();
        let Some(row) = rows.get(&(id, r)) else { continue };
        if t.field(f).is_none() { continue; }
        t.records[*row].set(f, val);
    }
    for t in &mut base.tables {
        ensure!(!t.fields.is_empty() && !t.views.is_empty(), "Incomplete database schema");
        t.next_auto = t.next_auto.max(t.records.iter().map(|r| r.auto.saturating_add(1)).max().unwrap_or(1));
    }
    restore_link_mirrors(&mut base);
    Ok(super::Doc::new(base).base)
}

// Both ends are editable and the editor writes both in one transaction. Two
// offline assignments of the same single link can nevertheless leave the
// losing target with a backlink. Rebuild just reciprocal mirror fields from
// their authoritative end before calculating lookups and rollups.
fn restore_link_mirrors(base: &mut Base) {
    let mut pairs = Vec::new();
    for t in &base.tables {
        for f in &t.fields {
            let (Some(target), Some(back)) = (f.opts.link_table, f.opts.back) else { continue };
            let Some(reverse) = base.table(target).and_then(|t| t.field(back)) else { continue };
            if f.ty != super::FieldType::Link || reverse.ty != super::FieldType::Link
                || reverse.opts.link_table != Some(t.id) || reverse.opts.back != Some(f.id) { continue; }
            // Prefer the single end. Otherwise pick the same end on every peer.
            if (f.opts.single, t.id, f.id) > (reverse.opts.single, target, back) {
                pairs.push((t.id, f.id, f.opts.single, target, back, reverse.opts.single));
            }
        }
    }
    for (source, field, single, target, back, reverse_single) in pairs {
        let source_ids: HashSet<_> = base.table(source).unwrap().records.iter().map(|r| r.id).collect();
        let mut expected: HashMap<u64, Vec<u64>> = HashMap::new();
        for row in &mut base.table_mut(source).unwrap().records {
            let Some(Value::Links(links)) = row.cells.get_mut(&field) else { continue };
            if single && links.len() > 1 { links.drain(..links.len()-1); }
            for id in links { expected.entry(*id).or_default().push(row.id); }
        }
        let mut displaced = HashSet::new();
        for row in &mut base.table_mut(target).unwrap().records {
            let mut wanted = expected.remove(&row.id).unwrap_or_default();
            let existing = match row.get(back) { Value::Links(ids) => ids.as_slice(), _ => &[] };
            if reverse_single && wanted.len() > 1 {
                let winner = existing.iter().find(|id| wanted.contains(id)).copied().unwrap_or_else(|| *wanted.iter().min().unwrap());
                wanted.retain(|id| {
                    if *id == winner { true } else { displaced.insert(*id); false }
                });
            }
            let mut missing: HashSet<_> = wanted.iter().copied().collect();
            // Keep a reference whose target has not arrived on this page yet.
            let mut ordered: Vec<_> = existing.iter().copied().filter(|id| !source_ids.contains(id) || missing.remove(id)).collect();
            ordered.extend(wanted.into_iter().filter(|id| missing.remove(id)));
            if ordered != existing { row.set(back, Value::Links(ordered).normal()); }
        }
        if !displaced.is_empty() {
            for row in &mut base.table_mut(source).unwrap().records {
                if displaced.contains(&row.id) { row.set(field, Value::Empty); }
            }
        }
    }
}

/// An inline table is carried by its host block, including in older XML readers
/// that understand datatable references but cannot render this source scheme.
pub const INLINE: &str = "fei-inline-table-v1:";
pub type InlineParts = Vec<(u64, String)>;

pub fn pack_inline(parts: &InlineParts) -> Result<String> {
    Ok(format!("{INLINE}{}", STANDARD.encode(serde_json::to_vec(parts)?)))
}

pub fn unpack_inline(src: &str) -> Result<InlineParts> {
    let parts: InlineParts = serde_json::from_slice(&STANDARD.decode(src.strip_prefix(INLINE).context("Expected inline table")?)?)?;
    let mut ids = std::collections::HashSet::new();
    ensure!(!parts.is_empty() && parts.iter().all(|(id, _)| *id > 0 && *id <= i64::MAX as u64 && ids.insert(*id)), "Invalid inline table identities");
    Ok(parts)
}

fn inline_document(src: &str) -> Result<Document> {
    let blocks = unpack_inline(src)?.into_iter().map(|(id, content)| Block {
        id: crate::model::BlockId(id),
        ..Block::new(BlockKind::Raw { tag: TAG.into(), xml: format!("<{TAG}>{content}</{TAG}>") }, RichText::default())
    }).collect();
    Ok(Document { blocks, ..Default::default() })
}

pub fn inline_base(src: &str) -> Result<Base> { decode(&inline_document(src)?) }

pub fn inline_source(base: &Base, previous: Option<&str>) -> Result<String> {
    let old = previous.map(inline_document).transpose()?;
    let doc = encode(base, old.as_ref(), "")?;
    let parts = doc.blocks.into_iter().map(|b| {
        let BlockKind::Raw { xml, .. } = b.kind else { unreachable!() };
        (b.id.0, xml["<fei-database-v1>".len()..xml.len() - "</fei-database-v1>".len()].to_owned())
    }).collect();
    pack_inline(&parts)
}

/// Open the Quiet.md 0.2.0 reading-list template using the same importer as an
/// external database. The temporary file is private and never becomes library state.
#[cfg(not(target_family = "wasm"))]
pub fn reading_list() -> Result<Base> {
    use std::io::Write;
    let path = std::env::temp_dir().join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let mut file = std::fs::File::create_new(&path)?;
    let result = (|| {
        file.write_all(include_bytes!("../../tests/fixtures/database/reading-list.sqlite"))?;
        drop(file);
        super::sqlite::load(&path)
    })();
    let _ = std::fs::remove_file(path);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_attachments_follow_document_asset_rewrites() -> Result<()> {
        use crate::table::{Attachment, TableRef};
        let mut base = reading_list()?;
        let table = &mut base.tables[0];
        let field = table.field_named("附件").unwrap().id;
        let before = ".assets/touch-test.pdf";
        let after = ".assets/imported.pdf";
        table.records[0].cells.insert(field, Value::Files(vec![Attachment {
            path: before.into(), name: "Receipt.pdf".into()
        }]));
        let inline = BlockKind::DataTable(TableRef::new(inline_source(&base, None)?));
        let embedded = Document { blocks: vec![Block::new(inline, RichText::default())], ..Default::default() };
        for mut doc in [encode(&base, None, "Database")?, embedded] {
            assert!(doc.asset_sources().iter().any(|s| s == before));
            let ids: Vec<_> = doc.blocks.iter().map(|b| b.id).collect();
            doc.map_sources(|path| (path == before).then(|| after.to_owned()));
            assert_eq!(doc.blocks.iter().map(|b| b.id).collect::<Vec<_>>(), ids);
            assert!(!doc.asset_sources().iter().any(|s| s == before));
            assert!(doc.asset_sources().iter().any(|s| s == after));
            let data = match &doc.blocks[0].kind {
                BlockKind::DataTable(t) => inline_base(&t.src)?,
                _ => decode(&doc)?,
            };
            let Value::Files(files) = data.tables[0].records[0].get(field) else { panic!("Missing files") };
            assert_eq!(files[0].path, after);
            assert_eq!(files[0].name, "Receipt.pdf");
        }
        Ok(())
    }

    #[test]
    fn missing_intersection_gets_one_identity_on_both_replicas() -> Result<()> {
        let base = reading_list()?;
        let original = encode(&base, None, "QA")?;
        let mut partial = original.clone();
        let pos = partial.blocks.iter().position(|b| matches!(Part::read(b), Ok(Part::Cell(..)))).unwrap();
        partial.blocks.remove(pos);
        let a = encode(&base, Some(&partial), "QA")?;
        let b = encode(&base, Some(&partial), "QA")?;
        assert_eq!(a, b);
        assert_eq!(decode(&a)?.tables[0].records.len(),20);
        Ok(())
    }

    #[test]
    fn linked_records_survive_product_document_and_xml_round_trip() -> Result<()> {
        let base = super::super::sample::demo(1);
        let doc = encode(&base, None, "Relations")?;
        let wire = crate::docxml::serialize(&doc);
        let restored = decode(&crate::docxml::parse(&wire)?)?;
        for t in &base.tables {
            let result = restored.table(t.id).unwrap();
            for f in t.fields.iter().filter(|f| f.ty == super::super::FieldType::Link) {
                assert!(result.field(f.id) == Some(f));
                for r in &t.records { assert_eq!(result.record(r.id).unwrap().get(f.id), r.get(f.id)); }
            }
        }
        Ok(())
    }
}
