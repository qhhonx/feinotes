// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// Copyright 2026 Fei Notes contributors. See LICENSES.md.

use std::{cell::RefCell, ffi::CString, path::{Path, PathBuf}, time::{Duration, Instant}};

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use gpui::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::{app::{View, Workspace}, cloud_sync::{self, object_link::{self, Kind, Link}, shared::{self, RoomAccount}},
    editor::core::Pos, settings::tr, shared_store::SharedStore, ui::ToastKind};

const MAX_PAYLOAD: usize = 3_000;
const MAX_VERSION: usize = 1_536;
const MAX_CARET: usize = 384;
const WAIT: Duration = Duration::from_secs(25);
const POLL: Duration = Duration::from_millis(250);

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
enum Revision { Clock(String), Digest(String) }

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub(crate) struct Anchor { pub pos: Pos, pub row: usize }

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum Position {
    Reading { anchor: Anchor },
    Editing { anchor: Anchor },
    Board { anchor: Anchor, center: [f64; 2], zoom: f64, reading: bool },
}

impl Position {
    fn valid(self) -> bool {
        match self {
            Self::Board { center, zoom, .. } => center.iter().all(|v| v.abs() <= 1e9) && (0.1..=30.).contains(&zoom),
            _ => true,
        }
    }

    fn kind(self) -> &'static std::ffi::CStr {
        match self {
            Self::Reading { .. } => c"reading",
            Self::Editing { .. } => c"editing",
            Self::Board { .. } => c"board",
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Activity {
    version: u8,
    document: String,
    library: [u8; 16],
    revision: Revision,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    position: Option<Position>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    caret: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    shared_room: Option<shared::Scope>,
}

impl Activity {
    fn decode(payload: &str) -> Option<Self> {
        if payload.len() > MAX_PAYLOAD { return None; }
        let activity: Self = serde_json::from_str(payload).ok()?;
        let link = Link::parse(&activity.document)?;
        if activity.version != 1 || activity.shared_room.as_ref().is_some_and(|scope|
            link.kind != Kind::Shared || scope.validate().is_err() || (!scope.folder && scope.note != link.object.to_string())
        ) { return None; }
        if activity.position.is_some_and(|position| !position.valid()) { return None; }
        if let Some(caret) = &activity.caret { decode_caret(caret)?; }
        match &activity.revision {
            Revision::Clock(clock) => { decode_clock(clock)?; }
            Revision::Digest(digest) if digest.len() != 43 || URL_SAFE_NO_PAD.decode(digest).ok()?.len() != 32 => return None,
            _ => {}
        }
        Some(activity)
    }
}

fn decode_clock(clock: &str) -> Option<loro::VersionVector> {
    if clock.len() > MAX_VERSION { return None; }
    loro::VersionVector::decode(&URL_SAFE_NO_PAD.decode(clock).ok()?).ok()
}

fn decode_caret(caret: &str) -> Option<loro::cursor::Cursor> {
    if caret.len() > MAX_CARET { return None; }
    loro::cursor::Cursor::decode(&URL_SAFE_NO_PAD.decode(caret).ok()?).ok()
}

fn document_digest(document: &crate::model::Document) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(crate::docxml::serialize(document).as_bytes()))
}

thread_local! {
    static INCOMING: RefCell<Option<Activity>> = const { RefCell::new(None) };
    static PUBLISHED: RefCell<Option<(Activity, CString)>> = const { RefCell::new(None) };
    static OUTGOING: RefCell<Outgoing> = RefCell::new(Outgoing::default());
    #[cfg(target_os = "ios")]
    static OUTGOING_STATUS: std::cell::Cell<Option<OutgoingStatus>> = const { std::cell::Cell::new(None) };
}

unsafe extern "C" {
    fn fei_handoff_publish(payload: *const std::ffi::c_char);
    fn fei_handoff_document_opened();
    fn fei_handoff_event(event: *const std::ffi::c_char, detail: *const std::ffi::c_char);
    #[cfg(target_os = "ios")]
    fn fei_handoff_status(status: *const std::ffi::c_char);
    #[cfg(target_os = "ios")]
    fn fei_ios_handoff_editor_ready(scope: *const std::ffi::c_char) -> bool;
    #[cfg(target_os = "ios")]
    fn fei_ios_handoff_keyboard_laid_out(scope: *const std::ffi::c_char) -> bool;
}

