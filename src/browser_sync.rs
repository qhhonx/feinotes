//! Browser bindings for the shared desktop workspace and the v4 journal.
use crate::{app::Workspace, model::Document, store::{Entry, Meta, PageWidth}, web_protocol::{Journal, State, Edit, SharedMark}};
use gpui::*;
use std::{cell::{Cell, RefCell}, borrow::Cow};
use wasm_bindgen::prelude::*;

pub(crate) const DOCXXML_CLIPBOARD_FORMAT: &str = "web application/vnd.feinotes.docxxml+xml";

struct AttachmentPicker {
    token: String,
    editor: WeakEntity<crate::editor::view::Editor>,
    generation: u64,
    selection: crate::editor::core::Selection,
}

#[derive(Clone, Copy, Default)]
pub(crate) enum CloudSyncPhase {
    #[default]
    Idle,
    Checking,
    Downloading,
    Applying,
    Uploading,
    UpToDate,
    Retry,
    Quota,
    LocalSaveFailed,
}

#[derive(Clone, Copy, Default)]
pub(crate) enum CloudConnectionNotice {
    #[default]
    Hidden,
    Restoring,
    Reconnect,
    Offline,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum BrowserSavePhase {
    #[default]
    Saved,
    Pending,
    Synced,
    Saving,
    Syncing,
    Offline,
    Failed,
    NeedsAttention,
    ReadOnly,
}

#[wasm_bindgen(module = "/packaging/web/www/bridge.js")]
extern "C" {
    #[wasm_bindgen(js_name = installBoardNavigation)]
    fn install_board_navigation(callback: JsValue);
    fn notify(kind: &str, data: &str);
    #[wasm_bindgen(js_name = copyBoardPng)]
    fn copy_board_png(bytes: &[u8], denied_message: &str);
    #[wasm_bindgen(js_name = writeDocumentClipboard)]
    pub(crate) fn write_document_clipboard(text: &str, xml: &str, cut: bool) -> js_sys::Promise;
    #[wasm_bindgen(js_name = writeCodeClipboard)]
    pub(crate) fn write_code_clipboard(text: &str) -> js_sys::Promise;

}
thread_local! {
    static APPLICATION: RefCell<Option<ApplicationHandle>> = const { RefCell::new(None) };
    static JOURNAL: RefCell<Option<Journal>> = const { RefCell::new(None) };
    static WRITE_ACCESS: Cell<bool> = const { Cell::new(false) };
    static SHARED_ONLY: Cell<bool> = const { Cell::new(false) };
    static INVITATION_PREVIEW: Cell<bool> = const { Cell::new(false) };
    static SHARED_EDIT_PREVIEW: Cell<bool> = const { Cell::new(false) };
    static SHARED_CREATION: Cell<bool> = const { Cell::new(false) };
    static TAB_ITEM_TITLE: RefCell<String> = RefCell::default();
    static BROWSER_NOTICE: RefCell<Option<(crate::ui::ToastKind, SharedString)>> = RefCell::default();
    static DOWNLOAD_PROGRESS: RefCell<SharedString> = RefCell::default();
    static SAVE_STATUS: RefCell<(BrowserSavePhase, SharedString)> = RefCell::default();
    static SHARED_STATUS: RefCell<SharedString> = RefCell::new("查看你已接受的共享文档".into());
    static SHARED_NEEDS_CONNECTION: Cell<bool> = const { Cell::new(false) };
    static PERSONAL_ASSET_READS: RefCell<std::collections::BTreeMap<u32, (String, std::collections::HashSet<String>)>> = const { RefCell::new(std::collections::BTreeMap::new()) };
    static SHARED_ASSET_LOAD: RefCell<Option<String>> = const { RefCell::new(None) };
    static CLOUD_CONNECTED: Cell<bool> = const { Cell::new(false) };
    static CLOUD_CACHED: Cell<bool> = const { Cell::new(false) };
    static CLOUD_READ_ONLY: Cell<bool> = const { Cell::new(false) };
    static CLOUD_ONLINE: Cell<bool> = const { Cell::new(true) };
    static CLOUD_CONNECTION_NOTICE: Cell<CloudConnectionNotice> = const { Cell::new(CloudConnectionNotice::Hidden) };
    static CLOUD_SYNCING: Cell<bool> = const { Cell::new(false) };
    static CLOUD_SYNC_PHASE: Cell<CloudSyncPhase> = const { Cell::new(CloudSyncPhase::Idle) };
    static CLOUD_SYNC_TIME: RefCell<SharedString> = RefCell::default();
    static CLOUD_TRIAL: Cell<CloudTrial> = const { Cell::new(CloudTrial::Unavailable) };
    static LEAVE_SHARE_AVAILABLE: Cell<bool> = const { Cell::new(false) };
    static RESTORED_LIBRARY: RefCell<Option<SharedString>> = const { RefCell::new(None) };
    static CLOUD_MESSAGE: RefCell<SharedString> = RefCell::default();
    static BOARD_IMAGE_PICKER: RefCell<Option<(String, WeakEntity<crate::board::BoardView>)>> = const { RefCell::new(None) };
    static ATTACHMENT_PICKER: RefCell<Option<AttachmentPicker>> = const { RefCell::new(None) };
}
fn error(e: impl std::fmt::Display) -> JsValue { JsValue::from_str(&e.to_string()) }
fn journal<R>(f: impl FnOnce(&mut Journal) -> anyhow::Result<R>) -> anyhow::Result<R> {
    JOURNAL.with(|slot| f(slot.borrow_mut().as_mut().ok_or_else(|| anyhow::anyhow!("文档库尚未打开"))?))
}
fn with_workspace<R>(f: impl FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>) -> R) -> Result<R, JsValue> {
    APPLICATION.with(|slot| {
        let app = slot.borrow(); let app = app.as_ref().ok_or_else(|| error("文档库尚未打开"))?;
        // try_update: a frame callback may already hold App; panicking here on wasm
        // aborts without unwinding and freezes the page with RefCell already borrowed.
        app.try_update(|cx| {
            let window = cx.windows().into_iter().find_map(|w| w.downcast::<Workspace>()).ok_or_else(|| error("浏览器窗口尚未打开"))?;
            window.update(cx, f).map_err(error)
        }).map_err(|err| {
            log::warn!("web host update while App is borrowed: {err:#}");
            error("界面正忙，请稍后再试")
        })?
    })
}
fn parse_library(raw: &str) -> Result<Journal, JsValue> {
    let state = if raw.is_empty() { State::default() } else { serde_json::from_str(raw).map_err(error)? };
    Journal::new(state).map_err(error)
}
pub(crate) fn writable() -> bool { WRITE_ACCESS.with(Cell::get) }
pub(crate) fn personal_writable() -> bool { writable() && !SHARED_ONLY.with(Cell::get) }

#[wasm_bindgen]
pub fn set_shared_only(shared_only: bool) { SHARED_ONLY.with(|slot| slot.set(shared_only)); }
pub(crate) fn restored_library() -> Option<SharedString> { RESTORED_LIBRARY.with(|slot| slot.borrow().clone()) }
pub(crate) fn invitation_preview() -> bool { INVITATION_PREVIEW.with(Cell::get) }
pub(crate) fn shared_creation() -> bool { SHARED_CREATION.with(Cell::get) }
pub(crate) fn open_shared_create(kind: &str) { notify("create-shared", kind); }

#[wasm_bindgen]
pub fn set_shared_creation(available: bool) -> Result<(), JsValue> {
    SHARED_CREATION.with(|slot| slot.set(available));
    with_workspace(|_, _, cx| cx.notify())
}

#[wasm_bindgen]
pub fn prepare_shared_root(title: &str, kind: &str) -> Result<String, JsValue> {
    if !shared_creation() || !personal_writable() { return Err(error("iCloud 共享创建不可用")); }
    let id = uuid::Uuid::new_v4().to_string();
    let entry = Journal::new_shared_root(&id, title, kind, false).map_err(error)?;
    let mut room = Journal::new(State::default()).map_err(error)?;
    room.import_tree(vec![entry], Default::default()).map_err(error)?;
    serde_json::to_string(&serde_json::json!({ "root": id, "title": title.trim(), "kind": kind,
        "folder": kind == "folder", "edits": room.state.outbox })).map_err(error)
}

#[wasm_bindgen]
pub fn register_shared_root(id: &str, title: &str, kind: &str, body: Option<String>) -> Result<(), JsValue> {
    if !shared_creation() { return Err(error("iCloud 共享创建不可用")); }
    let body = body.map(|body| serde_json::from_str(&body)).transpose().map_err(error)?;
    change(|journal| journal.register_shared_root(id, title, kind, body)).map_err(error)?;
    with_workspace(|workspace, _, cx| workspace.refresh_web_library(cx))
}
pub(crate) fn save_status() -> (BrowserSavePhase, SharedString) { SAVE_STATUS.with(|slot| slot.borrow().clone()) }
pub(crate) fn cloud_connected() -> bool { CLOUD_CONNECTED.with(Cell::get) }
pub(crate) fn cloud_cached() -> bool { CLOUD_CACHED.with(Cell::get) }
pub(crate) fn cloud_read_only() -> bool { CLOUD_READ_ONLY.with(Cell::get) }
pub(crate) fn cloud_online() -> bool { CLOUD_ONLINE.with(Cell::get) }
pub(crate) fn cloud_connection_notice() -> CloudConnectionNotice { CLOUD_CONNECTION_NOTICE.with(Cell::get) }
pub(crate) fn cloud_syncing() -> bool { CLOUD_SYNCING.with(Cell::get) }
pub(crate) fn cloud_sync_phase() -> CloudSyncPhase { CLOUD_SYNC_PHASE.with(Cell::get) }
pub(crate) fn cloud_sync_time() -> SharedString { CLOUD_SYNC_TIME.with(|slot| slot.borrow().clone()) }
pub(crate) fn cloud_message() -> SharedString { CLOUD_MESSAGE.with(|slot| slot.borrow().clone()) }
#[allow(dead_code)] // Kept for the development transport and older shells.
#[derive(Clone, Copy)]
pub(crate) enum CloudTrial { Unavailable, Checking, Missing, Known(u64) }
#[wasm_bindgen]
pub fn set_cloud_trial(state: &str, expires_at: Option<f64>) {
    let value = match (state, expires_at) {
        ("checking", _) => CloudTrial::Checking,
        ("missing", _) => CloudTrial::Missing,
        ("known", Some(time)) if time.is_finite() && time > 0. => CloudTrial::Known(time as u64),
        _ => CloudTrial::Unavailable,
    };
    CLOUD_TRIAL.with(|slot| slot.set(value));
    let _ = with_workspace(|_, _, cx| cx.notify());
}
pub(crate) fn show_share_members(id: &str) {
    if let Some(details) = crate::browser_shared::details(id) { notify("share-members", &details.to_string()); }
}
pub(crate) fn show_share_members_at(id: &str, anchor: Point<Pixels>) {
    if let Some(mut details) = crate::browser_shared::details(id) {
        details["anchor"] = serde_json::json!({ "x": f32::from(anchor.x), "y": f32::from(anchor.y) });
        notify("share-members", &details.to_string());
    }
}
#[wasm_bindgen]
pub fn can_leave_share(id: &str) -> bool {
    writable() && LEAVE_SHARE_AVAILABLE.with(Cell::get) && crate::browser_shared::can_leave(id)
}
pub(crate) fn confirm_leave_share(id: &str) {
    confirm_leave_shares(&[id.to_owned()]);
}
pub(crate) fn confirm_leave_shares(ids: &[String]) {
    if ids.is_empty() || ids.len() > crate::sidebar::BATCH_LIMIT || !ids.iter().all(|id| can_leave_share(id)) { return; }
    let Some(details) = ids.iter().map(|id| crate::browser_shared::details(id)).collect::<Option<Vec<_>>>() else { return; };
    notify("leave-shares", &serde_json::Value::Array(details).to_string());
}
pub(crate) fn sync_queue() -> usize {
    journal(|j| {
        let personal = j.state.outbox.iter().filter(|edit| !j.withhold_upload(&edit.note)).count();
        let shared = j.state.shared_pending_edits.iter().map(|(key, edits)| {
            let paused = j.state.shared_moves.get(key).filter(|move_| move_.paused.is_some());
            edits.iter().filter(|edit| !paused.is_some_and(|move_| move_.awaiting.contains(&edit.id))).count()
        }).sum::<usize>();
        Ok(personal + shared + j.state.shared_moves.values().filter(|move_| move_.ready()).count())
    }).unwrap_or_default()
}
pub(crate) fn sync_issue_ids() -> std::collections::BTreeSet<String> {
    journal(|j| Ok(j.state.held.iter().chain(j.state.conflicts.keys()).cloned().collect())).unwrap_or_default()
}
pub(crate) fn pending_cloud_updates() -> usize {
    journal(|j| Ok(j.state.pending.values().map(Vec::len).sum())).unwrap_or_default()
}
pub(crate) fn shared_move_issues() -> std::collections::BTreeMap<String, (crate::web_protocol::share_move::PauseReason, bool)> {
    journal(|j| Ok(j.state.shared_moves.values().filter_map(|move_| move_.paused.map(|reason| (move_, reason)))
        .flat_map(|(move_, reason)| move_.source_ids().map(move |id| (id.clone(), (reason, move_.awaiting.is_empty())))).collect())).unwrap_or_default()
}
pub(crate) fn document_conflict(id: &str) -> bool {
    if crate::browser_shared::is_route(id) { return crate::browser_shared::has_conflict(id); }
    journal(|j| Ok(j.state.conflicts.contains_key(id))).unwrap_or(false)
}
pub(crate) fn conflict_versions(id: &str) -> anyhow::Result<crate::web_conflict::ConflictVersions> {
    if crate::browser_shared::is_route(id) { return crate::browser_shared::conflict_versions(id); }
    journal(|j| j.conflict_versions(id))
}
pub(crate) fn copy_conflict_versions(id: &str, chosen: &[(bool, [u8; 32])]) -> anyhow::Result<Vec<String>> {
    local_change(|j| j.copy_conflict_versions(id, chosen))
}
pub(crate) fn retry_document_conflict(id: &str) -> anyhow::Result<()> {
    if crate::browser_shared::is_route(id) {
        anyhow::ensure!(crate::browser_shared::has_conflict(id), "The shared document is unavailable");
        return Ok(());
    }
    local_change(|j| j.retry_document_conflict(id))
}

