// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// Copyright 2026 Fei Notes contributors. See LICENSES.md.
//! Independent replicas used by the offline diagnostic regression.
use super::*;
use crate::model::{BlockKind, RichText};

pub(in crate::cloud_sync) const TITLE: &str = "QA Sync Recovery DIAG_TITLE_PRIVATE";

fn page(edits: Vec<Edit>, uploaded: Vec<String>, token: &[u8]) -> Changes {
    Changes { retention: Some(retention::Receipt { ready: true, ..Default::default() }),
        edits, uploaded, token: Some(super::super::Bytes(token.to_vec())), more: false, legacy: false, room_access: None,
        upload_quota_exceeded: false, #[cfg(feature = "devtools")] cursor_replayed: false }
}

pub(in crate::cloud_sync) fn seed(journal: &mut Journal, store: &mut Store) -> Result<(String, Document, Document)> {
    let mut local = crate::docxml::parse("<p>DIAG_BODY_PRIVATE</p>
        <figure view-type=\"Card\"><source path=\"assets/files/DIAG_ATTACHMENT_PRIVATE.txt\" name=\"DIAG_ATTACHMENT_PRIVATE.txt\"/></figure>")?;
    let asset_folder = journal.root.join("assets/files");
    std::fs::create_dir_all(&asset_folder)?;
    std::fs::write(asset_folder.join("DIAG_ATTACHMENT_PRIVATE.txt"), b"DIAG_ATTACHMENT_BYTES_PRIVATE")?;
    local.title = RichText::plain(TITLE);
    let id = store.create_from(&local)?;
    journal.merge(&Default::default())?;
    journal.receive(page(vec![], journal.request()?.edits.into_iter().map(|edit| edit.id).collect(), b"DIAG_CURSOR_PRIVATE"))?;
    local = store.load_for_edit(&id, false)?;

    let remote = journal.text_state(&id)?.context("Missing synthetic common state")?;
    let mut received = local.clone();
    let left = crate::docxml::parse("<table><tr><td><p>Local table</p></td></tr></table>")?.blocks.remove(0);
    let mut right = crate::docxml::parse("<table><tr><td><p>Cloud table</p></td><td><p>Another cell</p></td></tr></table>")?.blocks.remove(0);
    right.id = left.id;
    let (BlockKind::Table(a), BlockKind::Table(b)) = (&left.kind, &mut right.kind) else { unreachable!() };
    b.rows[0][0].blocks[0].id = a.rows[0][0].blocks[0].id;
    local.blocks.push(left);
    received.blocks.push(right);
    for n in 1..=2 {
        local.blocks[0].text = RichText::plain(format!("DIAG_BODY_PRIVATE local {n}"));
        store.save(&id, &local)?;
        journal.merge(&Default::default())?;
    }
    let mut edits = vec![];
    for n in 1..=23 {
        received.blocks[0].text = RichText::plain(format!("DIAG_BODY_PRIVATE remote {n}"));
        let data = content::edit(&remote, journal.peer + 1, &received)?.context("Missing synthetic remote edit")?;
        edits.push(Edit { id: uuid::Uuid::new_v4().to_string(), note: id.clone(), data: super::super::Bytes(data), collaborator: false, author: None });
    }
    journal.receive(page(edits, vec![], b"DIAG_SIGNED_CURSOR_PRIVATE"))?;
    journal.merge(&Default::default())?;
    ensure!(journal.document_conflict(&id), "Synthetic collision must require review");
    let recoveries = journal.diagnostic_recoveries(Some(&id))?;
    let recovery = recoveries.cases.first().context("Missing synthetic diagnostics")?;
    ensure!((recovery.pending_uploads, recovery.pending_apply) == (2, 23), "Unexpected synthetic queue counts");
    Ok((id, local, received))
}