fn trace(event: &std::ffi::CStr, detail: &std::ffi::CStr) {
    unsafe { fei_handoff_event(event.as_ptr(), detail.as_ptr()); }
}

pub(crate) fn enqueue(payload: &str) {
    if let Some(activity) = Activity::decode(payload) {
        trace(c"received position", activity.position.map_or(c"none", Position::kind));
        INCOMING.with(|incoming| incoming.replace(Some(activity)));
    }
}

#[cfg(target_os = "ios")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fei_handoff_receive(payload: *const std::ffi::c_char) {
    if !payload.is_null() && let Ok(payload) = unsafe { std::ffi::CStr::from_ptr(payload) }.to_str() {
        enqueue(payload);
    }
}

fn publish(next: Option<Activity>) {
    PUBLISHED.with_borrow_mut(|published| {
        if published.as_ref().map(|(activity, _)| activity) != next.as_ref() {
            let previous = published.as_ref().and_then(|(activity, _)| activity.position).map(Position::kind);
            let position = next.as_ref().and_then(|activity| activity.position).map(Position::kind);
            if let Some(position) = position.filter(|position| Some(*position) != previous) {
                trace(c"publishing position", position);
            }
            *published = next.and_then(|activity| {
                let bytes = serde_json::to_vec(&activity).ok()?;
                if bytes.len() > MAX_PAYLOAD { return None; }
                Some((activity, CString::new(bytes).ok()?))
            });
        }
        let payload = published.as_ref().map_or(std::ptr::null(), |(_, payload)| payload.as_ptr());
        unsafe { fei_handoff_publish(payload); }
    });
}

