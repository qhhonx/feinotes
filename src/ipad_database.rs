// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// Copyright 2026 Fei Notes contributors. See LICENSES.md.
use crate::{editor::view::Editor, table::{self, Field, FieldType, Value}};
use anyhow::{Context as _, Result, ensure};
use gpui::{Context, Window};
use serde_json::{Value as Json, json};

fn editable(ty: FieldType) -> bool {
    ty.textual() || ty.numeric() && !ty.computed() || matches!(ty, FieldType::Checkbox | FieldType::SingleSelect | FieldType::MultiSelect | FieldType::Person | FieldType::Link | FieldType::Date)
}

fn token(field: &Field, value: &Value) -> String {
    serde_json::to_string(&(field, value)).unwrap_or_default()
}

fn field_info(base: &table::Base, f: &Field) -> Json {
    let target = f.opts.link_table.and_then(|id| base.table(id));
    let choices: Vec<_> = if f.ty == FieldType::Link {
        target.into_iter().flat_map(|t| t.records.iter().map(|r| json!({"id":r.id,"name":t.title(r)}))).collect()
    } else { f.opts.options.iter().map(|o| json!({"id":o.id,"name":o.name})).collect() };
    json!({"id": f.id, "name": f.name, "type": f.ty.key(), "editable": editable(f.ty) && (f.ty != FieldType::Link || target.is_some()),
    "single": f.ty == FieldType::SingleSelect || f.opts.single, "options": choices })
}

fn cell_info(base: &table::Base, f: &Field, val: &Value) -> Json {
    let display = table::field::display_in(&base, f, val);
    let input = match val {
        Value::Select(ids) | Value::Links(ids) => ids.iter().map(u64::to_string).collect::<Vec<_>>().join(","),
        Value::Date(ms) => table::field::iso(*ms, f.opts.time),
        Value::Number(n) if f.ty == FieldType::Progress || f.opts.style == table::NumberStyle::Percent => table::field::plain_number(n * 100.),
        Value::Number(_) => table::edit_text(f, val),
        Value::Bool(on) => on.to_string(),
        _ => display.clone(),
    };
    json!({"field":f.id,"display":display,"input":input,"token":token(f,val)})
}

pub(crate) fn projection(editor: &Editor) -> Json {
    let key = (editor.core.generation, editor.database_writable());
    if let Some((old, data)) = &*editor.database_projection.borrow() && *old == key { return data.clone(); }
    let Ok(base) = table::document::decode(&editor.core.doc) else { return json!({"writable":false,"views":[]}); };
    let mut views = Vec::new();
    for t in &base.tables {
        for v in &t.views {
            let fields = t.visible_fields(v);
            let schema: Vec<_> = fields.iter().map(|f| {
                field_info(&base, f) }).collect();
            let rows: Vec<_> = table::query::run(&base, t, v).records.into_iter().map(|index| {
                let r = &t.records[index];
                let cells: Vec<_> = fields.iter().map(|f| {
                    let val = r.get(f.id);
                    cell_info(&base, f, val)
                }).collect();
                json!({"id":r.id,"title":t.title(r),"cells":cells})
            }).collect();
            views.push(json!({"id":v.id,"kind":v.kind,"table":t.id,"name":v.name,"tableName":t.name,"fields":schema,"rows":rows}));
        }
    }
    let value = json!({"modeAllowed":!editor.database_locked && !editor.preview,"writable":key.1,"views":views});
    *editor.database_projection.borrow_mut() = Some((key, value.clone()));
    value
}

fn parse_change(base: &table::Base, f: &Field, old: &Value, expected: &str, input: &str) -> Result<Value> {
    ensure!(editable(f.ty) && token(f, old) == expected, "此字段已更新，请重新打开 / Reopen the updated field");
    let new = if f.ty.select() || f.ty == FieldType::Link {
        let ids = input.split(',').filter(|s| !s.is_empty()).map(str::parse::<u64>).collect::<std::result::Result<Vec<_>,_>>()?;
        ensure!(!(f.ty == FieldType::SingleSelect || f.opts.single) || ids.len() <= 1, "Select one option");
        if f.ty == FieldType::Link {
            let target = f.opts.link_table.and_then(|id| base.table(id)).context("Missing linked table")?;
            ensure!(ids.iter().all(|id| target.record(*id).is_some()), "Linked record no longer exists");
            Value::Links(ids).normal()
        } else {
            ensure!(ids.iter().all(|id| f.opts.options.iter().any(|o| o.id == *id)), "Option no longer exists");
            Value::Select(ids).normal()
        }
    } else { table::field::parse(f, input) };
    ensure!(input.trim().is_empty() || !matches!(new, Value::Empty)
        || matches!(f.ty, FieldType::Checkbox | FieldType::Rating) && matches!(input, "0" | "false"),
        "字段值无效 / Invalid field value");
    Ok(new)
}

#[derive(serde::Deserialize)]
struct Change { table: u64, row: u64, field: u64, token: String, input: String }

pub(crate) fn change(editor: &mut Editor, value: &str, window: &mut Window, cx: &mut Context<Editor>) -> Result<()> {
    ensure!(editor.database_writable(), "Database is read-only");
    let change: Change = serde_json::from_str(value)?;
    let mut doc = table::Doc::new(table::document::decode(&editor.core.doc)?);
    let t = doc.base.table(change.table).context("Missing table")?;
    let f = t.field(change.field).context("Missing field")?;
    let old = t.record(change.row).context("Missing record")?.get(f.id);
    let new = parse_change(&doc.base, f, old, &change.token, &change.input)?;
    if doc.set_cells(change.table, vec![(change.row, change.field, new)]) {
        editor.apply_native_database(&doc.base, window, cx)?;
    }
    Ok(())
}

pub(crate) fn add_record(editor: &mut Editor, value: &str, window: &mut Window, cx: &mut Context<Editor>) -> Result<()> {
    ensure!(editor.database_writable(), "Database is read-only");
    let (table, view): (u64, u64) = serde_json::from_str(value)?;
    let mut doc = table::Doc::new(table::document::decode(&editor.core.doc)?);
    let t = doc.base.table(table).context("Missing table")?;
    let v = t.view(view).filter(|v| v.kind == table::ViewKind::Grid).context("Missing view")?;
    doc.add_records(table, None, 1, &table::query::defaults_for(t, v, None));
    editor.apply_native_database(&doc.base, window, cx)
}

/// Acknowledge the exact native draft only after the product writer returns.
pub(crate) fn reply(value: Option<&String>, accepted: bool) {
    unsafe extern "C" { fn fei_ios_database_result(request: *const std::ffi::c_char, accepted: bool); }
    if let Some(payload) = value.and_then(|s| serde_json::from_str::<Json>(s).ok())
        && let Some(id) = payload["request"].as_str()
        && let Ok(id) = std::ffi::CString::new(id)
    {
        unsafe { fei_ios_database_result(id.as_ptr(), accepted); }
    }
}
