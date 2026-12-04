// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// Copyright 2026 Fei Notes contributors. See LICENSES.md.
use anyhow::{Context, Result};
use loro::{Frontiers, LoroDoc, VersionVector};
use serde::{Deserialize, Serialize};

const MAGIC: &[u8] = b"FeiNotes-Checkpoint-1\0";
pub(crate) const RECENT_VERSIONS: i64 = 6;

#[cfg(target_family = "wasm")]
pub(crate) fn wrapped(bytes: &[u8]) -> bool { bytes.starts_with(MAGIC) }

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Anchor { pub version: VersionVector, pub recovery: bool }

#[derive(Default, Serialize, Deserialize)]
pub(crate) struct Index {
    pub versions: Vec<Anchor>,
    pub records: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub authors: Vec<crate::block_authors::Span>,
}

pub(crate) fn unpack(bytes: &[u8]) -> Result<(Index, &[u8])> {
    let Some(data) = bytes.strip_prefix(MAGIC) else { return Ok((Index::default(),bytes)); };
    let size = u32::from_le_bytes(data.get(..4).ok_or_else(|| anyhow::anyhow!("Incomplete checkpoint"))?.try_into()?) as usize;
    let (history,body) = data[4..].split_at_checked(size).ok_or_else(|| anyhow::anyhow!("Invalid checkpoint size"))?;
    Ok((serde_json::from_slice(history)?,body))
}

pub(crate) fn pack(index: &Index, snapshot: &[u8]) -> Result<Vec<u8>> {
    let history=serde_json::to_vec(index)?;
    let mut bytes=Vec::with_capacity(MAGIC.len()+4+history.len()+snapshot.len());
    bytes.extend_from_slice(MAGIC);
    bytes.extend_from_slice(&u32::try_from(history.len())?.to_le_bytes());
    bytes.extend_from_slice(&history);
    bytes.extend_from_slice(snapshot);
    Ok(bytes)
}

pub(crate) fn archive_frontiers(loro: &LoroDoc, before: &VersionVector, updates: &[Vec<u8>]) -> Result<(Vec<Frontiers>, bool)> {
    let mut tips = updates.iter().map(|update| {
        let version = LoroDoc::decode_import_blob_meta(update, false)?.partial_end_vv;
        let tips = loro.vv_to_frontiers(&version);
        let tips = loro.minimize_frontiers(&tips).map_err(|_| anyhow::anyhow!("Missing iCloud history"))?;
        let full = loro.frontiers_to_vv(&tips).context("Missing iCloud history")?;
        Ok((tips, full))
    }).collect::<Result<Vec<_>>>()?;
    // An update's partial vector does not include its causal predecessors.
    tips.retain(|(_, version)| !before.includes_vv(version));
    tips.sort_by_cached_key(|(_, version)| version.values().map(|counter| i64::from(*counter)).sum::<i64>());
    let has_fork = tips.windows(2).any(|pair| !pair[1].1.includes_vv(&pair[0].1))
        || tips.iter().any(|(_, version)| !version.includes_vv(before));
    if !has_fork {
        let latest = loro.oplog_frontiers();
        tips.retain(|(tips, _)| *tips != latest);
        tips.dedup_by(|a, b| a.0 == b.0);
        tips.drain(..tips.len().saturating_sub(RECENT_VERSIONS as usize));
    }
    Ok((tips.into_iter().map(|(tips, _)| tips).collect(), has_fork))
}
