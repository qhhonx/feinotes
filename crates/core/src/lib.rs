//! Quiet's document engine, free of any UI: the block model, DocxXML
//! reading and writing, the editing core with undo, the library on disk,
//! and Markdown / HTML import plus Markdown export.

// std calls that panic in a browser (clippy.toml); natively web_time is std, so only here.
#![cfg_attr(target_family = "wasm", deny(clippy::disallowed_methods))]

/// Quiet.md version of the shared document engine.
pub const UPSTREAM_VERSION: &str = env!("CARGO_PKG_VERSION");

pub mod app_url;
pub mod block_ref;
pub mod board;
pub mod changes;
pub mod browser_import;
pub mod clip_html;
pub mod data_images;
pub mod diff;
pub mod doc_stats;
pub mod drop_later;
pub mod docxml;
pub mod editor;
pub mod emoji;
pub mod file_ids;
pub mod fei_comments;
pub mod feishu_pages;
pub mod find;
#[cfg(not(any(target_family = "wasm", target_os = "ios")))]
pub mod git_history;
#[cfg(test)]
mod format_fuzz_tests;
pub mod guides;
pub mod lang;
pub mod markdown;
pub mod merge;
pub mod merge_file;
pub mod comments;
pub mod model;
pub mod natural;
pub mod palette;
pub mod paths;
pub mod pins;
pub mod proofing;
pub mod props;
pub mod provenance;
pub mod paste;
pub mod web_clip;
pub mod remote;
pub mod shown;
pub mod siyuan;
pub mod spacing;
pub mod spell;
pub mod store;
pub mod sync_base;
pub mod table;
pub mod time;
pub mod versions;
pub mod vfs;
pub mod whiteboard;
pub mod top_folders;
pub mod home {
    pub use super::top_folders::{AddError, RenameError, TopFolder, TopFolderEntry, TopFolders as Home, plain};
}
