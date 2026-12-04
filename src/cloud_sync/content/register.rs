// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// Copyright 2026 Fei Notes contributors. See LICENSES.md.
//! Keep the existing wire value readable by older clients. Each new writer also
//! identifies its fallback with a digest and records only independently changed
//! properties. An unrecognised legacy write starts a fresh baseline.
use super::{put, value};
use anyhow::{Context, Result};
use loro::{ContainerTrait, ExportMode, LoroDoc, LoroMap};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

pub(super) type Parts = BTreeMap<String, Value>;
const TEXT: &str = "characters";

#[derive(Serialize, Deserialize)]
struct Version { writer: u64, digest: String, generation: String, layout: String }

fn digest(s: &str) -> String { format!("{:x}", Sha256::digest(s.as_bytes())) }
fn namespace(map: &LoroMap, key: &str, generation: &str) -> String {
    format!("fei-properties-{}", digest(&format!("{}/{key}/{generation}", map.id())))
}

fn version(map: &LoroMap, key: &str, raw: &str) -> Result<Option<Version>> {
    let Some(peer) = map.get_last_editor(key) else { return Ok(None) };
    let Some(s) = value(map, &format!("~fei-properties/{key}")) else { return Ok(None) };
    let version: Version = serde_json::from_str(&s)?;
    Ok((version.writer == peer && version.digest == digest(raw)).then_some(version))
}

fn apply(doc: &LoroDoc, prefix: &str, mut parts: Parts) -> Result<Parts> {
    let fields = doc.get_map(prefix);
    for key in fields.keys().filter(|k| k.as_str() != TEXT) {
        let raw = value(&fields, &key).context("Missing property data")?;
        match serde_json::from_str::<Option<Value>>(&raw)? {
            Some(v) => { parts.insert(key.to_string(), v); }
            None => { parts.remove(key.as_str()); }
        }
    }
    if fields.get(TEXT).is_some() {
        parts.insert(TEXT.into(), Value::String(doc.get_text(format!("{prefix}-text")).to_string()));
    }
    Ok(parts)
}

pub(crate) fn replace(map: &LoroMap, key: &str, raw: &str) -> Result<()> {
    let marker = format!("~fei-properties/{key}");
    if map.get(&marker).is_some() { map.delete(&marker)?; }
    put(map, key, raw)
}

pub(crate) fn read(doc: &LoroDoc, map: &LoroMap, key: &str, raw: &str) -> Result<String> {
    let Some(v) = version(map, key, raw)? else { return Ok(raw.to_owned()) };
    let parts = super::properties::split(&v.layout, raw)?;
    let merged = apply(doc, &namespace(map, key, &v.generation), parts.clone())?;
    if merged == parts { Ok(raw.to_owned()) } else { super::properties::join(&v.layout, raw, merged) }
}

pub(crate) fn write(doc: &LoroDoc, map: &LoroMap, key: &str, wanted: &str, layout: &str) -> Result<()> {
    let Some(raw) = value(map, key) else { return put(map, key, wanted) };
    let active = version(map, key, &raw)?;
    if active.is_none() && raw == wanted { return Ok(()); }
    let old = match super::properties::split(layout, &raw) {
        Ok(parts) => parts,
        // Switching block kind or field type is an atomic replacement.
        Err(_) => return replace(map, key, wanted),
    };
    let Ok(desired) = super::properties::split(layout, wanted) else {
        // Older files may contain repeated attachment paths or unknown values.
        // Preserve their complete representation until they can be split safely.
        return replace(map, key, wanted);
    };
    let marker_key = format!("~fei-properties/{key}");
    let active = active.filter(|v| v.layout == layout);
    let generation = active.as_ref().map(|v| v.generation.clone())
        .unwrap_or_else(|| digest(&format!("{layout}/{}/{}/{raw}",
            map.get_last_editor(key).unwrap_or_default(), value(map, &marker_key).unwrap_or_default())));
    let prefix = namespace(map, key, &generation);
    let before = if active.is_some() {
        let projected = apply(doc, &prefix, old.clone())?;
        if projected == old { old } else {
            // Materialisation completes a partial winning order with concurrent
            // additions and repairs board bindings. Diff the user's visible state.
            let visible = super::properties::join(layout, &raw, projected)?;
            super::properties::split(layout, &visible)?
        }
    } else { old };
    if before == desired { return Ok(()); }
    let keys: BTreeSet<_> = before.keys().chain(desired.keys()).collect();
    let fields = doc.get_map(prefix.as_str());
    for field in keys {
        if before.get(field) == desired.get(field) { continue; }
        if field == TEXT {
            let old = before.get(field).and_then(Value::as_str).unwrap_or_default();
            let new = desired.get(field).and_then(Value::as_str).unwrap_or_default();
            let key = format!("{prefix}-text");
            if fields.get(TEXT).is_none() && !old.is_empty() {
                // Two offline upgrades of the same legacy string must refer to
                // identical character IDs, even when deleting the same letter.
                let seed = LoroDoc::new();
                let hash = Sha256::digest(key.as_bytes());
                let peer = (u64::from_le_bytes(hash[..8].try_into()?) | 1 << 63) & !1;
                seed.set_peer_id(peer)?;
                seed.get_text(key.as_str()).insert(0, old)?;
                doc.import(&seed.export(ExportMode::updates(&Default::default()))?)?;
            }
            doc.get_text(key.as_str()).update(new, Default::default())?;
            put(&fields, TEXT, "1")?;
        } else {
            put(&fields, field, &serde_json::to_string(&desired.get(field))?)?;
        }
    }
    let marker = Version { writer: doc.peer_id(), digest: digest(wanted), generation, layout: layout.into() };
    let encoded = serde_json::to_string(&marker)?;
    // Adjacent Lamport timestamps keep the two winners paired regardless of
    // delivery order. Loro skips equal inserts, so force both operations even
    // when the user restores the already-visible legacy fallback.
    if value(map, &marker_key).as_deref() == Some(&encoded) { map.delete(&marker_key)?; }
    if raw == wanted { map.delete(key)?; }
    map.insert(key, wanted)?;
    map.insert(&marker_key, encoded)?;
    Ok(())
}
