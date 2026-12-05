//! Deliver the shared workspace reminder list through User Notifications.
use crate::{app::Workspace,settings::display_title};
#[cfg(target_os = "ios")]
use crate::store::Store;
use gpui::*;
use base64::Engine;
use std::{cell::RefCell,ffi::{CString,c_char}};
thread_local! { static PUBLISHED: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) }; }

#[cfg(target_os = "ios")]
pub(crate) fn namespace() -> String {
    namespace_for(&Store::root_dir())
}

pub(crate) fn namespace_for(root: &std::path::Path) -> String {
    let root = root.canonicalize().unwrap_or_else(|_|root.to_path_buf());
    #[cfg(all(target_os="ios",feature = "cloudkit-sync"))]
    let base = crate::ipad_session::base_path().ok().map(|base|base.canonicalize().unwrap_or(base));
    #[cfg(not(all(target_os="ios",feature = "cloudkit-sync")))]
    let base: Option<std::path::PathBuf> = None;
    let logical = base.as_ref().and_then(|base|root.strip_prefix(base).ok()).unwrap_or(&root);
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(logical.to_string_lossy().as_bytes())
}

pub(crate) fn publish(workspace: &Workspace, cx: &App) {
    if workspace.library_switching || workspace.store.loading() { return; }
    let namespace = namespace_for(workspace.store.root());
    let now = crate::time::now_ms() as i64;
    let mut requests = Vec::new();
    let mut current_timers = Vec::new();
    let mut tracked_timers = std::collections::BTreeMap::<String,Vec<u64>>::new();
    #[cfg(target_os="ios")]
    let tracked = TRACKED.with(|routes| routes.borrow().get(&namespace).cloned().unwrap_or_default());
    #[cfg(target_os="macos")]
    let tracked: std::collections::HashSet<String> = Default::default();
    for entry in &workspace.entries {
        let open = workspace.current.as_deref() == Some(entry.id.as_str());
        let collect = |doc: &crate::model::Document, requests: &mut Vec<serde_json::Value>| {
            let title = display_title(&entry.title);
            for (ordinal, (_, reminder, line)) in dated_lines(doc).into_iter().enumerate() {
                if !reminder.should_notify || reminder.notify <= now { continue; }
                let index = ordinal;
                let key = serde_json::json!({"due":reminder.expire,"line":line});
                let label = crate::editor::reminder::reminder_label(&reminder, " ");
                requests.push(serde_json::json!({"identifier":format!("fei.reminder.{namespace}.{}.{index}",entry.id),
                    "document":entry.id,"title":if line.is_empty() { &title } else { &line },
                    "body":format!("{title} · {} {label}", crate::settings::tr("截止","Due")),
                    "anchor":key.to_string(),"at":reminder.notify}));
            }
        };
        if open && let Some(ed) = &workspace.editor {
            let doc = &ed.read(cx).core.doc;
            collect(doc, &mut requests);
            doc.for_each_block(|b| if let crate::model::BlockKind::Countdown(timer) = &b.kind { current_timers.push(timer.start); });
            if tracked.contains(&entry.id) { tracked_timers.insert(entry.id.clone(),current_timers.clone()); }
        } else if tracked.contains(&entry.id) {
            if let Ok(doc) = workspace.store.load(&entry.id) {
                collect(&doc,&mut requests);
                let starts = tracked_timers.entry(entry.id.clone()).or_default();
                doc.for_each_block(|b| if let crate::model::BlockKind::Countdown(timer) = &b.kind { starts.push(timer.start); });
            }
        } else if entry.reminders.iter().any(|r| r.should_notify && r.notify > now) {
            let key = (namespace.clone(),entry.id.clone());
            CACHE.with(|cache| {
                let mut cache = cache.borrow_mut();
                let hit = cache.get(&key).filter(|(revision,body,_)| *revision == entry.meta.modified && std::sync::Arc::ptr_eq(body,&entry.body));
                if let Some((_,_,rows)) = hit { requests.extend(rows.iter().filter(|r|r["at"].as_i64().unwrap_or(0)>now).cloned()); }
                else if let Ok(doc) = workspace.store.load(&entry.id) {
                    let mut rows = Vec::new(); collect(&doc,&mut rows);
                    requests.extend(rows.iter().cloned());
                    cache.insert(key,(entry.meta.modified,entry.body.clone(),rows));
                }
            });
        }
    }
    let documents: std::collections::HashSet<_> = workspace.entries.iter().map(|e|e.id.as_str()).collect();
    CACHE.with(|cache| cache.borrow_mut().retain(|(ns,id),_| ns == &namespace && documents.contains(id.as_str())));
    let total = requests.len();
    #[cfg(all(target_os = "ios",feature = "cloudkit-sync"))]
    let cloud = crate::ipad_session::has_cloud();
    #[cfg(not(all(target_os = "ios",feature = "cloudkit-sync")))]
    let cloud = false;
    let payload = serde_json::json!({"namespace":namespace,"english":crate::settings::english(),"total":total,"requests":requests,"cloud":cloud,"current":workspace.current,"trackedTimers":tracked_timers,"timers":current_timers,"documents":workspace.entries.iter().map(|e|&e.id).collect::<Vec<_>>()});
    let bytes = payload.to_string().into_bytes();
    PUBLISHED.with(|previous| {
        if *previous.borrow() == bytes { return; }
        if let Ok(json) = CString::new(bytes.clone()) { unsafe { fei_ios_reminders_changed(json.as_ptr()); } *previous.borrow_mut() = bytes; }
    });
}

