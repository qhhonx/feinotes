// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// Copyright 2026 Fei Notes contributors. See LICENSES.md.

use anyhow::Result;
use loro::{ContainerID, IdLp, JsonMapOp, JsonOpContent, LoroDoc, LoroValue, VersionVector};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const RANK_MAP: &str = "shared-folder-order";

// Match a rank to the winning location write, including writes by older clients.
// A move away and back can repeat the location value, but never its operation ID.
#[derive(Clone, Default, Serialize, Deserialize)]
pub(crate) struct LocationRevisions {
    through: VersionVector,
    latest: BTreeMap<String, IdLp>,
}

impl LocationRevisions {
    pub(crate) fn update(&mut self, doc: &LoroDoc) -> Result<bool> {
        let version = doc.oplog_vv();
        if version == self.through { return Ok(false); }
        if !version.includes_vv(&self.through) { *self = Self::default(); }
        let updates = doc.export_json_updates_without_peer_compression(&self.through, &version)?;
        for change in updates.changes {
            for op in change.ops {
                let ContainerID::Root { name, .. } = &op.container else { continue; };
                let Some(id) = name.strip_prefix("entry-") else { continue; };
                let JsonOpContent::Map(JsonMapOp::Insert { key, .. }) = op.content else { continue; };
                if key != "location" { continue; }
                let stamp = IdLp { lamport: change.lamport + (op.counter - change.id.counter) as u32, peer: change.id.peer };
                let latest = self.latest.entry(id.to_owned()).or_insert(stamp);
                *latest = (*latest).max(stamp);
            }
        }
        self.through = version;
        Ok(true)
    }

    pub(crate) fn has_ranks(doc: &LoroDoc) -> bool { !doc.get_map(RANK_MAP).is_empty() }

    fn key(&self, id: &str) -> Option<String> {
        let location = self.latest.get(id)?;
        Some(format!("{id}:{}:{}", location.lamport, location.peer))
    }

    pub(crate) fn rank(&self, doc: &LoroDoc, id: &str) -> Option<String> {
        let loro::ValueOrContainer::Value(LoroValue::String(rank)) = doc.get_map(RANK_MAP).get(&self.key(id)?)? else { return None; };
        fdl_core::board::fractional_index::generate_key_between(Some(&rank), None).ok()?;
        Some(rank.to_string())
    }

    pub(crate) fn write(&self, doc: &LoroDoc, id: &str, rank: &str) -> Result<()> {
        if let Some(key) = self.key(id) { doc.get_map(RANK_MAP).insert(&key, rank)?; }
        Ok(())
    }
}
