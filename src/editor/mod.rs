mod author_rail;
mod bidi;
mod board;
#[cfg(target_os = "ios")]
pub(crate) mod block_mobile;
mod datatable;
mod button;
mod caption;
mod code;
mod catalogue;
mod countdown;
mod cover;
mod comments;
pub use comments::when as comment_when;
mod ctxmenu;
pub use fdl_core::editor::core;
mod drag;
pub mod emoji;
mod emoji_picker;
pub(crate) mod file;
mod fei_comments;
mod find;
#[cfg(target_os = "ios")]
mod find_mobile;
mod gap;
mod grid;
pub mod image;
pub mod keymap;
mod link;
pub(crate) use link::{not_opened as link_not_opened, open as open_link};
pub mod links;
pub mod math;
pub mod menus;
pub(crate) mod overlays;
mod numbering;
mod proof;
mod props;
mod reading;
mod scrollbar;
pub mod reminder;
pub(crate) use render::editor_chrome_insets;
mod render;
pub(crate) use render::equation_numbers;
mod subpages;
#[cfg(target_os = "ios")]
pub(crate) mod touch_native;
pub mod vim;
pub mod table;
mod table_actions;
#[cfg(target_os = "ios")]
mod table_mobile;
#[cfg(target_os = "ios")]
mod format_mobile;
#[cfg(target_os = "ios")]
mod media_mobile;
#[cfg(target_os = "ios")]
mod object_mobile;
pub use fdl_core::editor::table_ops;
pub mod text;
mod touch;
pub mod view;