#[derive(Default)]
struct Outgoing {
    key: Option<(EntityId, u64, u64, bool, bool)>,
    revision: Option<Revision>,
    snapshot: Option<loro::LoroDoc>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum OutgoingStatus {
    Workspace,
    View,
    Document,
    Account,
    Library,
    Sharing,
    Identifier,
    Revision,
    #[cfg(target_os = "ios")]
    Ready,
}

#[cfg(target_os = "ios")]
impl OutgoingStatus {
    fn report(self) {
        if OUTGOING_STATUS.replace(Some(self)) == Some(self) { return; }
        let status = match self {
            Self::Workspace => c"workspace unavailable",
            Self::View => c"document view inactive",
            Self::Document => c"no synchronizable document",
            Self::Account => c"iCloud account unverified",
            Self::Library => c"iCloud library identity unavailable",
            Self::Sharing => c"shared document unavailable",
            Self::Identifier => c"invalid document identifier",
            Self::Revision => c"document revision unavailable",
            Self::Ready => c"document ready to publish",
        };
        unsafe { fei_handoff_status(status.as_ptr()); }
    }
}

impl Outgoing {
    fn activity(&mut self, ws: &Workspace, cx: &App) -> Result<Activity, OutgoingStatus> {
        // The iOS workspace also uses the document-window constructor on
        // startup. Only the current document determines Handoff eligibility.
        if ws.view != View::Doc || ws.preview.is_some() || ws.library_switching || ws.draft.is_some() {
            return Err(OutgoingStatus::View);
        }
        let id = ws.current.as_deref().ok_or(OutgoingStatus::Document)?;
        let editor = ws.editor.as_ref().ok_or(OutgoingStatus::Document)?;
        let root = ws.store.root();
        let personal = cx.try_global::<SharedStore>().ok_or(OutgoingStatus::Library)?.root();
        if shared::room_account(personal, cx) != RoomAccount::Ready { return Err(OutgoingStatus::Account); }
        if !ws.entries.iter().any(|entry| entry.id == id && !entry.meta.local() && entry.meta.folder.is_none()) {
            return Err(OutgoingStatus::Document);
        }
        let (account, channel) = object_link::identity(personal, cx).ok_or(OutgoingStatus::Library)?;
        let library = object_link::personal_scope(&account, channel.as_deref());
        let (kind, scope, shared_room) = if ws.is_shared() {
            if shared::editing_paused(&ws.store, cx) || !ws.sharing_access(cx).is_some_and(|access| access != shared::Access::Revoked) {
                return Err(OutgoingStatus::Sharing);
            }
            let room = ws.current_room(cx).ok_or(OutgoingStatus::Sharing)?;
            let scope = object_link::room_scope(&account, &room).ok_or(OutgoingStatus::Sharing)?;
            (Kind::Shared, scope, Some(room.scope))
        } else {
            if shared::original::owner_room(&ws.entries, id).is_some() { return Err(OutgoingStatus::Sharing); }
            (Kind::Personal, library, None)
        };
        let link = Link { kind, scope, object: Uuid::parse_str(id).map_err(|_| OutgoingStatus::Identifier)? };
        let editor_state = editor.read(cx);
        let composing = editor_state.marked.is_some();
        let key = (editor.entity_id(), editor_state.core.generation, cloud_sync::account_revision(), ws.unsaved, composing);
        let keep_committed = composing && self.key.is_some_and(|prior| prior.0 == key.0 && prior.2 == key.2);
        if self.key != Some(key) && !keep_committed {
            self.key = Some(key);
            self.snapshot = (!ws.unsaved).then(|| cloud_sync::handoff_snapshot(root, id, cx)).flatten();
            self.revision = Some(self.snapshot.as_ref().map(|doc| URL_SAFE_NO_PAD.encode(doc.state_vv().encode()))
                .filter(|clock| clock.len() <= MAX_VERSION)
                .map_or_else(|| Revision::Digest(document_digest(editor_state.handoff_document())), Revision::Clock));
        }
        let position = editor_state.handoff_position(cx);
        let caret = match (position, self.snapshot.as_ref()) {
            (Position::Editing { anchor }, Some(doc)) => cloud_sync::handoff_caret(doc, anchor.pos)
                .map(|cursor| URL_SAFE_NO_PAD.encode(cursor.encode())).filter(|cursor| cursor.len() <= MAX_CARET),
            _ => None,
        };
        let revision = self.revision.clone().ok_or(OutgoingStatus::Revision)?;
        Ok(Activity { version: 1, document: link.url(), library, revision, position: Some(position), caret, shared_room })
    }
}

fn front_workspace(cx: &App) -> Option<WindowHandle<Workspace>> {
    let active = cx.active_window().and_then(|window| window.downcast::<Workspace>());
    #[cfg(target_os = "ios")]
    let active = active.or_else(|| cx.windows().into_iter().find_map(|window| window.downcast::<Workspace>()));
    active
}

pub(crate) fn refresh(cx: &App) {
    let activity = front_workspace(cx).and_then(|window| window.read(cx).ok())
        .ok_or(OutgoingStatus::Workspace)
        .and_then(|ws| OUTGOING.with_borrow_mut(|outgoing| outgoing.activity(ws, cx)));
    #[cfg(target_os = "ios")]
    activity.as_ref().map_or_else(|status| *status, |_| OutgoingStatus::Ready).report();
    publish(activity.ok());
}

pub(crate) fn start(cx: &mut App) {
    cx.spawn(async |cx| {
        loop {
            cx.update(|cx| {
                deliver(front_workspace(cx), cx);
                refresh(cx);
            });
            cx.background_executor().timer(POLL).await;
        }
    }).detach();
}

fn deliver(active: Option<WindowHandle<Workspace>>, cx: &mut App) {
    #[cfg(target_os = "ios")]
    if crate::ipad_session::resuming() { return; }
    let Some(activity) = INCOMING.with_borrow(|incoming| incoming.clone()) else { return; };
    let Some(link) = Link::parse(&activity.document) else { return; };
    let id = link.object.to_string();
    let target = cx.windows().into_iter().filter_map(|window| window.downcast::<Workspace>())
        .find(|window| window.read(cx).is_ok_and(|ws| ws.current.as_deref() == Some(&id) && ws.view == View::Doc
            && match link.kind {
                Kind::Personal => !ws.is_shared(),
                Kind::Shared => cx.try_global::<SharedStore>().and_then(|store| object_link::identity(store.root(), cx))
                    .and_then(|(account, _)| object_link::room_scope(&account, &ws.current_room(cx)?)) == Some(link.scope),
            }))
        .or_else(|| (link.kind == Kind::Personal).then(||
            active.filter(|window| window.read(cx).is_ok_and(|ws| !ws.is_shared()))
                .or_else(|| cx.windows().into_iter().filter_map(|window| window.downcast::<Workspace>())
                    .find(|window| window.read(cx).is_ok_and(|ws| !ws.is_shared() && !ws.quick_note)))).flatten())
        .or(active)
        .or_else(|| cx.windows().into_iter().find_map(|window| window.downcast::<Workspace>()));
    let Some(target) = target else {
        #[cfg(target_os = "macos")]
        if cx.windows().is_empty() { crate::open_main_window(false, None, cx); }
        return;
    };
    let _ = target.update(cx, |ws, window, cx| {
        if ws.library_switching || ws.sharing_request_busy() || ws.confirm.is_some() || ws.store.file_task_busy()
            || ws.editor.as_ref().is_some_and(|editor| editor.read(cx).marked.is_some()) { return; }
        INCOMING.with(|incoming| incoming.take());
        #[cfg(target_os = "macos")]
        window.activate_window();
        ws.continue_handoff(activity, window, cx);
    });
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Progress { Fetching, Syncing, NotYetAvailable, TimedOut }

#[derive(Default)]
pub(crate) struct Handoff {
    active: Option<(Uuid, Route)>,
    progress: Option<Progress>,
    retry: Option<Activity>,
    local_edit: bool,
}

#[derive(Clone, PartialEq, Eq)]
struct Route(PathBuf, View, Option<String>, Option<String>);

impl Route {
    fn of(ws: &Workspace) -> Self { Self(ws.store.root().into(), ws.view, ws.current.clone(), ws.folder_current.clone()) }
}

impl Handoff {
    pub(crate) fn notice(&self) -> Option<(&'static str, Option<&'static str>)> {
        Some(match self.progress? {
            Progress::Fetching => (tr("正在从 iCloud 获取接力文档…", "Getting the Handoff document from iCloud…"), None),
            Progress::Syncing => (tr("正在等待接力设备的改动同步…", "Waiting for changes from the other device…"), None),
            Progress::NotYetAvailable => (tr("暂时找不到这篇接力文档。", "The Handoff document is not available yet."), Some(tr("重试", "Retry"))),
            Progress::TimedOut => (tr("接力同步尚未完成。", "Handoff sync is still pending."), Some(tr("重试", "Retry"))),
        })
    }

    pub(crate) fn edited(&mut self) {
        if self.progress == Some(Progress::Syncing) { self.local_edit = true; }
    }

    fn still_here(&self, request: Uuid, ws: &Workspace) -> bool {
        self.active.as_ref().is_some_and(|(active, route)| *active == request && *route == Route::of(ws))
    }
}

impl Workspace {
    #[cfg(all(target_os = "ios", target_abi = "sim", feature = "mobile-qa"))]
    pub(crate) fn resume_shared_handoff_fixture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_shared() { return; }
        let Some(id) = self.current.clone() else { return; };
        let Some(editor) = self.editor.clone() else { return; };
        let mut doc = editor.read(cx).core.doc.clone();
        if doc.title.text != "FEI_SHARED_WRITABLE" { return; }
        let Some(index) = doc.blocks.iter().position(|block| block.text.text == "共享正文") else { return; };
        let pos = Pos::new(doc.blocks[index].id, "共".len());
        let paragraphs = 16;
        doc.blocks.splice(index..index, (1..=paragraphs).map(|number| crate::model::Block::text(&format!("Handoff test paragraph {number}"))));
        editor.update(cx, |editor, cx| editor.receive_document(&crate::editor::core::Core::new(doc), cx));
        let Ok(mut activity) = Outgoing::default().activity(self, cx) else { return; };
        activity.position = Some(Position::Editing { anchor: Anchor { pos, row: index + paragraphs + 1 } });
        activity.caret = None;
        // The offline fixture is already open. Start at the verified shared-room continuation.
        activity.revision = Revision::Digest(document_digest(editor.read(cx).handoff_document()));
        self.await_shared_handoff(id, activity, window, cx);
    }

    pub(crate) fn cancel_handoff_if_left(&mut self) {
        if self.handoff.active.as_ref().is_some_and(|(_, route)| *route != Route::of(self)) {
            self.handoff = Handoff::default();
        }
    }

    pub(crate) fn retry_handoff(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cancel_handoff_if_left();
        if let Some(activity) = self.handoff.retry.take() { self.continue_handoff(activity, window, cx); }
    }

    fn handoff_progress(&mut self, request: Uuid, progress: Progress, cx: &mut Context<Self>) {
        self.handoff.active = Some((request, Route::of(self)));
        if self.handoff.progress != Some(progress) {
            trace(c"progress", match progress {
                Progress::Fetching => c"fetching",
                Progress::Syncing => c"waiting for revision",
                Progress::NotYetAvailable => c"document unavailable",
                Progress::TimedOut => c"sync timed out",
            });
            self.handoff.progress = Some(progress);
            cx.notify();
        }
    }

    fn continue_handoff(&mut self, activity: Activity, window: &mut Window, cx: &mut Context<Self>) {
        if self.handoff.progress.take().is_some() { cx.notify(); }
        self.handoff = Handoff::default();
        let Some(link) = Link::parse(&activity.document) else { return; };
        let Some(store) = cx.try_global::<SharedStore>() else { return; };
        let personal = store.root().to_path_buf();
        let retry = activity.clone();
        if !self.save_before(cx, move |ws, window, cx| ws.continue_handoff(retry, window, cx)) { return; }
        let id = link.object.to_string();
        let request = Uuid::new_v4();
        let account_revision = cloud_sync::account_revision();
        let mut revision = RequiredRevision::new(&activity.revision);
        let wake = |root: &Path, cx: &App| cloud_sync::recheck_account(root, cx);
        wake(&personal, cx);
        self.handoff_progress(request, Progress::Fetching, cx);
        cx.spawn_in(window, async move |this, cx| {
            let started = Instant::now();
            let mut opened = false;
            let mut wake_after = Duration::from_secs(3);
            let mut resolve_room = None;
            loop {
                let ready = this.update_in(cx, |ws, window, cx| {
                    if !ws.handoff.still_here(request, ws) {
                        ws.cancel_handoff_if_left();
                        cx.notify();
                        return true;
                    }
                    if cloud_sync::account_revision() != account_revision
                        || cx.try_global::<SharedStore>().is_none_or(|store| store.root() != personal) {
                        ws.handoff_unavailable(tr("iCloud 账户已变更。", "The iCloud account changed."), cx);
                        return true;
                    }
                    match shared::room_account(&personal, cx) {
                        RoomAccount::Verifying => {}
                        RoomAccount::Ready => {
                            let identity = object_link::identity(&personal, cx).filter(|(account, channel)|
                                activity.library == object_link::personal_scope(account, channel.as_deref()));
                            let Some((account, _)) = identity.filter(|_| link.kind == Kind::Shared || activity.library == link.scope) else {
                                ws.handoff_unavailable(tr("这篇接力文档属于另一个 iCloud 文档库。", "This Handoff document belongs to another iCloud library."), cx);
                                return true;
                            };
                            if link.kind == Kind::Shared {
                                resolve_room = Some(account);
                                return true;
                            }
                            if !opened && ws.confirm.is_none() && !ws.sharing_request_busy() {
                                if ws.is_shared() && ws.handoff_personal_exists(&id, cx) {
                                    let handle = WindowHandle::<Workspace>::new(window.window_handle().window_id());
                                    ws.navigate_personal(View::Doc, Some(id.clone()), window, cx);
                                    let activity = activity.clone();
                                    let id = id.clone();
                                    cx.defer(move |cx| {
                                        let _ = handle.update(cx, |ws, window, cx| {
                                            if !ws.is_shared() && ws.view == View::Doc && ws.current.as_deref() == Some(id.as_str()) {
                                                ws.continue_handoff(activity, window, cx);
                                            }
                                        });
                                    });
                                    return true;
                                }
                                opened = ws.open_handoff_personal(&id, window, cx);
                                if !opened && ws.confirm.is_some() {
                                    ws.handoff = Handoff::default();
                                    cx.notify();
                                    return true;
                                }
                            }
                            if opened {
                                if revision.arrived(ws, &id, cx) { ws.finish_handoff(&id, &activity, window, cx); return true; }
                                ws.handoff_progress(request, Progress::Syncing, cx);
                            }
                        }
                        _ => {
                            ws.handoff_unavailable(tr("无法接力。请在飞记中检查 iCloud 同步。", "Handoff is unavailable. Check iCloud sync in Fei Notes."), cx);
                            return true;
                        }
                    }
                    if started.elapsed() >= WAIT {
                        ws.handoff.retry = Some(activity.clone());
                        ws.handoff_progress(request, if opened { Progress::TimedOut } else { Progress::NotYetAvailable }, cx);
                        return true;
                    }
                    if started.elapsed() >= wake_after { wake(&personal, cx); wake_after += Duration::from_secs(3); }
                    false
                });
                if !matches!(ready, Ok(false)) { break; }
                cx.background_executor().timer(POLL).await;
            }
            if let Some(account) = resolve_room {
                let source = personal.clone();
                let room = activity.shared_room.clone();
                let resolved = cx.background_executor().spawn(async move {
                    if let Some(scope) = room {
                        let room = shared::Room { scope, title: String::new() };
                        if object_link::room_scope(&account, &room) != Some(link.scope) { return Ok(None); }
                        shared::find_handoff_room(&source, &account, &room.scope)
                    } else {
                        object_link::find_room(&source, &account, link)
                    }
                }).await;
                let _ = this.update_in(cx, |ws, window, cx| {
                    if !ws.handoff.still_here(request, ws) || cloud_sync::account_revision() != account_revision { return; }
                    match resolved {
                        Ok(Some((room, access))) => {
                            ws.handoff = Handoff::default();
                            ws.open_verified_handoff(room, id, access, move |ws, id, window, cx|
                                ws.await_shared_handoff(id.to_owned(), activity, window, cx), window, cx);
                        }
                        Ok(None) => ws.handoff_unavailable(tr("这篇共享文档已不可访问。", "This shared document is no longer accessible."), cx),
                        Err(_) => {
                            ws.handoff.retry = Some(activity);
                            ws.handoff_progress(request, Progress::TimedOut, cx);
                        }
                    }
                });
            }
        }).detach();
    }

    fn handoff_personal_exists(&self, id: &str, cx: &App) -> bool {
        let mut personal_entries = None;
        if self.is_shared() {
            let Some(mut store) = cx.try_global::<SharedStore>().cloned() else { return false; };
            personal_entries = Some(store.list());
        }
        let entries = personal_entries.as_deref().unwrap_or(&self.entries);
        entries.iter().any(|entry| entry.id == id && !entry.meta.local() && entry.meta.folder.is_none())
            && shared::original::owner_room(entries, id).is_none()
    }

    fn open_handoff_personal(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.is_shared() || !self.handoff_personal_exists(id, cx) { return false; }
        if self.view != View::Doc || self.current.as_deref() != Some(id) || self.preview.is_some() { self.open(id, window, cx); }
        let opened = self.view == View::Doc && self.current.as_deref() == Some(id) && self.editor.is_some();
        if opened { unsafe { fei_handoff_document_opened(); } }
        opened
    }

    fn handoff_unavailable(&mut self, message: &str, cx: &mut Context<Self>) {
        self.handoff = Handoff::default();
        self.show_toast_kind(ToastKind::Info, message, cx);
    }

    fn finish_handoff(&mut self, id: &str, activity: &Activity, window: &mut Window, cx: &mut Context<Self>) {
        let local_edit = self.handoff.local_edit;
        self.handoff = Handoff::default();
        if let Some(mut position) = activity.position
            && !local_edit && !self.unsaved && let Some(editor) = self.editor.clone()
            && editor.read(cx).marked.is_none()
        {
            if let Position::Editing { anchor } = &mut position
                && let Some(cursor) = activity.caret.as_deref().and_then(decode_caret)
                && let Some(pos) = cloud_sync::resolve_handoff_caret(self.store.root(), id, anchor.pos, &cursor, cx)
            { anchor.pos = pos; }
            let reading = matches!(position, Position::Reading { .. } | Position::Board { reading: true, .. });
            self.apply_handoff_mode(reading, window, cx);
            let restored = editor.update(cx, |editor, cx| editor.restore_handoff_position(position, window, cx));
            trace(c"position restored", restored);
            #[cfg(target_os = "ios")]
            if restored == c"editing" {
                self.resume_handoff_input(&editor, window, cx);
            }
        } else if let Some(position) = activity.position {
            trace(c"position skipped", position.kind());
        }
        cx.notify();
    }

    #[cfg(target_os = "ios")]
    fn resume_handoff_input(&self, editor: &Entity<crate::editor::view::Editor>, window: &mut Window, cx: &mut Context<Self>) {
        let Ok(scope) = CString::new(crate::ipad::editor_scope(self)) else { return; };
        let id = self.current.clone();
        let editor_id = editor.entity_id();
        let selection = editor.read(cx).core.sel;
        // The Rust editor can finish opening before UIKit attaches its input view.
        cx.spawn_in(window, async move |this, cx| {
            let mut deadline = Instant::now() + Duration::from_secs(3);
            let mut requested_keyboard = false;
            while Instant::now() < deadline {
                cx.background_executor().timer(Duration::from_millis(50)).await;
                let done = this.update_in(cx, |ws, window, cx| {
                    if ws.view != View::Doc || ws.current != id || ws.unsaved { return true; }
                    let Some(editor) = ws.editor.as_ref().filter(|editor| editor.entity_id() == editor_id) else { return true; };
                    let state = editor.read(cx);
                    if state.read_only || state.board_open() || state.core.sel != selection || state.marked.is_some() { return true; }
                    if !requested_keyboard {
                        if !unsafe { fei_ios_handoff_editor_ready(scope.as_ptr()) } { return false; }
                        crate::gpui_compat::focus(window, &state.focus_handle(cx), cx);
                        gpui_mobile::show_keyboard();
                        requested_keyboard = true;
                        deadline = Instant::now() + Duration::from_secs(3);
                        trace(c"input activated", c"editing");
                        return false;
                    }
                    if !unsafe { fei_ios_handoff_keyboard_laid_out(scope.as_ptr()) } { return false; }
                    // The initial reveal was measured before the keyboard reduced the viewport.
                    editor.clone().update(cx, |editor, cx| {
                        editor.autoscroll = true;
                        cx.notify();
                    });
                    trace(c"caret revealed", c"keyboard layout");
                    true
                }).unwrap_or(true);
                if done { break; }
            }
        }).detach();
    }

    fn await_shared_handoff(&mut self, id: String, activity: Activity, window: &mut Window, cx: &mut Context<Self>) {
        let request = Uuid::new_v4();
        let account = cloud_sync::account_revision();
        let mut revision = RequiredRevision::new(&activity.revision);
        if revision.arrived(self, &id, cx) {
            self.finish_handoff(&id, &activity, window, cx);
            return;
        }
        cloud_sync::recheck_account(self.store.root(), cx);
        self.handoff_progress(request, Progress::Syncing, cx);
        cx.spawn_in(window, async move |this, cx| {
            let started = Instant::now();
            loop {
                cx.background_executor().timer(POLL).await;
                let done = this.update_in(cx, |ws, window, cx| {
                    if !ws.handoff.still_here(request, ws) { return true; }
                    if cloud_sync::account_revision() != account
                        || !ws.sharing_access(cx).is_some_and(|access| access != shared::Access::Revoked) {
                        ws.handoff_unavailable(tr("这篇共享文档已不可访问。", "This shared document is no longer accessible."), cx);
                        return true;
                    }
                    if revision.arrived(ws, &id, cx) {
                        ws.finish_handoff(&id, &activity, window, cx);
                        return true;
                    }
                    if started.elapsed() >= WAIT {
                        ws.handoff.retry = Some(activity.clone());
                        ws.handoff_progress(request, Progress::TimedOut, cx);
                        return true;
                    }
                    false
                });
                if !matches!(done, Ok(false)) { return; }
            }
        }).detach();
    }
}

enum RequiredRevision {
    Clock(loro::VersionVector),
    Digest { value: String, checked: Option<(EntityId, u64)> },
}

impl RequiredRevision {
    fn new(revision: &Revision) -> Self {
        match revision {
            Revision::Clock(clock) => Self::Clock(decode_clock(clock).expect("validated Handoff version")),
            Revision::Digest(value) => Self::Digest { value: value.clone(), checked: None },
        }
    }

