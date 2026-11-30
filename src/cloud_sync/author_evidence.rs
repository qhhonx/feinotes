// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// Copyright 2026 Fei Notes contributors. See LICENSES.md.
use anyhow::Result;
use rusqlite::{Connection, params};
use sha2::{Digest, Sha256};
use crate::block_authors::Span;
use super::{Edit, assets, catalogue, retention};

pub(super) fn identity(root: &str, account: &str) -> String {
    let digest = Sha256::digest(format!("{root}:{account}").as_bytes());
    digest[..16].iter().map(|byte| format!("{byte:02x}")).collect()
}

pub(super) fn schema(db: &Connection) -> Result<()> {
    db.execute_batch("CREATE TABLE IF NOT EXISTS shared_author_evidence (
        record TEXT PRIMARY KEY, note TEXT NOT NULL, spans BLOB NOT NULL);
        CREATE INDEX IF NOT EXISTS shared_author_evidence_by_note ON shared_author_evidence(note);")?;
    Ok(())
}

pub(super) fn remember(db: &Connection, edit: &Edit) -> Result<()> {
    if [assets::SCOPE, catalogue::SCOPE].contains(&edit.note.as_str()) { return Ok(()); }
    let Some(author) = edit.author.clone() else { return Ok(()); };
    let Ok((index, bytes)) = retention::unpack(&edit.data.0) else { return Ok(()); };
    let spans = if bytes.len() == edit.data.0.len() { Span::original(bytes, author).into_iter().collect() }
        else { crate::block_authors::checkpoint(bytes, index.authors, author) };
    if !spans.is_empty() {
        db.execute("INSERT OR REPLACE INTO shared_author_evidence VALUES (?1, ?2, ?3)",
            params![edit.id, edit.note, serde_json::to_vec(&spans)?])?;
    }
    Ok(())
}

pub(super) fn read(db: &Connection, id: &str) -> Result<Vec<Span>> {
    // Personal libraries use the same retention machinery.
    if !db.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name = 'shared_author_evidence')", [], |row| row.get::<_, bool>(0))? {
        return Ok(vec![]);
    }
    let mut spans = vec![];
    let mut stmt = db.prepare("SELECT spans FROM shared_author_evidence WHERE note = ?1")?;
    let mut rows = stmt.query([id])?;
    while let Some(row) = rows.next()? {
        spans.extend(serde_json::from_slice::<Vec<Span>>(row.get_ref(0)?.as_blob()?)?);
    }
    Ok(spans)
}
