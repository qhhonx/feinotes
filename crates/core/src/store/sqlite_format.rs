//! Shared database layout for native storage and portable local library snapshots.

pub const VERSION: u32 = 7;
pub const LIBRARY: &str = "
    CREATE TABLE library_entries (id TEXT PRIMARY KEY, meta TEXT NOT NULL);
    CREATE TABLE library_trash (id TEXT PRIMARY KEY, meta TEXT NOT NULL);
    CREATE TABLE library_documents (
        id TEXT PRIMARY KEY, trashed INTEGER NOT NULL,
        header TEXT NOT NULL, front TEXT NOT NULL,
        title TEXT NOT NULL, icon TEXT, plain TEXT NOT NULL, reminders TEXT NOT NULL, links TEXT NOT NULL,
        revision INTEGER NOT NULL DEFAULT 1
    );
    CREATE TABLE library_blocks (
        document TEXT NOT NULL, block INTEGER NOT NULL, parent INTEGER, position INTEGER NOT NULL,
        payload TEXT NOT NULL, PRIMARY KEY (document, block)
    ) WITHOUT ROWID;
    CREATE TABLE library_values (key TEXT PRIMARY KEY, value BLOB NOT NULL);
";
pub const SEARCH: &str = "
    CREATE TABLE IF NOT EXISTS library_search_blocks (
        document TEXT NOT NULL, position INTEGER NOT NULL, fragment TEXT NOT NULL,
        PRIMARY KEY (document, position)
    ) WITHOUT ROWID;
";

pub fn search_fragments(doc: &crate::model::Document) -> Vec<String> {
    let mut fragments = Vec::new();
    doc.for_each_search_fragment(|part| fragments.push(part));
    fragments
}