#[wasm_bindgen]
pub fn set_cloud_state(connected: bool, cached: bool, online: bool, status: String,
    leave_share_available: Option<bool>, last_success: Option<String>, syncing: Option<bool>, phase: Option<String>,
    read_only: Option<bool>, connection: Option<String>) -> Result<(), JsValue> {
    CLOUD_CONNECTION_NOTICE.with(|slot| slot.set(match connection.as_deref() {
        Some("restoring") => CloudConnectionNotice::Restoring,
        Some("reconnect") => CloudConnectionNotice::Reconnect,
        Some("offline") => CloudConnectionNotice::Offline,
        _ => CloudConnectionNotice::Hidden,
    }));
    CLOUD_CONNECTED.with(|slot| slot.set(connected));
    let changed_library_mode = CLOUD_CACHED.with(|slot| slot.replace(cached) != cached);
    CLOUD_READ_ONLY.with(|slot| slot.set(read_only.unwrap_or(false)));
    CLOUD_ONLINE.with(|slot| slot.set(online));
    CLOUD_SYNCING.with(|slot| slot.set(syncing.unwrap_or(false)));
    CLOUD_SYNC_PHASE.with(|slot| slot.set(match phase.as_deref() {
        Some("checking") => CloudSyncPhase::Checking,
        Some("downloading") => CloudSyncPhase::Downloading,
        Some("applying") => CloudSyncPhase::Applying,
        Some("uploading") => CloudSyncPhase::Uploading,
        Some("up-to-date") => CloudSyncPhase::UpToDate,
        Some("retry") => CloudSyncPhase::Retry,
        Some("quota") => CloudSyncPhase::Quota,
        Some("local-save-failed") => CloudSyncPhase::LocalSaveFailed,
        _ => CloudSyncPhase::Idle,
    }));
    CLOUD_SYNC_TIME.with(|slot| *slot.borrow_mut() = last_success.unwrap_or_default().into());
    LEAVE_SHARE_AVAILABLE.with(|slot| slot.set(leave_share_available.unwrap_or(false)));
    CLOUD_MESSAGE.with(|slot| *slot.borrow_mut() = status.into());
    let _ = with_workspace(|workspace, _, cx| {
        if changed_library_mode { workspace.refresh_web_library(cx); }
        cx.notify();
    });
    Ok(())
}

pub(crate) fn update_tab_item_title(title: &str) {
    let changed = TAB_ITEM_TITLE.with(|slot| {
        let mut previous = slot.borrow_mut();
        if previous.as_str() == title { return false; }
        title.clone_into(&mut previous);
        true
    });
    if changed { notify("tab-item-title", title); }
}

pub(crate) fn browser_notice() -> Option<(crate::ui::ToastKind, SharedString)> {
    BROWSER_NOTICE.with(|slot| slot.borrow().clone())
}

#[wasm_bindgen]
pub fn set_browser_notice(text: String, kind: &str) {
    use crate::ui::ToastKind;
    let kind = match kind {
        "error" => ToastKind::Error,
        "success" => ToastKind::Success,
        _ => ToastKind::Info,
    };
    BROWSER_NOTICE.with(|slot| *slot.borrow_mut() = (!text.is_empty()).then(|| (kind, text.into())));
    let _ = with_workspace(|_, _, cx| cx.notify());
}

pub(crate) fn download_progress() -> Option<SharedString> {
    DOWNLOAD_PROGRESS.with(|slot| {
        let progress = slot.borrow();
        (!progress.is_empty()).then(|| progress.clone())
    })
}

#[wasm_bindgen]
pub fn set_download_progress(status: String) {
    DOWNLOAD_PROGRESS.with(|slot| *slot.borrow_mut() = status.into());
    let _ = with_workspace(|_, _, cx| cx.notify());
}

#[wasm_bindgen]
pub fn set_save_status(status: String, phase: Option<String>) -> Result<(), JsValue> {
    let phase = match phase.as_deref() {
        Some("pending") => BrowserSavePhase::Pending,
        Some("synced") => BrowserSavePhase::Synced,
        Some("saving") => BrowserSavePhase::Saving,
        Some("syncing") => BrowserSavePhase::Syncing,
        Some("offline") => BrowserSavePhase::Offline,
        Some("failed") => BrowserSavePhase::Failed,
        Some("attention") => BrowserSavePhase::NeedsAttention,
        Some("read-only") => BrowserSavePhase::ReadOnly,
        _ => BrowserSavePhase::Saved,
    };
    let changed = SAVE_STATUS.with(|slot| {
        let mut current = slot.borrow_mut();
        if current.0 == phase && current.1.as_ref() == status.as_str() { return false; }
        *current = (phase, status.into());
        true
    });
    // WebGPU opens the first window asynchronously. The first frame reads
    // the stored status even if there was no window to notify yet.
    if changed { let _ = with_workspace(|_, _, cx| cx.notify()); }
    Ok(())
}
pub(crate) fn can_edit(id: &str, doc: &Document) -> bool {
    if crate::browser_shared::is_route(id) {
        return writable() && crate::browser_shared::can_edit(id) && crate::web_protocol::unsupported(doc).is_none();
    }
    personal_writable() && journal(|j| Ok(!j.read_only(id, doc))).unwrap_or(false)
}
pub(crate) fn can_manage(id: &str) -> bool {
    personal_writable() && journal(|j| Ok(j.can_manage(id))).unwrap_or(false)
}
pub(crate) fn owned_original_route(entry: &Entry) -> Option<String> {
    crate::browser_shared::owned_route(entry.meta.share_root.as_deref()?, &entry.id)
}
pub(crate) fn personal_entries() -> Vec<Entry> {
    personal_entries_with_marks(&shared_entries())
}

fn personal_entries_with_marks(shared: &[Entry]) -> Vec<Entry> {
    journal(|j| {
        let mut rows = j.workspace_rows(true);
        crate::browser_shared::overlay_personal_rows(&mut rows);
        let marks: std::collections::BTreeMap<_, _> = shared.iter()
            .filter_map(|entry| Some((crate::browser_shared::owned_source(&entry.id)?, (entry.meta.pinned, entry.meta.starred))))
            .collect();
        for row in &mut rows {
            if let Some(root) = &row.meta.share_root
                && let Some(&(pinned, starred)) = marks.get(&(root.clone(), row.id.clone())) {
                row.meta.pinned = pinned;
                row.meta.starred = starred;
            }
        }
        Ok(rows)
    }).unwrap_or_default()
}
pub(crate) fn last_document() -> Option<String> { journal(|j| Ok(j.state.selected.clone())).ok().flatten() }
pub(crate) fn entries() -> Vec<Entry> {
    let shared = shared_entries();
    let mut entries = personal_entries_with_marks(&shared);
    entries.extend(shared);
    entries
}
pub(crate) fn shared_entries() -> Vec<Entry> {
    let mut entries = crate::browser_shared::entries();
    let sources = (cloud_cached() && !SHARED_ONLY.with(Cell::get)).then(crate::browser_shared::mark_sources);
    let _ = journal(|j| {
        crate::web_organizer::Organizer::open(j, &entries, cloud_cached()).project(&mut entries, j);
        for entry in &mut entries {
            if let Some(width) = j.state.shared_page_widths.get(&entry.id) { entry.meta.width = *width; }
            if let Some(opened) = j.state.opened.get(&entry.id) { entry.meta.opened = *opened; }
            if let Some((root, id)) = crate::browser_shared::owned_source(&entry.id)
                && id == root && let Ok(original) = j.meta(&id)
                && original.share_root.as_deref() == Some(root.as_str()) {
                if original.created != 0 { entry.meta.created = original.created; }
                entry.meta.modified = entry.meta.modified.max(original.modified);
            }
            if let Some(source) = sources.as_ref().and_then(|sources| sources.get(&entry.id)).filter(|source| share_mark_matches(j, source)) {
                if source.personal_document {
                    if let Some(meta) = j.owned_shared_document(&source.id) {
                        entry.meta.pinned = meta.pinned;
                        entry.meta.starred = meta.starred;
                    }
                } else {
                    if let Some(mark) = j.shared_mark(&source.id, SharedMark::Pin) { entry.meta.pinned = mark != 0; }
                    if let Some(mark) = j.shared_mark(&source.id, SharedMark::Star) { entry.meta.starred = mark; }
                }
            }
        }
        Ok(())
    });
    entries
}

pub(crate) fn set_shared_page_width(id: &str, width: PageWidth) -> anyhow::Result<()> {
    anyhow::ensure!(crate::browser_shared::meta(id).is_some_and(|meta| meta.folder.is_none()), "共享文档暂不可用");
    local_change(|j| { j.state.shared_page_widths.insert(id.into(), width); Ok(()) })
}

fn share_mark_matches(j: &Journal, source: &crate::browser_shared::MarkSource) -> bool {
    // A native mark key contains only an original UUID. A different personal
    // document with that UUID must not supply marks for this shared route.
    !j.has_catalogue_entry(&source.id) || source.owned_root.as_ref().is_some_and(|root|
        j.meta(&source.id).ok().and_then(|meta| meta.share_root).as_ref() == Some(root))
}

pub(crate) fn set_owned_document_mark(id: &str, mark: SharedMark, value: u64) -> anyhow::Result<bool> {
    if !personal_writable() || !journal(|j| Ok(j.owned_shared_document(id).is_some()))? { return Ok(false); }
    local_change(|j| j.set_owned_share_mark(id, mark, value))?;
    Ok(true)
}

pub(crate) fn set_share_mark(id: &str, mark: SharedMark, value: u64) -> anyhow::Result<()> {
    anyhow::ensure!(crate::browser_shared::meta(id).is_some(), "共享文档暂不可用");
    let source = if cloud_cached() && !SHARED_ONLY.with(Cell::get) { crate::browser_shared::mark_sources().remove(id) } else { None };
    local_change(|j| {
        if let Some(source) = source.filter(|source| share_mark_matches(j, source)) {
            if source.personal_document { j.set_owned_share_mark(&source.id, mark, value)?; }
            else { j.set_shared_mark(&source.id, mark, value)?; }
            if let Some(state) = j.state.shared_organization.get_mut(id) { mark.local_value(state, 0); }
        } else {
            mark.local_value(j.state.shared_organization.entry(id.into()).or_default(), value);
        }
        if j.state.shared_organization.get(id).is_some_and(|state| !state.pinned && state.starred == 0 && state.parent.is_none()) {
            j.state.shared_organization.remove(id);
        }
        Ok(())
    })
}
pub(crate) fn is_collection(id: &str) -> bool {
    journal(|j| Ok(crate::web_organizer::is_collection(j, id, cloud_cached()))).unwrap_or(false)
}
pub(crate) fn can_place_in_collection(entry: &Entry) -> bool {
    entry.meta.share_root.as_ref() == Some(&entry.id) || is_collection(&entry.id)
}
pub(crate) fn move_collections(ids: &[String], parent: Option<&str>) -> anyhow::Result<()> {
    edit_organizer(|organizer| organizer.move_items(ids, parent))
}
pub(crate) fn reorder_shared(id: &str, anchor: &str, position: crate::tree::DropPosition) -> anyhow::Result<()> {
    let entries = shared_entries();
    local_change(|j| crate::web_organizer::Organizer::open(j, &crate::browser_shared::entries(), cloud_cached())
        .reorder(j, &entries, id, anchor, position))
}
pub(crate) fn remove_collection(id: &str) -> anyhow::Result<()> {
    edit_organizer(|organizer| organizer.remove(id))
}
fn edit_organizer<T>(edit: impl FnOnce(&mut crate::web_organizer::Organizer) -> anyhow::Result<T>) -> anyhow::Result<T> {
    local_change(|j| {
        let mut organizer = crate::web_organizer::Organizer::open(j, &crate::browser_shared::entries(), cloud_cached());
        let value = edit(&mut organizer)?;
        organizer.save(j)?;
        Ok(value)
    })
}
pub(crate) fn list_trash() -> Vec<crate::store::TrashEntry> {
    journal(|j| {
        let mut rows = j.list_trash();
        rows.retain(|row| !j.meta(&row.id).ok().and_then(|meta| meta.share_root)
            .is_some_and(|root| crate::browser_shared::provides_linked_trash(&root, &row.id)));
        rows.extend(crate::browser_shared::owner_trash());
        rows.sort_by(|a, b| b.deleted.cmp(&a.deleted).then_with(|| a.id.cmp(&b.id)));
        Ok(rows)
    }).unwrap_or_default()
}