#[cfg(target_os = "ios")]
pub(crate) fn present_settings() { unsafe { fei_ios_present_reminder_settings(crate::settings::english()); } }
unsafe extern "C" {
    fn fei_ios_reminders_changed(json: *const c_char);
    #[cfg(target_os = "ios")]
    fn fei_ios_present_reminder_settings(english: bool);
}

type CachedRows = std::collections::HashMap<(String,String),(u64,std::sync::Arc<str>,Vec<serde_json::Value>)>;
thread_local! { static CACHE: RefCell<CachedRows> = RefCell::new(Default::default()); }

fn dated_lines(doc: &crate::model::Document) -> Vec<(crate::model::BlockId,crate::model::InlineReminder,String)> {
    let mut rows = Vec::new();
    doc.for_each_block(|block| {
        if matches!(block.kind,crate::model::BlockKind::Todo { done:true }) { return; }
        for run in &block.text.runs {
            if let Some(r) = run.marks.inline.as_ref().and_then(crate::model::Inline::reminder) {
                let line = block.text.text.replace('\u{fffc}', "");
                rows.push((block.id,*r,line.trim().chars().take(96).collect()));
            }
        }
    });
    rows
}

pub(crate) fn target(doc: &crate::model::Document, anchor: &str) -> Option<crate::model::BlockId> {
    let key: serde_json::Value = serde_json::from_str(anchor).ok()?;
    if let Some(start) = key["timer"].as_u64() {
        let mut found = None;
        doc.for_each_block(|b| if matches!(&b.kind,crate::model::BlockKind::Countdown(t) if t.start == start) { found = Some(b.id); });
        return found;
    }
    let due = key["due"].as_i64()?;
    let line = key["line"].as_str()?;
    let matches: Vec<_> = dated_lines(doc).into_iter().filter(|(_,r,_)|r.expire == due).collect();
    let mut exact = matches.iter().filter(|(_,_,text)|text == line);
    match (exact.next(),exact.next()) {
        (Some(row),None) => Some(row.0),
        _ => None,
    }
}

#[cfg(target_os = "ios")]
pub(crate) fn start_timer(library: &str, document: &str, title: &str, timer: &crate::model::Countdown) {
    let end = timer.start.saturating_add(((timer.duration - 1.).max(0.) * 1000.).round() as u64);
    let value = serde_json::json!({"library":library,"document":document,"title":display_title(title),
        "start":timer.start,"end":end,"notify":timer.notify,"english":crate::settings::english()});
    if let Ok(json) = CString::new(value.to_string()) { unsafe { fei_ios_start_timer(json.as_ptr()); } }
}
pub(crate) fn request_permission() { unsafe { fei_ios_request_notification_permission(); } }
unsafe extern "C" {
    #[cfg(target_os = "ios")]
    fn fei_ios_start_timer(json: *const c_char);
    fn fei_ios_request_notification_permission();
}