    fn arrived(&mut self, ws: &Workspace, id: &str, cx: &App) -> bool {
        match self {
            Self::Clock(required) => cloud_sync::handoff_version(ws.store.root(), id, cx)
                .is_some_and(|current| current.includes_vv(required)),
            Self::Digest { value, checked } => {
                let Some(editor) = ws.editor.as_ref() else { return false; };
                let state = editor.read(cx);
                let key = (editor.entity_id(), state.core.generation);
                if *checked == Some(key) { return false; }
                *checked = Some(key);
                document_digest(&state.core.doc) == *value
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Activity, Anchor, MAX_PAYLOAD, Position, Revision, document_digest, object_link};
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
    use crate::{editor::core::TITLE, model::{Document, RichText}};
    use crate::cloud_sync::object_link::{Kind, Link};
    use crate::editor::core::Pos;
    use uuid::Uuid;

    fn activity(revision: Revision, position: Position) -> Activity {
        let library = object_link::personal_scope("fixture-account", Some("fixture-library"));
        let document = Link { kind: Kind::Personal, scope: library, object: Uuid::new_v4() }.url();
        Activity { version: 1, document, library, revision, position: Some(position), caret: None, shared_room: None }
    }

    #[test]
    fn round_trips_a_scoped_activity_and_rejects_invalid_payloads() {
        let anchor = Anchor { pos: Pos::new(TITLE, 0), row: 0 };
        let saved = loro::LoroDoc::new();
        saved.get_text("test").insert(0, "已保存").unwrap();
        let mut activity = activity(Revision::Clock(URL_SAFE_NO_PAD.encode(saved.state_vv().encode())),
            Position::Board { anchor, center: [100., -50.], zoom: 1.5, reading: true });
        let encode = |activity: &Activity| serde_json::to_string(activity).unwrap();
        assert_eq!(Activity::decode(&encode(&activity)), Some(activity.clone()));
        activity.position = Some(Position::Board { anchor, center: [0.; 2], zoom: 0., reading: false });
        assert_eq!(Activity::decode(&encode(&activity)), None);
        activity.position = Some(Position::Editing { anchor });
        activity.revision = Revision::Clock("not-an-encoded-clock".into());
        assert_eq!(Activity::decode(&encode(&activity)), None);
        assert_eq!(Activity::decode(&"a".repeat(MAX_PAYLOAD + 1)), None);
    }

    #[test]
    fn an_unsaved_revision_can_be_recognized_after_projection() {
        let mut document = Document::default();
        let before = document_digest(&document);
        document.title = RichText::plain("Synthetic handoff edit");
        let after = document_digest(&document);
        assert_ne!(before, after);
        let projected = crate::docxml::parse(&crate::docxml::serialize(&document)).unwrap();
        assert_eq!(document_digest(&projected), after);
        let packet = activity(Revision::Digest(after), Position::Reading { anchor: Anchor { pos: Pos::new(TITLE, 0), row: 0 } });
        let payload = serde_json::to_string(&packet).unwrap();
        assert!(!payload.contains("Synthetic"));
        assert_eq!(Activity::decode(&payload), Some(packet));
    }

    #[test]
    fn a_shared_room_hint_must_belong_to_the_requested_object() {
        let position = Position::Reading { anchor: Anchor { pos: Pos::new(TITLE, 0), row: 0 } };
        let mut packet = activity(Revision::Digest(document_digest(&Document::default())), position);
        let root = Uuid::new_v4();
        let room = crate::cloud_sync::shared::Room {
            scope: crate::cloud_sync::shared::Scope { note: root.to_string(), owner: Some("_fixture".into()), folder: false },
            title: String::new(),
        };
        let scope = object_link::room_scope("fixture-account", &room).unwrap();
        packet.shared_room = Some(room.scope);
        assert!(Activity::decode(&serde_json::to_string(&packet).unwrap()).is_none());
        packet.document = Link { kind: Kind::Shared, scope, object: root }.url();
        assert_eq!(Activity::decode(&serde_json::to_string(&packet).unwrap()), Some(packet.clone()));
        packet.document = Link { kind: Kind::Shared, scope, object: Uuid::new_v4() }.url();
        assert!(Activity::decode(&serde_json::to_string(&packet).unwrap()).is_none());
    }
}
