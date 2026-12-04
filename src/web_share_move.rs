// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// Copyright 2026 Fei Notes contributors. See LICENSES.md.
//! Moving an owned original across the private and shared CloudKit zones.
use super::*;
use sha2::{Digest, Sha256};

#[derive(Serialize, Deserialize)]
pub(crate) struct PendingMove {
    root: String,
    destination: String,
    items: BTreeMap<String, Item>,
    pub(crate) awaiting: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) paused: Option<PauseReason>,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
pub(crate) enum PauseReason { SourceChanged, DestinationChanged }

#[derive(Serialize, Deserialize)]
struct Item { parent: String, revision: String }

impl PendingMove {
    pub(crate) fn includes(&self, id: &str) -> bool { self.items.contains_key(id) }
    pub(crate) fn ready(&self) -> bool { self.awaiting.is_empty() && self.paused.is_none() }
    pub(crate) fn source_ids(&self) -> impl Iterator<Item = &String> { self.items.keys() }
}

impl Journal {
    fn share_move_revision(&self, id: &str, meta: &Meta) -> Result<String> {
        let mut fingerprint = Sha256::new();
        fingerprint.update(serde_json::to_vec(&Self::catalogue_fields(meta)?)?);
        if meta.folder.is_none() {
            let doc = self.load(id)?;
            // The payload retains IDs that DocxXML serializes only as structure.
            let mut blocks = Vec::new();
            doc.for_each_block(|block| blocks.push((block.id.0, crate::store::blocks::Payload::encode(block))));
            fingerprint.update(serde_json::to_vec(&blocks)?);
            fingerprint.update(docxml::serialize(&doc));
        }
        Ok(format!("{:x}", fingerprint.finalize()))
    }

    fn prepare_share_move(&self, shared: &Self, root: &str, destination: &str, selected: &[String]) -> Result<(PendingMove, Vec<Edit>)> {
        ensure!(!selected.is_empty(), "请选择要移动的文档或文件夹");
        ensure!(self.live_meta(root)?.share_root.as_deref() == Some(root) && self.meta(root)?.folder.is_some(), "自有共享文件夹暂不可用");
        ensure!(destination == root || shared.in_shared_folder(root, destination), "目标不在此共享文件夹内");
        shared.import_destination(Some(destination))?;
        let source: BTreeMap<_, _> = self.catalogue_positions().into_iter().collect();
        let mut ids = BTreeSet::new();
        let mut remaining = selected.to_vec();
        while let Some(id) = remaining.pop() {
            if !ids.insert(id.clone()) { continue; }
            let meta = self.personal_meta(&id)?;
            ensure!(!meta.local() && !self.withhold_upload(&id)
                && !self.state.shared_moves.values().any(|transfer| transfer.includes(&id)), "所选项目无法移入共享文件夹");
            if meta.folder.is_some() {
                remaining.extend(source.iter().filter(|(_, row)| row.parent.as_deref() == Some(&id)).map(|(child, _)| child.clone()));
            }
        }
        let mut items = BTreeMap::new();
        let mut assets = BTreeMap::new();
        let mut bodies = Vec::new();
        let catalogue = shared.docs[CATALOGUE].fork();
        catalogue.set_peer_id(self.state.peer.parse()?)?;
        let before = catalogue.oplog_vv();
        for id in ids.iter() {
            ensure!(shared.life(id).is_none(), "共享文件夹已包含此项目");
            let meta = source.get(id).context("所选项目已不可用")?;
            let parent = meta.parent.as_ref().filter(|parent| ids.contains(*parent)).map_or(destination, String::as_str);
            ensure!(id != parent, "不能移动到自身或其子目录");
            let item = Item { parent: parent.into(), revision: self.share_move_revision(id, meta)? };
            if meta.folder.is_none() {
                let doc = self.load(id)?;
                for path in content::local_assets(&doc) {
                    let bytes = self.state.assets.get(&path).context("请等待文档附件同步完成后重试")?;
                    assets.insert(path, B64.decode(bytes)?);
                }
                // Seed only the visible revision. The private CRDT log can
                // include deleted text and must stay in the personal zone.
                bodies.push(make_edit(id, &content::seed(&doc)?)?);
            }
            let metadata = Meta { folder: meta.folder.clone(), kind: meta.kind, markdown: meta.markdown,
                created: meta.created, modified: meta.modified, parent: Some(parent.into()), ..Meta::default() };
            catalogue.get_map("entries").insert(id, true)?;
            let entry = catalogue.get_map(format!("entry-{id}"));
            for (key, value) in Self::catalogue_fields(&metadata)? { entry.insert(&key, serde_json::to_string(&value)?)?; }
            items.insert(id.clone(), item);
        }
        catalogue.commit();
        let mut edits = shared.prepare_assets(assets)?.edits;
        edits.extend(bodies);
        edits.push(make_edit(CATALOGUE, &catalogue.export(ExportMode::updates(&before))?)?);
        // Upload immutable assets and bodies before making them discoverable in
        // the shared catalogue, even when a large transfer spans several batches.
        let awaiting = edits.iter().map(|edit| edit.id.clone()).collect();
        Ok((PendingMove { root: root.into(), destination: destination.into(), items, awaiting, paused: None }, edits))
    }