pub(crate) fn trash_kind(id: &str) -> (bool, bool) {
    if crate::web_shared_route(id) { return (crate::browser_shared::shared_trash_is_folder(id), true); }
    journal(|j| j.meta(id).map(|meta| (meta.folder.is_some(), meta.share_root.is_some()))).unwrap_or_default()
}
pub(crate) fn load(id: &str) -> anyhow::Result<Document> {
    if crate::browser_shared::is_route(id) { return crate::browser_shared::load(id); }
    journal(|j| {
        if let Some(root) = j.meta(id).ok().and_then(|meta| meta.share_root) {
            let entry = crate::browser_shared::owned_entry(&root, id).ok_or_else(|| anyhow::anyhow!("共享原文暂不可用，请联网后重试"))?;
            return crate::browser_shared::load(&entry.id);
        }
        j.load(id)
    })
}
pub(crate) fn touch(id: &str) -> Option<Meta> {
    if crate::browser_shared::is_route(id) {
        let mut meta = shared_entries().into_iter().find(|entry| entry.id == id)?.meta;
        if writable() {
            meta.opened = crate::time::now();
            let _ = journal(|j| { j.state.opened.insert(id.into(), meta.opened); Ok(()) });
            notify("state", "");
        }
        return Some(meta);
    }
    journal(|j| {
        let mut meta = j.meta(id)?;
        if meta.folder.is_none() { j.state.selected = Some(id.into()); }
        if writable() {
            meta.opened = crate::time::now();
            j.state.opened.insert(id.into(), meta.opened);
            notify("state", "");
        }
        Ok(meta)
    }).ok()
}
fn change<R>(f: impl FnOnce(&mut Journal) -> anyhow::Result<R>) -> anyhow::Result<R> {
    anyhow::ensure!(personal_writable(), "当前无法编辑个人文档");
    journal(|j| {
        let before = j.state.outbox.len();
        let result = f(j)?;
        if before != j.state.outbox.len() { notify("changed", ""); }
        Ok(result)
    })
}
pub(crate) fn create_document(doc: &Document, parent: Option<&str>) -> anyhow::Result<String> {
    if let Some(parent) = parent.filter(|id| crate::browser_shared::is_route(id)) {
        return edit_shared_room(|state| crate::browser_shared::create_in_folder(parent, doc.title.text.clone(), Some(doc.clone()), state));
    }
    change(|j| j.create_document(doc.clone(), parent))
}
pub(crate) fn create_folder(title: &str, parent: Option<&str>) -> anyhow::Result<String> {
    if let Some(parent) = parent.filter(|id| crate::browser_shared::is_route(id)) {
        return edit_shared_room(|state| crate::browser_shared::create_in_folder(parent, title.into(), None, state));
    }
    change(|j| j.create_folder(title, parent))
}
pub(crate) fn can_create_in_shared_folder(id: &str) -> bool {
    writable() && SHARED_EDIT_PREVIEW.with(Cell::get) && crate::browser_shared::can_create_in_folder(id)
}
pub(crate) fn shared_move_root(ids: &[String]) -> Option<(String, String)> {
    if !writable() || !SHARED_EDIT_PREVIEW.with(Cell::get) { return None; }
    crate::browser_shared::move_root(ids)
}

pub(crate) fn sidebar_shared_drag(entry: &Entry) -> Option<(String, String)> {
    let source = if crate::web_shared_route(&entry.id) { entry.id.clone() } else { owned_original_route(entry)? };
    let (root, _) = shared_move_root(std::slice::from_ref(&source))?;
    Some((source, root))
}

pub(crate) fn sidebar_shared_target(root: &str, entry: &Entry) -> Option<String> {
    let target = if crate::web_shared_route(&entry.id) { entry.id.clone() } else { owned_original_route(entry)? };
    let (scope, _) = root.rsplit_once(':')?;
    (target.rsplit_once(':')?.0 == scope).then_some(target)
}

pub(crate) fn move_shared_children(ids: &[String], target: &str) -> anyhow::Result<()> {
    edit_shared_room(|state| crate::browser_shared::move_children(ids, target, state))
}

pub(crate) fn reorder_shared_child(id: &str, parent: &str, before: Option<&str>) -> anyhow::Result<()> {
    edit_shared_room(|state| crate::browser_shared::reorder_child(id, parent, before, state))
}
pub(crate) fn owned_share_move_target(id: &str) -> Option<String> {
    if !writable() || !cloud_connected() || !cloud_online() || !SHARED_EDIT_PREVIEW.with(Cell::get) { return None; }
    let route = if crate::web_shared_route(id) { id.into() } else {
        journal(|j| Ok(match j.live_meta(id) {
            Ok(meta) => meta.share_root.as_deref().and_then(|root| crate::browser_shared::owned_route(root, id)),
            Err(_) => crate::browser_shared::owned_folder_alias(id, &j.owned_share_roots()),
        })).ok()??
    };
    (crate::browser_shared::is_owned(&route) && can_create_in_shared_folder(&route)).then_some(route)
}

pub(crate) fn stage_owner_move(ids: &[String], route: &str) -> anyhow::Result<()> {
    anyhow::ensure!(owned_share_move_target(route).is_some(), "共享目标已变更，原文仍保留在我的文档");
    journal(|j| crate::browser_shared::stage_owner_move(j, ids, route))?;
    notify("changed", "");
    Ok(())
}
pub(crate) fn can_move_into_folder(id: &str, folder: &Entry) -> bool {
    if id == folder.id { return false; }
    if crate::web_shared_route(id) {
        return shared_move_root(&[id.to_owned()]).is_some_and(|(root, _)| folder.meta.share_root.as_ref() == Some(&root))
            && can_create_in_shared_folder(&folder.id);
    }
    can_manage(&folder.id) || owned_share_move_target(&folder.id).is_some()
}
pub(crate) fn sidebar_folder_target(id: &str) -> Option<String> {
    if !writable() { return None; }
    if crate::browser_shared::is_route(id) { return can_create_in_shared_folder(id).then(|| id.to_owned()); }
    let meta = journal(|j| j.live_meta(id)).ok()?;
    meta.folder.as_ref()?;
    if let Some(root) = meta.share_root {
        let route = crate::browser_shared::owned_route(&root, id)?;
        return can_create_in_shared_folder(&route).then_some(route);
    }
    journal(|j| j.import_destination(Some(id))).ok().map(|()| id.to_owned())
}
fn edit_shared_room<R>(edit: impl FnOnce(&mut State) -> anyhow::Result<R>) -> anyhow::Result<R> {
    anyhow::ensure!(writable() && SHARED_EDIT_PREVIEW.with(Cell::get), "此共享文件夹为只读");
    let result = journal(|j| edit(&mut j.state))?;
    notify("changed", "");
    Ok(result)
}
pub(crate) fn create_board(title: &str, board: &crate::whiteboard::Board, parent: Option<&str>) -> anyhow::Result<String> {
    change(|j| j.create_board(title, board, parent))
}
pub(crate) fn reference_target(entry: &Entry) -> Option<String> {
    if entry.meta.folder.is_some() || !writable() { return None; }
    if entry.meta.share_root.is_some() || crate::web_shared_route(&entry.id) {
        let route = if crate::web_shared_route(&entry.id) { entry.id.clone() } else { owned_original_route(entry)? };
        return (SHARED_EDIT_PREVIEW.with(Cell::get) && crate::browser_shared::can_set_refs(&route)).then_some(route);
    }
    can_manage(&entry.id).then(|| entry.id.clone())
}

pub(crate) fn set_refs_hidden(target: &str, hidden: bool) -> anyhow::Result<()> {
    if crate::browser_shared::is_route(target) {
        return edit_shared_room(|state| crate::browser_shared::set_refs_hidden(target, hidden, state));
    }
    update_meta(target, |meta| meta.refs_hidden = hidden)
}

pub(crate) fn update_meta(id: &str, f: impl FnOnce(&mut Meta)) -> anyhow::Result<()> {
    change(|j| j.update_meta(id, f))
}
pub(crate) fn set_parent(id: &str, parent: Option<&str>) -> anyhow::Result<Meta> {
    change(|j| j.set_parent(id, parent))
}
pub(crate) fn move_entries(ids: &[String], parent: Option<&str>) -> anyhow::Result<Vec<crate::store::FileDelta>> {
    change(|j| j.move_entries(ids, parent))
}
pub(crate) fn reorder_personal(id: &str, anchor: &str, position: crate::tree::DropPosition) -> anyhow::Result<Vec<crate::store::FileDelta>> {
    change(|j| j.reorder_personal(id, anchor, position))
}
pub(crate) fn apply_file_history(changes: &[crate::store::FileDelta], redo: bool) -> anyhow::Result<()> {
    change(|j| {
        if changes.iter().all(|delta| delta.before.is_some() && delta.after.is_some()) {
            j.apply_location_history(changes, redo)
        } else {
            j.apply_lifecycle_history(changes, redo)
        }
    })
}
pub(crate) fn initialize_manual_order() -> anyhow::Result<()> {
    if !writable() { return Ok(()); }
    local_change(Journal::initialize_manual_order)
}

pub(crate) fn copy_documents(ids: &[String]) -> anyhow::Result<Vec<String>> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use std::collections::{BTreeMap, BTreeSet};
    use crate::web_protocol::{NewEntry, content};
    change(|j| {
        let mut rows = j.workspace_entries();
        rows.extend(crate::browser_shared::entries());
        let tree = crate::tree::Tree::new(&rows);
        let by_id = rows.iter().map(|row| (row.id.as_str(), row)).collect::<BTreeMap<_, _>>();
        let covered = ids.iter().flat_map(|id| tree.subtree(id).into_iter().skip(1)).collect::<BTreeSet<_>>();
        let mut entries = vec![];
        let mut assets = BTreeMap::new();
        let mut roots = vec![];
        for id in ids.iter().filter(|id| !covered.contains(*id)) {
            let mut mapping = BTreeMap::<String, String>::new();
            for key in tree.subtree(id) {
                let row = by_id.get(key.as_str()).ok_or_else(|| anyhow::anyhow!("文档暂不可用"))?;
                let shared = crate::web_shared_route(&key);
                let root = key == *id;
                anyhow::ensure!(!shared || row.meta.folder.is_none(), "请打开共享文件夹后选择要创建副本的文档");
                anyhow::ensure!(shared || j.can_manage(&key), "请在共享工作区管理此项目");
                let new = uuid::Uuid::new_v4().to_string();
                let copy_title = || crate::localized_format!("{} 副本", "{} copy", crate::settings::display_title(&row.title));
                let mut meta = Meta { width: row.meta.width, kind: row.meta.kind, ..Default::default() };
                if !shared {
                    meta.parent = row.meta.parent.as_ref().map(|parent| mapping.get(parent).unwrap_or(parent).clone());
                }
                let document = if let Some(folder) = &row.meta.folder {
                    meta.folder = Some(if root { copy_title() } else { folder.clone() });
                    None
                } else {
                    let mut doc = if shared { crate::browser_shared::load(&key)? } else { j.load(&key)? };
                    if root { doc.title = crate::model::RichText::plain(copy_title()); }
                    if shared {
                        for path in content::local_assets(&doc) {
                            let encoded = crate::browser_shared::asset(&key, &path).ok_or_else(|| anyhow::anyhow!("共享文档的附件尚未下载"))?;
                            anyhow::ensure!(j.state.assets.get(&path).is_none_or(|local| local == &encoded), "副本的附件路径与文档库中的文件冲突");
                            let bytes = STANDARD.decode(encoded)?;
                            anyhow::ensure!(assets.get(&path).is_none_or(|file| file == &bytes), "选中文档的附件路径冲突");
                            assets.insert(path, bytes);
                        }
                    }
                    Some(doc)
                };
                if root { roots.push(new.clone()); }
                mapping.insert(key, new.clone());
                entries.push(NewEntry { id: new, meta, document });
            }
        }
        j.import_tree(entries, assets)?;
        Ok(roots)
    })
}
pub(crate) fn rename(id: &str, title: &str) -> anyhow::Result<Meta> {
    if is_collection(id) {
        return edit_organizer(|organizer| organizer.rename(id, title));
    }
    if crate::browser_shared::is_route(id) {
        anyhow::ensure!(shared_move_root(&[id.to_owned()]).is_some(), "此共享项目无法重命名");
        return edit_shared_room(|state| crate::browser_shared::rename_child(id, title, state));
    }
    change(|j| j.rename(id, title))
}
pub(crate) fn trash_entries(entries: &[(String, Option<String>)]) -> anyhow::Result<Vec<crate::store::FileDelta>> {
    change(|j| j.trash_with_history(entries))
}
pub(crate) fn trash_shared_children(ids: &[String]) -> anyhow::Result<()> {
    edit_shared_room(|state| crate::browser_shared::trash_children(ids, state))
}
pub(crate) fn can_edit_trash(id: &str) -> bool {
    writable() && (!crate::web_shared_route(id) || (SHARED_EDIT_PREVIEW.with(Cell::get) && crate::browser_shared::edit_owner_trash(id)))
}
pub(crate) fn restore(id: &str) -> anyhow::Result<(bool, Vec<crate::store::FileDelta>)> {
    if crate::web_shared_route(id) {
        return edit_shared_room(|state| crate::browser_shared::restore_child(id, state)).map(|()| (false, vec![]));
    }
    change(|j| j.restore_with_history(id))
}
pub(crate) fn offline_recoveries() -> Vec<(String, String)> {
    journal(|j| Ok(j.offline_recoveries())).unwrap_or_default()
}
pub(crate) fn resolve_offline_recovery(id: &str, keep: bool) -> anyhow::Result<Option<String>> {
    local_change(|j| j.resolve_offline_recovery(id, keep))
}
pub(crate) fn purge_trash(ids: &[String], success: &str) -> anyhow::Result<()> {
    anyhow::ensure!(writable(), "此文档库在另一个标签页打开");
    if ids.iter().any(|id| crate::web_shared_route(id)) {
        anyhow::ensure!(SHARED_EDIT_PREVIEW.with(Cell::get), "此共享文件夹为只读");
        journal(|j| crate::browser_shared::purge_children(ids, &mut j.state))?;
    } else { journal(|j| j.purge_trash(ids))?; }
    notify("trash-purged", success);
    Ok(())
}

