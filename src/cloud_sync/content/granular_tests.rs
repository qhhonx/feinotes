// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// Copyright 2026 Fei Notes contributors. See LICENSES.md.
use super::*;
use crate::table::{Base, TableRef, Value, document};

#[test]
#[ignore = "measure incremental wire size for large inline databases"]
fn inline_wire_size() -> Result<()> {
    for count in [100, 1_000, 10_000] {
        let mut base = Base::blank_seeded(123, 45);
        let table = &mut base.tables[0];
        table.fields.truncate(1);
        let mut row = table.records[0].clone();
        table.records.clear();
        for index in 1..=count {
            row.id = index;
            row.auto = index;
            row.ord = format!("{index:05}");
            table.records.push(row.clone());
        }
        let src = document::inline_source(&base, None)?;
        let mut body = Document { blocks: vec![Block::new(BlockKind::DataTable(TableRef::new(&src)), RichText::default())], ..Default::default() };
        let graph = open(&seed(&body)?)?;
        let table = &mut base.tables[0];
        table.records[0].set(table.fields[0].id, Value::Text("字".into()));
        let BlockKind::DataTable(r) = &mut body.blocks[0].kind else { unreachable!() };
        r.src = document::inline_source(&base, Some(&src))?;
        let bytes = edit(&graph, 12, &body)?.unwrap().len();
        eprintln!("inline rows={count} incremental_bytes={bytes}");
        assert!(bytes < 4096, "a one-character edit sent {bytes} bytes");
    }
    Ok(())
}

fn merge(base: &Document, a: &Document, b: &Document) -> Result<Document> {
    let snapshot = seed(base)?;
    let left = open(&snapshot)?;
    let right = open(&snapshot)?;
    let observer = open(&snapshot)?;
    let x = edit(&left, 101, a)?.context("left edit")?;
    let y = edit(&right, 202, b)?.context("right edit")?;
    for (graph, updates) in [(&left, [&y,&x]), (&right, [&x,&y]), (&observer, [&y,&x])] {
        for update in updates { graph.import(update)?; }
    }
    let merged = render(&left)?;
    for graph in [&right, &observer] {
        assert_eq!(merged, render(&open(&graph.export(ExportMode::Snapshot)?)?)?);
        assert!(edit(graph, 303, &merged)?.is_none());
    }
    Ok(merged)
}

#[test]
fn database_cells_fields_and_views_merge_in_both_storage_forms() -> Result<()> {
    use fdl_core::table::{Attachment, FieldType, SelectOption, SortBy};
    let mut base = Base::blank_seeded(123, 45);
    let t = &mut base.tables[0];
    let ids: Vec<_> = t.fields.iter().map(|f| f.id).collect();
    t.fields[1].ty = FieldType::MultiSelect;
    t.fields[2].ty = FieldType::Attachment;
    t.fields[3].ty = FieldType::Person;
    t.fields[4].ty = FieldType::SingleSelect;
    for i in [1,3,4] {
        t.fields[i].opts.options = (1..=3).map(|id| SelectOption {id, name:id.to_string(), color:1}).collect();
    }
    t.records[0].set(ids[0], Value::Text("一二三".into()));
    t.records[0].set(ids[1], Value::Select(vec![1]));
    let file = |s: &str| Attachment {name:s.into(), path:format!("assets/{s}")};
    let mut a = base.clone();
    let mut b = base.clone();
    let l = &mut a.tables[0];
    let r = &mut b.tables[0];
    for (table, text, tags, person, pic) in [
        (&mut *l, "甲二三", vec![], 2, "a.png"), (&mut *r, "一二乙", vec![1,2], 3, "b.png")
    ] {
        table.records[0].set(ids[0], Value::Text(text.into()));
        table.records[0].set(ids[1], Value::Select(tags));
        table.records[0].set(ids[2], Value::Files(vec![file(pic)]));
        table.records[0].set(ids[3], Value::Select(vec![person]));
        table.records[0].set(ids[4], Value::Select(vec![person]));
    }
    l.views[0].opts.widths.insert(ids[0], 201.);
    r.views[0].opts.widths.insert(ids[1], 202.);
    r.views[0].opts.sorts.push(SortBy {field:ids[1],desc:true});
    l.fields[1].name = "Renamed".into();
    r.fields[1].opts.options.push(SelectOption {id:4,name:"new".into(),color:2});
    for inline in [false, true] {
        let doc = if inline {
            Document { blocks:vec![Block::new(BlockKind::DataTable(TableRef::new(document::inline_source(&base,None)?)), RichText::default())], ..Default::default() }
        } else { document::encode(&base,None,"DB")? };
        let write = |next: &Base| -> Result<Document> {
            if !inline { return document::encode(next,Some(&doc),"DB"); }
            let mut body = doc.clone();
            let BlockKind::DataTable(r) = &mut body.blocks[0].kind else { unreachable!() };
            r.src = document::inline_source(next,Some(&r.src))?;
            Ok(body)
        };
        let merged = merge(&doc,&write(&a)?,&write(&b)?)?;
        let restored = if let BlockKind::DataTable(r) = &merged.blocks[0].kind { document::inline_base(&r.src)? } else { document::decode(&merged)? };
        let t = &restored.tables[0];
        let row = &t.records[0];
        assert_eq!(row.get(ids[0]), &Value::Text("甲二乙".into()));
        assert_eq!(row.get(ids[1]), &Value::Select(vec![2]));
        let Value::Files(files) = row.get(ids[2]) else { panic!("missing files") };
        assert_eq!(files.len(),2);
        assert!(files.contains(&file("a.png")) && files.contains(&file("b.png")));
        let Value::Select(people) = row.get(ids[3]) else { panic!("missing people") };
        assert!(people.len()==2 && people.contains(&2) && people.contains(&3));
        assert!(matches!(row.get(ids[4]), Value::Select(v) if v.len()==1));
        assert_eq!(t.views[0].opts.widths.len(),2);
        assert_eq!(t.views[0].opts.sorts.len(),1);
        assert_eq!(t.fields[1].name,"Renamed");
        assert_eq!(t.fields[1].opts.options.len(),4);
    }
    Ok(())
}

