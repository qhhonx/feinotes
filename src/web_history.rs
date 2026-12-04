//! Local document versions backed by the same IndexedDB journal as edits.
use super::content;
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use fdl_core::{model::Document, versions::{self, Version}};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use crate::cloud_checkpoint::{Anchor, RECENT_VERSIONS};
use loro::LoroDoc;

#[derive(Default, Serialize, Deserialize)]
#[serde(transparent)]
pub(crate) struct History(BTreeMap<String, Vec<Snapshot>>);

#[derive(Serialize, Deserialize)]
pub(crate) struct Snapshot {
    name: String,
    label: Option<String>,
    body: String,
}

impl Snapshot {
    fn ms(&self) -> u64 { versions::stamp(&self.name).unwrap_or_default() }
    fn document(&self) -> Result<Document> { content::render(&content::open(&STANDARD.decode(&self.body)?)?) }
}

impl History {
    pub(super) fn is_empty(&self) -> bool { self.0.is_empty() }
    pub(super) fn purge(&mut self, id: &str) { self.0.remove(id); }

    pub(super) fn add_backup_version(&mut self, id: String, name: String, label: Option<String>, doc: &Document) -> Result<()> {
        ensure!(versions::stamp(&name).is_some(), "Invalid backup version name");
        let rows = self.0.entry(id).or_default();
        rows.push(Snapshot { name, label, body: STANDARD.encode(content::seed(doc)?) });
        rows.sort_unstable_by(|left, right| right.name.cmp(&left.name));
        Ok(())
    }
    pub(crate) fn automatic_due(&self, id: &str, now: u64) -> bool {
        self.0.get(id).and_then(|rows| rows.first()).is_none_or(|row| now.saturating_sub(row.ms()) >= versions::MIN_INTERVAL * 1000)
    }

    pub(crate) fn prepare(&self, id: &str, doc: &Document, now: u64) -> Result<Option<Snapshot>> {
        let last = self.0.get(id).and_then(|rows| rows.first());
        if last.is_some_and(|row| row.document().is_ok_and(|old| &old == doc)) { return Ok(None); }
        let ms = last.map_or(now, |row| now.max(row.ms().saturating_add(1)));
        let body = STANDARD.encode(content::seed(doc)?);
        ensure!(body.len() as u64 <= versions::LIBRARY_BUDGET, "此版本超过文档库的历史存储限额");
        let name = format!("{ms:013}-{}.xml", uuid::Uuid::new_v4());
        Ok(Some(Snapshot { name, label: None, body }))
    }

    pub(crate) fn append(&mut self, id: &str, snapshot: Snapshot, limit: u32) {
        let rows = self.0.entry(id.to_string()).or_default();
        rows.insert(0, snapshot);
        rows.truncate(versions::clamp_limit(limit) as usize);
        let mut bytes = self.0.values().flatten().map(|row| row.body.len() as u64).sum::<u64>();
        if bytes <= versions::LIBRARY_BUDGET { return; }
        let mut rows = self.0.iter().flat_map(|(id, rows)| rows.iter().map(move |row| (id, row))).collect::<Vec<_>>();
        rows.sort_unstable_by_key(|(_, row)| &row.name);
        let mut expired = BTreeMap::<String, BTreeSet<String>>::new();
        for (id, row) in rows {
            if bytes <= versions::LIBRARY_BUDGET { break; }
            bytes -= row.body.len() as u64;
            expired.entry(id.clone()).or_default().insert(row.name.clone());
        }
        self.0.retain(|id, rows| {
            if let Some(names) = expired.get(id) { rows.retain(|row| !names.contains(&row.name)); }
            !rows.is_empty()
        });
    }