pub(crate) fn clear_trash(ids: &[String], success: &str) -> anyhow::Result<()> {
    anyhow::ensure!(writable(), "此文档库在另一个标签页打开");
    let (shared, personal): (Vec<_>, Vec<_>) = ids.iter().cloned().partition(|id| crate::web_shared_route(id));
    let (deleted, protected) = journal(|j| {
        let (local, unavailable) = j.clear_personal_trash(&personal)?;
        let (owned, retained) = if SHARED_EDIT_PREVIEW.with(Cell::get) {
            crate::browser_shared::purge_owned_trash_groups(&shared, &mut j.state)
        } else { (0, shared.len()) };
        Ok((local + owned, unavailable + retained))
    })?;
    anyhow::ensure!(deleted > 0 || protected == 0, "{}", crate::settings::tr(
        "共享文件夹项目已保留，请在支持共享管理的设备上处理。",
        "Shared folder items were kept. Manage them on a device that supports shared Trash."));
    let message = if protected > 0 {
        crate::localized_format!("已删除 {} 项，保留 {} 项共享内容。",
            "Removed {} items and kept {} shared items.", deleted, protected)
    } else if deleted == 0 {
        crate::settings::tr("回收站内容已更新", "Trash contents updated").into()
    } else { success.into() };
    notify("trash-purged", &message);
    Ok(())
}

#[wasm_bindgen]
pub fn confirm_trash_saved(message: &str) -> Result<(), JsValue> {
    with_workspace(|workspace, _, cx| workspace.show_toast(message, cx))
}

#[wasm_bindgen]
pub fn expire_trash(fresh_cloud_catalogue: bool) -> Result<bool, JsValue> {
    if !writable() || (cloud_cached() && !fresh_cloud_catalogue) { return Ok(false); }
    with_workspace(|workspace, _, cx| {
        if workspace.view != crate::app::View::Trash { return Ok(false); }
        let changed = journal(|j| j.expire_trash(crate::time::now())).map_err(error)?;
        if changed { workspace.refresh_web_library(cx); }
        Ok(changed)
    })?
}

#[wasm_bindgen]
pub fn upload_pending(id: &str) -> bool {
    journal(|j| Ok(j.state.outbox.iter().any(|edit| edit.id == id && !j.withhold_upload(&edit.note)))).unwrap_or(false)
}
fn local_change<T>(f: impl FnOnce(&mut Journal) -> anyhow::Result<T>) -> anyhow::Result<T> {
    let value = change(f)?;
    notify("state", "");
    Ok(value)
}
pub(crate) fn settings() -> crate::store::Settings {
    journal(|j| Ok(j.state.settings.clone())).unwrap_or_default()
}
pub(crate) fn save_settings(settings: &crate::store::Settings) -> anyhow::Result<()> {
    local_change(|j| { j.state.settings = settings.clone(); Ok(()) })
}
pub(crate) fn versions(id: &str) -> Vec<fdl_core::versions::Version> {
    if crate::browser_shared::is_route(id) {
        if !can_use_history(id) { return Vec::new(); }
        return journal(|j| Ok(j.state.history.versions(id))).unwrap_or_default();
    }
    journal(|j| Ok(j.versions(id))).unwrap_or_default()
}
pub(crate) fn can_use_history(id: &str) -> bool {
    if crate::browser_shared::is_route(id) { writable() && crate::browser_shared::can_edit(id) }
    else { can_manage(id) }
}
pub(crate) fn cloud_versions(id: &str) -> anyhow::Result<Vec<(i64, String, String)>> {
    anyhow::ensure!(cloud_cached(), "This is not an iCloud library");
    journal(|j| j.cloud_versions(id))
}
pub(crate) fn cloud_version(id: &str, sequence: i64) -> anyhow::Result<Document> {
    anyhow::ensure!(cloud_cached() && cloud_read_only(), "A read-only iCloud library is required");
    journal(|j| j.cloud_version(id, sequence))
}
pub(crate) fn restore_cloud_version(id: &str, sequence: i64) -> anyhow::Result<String> {
    anyhow::ensure!(cloud_cached(), "This is not an iCloud library");
    change(|j| j.restore_cloud_version(id, sequence))
}
pub(crate) fn version_document(id: &str, name: &str) -> anyhow::Result<Document> {
    if crate::browser_shared::is_route(id) {
        anyhow::ensure!(can_use_history(id), "此共享文档的版本历史暂不可用");
        return journal(|j| j.state.history.document(id, name));
    }
    journal(|j| j.version_document(id, name))
}
pub(crate) fn version_diff(id: &str, name: &str, baseline: Option<&str>) -> anyhow::Result<Vec<fdl_core::diff::Line>> {
    use crate::docxml::serialize;
    let version = serialize(&version_document(id, name)?);
    let other = serialize(&match baseline { Some(name) => version_document(id, name)?, None => load(id)? });
    let (old, new) = if baseline.is_some_and(|other| other < name) { (&other, &version) } else { (&version, &other) };
    Ok(fdl_core::diff::diff(old, new, false))
}
pub(crate) fn save_version(id: &str) -> anyhow::Result<bool> {
    if crate::browser_shared::is_route(id) {
        anyhow::ensure!(can_use_history(id), "此共享文档的版本历史暂不可用");
        let doc = crate::browser_shared::load(id)?;
        return local_change(|j| {
            let Some(snapshot) = j.state.history.prepare(id, &doc, crate::time::now_ms())? else { return Ok(false); };
            j.state.history.append(id, snapshot, j.state.settings.history_limit());
            Ok(true)
        });
    }
    local_change(|j| j.save_version(id))
}
pub(crate) fn set_version_label(id: &str, name: &str, label: Option<&str>) -> anyhow::Result<()> {
    if crate::browser_shared::is_route(id) {
        anyhow::ensure!(can_use_history(id), "此共享文档的版本历史暂不可用");
        return local_change(|j| j.state.history.label(id, name, label));
    }
    local_change(|j| j.set_version_label(id, name, label))
}
pub(crate) fn delete_version(id: &str, name: &str) -> anyhow::Result<()> {
    if crate::browser_shared::is_route(id) {
        anyhow::ensure!(can_use_history(id), "此共享文档的版本历史暂不可用");
        return local_change(|j| { j.state.history.remove(id, name); Ok(()) });
    }
    local_change(|j| j.delete_version(id, name))
}
pub(crate) fn restore_version(id: &str, name: &str) -> anyhow::Result<Document> {
    if crate::browser_shared::is_route(id) {
        let core = crate::editor::core::Core::new(version_document(id, name)?);
        edit_shared_room(|state| crate::browser_shared::edit(id, &core, &mut None, state, Default::default(), true))?;
        return crate::browser_shared::load(id);
    }
    change(|j| j.restore_version(id, name))
}

pub(crate) fn save(id: &str, core: &crate::editor::core::Core, saved: &mut Option<u64>) -> anyhow::Result<(Meta, bool)> {
    anyhow::ensure!(writable(), "此文档库在另一个标签页打开");
    journal(|j| {
        if crate::browser_shared::is_route(id) {
            let (meta, changed) = crate::browser_shared::edit(id, core, saved, &mut j.state, Default::default(), false)?;
            if changed { notify("changed", ""); }
            return Ok((meta, false));
        }
        let before = j.state.outbox.len();
        anyhow::ensure!(personal_writable(), "当前无法编辑个人文档");
        *saved = j.edit(id, core, *saved)?;
        if before != j.state.outbox.len() { notify("changed", ""); }
        Ok((j.meta(id)?, false))
    })
}

#[wasm_bindgen]
pub fn set_document_touch_layout(touch: bool) {
    crate::ui::DOCUMENT_TOUCH_LAYOUT.set(touch);
    let _ = with_workspace(|_, _, cx| cx.notify());
}

/// Screen-reader / keyboard path for the empty library "New Note" control.
/// Creates a document through the same Workspace path as ⌥⌘N and focuses the editor.
#[wasm_bindgen]
pub fn a11y_new_note() -> Result<(), JsValue> {
    with_workspace(|workspace, window, cx| {
        if !personal_writable() && !shared_creation() && !invitation_preview() {
            return Err(error("当前无法新建文档"));
        }
        workspace.new_doc(window, cx);
        Ok(())
    })?
}

fn board_navigation(phase: u8, x: f64, y: f64, next_x: f64, next_y: f64, scale: f64) -> bool {
    with_workspace(|ws, window, cx| {
        let Some(board) = ws.editor.as_ref().and_then(|editor| editor.read(cx).board_view()) else { return false };
        board.update(cx, |board, cx| {
            match phase {
                0 => return board.begin_two_finger_navigation(window, cx),
                1 => board.update_two_finger_navigation([x, y], [next_x, next_y], scale, cx),
                2 => board.end_two_finger_navigation(),
                _ => return false,
            }
            true
        })
    }).unwrap_or(false)
}

#[wasm_bindgen]
pub fn start(raw: &str, writable: bool, preferences: Option<String>, invitation_preview: Option<bool>, initial_shares: Option<String>, shared_edit_preview: Option<bool>, restored_library: Option<String>, restore_shared: Option<bool>) -> Result<(), JsValue> {
    WRITE_ACCESS.with(|slot| slot.set(writable));
    RESTORED_LIBRARY.with(|slot| *slot.borrow_mut() = restored_library.map(Into::into));
    INVITATION_PREVIEW.with(|slot| slot.set(invitation_preview.unwrap_or(false)));
    SHARED_EDIT_PREVIEW.with(|slot| slot.set(shared_edit_preview.unwrap_or(false) && initial_shares.is_some()));
    console_error_panic_hook::set_once(); gpui_web::init_logging();
    let journal = parse_library(raw)?;
    let navigation = Closure::<dyn FnMut(u8, f64, f64, f64, f64, f64) -> bool>::new(board_navigation);
    install_board_navigation(navigation.into_js_value());
    JOURNAL.with(|slot| *slot.borrow_mut() = Some(journal));
    if let Some(raw) = initial_shares {
        replace_room_data(&raw)?;
        prune_owned_rooms().map_err(error)?;
        SHARED_STATUS.with(|slot| *slot.borrow_mut() = if SHARED_EDIT_PREVIEW.with(Cell::get) { "合成共享库" } else { "演示文档 · 只读预览" }.into());
    }
    let app = crate::web::application().run_embedded(move |cx| {
        let fonts: Vec<Cow<'static, [u8]>> = vec![
            Cow::Borrowed(include_bytes!("../web/fonts/Inter-Regular.ttf")),
            Cow::Borrowed(include_bytes!("../web/fonts/Inter-Medium.ttf")),
            Cow::Borrowed(include_bytes!("../web/fonts/Inter-SemiBold.ttf")),
            Cow::Borrowed(include_bytes!("../web/fonts/Inter-Bold.ttf")),
            Cow::Borrowed(include_bytes!("../web/fonts/Inter-Italic.ttf")),
            Cow::Borrowed(include_bytes!("../web/fonts/Inter-MediumItalic.ttf")),
            Cow::Borrowed(include_bytes!("../web/fonts/Inter-SemiBoldItalic.ttf")),
            Cow::Borrowed(include_bytes!("../web/fonts/Inter-BoldItalic.ttf")),
            Cow::Borrowed(include_bytes!("../web/fonts/JetBrainsMono-Regular.ttf")),
            Cow::Borrowed(include_bytes!("../web/fonts/JetBrainsMono-Italic.ttf")),
            Cow::Borrowed(include_bytes!("../web/fonts/JetBrainsMono-Bold.ttf")),
        ];
        cx.text_system().add_fonts(fonts).expect("browser fonts");
        if let Some(prefs) = preferences.filter(|value| serde_json::from_str::<crate::settings::Preferences>(value).is_ok()) {
            let path = crate::store::Store::internal_dir().join("preferences.json");
            fdl_core::vfs::seed(&path, prefs.into_bytes());
        }
        crate::app::bind_keys(cx);
        crate::init_app(cx);
        crate::cloud::init(cx);
        crate::shortcuts::init(cx);
        cx.intercept_keystrokes(|event, window, cx| {
            if event.keystroke.key != "escape" { return; }
            let Some(Some(workspace)) = window.root::<Workspace>() else { return };
            if workspace.read(cx).web_conflict_review_visible() {
                workspace.update(cx, |w, cx| w.close_web_conflict_review(window, cx));
                cx.stop_propagation();
            }
        }).detach();
        cx.open_window(WindowOptions::default(), |window, cx| cx.new(|cx| {
            let mut workspace = Workspace::new(window, cx);
            if restore_shared.unwrap_or(false) {
                let restore = remembers_last_document();
                if restore { workspace.show_web_shared(cx); }
                notify("shared-reload-ready", if restore { "1" } else { "0" });
            }
            workspace
        })).expect("open browser window");
        notify("ready", crate::settings::lang().code());
    });
    APPLICATION.with(|slot| *slot.borrow_mut() = Some(app));
    Ok(())
}

fn flush() -> Result<(), JsValue> {
    with_workspace(|workspace, _, cx| {
        if workspace.editor.as_ref().is_some_and(|ed| ed.read(cx).composing()) { Err(error("composition-pending")) }
        else if workspace.flush(cx) { Ok(()) }
        else { Err(error(workspace.save_error())) }
    })?
}

#[wasm_bindgen]
pub fn export_state() -> Result<String, JsValue> {
    flush()?;
    journal(|j| Ok(serde_json::to_string(&j.state)?)).map_err(error)
}

