//! Isolated protocol acceptance uses synthetic data and never touches the active library.
use crate::web_protocol::{Journal,State};
use crate::editor::core::{Core,EditKind};
use crate::docxml;
fn reopen(j:&Journal)->anyhow::Result<Journal>{Journal::new(serde_json::from_str(&serde_json::to_string(&j.state)?)?)}
fn exchange(a:&mut Journal,b:&mut Journal)->anyhow::Result<()> {
    let a_out=a.state.outbox.clone();let b_out=b.state.outbox.clone();
    a.import(&b_out,&a_out.iter().map(|e|e.id.clone()).collect::<Vec<_>>(),None)?;
    b.import(&a_out,&b_out.iter().map(|e|e.id.clone()).collect::<Vec<_>>(),None)?;
    Ok(())
}

fn editable_native_blocks() -> anyhow::Result<()> {
    use crate::model::{BlockKind, RichText};
    let mut writer = Journal::new(State::default())?;
    let mut reader = Journal::new(State::default())?;
    let id = writer.create(r#"<title>Mac 结构</title><countdown duration="60"/><sub-page-list/>
        <grid><column width-ratio="0.4"><p>第一列</p></column><column width-ratio="0.6"><p>第二列</p></column></grid>"#)?;
    exchange(&mut writer, &mut reader)?;
    let mut core = Core::new(writer.load(&id)?);
    assert!(!writer.read_only(&id, &core.doc));
    core.checkpoint(EditKind::Other);
    let BlockKind::Countdown(countdown) = &mut core.doc.blocks[0].kind else { anyhow::bail!("Missing countdown"); };
    countdown.duration = 90.0;
    core.doc.blocks[2].children[1].children[0].text = RichText::plain("Web 修改第二列");
    writer.edit(&id, &core, None)?;
    exchange(&mut writer, &mut reader)?;
    let updated = reopen(&reader)?.load(&id)?;
    assert_eq!(updated.blocks, core.doc.blocks);
    assert!(crate::web_protocol::unsupported(&docxml::parse("<future-widget/>")?).is_some());
    Ok(())
}

fn recover_independent_tables() -> anyhow::Result<()> {
    use crate::model::{Block, BlockKind, RichText, Table};
    use crate::web_protocol::content;
    fn table(block: &mut Block) -> &mut Table {
        let BlockKind::Table(table) = &mut block.kind else { panic!("Expected fixture table") };
        table
    }
    let base = docxml::parse("<title>表格恢复</title><p>共同正文</p>")?;
    let snapshot = content::seed(&base)?;
    let mut left_body = base.clone();
    let mut right_body = base;
    let left_table = docxml::parse("<table><tbody><tr><td><p>本地单元格</p></td></tr></tbody></table>")?.blocks.remove(0);
    let mut right_table = docxml::parse("<table><tbody><tr><td><p>云端单元格</p></td><td><p>第二列</p></td></tr></tbody></table>")?.blocks.remove(0);
    right_table.id = left_table.id;
    left_body.blocks.push(left_table);
    right_body.blocks.push(right_table);
    let left = content::open(&snapshot)?;
    let right = content::open(&snapshot)?;
    let local = content::edit(&left, 42, &left_body)?.unwrap();
    let remote = content::edit(&right, 43, &right_body)?.unwrap();
    table(&mut right_body.blocks[1]).rows[0][0].blocks[0].text = RichText::plain("补到的离线改动");
    let delayed = content::edit(&right, 43, &right_body)?.unwrap();
    left.import(&remote)?;
    right.import(&local)?;
    let mut merged = content::render(&left)?;
    assert_eq!(merged.blocks.len(), 3);
    assert_ne!(merged.blocks[1].id, merged.blocks[2].id);
    assert!(content::edit(&left, 42, &merged)?.is_none());
    merged.blocks.swap(1, 2);
    let ordered = content::edit(&left, 42, &merged)?.unwrap();
    right.import(&ordered)?;
    left.import_batch(&[delayed.clone(), delayed])?;
    let merged_after = content::render(&left)?;
    assert_eq!(merged_after, content::render(&right)?);
    assert_eq!(merged_after.blocks[1].id, merged.blocks[1].id);
    assert_eq!(merged_after.blocks[2].id, merged.blocks[2].id);
    assert!(merged_after.plain_text().contains("补到的离线改动"));
    assert!(merged_after.plain_text().contains("本地单元格"));
    assert!(merged_after.plain_text().contains("第二列"));
    Ok(())
}

pub(crate) fn park_gapped_private_import() -> anyhow::Result<()> {
    use anyhow::Context;
    use base64::{Engine, engine::general_purpose::STANDARD as B64};
    use crate::model::RichText;
    use crate::web_protocol::{content, Edit};
    let mut journal = Journal::new(State::default())?;
    let id = journal.create("<title>缺口同步</title><p>base</p>")?;
    journal.state.outbox.clear();
    let seed = B64.decode(journal.state.snapshots.get(&id).context("missing snapshot")?)?;
    let remote = content::open(&seed)?;
    let mut body = content::render(&remote)?;
    body.blocks[0].text = RichText::plain("base one");
    let u1 = content::edit(&remote, 77, &body)?.context("missing u1")?;
    body.blocks[0].text = RichText::plain("base one two");
    let u2 = content::edit(&remote, 77, &body)?.context("missing u2")?;
    body.blocks[0].text = RichText::plain("base one two three");
    let u3 = content::edit(&remote, 77, &body)?.context("missing u3")?;
    let before = journal.load(&id)?;
    let edit = Edit {
        id: uuid::Uuid::new_v4().to_string(),
        note: id.clone(),
        author: None,
        data: B64.encode(&u3),
    };
    journal.import(std::slice::from_ref(&edit), &[], Some("gap-cursor".into()))?;
    // Incomplete / gapped private changes must not abort; the readable body stays
    // and the payloads are parked for a later page that fills the gap.
    assert_eq!(journal.load(&id)?, before);
    assert!(journal.state.pending.contains_key(&id), "gapped import must park pending payloads");
    assert_eq!(journal.state.cursor.as_deref(), Some("gap-cursor"));
    let filled = [u1, u2, u3].into_iter().map(|bytes| Edit {
        id: uuid::Uuid::new_v4().to_string(),
        note: id.clone(),
        author: None,
        data: B64.encode(&bytes),
    }).collect::<Vec<_>>();
    journal.import(&filled, &[], Some("gap-filled".into()))?;
    assert!(!journal.state.pending.contains_key(&id));
    assert!(journal.load(&id)?.plain_text().contains("three"));
    Ok(())
}

pub(crate) fn park_document_conflict() -> anyhow::Result<State> {
    use crate::model::BlockKind;
    let mut local = Journal::new(State::default())?;
    let id = local.create("<title>需要处理的文档</title><p>共同正文</p>")?;
    let other = local.create("<title>另一篇文档</title><p>正常同步</p>")?;
    let mut cloud = reopen(&local)?;
    local.state.outbox.clear();
    cloud.state.outbox.clear();
    cloud.state.peer = "42".into();
    let mut local_doc = Core::new(local.load(&id)?);
    local_doc.doc.blocks.push(docxml::parse("<table><tbody><tr><td><p>本机单元格</p></td></tr></tbody></table>")?.blocks.remove(0));
    let mut cloud_doc = Core::new(cloud.load(&id)?);
    let mut competing = docxml::parse("<table><tbody><tr><td><p>iCloud 单元格</p></td><td><p>另一列</p></td></tr></tbody></table>")?.blocks.remove(0);
    let original = &local_doc.doc.blocks[1];
    competing.id = original.id;
    if let (BlockKind::Table(a), BlockKind::Table(b)) = (&original.kind, &mut competing.kind) {
        b.rows[0][0].blocks[0].id = a.rows[0][0].blocks[0].id;
    }
    cloud_doc.doc.blocks.push(competing);
    local.edit(&id, &local_doc, None)?;
    cloud.edit(&id, &cloud_doc, None)?;
    let mut other_doc = Core::new(cloud.load(&other)?);
    let text = other_doc.doc.blocks[0].id;
    other_doc.checkpoint(EditKind::Other);
    other_doc.replace_in_block(text, 0..0, "远端 ");
    cloud.edit(&other, &other_doc, None)?;

    let local_save = local.load(&id)?;
    let snapshot = local.state.snapshots[&id].clone();
    let local_queue = local.state.outbox.len();
    let incoming = &cloud.state.outbox;
    let edit = incoming.iter().find(|edit| edit.note == id).unwrap();
    local.import(incoming, &[], Some("conflict-page".into()))?;
    let mut restored = reopen(&local)?;
    restored.import(incoming, &[], Some("next-page".into()))?;
    assert_eq!(restored.state.cursor.as_deref(), Some("next-page"));
    assert_eq!(restored.state.snapshots[&id], snapshot);
    assert_eq!(restored.state.conflicts[&id], [edit.data.clone()]);
    assert_eq!(restored.state.outbox.len(), local_queue);
    assert_eq!(restored.load(&id)?, local_save);
    assert!(restored.workspace_entries().iter().any(|row| row.id == id));
    assert!(restored.withhold_upload(&id));
    assert!(!restored.withhold_upload(&other));
    assert_eq!(restored.load(&other)?, cloud.load(&other)?);
    Ok(restored.state)
}

fn verify_location_history() -> anyhow::Result<()> {
    use crate::web_protocol::CATALOGUE;
    let mut local = Journal::new(State::default())?;
    let target = local.create_folder("移动测试", None)?;
    let later_target = local.create_folder("另一处", None)?;
    let first = local.create("<title>第一篇</title><p>原正文</p>")?;
    let second = local.create("<title>第二篇</title><p>另一正文</p>")?;
    let edits = local.move_entries(&[first.clone(), second.clone()], Some(&target))?;
    assert_eq!(edits.len(), 2);
    local.rename(&first, "移动后改名")?;
    let body = local.state.snapshots[&first].clone();
    let queue = local.state.outbox.len();
    local.apply_location_history(&edits, false)?;
    assert_eq!(local.state.outbox.len(), queue + 1);
    assert_eq!(local.state.outbox.last().unwrap().note, CATALOGUE);
    assert!(local.meta(&first)?.parent.is_none() && local.meta(&second)?.parent.is_none());
    assert_eq!(local.state.snapshots[&first], body);
    local.apply_location_history(&edits, true)?;
    assert_eq!(local.meta(&first)?.parent.as_deref(), Some(target.as_str()));
    assert_eq!(local.meta(&second)?.parent.as_deref(), Some(target.as_str()));
    assert_eq!(local.load(&first)?.title.text, "移动后改名");

    let mut remote = Journal::new(State::default())?;
    remote.import(&local.state.outbox, &[], None)?;
    remote.move_entries(std::slice::from_ref(&second), Some(&later_target))?;
    local.import(&remote.state.outbox, &[], Some("move-page".into()))?;
    let queue = local.state.outbox.len();
    let index = local.state.snapshots[CATALOGUE].clone();
    assert!(local.apply_location_history(&edits, false).is_err());
    assert_eq!(local.state.snapshots[CATALOGUE], index);
    assert_eq!(local.state.outbox.len(), queue);
    assert_eq!(local.meta(&first)?.parent.as_deref(), Some(target.as_str()));
    assert_eq!(local.meta(&second)?.parent.as_deref(), Some(later_target.as_str()));

    let folder_move = local.move_entries(std::slice::from_ref(&target), Some(&later_target))?;
    local.apply_location_history(&folder_move, false)?;
    local.move_entries(std::slice::from_ref(&later_target), Some(&target))?;
    assert!(local.apply_location_history(&folder_move, true).is_err());
    assert!(local.meta(&target)?.parent.is_none());
    Ok(())
}

pub(crate) fn restore_compacted_library() -> anyhow::Result<State> {
    use crate::{cloud_checkpoint::{Anchor, Index, pack}, web_protocol::{ASSETS, CATALOGUE, Edit, content}};
    use base64::{Engine, engine::general_purpose::STANDARD as B64};

    let mut source = Journal::new(State::default())?;
    let folder = source.create_folder("检查点文件夹", None)?;
    let path = "assets/checks/recovered.txt";
    let asset = "历史文档附件".as_bytes();
    let fixture = format!("<title>检查点文档</title><p>共同正文</p><figure view-type=\"Card\"><source path=\"{path}\" name=\"recovered.txt\"/></figure>");
    let id = source.create_document(docxml::parse(&fixture)?, Some(&folder))?;
    source.import_tree(vec![], [(path.to_owned(), asset.to_vec())].into())?;
    let attachments = source.state.outbox.iter().filter(|edit| edit.note == ASSETS).cloned().collect::<Vec<_>>();
    let mut offline = Journal::new(State::default())?;
    offline.import(&source.state.outbox, &[], None)?;
    let original = B64.decode(&source.state.snapshots[&id])?;
    let anchor = Anchor { version: content::open(&original)?.oplog_vv(), recovery: true };
    let mut draft = Core::new(offline.load(&id)?);
    let block = draft.doc.blocks[0].id;
    draft.checkpoint(EditKind::Other);
    draft.replace_in_block(block, 0..0, "Chrome 离线 ");
    offline.edit(&id, &draft, None)?;
    let pending_upload = offline.state.outbox[0].id.clone();

    let mut remote = Core::new(source.load(&id)?);
    remote.checkpoint(EditKind::Other);
    let end = remote.doc.blocks[0].text.text.len();
    remote.replace_in_block(block, end..end, " Mac 检查点");
    source.edit(&id, &remote, None)?;
    let mut checkpoints = Vec::new();
    for (scope, versions) in [(CATALOGUE, vec![]), (id.as_str(), vec![anchor])] {
        let records = source.state.outbox.iter().filter(|edit| edit.note == scope).map(|edit| edit.id.clone()).collect();
        let body = B64.decode(&source.state.snapshots[scope])?;
        checkpoints.push(Edit { id: uuid::Uuid::new_v4().to_string(), note: scope.into(), author: None,
            data: B64.encode(pack(&Index { versions, records, ..Default::default() }, &body)?) });
    }
    let checkpoint_body = source.load(&id)?;
    source.state.outbox.clear();
    remote.checkpoint(EditKind::Other);
    let end = remote.doc.blocks[0].text.text.len();
    remote.replace_in_block(block, end..end, " Mac 后续");
    source.edit(&id, &remote, None)?;

    let mut clean = Journal::new(State::default())?;
    clean.import(&source.state.outbox, &[], Some("tail".into()))?;
    assert!(clean.state.pending.contains_key(&id));
    clean = reopen(&clean)?;
    clean.import(&checkpoints, &[], Some("checkpoint".into()))?;
    assert!(clean.state.pending.is_empty());
    assert_eq!(clean.state.cursor.as_deref(), Some("checkpoint"));
    assert_eq!(clean.meta(&id)?.parent.as_deref(), Some(folder.as_str()));
    assert_eq!(reopen(&clean)?.load(&id)?, source.load(&id)?);
    assert_eq!(clean.load(&id)?.blocks[0].id, block);

    offline.import(&checkpoints, &[], Some("checkpoint".into()))?;
    offline.import(&source.state.outbox, &[], Some("tail".into()))?;
    offline = reopen(&offline)?;
    assert_eq!(offline.state.outbox[0].id, pending_upload);
    let text = offline.load(&id)?.plain_text();
    assert!(text.contains("Chrome 离线") && text.contains("Mac 检查点") && text.contains("Mac 后续"));
    assert_eq!(offline.load(&id)?.blocks[0].id, block);
    clean.import(&checkpoints, &[], Some("replay".into()))?;
    assert_eq!(clean.load(&id)?, source.load(&id)?);
    let previews = clean.cloud_versions(&id)?.into_iter().map(|(_, _, preview)| preview).collect::<Vec<_>>();
    assert_eq!(previews.len(), 2, "Equivalent text operations should not duplicate iCloud versions");

    let body = B64.decode(&checkpoints[1].data)?;
    let mut invalid = checkpoints[1].clone();
    invalid.data = B64.encode(&body[..22]);
    let mut empty = Journal::new(State::default())?;
    assert!(empty.import(std::slice::from_ref(&invalid), &[], Some("broken".into())).is_err());
    assert!(empty.state.cursor.is_none());
    assert!(empty.state.received.is_empty());
    assert!(clean.import(&[invalid], &[], None).unwrap_err().to_string().contains("Immutable CloudKit record changed"));
    assert_eq!(clean.state.cursor.as_deref(), Some("replay"));
    assert_ne!(checkpoint_body, source.load(&id)?);

    let mut previous_build = serde_json::to_value(&clean.state)?;
    previous_build.as_object_mut().unwrap().remove("cloud_history");
    let mut migrated = Journal::new(serde_json::from_value(previous_build)?)?;
    assert!(migrated.state.cursor.is_none());
    migrated.import(&checkpoints, &[], Some("recovered".into()))?;
    migrated = reopen(&migrated)?;
    let versions = migrated.cloud_versions(&id)?;
    assert_eq!(versions.len(), 1);
    assert!(versions[0].2.contains("共同正文") && !versions[0].2.contains("Mac 检查点"));
    assert!(migrated.versions(&id).is_empty());
    assert!(migrated.restore_cloud_version(&id, versions[0].0).is_err());
    assert!(migrated.state.outbox.is_empty());
    migrated.import(&attachments, &[], Some("attachments".into()))?;
    let copy = migrated.restore_cloud_version(&id, versions[0].0)?;
    assert_ne!(copy, id);
    let copy = reopen(&migrated)?.load(&copy)?;
    assert_eq!(copy.title.text, crate::localized_format!("{} · 恢复副本", "{} · recovered", "检查点文档"));
    assert_eq!(copy.blocks[0].text.text, "共同正文");
    assert!(content::local_assets(&copy).contains(path));
    assert_eq!(B64.decode(&migrated.state.assets[path])?, asset);
    assert_eq!(migrated.load(&id)?, source.load(&id)?);
    assert!(migrated.state.outbox.iter().all(|edit| edit.note != id));
    assert!(offline.cloud_versions(&id)?.iter().any(|row| row.2.contains("Mac 检查点")));
    clean.import(&attachments, &[], Some("attachments".into()))?;
    Ok(clean.state)
}

pub fn run()->anyhow::Result<Vec<String>> {
    let mut results=Vec::new();
    editable_native_blocks()?;
    results.push("PASS: countdown, columns and sub-page list round-trip with editing; unknown imported blocks stay read-only".into());
    restore_compacted_library()?;
    results.push("PASS: native checkpoints restore a cold library, merge offline edits, preserve document and block IDs, and reject corrupt replay".into());
    results.push("PASS: a migrated journal rebuilds iCloud version history and restores an independent copy without changing the current document".into());
    let mut a=Journal::new(State::default())?;
    let id=a.create("<title>云同步验收</title>\n<p>左右</p>")?;
    let mut b=reopen(&a)?;b.state.peer="99123456".into();
    exchange(&mut a,&mut b)?;
    for round in 0..10 {
        let mut ac=Core::new(a.load(&id)?);let block=ac.doc.blocks[0].id;
        ac.checkpoint(EditKind::Other);ac.replace_in_block(block,0..0,&format!("Web{round} "));
        a.edit(&id,&ac,None)?;
        let mut bc=Core::new(b.load(&id)?);let block=bc.doc.blocks[0].id;let end=bc.doc.blocks[0].text.text.len();
        bc.checkpoint(EditKind::Other);bc.replace_in_block(block,end..end,&format!(" Mac{round}"));
        b.edit(&id,&bc,None)?;
        a=reopen(&a)?;b=reopen(&b)?;
        exchange(&mut a,&mut b)?;
        assert_eq!(a.load(&id)?,b.load(&id)?);
        let xml=docxml::serialize(&a.load(&id)?);assert!(xml.contains(&format!("Web{round}"))&&xml.contains(&format!("Mac{round}")));
    }
    results.push("PASS: 10 rounds of concurrent native protocol edits converge after journal restart".to_string());
    let updates=a.state.outbox.clone();let before=docxml::serialize(&b.load(&id)?);
    b.import(&updates,&[],Some("cursor-1".into()))?;b.import(&updates,&[],Some("cursor-1".into()))?;
    assert_eq!(docxml::serialize(&b.load(&id)?),before);
    results.push("PASS: replay is idempotent".to_string());
    let mut offline=Journal::new(State::default())?;
    let original=offline.create("<title>回执验证</title><p>已保存在本机的改动</p>")?;
    offline=reopen(&offline)?;
    let accepted=offline.state.outbox.iter().find(|edit| edit.note==original).unwrap().clone();
    let mut foreign=accepted.clone();
    foreign.note=uuid::Uuid::new_v4().to_string();
    let cursor=offline.state.cursor.clone();
    let before=offline.state.outbox.len();
    assert!(offline.import(&[foreign],&[],Some("wrong".into())).is_err());
    assert_eq!(offline.state.cursor,cursor);
    assert_eq!(offline.state.outbox.len(),before);
    offline.import(std::slice::from_ref(&accepted),&[],Some("verified".into()))?;
    let mut reopened=reopen(&offline)?;
    assert!(reopened.state.outbox.iter().all(|edit| edit.id!=accepted.id));
    assert_eq!(reopened.state.outbox.len(),before-1);
    assert_eq!(reopened.state.cursor.as_deref(),Some("verified"));
    assert!(reopened.load(&original)?.plain_text().contains("已保存在本机的改动"));
    reopened.import(&[accepted],&[],Some("next".into()))?;
    assert_eq!(reopened.state.outbox.len(),before-1);
    results.push("PASS: private pull acknowledges exactly one matching queued record and rejects a reused ID for another note".into());
    for n in 0..100 {a.create(&format!("<title>文档 {n}</title>\n<p>离线缓存</p>"))?;}
    let restored=reopen(&a)?;assert_eq!(restored.entries().len(),101);assert_eq!(restored.state.outbox.len(),a.state.outbox.len());
    results.push("PASS: 100-document library, pending edits and snapshots survive restart".to_string());
    let mut ac=Core::new(a.load(&id)?);let block=ac.doc.blocks[0].id;
    ac.checkpoint(EditKind::Other);ac.replace_in_block(block,0..0,"撤销测试");a.edit(&id,&ac,None)?;
    assert!(ac.undo());a.edit(&id,&ac,None)?;assert!(!a.load(&id)?.blocks[0].text.text.contains("撤销测试"));
    assert!(ac.redo());a.edit(&id,&ac,None)?;assert!(a.load(&id)?.blocks[0].text.text.contains("撤销测试"));
    results.push("PASS: undo/redo survives CRDT capture".to_string());
    let mut source=Journal::new(State::default())?;
    let fresh=source.create("<title>分页恢复</title><p>起点</p>")?;
    let initial=source.state.outbox.clone();source.state.outbox.clear();
    let mut core=Core::new(source.load(&fresh)?);let block=core.doc.blocks[0].id;
    core.checkpoint(EditKind::Other);core.replace_in_block(block,0..0,"后到的依赖 ");source.edit(&fresh,&core,None)?;
    let mut target=Journal::new(State::default())?;
    target.import(&source.state.outbox,&[],Some("page-1".into()))?;
    target=reopen(&target)?;target.import(&initial,&[],Some("page-2".into()))?;
    assert_eq!(target.load(&fresh)?,source.load(&fresh)?);
    assert!(target.state.pending.is_empty());
    results.push("PASS: causally out-of-order CloudKit pages survive restart and converge".to_string());

    let mut catalogue = Journal::new(State::default())?;
    let folder = catalogue.create_folder("项目资料", None)?;
    assert!(catalogue.state.outbox.iter().all(|edit| edit.note != folder));
    let nested = catalogue.create_document(docxml::parse("<title>验收清单</title><p>内容</p>")?, Some(&folder))?;
    catalogue.update_meta(&nested, |meta| meta.pinned = true)?;
    let mut receiver = Journal::new(State::default())?;
    receiver.import(&catalogue.state.outbox, &[], None)?;
    let mut receiver = reopen(&receiver)?;
    assert_eq!(receiver.meta(&nested)?.parent.as_deref(), Some(folder.as_str()));
    assert!(receiver.meta(&nested)?.pinned);
    assert!(receiver.workspace_entries().iter().any(|row| row.id == folder && row.meta.folder.as_deref() == Some("项目资料")));

    let destination = catalogue.create_folder("归档", None)?;
    let existing = catalogue.create_document(docxml::parse("<title>已有文档</title><p>内容</p>")?, Some(&destination))?;
    catalogue.set_parent(&existing, Some(&destination))?;
    let moved = catalogue.set_parent(&nested, Some(&destination))?;
    assert!(moved.order > catalogue.meta(&existing)?.order);
    catalogue.rename(&nested, "跨端验收清单")?;
    catalogue.rename(&destination, "项目归档")?;
    catalogue.update_meta(&nested, |meta| meta.starred = 100)?;
    catalogue.set_parent(&folder, Some(&destination))?;
    let before = catalogue.state.outbox.len();
    assert!(catalogue.set_parent(&destination, Some(&folder)).is_err());
    assert!(catalogue.set_parent(&nested, Some(&existing)).is_err());
    assert_eq!(catalogue.state.outbox.len(), before);
    receiver.import(&catalogue.state.outbox, &[], None)?;
    let mut receiver = reopen(&receiver)?;
    assert_eq!(receiver.meta(&nested)?.parent.as_deref(), Some(destination.as_str()));
    assert_eq!(receiver.meta(&nested)?.starred, 100);
    assert!(receiver.meta(&nested)?.pinned);
    assert_eq!(receiver.load(&nested)?.title.text, "跨端验收清单");
    assert_eq!(receiver.meta(&destination)?.folder.as_deref(), Some("项目归档"));
    assert_eq!(receiver.meta(&folder)?.parent.as_deref(), Some(destination.as_str()));
    let shared = catalogue.create_folder("共享文件夹", None)?;
    catalogue.update_meta(&shared, |meta| meta.share_root = Some(shared.clone()))?;
    receiver.import(&catalogue.state.outbox, &[], None)?;
    assert!(!receiver.can_manage(&shared));
    assert!(receiver.set_parent(&nested, Some(&shared)).is_err());
    assert!(receiver.create_folder("未授权的修改", Some(&shared)).is_err());
    results.push("PASS: folder creation, moves, rename, pin and favorites survive replay; shared folders use their own access path".to_string());
    let mut batch = Journal::new(State::default())?;
    let folder = batch.create_folder("工作区", None)?;
    let doc = batch.create("<title>批量选中的文档</title><p>内容</p>")?;
    let scene = crate::whiteboard::Board::from_file(include_str!("../crates/core/tests/fixtures/board/all-elements.excalidraw"))?;
    let board = batch.create_board("批量选中的画板", &scene, None)?;
    assert!(!batch.read_only(&board, &batch.load(&board)?));
    let before = batch.state.outbox.len();
    assert!(batch.move_entries(&[doc.clone(), folder.clone()], Some(&folder)).is_err());
    assert!(batch.meta(&doc)?.parent.is_none());
    assert_eq!(batch.state.outbox.len(), before);
    batch.move_entries(&[doc.clone(), board.clone()], Some(&folder))?;
    assert_eq!(batch.state.outbox.len(), before + 1);
    let mut roundtrip = Journal::new(State::default())?;
    exchange(&mut batch, &mut roundtrip)?;
    let entry = roundtrip.workspace_entries().into_iter().find(|e| e.id == board).unwrap();
    assert_eq!(entry.meta.kind, crate::store::DocKind::Board);
    assert_eq!(entry.meta.parent.as_deref(), Some(folder.as_str()));
    assert_eq!(roundtrip.meta(&doc)?.parent.as_deref(), Some(folder.as_str()));
    assert_eq!(crate::whiteboard::board_of(&roundtrip.load(&board)?).unwrap().scene_json(), scene.scene_json());
    results.push("PASS: batch moves commit atomically and native board kind and scene survive replay".into());

    let mut history = Journal::new(State::default())?;
    history.state.settings.set_history_limit(2);
    let note = history.create(r#"<title>发布检查</title><p>第一版</p><figure><source path="assets/fixture.txt" name="fixture.txt"/></figure>"#)?;
    let original = history.load(&note)?;
    assert!(history.save_version(&note)?);
    assert!(!history.save_version(&note)?);
    let first = history.versions(&note).remove(0).name;
    history.set_version_label(&note, &first, Some("  发布前  "))?;
    let mut next = Core::new(original.clone());
    next.checkpoint(EditKind::Other);
    next.replace_in_block(original.blocks[0].id, 0..original.blocks[0].text.text.len(), "第二版");
    history.edit(&note, &next, None)?;
    assert_eq!(history.versions(&note).len(), 1);
    let mut replica = Journal::new(State::default())?;
    exchange(&mut history, &mut replica)?;
    history = reopen(&history)?;
    assert_eq!(history.state.settings.history_limit(), 2);
    assert_eq!(history.versions(&note)[0].label.as_deref(), Some("发布前"));
    let before = history.state.outbox.len();
    assert!(history.restore_version(&note, "missing").is_err());
    assert_eq!(history.state.outbox.len(), before);
    let restored = history.restore_version(&note, &first)?;
    assert_eq!(restored, original);
    assert_eq!(history.state.outbox.len(), before + 1);
    let versions = history.versions(&note);
    assert_eq!(versions.len(), 2);
    assert_eq!(history.version_document(&note, &versions[0].name)?, next.doc);
    exchange(&mut history, &mut replica)?;
    assert_eq!(replica.load(&note)?, original);
    assert!(replica.versions(&note).is_empty());
    history.delete_version(&note, &first)?;
    assert_eq!(reopen(&history)?.versions(&note).len(), 1);
    results.push("PASS: named versions and retention survive reopening, restore keeps the displaced version and replays with stable block IDs".into());

    // Bad incoming locations cannot make the native sidebar infinitely recurse.
    receiver.update_meta(&destination, |meta| meta.parent = Some(nested.clone()))?;
    let rows = receiver.workspace_entries();
    assert_eq!(rows.iter().filter(|row| row.meta.parent.is_none()).count(), 2);
    assert_eq!(receiver.meta(&destination)?.parent.as_deref(), Some(nested.as_str()));
    results.push("PASS: desktop catalogue projection preserves folders, metadata, and a cycle-safe tree".to_string());

    let mut library = Journal::new(State::default())?;
    let parent = library.create_folder("资料", None)?;
    let folder = library.create_folder("项目", Some(&parent))?;
    let document = library.create_document(docxml::parse("<title>进展</title><p>草稿</p>")?, Some(&folder))?;
    let mut other = Journal::new(State::default())?;
    exchange(&mut library, &mut other)?;
    library.rename(&document, "断网时更新标题")?;
    let size = library.state.outbox.len();
    library.trash_entries(&[(folder.clone(), None), (document.clone(), Some(folder.clone()))])?;
    assert_eq!(library.state.outbox.len(), size + 1);
    library = reopen(&library)?;
    assert!(library.state.held.is_empty());
    assert!(library.load(&document).is_err());
    assert_eq!(library.list_trash().into_iter().map(|r| r.id).collect::<Vec<_>>(), [folder.clone()]);
    exchange(&mut library, &mut other)?;
    assert_eq!(other.list_trash()[0].parent.as_deref(), Some(parent.as_str()));
    assert!(!other.restore(&folder)?);
    exchange(&mut library, &mut other)?;
    assert_eq!(library.meta(&document)?.parent.as_deref(), Some(folder.as_str()));
    assert_eq!(library.load(&document)?.title.text, "断网时更新标题");
    assert!(library.list_trash().is_empty());
    library.trash_entries(&[(folder.clone(), None), (document.clone(), Some(folder.clone()))])?;
    library.trash_entries(&[(parent.clone(), None)])?;
    assert!(library.restore(&folder)?);
    let library = reopen(&library)?;
    assert!(library.meta(&folder)?.parent.is_none());
    assert_eq!(library.meta(&document)?.parent.as_deref(), Some(folder.as_str()));
    assert_eq!(library.list_trash()[0].id, parent);
    results.push("PASS: grouped trash and restore preserve IDs, pending content and original or fallback location across replay".to_string());

    let mut source = Journal::new(State::default())?;
    let folder = source.create_folder("整批删除文件夹", None)?;
    let child = source.create_document(docxml::parse("<title>原 ID</title><p>保留的正文。</p>")?, Some(&folder))?;
    let sibling = source.create("<title>同批独立文档</title>")?;
    let original = source.load(&child)?;
    let mut replica = Journal::new(State::default())?;
    exchange(&mut source, &mut replica)?;
    let deleted = source.trash_with_history(&[(folder.clone(), None), (child.clone(), Some(folder.clone())), (sibling.clone(), None)])?;
    exchange(&mut source, &mut replica)?;
    assert_eq!(replica.list_trash().len(), 2);
    source.apply_lifecycle_history(&deleted, false)?;
    exchange(&mut source, &mut replica)?;
    assert!(replica.list_trash().is_empty());
    assert_eq!(replica.load(&child)?, original);
    let extra = source.create_folder("晚到的子目录", Some(&folder))?;
    let previous = source.state.outbox.len();
    assert!(source.apply_lifecycle_history(&deleted, true).is_err());
    assert_eq!(source.state.outbox.len(), previous);
    assert!(source.can_manage(&extra) && source.can_manage(&sibling));
    source.move_entries(&[extra.clone()], None)?;
    source.apply_lifecycle_history(&deleted, true)?;
    let (moved, restored) = source.restore_with_history(&folder)?;
    assert!(!moved);
    assert_eq!(source.meta(&child)?.parent.as_deref(), Some(folder.as_str()));
    source.apply_lifecycle_history(&restored, false)?;
    assert_eq!(source.list_trash().len(), 2);
    source.apply_lifecycle_history(&restored, true)?;
    exchange(&mut source, &mut replica)?;
    assert_eq!(replica.load(&child)?, original);
    assert_eq!(replica.list_trash().into_iter().map(|row| row.id).collect::<Vec<_>>(), [sibling.clone()]);
    source.apply_lifecycle_history(&restored, false)?;
    source.purge_trash(&[folder.clone()])?;
    let queue = source.state.outbox.len();
    assert!(source.apply_lifecycle_history(&restored, true).is_err());
    assert_eq!(source.state.outbox.len(), queue);
    assert!(source.can_manage(&extra));
    results.push("PASS: batch delete and explicit restore undo and redo preserve group, bodies and directory; later children and purged items stop the whole history operation".into());

    use base64::{Engine, engine::general_purpose::STANDARD as B64};
    use crate::web_protocol::{CATALOGUE, Edit, content};
    let mut library = library;
    library.rename(&document, "等待同步的修改")?;
    let marker = content::open(&B64.decode(&library.state.snapshots[CATALOGUE])?)?;
    marker.set_peer_id(0x8b99)?;
    let version = marker.oplog_vv();
    marker.get_map("purged-entries").insert(&document, true)?;
    marker.commit();
    let purge = Edit { id: uuid::Uuid::new_v4().to_string(), note: CATALOGUE.into(), author: None, data: B64.encode(marker.export(loro::ExportMode::updates(&version))?) };
    library.import(&[purge], &[], None)?;
    let mut library = reopen(&library)?;
    assert!(library.state.held.contains(&document));
    assert!(library.restore(&document).is_err());
    assert_eq!(library.load(&document)?.title.text, "等待同步的修改");
    assert!(library.read_only(&document, &library.load(&document)?));
    assert!(library.offline_recoveries().iter().any(|(id, _)| id == &document));
    let copy = library.resolve_offline_recovery(&document, true)?.unwrap();
    assert_ne!(copy, document);
    assert!(library.load(&document).is_err() && library.restore(&document).is_err());
    assert!(library.state.outbox.iter().all(|edit| edit.note != document));
    assert!(library.state.outbox.iter().any(|edit| edit.note == copy));
    assert!(reopen(&library)?.load(&copy)?.title.text.starts_with("等待同步的修改"));
    assert!(library.resolve_offline_recovery(&document, true).is_err());
    results.push("PASS: permanent deletion observed from Mac blocks restore and retains pending edits as a recovery copy".to_string());

    let mut sender = Journal::new(State::default())?;
    let root = sender.create_folder("待彻底删除", None)?;
    let child = sender.create_document(docxml::parse("<title>组内文档</title><p>离线正文</p>")?, Some(&root))?;
    let kept = sender.create("<title>同库的其他文档</title><p>继续保留</p>")?;
    assert!(sender.save_version(&child)?);
    let mut receiver = Journal::new(State::default())?;
    exchange(&mut sender, &mut receiver)?;
    sender.rename(&child, "主动移除版本")?;
    sender.trash_entries(&[(root.clone(), None), (child.clone(), Some(root.clone()))])?;
    let trash = sender.state.outbox.clone();
    receiver.import(&trash, &[], None)?;
    // A stale confirmation leaves all of its items intact.
    let before = serde_json::to_string(&sender.state)?;
    assert!(sender.purge_trash(&[root.clone(), kept.clone()]).is_err());
    assert_eq!(serde_json::to_string(&sender.state)?, before);

    receiver.restore(&root)?;
    receiver.rename(&child, "另一个设备离线恢复后修改")?;
    let concurrent = receiver.state.outbox.clone();
    sender.purge_trash(&[root.clone()])?;
    assert!(sender.list_trash().is_empty());
    assert!(sender.versions(&child).is_empty());
    assert!(!sender.state.snapshots.contains_key(&child));
    assert!(sender.state.outbox.iter().all(|edit| edit.note != child));
    // The wire marker uses the same deletion clock type read by Mac.
    let catalogue = content::open(&B64.decode(&sender.state.snapshots[CATALOGUE])?)?;
    let recorded = catalogue.get_map("purged-entries").get(&child).unwrap().into_value().unwrap();
    let _: loro::VersionVector = serde_json::from_str(recorded.as_string().unwrap().as_str())?;
    receiver.import(&sender.state.outbox, &[], None)?;
    assert!(receiver.state.held.contains(&child));
    assert_eq!(receiver.load(&child)?.title.text, "另一个设备离线恢复后修改");
    assert_eq!(receiver.resolve_offline_recovery(&child, false)?, None);
    let receiver = reopen(&receiver)?;
    assert!(receiver.offline_recoveries().is_empty() && receiver.load(&child).is_err());
    assert!(receiver.state.outbox.iter().all(|edit| edit.note != child));
    sender = reopen(&sender)?;
    sender.import(&concurrent, &[], None)?;
    assert!(sender.restore(&root).is_err());
    assert!(sender.load(&child).is_err());
    assert!(!sender.state.snapshots.contains_key(&child));
    assert_eq!(sender.load(&kept)?.title.text, "同库的其他文档");
    results.push("PASS: browser permanent deletion drops local versions, preserves concurrent recovery, and blocks resurrection across replay".to_string());

    let mut retention = Journal::new(State::default())?;
    let folder = retention.create_folder("到期文件夹", None)?;
    let child = retention.create_document(docxml::parse("<title>较晚删除的子文档</title><p>保留正文</p>")?, Some(&folder))?;
    let restored = retention.create("<title>已恢复的文档</title><p>保留正文</p>")?;
    let receiving = retention.create("<title>等待接收的文档</title><p>保留正文</p>")?;
    retention.trash_entries(&[(folder.clone(), None), (child.clone(), Some(folder.clone())), (restored.clone(), None), (receiving.clone(), None)])?;
    let mut remote = Journal::new(State::default())?;
    exchange(&mut retention, &mut remote)?;
    remote.restore(&restored)?;
    let deleted = retention.list_trash().into_iter().find(|row| row.id == folder).unwrap().deleted;
    let expires = deleted + crate::store::TRASH_DAYS * 86_400;
    assert!(!retention.expire_trash(expires - 1)?);
    let catalogue = content::open(&B64.decode(&retention.state.snapshots[CATALOGUE])?)?;
    catalogue.set_peer_id(0xf105)?;
    let previous = catalogue.oplog_vv();
    catalogue.get_map(format!("entry-{child}")).insert("life", serde_json::json!({ "Trash": {"deleted": deleted+1, "root":folder} }).to_string())?;
    catalogue.commit();
    let later_child = Edit { id: uuid::Uuid::new_v4().to_string(), note: CATALOGUE.into(), author: None,
        data: B64.encode(catalogue.export(loro::ExportMode::updates(&previous))?) };
    retention.import(std::slice::from_ref(&later_child), &[], None)?;
    remote.import(&[later_child], &[], None)?;
    exchange(&mut remote, &mut retention)?;
    retention.state.pending.insert(receiving.clone(), vec![]);
    assert!(retention.expire_trash(expires)?);
    assert_eq!(retention.state.outbox.len(), 1);
    assert!(retention.restore(&folder).is_err());
    assert!(retention.list_trash().iter().any(|row| row.id == child));
    assert!(retention.list_trash().iter().any(|row| row.id == receiving));
    assert_eq!(retention.load(&restored)?.title.text, "已恢复的文档");
    assert!(!retention.expire_trash(expires)?);
    exchange(&mut retention, &mut remote)?;
    assert!(remote.restore(&folder).is_err());
    assert_eq!(reopen(&remote)?.load(&restored)?.title.text, "已恢复的文档");
    results.push("PASS: trash expiry matches the 30-day boundary, keeps younger children and incomplete bodies, and respects a received restore".into());

    use crate::web_protocol::SharedMark;
    use loro::{ExportMode, LoroDoc};
    let id = "96b80a90-34c1-466a-a4af-0784b46eb908";
    let native = LoroDoc::new(); native.set_peer_id(91)?;
    let map = native.get_map("shared-personal-preferences");
    map.insert(&format!("legacy:pin:{id}"), "1")?;
    map.insert(&format!("legacy:star:{id}"), "1795149440000")?;
    native.commit();
    let seed = Edit { id: uuid::Uuid::new_v4().to_string(), note: CATALOGUE.into(), author: None, data: B64.encode(native.export(ExportMode::Snapshot)?) };
    let mut marks = Journal::new(State::default())?;
    marks.import(&[seed.clone()], &[], None)?;
    assert_eq!(marks.shared_mark(id, SharedMark::Star), Some(1795149440));
    marks.set_shared_mark(id, SharedMark::Star, 0)?;
    marks.set_shared_mark(id, SharedMark::Pin, 0)?;
    assert_eq!(marks.state.outbox.len(), 2);
    for edit in &marks.state.outbox {
        assert_eq!(edit.note, CATALOGUE);
        native.import(&B64.decode(&edit.data)?)?;
    }
    for field in ["pin", "star"] {
        let raw = map.get(&format!("{field}:{id}")).unwrap().into_value().unwrap();
        assert_eq!(raw.as_string().unwrap().as_str(), "0");
    }
    marks = reopen(&marks)?;
    marks.import(&[seed], &[], None)?;
    assert_eq!(marks.shared_mark(id, SharedMark::Pin), Some(0));
    assert_eq!(marks.shared_mark(id, SharedMark::Star), Some(0));
    assert!(marks.state.snapshots.keys().all(|key| key == CATALOGUE));
    results.push("PASS: shared mark clears use native catalogue keys and supersede legacy values after reopening".into());

    let mut owner = Journal::new(State::default())?;
    owner.import_tree(vec![crate::web_protocol::NewEntry { id: id.into(),
        meta: crate::store::Meta { share_root: Some(id.into()), ..Default::default() },
        document: Some(docxml::parse("<title>共享原文</title><p>合成内容</p>")?) }], Default::default())?;
    let body = owner.state.snapshots[id].clone();
    owner.state.outbox.clear();
    owner.set_owned_share_mark(id, SharedMark::Pin, 1)?;
    owner.set_owned_share_mark(id, SharedMark::Star, 1795149445)?;
    assert_eq!(owner.state.outbox.len(), 2);
    assert!(owner.state.outbox.iter().all(|edit| edit.note == CATALOGUE));
    assert_eq!(owner.state.snapshots[id], body);
    let mut owner = reopen(&owner)?;
    assert!(owner.owned_shared_document(id).unwrap().pinned);
    assert_eq!(owner.owned_shared_document(id).unwrap().starred, 1795149445);
    owner.set_owned_share_mark(id, SharedMark::Star, 0)?;
    assert_eq!(owner.owned_shared_document(id).unwrap().starred, 0);
    assert!(owner.update_meta(id, |meta| meta.parent = Some(id.into())).is_err());
    results.push("PASS: owner share marks use personal metadata without changing the shared body or location".into());

    use crate::tree::{DropPosition, Tree};
    let mut tree = Journal::new(State::default())?;
    let target = tree.create_folder("移入测试目录", None)?;
    let descendant = tree.create_folder("子目录", Some(&target))?;
    let a = tree.create("<title>排序一</title><p>合成正文</p>")?;
    let b = tree.create("<title>排序二</title><p>另一份正文</p>")?;
    let snap_a = tree.state.snapshots[&a].clone();
    let meta_a = tree.meta(&a)?;
    tree.initialize_manual_order()?;
    let initialized = tree.state.outbox.len();
    tree.initialize_manual_order()?;
    assert_eq!(tree.state.outbox.len(), initialized);
    tree.reorder_personal(&a, &b, DropPosition::Before)?;
    let roots = tree.workspace_entries();
    let mut pair = Tree::new(&roots).children(None).iter().filter(|entry| entry.id == a || entry.id == b).map(|entry| &entry.id).cloned().collect::<Vec<_>>();
    assert_eq!(pair, [a.clone(), b.clone()]);
    let reordered = tree.reorder_personal(&a, &b, DropPosition::After)?;
    let roots = tree.workspace_entries();
    pair = Tree::new(&roots).children(None).iter().filter(|entry| entry.id == a || entry.id == b).map(|entry| &entry.id).cloned().collect();
    assert_eq!(pair, [b.clone(), a.clone()]);
    tree.apply_location_history(&reordered, false)?;
    assert!(tree.meta(&a)?.top_order < tree.meta(&b)?.top_order);
    tree.apply_location_history(&reordered, true)?;
    assert!(tree.meta(&b)?.top_order < tree.meta(&a)?.top_order);
    let before_move = tree.state.outbox.len();
    tree.reorder_personal(&a, &target, DropPosition::Into)?;
    let placement = tree.meta(&a)?;
    assert_eq!((placement.parent.as_deref(), placement.order, placement.top_order), (Some(target.as_str()), 2, None));
    assert_eq!(placement.modified, meta_a.modified);
    assert_eq!(tree.state.snapshots[&a], snap_a);
    assert_eq!(tree.state.outbox.len(), before_move + 1);
    assert_eq!(tree.state.outbox.last().unwrap().note, CATALOGUE);
    assert!(tree.reorder_personal(&target, &descendant, DropPosition::Into).is_err());
    assert!(tree.reorder_personal(&a, &b, DropPosition::Into).is_err());
    assert_eq!(tree.state.outbox.len(), before_move + 1);
    let mut replay = Journal::new(State::default())?;
    replay.import(&tree.state.outbox, &[], None)?;
    let replay = reopen(&replay)?;
    assert_eq!(replay.meta(&a)?.parent, Some(target));
    assert_eq!(replay.load(&a)?, tree.load(&a)?);
    results.push("PASS: private tree drag preserves IDs and bodies, projects native location order, and rejects cycles".into());
    verify_location_history()?;
    results.push("PASS: move undo and redo replay only locations, preserve later titles and refuse stale batches and cycles atomically".into());

    recover_independent_tables()?;
    results.push("PASS: overlapping legacy table IDs retain both tables, stable order, and late cell edits".into());
    let mut journal = Journal::new(State::default())?;
    let id = journal.create("<title>表格历史</title><p>已保存</p>")?;
    let before = journal.load(&id)?;
    let queue_size = journal.state.outbox.len();
    let mut core = Core::new(before.clone());
    core.checkpoint(EditKind::Other);
    core.replace_in_block(before.blocks[0].id, 0..0, "一个待保存的组 ");
    core.checkpoint(EditKind::Other);
    core.doc.blocks.push(core.doc.blocks[0].clone());
    assert!(core.cloud_save_steps(None).len() > 1);
    assert!(journal.edit(&id, &core, None).is_err());
    assert_eq!(journal.load(&id)?, before);
    assert_eq!(journal.state.outbox.len(), queue_size);
    assert_eq!(reopen(&journal)?.load(&id)?, before);
    results.push("PASS: rejected duplicate block IDs do not partially apply an earlier edit in the batch".into());
    park_gapped_private_import()?;
    results.push("PASS: a gapped private Loro import parks pending changes without aborting and converges once the missing counters arrive".into());
    park_document_conflict()?;
    results.push("PASS: a table conflict keeps the local document, incoming branch and upload queue across restart while other documents sync".into());
    crate::web_conflict::verify()?;
    results.push("PASS: conflict review isolates received history and creates idempotent, atomic copies without rewriting the original".into());

    Ok(results)
}