#[test]
fn board_elements_icon_and_cover_merge() -> Result<()> {
    use crate::model::Cover;
    let scene = crate::whiteboard::Board::from_file(include_str!("../../../crates/core/tests/fixtures/board/all-elements.excalidraw"))?;
    let initial = crate::whiteboard::file_doc(scene, "Diagram");
    let mut a = initial.clone();
    let mut b = initial.clone();
    a.icon = Some("🌿".into());
    b.cover = Some(Cover {src:"assets/cover.png".into(),x:0.,y:0.});
    let BlockKind::Board(left) = &mut a.blocks[0].kind else { unreachable!() };
    let BlockKind::Board(right) = &mut b.blocks[0].kind else { unreachable!() };
    std::sync::Arc::make_mut(left).elements[0].x += 20.;
    std::sync::Arc::make_mut(right).elements[1].y -= 30.;
    let (x,y) = (left.elements[0].x,right.elements[1].y);
    let merged = merge(&initial,&a,&b)?;
    let board = crate::whiteboard::board_of(&merged).unwrap();
    assert_eq!((board.elements[0].x,board.elements[1].y),(x,y));
    let arrow = board.elements.iter().find(|e| e.id == "arrow1").unwrap().linear().unwrap();
    assert_eq!(arrow.start_binding.as_ref().unwrap().element_id, "rect1");
    assert_eq!(arrow.end_binding.as_ref().unwrap().element_id, "ell1");
    assert_eq!(merged.icon,a.icon);
    assert_eq!(merged.cover,b.cover);
    Ok(())
}

#[test]
fn concurrent_link_reassignment_keeps_only_the_winning_backlink() -> Result<()> {
    use fdl_core::table::{Doc, sample};
    let base = sample::demo(123);
    let tasks = &base.tables[0];
    let projects = &base.tables[1];
    let field = tasks.field_named("所属项目").unwrap();
    let back = field.opts.back.unwrap();
    let task = tasks.records[0].id;
    let before = document::encode(&base,None,"Links")?;
    let change = |index: usize| -> Result<Document> {
        let mut doc = Doc::new(base.clone());
        assert!(doc.set_cells(tasks.id, vec![(task, field.id, Value::Links(vec![projects.records[index].id]))]));
        document::encode(&doc.base,Some(&before),"Links")
    };
    let choices: Vec<_> = projects.records.iter().enumerate().filter(|(_,p)|
        tasks.records[0].get(field.id) != &Value::Links(vec![p.id])).map(|(idx,_)| idx).collect();
    let body = merge(&before,&change(choices[0])?,&change(choices[1])?)?;
    let merged = document::decode(&body)?;
    let Value::Links(target) = merged.tables[0].records[0].get(field.id) else { panic!("missing target") };
    assert_eq!(target.len(), 1);
    for project in &merged.tables[1].records {
        let contains = matches!(project.get(back), Value::Links(list) if list.contains(&task));
        assert_eq!(contains, target.contains(&project.id));
    }
    Ok(())
}

#[test]
fn legacy_header_edit_stays_visible_then_accepts_new_property_edits() -> Result<()> {
    use crate::model::Cover;
    let initial = Document::default();
    let graph = open(&seed(&initial)?)?;
    let mut a = render(&graph)?;
    a.icon = Some("🌿".into());
    edit(&graph, 15, &a)?;
    let mut legacy = a.clone();
    legacy.icon = Some("⭐".into());
    graph.set_peer_id(22)?;
    graph.get_map("note").insert("header", crate::docxml::serialize_header(&legacy))?;
    graph.commit();
    assert_eq!(render(&graph)?.icon, legacy.icon);
    let mut latest = render(&graph)?;
    latest.cover = Some(Cover {src:"assets/pic.png".into(),x:0.,y:0.});
    edit(&graph, 15, &latest)?;
    assert_eq!(render(&open(&graph.export(ExportMode::Snapshot)?)?)?, latest);
    Ok(())
}

#[test]
fn concurrent_board_insertions_at_the_same_depth_restore_deterministically() -> Result<()> {
    let scene = crate::whiteboard::Board::from_file(include_str!("../../../crates/core/tests/fixtures/board/all-elements.excalidraw"))?;
    let rect = scene.elements[0].clone();
    let blank = crate::whiteboard::file_doc(Default::default(), "Diagram");
    let insert = |id: &str| {
        let mut doc = blank.clone();
        let BlockKind::Board(b) = &mut doc.blocks[0].kind else { unreachable!() };
        let mut e = rect.clone();
        e.id = id.into();
        e.bound_elements = None;
        std::sync::Arc::make_mut(b).elements.push(e);
        doc
    };
    let doc = merge(&blank, &insert("a"), &insert("b"))?;
    let scene = crate::whiteboard::board_of(&doc).unwrap();
    assert_eq!(scene.elements.len(), 2);
    assert!(scene.elements[0].index < scene.elements[1].index);
    Ok(())
}
