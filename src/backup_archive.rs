// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// Copyright 2026 Fei Notes contributors. See LICENSES.md.
//! Path rules for Fei Notes library archives.

const SQLITE_FILE: &str = "library.sqlite3";
pub(crate) const MAX_PATH: usize = 4096;
pub(crate) const MAX_FILES: usize = 100_000;
pub(crate) const READY: &str = ".cloud-restore-ready";
pub(crate) const NAMESPACE_FILE: &str = ".backup-cloud-environment";

// Every path is relative to the selected library. Lock files, WAL sidecars,
// temporary restore folders and external Markdown files are never archived.
pub(crate) fn valid_path(name: &str) -> bool {
    let parts: Vec<_> = name.split('/').collect();
    if name.len() > MAX_PATH || parts.iter().any(|part| part.is_empty() || *part == "." || *part == ".."
        || part.contains([':', '\\', '\0'])) { return false; }
    let valid_room = |id: &str| uuid::Uuid::parse_str(id).is_ok_and(|uuid| uuid.to_string() == id);
    let history = |parts: &[&str]| match parts {
        [".quiet", "history" | "history-trash", id] => valid_room(id),
        [".quiet", "history" | "history-trash", id, name] => {
            let snapshot = name.strip_suffix(".name").unwrap_or(name);
            valid_room(id) && !snapshot.contains("..") && fdl_core::versions::stamp(snapshot).is_some()
                && (snapshot.ends_with(".xml") || snapshot.ends_with(".md"))
        }
        _ => false,
    };
    match parts.as_slice() {
        [SQLITE_FILE | READY | NAMESPACE_FILE] => true,
        ["assets" | "themes", _, ..] => true,
        ["shared-notes", id, SQLITE_FILE | READY | "shared-note.json" | "seed-published"] => valid_room(id),
        ["shared-notes", id, "assets" | "themes", _, ..] => valid_room(id),
        ["shared-notes", id, rest @ ..] => valid_room(id) && history(rest),
        _ => history(&parts),
    }
}

#[cfg(all(target_family = "wasm", feature = "web-sync"))]
mod browser {
    use sha2::{Digest, Sha256};
    use wasm_bindgen::prelude::*;

    #[wasm_bindgen]
    pub fn valid_backup_path(path: &str) -> bool { super::valid_path(path) }

    #[wasm_bindgen]
    pub struct BackupHash(Sha256);

    #[wasm_bindgen]
    impl BackupHash {
        #[wasm_bindgen(constructor)]
        pub fn new() -> BackupHash { Self(Sha256::new()) }
        pub fn update(&mut self, bytes: &[u8]) { self.0.update(bytes); }
        pub fn finish(&mut self) -> Vec<u8> { self.0.finalize_reset().to_vec() }
    }
}