#[wasm_bindgen]
pub fn startup_catalogue() -> Result<String, JsValue> {
    with_workspace(|workspace, _, _| {
        let mut entries: Vec<_> = workspace.entries.iter()
            .filter(|entry| uuid::Uuid::parse_str(&entry.id).is_ok()).collect();
        entries.sort_by_key(|entry| std::cmp::Reverse((entry.meta.opened, entry.meta.modified)));
        let rows: Vec<_> = entries.into_iter().map(|entry| (
            &entry.id, crate::settings::display_title(&entry.title), entry.meta.folder.is_some(),
        )).collect();
        serde_json::to_string(&rows).map_err(error)
    })?
}

#[wasm_bindgen]
pub fn has_pending_document_save() -> bool {
    with_workspace(|workspace, _, cx| workspace.unsaved
        || workspace.editor.as_ref().is_some_and(|editor| editor.read(cx).composing())).unwrap_or(false)
}

#[wasm_bindgen]
pub fn export_local_library_backup() -> Result<String, JsValue> {
    if cloud_cached() || !writable() { return Err(error("仅可从当前标签页打开的本地文档库创建备份")); }
    flush()?;
    journal(|library| library.export_local_backup()).map_err(error)
}

#[wasm_bindgen]
pub fn replace_library(raw: &str) -> Result<(), JsValue> {
    flush()?;
    let journal = parse_library(raw)?;
    with_workspace(move |_, window, cx| {
        crate::browser_shared::clear();
        SHARED_EDIT_PREVIEW.with(|slot| slot.set(false));
        PERSONAL_ASSET_READS.with(|reads| reads.borrow_mut().clear());
        JOURNAL.with(|slot| *slot.borrow_mut() = Some(journal));
        window.replace_root(cx, Workspace::new);
    })
}

pub(crate) fn shared_status() -> SharedString { SHARED_STATUS.with(|slot| slot.borrow().clone()) }
pub(crate) fn shared_needs_connection() -> bool { SHARED_NEEDS_CONNECTION.with(Cell::get) }

#[wasm_bindgen]
pub fn set_shared_status(status: &str, needs_connection: Option<bool>) -> Result<(), JsValue> {
    SHARED_STATUS.with(|slot| *slot.borrow_mut() = status.to_owned().into());
    SHARED_NEEDS_CONNECTION.with(|slot| slot.set(needs_connection.unwrap_or(false)));
    with_workspace(|_, _, cx| cx.notify())
}

#[wasm_bindgen]
pub fn replace_shared(raw: &str) -> Result<usize, JsValue> {
    if SHARED_EDIT_PREVIEW.with(Cell::get) { flush()?; }
    let failed = replace_room_data(raw)?;
    prune_owned_rooms().map_err(error)?;
    with_workspace(|workspace, _, cx| workspace.refresh_web_library(cx))?;
    Ok(failed)
}

fn replace_room_data(raw: &str) -> Result<usize, JsValue> {
    let rooms = serde_json::from_str(raw).map_err(error)?;
    let (failed, acknowledged) = journal(|j| Ok(crate::browser_shared::replace(rooms,
        SHARED_EDIT_PREVIEW.with(Cell::get).then_some(&mut j.state)))).map_err(error)?;
    if acknowledged { notify("changed", ""); }
    Ok(failed)
}

fn prune_owned_rooms() -> anyhow::Result<()> {
    journal(|j| { crate::browser_shared::prune_owned(&j.owned_share_roots()); Ok(()) })
}

#[wasm_bindgen]
pub fn owned_share_roots() -> Result<String, JsValue> {
    let roots = journal(|j| Ok(j.owned_share_roots())).map_err(error)?;
    serde_json::to_string(&roots.into_iter().map(|(root, folder)| serde_json::json!({"root":root,"folder":folder})).collect::<Vec<_>>()).map_err(error)
}

#[wasm_bindgen]
pub fn loaded_owned_share_count() -> usize { crate::browser_shared::owned_count() }

#[wasm_bindgen]
pub fn retain_shared(raw: &str) -> Result<bool, JsValue> {
    if SHARED_EDIT_PREVIEW.with(Cell::get) { flush()?; }
    let scopes = serde_json::from_str(raw).map_err(error)?;
    let changed = crate::browser_shared::retain(scopes);
    if changed { with_workspace(|workspace, _, cx| workspace.refresh_web_library(cx))?; }
    Ok(changed)
}

#[wasm_bindgen]
pub fn complete_leave_share(raw: &str, show_toast: Option<bool>) -> Result<(), JsValue> {
    let scope = serde_json::from_str(raw).map_err(error)?;
    if crate::browser_shared::forget_guest(scope) {
        with_workspace(|workspace, _, cx| {
            workspace.refresh_web_library(cx);
            if workspace.web_shared_batch && workspace.batch.as_ref().is_some_and(Vec::is_empty) {
                workspace.batch = None;
                workspace.web_shared_batch = false;
            }
            if show_toast.unwrap_or(true) {
                workspace.show_toast(crate::settings::tr("已退出共享", "Left share"), cx);
            }
        })?;
    }
    Ok(())
}

#[derive(serde::Serialize, serde::Deserialize, PartialEq, Eq)]
pub(crate) struct LibraryLocation {
    scope: u8,
    folder: Option<String>,
    document: Option<String>,
}

pub(crate) fn publish_location(w: &mut Workspace) {
    use crate::{app::View, home::HomeTab};
    let app_object = app_object_id(w);
    if app_object != w.web_app_object.as_deref() {
        w.web_app_object = app_object.map(str::to_owned);
        notify("open-app-context", "");
    }
    if !matches!(w.view, View::Home | View::Folder | View::Doc) || w.view == View::Doc && w.current.is_none() { return; }
    let scope = match w.home.tab { HomeTab::Recent => 0, HomeTab::Starred => 1, HomeTab::Shared => 2 };
    let folder = (w.view != View::Home).then_some(w.folder_current.as_ref()).flatten();
    let document = (w.view == View::Doc).then_some(w.current.as_ref()).flatten();
    if w.web_location.as_ref().is_some_and(|old| old.scope == scope && old.folder.as_ref() == folder && old.document.as_ref() == document) { return; }
    let place = LibraryLocation {scope, folder:folder.cloned(), document:document.cloned()};
    if let Ok(raw) = serde_json::to_string(&place) { notify("library-location", &raw); }
    w.web_location = Some(place);
}

#[wasm_bindgen]
pub fn restore_library_location(raw: &str) -> Result<bool, JsValue> {
    use crate::{app::View, home::HomeTab};
    let place: LibraryLocation = serde_json::from_str(raw).map_err(error)?;
    with_workspace(|w, win, cx| {
        let scope = match place.scope {
            0 => HomeTab::Recent, 1 => HomeTab::Starred,
            2 if restored_library().is_none() => HomeTab::Shared, _ => return false,
        };
        let folder = place.folder.filter(|id| w.entries.iter().any(|e| &e.id == id && e.meta.folder.is_some()));
        let target = place.document.or_else(|| folder.clone());
        if let Some(id) = target {
            if !w.entries.iter().any(|e| e.id == id) || !w.try_open(&id, win, cx) { return false; }
        } else {
            w.show_view(View::Home, cx);
            if w.view != View::Home { return false; }
        }
        w.folder_current = folder;
        w.home.tab = scope;
        if scope == HomeTab::Shared { action("shared"); }
        cx.notify();
        true
    })
}

#[wasm_bindgen]
pub fn show_shared() -> Result<(), JsValue> {
    with_workspace(|workspace, _, cx| workspace.show_web_shared(cx))
}

#[wasm_bindgen]
pub fn active_shared_route() -> Result<Option<String>, JsValue> {
    with_workspace(|workspace, _, _| {
        let route = match workspace.view {
            crate::app::View::Doc => workspace.current.as_deref(),
            crate::app::View::Folder => workspace.folder_current.as_deref(),
            _ => None,
        };
        route.filter(|route| crate::browser_shared::meta(route).is_some()).map(str::to_owned)
    })
}

#[wasm_bindgen]
pub fn active_shared_scope() -> Result<Option<String>, JsValue> {
    let Some(route) = active_shared_route()? else { return Ok(None); };
    let Some(scope) = crate::browser_shared::route_scope(&route) else { return Ok(None); };
    Ok(Some(serde_json::json!({ "route": route, "scope": scope }).to_string()))
}

fn open_location(workspace: &Workspace) -> String {
    format!("{:?}:{:?}:{:?}:{:?}", workspace.view, workspace.current, workspace.folder_current, workspace.home.tab)
}

pub(crate) fn request_body(id: &str, workspace: &Workspace) -> bool {
    request_missing_body("document-body", id, workspace)
}

pub(crate) fn request_export_body(id: &str, workspace: &Workspace) -> bool {
    request_missing_body("document-export-body", id, workspace)
}

pub(crate) fn request_print_body(id: &str, workspace: &Workspace) -> bool {
    request_missing_body("document-print-body", id, workspace)
}

pub(crate) fn request_rename_body(id: &str, workspace: &Workspace) -> bool {
    request_missing_body("document-rename-body", id, workspace)
}

#[wasm_bindgen]
pub fn finish_body_rename(id: &str, location: &str) -> Result<bool, JsValue> {
    with_workspace(|workspace, window, cx| {
        if open_location(workspace) != location || !body_available(id) { return false; }
        workspace.start_rename(id, window, cx);
        true
    })
}

fn request_missing_body(event: &str, id: &str, workspace: &Workspace) -> bool {
    let (scope, note) = if crate::browser_shared::is_route(id) {
        if !crate::browser_shared::needs_body(id) { return false; }
        let Some(scope) = crate::browser_shared::route_scope(id) else { return false; };
        (Some(scope), id.rsplit(':').next().unwrap_or(id))
    } else {
        if !journal(|j| Ok(j.live_meta(id).is_ok() && j.text_state(id).is_err())).unwrap_or(false) { return false; }
        (None, id)
    };
    notify(event, &serde_json::json!({
        "id":id, "scope":scope, "note":note, "location":open_location(workspace)
    }).to_string());
    true
}

pub(crate) fn body_opened(id: &str, workspace: &Workspace) {
    let scope = crate::browser_shared::route_scope(id);
    let note = scope.as_ref().map_or(id, |_| id.rsplit(':').next().unwrap_or(id));
    notify("document-opened", &serde_json::json!({
        "id":id, "scope":scope, "note":note, "location":open_location(workspace)
    }).to_string());
}

#[wasm_bindgen]
pub fn finish_body_open(id: &str, location: &str) -> Result<bool, JsValue> {
    with_workspace(|workspace, window, cx| {
        if open_location(workspace) != location { return false; }
        body_available(id) && workspace.try_open(id, window, cx)
    })
}

#[wasm_bindgen]
pub fn finish_body_export(id: &str, location: &str, print: bool) -> Result<bool, JsValue> {
    with_workspace(|workspace, _, cx| {
        if open_location(workspace) != location || !body_available(id) { return false; }
        if print { workspace.print_web_document(id, cx); }
        else { workspace.open_export_md(id, cx); }
        true
    })
}

fn body_available(id: &str) -> bool {
    if crate::browser_shared::is_route(id) { crate::browser_shared::load(id).is_ok() }
    else { journal(|j| Ok(j.load(id).is_ok())).unwrap_or(false) }
}

#[wasm_bindgen]
pub fn active_personal_document() -> Result<Option<String>, JsValue> {
    with_workspace(|workspace, _, _| (workspace.view == crate::app::View::Doc)
        .then(|| workspace.current.as_deref().filter(|id| !crate::browser_shared::is_route(id))).flatten().map(str::to_owned))
}

fn body_asset_paths(document: &Document) -> std::collections::HashSet<String> {
    use crate::model::{BlockKind, FileView, Inline};
    if !cloud_read_only() {
        return crate::web_protocol::content::local_assets(document);
    }
    let mut paths: std::collections::HashSet<_> = document.cover.iter().map(|cover| cover.src.clone()).collect();
    document.for_each_block(|block| {
        match &block.kind {
            BlockKind::Image { src, .. } => { paths.insert(src.clone()); }
            BlockKind::Board(board) => paths.extend(board.files.values().filter_map(|item| item.path.clone())),
            BlockKind::File(file) if file.src_kind == "path" && file.view == FileView::Preview => {
                paths.insert(file.src.clone());
            }
            _ => {}
        }
        paths.extend(block.text.runs.iter().filter_map(|run| run.marks.inline.as_ref().and_then(Inline::file))
            .filter(|file| file.src_kind == "path").map(|file| file.src.clone()));
    });
    paths
}

#[wasm_bindgen]
pub fn missing_body_asset_paths(id: &str) -> String {
    if crate::browser_shared::is_route(id) {
        let paths = crate::browser_shared::load(id).map(|doc| body_asset_paths(&doc)).unwrap_or_default();
        let missing: Vec<_> = paths.into_iter().filter(|path|
            path.starts_with("assets/") && crate::browser_shared::with_asset(id, path, |_| ()).is_none()).collect();
        return serde_json::json!(missing).to_string();
    }
    let historical_paths = with_workspace(|w, _, cx| {
        if w.view != crate::app::View::Doc || w.current.as_deref() != Some(id) || !w.showing_cloud_version() { return None; }
        w.editor.as_ref().map(|editor| body_asset_paths(&editor.read(cx).core.doc))
    }).ok().flatten();
    let missing: Vec<_> = journal(|j| {
        let live_paths = || -> anyhow::Result<_> { Ok(body_asset_paths(&j.load(id)?)) };
        let paths = match historical_paths { Some(paths) => paths, None => live_paths()? };
        Ok(paths.into_iter().filter(|path| path.starts_with("assets/") && !j.state.assets.contains_key(path)).collect())
    }).unwrap_or_default();
    serde_json::json!(missing).to_string()
}

pub(crate) fn personal_asset_loading(note: &str, path: &str) -> bool {
    PERSONAL_ASSET_READS.with(|reads| reads.borrow().values().any(|(id, paths)| id == note && paths.contains(path)))
}

