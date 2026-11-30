// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// Copyright 2026 Fei Notes contributors. See LICENSES.md.
//! The export schema accepts measurements and enumerated state only.

use super::{ApplyWait, SyncPhase, SyncStatus};
use serde::{Deserialize, Serialize};
use std::{collections::VecDeque, ffi::{CStr, c_char}, path::{Path, PathBuf}, sync::LazyLock, time::{Duration, SystemTime, UNIX_EPOCH}};

mod cache;

const EVENT_LIMIT: usize = 64;
pub(super) const HISTORY_HOURS: u64 = 24;
const HISTORY_SECS: u64 = HISTORY_HOURS * 60 * 60;
static APP_STARTED_AT: LazyLock<u64> = LazyLock::new(|| {
    SystemTime::now().duration_since(UNIX_EPOCH).ok()
        .and_then(|time| u64::try_from(time.as_millis()).ok()).unwrap_or_default()
});

pub(crate) fn mark_app_start() { LazyLock::force(&APP_STARTED_AT); }

fn cache_path() -> Option<PathBuf> {
    if let Some(qa) = super::test_root().ok()? {
        return Some(qa.join("sync-diagnostics.sqlite"));
    }
    #[cfg(target_os = "macos")]
    let caches = dirs::cache_dir()?.join(crate::APP_ID);
    #[cfg(target_os = "ios")]
    let caches = crate::ipad_session::base_path().ok()?.parent()?.parent()?.join("Caches");
    Some(caches.join("SyncDiagnostics").join("history.sqlite"))
}

pub(crate) fn start_cleanup(cx: &gpui::App) {
    let Some(path) = cache_path() else { return };
    cx.background_executor().spawn({
        let executor = cx.background_executor().clone();
        async move {
            loop {
                cache::expire_file(&path, crate::time::now());
                executor.timer(Duration::from_secs(15 * 60)).await;
            }
        }
    }).detach();
}

fn history_window(now: u64) -> std::ops::RangeInclusive<u64> { now.saturating_sub(HISTORY_SECS)..=now }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[repr(i64)]
pub(super) enum RecoveryReason {
    Unclassified = 0,
    ConflictingBlockStructure = 1,
    OverlappingTableCellIds = 2,
    ReplayRejected = 3,
    ReplayPanicked = 4,
    ProjectionUnavailable = 5,
}

impl RecoveryReason {
    pub(super) fn from_code(code: i64) -> Self {
        match code {
            1 => Self::ConflictingBlockStructure, 2 => Self::OverlappingTableCellIds,
            3 => Self::ReplayRejected, 4 => Self::ReplayPanicked, 5 => Self::ProjectionUnavailable,
            _ => Self::Unclassified,
        }
    }
}

impl std::fmt::Display for RecoveryReason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { write!(f, "{self:?}") }
}

#[derive(Serialize)]
pub(super) struct Recovery {
    pub(super) reference: Option<String>,
    pub(super) reason: RecoveryReason,
    pub(super) first_seen_unix_seconds: Option<u64>,
    pub(super) pending_uploads: u32,
    pub(super) pending_apply: u32,
}

pub(super) const RECOVERY_LIMIT: u32 = 64;

