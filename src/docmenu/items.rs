/// What a page's 「…」 holds, by what the page is: each kind its own list, nothing in it that the
/// page can't do. How the page is seen comes first (页宽, then the 阅读模式, 显示引用列表 and
/// 窗口保持在最前 switches: the user's order, 2026-11-25), then what is done to it.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Item { Width, Read, WritingModes, Refs, OnTop, Find, Move, Pin, Star, Child, Copy, Download, CopyMd, Print, Info, History, Delete, Shortcuts, Rule }

/// The page open: a document, one with a 画板 opened in its place, a 画板 file, a 数据表 file.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Page { Doc, Board, BoardFile, Table }

pub(super) fn items(page: Page, child: bool, printing: bool, on_top: bool) -> Vec<Item> {
    use Item::*;
    let print: &[Item] = if printing { &[Print, Rule] } else { &[] };
    let child: &[Item] = if child { &[Child] } else { &[] };
    let top: &[Item] = if on_top { &[OnTop] } else { &[] };
    let top_rule: &[Item] = if on_top { &[OnTop, Rule] } else { &[] };
    let list: Vec<&[Item]> = match page {
        Page::Doc => vec![&[Width, Read, WritingModes, Refs], top, &[Rule, Find, Rule, Move, Pin, Star, Rule], child, &[Copy, Download, CopyMd, Rule], print, &[Info, History, Rule, Delete, Rule, Shortcuts]],
        // a board isn't the page: no page width, no find in its text, its own shortcut help (`?`)
        Page::Board => vec![&[Read, Refs], top, &[Rule, Move, Pin, Star, Rule], child, &[Copy, Download, CopyMd, Rule], print, &[Info, History, Rule, Delete]],
        // a board file: no Markdown, no reading mode or references either
        Page::BoardFile => vec![top_rule, &[Move, Pin, Star, Rule, Copy, Download, Rule], print, &[Info, History, Rule, Delete]],
        // a 数据表 file: the file's own things; finding, exporting and copying are the table's (its bar)
        Page::Table => vec![top_rule, &[Move, Pin, Star, Rule, Copy, Rule, History, Rule, Delete]],
    };
    list.concat()
}