#[wasm_bindgen]
pub fn set_personal_asset_loading(request: u32, note: &str, paths: Option<Vec<String>>) -> Result<(), JsValue> {
    PERSONAL_ASSET_READS.with(|reads| {
        let mut reads = reads.borrow_mut();
        if let Some(paths) = paths {
            reads.insert(request, (note.to_owned(), paths.into_iter().collect()));
        } else {
            reads.remove(&request);
        }
    });
    with_workspace(|workspace, _, cx| {
        if workspace.current.as_deref() == Some(note) && let Some(editor) = &workspace.editor {
            editor.update(cx, |_, cx| cx.notify());
        }
    })
}

pub(crate) fn shared_asset_loading(route: Option<&str>, path: &str) -> bool {
    path.starts_with("assets/") && route.is_some_and(|route|
        SHARED_ASSET_LOAD.with(|slot| slot.borrow().as_deref() == Some(route)))
}

#[wasm_bindgen]
pub fn set_shared_asset_loading(route: Option<String>) -> Result<(), JsValue> {
    let previous = SHARED_ASSET_LOAD.with(|slot| slot.replace(route.clone()));
    with_workspace(|workspace, _, cx| {
        if let (Some(id), Some(editor)) = (&workspace.current, &workspace.editor) {
            if Some(id) == route.as_ref() || Some(id) == previous.as_ref() {
                editor.update(cx, |_, cx| cx.notify());
            }
        }
    })
}

#[wasm_bindgen]
pub fn update_shared_room(raw: &str, route: &str) -> Result<(), JsValue> {
    if SHARED_EDIT_PREVIEW.with(Cell::get) { flush()?; }
    let room = serde_json::from_str(raw).map_err(error)?;
    let acknowledged = journal(|j| crate::browser_shared::update_room(room, route,
        SHARED_EDIT_PREVIEW.with(Cell::get).then_some(&mut j.state))).map_err(error)?;
    if acknowledged { notify("changed", ""); }
    with_workspace(|workspace, _, cx| workspace.refresh_web_library(cx))
}

#[wasm_bindgen]
pub fn set_shared_write_preview(enabled: bool) { SHARED_EDIT_PREVIEW.with(|slot| slot.set(enabled)); }

#[wasm_bindgen]
pub fn shared_write_rooms() -> Result<String, JsValue> {
    if !writable() || !SHARED_EDIT_PREVIEW.with(Cell::get) { return Ok("[]".into()); }
    journal(|j| Ok(serde_json::to_string(&crate::browser_shared::pending_write_rooms(&j.state))?)).map_err(error)
}

#[wasm_bindgen]
pub fn shared_write_batch(room: Option<String>) -> Result<Option<String>, JsValue> {
    if !writable() || !SHARED_EDIT_PREVIEW.with(Cell::get) { return Ok(None); }
    let (batch, paused) = journal(|j| Ok(crate::browser_shared::next_write_batch(j, room.as_deref()))).map_err(error)?;
    if paused { show_paused_move()?; }
    Ok(batch.map(|batch| batch.to_string()))
}

#[wasm_bindgen]
pub fn has_ready_shared_move() -> bool {
    writable() && SHARED_EDIT_PREVIEW.with(Cell::get) &&
        journal(|j| Ok(j.state.shared_moves.values().any(|move_| move_.ready()))).unwrap_or(false)
}

#[wasm_bindgen]
pub fn finish_shared_move() -> Result<(), JsValue> {
    if !has_ready_shared_move() || !cloud_connected() || !cloud_online() { return Ok(()); }
    flush()?;
    let (finished, paused) = journal(crate::browser_shared::finish_owner_move).map_err(error)?;
    if paused { show_paused_move()?; }
    else if finished { notify("changed", ""); }
    if finished {
        with_workspace(|workspace, window, cx| {
            let before = workspace.current.clone().filter(|id| !crate::web_shared_route(id));
            workspace.refresh_web_library(cx);
            if let Some(id) = before { workspace.open_web_owned_original(&id, window, cx); }
            if !paused { workspace.show_toast(crate::settings::tr("已移入共享文件夹", "Moved into shared folder"), cx); }
        })?;
    }
    Ok(())
}

fn show_paused_move() -> Result<(), JsValue> {
    notify("changed", "");
    with_workspace(|workspace, _, cx| workspace.show_toast_kind(crate::ui::ToastKind::Info,
        crate::settings::tr("移动已暂停，可在 iCloud 设置查看原因", "Move paused. Check iCloud settings for details."), cx))
}

#[derive(Clone, PartialEq, serde::Deserialize)]
pub(crate) struct OnlineCollaborator {
    pub name: String,
    pub alias: usize,
    #[serde(default)]
    selections: Vec<String>,
    #[serde(default)]
    devices: Vec<Option<SharedString>>,
}

impl OnlineCollaborator {
    pub(crate) fn display_name(&self) -> SharedString {
        if self.name.is_empty() { crate::localized_format!("协作者 {}", "Collaborator {}", self.alias).into() }
        else { self.name.clone().into() }
    }
}

pub(crate) fn online_color(alias: usize) -> Hsla {
    let color = ["green", "purple", "orange", "red"][alias.saturating_sub(1) % 4];
    crate::editor_theme::text_color(color).unwrap_or_else(crate::editor_theme::Theme::caret)
}

#[derive(Clone, PartialEq)]
pub(crate) struct RemoteSelection {
    pub selection: crate::editor::core::Selection,
    pub name: SharedString,
    pub alias: usize,
    pub device: Option<SharedString>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct SelectionAnchor { block: u64, cursor: String }

#[derive(serde::Deserialize)]
struct SelectionState { note: String, anchor: SelectionAnchor, head: SelectionAnchor }

fn decode_selection(doc: &loro::LoroDoc, note: &str, raw: &str) -> Option<crate::editor::core::Selection> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    if raw.len() > 5464 { return None; }
    let bytes = STANDARD.decode(raw).ok()?;
    if bytes.len() > 4096 { return None; }
    let SelectionState { note: source, anchor, head } = serde_json::from_slice(&bytes).ok()?;
    if source != note { return None; }
    let resolve = |part: SelectionAnchor| {
        let cursor = loro::cursor::Cursor::decode(&STANDARD.decode(part.cursor).ok()?).ok()?;
        crate::web_protocol::content::resolve(doc, crate::model::BlockId(part.block), &cursor)
    };
    Some(crate::editor::core::Selection { anchor: resolve(anchor)?, head: resolve(head)? })
}

fn encode_selection(doc: &loro::LoroDoc, note: &str, selection: crate::editor::core::Selection) -> Option<String> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let anchor = |pos: crate::editor::core::Pos| {
        let cursor = crate::web_protocol::content::anchor(doc, pos)?;
        Some(SelectionAnchor { block: pos.block.0, cursor: STANDARD.encode(cursor.encode()) })
    };
    Some(STANDARD.encode(serde_json::to_vec(&serde_json::json!({
        "note": note, "anchor": anchor(selection.anchor)?, "head": anchor(selection.head)?,
    })).ok()?))
}

fn presence_text<R>(route: &str, f: impl FnOnce(&str, &loro::LoroDoc) -> R) -> Option<R> {
    if crate::browser_shared::is_route(route) { return crate::browser_shared::with_text_state(route, f); }
    if !cloud_connected() { return None; }
    journal(|j| Ok(f(route, j.text_state(route)?))).ok()
}

pub(crate) fn refresh_remote_selections(editor: &mut crate::editor::view::Editor, route: Option<&str>, cx: &mut Context<crate::editor::view::Editor>) {
    let remote = route.and_then(|route| {
        let people = online_collaborators(route);
        if people.is_empty() || editor.preview || editor.composing() || editor.core.dirty { return None; }
        let shared = crate::browser_shared::is_route(route);
        presence_text(route, |note, doc| {
            let valid = |pos: crate::editor::core::Pos| editor.core.text_of(pos.block)
                .is_some_and(|text| text.text.is_char_boundary(pos.offset));
            people.iter().flat_map(|person| {
                person.selections.iter().enumerate().filter_map(|(index, raw)| {
                    let selection = decode_selection(doc, note, raw)?;
                    (valid(selection.anchor) && valid(selection.head)).then(|| RemoteSelection {
                        selection, name: if shared { person.display_name() } else { SharedString::default() }, alias: person.alias,
                        device: person.devices.get(index).cloned().flatten(),
                    })
                })
            }).take(100).collect()
        })
    }).unwrap_or_default();
    if editor.remote_selections != remote { editor.remote_selections = remote; cx.notify(); }
}

#[wasm_bindgen]
pub fn demo_shared_selection(route: &str) -> Option<String> {
    use crate::{editor::core::{Pos, Selection}, web_protocol::content};
    crate::browser_shared::with_text_state(route, |note, doc| {
        if note != "68d680cc-3902-4d1c-9976-6972e28f6292" { return None; }
        let rendered = content::render(doc).ok()?;
        let phrase = "中文🙂选区";
        let block = rendered.blocks.iter().find(|block| block.text.text.contains(phrase))?;
        let from = block.text.text.find(phrase)?;
        encode_selection(doc, note, Selection { anchor: Pos::new(block.id, from), head: Pos::new(block.id, from + phrase.len()) })
    }).flatten()
}

fn verify_presence_selection() -> anyhow::Result<()> {
    use anyhow::{Context as _, ensure};
    use crate::{editor::core::{Pos, Selection}, model::{Block, BlockId, Document, RichText}, web_protocol::content};
    let id = BlockId(0x1234_5678_9abc_def1);
    let mut body = Document { blocks: vec![Block::text("前文 中文🙂选区 后文")], ..Default::default() };
    body.blocks[0].id = id;
    let doc = content::open(&content::seed(&body)?)?;
    let from = "前文 ".len();
    let to = "前文 中文🙂选区".len();
    let select = |prefix| Selection { anchor: Pos::new(id, prefix + from), head: Pos::new(id, prefix + to) };
    let sample = encode_selection(&doc, "synthetic-document", select(0)).context("presence fixture anchor")?;
    ensure!(decode_selection(&doc, "synthetic-document", &sample) == Some(select(0)), "initial selection");
    ensure!(decode_selection(&doc, "different-document", &sample).is_none(), "foreign selection");
    ensure!(decode_selection(&doc, "synthetic-document", "not base64").is_none(), "invalid selection");
    body.blocks[0].text = RichText::plain("新🙂 前文 中文🙂选区 后文");
    content::edit(&doc, 29, &body)?;
    ensure!(decode_selection(&doc, "synthetic-document", &sample) == Some(select("新🙂 ".len())), "presence selection follows a remote insertion");
    Ok(())
}

thread_local! {
    static ONLINE_COLLABORATORS: RefCell<(String, Vec<OnlineCollaborator>)> = RefCell::default();
}

pub(crate) fn online_collaborators(route: &str) -> Vec<OnlineCollaborator> {
    ONLINE_COLLABORATORS.with(|slot| {
        let value = slot.borrow();
        if value.0 == route { value.1.clone() } else { Vec::new() }
    })
}

#[wasm_bindgen]
pub fn active_shared_presence() -> Result<Option<String>, JsValue> {
    with_workspace(|workspace, _, _| {
        if workspace.view != crate::app::View::Doc || workspace.preview.is_some() { return None; }
        crate::browser_shared::presence_scope(workspace.current.as_deref()?)
    })
}

#[wasm_bindgen]
pub fn active_personal_presence() -> Result<Option<String>, JsValue> {
    with_workspace(|workspace, _, _| {
        if !cloud_connected() || workspace.view != crate::app::View::Doc
            || workspace.preview.is_some() || workspace.history.is_some() { return None; }
        let note = workspace.current.as_deref()?;
        if crate::browser_shared::is_route(note) || !workspace.entries.iter().any(|entry| entry.id == note && !entry.meta.local()) {
            return None;
        }
        Some(serde_json::json!({ "route": note, "note": note }).to_string())
    })
}

#[wasm_bindgen]
pub fn shared_editing_presence(route: &str) -> Result<Option<String>, JsValue> {
    if !crate::browser_shared::is_route(route) { return Ok(None); }
    editing_presence(route)
}

#[wasm_bindgen]
pub fn editing_presence(route: &str) -> Result<Option<String>, JsValue> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    with_workspace(|workspace, window, cx| {
        if !writable() || workspace.view != crate::app::View::Doc || workspace.current.as_deref() != Some(route)
            || workspace.history.is_some() || workspace.preview.is_some() { return None; }
        let editor = workspace.editor.as_ref()?.read(cx);
        if editor.read_only || editor.preview || !editor.focus.is_focused(window) || !can_edit(route, &editor.core.doc) { return None; }
        presence_text(route, |note, doc| {
            if !workspace.unsaved && !editor.core.dirty && !editor.composing() && !editor.core.in_block_mode()
                && editor.core.cell_sel.is_none() {
                if let Some(state) = encode_selection(doc, note, editor.core.sel) { return state; }
            }
            STANDARD.encode(serde_json::json!({"note":note,"anchor":null,"head":null}).to_string())
        })
    })
}

#[wasm_bindgen]
pub fn set_shared_presence(route: &str, raw: &str) -> Result<(), JsValue> {
    let mut people: Vec<OnlineCollaborator> = serde_json::from_str(raw).map_err(error)?;
    people.truncate(100);
    with_workspace(|workspace, _, cx| {
        if !route.is_empty() && (workspace.view != crate::app::View::Doc || workspace.current.as_deref() != Some(route)
            || workspace.preview.is_some() || workspace.history.is_some()
            || if crate::browser_shared::is_route(route) { crate::browser_shared::meta(route).is_none() } else { !cloud_connected() }) { return; }
        let changed = ONLINE_COLLABORATORS.with(|slot| {
            let mut value = slot.borrow_mut();
            if value.0 == route && value.1 == people { return false; }
            *value = (route.into(), people);
            true
        });
        if let Some(editor) = workspace.editor.clone() {
            editor.update(cx, |editor, cx| refresh_remote_selections(editor, (!route.is_empty()).then_some(route), cx));
        }
        if changed { cx.notify(); }
    })
}

