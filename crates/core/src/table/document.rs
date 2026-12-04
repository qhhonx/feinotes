//! A database in the block-backed product library. Each independently editable
//! object has its own stable block. Legacy XML readers preserve these elements.
use super::{Base, Field, Record, Table, Value, View};
use crate::model::{Block, BlockKind, Document, RichText};
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

const TAG: &str = "fei-database-v1";

#[derive(Clone, PartialEq, Serialize, Deserialize)]
enum Part {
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

    fn read(block: &Block) -> Result<Self> {
        let BlockKind::Raw { tag, xml } = &block.kind else { anyhow::bail!("Unexpected database content") };
        ensure!(tag == TAG && block.children.is_empty(), "Unsupported database version");
        let data = xml.strip_prefix("<fei-database-v1>").and_then(|s| s.strip_suffix("</fei-database-v1>"))
            .context("Invalid database element")?;
        Ok(serde_json::from_slice(&STANDARD.decode(data)?)?)
    }

    fn block(&self) -> Result<Block> {
        let data = STANDARD.encode(serde_json::to_vec(self)?);
        Ok(Block::new(BlockKind::Raw { tag: TAG.into(), xml: format!("<{TAG}>{data}</{TAG}>") }, RichText::default()))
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
    Ok(super::Doc::new(base).base)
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
