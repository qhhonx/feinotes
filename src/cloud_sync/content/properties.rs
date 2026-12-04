// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// Copyright 2026 Fei Notes contributors. See LICENSES.md.
use super::register::Parts;
use anyhow::{Context, Result, ensure};
use fdl_core::table::{Field, FieldType, Value as CellValue, document::Part};
use serde_json::{Value, json};
use super::{Block, BlockId, BlockKind, Document, Payload};

pub(super) fn field_layout(f: &Field) -> Option<&'static str> {
    match f.ty {
        FieldType::MultiSelect | FieldType::Person => Some("select"),
        FieldType::Link if !f.opts.single => Some("links"),
        FieldType::Attachment => Some("files"),
        FieldType::Text => Some("text"),
        _ => None,
    }
}

pub(super) type Fields = std::collections::HashMap<(u64,u64), &'static str>;

pub(super) fn add_field(fields: &mut Fields, part: &Part) {
    if let Part::Field(t, f) = part && let Some(layout) = field_layout(f) {
        fields.insert((*t, f.id), layout);
    }
}

pub(super) fn layout(part: &Part, fields: &Fields, inline: bool) -> Option<String> {
    let kind = match part {
        Part::Field(_, f) => format!("field/{}", f.ty.key()),
        Part::View(_, _) => "view".into(),
        Part::Cell(t, _, f, _) => fields.get(&(*t, *f))?.to_string(),
        _ => return None,
    };
    Some(format!("{}/{kind}", if inline { "inline" } else { "db" }))
}

fn block(raw: &str) -> Result<Block> { serde_json::from_str::<Payload>(raw)?.decode(BlockId(1)) }
fn wire(b: &Block) -> Result<String> { Ok(serde_json::to_string(&Payload::encode(b))?) }

// Members are independent registers. Order is a preference over the union:
// concurrent additions absent from the winning order follow by stable key.
fn members(p: &mut Parts, values: &[Value], identity: &str) -> Result<()> {
    let mut order = Vec::new();
    for v in values {
        let id = if identity.is_empty() { v } else { v.get(identity).context("Missing member identity")? };
        let key = serde_json::to_string(id)?;
        ensure!(p.insert(format!("member/{key}"), v.clone()).is_none(), "Duplicate member");
        order.push(key);
    }
    p.insert("order".into(), json!(order));
    Ok(())
}

fn collect_members(p: &mut Parts) -> Result<Vec<Value>> {
    let order: Vec<String> = serde_json::from_value(p.remove("order").unwrap_or(json!([])))?;
    let mut items = Vec::new();
    for id in order {
        if let Some(v) = p.remove(&format!("member/{id}")) { items.push(v); }
    }
    let remaining: Vec<_> = p.keys().filter(|k| k.starts_with("member/")).cloned().collect();
    for key in remaining { items.extend(p.remove(&key)); }
    Ok(items)
}

fn fields(p: &mut Parts, prefix: &str, value: &Value) {
    if let Some(obj) = value.as_object() {
        for (k, v) in obj { if !v.is_null() { p.insert(format!("{prefix}/{k}"), v.clone()); } }
    }
}

fn object(p: &Parts, prefix: &str) -> Value {
    let prefix = format!("{prefix}/");
    Value::Object(p.iter().filter_map(|(k,v)| Some((k.strip_prefix(&prefix)?.to_owned(),v.clone()))).collect())
}

fn db_part(container: &str, raw: &str) -> Result<Part> {
    if container == "inline" { Part::unpack(raw) } else { Part::read(&block(raw)?) }
}

fn take(v: &mut Value, key: &str) -> Value {
    v.as_object_mut().and_then(|o| o.remove(key)).unwrap_or(Value::Null)
}