fn waiting_for_shared(workspace: &Workspace) -> bool {
    !workspace.search_open && workspace.confirm.is_none() && workspace.home.shared()
        && (workspace.view == crate::app::View::Home
            || workspace.view == crate::app::View::Settings
                && workspace.settings_page == crate::settings::Page::Cloud)
}

#[wasm_bindgen]
pub fn shared_reconnect_waiting() -> Result<bool, JsValue> {
    with_workspace(|workspace, _, _| waiting_for_shared(workspace))
}

#[wasm_bindgen]
pub fn remembers_last_document() -> bool { !crate::settings::prefs().start_folder }

#[wasm_bindgen]
pub fn resume_shared_route(route: &str) -> Result<bool, JsValue> {
    with_workspace(|workspace, window, cx| {
        waiting_for_shared(workspace) && crate::browser_shared::meta(route).is_some() && workspace.try_open(route, window, cx)
    })
}

#[wasm_bindgen]
pub fn merge_invited_shared_room(raw: &str) -> Result<(), JsValue> {
    merge_verified_shared_room(raw, true)
}

#[wasm_bindgen]
pub fn merge_linked_shared_room(raw: &str) -> Result<(), JsValue> {
    merge_verified_shared_room(raw, false)
}

fn merge_verified_shared_room(raw: &str, invitation: bool) -> Result<(), JsValue> {
    let editing = SHARED_EDIT_PREVIEW.with(Cell::get);
    if editing { flush()?; }
    let room = serde_json::from_str(raw).map_err(error)?;
    let acknowledged = journal(|j| crate::browser_shared::merge_verified_room(room, j, editing, invitation)).map_err(error)?;
    if acknowledged { notify("changed", ""); }
    with_workspace(|workspace, _, cx| workspace.refresh_web_library(cx))
}

pub(crate) fn copy_object_link(id: &str) {
    object_link_action(id, "copy-object-link");
}

pub(crate) fn open_object_tab(id: &str) {
    object_link_action(id, "open-object-tab");
}

fn object_link_action(id: &str, event: &str) {
    if !cloud_connected() { return; }
    match object_link_target(id) {
        Some(target) => notify(event, &target),
        None => notify("object-link-unavailable", ""),
    }
}

// The banner and the existing link commands use the same canonical scope,
// including owned copies of shared items shown in the personal directory.
fn object_link_target(id: &str) -> Option<String> {
    let owned_root = journal(|j| Ok(j.live_meta(id).ok().and_then(|meta| meta.share_root))).ok().flatten();
    let route = match owned_root {
        Some(ref root) => crate::browser_shared::owned_route(root, id)?,
        None => id.to_owned(),
    };
    let scope = crate::browser_shared::route_scope(&route);
    let object = crate::browser_shared::link_id(&route, &route)?;
    uuid::Uuid::parse_str(object).ok()?;
    Some(serde_json::json!({ "object": object, "scope": scope }).to_string())
}

/// None is the workspace without an open item. An empty value means the
/// current item has no cloud link, so the banner must not open something else.
#[wasm_bindgen]
pub fn active_app_target() -> Result<Option<String>, JsValue> {
    with_workspace(|w, _, _| app_object_id(w).map(|id| object_link_target(id).unwrap_or_default()))
}

fn app_object_id(w: &Workspace) -> Option<&str> {
    use crate::app::View;
    if crate::ui::web_compact() && w.web_directory_open { return None; }
    match w.view {
        View::Doc => w.current.as_deref(),
        View::Folder => w.folder_current.as_deref(),
        _ => None,
    }
}

#[wasm_bindgen]
pub fn open_object_link(object: &str, scope: Option<String>) -> Result<bool, JsValue> {
    if uuid::Uuid::parse_str(object).is_err() { return Ok(false); }
    let scope = scope.map(|raw| serde_json::from_str::<crate::browser_shared::Scope>(&raw)).transpose().map_err(error)?;
    with_workspace(|w, window, cx| {
        let route = scope.as_ref().map_or_else(|| object.to_owned(), |scope| scope.object_route(object));
        if !w.entries.iter().any(|entry| entry.id == route && !entry.meta.local()) { return false; }
        w.home.tab = if scope.is_some() { crate::home::HomeTab::Shared } else { crate::home::HomeTab::Recent };
        w.try_open(&route, window, cx)
    })
}

#[wasm_bindgen]
pub fn open_shared(raw: &str) -> Result<bool, JsValue> {
    let scope: crate::browser_shared::Scope = serde_json::from_str(raw).map_err(error)?;
    let Some(route) = scope.route() else { return Ok(false); };
    with_workspace(|workspace, window, cx| {
        if !workspace.try_open(&route, window, cx) { return false; }
        workspace.home.tab = crate::home::HomeTab::Shared;
        cx.notify();
        true
    })
}

#[wasm_bindgen]
pub fn demo_shares() -> Result<String, JsValue> { crate::browser_shared::demo().map_err(error) }

#[wasm_bindgen]
pub fn demo_owned_shares(editing: Option<bool>, conflict: Option<bool>) -> Result<String, JsValue> {
    let editing = editing.unwrap_or(false);
    if editing && conflict.unwrap_or(false) { crate::browser_shared::demo_conflict().map_err(error) }
    else { crate::browser_shared::demo_owned(editing).map_err(error) }
}

#[wasm_bindgen]
pub fn import_changes(raw: &str) -> Result<(), JsValue> {
    #[derive(serde::Deserialize)] struct Changes { edits: Vec<Edit>, uploaded: Vec<String>, cursor: Option<String> }
    let changes: Changes = serde_json::from_str(raw).map_err(error)?;
    flush()?;
    let before = journal(|j| Ok(serde_json::to_string(&j.state)?)).map_err(error)?;
    if let Err(e) = journal(|j| j.import(&changes.edits, &changes.uploaded, changes.cursor)) {
        let old = parse_library(&before)?;
        JOURNAL.with(|slot| *slot.borrow_mut() = Some(old));
        return Err(error(e));
    }
    if !changes.edits.is_empty() {
        prune_owned_rooms().map_err(error)?;
        with_workspace(|workspace, _, cx| workspace.refresh_web_library(cx))?;
    }
    Ok(())
}

#[wasm_bindgen]
pub fn current_xml() -> Result<String, JsValue> {
    with_workspace(|workspace, _, cx| workspace.editor.as_ref()
        .filter(|editor| editor.read(cx).web_shared_route.is_none())
        .map(|editor| crate::docxml::serialize(&editor.read(cx).core.doc)).unwrap_or_default())
}

#[wasm_bindgen(module = "/src/web/file_picker.js")]
extern "C" {
    #[wasm_bindgen(js_name = pickBrowserFiles)]
    fn pick_browser_files(accept: &str, directory: bool, input: &JsValue) -> js_sys::Promise;
}

#[wasm_bindgen]
pub fn pick_browser_import(accept: &str, directory: bool, input: &JsValue) -> js_sys::Promise {
    pick_browser_files(accept, directory, input)
}

#[wasm_bindgen]
pub fn browser_import_kind(name: &str) -> Option<String> {
    use fdl_core::browser_import::Kind;
    Kind::of(std::path::Path::new(name)).map(|kind| match kind {
        Kind::Markdown => "markdown".into(),
        Kind::DocxXml => "xml".into(),
    })
}

#[wasm_bindgen]
pub fn import_attachment_paths(selection: &str) -> Result<String, JsValue> {
    let selection = serde_json::from_str(selection).map_err(error)?;
    serde_json::to_string(&crate::web_transfer::attachment_paths(&selection)).map_err(error)
}

#[wasm_bindgen]
pub fn import_files(selection: &str, files: &str, parent: Option<String>, open: Option<bool>) -> Result<String, JsValue> {
    let selection: crate::web_transfer::Selection = serde_json::from_str(selection).map_err(error)?;
    let label = if selection.directory { crate::settings::tr("导入文件夹", "Import folder") } else { crate::settings::tr("导入", "Import") };
    let files = serde_json::from_str(files).map_err(error)?;
    flush()?;
    let imported = change(|journal| crate::web_transfer::import(journal, selection, parent.as_deref(), files)).map_err(error)?;
    if !imported.created.is_empty() {
        with_workspace(|workspace, window, cx| {
            workspace.refresh_web_library(cx);
            if open.unwrap_or(true) && let Some(id) = &imported.opened { workspace.try_open(id, window, cx); }
            let changes = workspace.entries.iter().filter(|entry| imported.created.contains(&entry.id)).map(|entry| {
                crate::store::FileDelta { id: entry.id.clone(), before: None, after: Some(crate::store::FileState::of(entry)) }
            }).collect();
            workspace.remember_file_changes(changes, label);
        })?;
    }
    serde_json::to_string(&imported).map_err(error)
}

#[wasm_bindgen(module = "/src/web/drop_entries.js")]
extern "C" {
    #[wasm_bindgen(js_name = captureDropEntries)]
    fn capture_drop_entries(transfer: &JsValue) -> js_sys::Array;
    #[wasm_bindgen(js_name = readDropEntries)]
    fn read_drop_entries(entries: &js_sys::Array, limits: &JsValue, skip: &js_sys::Function, active: &js_sys::Function) -> js_sys::Promise;
}

#[wasm_bindgen]
pub fn capture_browser_drop(transfer: &JsValue) -> js_sys::Array { capture_drop_entries(transfer) }

#[wasm_bindgen]
pub fn read_browser_drop(entries: &js_sys::Array, limits: &JsValue, skip: &js_sys::Function, active: &js_sys::Function) -> js_sys::Promise {
    read_drop_entries(entries, limits, skip, active)
}

#[wasm_bindgen]
pub fn document_drop_destination(x: f32, y: f32) -> Result<Option<String>, JsValue> {
    if !writable() { return Ok(None); }
    with_workspace(|workspace, window, cx| {
        let (parent, confirm) = workspace.web_drop_destination(point(px(x), px(y)), window, cx)?;
        journal(|j| j.import_destination(parent.as_deref())).ok()?;
        let title = parent.as_ref().and_then(|id| workspace.entries.iter().find(|entry| &entry.id == id))
            .map(|entry| crate::settings::display_title(&entry.title));
        Some(serde_json::json!({"parent":parent,"title":title,"confirm":confirm}).to_string())
    })
}

#[wasm_bindgen]
pub fn confirm_browser_drop(x: f32, y: f32, captured_parent: &str, count: usize, accept: js_sys::Function) -> Result<bool, JsValue> {
    if count == 0 || !writable() { return Ok(false); }
    with_workspace(|workspace, window, cx| {
        let Some((Some(parent), true)) = workspace.web_drop_destination(point(px(x), px(y)), window, cx) else { return false; };
        if parent != captured_parent || workspace.is_shared() || journal(|j| j.import_destination(Some(&parent))).is_err() { return false; }
        let target = crate::sidebar_drop::SidebarDropAt { parent: Some(parent), slot: None, before: None };
        workspace.ask_import(crate::app::DropImport::Browser { count, accept }, target, cx);
        true
    })
}

#[wasm_bindgen]
pub fn import_quiet_library(files: &str) -> Result<usize, JsValue> {
    let files = serde_json::from_str(files).map_err(error)?;
    flush()?;
    let count = change(|journal| journal.import_legacy(files)).map_err(error)?;
    if count != 0 { with_workspace(|window, _, cx| window.refresh_web_library(cx))?; }
    Ok(count)
}

#[wasm_bindgen]
pub fn open_imported(id: &str) -> Result<bool, JsValue> {
    if !can_manage(id) { return Ok(false); }
    with_workspace(|workspace, window, cx| workspace.try_open(id, window, cx))
}

pub(crate) fn pick_import(kind: &str, parent: Option<&str>) {
    notify("import", &serde_json::json!({"kind":kind,"parent":parent}).to_string());
}

pub(crate) fn download(name: &str, content: &str, mime: &str) { download_bytes(name, content.as_bytes(), mime); }
pub(crate) fn download_archive(name: &str, bytes: &[u8]) { download_bytes(name, bytes, "application/zip"); }

pub(crate) fn download_bytes(name: &str, bytes: &[u8], mime: &str) {
    if crate::web_download::download_file(name, bytes, mime).is_err() {
        wasm_bindgen_futures::spawn_local(async {
            set_browser_notice(crate::settings::tr("下载失败，请重试。", "The download failed. Try again.").into(), "error");
        });
    }
}

pub(crate) fn copy_board_image(bytes: &[u8]) {
    copy_board_png(bytes, crate::settings::tr("无法复制画板图片，请检查浏览器剪贴板权限。", "Could not copy the board image. Check your browser clipboard permissions."));
}

pub(crate) fn board_clipboard_feedback(result: Result<(), ClipboardReadError>) {
    let message = match result {
        Ok(()) => "",
        Err(ClipboardReadError::Denied(_)) => crate::settings::tr("请允许飞记读取剪贴板，再试一次。", "Allow Fei Notes to read the clipboard and try again."),
        Err(ClipboardReadError::Unavailable) => crate::settings::tr("当前页面无法读取剪贴板。", "Clipboard access is unavailable on this page."),
        Err(ClipboardReadError::UnsupportedContent) => crate::settings::tr("当前剪贴板内容无法粘贴到画板。", "This clipboard content cannot be pasted onto a board."),
    };
    notify("board-clipboard-feedback", message);
}

#[wasm_bindgen]
pub fn cancel_web_print() { crate::web_print::cancel(); }

