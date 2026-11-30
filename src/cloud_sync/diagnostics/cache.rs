// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// Copyright 2026 Fei Notes contributors. See LICENSES.md.

use super::{EVENT_LIMIT, Event, history_window};
use rusqlite::{Connection, OpenFlags, params};
use sha2::{Digest, Sha256};
use std::{collections::VecDeque, os::unix::fs::DirBuilderExt, path::Path, time::Duration};

pub(super) struct Cache {
    db: Connection,
    scope: [u8; 32],
}

impl Cache {
    pub(super) fn open(path: &Path, root: &Path, account: &str) -> anyhow::Result<Self> {
        let root = root.canonicalize()?;
        let mut scope = Sha256::new();
        scope.update(account.as_bytes());
        scope.update([0]);
        scope.update(root.as_os_str().as_encoded_bytes());
        if let Some(directory) = path.parent() {
            std::fs::DirBuilder::new().recursive(true).mode(0o700).create(directory)?;
        }
        let db = connect(path, OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE)?;
        db.execute_batch("CREATE TABLE IF NOT EXISTS diagnostic_events (
            sequence INTEGER PRIMARY KEY, scope BLOB NOT NULL, at INTEGER NOT NULL,
            started_at INTEGER NOT NULL, stage BLOB NOT NULL);
            CREATE INDEX IF NOT EXISTS diagnostic_events_by_scope ON diagnostic_events(scope, sequence);
            CREATE INDEX IF NOT EXISTS diagnostic_events_by_time ON diagnostic_events(at);")?;
        Ok(Self { db, scope: scope.finalize().into() })
    }

    pub(super) fn recent(&self, now: u64) -> anyhow::Result<VecDeque<Event>> {
        expire(&self.db, now)?;
        let mut query = self.db.prepare("SELECT at, started_at, stage FROM diagnostic_events
            WHERE scope = ?1 AND at BETWEEN ?2 AND ?3 ORDER BY sequence DESC LIMIT ?4")?;
        let mut rows = query.query(params![&self.scope[..], i64::try_from(*history_window(now).start())?, i64::try_from(now)?, EVENT_LIMIT as i64])?;
        let mut events = VecDeque::new();
        while let Some(row) = rows.next()? {
            let raw: Vec<u8> = row.get(2)?;
            if let Ok(stage) = serde_json::from_slice(&raw) {
                events.push_front(Event {
                    at_unix_seconds: u64::try_from(row.get::<_, i64>(0)?)?,
                    app_started_at_unix_millis: u64::try_from(row.get::<_, i64>(1)?)?, stage,
                });
            }
        }
        Ok(events)
    }

    pub(super) fn append(&mut self, now: u64, event: Event) -> anyhow::Result<()> {
        let tx = self.db.transaction()?;
        expire(&tx, now)?;
        tx.execute("INSERT INTO diagnostic_events(scope, at, started_at, stage) VALUES (?1, ?2, ?3, ?4)",
            params![&self.scope[..], i64::try_from(event.at_unix_seconds)?,
                i64::try_from(event.app_started_at_unix_millis)?, serde_json::to_vec(&event.stage)?])?;
        tx.execute("DELETE FROM diagnostic_events WHERE scope = ?1 AND sequence <= (
            SELECT sequence FROM diagnostic_events WHERE scope = ?1 ORDER BY sequence DESC LIMIT 1 OFFSET ?2)",
            params![&self.scope[..], EVENT_LIMIT as i64])?;
        tx.commit()?;
        Ok(())
    }
}

fn connect(path: &Path, flags: OpenFlags) -> rusqlite::Result<Connection> {
    let db = Connection::open_with_flags(path, flags)?;
    db.busy_timeout(Duration::from_millis(50))?;
    db.execute_batch("PRAGMA secure_delete = ON;")?;
    Ok(db)
}

fn expire(db: &Connection, now: u64) -> anyhow::Result<()> {
    db.execute("DELETE FROM diagnostic_events WHERE at < ?1", [i64::try_from(*history_window(now).start())?])?;
    Ok(())
}

pub(super) fn expire_file(path: &Path, now: u64) {
    if let Ok(db) = connect(path, OpenFlags::SQLITE_OPEN_READ_WRITE) { let _ = expire(&db, now); }
}