    pub(crate) fn versions(&self, id: &str) -> Vec<Version> {
        self.0.get(id).into_iter().flatten().map(|row| Version {
            name: row.name.clone(), ms: row.ms(), size: row.body.len() as u64, label: row.label.clone(),
        }).collect()
    }
    pub(crate) fn document(&self, id: &str, name: &str) -> Result<Document> {
        self.0.get(id).and_then(|rows| rows.iter().find(|row| row.name == name)).context("此版本已不可用")?.document()
    }
    pub(crate) fn label(&mut self, id: &str, name: &str, label: Option<&str>) -> Result<()> {
        let row = self.0.get_mut(id).and_then(|rows| rows.iter_mut().find(|row| row.name == name)).context("此版本已不可用")?;
        let text: String = label.unwrap_or_default().lines().next().unwrap_or_default().trim().chars().take(versions::MAX_LABEL).collect();
        row.label = (!text.is_empty()).then_some(text);
        Ok(())
    }
    pub(crate) fn remove(&mut self, id: &str, name: &str) {
        if let Some(rows) = self.0.get_mut(id) {
            rows.retain(|row| row.name != name);
            if rows.is_empty() { self.0.remove(id); }
        }
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(transparent)]
pub(super) struct CloudHistory(BTreeMap<String, Vec<CloudVersion>>);

#[derive(Serialize, Deserialize)]
struct CloudVersion { sequence: i64, received: u64, anchor: Anchor, digest: String }

fn at_version(doc: &LoroDoc, anchor: &Anchor) -> Result<Document> {
    ensure!(doc.oplog_vv().includes_vv(&anchor.version), "This iCloud version has not finished downloading");
    content::render(&doc.fork_at(&doc.vv_to_frontiers(&anchor.version))?)
}

impl CloudHistory {
    pub(super) fn purge(&mut self, id: &str) { self.0.remove(id); }

    pub(super) fn record(&mut self, id: &str, graph: &LoroDoc, anchors: Vec<Anchor>) {
        if anchors.is_empty() { return; }
        let received = crate::time::now();
        let rows = self.0.entry(id.to_owned()).or_default();
        for anchor in anchors {
            if let Some(row) = rows.iter_mut().find(|row| row.anchor.version == anchor.version) {
                row.anchor.recovery |= anchor.recovery;
                continue;
            }
            let Ok(branch) = graph.fork_at(&graph.vv_to_frontiers(&anchor.version)) else { continue; };
            let Ok(doc) = content::render(&branch) else { continue; };
            let front = content::value(&branch.get_map("markdown"), "front").unwrap_or_default();
            let xml = crate::docxml::serialize(&doc);
            let mut hash = Sha256::new();
            hash.update((xml.len() as u64).to_le_bytes());
            hash.update(xml.as_bytes());
            hash.update(front.as_bytes());
            let digest = format!("{:x}", hash.finalize());
            if let Some(row) = rows.iter_mut().find(|row| row.digest == digest) {
                row.anchor.recovery |= anchor.recovery;
            } else {
                let sequence = rows.last().map_or(1, |row| row.sequence + 1);
                rows.push(CloudVersion { sequence, received, anchor, digest });
            }
        }
        let mut trim = rows.iter().filter(|row| !row.anchor.recovery).count().saturating_sub(RECENT_VERSIONS as usize);
        rows.retain(|row| {
            if !row.anchor.recovery && trim > 0 { trim -= 1; false } else { true }
        });
    }

    pub(super) fn list(&self, id: &str, doc: &LoroDoc) -> Vec<(i64, String, String)> {
        self.0.get(id).into_iter().flatten().rev().filter_map(|row| {
            let version = at_version(doc, &row.anchor).ok()?;
            let preview = version.plain_text().split_whitespace().collect::<Vec<_>>().join(" ").chars().take(45).collect();
            Some((row.sequence, crate::ui::format_time(row.received), preview))
        }).take(RECENT_VERSIONS as usize).collect()
    }

    pub(super) fn document(&self, id: &str, sequence: i64, doc: &LoroDoc) -> Result<Document> {
        let row = self.0.get(id).and_then(|rows| rows.iter().find(|row| row.sequence == sequence))
            .context(crate::settings::tr("此 iCloud 版本已不可用", "This iCloud version is no longer available"))?;
        at_version(doc, &row.anchor)
    }
}
