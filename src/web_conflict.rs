// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// Copyright 2026 Fei Notes contributors. See LICENSES.md.
use anyhow::{Context as _, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use gpui::{prelude::*, *};
use loro::{LoroDoc, VersionVector};
use sha2::{Digest, Sha256};

use crate::{app::{View, Workspace}, browser_sync, editor::{core::Core, view::Editor}, model::{Document, RichText},
    design::{self, Button, ButtonSize, Dialog}, settings::tr, store::{Meta, PageWidth}, theme::Theme, ui, web_protocol::{Journal, NewEntry, content}};

struct ConflictVersion {
    document: Document,
    stamp: [u8; 32],
    copyable: bool,
}

pub(crate) struct ConflictVersions {
    local: ConflictVersion,
    received: Option<ConflictVersion>,
}

impl ConflictVersions {
    fn version(&self, received: bool) -> Option<&ConflictVersion> {
        if received { self.received.as_ref() } else { Some(&self.local) }
    }
}

impl Journal {
    pub(crate) fn conflict_versions(&self, id: &str) -> Result<ConflictVersions> {
        self.read_conflict_versions(id, self.load(id)?)
    }

    pub(crate) fn shared_conflict_versions(&self, id: &str) -> Result<ConflictVersions> {
        self.read_conflict_versions(id, self.load_body(id)?)
    }

    fn read_conflict_versions(&self, id: &str, local: Document) -> Result<ConflictVersions> {
        let updates = self.state.conflicts.get(id).context("This document no longer needs recovery")?;
        let base = self.text_state(id)?;
        let version = |document: Document, graph: &LoroDoc| {
            let serialized = crate::docxml::serialize(&document);
            let mut hash = Sha256::new();
            hash.update((serialized.len() as u64).to_be_bytes());
            hash.update(serialized.as_bytes());
            hash.update(graph.oplog_frontiers().encode());
            let copyable = content::local_assets(&document).iter().all(|path| self.state.assets.contains_key(path));
            ConflictVersion { document, stamp: hash.finalize().into(), copyable }
        };
        let received = received_graph(base, updates).ok().flatten()
            .and_then(|graph| content::render(&graph).ok().map(|doc| version(doc, &graph)))
            .filter(|version| version.copyable);
        Ok(ConflictVersions { local: version(local, base), received })
    }

    pub(crate) fn copy_conflict_versions(&mut self, id: &str, selected: &[(bool, [u8; 32])]) -> Result<Vec<String>> {
        let versions = self.conflict_versions(id)?;
        let meta = self.meta(id)?;
        ensure!(meta.share_root.is_none(), "Recovery copies belong to the personal library");
        let mut copies = Vec::new();
        let mut entries = Vec::new();
        let mut saved = self.state.conflict_copies.get(id).cloned().unwrap_or_default();
        for &(received, stamp) in selected {
            let version = versions.version(received).filter(|v| v.stamp == stamp && v.copyable)
                .context("Review the latest versions and attachments before saving a copy")?;
            let key = format!("{received}:{:x}", Sha256::digest(stamp));
            if let Some(copy) = saved.get(&key).filter(|copy| self.can_manage(copy)) {
                copies.push(copy.clone());
                continue;
            }
            let copy = uuid::Uuid::new_v4().to_string();
            let mut doc = version.document.clone();
            let title = crate::settings::display_title(&doc.title.text);
            let label = if received { crate::localized_format!("{} · iCloud 版本 · 恢复副本", "{} · iCloud version · recovered", title) }
                else { crate::localized_format!("{} · 本机版本 · 恢复副本", "{} · This device's version · recovered", title) };
            doc.title = RichText::plain(label);
            entries.push(NewEntry { id: copy.clone(), meta: Meta { kind: meta.kind, ..Meta::default() }, document: Some(doc) });
            saved.insert(key, copy.clone());
            copies.push(copy);
        }
        self.import_tree(entries, Default::default())?;
        self.state.conflict_copies.insert(id.into(), saved);
        Ok(copies)
    }
}

pub(crate) fn received_graph(base: &LoroDoc, updates: &[String]) -> Result<Option<LoroDoc>> {
    let mut received = VersionVector::default();
    let mut payloads = Vec::with_capacity(updates.len());
    for data in updates {
        let bytes = B64.decode(data)?;
        received.merge(&LoroDoc::decode_import_blob_meta(&bytes, false)?.partial_end_vv);
        payloads.push(bytes);
    }
    let joined = base.fork();
    if joined.import_batch(&payloads)?.pending.is_some() { return Ok(None); }
    // Keep all causal predecessors of the received edit, excluding unrelated local edits.
    let tips = joined.minimize_frontiers(&joined.vv_to_frontiers(&received))
        .map_err(|_| anyhow::anyhow!("Missing iCloud history"))?;
    Ok(Some(joined.fork_at(&tips)?))
}

pub(crate) fn verify() -> Result<()> {
    let state = crate::web_protocol_checks::park_document_conflict()?;
    let original = state.conflicts.keys().next().context("Missing fixture conflict")?.clone();
    let mut journal = Journal::new(state)?;
    let versions = journal.conflict_versions(&original)?;
    let remote = versions.received.context("Missing received branch")?;
    let local_text = versions.local.document.plain_text();
    let remote_text = remote.document.plain_text();
    assert!(local_text.contains("本机单元格") && !local_text.contains("iCloud 单元格"));
    assert!(remote_text.contains("iCloud 单元格") && !remote_text.contains("本机单元格"));
    assert!(remote_text.contains("共同正文"));
    let original_snapshot = journal.state.snapshots[&original].clone();
    let incoming = journal.state.conflicts[&original].clone();
    let outbox_count = journal.state.outbox.len();
    let chosen = [(false, versions.local.stamp), (true, remote.stamp)];
    assert!(journal.copy_conflict_versions(&original, &[(false, versions.local.stamp), (true, [0; 32])]).is_err());
    assert_eq!(journal.state.outbox.len(), outbox_count);
    assert!(journal.state.conflict_copies.is_empty());
    let copies = journal.copy_conflict_versions(&original, &chosen)?;
    assert_ne!(copies[0], copies[1]);
    assert!(!copies.contains(&original));
    assert_eq!(journal.load(&copies[0])?.plain_text(), local_text);
    assert_eq!(journal.load(&copies[1])?.plain_text(), remote_text);
    let mut restored = Journal::new(serde_json::from_str(&serde_json::to_string(&journal.state)?)?)?;
    assert_eq!(restored.copy_conflict_versions(&original, &chosen)?, copies);
    assert_eq!(restored.state.outbox.len(), outbox_count + 3);
    restored.retry_document_conflict(&original)?;
    assert_eq!(restored.state.snapshots[&original], original_snapshot);
    assert_eq!(restored.state.conflicts[&original], incoming);
    assert!(restored.withhold_upload(&original));
    assert!(!restored.withhold_upload(&copies[0]));
    Ok(())
}

pub(crate) struct ConflictReview {
    id: String,
    versions: ConflictVersions,
    received: bool,
    preview: Entity<Editor>,
}

impl Workspace {
    pub(crate) fn render_web_conflict_banner(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.preview.is_some() || !self.current.as_deref().is_some_and(browser_sync::document_conflict) { return None; }
        Some(div().id("document-sync-conflict").flex_none().w_full().px(px(16.)).py(px(5.)).flex().items_center()
            .justify_between().gap(px(8.)).bg(Theme::bg_body()).border_b_1().border_color(Theme::line_divider())
            .child(div().min_w_0().text_size(px(crate::mobile::ui_font())).text_color(Theme::danger())
                .child(ui::ui_para(tr("此文档需要处理", "This document needs attention"))))
            .child(Button::outline("review-sync-conflict").sized(ButtonSize::Sm).label(tr("查看版本", "Review versions"))
                .on_click(cx.listener(|w, _, window, cx| w.review_web_conflict(window, cx))))
            .into_any_element())
    }

    fn review_web_conflict(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.flush(cx) { return; }
        let Some(id) = self.current.clone() else { return };
        match browser_sync::conflict_versions(&id) {
            Ok(versions) => {
                let preview = cx.new(|cx| {
                    let mut editor = Editor::new(versions.local.document.clone(), 0, PageWidth::Full, window, cx);
                    editor.read_only = true;
                    editor.preview = true;
                    if crate::browser_shared::is_route(&id) { editor.web_shared_route = Some(id.clone()); }
                    editor
                });
                window.focus(&preview.read(cx).focus_handle(cx), cx);
                self.web_conflict_review = Some(ConflictReview { id, versions, received: false, preview });
                cx.notify();
            }
            Err(_) => self.show_toast(tr("暂时无法查看冲突版本，请稍后重试。", "The conflicting versions are unavailable. Try again later."), cx),
        }
    }

    pub(crate) fn close_web_conflict_review(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.web_conflict_review = None;
        if let Some(editor) = &self.editor { window.focus(&editor.read(cx).focus_handle(cx), cx); }
        cx.notify();
    }

    pub(crate) fn web_conflict_review_visible(&self) -> bool {
        self.view == View::Doc && self.web_conflict_review.as_ref().is_some_and(|review|
            self.current.as_ref() == Some(&review.id) && browser_sync::document_conflict(&review.id))
    }

    fn select_web_conflict_version(&mut self, received: bool, cx: &mut Context<Self>) {
        let Some(review) = &mut self.web_conflict_review else { return };
        let Some(version) = review.versions.version(received) else { return };
        review.received = received;
        review.preview.update(cx, |editor, cx| editor.receive_document(&Core::new(version.document.clone()), cx));
        cx.notify();
    }

    fn save_web_conflict_copies(&mut self, both: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(review) = &self.web_conflict_review else { return };
        let id = review.id.clone();
        let selected: Vec<_> = [false, true].into_iter().filter(|&received| both || received == review.received)
            .filter_map(|received| review.versions.version(received).map(|v| (received, v.stamp))).collect();
        if selected.len() != if both { 2 } else { 1 } { return; }
        match browser_sync::copy_conflict_versions(&id, &selected) {
            Ok(copies) if !copies.is_empty() => {
                self.close_web_conflict_review(window, cx);
                self.refresh_web_library(cx);
                self.open(&copies[0], window, cx);
                self.show_toast(tr("已保存恢复副本，原文档仍保留。", "Recovery copies saved. The original is still available."), cx);
            }
            _ => {
                self.review_web_conflict(window, cx);
                self.show_toast(tr("无法保存副本。请检查最新版本和附件。", "Could not save a copy. Check the latest versions and attachments."), cx);
            }
        }
    }

    pub(crate) fn render_web_conflict_review(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.web_conflict_review_visible() { return None; }
        let review = self.web_conflict_review.as_ref()?;
        let remote = review.versions.received.as_ref();
        let writable = browser_sync::writable();
        let shared = crate::browser_shared::is_route(&review.id);
        let copyable = !shared && writable && review.versions.version(review.received).is_some_and(|v| v.copyable);
        let both = copyable && review.versions.local.copyable && remote.is_some_and(|v| v.copyable);
        let choice = |received: bool, id, label, cx: &mut Context<Self>| {
            Button::outline(id).sized(ButtonSize::Sm).label(label)
                .selected(review.received == received).accent(Theme::primary(), Theme::text())
                .on_click(cx.listener(move |w, _, _, cx| w.select_web_conflict_version(received, cx)))
        };
        let heading = div().p(px(14.)).flex_none()
            .child(div().text_size(px(crate::mobile::ui_font() + 2.)).font_weight(FontWeight::SEMIBOLD)
                .child(tr("此文档需要处理", "This document needs attention")))
            .child(div().mt(px(4.)).text_size(px(crate::mobile::ui_font())).text_color(Theme::text_caption()).child(ui::ui_para(tr(
                "飞记已保留此文档的改动。你可以查看版本，其他文档会继续同步。",
                "Fei Notes kept the changes to this document. You can review the versions while other documents continue to sync."))))
            .child(div().mt(px(8.)).flex().flex_wrap().gap(px(6.))
                .child(choice(false, "conflict-local", tr("本机修改", "On this device"), cx))
                .when(remote.is_some(), |d| d.child(choice(true, "conflict-cloud", tr("收到的 iCloud 版本", "Received from iCloud"), cx))))
            .when(remote.is_none(), |d| d.child(div().mt(px(4.)).text_size(px(crate::mobile::ui_font_small())).text_color(Theme::text_caption())
                .child(ui::ui_para(tr("此时无法预览收到的版本。", "The received version is unavailable for preview.")))))
            .when(!shared && writable && !copyable, |d| d.child(div().mt(px(4.)).text_size(px(crate::mobile::ui_font_small())).text_color(Theme::text_caption())
                .child(ui::ui_para(tr("此版本的附件尚未齐全，暂时不能另存。", "A copy requires all attachments for this version.")))));
        let viewport = window.viewport_size();
        let dialog = Dialog::new("document-sync-review").p_0().gap_0().w((viewport.width - px(24.)).min(px(680.)))
            .h((viewport.height - px(24.)).min(px(620.))).flex().flex_col().overflow_hidden()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(heading)
            .child(div().flex_1().min_h_0().overflow_hidden().border_y_1().border_color(Theme::line_divider()).child(review.preview.clone()))
            .child(div().flex_none().p(px(12.)).flex().flex_wrap().justify_end().gap(px(6.))
                .child(Button::outline("conflict-later").sized(ButtonSize::Sm).label(tr("稍后处理", "Later"))
                    .on_click(cx.listener(|w, _, window, cx| w.close_web_conflict_review(window, cx))))
                .when(shared || writable, |d| d.child(Button::outline("retry-document-sync").sized(ButtonSize::Sm).label(tr("重试同步", "Retry sync"))
                    .on_click(cx.listener(move |w, _, window, cx| {
                        let Some(review) = &w.web_conflict_review else { return };
                        if browser_sync::retry_document_conflict(&review.id).is_ok() {
                            w.close_web_conflict_review(window, cx);
                            w.refresh_web_library(cx);
                            browser_sync::action(if shared { "shared" } else { "sync" });
                        }
                    }))))
                .when(copyable, |d| d.child(Button::outline("copy-conflict-version").sized(ButtonSize::Sm).label(tr("另存此版本", "Save this version"))
                    .on_click(cx.listener(|w, _, window, cx| w.save_web_conflict_copies(false, window, cx)))))
                .when(both, |d| d.child(Button::primary("keep-conflict-versions").sized(ButtonSize::Sm).label(tr("将两份另存为副本", "Save both as copies"))
                    .on_click(cx.listener(|w, _, window, cx| w.save_web_conflict_copies(true, window, cx))))));
        Some(deferred(design::scrim().id("sync-conflict-mask").occlude().child(dialog)).with_priority(22).into_any_element())
    }
}
