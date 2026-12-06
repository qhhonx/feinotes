//! Document comments are kept independently of body edits and Markdown export.
use crate::{editor::core::{Core, Pos, TITLE}, model::{Block, BlockId, CellRange, Document, Table}};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, ops::Range};

pub type Comments = BTreeMap<String, CommentEvent>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommentEvent {
    pub thread: String,
    pub order: u64,
    pub time: u64,
    pub author: String,
    pub change: Change,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Change {
    Start { anchor: Vec<Anchor>, text: String },
    Reply { text: String },
    Edit { message: String, text: String },
    Delete { message: String },
    Resolve { resolved: bool },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Anchor {
    #[serde(default, skip_serializing_if = "Target::is_text")]
    pub target: Target,
    pub block: BlockId,
    pub start: usize,
    #[serde(default)]
    pub stable: bool,
    #[serde(default)]
    pub checksum: u64,
    pub quote: String,
    pub before: String,
    pub after: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Target {
    #[default]
    Text,
    Block,
    Cells { rows: Vec<Axis>, columns: Vec<Axis> },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Axis { index: usize, id: Option<u64> }

impl Target {
    fn is_text(&self) -> bool { matches!(self, Self::Text) }
}

fn make_axis(range: std::ops::RangeInclusive<usize>, ids: &[u64]) -> Vec<Axis> {
    range.map(|index| Axis { index, id: ids.get(index).copied() }).collect()
}

fn locate_axis(axis: &[Axis], ids: &[u64], len: usize) -> Vec<usize> {
    axis.iter().filter_map(|axis| match axis.id {
        Some(id) => ids.iter().position(|key| *key == id),
        None => (axis.index < len).then_some(axis.index),
    }).collect()
}

impl Anchor {
    pub fn on_block(core: &Core, block: BlockId, quote: String, stable: bool) -> Option<Self> {
        let candidate = core.block(block)?;
        let checksum = if stable { 0 } else { block_signature(candidate) };
        Some(Self { target: Target::Block, block, start: 0, stable, checksum, quote, before: String::new(), after: String::new() })
    }

    pub fn on_cells(core: &Core, block: BlockId, range: CellRange, quote: String, stable: bool) -> Option<Self> {
        let table = core.table(block)?;
        let mut anchor = Self::on_block(core, block, quote, stable)?;
        anchor.target = Target::Cells {
            rows: make_axis(range.top..=range.bottom, &table.axes.rows),
            columns: make_axis(range.left..=range.right, &table.axes.cols),
        };
        Some(anchor)
    }

    pub fn object_block(&self, core: &Core) -> Option<BlockId> {
        if matches!(self.target, Target::Text) { return None; }
        if self.stable { return core.block(self.block).map(|block| block.id); }
        if core.block(self.block).is_some_and(|block| block_signature(block) == self.checksum) { return Some(self.block); }
        let mut found = None;
        let mut ambiguous = false;
        core.doc.for_each_block(|block| {
            if !ambiguous && block_signature(block) == self.checksum { ambiguous = found.replace(block.id).is_some(); }
        });
        if ambiguous { None } else { found }
    }

    pub fn object_cells(&self, table: &Table) -> Option<(Vec<usize>, Vec<usize>)> {
        let Target::Cells { rows, columns } = &self.target else { return None; };
        let rows = locate_axis(rows, &table.axes.rows, table.rows.len());
        let columns = locate_axis(columns, &table.axes.cols, table.ncols());
        (!rows.is_empty() && !columns.is_empty()).then_some((rows, columns))
    }

    pub fn capture(core: &Core, stable: bool) -> Vec<Self> {
        let units = core.units();
        units.iter().filter(|u| u.text).filter_map(|u| {
            let range = core.range_in(u.id, &units)?;
            let text = &core.text_of(u.id)?.text;
            let quote = text.get(range.clone())?;
            if quote.trim().is_empty() { return None; }
            let before = text[..range.start].chars().rev().take(16).collect::<Vec<_>>().into_iter().rev().collect();
            let after = text[range.end..].chars().take(16).collect();
            Some(Self { target: Target::Text, block: u.id, start: range.start, stable, checksum: checksum(text), quote: quote.into(), before, after })
        }).collect()
    }

    pub fn locate(&self, core: &Core) -> Option<(BlockId, Range<usize>)> {
        if !self.target.is_text() || self.quote.is_empty() { return None; }
        if let Some(text) = core.text_of(self.block) {
            let indexed = self.start..self.start.saturating_add(self.quote.len());
            if self.checksum == checksum(&text.text) && text.text.get(indexed.clone()) == Some(self.quote.as_str()) {
                return Some((self.block, indexed));
            }
            let mut matches = text.text.match_indices(&self.quote);
            if let Some((offset, quote)) = matches.next() && matches.next().is_none() && self.stable {
                return Some((self.block, offset..offset + quote.len()));
            }
            let mut contextual = text.text.match_indices(&self.quote).filter(|(offset, quote)| {
                text.text[..*offset].ends_with(&self.before) && text.text[offset + quote.len()..].starts_with(&self.after)
            });
            if let Some((offset, quote)) = contextual.next() && contextual.next().is_none() {
                return Some((self.block, offset..offset + quote.len()));
            }
            // The original block still exists, so never move its thread to a different block.
            if self.stable { return None; }
        }
        if self.stable { return None; }
        // File-backed documents regenerate block IDs when loaded. Reattach only to
        // an unambiguous contextual match, never to a plausible duplicate.
        let mut found = None;
        let mut ambiguous = false;
        let mut visit = |id, text: &str| for (offset, quote) in text.match_indices(&self.quote) {
            if text[..offset].ends_with(&self.before) && text[offset + quote.len()..].starts_with(&self.after) {
                ambiguous |= found.replace((id, offset..offset + quote.len())).is_some();
            }
        };
        visit(TITLE, &core.doc.title.text);
        core.doc.for_each_block(|block| visit(block.id, &block.text.text));
        if ambiguous { None } else { found }
    }

    pub fn position(&self, core: &Core) -> Option<Pos> {
        let (id, range) = self.locate(core)?;
        Some(Pos::new(id, range.start))
    }
}

fn block_signature(block: &Block) -> u64 {
    checksum(&crate::docxml::serialize(&Document { blocks: vec![block.clone()], ..Default::default() }))
}

fn checksum(text: &str) -> u64 {
    text.bytes().fold(0xcbf29ce484222325, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3))
}

#[derive(Clone, Debug)]
pub struct Thread<'a> {
    pub id: &'a str,
    pub anchor: &'a [Anchor],
    pub resolved: bool,
    pub messages: Vec<Message<'a>>,
}

#[derive(Clone, Debug)]
pub struct Message<'a> {
    pub id: &'a str,
    pub author: &'a str,
    pub time: u64,
    pub text: &'a str,
    pub edited: bool,
}

pub fn threads(comments: &Comments) -> Vec<Thread<'_>> {
    let mut sorted: Vec<_> = comments.iter().collect();
    sorted.sort_unstable_by_key(|(id, event)| (event.order, *id));
    let mut threads: Vec<Thread<'_>> = Vec::new();
    let mut indices = BTreeMap::new();
    for (id, event) in sorted {
        let message = |text| Message { id, author: &event.author, time: event.time, text, edited: false };
        match &event.change {
            Change::Start { anchor, text } if event.thread == *id => {
                indices.insert(id.as_str(), threads.len());
                threads.push(Thread { id, anchor, resolved: false, messages: vec![message(text)] });
            }
            change => {
                let Some(&index) = indices.get(event.thread.as_str()) else { continue };
                let thread = &mut threads[index];
                match change {
                    Change::Reply { text } => thread.messages.push(message(text)),
                    Change::Edit { message, text } => {
                        if let Some(item) = thread.messages.iter_mut().find(|m| m.id == message && m.author == event.author) {
                            item.text = text;
                            item.edited = true;
                        }
                    }
                    Change::Delete { message } => {
                        if message == thread.id && thread.messages.first().is_some_and(|m| m.id == message && m.author == event.author) {
                            thread.messages.clear();
                            indices.remove(event.thread.as_str());
                        } else {
                            thread.messages.retain(|m| m.id != message || m.author != event.author);
                        }
                    }
                    Change::Resolve { resolved } => thread.resolved = *resolved,
                    Change::Start { .. } => {}
                }
            }
        }
    }
    threads.retain(|thread| !thread.messages.is_empty());
    threads
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{docxml, editor::core::{EditKind, Selection}, model::Document};

    fn example() -> Core {
        Core::new(docxml::parse("<title>Example</title><p>序号🙂待确认 后文</p><p>第二段</p>").unwrap())
    }

    #[test]
    fn comments_round_trip_without_changing_markdown_or_body_undo() {
        let mut core = example();
        let id = core.doc.blocks[0].id;
        let start = "序号🙂".len();
        core.sel = Selection { anchor: Pos::new(id, start), head: Pos::new(id, start + "待确认".len()) };
        let anchor = Anchor::capture(&core, false);
        assert_eq!(anchor[0].locate(&core), Some((id, start..start+"待确认".len())));
        core.checkpoint(EditKind::Other);
        core.doc.blocks[0].text.text.insert_str(0, "补 ");
        std::sync::Arc::make_mut(&mut core.doc.fei_comments).insert("root".into(), CommentEvent {
            thread: "root".into(), order: 1, time: 1, author: "a".into(),
            change: Change::Start { anchor, text: "<a> & \"b\"\n评论".into() },
        });
        assert!(core.undo());
        let restored = Core::new(docxml::parse(&docxml::serialize(&core.doc)).unwrap());
        assert_eq!(restored.doc.fei_comments, core.doc.fei_comments);
        let saved = threads(&restored.doc.fei_comments);
        assert_eq!(saved[0].messages[0].text, "<a> & \"b\"\n评论");
        assert_eq!(saved[0].anchor[0].position(&restored), Some(Pos::new(restored.doc.blocks[0].id, start)));
        let no_comments = Document { fei_comments: Default::default(), ..core.doc.clone() };
        let export = |doc| crate::markdown::export(doc, &Default::default()).text;
        assert_eq!(export(&core.doc), export(&no_comments));
    }

    #[test]
    fn stable_anchor_moves_with_its_text_and_does_not_follow_a_deleted_block() {
        let mut core = example();
        let id = core.doc.blocks[0].id;
        let start = "序号🙂".len();
        core.sel = Selection { anchor: Pos::new(id, start), head: Pos::new(id, start + "待确认".len()) };
        let anchor = Anchor::capture(&core, true).remove(0);
        core.doc.blocks[0].text.text.insert_str(0, "插入 ");
        assert_eq!(anchor.position(&core), Some(Pos::new(id, start + "插入 ".len())));
        let mut body = core.doc.clone();
        let mut copied = body.blocks.remove(0);
        copied.id = BlockId::new();
        body.blocks.push(copied);
        core.restore(body);
        assert!(anchor.position(&core).is_none());
    }

    #[test]
    fn block_comments_cover_the_entire_docxxml_fixture_and_extension_types() {
        let xml = concat!(include_str!("../tests/fixtures/all-blocks.xml"),
            r#"<sub-page-list/><countdown target="2030-01-01"/><figure view-type="Card"><source path="assets/sample.txt" name="sample.txt"/></figure>"#);
        let mut core = Core::new(docxml::parse(xml).unwrap());
        let mut blocks = Vec::new();
        core.doc.for_each_block(|block| blocks.push(block.id));
        let kinds = blocks.iter().map(|id| std::mem::discriminant(&core.block(*id).unwrap().kind))
            .collect::<std::collections::HashSet<_>>();
        assert_eq!(kinds.len(), 19, "the fixture must exercise every BlockKind");
        for id in blocks {
            let anchor = Anchor::on_block(&core, id, "review".into(), true).unwrap();
            let serialized = serde_json::to_string(&anchor).unwrap();
            let stored: Anchor = serde_json::from_str(&serialized).unwrap();
            assert_eq!(stored.object_block(&core), Some(id));
            assert_eq!(stored.locate(&core), None);
        }
        let board = core.doc.blocks.iter().find(|block| matches!(block.kind, crate::model::BlockKind::Board(_))).unwrap().id;
        let legacy = Anchor::on_block(&core, board, "Board".into(), false).unwrap();
        let reopened = Core::new(docxml::parse(&docxml::serialize(&core.doc)).unwrap());
        assert!(legacy.object_block(&reopened).is_some());
        let stable = Anchor::on_block(&core, board, "Board".into(), true).unwrap();
        core.doc.blocks.retain(|block| block.id != board);
        core = Core::new(core.doc);
        assert_eq!(stable.object_block(&core), None);
    }

    #[cfg(feature = "sqlite-store")]
    #[test]
    fn a_cell_comment_follows_inserted_rows_and_columns_and_detaches_on_deletion() {
        use crate::model::BlockKind;
        let table = "<table><tr><td><p>Left</p></td><td><p>Right</p></td></tr></table>";
        let mut core = Core::new(docxml::parse(table).unwrap());
        let id = core.doc.blocks[0].id;
        if let BlockKind::Table(table) = &mut core.doc.blocks[0].kind { table.init_axes(); }
        let anchor = Anchor::on_cells(&core, id, CellRange::span((0, 1), (0, 1)), "B1".into(), true).unwrap();
        let BlockKind::Table(table) = &mut core.doc.blocks[0].kind else { unreachable!() };
        table.insert_row(0);
        table.insert_col(0);
        assert_eq!(anchor.object_cells(table), Some((vec![1], vec![2])));
        assert_eq!(table.rows[1][2].blocks[0].text.text, "Right");
        table.move_rows(1..2, 0);
        assert_eq!(anchor.object_cells(table), Some((vec![0], vec![2])));
        table.delete_cols(2..3);
        assert_eq!(anchor.object_cells(table), None);
    }

    #[test]
    fn independently_added_replies_survive_and_author_controls_mutations() {
        let mut events = Comments::new();
        let mut add = |id: &str, order, author: &str, change| {
            events.insert(id.into(), CommentEvent { thread: "root".into(), order, time: order, author: author.into(), change });
        };
        add("root", 1, "a", Change::Start { anchor: vec![], text: "first".into() });
        add("b", 2, "b", Change::Reply { text: "second".into() });
        add("c", 2, "a", Change::Reply { text: "third".into() });
        add("change", 3, "a", Change::Edit { message: "b".into(), text: "mistaken".into() });
        add("resolve", 4, "b", Change::Resolve { resolved: true });
        let list = threads(&events);
        assert!(list[0].resolved);
        assert_eq!(list[0].messages.iter().map(|message| message.text).collect::<Vec<_>>(), ["first", "second", "third"]);
    }
}
