//! 飞记剪存: inbox files and `feinotes://clip/…` become a library document.

use fdl_core::model::Document;
use fdl_core::vfs::PathExt as _;
use fdl_core::web_clip::{self, ClipPayload, ClipResult};
use std::path::Path;
#[cfg(any(test, all(target_os = "macos", feature = "cloudkit-sync")))]
use std::path::PathBuf;

#[cfg(all(target_os = "macos", feature = "cloudkit-sync"))]
use crate::app::Workspace;
#[cfg(all(target_os = "macos", feature = "cloudkit-sync"))]
use crate::settings::{clipper_inbox_name, tr};
#[cfg(all(target_os = "macos", feature = "cloudkit-sync"))]
use crate::ui::ToastKind;
#[cfg(all(target_os = "macos", feature = "cloudkit-sync"))]
use gpui::{Context, Window};

/// JSON clip files the extension's host writes, then opens.
pub const CLIP_EXT: &str = "feinotesclip";

pub fn is_clip_path(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case(CLIP_EXT))
}

#[cfg(any(test, all(target_os = "macos", feature = "cloudkit-sync")))]
pub fn is_clip_url(url: &str) -> bool { web_clip::is_clip_url(url) }

/// `~/Library/Application Support/Fei Notes/Clip Inbox`, or `FEI_NOTES_CLIP_INBOX`.
#[cfg(any(test, all(target_os = "macos", feature = "cloudkit-sync")))]
pub(crate) fn inbox_dir() -> PathBuf {
    if let Some(p) = std::env::var_os("FEI_NOTES_CLIP_INBOX") { return PathBuf::from(p); }
    dirs::data_local_dir().unwrap_or_else(std::env::temp_dir).join("Fei Notes").join("Clip Inbox")
}

#[cfg(any(test, all(target_os = "macos", feature = "cloudkit-sync")))]
fn inbox_file(id: &str) -> Option<PathBuf> {
    web_clip::uuid_ok(id).then(|| inbox_dir().join(format!("{id}.json")))
}

fn document_from_file(path: &Path) -> anyhow::Result<(Document, ClipResult)> {
    anyhow::ensure!(path.fs_is_file(), "clip file not found");
    let bytes = crate::store::read_bounded(path, web_clip::CLIP_LIMIT as u64)?;
    let payload = ClipPayload::from_slice(&bytes)?;
    let (doc, result) = web_clip::document_from_clip(&payload);
    anyhow::ensure!(payload.mode != web_clip::ClipMode::Paste || result == ClipResult::Paste, "No content to paste");
    Ok((doc, result))
}

fn localize(store: &crate::store::Store, doc: &mut Document) {
    crate::editor::image::localize_pasted_images(store.top_dir(), &mut doc.blocks, None);
}

fn import_clip(store: &mut crate::store::Store, path: &Path, parent: Option<&str>) -> anyhow::Result<(String, ClipResult)> {
    let (mut doc, result) = document_from_file(path)?;
    localize(store, &mut doc);
    Ok((store.create_from_in(&doc, parent)?, result))
}

/// A `.feinotesclip` file as a new document in folder `parent`.
pub fn import_clip_file(store: &mut crate::store::Store, path: &Path, parent: Option<&str>) -> anyhow::Result<String> {
    Ok(import_clip(store, path, parent)?.0)
}

/// HTML dropped onto the app: same path as a full-page clip, titled after the file.
pub fn import_html_file(store: &mut crate::store::Store, path: &Path, parent: Option<&str>) -> anyhow::Result<String> {
    let bytes = crate::store::read_bounded(path, web_clip::CLIP_LIMIT as u64)?;
    let html = String::from_utf8_lossy(&bytes);
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("").trim();
    let payload = ClipPayload {
        version: 1,
        mode: web_clip::ClipMode::Article,
        title: stem.to_string(),
        url: String::new(),
        html: html.into_owned(),
    };
    let (mut doc, _) = web_clip::document_from_clip(&payload);
    localize(store, &mut doc);
    store.create_from_in(&doc, parent)
}

#[cfg(all(target_os = "macos", feature = "cloudkit-sync"))]
fn toast(result: ClipResult) -> &'static str {
    match result {
        ClipResult::Article => tr("已保存正文", "Saved article"),
        ClipResult::Selection => tr("已保存片段", "Saved selection"),
        ClipResult::Link => tr("已保存链接", "Saved link"),
        ClipResult::Paste => tr("已保存粘贴内容", "Saved pasted content"),
        ClipResult::LinkFallback => tr("已保存链接 · 无法读取正文", "Saved link · Could not read the page content"),
    }
}