#[wasm_bindgen]
pub fn set_write_access(writable: bool) -> Result<(), JsValue> {
    WRITE_ACCESS.with(|slot| slot.set(writable));
    with_workspace(|workspace, _, cx| workspace.refresh_web_library(cx))
}

pub(crate) fn action(name: &str) { notify(name, ""); }
pub(crate) fn confirm_switch_local() { notify("switch-local", if crate::settings::english() { "en" } else { "zh-CN" }); }

pub(crate) fn pick_board_pictures(cx: &Context<crate::board::BoardView>) {
    let token = uuid::Uuid::new_v4().to_string();
    BOARD_IMAGE_PICKER.with(|slot| *slot.borrow_mut() = Some((token.clone(), cx.weak_entity())));
    notify("board-pictures", &token);
}

#[wasm_bindgen]
pub fn insert_board_pictures(token: &str, files: &str) -> Result<(), JsValue> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    #[derive(serde::Deserialize)]
    struct Picture { name: String, ext: String, bytes: String }
    let target = BOARD_IMAGE_PICKER.with(|slot| {
        let mut pending = slot.borrow_mut();
        if pending.as_ref().is_some_and(|(expected, _)| expected == token) {
            pending.take().and_then(|(_, target)| target.upgrade())
        } else { None }
    });
    let Some(target) = target else { return Ok(()); };
    let files: Vec<Picture> = serde_json::from_str(files).map_err(error)?;
    if files.len() > 16 { return Err(error("一次最多插入 16 张图片")); }
    let pictures = files.into_iter().map(|p| Ok((STANDARD.decode(p.bytes)?, p.ext, Some(p.name))))
        .collect::<Result<Vec<_>, base64::DecodeError>>().map_err(error)?;
    with_workspace(|workspace, window, cx| {
        if writable() && workspace.view == crate::app::View::Doc &&
            workspace.editor.as_ref().and_then(|ed| ed.read(cx).board_view()).as_ref() == Some(&target) {
            target.update(cx, |board, cx| board.insert_web_pictures(pictures, window, cx));
        }
    })
}

pub(crate) fn store_picture(src: &str, bytes: &[u8], shared_route: Option<&str>) -> anyhow::Result<()> {
    if let Some(route) = shared_route {
        anyhow::ensure!(writable(), "此文档库为只读");
        crate::browser_shared::stage_asset(route, src, bytes)
    } else {
        change(|j| j.import_tree(vec![], [(src.to_owned(), bytes.to_vec())].into()))
    }
}

pub(crate) fn pick_attachments(generation: u64, selection: crate::editor::core::Selection, cx: &Context<crate::editor::view::Editor>) {
    let token = uuid::Uuid::new_v4().to_string();
    ATTACHMENT_PICKER.with(|pending| *pending.borrow_mut() = Some(AttachmentPicker {
        token: token.clone(), editor: cx.weak_entity(), generation, selection,
    }));
    notify("pick-attachments", &token);
}

#[wasm_bindgen]
pub fn insert_attachments(token: &str, files: &str) -> Result<bool, JsValue> {
    use crate::{editor::file::{attachment_block, insert_file_blocks}, web_protocol::MAX_ASSET_BYTES};
    use base64::{Engine, engine::general_purpose::STANDARD};
    #[derive(serde::Deserialize)]
    struct Attachment { name: String, bytes: String }
    let picker = ATTACHMENT_PICKER.with(|slot| {
        let mut pending = slot.borrow_mut();
        if pending.as_ref().is_some_and(|picker| picker.token == token) { pending.take() } else { None }
    });
    let Some(picker) = picker else { return Ok(false); };
    let files: Vec<Attachment> = serde_json::from_str(files).map_err(error)?;
    if files.is_empty() || files.len() > 16 { return Err(error("请选择 1–16 个附件")); }
    let mut total = 0;
    let mut blocks = Vec::with_capacity(files.len());
    let mut assets = std::collections::BTreeMap::new();
    for file in files {
        let bytes = STANDARD.decode(file.bytes).map_err(error)?;
        total += bytes.len();
        if total > MAX_ASSET_BYTES { return Err(error("一批附件合计最多 64 MB")); }
        let name: String = file.name.rsplit(['/', '\\']).next().unwrap_or_default()
            .chars().filter(|c| !c.is_control()).take(255).collect();
        let name = name.trim();
        let name = if matches!(name, "" | "." | "..") { "Attachment" } else { name };
        let path = format!("assets/files/{}/{}", uuid::Uuid::new_v4(), name.replace("..", "_").replace(':', "_"));
        blocks.push(attachment_block(name.to_owned(), path.clone(), bytes.len() as u64));
        assets.insert(path, bytes);
    }
    with_workspace(|workspace, window, cx| {
        let Some(editor) = picker.editor.upgrade() else { return Ok(false); };
        let Some(id) = workspace.current.clone() else { return Ok(false); };
        if !writable() || workspace.view != crate::app::View::Doc || workspace.editor.as_ref() != Some(&editor) || workspace.preview.is_some() {
            return Ok(false);
        }
        let active = editor.read(cx);
        if active.read_only || active.board_open() || active.composing()
            || active.core.generation != picker.generation || active.core.sel != picker.selection {
            return Ok(false);
        }
        let mut core = active.core.clone();
        if !insert_file_blocks(&mut core, blocks, None) { return Ok(false); }
        if !workspace.flush(cx) { return Err(error("请先保存当前文档")); }
        if crate::browser_shared::is_route(&id) {
            edit_shared_room(|state| crate::browser_shared::edit(&id, &core, &mut workspace.web_saved_group, state, assets, false)).map_err(error)?;
        } else {
            workspace.web_saved_group = change(|j| j.edit_with_assets(&id, &core, workspace.web_saved_group, assets)).map_err(error)?;
        }
        editor.update(cx, |editor, cx| {
            core.dirty = false;
            editor.receive_document_at(&core, core.sel, cx);
            crate::gpui_compat::focus(window, &editor.focus_handle(cx), cx);
            editor.changed(window, cx);
        });
        workspace.refresh_web_library(cx);
        Ok(true)
    })?
}

pub(crate) fn with_asset<T>(src: &str, shared_route: Option<&str>, read: impl FnOnce(&str) -> T) -> Option<T> {
    if let Some(route) = shared_route { crate::browser_shared::with_asset(route, src, read) }
    else { JOURNAL.with(|s| Some(read(s.borrow().as_ref()?.state.assets.get(src)?))) }
}

pub(crate) fn asset_base64(src: &str, shared_route: Option<&str>) -> Option<String> { with_asset(src, shared_route, str::to_owned) }

pub(crate) fn asset_size(src: &str, shared_route: Option<&str>) -> Option<u64> {
    with_asset(src, shared_route, |data| (data.len() / 4 * 3).saturating_sub(data.len() - data.trim_end_matches('=').len()) as u64)
}

pub(crate) fn download_attachment(src: &str, name: &str, shared_route: Option<&str>) -> bool {
    open_attachment(src, name, shared_route, true)
}

fn attachment_preview_type(name: &str) -> Option<&'static str> {
    let ext = std::path::Path::new(name).extension()?.to_str()?.to_ascii_lowercase();
    Some(match ext.as_str() {
        "pdf" => "application/pdf",
        "txt" | "md" | "markdown" | "log" | "csv" | "json" | "xml" | "html" | "css" | "js" | "rs" | "py" => "text/plain",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "m4a" => "audio/mp4",
        "ogg" | "oga" => "audio/ogg",
        "mp4" | "m4v" => "video/mp4",
        "webm" => "video/webm",
        _ => return None,
    })
}

pub(crate) fn preview_attachment(src: &str, name: &str, shared_route: Option<&str>) -> bool {
    open_attachment(src, name, shared_route, false)
}

pub(crate) fn can_fetch_cloud_attachment(src: &str) -> bool {
    src.starts_with("assets/") && cloud_connected() && cloud_read_only()
}

fn open_attachment(src: &str, name: &str, shared_route: Option<&str>, download: bool) -> bool {
    if finish_cloud_attachment(src, name, shared_route.map(str::to_owned), download) { return true; }
    if !can_fetch_cloud_attachment(src) { return false; }
    notify("request-cloud-attachment", &serde_json::json!({
        "path":src, "name":name, "route":shared_route, "download":download
    }).to_string());
    true
}

#[wasm_bindgen]
pub fn finish_cloud_attachment(src: &str, name: &str, shared_route: Option<String>, download: bool) -> bool {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let route = shared_route.as_deref();
    if download {
        return with_asset(src, route, |data| STANDARD.decode(data)).and_then(Result::ok)
            .is_some_and(|bytes| crate::web_download::download_attachment(name, &bytes).is_ok());
    }
    let Some(content) = asset_base64(src, route) else { return false };
    let mime = attachment_preview_type(name).unwrap_or("application/octet-stream");
    notify("preview-attachment", &serde_json::json!({"name":name,"content":content,"mime":mime,"shared":route.is_some()}).to_string());
    true
}

#[wasm_bindgen]
pub fn cancel_composition() -> Result<(), JsValue> {
    with_workspace(|workspace, _, cx| { if let Some(ed) = &workspace.editor { ed.update(cx, |ed, cx| { ed.cancel_background_composition(cx); }); } })
}

#[wasm_bindgen]
pub fn protocol_checks() -> Result<String, JsValue> {
    console_error_panic_hook::set_once();
    let mut rows = crate::web_protocol_checks::run().map_err(error)?;
    verify_presence_selection().map_err(error)?;
    rows.push("PASS: native Loro presence selection preserves a 64-bit block ID and follows a concurrent Chinese and emoji insertion".into());
    crate::browser_shared::verify().map_err(error)?;
    rows.push("PASS: reference visibility replays only inside the authorized shared catalogue, without editing document bodies".into());
    rows.push("PASS: existing writable shared folders create and replay a native child and never write to the personal outbox".into());
    rows.push("PASS: a shared document rename preserves its body and a read-only member cannot rename it".into());
    rows.push("PASS: same-room moves preserve original IDs and update both owner entrances; cross-room, read-only and root-boundary moves are rejected".into());
    rows.push("PASS: shared sibling order is one native-compatible catalogue edit, replayed for a reader and both owner entrances".into());
    crate::browser_shared::verify_move_into_owned_share().map_err(error)?;
    rows.push("PASS: moving a private subtree preserves IDs and attachment bytes, requires exact shared readback, and leaves the original on interruption or a conflicting private edit".into());
    rows.push("PASS: shared Trash restores subtrees at the original location and protects owner controls and permanent deletion".into());
    rows.push("PASS: shared conflicts keep the scoped local and received versions, discard the local overlay on downgrade, and never use another owner's prior content".into());
    rows.push("共享单篇、文件夹子树及所有者隔离".into());
    crate::web_organizer::verify().map_err(error)?;
    rows.push("Mac 私有目录与 Web 个人整理双向回放、离线合并、手动排序和账号隔离".into());
    crate::web_transfer::verify().map_err(error)?;
    rows.push("文档和嵌套文件夹导入、附件记录回放及格式保留".into());
    serde_json::to_string(&rows).map_err(error)
}

pub(crate) fn preferences_saved(preferences: &crate::settings::Preferences) {
    if let Ok(value) = serde_json::to_string(preferences) { notify("preferences", &value); }
}

#[wasm_bindgen]
pub fn interface_palettes(preferences: &str) -> String {
    let prefs = serde_json::from_str(preferences).unwrap_or_default();
    serde_json::json!([false, true].map(|dark| crate::web_accent::palette(&prefs, dark))).to_string()
}

#[wasm_bindgen]
pub fn demo_library(conflict_preview: Option<bool>, cloud_history_preview: Option<bool>) -> Result<String, JsValue> {
    if cloud_history_preview.unwrap_or(false) {
        let state = crate::web_protocol_checks::restore_compacted_library().map_err(error)?;
        return serde_json::to_string(&state).map_err(error);
    }
    if conflict_preview.unwrap_or(false) {
        let state = crate::web_protocol_checks::park_document_conflict().map_err(error)?;
        return serde_json::to_string(&state).map_err(error);
    }
    let mut journal = Journal::new(State::default()).map_err(error)?;
    let samples = [
        r#"<title>产品发布准备</title><h1>发布检查</h1><p>本周确认首页预览、跨端显示和文档保存。发布前用同一份文档核对 Mac 和浏览器。</p><p>检查顺序：找到文档，打开编辑，刷新确认保存。</p><figure view-type="Card"><source path="assets/demo/release-checklist.txt" name="验收清单.txt"/></figure>"#,
        r#"<title>桌面与 Web 对照</title><h1>编辑体验</h1><p>检查工具栏、选择文字和格式操作。</p><p>中文标点：功能、布局与手感。</p><table><colgroup><col width="100"/><col width="100"/></colgroup><tbody><tr><td><p>场景</p></td><td><p>验收方式</p></td></tr><tr><td><p>文档搜索</p></td><td><p>按标题或正文查找</p></td></tr></tbody></table>"#,
        "<title>下周协作清单</title><h1>讨论安排</h1><p>先在首页查看资料，再打开需要修改的文档。</p><p>记录待协调的问题和复查结果。</p>",
    ];
    let folder = journal.create_folder("项目资料", None).map_err(error)?;
    for (index, xml) in samples.into_iter().enumerate() {
        let parent = (index == 2).then_some(folder.as_str());
        journal.create_document(crate::docxml::parse(xml).map_err(error)?, parent).map_err(error)?;
    }
    journal.import_tree(vec![], [("assets/demo/release-checklist.txt".into(), "飞记 Web 合成附件\n核对文档、版本历史和附件下载。\n".as_bytes().to_vec())].into()).map_err(error)?;
    serde_json::to_string(&journal.state).map_err(error)
}