#[derive(Default, Serialize)]
pub(super) struct Recoveries {
    pub(super) total: u32,
    pub(super) focused_reference: Option<String>,
    pub(super) cases: Vec<Recovery>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Failure {
    CloudKit,
    Timeout,
    SyncRound,
    LocalJournal,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
struct Stage {
    phase: SyncPhase,
    stalled_phase: Option<SyncPhase>,
    pending_uploads: Option<u32>,
    pending_apply: Option<u32>,
    documents_needing_recovery: Option<u32>,
    documents_held_locally: Option<u32>,
    attachment_issues: Option<u32>,
    access_paused: Option<bool>,
    catalogue_paused: Option<bool>,
    failure: Option<Failure>,
    failed_exchange_step: Option<SyncPhase>,
    apply_wait: Option<ApplyWait>,
    last_success_unix_seconds: Option<u64>,
}

impl Stage {
    fn new(status: &SyncStatus) -> Self {
        let counts = status.counts_available;
        Self {
            phase: status.phase, stalled_phase: status.stalled,
            pending_uploads: counts.then_some(status.uploads),
            pending_apply: counts.then_some(status.downloads),
            documents_needing_recovery: counts.then_some(status.conflicts),
            documents_held_locally: counts.then_some(status.held),
            attachment_issues: counts.then_some(status.attachments),
            access_paused: counts.then_some(status.access_paused),
            catalogue_paused: counts.then_some(status.catalogue_paused),
            failure: status.diagnostic_failure.map(|(kind, _)| kind),
            failed_exchange_step: status.diagnostic_failure.and_then(|(_, step)| step),
            apply_wait: counts.then_some(status.apply_wait),
            last_success_unix_seconds: status.last_success,
        }
    }
}

#[derive(Clone, Copy, Serialize)]
struct Event {
    at_unix_seconds: u64,
    app_started_at_unix_millis: u64,
    #[serde(flatten)]
    stage: Stage,
}

#[derive(Default)]
pub(super) struct History {
    events: VecDeque<Event>,
    cache: Option<cache::Cache>,
}

impl History {
    pub(super) fn record_local(&mut self, root: &Path, account: &str, now: u64, status: &SyncStatus) {
        if self.cache.is_none() && let Some(path) = cache_path()
            && let Ok(cache) = cache::Cache::open(&path, root, account)
            && let Ok(mut saved) = cache.recent(now)
        {
            saved.append(&mut self.events);
            self.events = saved;
            self.cache = Some(cache);
        }
        self.record(now, status);
    }

    pub(super) fn record(&mut self, now: u64, status: &SyncStatus) {
        self.record_in_run(now, *APP_STARTED_AT, status);
    }

    fn record_in_run(&mut self, now: u64, started_at: u64, status: &SyncStatus) {
        let stage = Stage::new(status);
        self.events.retain(|event| history_window(now).contains(&event.at_unix_seconds));
        if self.events.back().is_none_or(|event| event.stage != stage || event.app_started_at_unix_millis != started_at) {
            let event = Event { at_unix_seconds: now, app_started_at_unix_millis: started_at, stage };
            if let Some(cache) = &mut self.cache { let _ = cache.append(now, event); }
            self.events.push_back(event);
        }
        while self.events.len() > EVENT_LIMIT { self.events.pop_front(); }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Scope { Personal, Shared }

#[derive(Serialize)]
pub(super) struct Platform {
    pub(super) device_family: &'static str,
    pub(super) app_version: Option<String>,
    pub(super) build: Option<String>,
    pub(super) system_version: Option<String>,
}

fn numeric_version(raw: Option<String>) -> Option<String> {
    raw.filter(|value| value.len() <= 32 && value.split('.').all(|part| !part.is_empty()
        && part.bytes().all(|byte| byte.is_ascii_digit())))
}

#[cfg(target_os = "macos")]
fn system_version() -> Option<String> {
    unsafe extern "C" {
        fn sysctlbyname(name: *const c_char, old: *mut std::ffi::c_void, len: *mut usize,
            new: *const std::ffi::c_void, new_len: usize) -> std::ffi::c_int;
    }
    let mut bytes = [0u8; 64];
    let mut len = bytes.len();
    let result = unsafe { sysctlbyname(c"kern.osproductversion".as_ptr(), bytes.as_mut_ptr().cast(),
        &mut len, std::ptr::null(), 0) };
    if result != 0 { return None; }
    CStr::from_bytes_until_nul(bytes.get(..len)?).ok()?.to_str().ok().map(str::to_owned)
}

#[cfg(target_os = "ios")]
fn system_version() -> Option<String> {
    unsafe extern "C" {
        fn fei_ios_diagnostics_system_version() -> *mut c_char;
        fn free(value: *mut std::ffi::c_void);
    }
    let raw = unsafe { fei_ios_diagnostics_system_version() };
    if raw.is_null() { return None; }
    let result = unsafe { CStr::from_ptr(raw) }.to_str().ok().map(str::to_owned);
    unsafe { free(raw.cast()); }
    result
}

impl Platform {
    fn current() -> Self {
        #[cfg(target_os = "macos")]
        let device_family = "mac";
        #[cfg(target_os = "ios")]
        let device_family = if unsafe { crate::ipad::fei_ios_is_phone() } { "iphone" } else { "ipad" };
        let bundle = crate::settings::release_bundle_string;
        Self {
            device_family,
            app_version: numeric_version(bundle(c"CFBundleShortVersionString")),
            build: numeric_version(bundle(c"CFBundleVersion")),
            system_version: numeric_version(system_version()),
        }
    }
}

#[derive(Serialize)]
struct Report<'a> {
    schema_version: u8,
    report_id: &'a str,
    generated_at_unix_seconds: u64,
    platform: Platform,
    scope: Scope,
    status: Option<Stage>,
    recoveries: Option<Recoveries>,
    history_from_unix_seconds: Option<u64>,
    history_to_unix_seconds: Option<u64>,
    current_app_started_at_unix_millis: u64,
    recent_sync_events: Vec<Event>,
}

pub(crate) struct Preview {
    pub(crate) name: String,
    pub(crate) text: String,
    pub(crate) reference: Option<String>,
    pub(crate) counts: Option<(u32, u32)>,
    pub(crate) has_events: bool,
    pub(crate) recovery_total: Option<u32>,
}

impl Preview {
    pub(super) fn assemble(now: u64, platform: Platform, scope: Scope, status: Option<&SyncStatus>,
        history: Option<&History>, recoveries: Option<Recoveries>) -> anyhow::Result<Self>
    {
        let events = history.into_iter().flat_map(|history| &history.events)
            .filter(|event| history_window(now).contains(&event.at_unix_seconds))
            .copied().collect::<Vec<_>>();
        let id = uuid::Uuid::new_v4().to_string();
        let reference = recoveries.as_ref().and_then(|r| r.focused_reference.clone());
        let recovery_total = recoveries.as_ref().map(|r| r.total);
        let counts = status.filter(|s| s.counts_available).map(|s| (s.uploads, s.downloads));
        let report = Report {
            schema_version: 3, report_id: &id, generated_at_unix_seconds: now,
            platform, scope, status: status.map(Stage::new), recoveries,
            history_from_unix_seconds: events.iter().map(|event| event.at_unix_seconds).min(),
            history_to_unix_seconds: events.iter().map(|event| event.at_unix_seconds).max(),
            current_app_started_at_unix_millis: *APP_STARTED_AT,
            recent_sync_events: events,
        };
        let text = serde_json::to_string_pretty(&report)? + "\n";
        Ok(Self { name: format!("FeiNotes-Sync-Diagnostics-{id}.txt"), text, reference, counts,
            has_events: !report.recent_sync_events.is_empty(), recovery_total })
    }
}

pub(crate) fn preview(root: &Path, recovery_note: Option<&str>, shared: bool, cx: &gpui::App) -> anyhow::Result<Preview> {
    let status = super::status(root, cx);
    let current = super::session(root, cx).filter(|_| super::account_is_current(root, cx))
        .filter(|_| status.is_some_and(|status| !status.phase.suppresses_diagnostics()));
    let recoveries = current.and_then(|session| session.journal.diagnostic_recoveries(recovery_note).ok());
    let current = current.filter(|_| super::account_is_current(root, cx));
    let restricted = status.filter(|_| current.is_none()).map(|s| SyncStatus {
        phase: if s.phase.suppresses_diagnostics() { s.phase } else { SyncPhase::AccountChecking },
        ..Default::default()
    });
    Preview::assemble(crate::time::now(), Platform::current(), if shared { Scope::Shared } else { Scope::Personal },
        restricted.as_ref().or(status), current.map(|session| &session.diagnostics), current.and(recoveries))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sync_diagnostics_bounds_history_and_exports_when_empty() -> anyhow::Result<()> {
        let now = 100_000;
        let mut history = History::default();
        let mut status = SyncStatus::default();
        history.record(1, &status);
        history.record(now, &status);
        assert_eq!(history.events.front().unwrap().at_unix_seconds, now);
        for i in 0..100 {
            status.uploads = i;
            status.counts_available = true;
            history.record(now + u64::from(i), &status);
        }
        assert_eq!(history.events.len(), EVENT_LIMIT);
        let report = Preview::assemble(now + 2 * HISTORY_SECS, Platform {
            device_family: "mac", app_version: numeric_version(Some("1.1.3".into())),
            build: numeric_version(Some("DIAG_TOKEN_PRIVATE".into())),
            system_version: numeric_version(Some("/Users/DIAG_PATH_PRIVATE".into())),
        }, Scope::Personal, None, Some(&history), None)?;
        let value: serde_json::Value = serde_json::from_str(&report.text)?;
        assert_eq!(value["status"], serde_json::Value::Null);
        assert_eq!(value["recoveries"], serde_json::Value::Null);
        assert_eq!(value["history_from_unix_seconds"], serde_json::Value::Null);
        assert_eq!(value["history_to_unix_seconds"], serde_json::Value::Null);
        assert_eq!(value["platform"]["app_version"], "1.1.3");
        assert_eq!(value["platform"]["build"], serde_json::Value::Null);
        assert_eq!(value["platform"]["system_version"], serde_json::Value::Null);
        assert!(!report.has_events);
        assert!(!report.text.contains("DIAG_"));
        Ok(())
    }

    #[test]
    fn sync_diagnostics_relaunch_expiry_and_scope_isolation() -> anyhow::Result<()> {
        let folder = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
        }
        let _cleanup = Cleanup(folder.clone());
        let library = folder.join("library");
        let other_library = folder.join("shared-room");
        std::fs::create_dir_all(&library)?;
        std::fs::create_dir_all(&other_library)?;
        let path = folder.join("history.sqlite");
        let account = "DIAG_ACCOUNT_PRIVATE";
        let now = 100_000;
        let before = now - HISTORY_SECS;
        let blocked = SyncStatus { phase: SyncPhase::Downloading, uploads: 2, downloads: 23,
            counts_available: true, diagnostic_failure: Some((Failure::Timeout, Some(SyncPhase::Downloading))),
            ..Default::default() };
        let launch = (before - 5) * 1000;
        {
            let stored = cache::Cache::open(&path, &library, account)?;
            let mut history = History { cache: Some(stored), ..Default::default() };
            history.record_in_run(before - 1, launch, &SyncStatus::default());
            history.record_in_run(before, launch, &blocked);
        }
        let same = cache::Cache::open(&path, &library, account)?;
        let saved = same.recent(now)?;
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].at_unix_seconds, before);
        assert_eq!(saved[0].stage.failure, Some(Failure::Timeout));
        assert_eq!(saved[0].app_started_at_unix_millis, launch);
        assert!(cache::Cache::open(&path, &library, "different account")?.recent(now)?.is_empty());
        assert!(cache::Cache::open(&path, &other_library, account)?.recent(now)?.is_empty());

        let mut resumed = History { cache: Some(same), events: saved };
        resumed.record_in_run(now, now * 1000, &blocked);
        resumed.record_in_run(now, now * 1000, &blocked);
        assert_eq!(resumed.events.len(), 2);
        let report = Preview::assemble(now, Platform { device_family: "mac", app_version: None,
            build: None, system_version: None }, Scope::Personal, Some(&blocked), Some(&resumed), None)?;
        let events = serde_json::from_str::<serde_json::Value>(&report.text)?["recent_sync_events"].clone();
        assert_eq!(events[0]["app_started_at_unix_millis"], launch);
        assert_eq!(events[0]["failed_exchange_step"], "downloading");
        assert_eq!(events[1]["app_started_at_unix_millis"], now * 1000);
        assert!(!report.text.contains(account));
        assert!(!report.text.contains(folder.to_str().unwrap()));

        for i in 1..=100 {
            resumed.record_in_run(now + i, now * 1000, &SyncStatus { downloads: i as u32, ..blocked });
        }
        let same = cache::Cache::open(&path, &library, account)?;
        assert_eq!(same.recent(now + 100)?.len(), EVENT_LIMIT);
        cache::expire_file(&path, now + 101 + HISTORY_SECS);
        assert_eq!(rusqlite::Connection::open(path)?.query_row(
            "SELECT count(*) FROM diagnostic_events", [], |row| row.get::<_, i64>(0))?, 0);
        Ok(())
    }

}