#[cfg(all(target_os = "macos", feature = "cloudkit-sync"))]
fn save_to_destination(store: &mut crate::store::Store, path: &Path) -> anyhow::Result<(String, ClipResult)> {
    let (mut doc, result) = document_from_file(path)?;
    store.batch(|store| {
        let folder = store.resolve_clipper_destination(clipper_inbox_name())?;
        localize(store, &mut doc);
        Ok((store.create_from_in(&doc, Some(&folder))?, result))
    })?
}

#[cfg(all(target_os = "macos", feature = "cloudkit-sync"))]
impl Workspace {
    pub(crate) fn receive_clip(&mut self, url: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(clip_id) = web_clip::clip_id_from_url(url) else { return };
        let Some(path) = inbox_file(&clip_id) else { return };
        // A duplicate open event must neither re-import a clip nor replace its receipt.
        if !path.is_file() { return; }
        let imported = self.personal_settings_store(cx).ok_or_else(|| anyhow::anyhow!("Personal library unavailable"))
            .and_then(|store| store.with(None, |library| save_to_destination(library, &path)));
        self.store.refresh_clipper_destination();
        let receipt = match imported {
            Ok((id, result)) => {
                self.entries.set(self.store.list());
                let mut parent = self.entries.iter().find(|entry| entry.id == id).and_then(|entry| entry.meta.parent.clone());
                while let Some(folder) = parent {
                    parent = self.entries.iter().find(|entry| entry.id == folder).and_then(|entry| entry.meta.parent.clone());
                    self.expanded.insert(folder);
                }
                self.sort();
                let entries = self.store.list();
                self.sync_peers(cx, &entries, None);
                self.open(&id, window, cx);
                self.show_toast_kind(ToastKind::Info, toast(result), cx);
                serde_json::json!({"ok": true, "id": id, "result": result.as_str()})
            }
            Err(e) => {
                let message = crate::localized_format!("剪存失败：{}", "Could not clip: {}", crate::settings::diagnostic(&e.to_string()));
                self.show_toast_kind(ToastKind::Error, &message, cx);
                serde_json::json!({"ok": false, "error": message})
            }
        };
        let _ = std::fs::remove_file(&path);
        let tmp = path.with_extension("receipt.tmp");
        if let Err(e) = std::fs::write(&tmp, receipt.to_string())
            .and_then(|()| std::fs::rename(&tmp, path.with_extension("receipt"))) {
            log::warn!("Could not acknowledge web clip: {e}");
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(all(target_os = "macos", feature = "cloudkit-sync"))]
    #[test]
    fn clip_modes_persist_native_documents() {
        use crate::store::Store;
        let root = std::env::temp_dir().join(format!("fei-clip-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&root).unwrap();
        Store::initialize_local_sqlite(&root).unwrap();
        {
            let mut store = Store::open_sqlite_at(root.clone()).unwrap();
            let path = root.join("payload.json");
            let source = "https://ex.test/clip/sample";
            for (mode, url, html, result, content) in [
                ("article", source, "<h2>Section</h2><p>A <b>paragraph</b></p>", ClipResult::Article, Some("<h2>Section</h2>")),
                ("selection", source, "<b>Selection</b>", ClipResult::Selection, Some("<b>Selection</b>")),
                ("link", source, "<p>ignored</p>", ClipResult::Link, None),
                ("article", source, "<script>ignored</script>", ClipResult::LinkFallback, None),
                ("paste", "", "<p><b>From clipboard</b></p>", ClipResult::Paste, Some("<b>From clipboard</b>")),
            ] {
                std::fs::write(&path, serde_json::json!({
                    "version": 1, "mode": mode, "title": "Clip test", "url": url, "html": html,
                }).to_string()).unwrap();
                let (id, saved) = import_clip(&mut store, &path, None).unwrap();
                assert_eq!(saved, result);
                let doc = store.load(&id).unwrap();
                let xml = fdl_core::docxml::serialize(&doc);
                assert_eq!(xml.contains(source), !url.is_empty(), "{xml}");
                if let Some(content) = content { assert!(xml.contains(content), "{xml}"); }
                else { assert_eq!(doc.blocks.len(), 1, "{xml}"); }
            }
            std::fs::write(&path, r#"{"version":1,"mode":"paste","html":"<script>ignored</script>"}"#).unwrap();
            assert!(import_clip(&mut store, &path, None).is_err());
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[cfg(all(target_os = "macos", feature = "cloudkit-sync"))]
    #[test]
    fn clip_embedded_image_is_an_owned_asset_after_reopening() -> anyhow::Result<()> {
        use base64::Engine as _;
        use crate::store::Store;
        use fdl_core::model::{Align, BlockKind};
        let root = std::env::temp_dir().join(format!("fei-clip-image-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&root)?;
        let result = (|| -> anyhow::Result<()> {
            Store::initialize_local_sqlite(&root)?;
            let path = root.join("clip.json");
            let png = include_bytes!("../extensions/fei-notes-clipper/icons/fei-notes-16.png");
            let bytes = base64::engine::general_purpose::STANDARD.encode(png);
            let html = format!("<figure style='text-align:right'><img src='data:image/png;base64,{bytes}' data-feinotes-width='180' data-feinotes-caption='A clipped photo'></figure>");
            std::fs::write(&path, serde_json::json!({
                "version": 1, "mode": "article", "url": "https://example.test/clip", "html": html,
            }).to_string())?;
            let (id, result) = {
                let mut store = Store::open_sqlite_at(root.clone())?;
                import_clip(&mut store, &path, None)?
            };
            assert_eq!(result, ClipResult::Article);
            std::fs::remove_file(&path)?;
            let doc = Store::open_sqlite_at(root.clone())?.load(&id)?;
            let image = &doc.blocks[1];
            let BlockKind::Image { src, width, caption, .. } = &image.kind else { panic!("missing image") };
            assert!(src.starts_with("assets/"), "{src}");
            assert_eq!(*width, Some(180.));
            assert_eq!(caption.as_deref(), Some("A clipped photo"));
            assert_eq!(image.align, Align::Right);
            assert_eq!(image::open(root.join(src))?.width(), 16);
            Ok(())
        })();
        std::fs::remove_dir_all(&root)?;
        result
    }

    #[cfg(all(target_os = "macos", feature = "cloudkit-sync"))]
    #[test]
    fn browser_clips_follow_the_selected_personal_folder() -> anyhow::Result<()> {
        use crate::store::Store;
        let root = std::env::temp_dir().join(format!("fei-clip-routing-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&root)?;
        let result = (|| -> anyhow::Result<()> {
            Store::initialize_local_sqlite(&root)?;
            let path = root.join("payload.json");
            std::fs::write(&path, r#"{"mode":"article","title":"Test","url":"https://example.com","html":"<p>Capture</p>"}"#)?;
            let mut store = Store::open_sqlite_at(root.clone())?;
            let (first, _) = save_to_destination(&mut store, &path)?;
            let inbox = store.settings().clipper_inbox.unwrap();
            let name = store.clipper_destinations("Local Inbox")?.1.into_iter().find(|(_, id)| id == &inbox).unwrap().0;
            assert_eq!(name, "Local Inbox");
            let changes = store.track_file_changes();
            store.rename(&inbox, "Saved pages")?;
            let changes = changes.take();
            assert!(!store.list().iter().find(|e| e.id == inbox).unwrap().meta.has_system_clipper_title(&inbox));
            store.apply_file_history(&changes, false)?;
            assert!(store.list().iter().find(|e| e.id == inbox).unwrap().meta.has_system_clipper_title(&inbox));
            store.apply_file_history(&changes, true)?;
            assert!(!store.list().iter().find(|e| e.id == inbox).unwrap().meta.has_system_clipper_title(&inbox));
            assert!(store.list().iter().any(|e| e.id == inbox && e.meta.clipper_destination));
            let (second, _) = save_to_destination(&mut store, &path)?;
            let shared = store.create_folder("Shared", None)?;
            let nested = store.create_folder("Nested", Some(&shared))?;
            let mut stale_settings = store.settings();
            store.set_clipper_folder(Some(nested.clone()))?;
            stale_settings.sidebar_width = Some(290.);
            store.save_settings(&stale_settings)?;
            assert_eq!(store.settings().sidebar_width, Some(290.));
            assert_eq!(store.list().into_iter().filter(|e| e.meta.clipper_destination).map(|e| e.id).collect::<Vec<_>>(), vec![nested.clone()]);
            let (third, _) = save_to_destination(&mut store, &path)?;
            store.update_meta(&shared, |meta| meta.share_root = Some("shared-root".into()))?;
            let (fourth, _) = save_to_destination(&mut store, &path)?;
            assert_eq!(store.settings().clipper_folder, None);
            let entries = store.list();
            let parent = |id: &str| entries.iter().find(|entry| entry.id == id).unwrap().meta.parent.as_deref();
            assert_eq!(parent(&first), Some(inbox.as_str()));
            assert_eq!(parent(&second), Some(inbox.as_str()));
            assert_eq!(parent(&third), Some(nested.as_str()));
            assert_eq!(parent(&fourth), Some(inbox.as_str()));
            let custom = store.create_folder("Custom destination", None)?;
            let store = crate::shared_store::SharedStore::for_test(store);
            assert_eq!(store.is_clipper_destination(&inbox), Some(true));
            store.with(None, |library| library.set_clipper_folder(Some(custom.clone())))?;
            store.refresh_clipper_destination();
            assert_eq!(store.is_clipper_destination(&custom), Some(true));
            assert_eq!(store.is_clipper_destination(&inbox), Some(false));
            store.with(None, |library| library.set_clipper_folder(None))?;
            store.refresh_clipper_destination();
            assert_eq!(store.is_clipper_destination(&inbox), Some(true));
            Ok(())
        })();
        std::fs::remove_dir_all(&root)?;
        result
    }

    #[cfg(all(target_os = "macos", feature = "cloudkit-sync"))]
    #[test]
    fn browser_clips_reuse_the_saved_inbox_when_its_marker_disagrees() -> anyhow::Result<()> {
        use crate::store::Store;
        let root = std::env::temp_dir().join(format!("fei-clip-inbox-recovery-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&root)?;
        let result = (|| -> anyhow::Result<()> {
            Store::initialize_local_sqlite(&root)?;
            let path = root.join("clip.json");
            std::fs::write(&path, r#"{"mode":"article","title":"Test","url":"https://example.test","html":"<p>Capture</p>"}"#)?;
            let mut store = Store::open_sqlite_at(root.clone())?;
            let (original, _) = save_to_destination(&mut store, &path)?;
            let inbox = store.clipper_settings()?.clipper_inbox.unwrap();
            let duplicate = store.create_folder(clipper_inbox_name(), None)?;
            store.rename(&inbox, "剪存收件箱")?;
            store.update_meta(&inbox, |meta| meta.clipper_inbox_title = None)?;
            store.migrate_clipper_inbox_title()?;
            assert_eq!(store.clipper_destinations("Clip Inbox")?.1.into_iter().find(|(_, id)| id == &inbox).unwrap().0, "Clip Inbox");
            let (mut doc, _) = document_from_file(&path)?;
            doc.title = fdl_core::model::RichText::plain("Already in the duplicate");
            let existing = store.create_from_in(&doc, Some(&duplicate))?;
            store.update_meta(&inbox, |meta| meta.clipper_destination = false)?;
            store.update_meta(&duplicate, |meta| meta.clipper_destination = true)?;

            // A bad document listing must not turn a known inbox into an absent inbox.
            let db = rusqlite::Connection::open(root.join("library.sqlite3"))?;
            let reminders: String = db.query_row("SELECT reminders FROM library_documents WHERE id = ?1", [&original], |r| r.get(0))?;
            db.execute("UPDATE library_documents SET reminders = 'invalid JSON' WHERE id = ?1", [&original])?;
            assert!(store.list().is_empty());
            assert_eq!(store.clipper_destinations(clipper_inbox_name())?.1.len(), 2);
            let (next, _) = save_to_destination(&mut store, &path)?;
            db.execute("UPDATE library_documents SET reminders = ?1 WHERE id = ?2", [&reminders, &original])?;

            let entries = store.list();
            assert_eq!(entries.iter().filter(|e| e.meta.folder.is_some()).count(), 2);
            assert_eq!(entries.iter().find(|e| e.id == next).unwrap().meta.parent.as_deref(), Some(inbox.as_str()));
            assert_eq!(entries.iter().find(|e| e.id == existing).unwrap().meta.parent.as_deref(), Some(duplicate.as_str()));
            assert_eq!(entries.iter().filter(|e| e.meta.clipper_destination).map(|e| e.id.as_str()).collect::<Vec<_>>(), vec![inbox.as_str()]);
            Ok(())
        })();
        std::fs::remove_dir_all(&root)?;
        result
    }

    #[test]
    fn inbox_and_url_helpers() {
        assert!(is_clip_path(Path::new("/tmp/a.feinotesclip")));
        assert!(is_clip_path(Path::new("/tmp/A.FEINOTESCLIP")));
        assert!(!is_clip_path(Path::new("/tmp/a.md")));
        let id = "3d8a0c2a-6b1e-4c5f-9d2a-1f0e7b6a9c11";
        assert_eq!(inbox_file(id).unwrap().file_name().unwrap().to_str().unwrap(), "3d8a0c2a-6b1e-4c5f-9d2a-1f0e7b6a9c11.json");
        assert!(inbox_file("../etc/passwd").is_none());
        assert!(inbox_file("3d8a0c2a-6b1e-4c5f-9d2a-1f0e7b6a9c11/../../x").is_none());
        assert!(is_clip_url(&format!("feinotes://clip/{id}")));
        assert!(!is_clip_url("feinotes://share/?v=2&u=abc"));
    }
}