#[cfg(all(target_os="ios",feature = "cloudkit-sync"))]
pub(crate) fn send_reply_alerts(alerts: &[serde_json::Value]) {
    unsafe extern "C" { fn fei_ios_reply_alerts(json: *const c_char); }
    if let Ok(json) = CString::new(serde_json::to_vec(alerts).unwrap_or_default()) { unsafe { fei_ios_reply_alerts(json.as_ptr()); } }
}

#[cfg(target_os = "macos")]
pub(crate) fn open_mac_response(workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) {
    unsafe extern "C" {
        fn fei_mac_take_date_response(library:*const c_char) -> *mut c_char;
        fn fei_mac_free_date_response(value:*mut c_char);
    }
    let Ok(library) = CString::new(namespace_for(workspace.store.root())) else { return };
    let pointer = unsafe { fei_mac_take_date_response(library.as_ptr()) };
    if pointer.is_null() { return; }
    let result: Result<serde_json::Value,_> = unsafe { serde_json::from_slice(std::ffi::CStr::from_ptr(pointer).to_bytes()) };
    unsafe { fei_mac_free_date_response(pointer); }
    let Ok(value) = result else { return };
    if let Some(note) = value["id"].as_str() {
        workspace.open(note,window,cx);
        if workspace.current.as_deref() == Some(note) && let Some(editor) = workspace.editor.clone() {
            let found = editor.update(cx,|e,cx| {
                let Some(id) = value["scope"].as_str().and_then(|s|target(&e.core.doc,s)) else { return false };
                e.scroll_to_block(id,cx); true
            });
            if !found { workspace.show_toast(crate::settings::tr("原文位置已变更。","The original item has changed."),cx); }
        }
    }
}

#[cfg(all(target_os="ios",feature="cloudkit-sync"))]
pub(crate) fn watch_room(personal: &std::path::Path, room: &str) {
    unsafe extern "C" { fn fei_ios_watch_reply_room(json:*const c_char); }
    if let Ok(json) = CString::new(serde_json::json!({"library":namespace_for(personal),"room":room}).to_string()) {
        unsafe { fei_ios_watch_reply_room(json.as_ptr()); }
    }
}

#[cfg(test)]
mod tests {
    use super::target;

    #[test]
    fn notification_target_survives_reorder_and_rejects_an_ambiguous_or_removed_row() {
        let chip = r#"<time expire-time="1761200000000" notify-time="1761199700000" should-notify="true">date</time>"#;
        let source = format!("<title>Meeting</title><p>Other{chip}</p><p>Submit draft{chip}</p>");
        let document = crate::docxml::parse(&source).unwrap();
        let anchor = r#"{"due":1761200000000,"line":"Submit draft"}"#;
        assert_eq!(target(&document,anchor),Some(document.blocks[1].id));
        let mut reordered = document.clone();
        reordered.blocks.swap(0,1);
        assert_eq!(target(&reordered,anchor),Some(reordered.blocks[0].id));
        let duplicated = crate::docxml::parse(&source.replace("Other","Submit draft")).unwrap();
        assert_eq!(target(&duplicated,anchor),None);
        let removed = crate::docxml::parse(&source.replace("Submit draft","Archived")).unwrap();
        assert_eq!(target(&removed,anchor),None);
    }
}

#[cfg(target_os="ios")]
thread_local! {
    static TRACKED: RefCell<std::collections::HashMap<String,std::collections::HashSet<String>>> = RefCell::new(Default::default());
}
#[cfg(target_os="ios")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fei_ios_tracked_timers(json:*const c_char) {
    if json.is_null() { return; }
    if let Ok(routes) = serde_json::from_slice(unsafe { std::ffi::CStr::from_ptr(json).to_bytes() }) {
        TRACKED.with(|state| *state.borrow_mut() = routes);
    }
}