pub(super) fn split(layout: &str, raw: &str) -> Result<Parts> {
    let mut p = Parts::new();
    match layout {
        "header" => {
            let mut doc = crate::docxml::parse(raw)?;
            if let Some(icon) = doc.icon.take() { p.insert("icon".into(), json!(icon)); }
            p.insert("cover".into(), json!(crate::docxml::serialize_header(&doc)));
        }
        "cell-shape" => fields(&mut p, "cell", &serde_json::from_str(raw)?),
        "board" => {
            let mut b = block(raw)?;
            let BlockKind::Board(board) = &mut b.kind else { anyhow::bail!("Expected board") };
            let scene: Value = serde_json::from_str(&board.scene_json())?;
            members(&mut p, scene["elements"].as_array().context("Missing elements")?, "id")?;
            fields(&mut p, "file", &scene["files"]);
            let empty = crate::whiteboard::Board { height: board.height, ..Default::default() };
            *board = std::sync::Arc::new(empty);
            p.insert("shell".into(), json!(wire(&b)?));
        }
        _ => {
            let (container, kind) = layout.split_once('/').context("Invalid database layout")?;
            match db_part(container, raw)? {
                Part::Field(_, f) if kind.strip_prefix("field/") == Some(f.ty.key()) => {
                    let mut field = serde_json::to_value(f)?;
                    let mut opts = take(&mut field, "opts");
                    let options = take(&mut opts, "options");
                    members(&mut p, options.as_array().map(Vec::as_slice).unwrap_or_default(), "id")?;
                    fields(&mut p, "field", &field);
                    fields(&mut p, "opt", &opts);
                }
                Part::View(_, v) if kind == "view" => {
                    let mut view = serde_json::to_value(v)?;
                    let mut opts = take(&mut view, "opts");
                    fields(&mut p, "width", &take(&mut opts, "widths"));
                    for key in ["hidden", "folded"] {
                        if let Some(v) = opts.get_mut(key).and_then(Value::as_array_mut) { v.sort_by_cached_key(Value::to_string); }
                    }
                    fields(&mut p, "view", &view);
                    fields(&mut p, "opt", &opts);
                }
                Part::Cell(_, _, _, v) => match (kind, v) {
                    ("text", CellValue::Text(s)) => { p.insert("characters".into(), json!(s)); }
                    ("text", CellValue::Empty) => { p.insert("characters".into(), json!("")); }
                    ("select" | "links" | "files", CellValue::Empty) => members(&mut p, &[], "")?,
                    ("select", CellValue::Select(v)) | ("links", CellValue::Links(v)) => members(&mut p, &v.into_iter().map(Value::from).collect::<Vec<_>>(), "")?,
                    ("files", CellValue::Files(v)) => members(&mut p, json!(v).as_array().unwrap(), "path")?,
                    _ => anyhow::bail!("Incompatible database cell"),
                },
                _ => anyhow::bail!("Incompatible database object"),
            }
        }
    }
    Ok(p)
}

pub(super) fn join(layout: &str, raw: &str, mut p: Parts) -> Result<String> {
    match layout {
        "header" => {
            let mut doc: Document = crate::docxml::parse(p.get("cover").and_then(Value::as_str).context("Invalid cover")?)?;
            doc.icon = p.get("icon").and_then(Value::as_str).map(str::to_owned);
            Ok(crate::docxml::serialize_header(&doc))
        }
        "cell-shape" => Ok(object(&p, "cell").to_string()),
        "board" => {
            let mut b = block(p.get("shell").and_then(Value::as_str).context("Invalid board shell")?)?;
            let BlockKind::Board(board) = &mut b.kind else { anyhow::bail!("Invalid board shell") };
            let elements = collect_members(&mut p)?;
            let scene = json!({"elements":elements,"files":object(&p, "file")});
            let mut merged = crate::whiteboard::Board::from_scene(&scene.to_string(), board.height).context("Invalid merged board")?;
            // The importer repairs equal z-indices and orphan bindings. Those
            // repairs can stamp the local time and a random nonce. Projection
            // must retain the authored revision on every replica.
            let revisions: std::collections::HashMap<_,_> = elements.iter().filter_map(|e|
                Some((e["id"].as_str()?, (e["version"].as_i64()?, e["versionNonce"].as_i64()?, e["updated"].as_i64()?)))).collect();
            for e in &mut merged.elements {
                if let Some(revision) = revisions.get(e.id.as_str()) {
                    (e.version, e.version_nonce, e.updated) = *revision;
                }
            }
            *board = std::sync::Arc::new(merged);
            wire(&b)
        }
        _ => {
            let (container, kind) = layout.split_once('/').context("Invalid database layout")?;
            let mut part = db_part(container, raw)?;
            match &mut part {
                Part::Field(_, f) => {
                    let mut field = object(&p, "field");
                    let options = collect_members(&mut p)?;
                    field["opts"] = object(&p, "opt");
                    field["opts"]["options"] = json!(options);
                    *f = serde_json::from_value(field)?;
                }
                Part::View(_, v) => {
                    let mut view = object(&p, "view");
                    view["opts"] = object(&p, "opt");
                    view["opts"]["widths"] = object(&p, "width");
                    *v = serde_json::from_value(view)?;
                }
                Part::Cell(_, _, _, val) => {
                    *val = match kind {
                        "text" => CellValue::Text(p.get("characters").and_then(Value::as_str).context("Invalid text")?.to_owned()),
                        "select" => CellValue::Select(serde_json::from_value(Value::Array(collect_members(&mut p)?))?),
                        "links" => CellValue::Links(serde_json::from_value(Value::Array(collect_members(&mut p)?))?),
                        "files" => CellValue::Files(serde_json::from_value(Value::Array(collect_members(&mut p)?))?),
                        _ => anyhow::bail!("Invalid database cell layout"),
                    }.normal();
                }
                _ => anyhow::bail!("Invalid database object"),
            }
            if container == "inline" { part.pack() } else {
                let mut shell = block(raw)?;
                shell.kind = part.block()?.kind;
                wire(&shell)
            }
        }
    }
}