    pub(crate) fn stage_share_move(&mut self, key: &str, shared: &Self, root: &str, destination: &str, selected: &[String]) -> Result<()> {
        ensure!(!self.state.shared_moves.contains_key(key), "此共享文件夹已有一批文档正在移入");
        let (transfer, edits) = self.prepare_share_move(shared, root, destination, selected)?;
        self.state.shared_moves.insert(key.into(), transfer);
        self.state.shared_pending_edits.entry(key.into()).or_default().extend(edits);
        Ok(())
    }

    pub(crate) fn check_share_move_source(&self, transfer: &PendingMove) -> Result<()> {
        ensure!(self.live_meta(&transfer.root)?.share_root.as_deref() == Some(&transfer.root), "共享目标已变更，原文仍保留在我的文档");
        ensure!(!self.catalogue_positions().iter().any(|(id, meta)| !transfer.includes(id) &&
            meta.parent.as_deref().is_some_and(|parent| transfer.includes(parent))), "移动期间原文件夹有更新，已保留在我的文档");
        for (id, item) in &transfer.items {
            let source = self.personal_meta(id)?;
            ensure!(!self.withhold_upload(id) && self.share_move_revision(id, &source)? == item.revision, "移动期间原文有更新，已保留在我的文档");
        }
        Ok(())
    }

    pub(crate) fn check_share_move_destination(&self, transfer: &PendingMove) -> Result<()> {
        ensure!(self.live_meta(&transfer.destination)?.folder.is_some() &&
            (transfer.destination == transfer.root || self.in_shared_folder(&transfer.root, &transfer.destination)), "共享目标已变更，原文仍保留在我的文档");
        Ok(())
    }

    pub(crate) fn share_move_pause_reason(&self, transfer: &PendingMove, shared: &Self) -> Option<PauseReason> {
        if let Some(reason) = transfer.paused { return Some(reason); }
        if self.check_share_move_source(transfer).is_err() { return Some(PauseReason::SourceChanged); }
        shared.check_share_move_destination(transfer).err().map(|_| PauseReason::DestinationChanged)
    }

    pub(crate) fn finish_share_move(&mut self, key: &str, shared: &Self) -> Result<bool> {
        let Some(transfer) = self.state.shared_moves.get(key).filter(|move_| move_.ready()) else { return Ok(false); };
        shared.check_share_move_destination(transfer)?;
        self.check_share_move_source(transfer)?;
        let catalogue = self.docs[CATALOGUE].fork();
        catalogue.set_peer_id(self.state.peer.parse()?)?;
        let before = catalogue.oplog_vv();
        for (id, item) in &transfer.items {
            let source = self.personal_meta(id)?;
            let received = shared.live_meta(id)?;
            ensure!(received.parent.as_deref() == Some(item.parent.as_str()) && shared.in_shared_folder(&transfer.root, id), "共享内容位置已变更，原文仍保留在我的文档");
            if received.folder.is_none() { shared.text_state(id)?; }
            let entry = catalogue.get_map(format!("entry-{id}"));
            entry.insert("share_root", serde_json::to_string(&transfer.root)?)?;
            entry.insert("location", serde_json::to_string(&(Some(&item.parent), source.order, None::<u64>))?)?;
        }
        self.commit_catalogue(catalogue, before)?;
        self.state.shared_moves.remove(key);
        Ok(true)
    }
}
