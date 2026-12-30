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
#[serde(rename_all = "snake_case")]
pub(crate) enum EditTool { Shortcuts, Format, Block, BlockFromCaret, PickBlocks, Table, Image, File, Code, Equation, Reminder, Countdown, Button, Link }

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum EditPage {
    Blocks, TextColors, TextHighlights, Writing, Styles, Paragraph, CellStyle, Structure, CellColors, Types, Alignment, Colors, Fill, Ink, Stroke, Language, Crop,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
pub(crate) struct EditContext {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub return_input: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub callout_emoji_picker: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<Pos>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocks: Option<crate::editor::core::BlockSel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cells: Option<crate::editor::table_ops::CellSel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool: Option<EditTool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<EditPage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub object: Option<Pos>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum Position {
    Reading { anchor: Anchor },
    Editing { anchor: Anchor, #[serde(default, skip_serializing_if = "Option::is_none")] context: Option<EditContext> },
    Board { anchor: Anchor, center: [f64; 2], zoom: f64, reading: bool, #[serde(default, skip_serializing_if = "Vec::is_empty")] selected: Vec<String> },
}

impl Position {
    fn valid(&self) -> bool {
        match self {
            Self::Board { center, zoom, selected, .. } => center.iter().all(|v| v.abs() <= 1e9) && (0.1..=30.).contains(zoom)
                && selected.len() <= 32 && selected.iter().map(String::len).sum::<usize>() <= 512,
            _ => true,
        }
    }

    fn reading(&self) -> bool {
        matches!(self, Self::Reading { .. } | Self::Board { reading: true, .. })
    }

    fn kind(&self) -> &'static std::ffi::CStr {
        match self {
            Self::Reading { .. } => c"reading",
            Self::Editing { .. } => c"editing",
            Self::Board { .. } => c"board",
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum AuthorView { FromEditing, FromReading }

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub(crate) enum CommentView {
    List { #[serde(skip_serializing_if = "Option::is_none")] thread: Option<Uuid>, resolved: bool },
    Thread { thread: Uuid, #[serde(skip_serializing_if = "Option::is_none")] anchor: Option<u32> },
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub(crate) struct EmbeddedTableView {
    pub block: crate::model::BlockId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Uuid>,
    pub table: u64,
    pub view: u64,
    pub record: Option<u64>,
    pub scroll: [f32; 2],
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum DocumentNavigation {
    Outline { #[serde(default)] pinned: bool },
    Index { attachments: bool, query: String },
    Find { query: String, replace: bool, current: Option<usize> },
}

impl DocumentNavigation {
    fn capture(editor: &crate::editor::view::Editor, cx: &App) -> Option<Self> {
        if let Some(find) = &editor.find {
            return Some(Self::Find { query: editor.find_field.read(cx).text.chars().take(96).collect(), replace: find.replace, current: find.current });
        }
        #[cfg(target_os = "ios")]
        {
            unsafe extern "C" { fn fei_ios_document_navigation(bytes: *mut u8, capacity: usize) -> usize; }
            let mut bytes = [0;640];
            let len = unsafe { fei_ios_document_navigation(bytes.as_mut_ptr(),bytes.len()) };
            serde_json::from_slice(bytes.get(..len)?).ok().or_else(|| editor.catalogue_visible().then_some(Self::Outline { pinned: editor.cat_pinned }))
        }
        #[cfg(target_os = "macos")]
        { editor.catalogue_visible().then_some(Self::Outline { pinned: editor.cat_pinned }) }
    }

    fn restore(&self, editor: &mut crate::editor::view::Editor, window: &mut Window, cx: &mut Context<crate::editor::view::Editor>) {
        match self {
            Self::Find { query, replace, current } => editor.resume_navigation_find(query,*replace,*current,window,cx),
            Self::Outline { pinned } => { editor.restore_catalogue(*pinned); cx.notify(); }
            #[cfg(target_os = "macos")]
            Self::Index {..} => {}
            #[cfg(target_os = "ios")]
            Self::Index { attachments,query } => editor.present_object_index(*attachments,query,cx),
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
struct DisplayedPosition {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    embedded_table: Option<EmbeddedTableView>,
    // Keep the location fields in their existing position object. Older
    // clients ignore extra fields here, but reject them on the activity.
    #[serde(flatten)]
    location: Position,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    authors: Option<AuthorView>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    theme: Option<crate::model::DocumentTheme>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    comments: Option<CommentView>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    comment_markers_hidden: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    navigation: Option<DocumentNavigation>,
}

impl From<Position> for DisplayedPosition {
    fn from(location: Position) -> Self { Self { location, authors: None, theme: None, comments: None, comment_markers_hidden: None, embedded_table: None, navigation: None } }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Activity {
    version: u8,
    document: String,
    library: [u8; 16],
    revision: Revision,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    position: Option<DisplayedPosition>,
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
        if activity.position.as_ref().is_some_and(|position| !position.location.valid()
            || (position.authors.is_some() && (link.kind != Kind::Shared || !position.location.reading())))
        { return None; }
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
}

fn trace(event: &std::ffi::CStr, detail: &std::ffi::CStr) {
    unsafe { fei_handoff_event(event.as_ptr(), detail.as_ptr()); }
}

pub(crate) fn enqueue(payload: &str) {
    if let Some(activity) = Activity::decode(payload) {
        trace(c"received position", activity.position.as_ref().map_or(c"none", |position| position.location.kind()));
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
            let previous = published.as_ref().and_then(|(activity, _)| activity.position.as_ref()).map(|position| position.location.kind());
            let position = next.as_ref().and_then(|activity| activity.position.as_ref()).map(|position| position.location.kind());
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
        let caret = match (&position, self.snapshot.as_ref()) {
            (Position::Editing { anchor, .. }, Some(doc)) if !editor_state.personal_database => cloud_sync::handoff_caret(doc, anchor.pos)
                .map(|cursor| URL_SAFE_NO_PAD.encode(cursor.encode())).filter(|cursor| cursor.len() <= MAX_CARET),
            _ => None,
        };
        let revision = self.revision.clone().ok_or(OutgoingStatus::Revision)?;
        let authors = ws.showing_block_authors().then(|| {
            if ws.reading_document(id) { AuthorView::FromReading } else { AuthorView::FromEditing }
        });
        // An explicit choice travels in the revision itself. Only an inherited
        // appearance needs a session fallback when devices use different defaults.
        let theme = editor_state.core.doc.theme.is_none().then(|| editor_state.handoff_theme
            .or_else(|| crate::model::DocumentTheme::parse(&crate::settings::prefs().theme_id()))).flatten();
        let position = Some(DisplayedPosition { location: position, authors, theme, embedded_table: editor_state.embedded_handoff_view(cx), navigation: DocumentNavigation::capture(editor_state,cx), comment_markers_hidden: (!editor_state.comment_markers_visible()).then_some(true), comments: editor_state.handoff_comments() });
        Ok(Activity { version: 1, document: link.url(), library, revision, position, caret, shared_room })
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

// Own the polling task for exactly the lifetime of the embedded UIKit app.
// A detached timer can wake after GPUI has released the AsyncApp target.
#[cfg(target_os = "ios")]
struct HandoffPoller {
    _task: Task<()>,
}

#[cfg(target_os = "ios")]
impl Global for HandoffPoller {}

#[cfg(target_os = "ios")]
pub(crate) fn stop(cx: &mut App) {
    if cx.has_global::<HandoffPoller>() { drop(cx.remove_global::<HandoffPoller>()); }
}

pub(crate) fn start(cx: &mut App) {
    let task = cx.spawn(async |cx| {
        loop {
            cx.update(|cx| {
                deliver(front_workspace(cx), cx);
                refresh(cx);
            });
            cx.background_executor().timer(POLL).await;
        }
    });
    #[cfg(target_os = "ios")]
    cx.set_global(HandoffPoller { _task: task });
    #[cfg(not(target_os = "ios"))]
    task.detach();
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
        let Some(editor) = self.editor.as_ref().map(|editor| editor.read(cx)) else { return; };
        if editor.core.doc.title.text != "FEI_SHARED_WRITABLE" { return; }
        let Some(block) = editor.core.doc.blocks.iter().find(|block| block.text.text == "共享正文") else { return; };
        let Ok(mut activity) = Outgoing::default().activity(self, cx) else { return; };
        let context = std::env::var_os("FEI_QA_HANDOFF_FORMAT_PANEL").map(|_|EditContext {
            start:Some(Pos::new(block.id,0)),tool:Some(EditTool::Format),return_input:true,
            page:std::env::var_os("FEI_QA_HANDOFF_FORMAT_PAGE").map(|_| EditPage::TextHighlights),..Default::default()
        });
        activity.position = Some(Position::Editing { anchor: Anchor { pos: Pos::new(block.id, "共".len()), row: 1 }, context }.into());
        activity.caret = None;
        // The offline fixture is already open. Start at the verified shared-room continuation.
        activity.revision = Revision::Digest(document_digest(editor.handoff_document()));
        self.await_shared_handoff(id, activity, window, cx);
    }

    #[cfg(any(all(target_os = "macos", feature = "devtools"), all(target_os = "ios", target_abi = "sim", feature = "mobile-qa")))]
    pub(crate) fn replay_author_handoff_fixture(&mut self, window: &mut Window, cx: &mut Context<Self>) -> anyhow::Result<()> {
        use anyhow::{Context, ensure};
        let id = self.current.clone().context("Missing shared author fixture")?;
        let editor = self.editor.as_ref().context("Missing author fixture editor")?;
        ensure!(self.is_shared() && self.showing_block_authors()
            && editor.read(cx).core.doc.title.text == "周末市集 · 协作准备", "Expected the isolated shared author fixture");
        let saved_reading = self.reading_document(&id);
        let mut activity = Outgoing::default().activity(self, cx).map_err(|_| anyhow::anyhow!("Could not publish the author fixture"))?;
        let expected = if saved_reading { AuthorView::FromReading } else { AuthorView::FromEditing };
        ensure!(activity.position.as_ref().is_some_and(|position| position.authors == Some(expected) && position.location.reading()),
            "Author display and its prior mode were not published");
        activity.revision = Revision::Digest(document_digest(editor.read(cx).handoff_document()));
        let activity = Activity::decode(&serde_json::to_string(&activity)?).context("Could not receive the author fixture")?;
        self.hide_block_authors(cx);
        self.apply_handoff_mode(!saved_reading, false, window, cx);
        self.await_shared_handoff(id.clone(), activity, window, cx);
        ensure!(self.showing_block_authors() && self.reading_document(&id) == saved_reading, "Handoff did not restore the author view");
        eprintln!("AUTHOR_HANDOFF_OK {}", if saved_reading { "from-reading" } else { "from-editing" });
        Ok(())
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
        let entries = personal_entries.as_deref().map(Vec::as_slice).unwrap_or(&self.entries);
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
        if let Some(DisplayedPosition { location: mut position, authors, theme, comments, comment_markers_hidden, embedded_table, navigation }) = activity.position.clone()
            && !local_edit && !self.unsaved && let Some(editor) = self.editor.clone()
            && editor.read(cx).marked.is_none()
        {
            // A newer projection may retain a caret through its CRDT cursor.
            // Only restore structural selections and tools on the exact revision.
            if let Position::Editing { context, .. } = &mut position
                && context.is_some() && let Revision::Clock(clock) = &activity.revision
                && cloud_sync::handoff_version(self.store.root(), id, cx) != decode_clock(clock)
            { *context = None; }
            if let Position::Editing { anchor, .. } = &mut position
                && let Some(cursor) = activity.caret.as_deref().and_then(decode_caret)
                && let Some(pos) = cloud_sync::resolve_handoff_caret(self.store.root(), id, anchor.pos, &cursor, cx)
            { anchor.pos = pos; }
            let reading = authors.map_or_else(|| position.reading(), |mode| mode == AuthorView::FromReading);
            self.hide_block_authors(cx);
            self.apply_handoff_mode(reading, authors.is_none(), window, cx);
            if authors.is_some() { self.restore_block_authors(cx); }
            let restored = editor.update(cx, |editor, cx| {
                editor.handoff_theme = theme.filter(|theme| editor.core.doc.theme.is_none() && theme.id() != crate::settings::prefs().theme_id());
                let style = crate::themes::document_style(editor.displayed_theme());
                crate::themes::with_style(style, || {
                    if editor.table_block_open() { editor.close_open_table(window, cx); }
                    let base = editor.restore_handoff_position(&position, window, cx);
                    if embedded_table.is_some_and(|shown| editor.restore_embedded_handoff(shown, window, cx)) { c"embedded table" } else { base }
                })
            });
            trace(c"position restored", restored);
            editor.update(cx, |editor, cx| editor.set_comment_markers_visible(!comment_markers_hidden.unwrap_or(false), window, cx));
            let comments_restored = comments.is_some_and(|view| editor.update(cx, |editor, cx| editor.restore_handoff_comments(view, cx)));
            if comments_restored { trace(c"comments restored", c"comments"); }
            let resume_navigation = !comments_restored && restored != c"embedded table";
            #[cfg(target_os = "macos")]
            if resume_navigation && let Some(nav) = navigation {
                editor.update(cx,|ed,cx|nav.restore(ed,window,cx));
            }
            #[cfg(target_os = "ios")]
            if resume_navigation && (navigation.is_some() || restored == c"editing") {
                let context = match position { Position::Editing { context,.. } => context, _ => None };
                self.resume_handoff_input(&editor,context,navigation,window,cx);
            }
        } else if let Some(position) = &activity.position {
            trace(c"position skipped", position.location.kind());
        }
        cx.notify();
    }

    #[cfg(target_os = "ios")]
    fn resume_handoff_input(&self, editor: &Entity<crate::editor::view::Editor>, context: Option<EditContext>, navigation: Option<DocumentNavigation>, window: &mut Window, cx: &mut Context<Self>) {
        let Ok(scope) = CString::new(crate::ipad::editor_scope(self)) else { return; };
        let id = self.current.clone();
        let editor_id = editor.entity_id();
        let selection = editor.read(cx).core.sel;
        // The Rust editor can finish opening before UIKit attaches its input view.
        cx.spawn_in(window, async move |this, cx| {
            let started = Instant::now();
            while started.elapsed() < Duration::from_secs(3) {
                cx.background_executor().timer(Duration::from_millis(50)).await;
                let done = this.update_in(cx, |ws, window, cx| {
                    if ws.view != View::Doc || ws.current != id || ws.unsaved { return true; }
                    let Some(editor) = ws.editor.as_ref().filter(|editor| editor.entity_id() == editor_id) else { return true; };
                    let entity = editor.clone();
                    let editor = entity.read(cx);
                    if (editor.read_only && navigation.is_none()) || editor.board_open() || editor.core.sel != selection || editor.marked.is_some() { return true; }
                    if !unsafe { fei_ios_handoff_editor_ready(scope.as_ptr()) } { return false; }
                    if let Some(nav) = navigation.as_ref() {
                        entity.update(cx,|ed,cx|nav.restore(ed,window,cx));
                        return true;
                    }
                    let focus = editor.focus_handle(cx);
                    crate::gpui_compat::focus(window, &focus, cx);
                    if let Some(context) = context && context.tool.is_some() {
                        unsafe extern "C" { fn fei_ios_handoff_panel_return(enabled: bool, page: *const std::ffi::c_char); }
                        let page = context.page.and_then(|page| serde_json::to_value(page).ok())
                            .and_then(|value| CString::new(value.as_str()?).ok());
                        unsafe { fei_ios_handoff_panel_return(context.return_input, page.as_ref().map_or(std::ptr::null(),|s|s.as_ptr())); }
                        entity.update(cx, |ed,cx| ed.restore_edit_tool(context,window,cx));
                        unsafe { fei_ios_handoff_panel_return(false, std::ptr::null()); }
                    } else if context.is_none_or(|context| context.blocks.is_none() && context.cells.is_none()) {
                        gpui_mobile::show_keyboard();
                    }
                    trace(c"input activated", c"editing");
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
    use super::{Activity, Anchor, AuthorView, CommentView, MAX_PAYLOAD, Position, Revision, document_digest, object_link};
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
    use crate::{editor::core::TITLE, model::{Document, RichText}};
    use crate::cloud_sync::object_link::{Kind, Link};
    use crate::editor::core::Pos;
    use uuid::Uuid;

    fn activity(revision: Revision, position: Position) -> Activity {
        let library = object_link::personal_scope("fixture-account", Some("fixture-library"));
        let document = Link { kind: Kind::Personal, scope: library, object: Uuid::new_v4() }.url();
        Activity { version: 1, document, library, revision, position: Some(position.into()), caret: None, shared_room: None }
    }

    #[test]
    fn round_trips_a_scoped_activity_and_rejects_invalid_payloads() {
        let anchor = Anchor { pos: Pos::new(TITLE, 0), row: 0 };
        let saved = loro::LoroDoc::new();
        saved.get_text("test").insert(0, "已保存").unwrap();
        let mut activity = activity(Revision::Clock(URL_SAFE_NO_PAD.encode(saved.state_vv().encode())),
            Position::Board { anchor, center: [100., -50.], zoom: 1.5, reading: true, selected: vec![] });
        let encode = |activity: &Activity| serde_json::to_string(activity).unwrap();
        assert_eq!(Activity::decode(&encode(&activity)), Some(activity.clone()));
        activity.position = Some(Position::Board { anchor, center: [0.; 2], zoom: 0., reading: false, selected: vec![] }.into());
        assert_eq!(Activity::decode(&encode(&activity)), None);
        activity.position = Some(Position::Editing { anchor, context: None }.into());
        activity.revision = Revision::Clock("not-an-encoded-clock".into());
        assert_eq!(Activity::decode(&encode(&activity)), None);
        assert_eq!(Activity::decode(&"a".repeat(MAX_PAYLOAD + 1)), None);
    }

    #[test]
    fn browsing_state_extends_the_legacy_document_position() {
        let anchor = Anchor { pos: Pos::new(TITLE,0), row: 4 };
        let reading = Position::Reading { anchor };
        let mut packet = activity(Revision::Digest(document_digest(&Document::default())),reading.clone());
        assert_eq!(serde_json::from_str::<super::DocumentNavigation>(r#"{"kind":"outline"}"#).unwrap(),
            super::DocumentNavigation::Outline { pinned: false });
        for nav in [super::DocumentNavigation::Outline { pinned: false }, super::DocumentNavigation::Outline { pinned: true }, super::DocumentNavigation::Index { attachments: true, query: "河岸".into() },
            super::DocumentNavigation::Find { query: "河岸".into(), replace: false, current: Some(1) }] {
            packet.position.as_mut().unwrap().navigation = Some(nav);
            let value = serde_json::to_value(&packet).unwrap();
            assert_eq!(Activity::decode(&value.to_string()),Some(packet.clone()));
            assert_eq!(serde_json::from_value::<Position>(value["position"].clone()).unwrap(),reading);
        }
    }

    #[test]
    fn shared_authors_keep_the_legacy_reading_anchor_and_round_trip_the_prior_mode() {
        let anchor = Anchor { pos: Pos::new(TITLE, 0), row: 3 };
        let reading = Position::Reading { anchor };
        let mut packet = activity(Revision::Digest(document_digest(&Document::default())), reading.clone());
        let link = Link::parse(&packet.document).unwrap();
        packet.document = Link { kind: Kind::Shared, ..link }.url();
        let legacy = serde_json::to_value(&packet).unwrap();
        assert_eq!(legacy["position"], serde_json::to_value(&reading).unwrap());
        assert_eq!(Activity::decode(&legacy.to_string()), Some(packet.clone()));

        for mode in [AuthorView::FromEditing, AuthorView::FromReading] {
            packet.position.as_mut().unwrap().authors = Some(mode);
            let mut value = serde_json::to_value(&packet).unwrap();
            assert_eq!(Activity::decode(&value.to_string()), Some(packet.clone()));
            // Old readers decode exactly this nested enum and ignore its optional metadata.
            assert_eq!(serde_json::from_value::<Position>(value["position"].clone()).unwrap(), reading);
            value["position"].as_object_mut().unwrap().remove("authors");
            assert_eq!(value, legacy);
        }

        packet.document = link.url();
        assert!(Activity::decode(&serde_json::to_string(&packet).unwrap()).is_none());
        packet.document = Link { kind: Kind::Shared, ..link }.url();
        packet.position.as_mut().unwrap().location = Position::Editing { anchor,context:None };
        assert!(Activity::decode(&serde_json::to_string(&packet).unwrap()).is_none());
    }

    #[test]
    fn legacy_handoff_reads_the_document_under_an_embedded_table() {
        let anchor = Anchor { pos: Pos::new(crate::model::BlockId(17), 0), row: 3 };
        let location = Position::Editing { anchor, context: None };
        let mut packet = activity(Revision::Digest(URL_SAFE_NO_PAD.encode([0;32])), location.clone());
        packet.position.as_mut().unwrap().embedded_table = Some(super::EmbeddedTableView {
            block: anchor.pos.block, source: None, table: 2, view: 7, record: Some(9), scroll: [10., 32.],
        });
        let wire = serde_json::to_value(&packet).unwrap();
        assert_eq!(Activity::decode(&wire.to_string()), Some(packet));
        assert_eq!(serde_json::from_value::<Position>(wire["position"].clone()).unwrap(), location);
    }

    #[test]
    fn document_theme_is_optional_for_legacy_handoff() {
        let location = Position::Editing { anchor: Anchor { pos: Pos::new(TITLE, 0), row: 0 },context:None };
        let mut packet = activity(Revision::Digest(document_digest(&Document::default())), location.clone());
        let legacy = serde_json::to_string(&packet).unwrap();
        assert_eq!(Activity::decode(&legacy).unwrap().position.unwrap().theme, None);
        packet.position.as_mut().unwrap().theme = Some(crate::model::DocumentTheme::Notion);
        let wire = serde_json::to_value(&packet).unwrap();
        assert_eq!(serde_json::from_value::<Position>(wire["position"].clone()).unwrap(), location);
        assert_eq!(Activity::decode(&wire.to_string()), Some(packet));
    }

    #[test]
    fn comments_keep_the_legacy_position_and_send_only_the_thread_identifier() {
        let position = Position::Reading { anchor: Anchor { pos: Pos::new(TITLE, 0), row: 0 } };
        let mut packet = activity(Revision::Digest(document_digest(&Document::default())), position.clone());
        let legacy = serde_json::to_value(&packet).unwrap();
        let thread = Uuid::new_v4();
        for comments in [CommentView::Thread { thread, anchor: Some(2) }, CommentView::List { thread: Some(thread), resolved: true },
            CommentView::List { thread: None, resolved: false }] {
            packet.position.as_mut().unwrap().comments = Some(comments);
            let mut encoded = serde_json::to_value(&packet).unwrap();
            assert_eq!(Activity::decode(&encoded.to_string()), Some(packet.clone()));
            assert_eq!(serde_json::from_value::<Position>(encoded["position"].clone()).unwrap(), position);
            encoded["position"].as_object_mut().unwrap().remove("comments");
            assert_eq!(encoded, legacy);
        }
        let displayed = packet.position.as_mut().unwrap();
        displayed.comments = Some(CommentView::List { thread: Some(thread), resolved: true });
        displayed.comment_markers_hidden = Some(true);
        displayed.theme = Some(crate::model::DocumentTheme::Notion);
        let hidden = serde_json::to_value(&packet).unwrap();
        assert_eq!(Activity::decode(&hidden.to_string()), Some(packet));
        assert_eq!(serde_json::from_value::<Position>(hidden["position"].clone()).unwrap(), position);
    }

    #[test]
    fn editing_context_round_trips_without_breaking_caret_only_receivers() {
        #[derive(serde::Deserialize)]
        #[serde(tag = "kind", rename_all = "snake_case")]
        enum LegacyPosition { Editing { anchor: Anchor } }
        let anchor = Anchor { pos: Pos::new(TITLE, 3), row: 0 };
        use super::{EditPage,EditTool};
        for (tool,page) in [
            (EditTool::Format,EditPage::TextHighlights),
            (EditTool::Table,EditPage::CellStyle),
            (EditTool::Table,EditPage::Structure),
            (EditTool::Block,EditPage::Stroke),
            (EditTool::Code,EditPage::Language),
            (EditTool::Image,EditPage::Crop),
        ] {
            let context = super::EditContext { start: Some(Pos::new(TITLE, 0)), return_input: true,
                tool: Some(tool), page: Some(page), callout_emoji_picker: tool == EditTool::Block, ..Default::default() };
            let position = Position::Editing { anchor, context: Some(context) };
            let encoded = serde_json::to_value(&position).unwrap();
            let LegacyPosition::Editing { anchor: legacy } = serde_json::from_value(encoded.clone()).unwrap();
            assert_eq!(legacy, anchor);
            assert_eq!(serde_json::from_value::<Position>(encoded).unwrap(), position);
        }
        let old = serde_json::json!({"kind":"editing","anchor":anchor});
        assert_eq!(serde_json::from_value::<Position>(old).unwrap(), Position::Editing { anchor, context: None });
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
        let mut packet = activity(Revision::Digest(document_digest(&Document::default())), position.clone());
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
