//! 主页 and a folder's page: the one-row header (`topbar`, home_topbar.rs), then one level of the
//! tree as cards or a list, in the order 显示 picks. Dressed as 所有文档: a hairline list with quiet
//! hover fills, white cards and pills, native menus.

use crate::app::{RowMenu, Workspace};
use crate::folder_page::{bs, text_preview};
#[path = "home_topbar.rs"]
pub(crate) mod topbar;
use crate::settings::display_title;
use crate::model::BlockKind;
use crate::search::doc_icon;
use crate::store::Entry;
use crate::editor::image::picture;
use crate::theme::{self, Theme};
use crate::trash::{empty_state, list_header_text, row_line, row_hover};
use crate::ui::{ROW_RADIUS, TipExt, icon, ui_text};
use gpui::{prelude::FluentBuilder, *};
use std::cell::RefCell;
use std::collections::{HashMap};
use std::rc::Rc;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HomeTab {
    #[default]
    Recent,
    Starred,
    #[cfg(any(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync")))]
    Shared,
}

pub(crate) fn personal_library_title() -> &'static str {
    #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
    if !crate::cloud_restore::local_only() { return crate::settings::tr("我的 iCloud", "My iCloud"); }
    #[cfg(all(target_family = "wasm", feature = "web-sync"))]
    { return if crate::browser_sync::cloud_connected() || crate::browser_sync::cloud_cached() { crate::settings::tr("我的 iCloud", "My iCloud") } else { crate::settings::tr("此浏览器","This browser") }; }
    #[cfg(all(target_os = "ios", feature = "cloudkit-sync"))]
    { return if unsafe { crate::ipad::fei_ios_is_phone() } { crate::settings::tr("我的 iPhone","On My iPhone") } else { crate::settings::tr("我的 iPad","On My iPad") }; }
    #[allow(unreachable_code)]
    crate::settings::tr("我的 Mac","On My Mac")
}

impl HomeTab {
    pub(crate) fn library_title(self) -> &'static str {
        match self {
            Self::Recent => personal_library_title(),
            Self::Starred => crate::settings::tr("收藏", "Favorites"),
            #[cfg(any(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync")))]
            Self::Shared => crate::settings::tr("共享", "Shared"),
        }
    }
}

/// The optional list columns (标题 is always shown).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Col {
    Modified,
    Created,
    Visited,
    Starred,
}

impl Col {
    fn label(self) -> &'static str {
        match self {
            Col::Modified => "修改时间",
            Col::Created => "创建时间",
            Col::Visited => "最近访问",
            Col::Starred => "收藏时间",
        }
    }
    /// The order this column sorts by (收藏时间 is not an order).
    fn sort(self) -> Option<HomeSort> {
        match self {
            Col::Modified => Some(HomeSort::Modified),
            Col::Created => Some(HomeSort::Created),
            Col::Visited => Some(HomeSort::Visited),
            Col::Starred => None,
        }
    }
}

/// 最近访问's columns (no 所有者); 显示设置 toggles them.
const RECENT_COLS: [Col; 3] = [Col::Modified, Col::Created, Col::Visited];
const STARRED_COLS: [Col; 4] = [Col::Modified, Col::Created, Col::Visited, Col::Starred];

/// Bounded document trees retain formatting without retaining a whole long document.
type EquationNumbers = HashMap<crate::model::BlockId, u32>;
/// `tables`: the 数据表 files the page shows (their rows drawn in the card), saved apart from the page.
struct ThumbContent { blocks: Vec<crate::model::Block>, eqnos: EquationNumbers, has_subpages: bool, tables: Vec<String> }
type Thumb = Rc<ThumbContent>;

/// The files of the 数据表 blocks in `blocks`, at any depth.
fn table_srcs(blocks: &[crate::model::Block], out: &mut Vec<String>) {
    for b in blocks {
        match &b.kind {
            BlockKind::DataTable(t) if !t.src.starts_with(crate::table::document::INLINE) => out.push(t.src.clone()),
            BlockKind::Table(t) => for cell in t.rows.iter().flatten() { table_srcs(&cell.blocks, out) },
            _ => {}
        }
        table_srcs(&b.children, out);
    }
}

/// When the files in `srcs` (relative to the library) last changed, as one number.
fn tables_time(srcs: &[String]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = rustc_hash::FxHasher::default();
    let root = crate::store::Store::active_dir();
    for s in srcs { std::fs::metadata(root.join(s)).and_then(|m| m.modified()).ok().hash(&mut h); }
    h.finish()
}

fn has_subpage_list(blocks: &[crate::model::Block]) -> bool {
    blocks.iter().any(|b| match &b.kind {
        BlockKind::SubPageList => true,
        BlockKind::Table(t) => t.rows.iter().any(|row| row.iter().any(|cell| has_subpage_list(&cell.blocks))),
        _ => has_subpage_list(&b.children),
    })
}

const COVER_FIELDS: usize = 5;
const COVER_RECORDS: usize = 8;

fn cover_table(grid: &[Vec<String>]) -> BlockKind {
    let cols = grid.first().map_or(0, |header| header.len().min(COVER_FIELDS));
    let rows = grid.iter().take(COVER_RECORDS + 1).map(|row| (0..cols).map(|c| {
        let text = row.get(c).map_or("", String::as_str);
        crate::model::TableCell { blocks: vec![crate::model::Block::text(text)], ..crate::model::TableCell::empty() }
    }).collect()).collect();
    BlockKind::Table(crate::model::Table { col_widths: vec![crate::model::Table::DEFAULT_WIDTH * 1.4; cols],
        header_rows: usize::from(cols > 0), header_col: false, rows, axes: Default::default(), caption: Default::default() })
}

/// A product database stores schema, rows and cells as separate blocks. Decode
/// the whole document before applying the thumbnail's ordinary block budget.
fn database_cover(doc: &crate::model::Document) -> Option<crate::model::Block> {
    use fdl_core::table;
    if !table::document::is_database(doc) { return None; }
    let grid = table::document::decode(doc).ok().and_then(|base| {
        let (t, v) = table::shown(&base, &table::TableRef::new(""))?;
        let rows = table::query::run(&base, t, v).records;
        Some(table::csv::export(&base, t, v, &rows[..rows.len().min(COVER_RECORDS)]))
    });
    Some(match grid {
        Some(grid) => crate::model::Block::new(cover_table(&grid), Default::default()),
        None => crate::model::Block::text(crate::settings::tr("无法读取此版本的数据表", "Unsupported database version")),
    })
}

fn thumb_blocks(blocks: &[crate::model::Block], budget: &mut usize, depth: usize, numbers: &EquationNumbers, eqnos: &mut EquationNumbers) -> Vec<crate::model::Block> {
    if depth > 8 { return vec![]; }
    let mut out = vec![];
    let mut sequence = 0;
    for b in blocks {
        if *budget == 0 { break; }
        *budget -= 1;
        let end = b.text.text.char_indices().nth(600).map_or(b.text.text.len(), |(i, _)| i);
        // A table owns its cell trees inside the kind, so bound those before cloning.
        let kind = match &b.kind {
            BlockKind::Table(t) => {
                let nr = t.rows.len().min(6); let nc = t.col_widths.len().min(6);
                let rows = t.rows.iter().take(nr).enumerate().map(|(r, row)| row.iter().take(nc).enumerate().map(|(c, cell)| {
                    crate::model::TableCell { blocks: thumb_blocks(&cell.blocks, budget, depth + 1, numbers, eqnos), bg: cell.bg.clone(), valign: cell.valign.clone(),
                        colspan: cell.colspan.min((nc - c) as u32), rowspan: cell.rowspan.min((nr - r) as u32) }
                }).collect()).collect();
                BlockKind::Table(crate::model::Table { col_widths: t.col_widths.iter().take(nc).copied().collect(), header_rows: t.header_rows.min(nr), header_col: t.header_col, rows, axes: Default::default(), caption: t.caption.clone() })
            }
            BlockKind::Image { src, width, height, .. } => {
                let mut kind = b.kind.clone();
                // Resolve missing dimensions once per cached thumbnail, not each frame.
                let dimensions = crate::store::image_path(src).and_then(|p| image::ImageReader::open(p).ok())
                    .and_then(|r| r.with_guessed_format().ok()).and_then(|r| r.into_dimensions().ok());
                let (iw, ih) = dimensions.map(|(w, h)| (w.max(1) as f32, h.max(1) as f32)).unwrap_or((690., 460.));
                let w = width.unwrap_or_else(|| height.map(|h| h * iw / ih).unwrap_or(iw)).max(1.);
                let h = height.unwrap_or(w * ih / iw).max(1.);
                // No wider than the page: a 1536 px picture would otherwise reserve its full height below a narrower drawing.
                let (w, h) = if w > 690. { (690., h * 690. / w) } else { (w, h) };
                if let BlockKind::Image { width, height, .. } = &mut kind { *width = Some(w); *height = Some(h); }
                kind
            }
            BlockKind::Raw { tag, .. } => BlockKind::Raw { tag: tag.clone(), xml: String::new() },
            // a 数据表 (a table file's card, or one in a page): its first rows and columns as a table, header first
            BlockKind::DataTable(r) => {
                let grid = if crate::DATATABLE || r.src.starts_with(crate::table::document::INLINE) { fdl_core::table::block_grid(&crate::store::Store::active_dir(), r) } else { vec![] };
                cover_table(&grid)
            }
            kind => kind.clone(),
        };
        let text = b.text.slice(0..end);
        let mut preview = crate::model::RichText::default();
        for (range, marks) in text.spans() {
            let mut marks = marks.clone();
            if marks.inline.as_ref().is_some_and(|i| i.equation().is_some()) {
                preview.push(&text.text[range], marks);
                continue;
            }
            let label = marks.inline.as_ref().map(|inline| match &inline.kind {
                crate::model::InlineKind::Equation(_) => unreachable!(),
                crate::model::InlineKind::File(file) => file.name.clone(),
                crate::model::InlineKind::Button(button) => button.text.clone(),
                crate::model::InlineKind::Reminder(reminder) => crate::editor::reminder::reminder_label(reminder, " "),
                crate::model::InlineKind::DocLink(doc) => display_title(&doc.title).to_string(),
                crate::model::InlineKind::Footnote(id) => format!("[{id}]"),
                crate::model::InlineKind::Other { tag } => tag.clone(),
            }).map(|label| label.chars().take(160).collect::<String>());
            if let Some(inline) = &marks.inline { match &inline.kind {
                crate::model::InlineKind::Equation(_) => {},
                crate::model::InlineKind::Button(_) => marks.bold = true,
                crate::model::InlineKind::DocLink(_) | crate::model::InlineKind::File(_) => marks.link = Some(String::new()),
                _ => {},
            } }
            marks.inline = None;
            preview.push(&text.text[range].replace('\u{fffc}', label.as_deref().unwrap_or("")), marks);
        }
        let mut copy = crate::model::Block::new(kind, preview);
        if let Some(n) = numbers.get(&b.id) { eqnos.insert(copy.id, *n); }
        if let BlockKind::Ordered { seq } = &mut copy.kind { sequence = seq.unwrap_or(sequence + 1); *seq = Some(sequence); } else { sequence = 0; }
        copy.bg = b.bg.clone(); copy.align = b.align;
        copy.children = thumb_blocks(&b.children, budget, depth + 1, numbers, eqnos);
        out.push(copy);
    }
    out
}

/// Home cards decode pictures at this share of the size they are drawn:
/// a card is small and glanced at, so a softer picture costs nothing.
const THUMB: f32 = 0.75;

/// Long edge drawn for a picture `w` wide with this width / height `ratio`.
fn thumb_long(w: f32, ratio: f32) -> f32 { (if ratio >= 1. { w } else { w / ratio }) * THUMB }

fn thumb_block(b: &crate::model::Block, depth: usize, inherited: Hsla, quote: bool, eqnos: &EquationNumbers) -> AnyElement {
    thumb_block_in(b, depth, inherited, quote, false, 0, eqnos)
}

fn thumb_block_in(b: &crate::model::Block, depth: usize, inherited: Hsla, quote: bool, cell: bool, list_depth: usize, eqnos: &EquationNumbers) -> AnyElement {
    let s = bs::SCALE;
    let metrics = bs::typography(&b.kind);
    let (font_size, line_height) = if cell && !matches!(b.kind, BlockKind::Heading { .. } | BlockKind::Code { .. }) { (14., 22.) } else { (metrics.size, metrics.line_height) };
    let done = matches!(b.kind, BlockKind::Todo { done: true });
    let color = if done { Theme::todo_done() } else { inherited };
    let mut node = div().w_full().min_w_0().flex_none().flex().flex_col()
        .text_size(px(font_size * s)).line_height(px(line_height * s)).text_color(color)
        .when(b.kind.has_text(), |d| d.min_h(px(line_height * s)));
    if let Some(bg) = b.bg.as_ref().and_then(|c| theme::block_bg(&c.0)) { node = node.rounded(px(6. * s)).bg(bs::display_fill(bg)); }
    match &b.kind {
        BlockKind::Image { src, width, height, caption, .. } => {
            let path = crate::store::image_path(src);
            let ratio = width.unwrap_or(690.).max(1.) / height.unwrap_or(460.).max(1.);
            node = match b.align { crate::model::Align::Left | crate::model::Align::Justify => node.items_start(), crate::model::Align::Center => node.items_center(), crate::model::Align::Right => node.items_end() };
            // Reserve the proportional height at the available width before loading.
            let media = div().relative().flex_none().w_full().max_w_full().overflow_hidden().when_some(*width, |d, w| d.w(px(w * s)))
                .map(|mut d| { d.style().aspect_ratio = Some(ratio); d });
            node = node.child(if let Some(path) = path {
                // The web demo fetches pictures on first use: an empty frame until then.
                if fdl_core::vfs::pending(&path) { media.into_any_element() } else {
                media.child(picture(&path, thumb_long(width.unwrap_or(690.).min(690.), ratio) * s).absolute().inset_0().size_full().min_w_0().min_h_0().rounded(px(bs::RADIUS * s)).object_fit(ObjectFit::Contain)).into_any_element() }
            } else {
                media.rounded(px(bs::RADIUS * s)).bg(bs::code_surface()).flex().items_center().justify_center().child(icon("image-broken", 24. * s, Theme::text_disabled())).into_any_element()
            });
            return node.when_some(caption.as_ref().filter(|c| !c.is_empty()), |d, caption| d.child(div().w_full().max_w_full().when_some(*width, |d, w| d.w(px(w * s))).mt(px(6. * s)).text_size(px(13. * s)).line_height(px(20. * s)).text_color(Theme::text_caption()).text_center().child(caption.clone()))).into_any_element();
        }
        BlockKind::Divider => return node.h(px(25. * s)).justify_center().child(div().h(px(s)).w_full().bg(Theme::line_divider())).into_any_element(),
        BlockKind::Grid => node = node.flex_row().gap(px(20. * s)),
        BlockKind::Column { .. } => node = node.flex_1(),
        BlockKind::Quote => node = node.relative().py(px(bs::QUOTE_PAD * s)).pl(px(bs::QUOTE_INSET * s))
            .child(div().absolute().left_0().top_0().bottom_0().w(px(bs::QUOTE_BAR * s)).rounded_full().bg(color)),
        BlockKind::Callout { emoji, bg, border, text_color, .. } => {
            let tc = text_color.as_ref().and_then(|c| theme::text_color(&c.0)).map(bs::display_ink).unwrap_or(color);
            let mut body = div().flex_1().min_w_0().flex().flex_col();
            if depth < 8 { for (i, child) in b.children.iter().enumerate() {
                let gap = if i == 0 { 0. } else { bs::gap(&b.children[i - 1].kind).1.max(bs::gap(&child.kind).0) };
                body = body.child(div().mt(px(gap * s)).child(thumb_block_in(child, depth + 1, tc, quote, cell, list_depth, eqnos)));
            } }
            let first_line = b.children.first().map(|b| bs::typography(&b.kind).line_height).unwrap_or(theme::BODY_LINE);
            let fill = bg.as_ref().and_then(|c| theme::callout_bg(&c.0)).unwrap_or(theme::c(theme::craft::O50));
            let rim = border.as_ref().and_then(|c| theme::callout_border(&c.0)).unwrap_or(theme::c(theme::craft::O200));
            return node.relative().p(px(bs::INSET * s)).rounded(px(bs::CALLOUT_RADIUS * s)).border(px(s)).border_color(rim).bg(fill)
                .child(div().flex().gap(px(bs::ICON_GAP * s)).child(div().size(px(bs::ICON * s)).mt(px((first_line - bs::ICON) / 2. * s)).text_size(px(20. * s)).line_height(px(22. * s)).flex_none().child(emoji.clone())).child(body)).into_any_element();
        }
        BlockKind::Code { lang, caption, wrap, .. } => {
            node = node.rounded(px(bs::RADIUS * s)).border(px(s)).border_color(Theme::line_border()).bg(bs::code_surface()).font_family(theme::MONO_FONT)
                .child(div().h(px(bs::CODE_HEADER * s)).pl(px(28. * s)).pr(px(8. * s)).rounded_t(px((bs::RADIUS - 1.) * s)).bg(bs::code_header()).flex().items_center().font_family(theme::ui_family()).text_size(px(13. * s)).text_color(Theme::text_caption()).child(caption.clone().unwrap_or_else(|| crate::settings::text("代码块").into())));
            let spans = crate::highlight::spans(lang, &b.text.text);
            let mut body = div().pt(px(14. * s)).pb(px(18. * s)).pr(px(20. * s)).flex().flex_col();
            let mut off = 0;
            for (i, line) in b.text.text.split('\n').enumerate() {
                let end = off + line.len();
                let mut cuts = vec![off, end];
                for (r, _, _) in &spans {
                    if r.start > off && r.start < end { cuts.push(r.start); }
                    if r.end > off && r.end < end { cuts.push(r.end); }
                }
                cuts.sort_unstable(); cuts.dedup();
                let runs = cuts.windows(2).map(|r| {
                    let h = spans.iter().find(|(h, _, _)| h.start <= r[0] && r[1] <= h.end);
                    let mut f = font(theme::MONO_FONT); if h.is_some_and(|(_, _, it)| *it) { f.style = FontStyle::Italic; }
                    TextRun { len: r[1] - r[0], font: f, color: h.map_or(Theme::text_code(), |(_, c, _)| *c), background_color: None, underline: None, strikethrough: None }
                }).collect::<Vec<_>>();
                body = body.child(div().flex().items_start()
                    .child(div().w(px(bs::CODE_GUTTER * s)).mr(px(bs::CODE_GAP * s)).flex_none().text_right().text_color(Theme::text_caption()).child((i + 1).to_string()))
                    .child(div().min_w_0().flex_1().overflow_hidden().when(!*wrap, |d| d.whitespace_nowrap()).child(if line.is_empty() { StyledText::new(" ") } else { StyledText::new(line.to_string()).with_runs(runs) })));
                off = end + 1;
            }
            return node.child(body).into_any_element();
        }
        BlockKind::Table(table) => {
            let widths: Vec<f32> = table.col_widths.iter().map(|w| w * s).collect();
            let mut table_el = crate::gpui_compat::grid_columns(div().grid(), widths.clone()).w(px(widths.iter().sum())).max_w_full();
            for (r, c, value) in table.cells() {
                let (rs, cs) = (value.rowspan as usize, value.colspan as usize);
                let header = r < table.header_rows || (table.header_col && c == 0);
                let mut col = div().min_w_0().flex().flex_col().row_start(r as i16 + 1).row_end((r + rs) as i16 + 1).col_start(c as i16 + 1).col_end((c + cs) as i16 + 1)
                    .p(px(8. * s)).border_r(px(s)).border_b(px(s)).when(r == 0, |d| d.border_t(px(s))).when(c == 0, |d| d.border_l(px(s))).border_color(bs::table_line())
                    .when(header, |d| d.bg(Theme::table_header())).when_some(value.bg.as_ref().and_then(|c| theme::block_bg(&c.0)), |d, c| d.bg(bs::display_fill(c)))
                    .map(|d| match value.valign.as_deref() { Some("middle") => d.justify_center(), Some("bottom") => d.justify_end(), _ => d });
                for (i, child) in value.blocks.iter().enumerate() {
                    let gap = if i == 0 { 0. } else { bs::gap(&value.blocks[i - 1].kind).1.min(6.).max(bs::gap(&child.kind).0.min(8.)) };
                    col = col.child(div().mt(px(gap * s)).child(thumb_block_in(child, depth + 1, color, quote, true, 0, eqnos)));
                }
                table_el = table_el.child(col);
            }
            return node.child(table_el).into_any_element();
        }
        BlockKind::File(f) => return node.p(px(12. * s)).rounded(px(bs::RADIUS * s)).border(px(s)).border_color(Theme::line_border()).bg(bs::code_surface()).flex_row().items_center().gap(px(12. * s))
            .child(icon("file-text", 30. * s, Theme::icon())).child(div().flex_1().min_w_0().text_size(px(15. * s)).font_weight(FontWeight::MEDIUM).child(f.name.clone())).into_any_element(),
        BlockKind::Countdown(c) => {
            let left = c.remaining(crate::time::now_ms());
            let color = u32::from_str_radix(c.color.trim_start_matches('#'), 16).map(theme::c).unwrap_or(Theme::primary_500());
            let mut ink = bs::display_ink(color); ink.l = ink.l.min(0.38);
            let mut row = div().flex().justify_center().gap(px(16. * s));
            for (i, value) in [left / 86400, left / 3600 % 24, left / 60 % 60, left % 60].into_iter().enumerate() {
                row = row.child(div().flex().flex_col().items_center().child(div().size(px(52. * s)).rounded(px(8. * s)).bg(bs::highlight(color)).flex().items_center().justify_center().font_family(theme::MONO_FONT).font_weight(FontWeight::MEDIUM).text_size(px(26. * s)).text_color(ink).child(format!("{value:02}")))
                    .child(div().mt(px(4. * s)).text_size(px(14. * s)).line_height(px(20. * s)).text_color(Theme::text_caption()).child([crate::settings::text("天"), crate::settings::text("时"), crate::settings::text("分"), crate::settings::text("秒")][i])));
            }
            return node.py(px(18. * s)).rounded(px(bs::RADIUS * s)).border(px(s)).border_color(Theme::line_border()).bg(bs::code_surface()).child(row).into_any_element();
        }
        BlockKind::SubPageList => {
            node = node.p(px(8. * s)).rounded(px(bs::RADIUS * s)).border(px(s)).border_color(Theme::line_border()).bg(Theme::bg_overlay());
            if b.children.is_empty() { return node.h(px(96. * s)).justify_center().text_center().text_color(Theme::text_caption()).child(crate::settings::text("目录下暂无子页面")).into_any_element(); }
            for child in &b.children { node = node.child(div().py(px(9. * s)).px(px(6. * s)).flex().items_start().gap(px(6. * s)).child(icon("doc", 16. * s, Theme::icon())).child(div().flex_1().min_w_0().font_weight(FontWeight::MEDIUM).child(child.text.text.clone()))); }
            return node.into_any_element();
        }
        // a 画板 block: its board fit into the block's box (painters cached by board version)
        BlockKind::Board(bd) => {
            let board = bd.clone();
            return node.h(px(bd.height * s)).rounded(px(8. * s)).border(px(s)).border_color(Theme::line_border()).bg(crate::board::render::canvas_color(bd)).overflow_hidden()
                .child(canvas(|_, _, _| {}, move |bounds, _, window, cx| crate::board::render::paint_card(&board, bounds, window, cx)).size_full()).into_any_element();
        }
        BlockKind::Raw { tag, .. } => return node.p(px(8. * s)).rounded(px(8. * s)).bg(Theme::bg_overlay()).text_color(Theme::text_caption()).child(crate::localized_format!("<{tag}> 已保留的内容", "<{tag}> Preserved content")).into_any_element(),
        _ => {}
    }
    if b.kind.has_text() {
        let runs = b.text.runs.iter().map(|r| {
            let mut f = font(if r.marks.code { theme::MONO_FONT } else { theme::ui_family() });
            f.weight = if r.marks.bold { FontWeight::BOLD } else { bs::weight(&b.kind) };
            if r.marks.italic || quote { f.style = FontStyle::Italic; }
            let mut ink = if r.marks.link.is_some() { Theme::link() } else { r.marks.text_color.as_ref().and_then(|c| theme::text_color(&c.0)).map(bs::display_ink).unwrap_or(color) };
            if done { ink.a = 0.5; }
            let mark = r.marks.bg_color.as_ref().and_then(|c| theme::bg_color(&c.0)).map(bs::highlight);
            TextRun { len: r.len, font: f, color: mark.map_or(ink, |bg| crate::editor_theme::marked_text(ink, &r.marks, bg)),
                background_color: mark.or_else(|| r.marks.code.then(bs::code_surface)),
                underline: (r.marks.underline || r.marks.link.is_some()).then_some(UnderlineStyle { thickness: px(s), color: None, wavy: false }),
                strikethrough: (r.marks.strike || done).then_some(StrikethroughStyle { thickness: px(s), color: None }) }
        }).collect::<Vec<_>>();
        let marker = match b.kind {
            BlockKind::Bullet { dash: true } => Some(div().w(px(24. * s)).h(px(line_height * s)).pl(px(4. * s)).flex_none().flex().items_center().child(div().w(px(6. * s)).h(px(s)).bg(Theme::text_caption())).into_any_element()),
            BlockKind::Bullet { dash: false } => Some(div().w(px(24. * s)).h(px(line_height * s)).pl(px(4. * s)).flex_none().flex().items_center().child(match list_depth % 3 {
                0 => div().size(px(5.5 * s)).rounded_full().bg(Theme::text_caption()),
                1 => div().size(px(5.5 * s)).rounded_full().border(px(s)).border_color(Theme::text_caption()),
                _ => div().size(px(5. * s)).bg(Theme::text_caption()),
            }).into_any_element()),
            BlockKind::Ordered { seq } => Some(div().min_w(px(18. * s)).mr(px(6. * s)).flex_none().text_color(Theme::text_caption()).child(crate::editor::core::ordered_marker(seq.unwrap_or(1), list_depth)).into_any_element()),
            BlockKind::Todo { done } => Some(div().w(px(24. * s)).h(px(line_height * s)).flex_none().flex().items_center().child(div().size(px(16. * s)).rounded(px(4. * s)).border(px(s)).border_color(if done { Theme::primary_500() } else { Theme::text_disabled() }).bg(if done { Theme::primary_500() } else { Theme::bg_body() }).flex().items_center().justify_center().when(done, |d| d.child(icon("todo-check", 12. * s, gpui::white())))).into_any_element()),
            _ => None,
        };
        let text = if b.text.runs.iter().any(|r| r.marks.inline.as_ref().is_some_and(|i| i.equation().is_some())) {
            text_preview::PreviewText { text: b.text.clone(), runs, size: font_size * s, line_height: line_height * s, align: b.align, eq_counter: eqnos.get(&b.id).copied().unwrap_or(0) }.into_any_element()
        } else { StyledText::new(b.text.text.clone()).with_runs(runs).into_any_element() };
        node = node.child(div().flex().items_start().children(marker).child(div().min_w_0().flex_1().map(|d| match b.align { crate::model::Align::Center => d.text_center(), crate::model::Align::Right => d.text_right(), _ => d }).child(text)));
    }
    if depth < 8 { for (i, child) in b.children.iter().enumerate() {
        let nested = b.kind.nests();
        let gap = if i == 0 { if nested { 8. } else { 0. } } else { bs::gap(&b.children[i - 1].kind).1.max(bs::gap(&child.kind).0) };
        node = node.child(div().min_w_0().when(!matches!(b.kind, BlockKind::Grid), |d| d.mt(px(gap * s)))
            .when(nested, |d| d.pl(px(25. * s)))
            .when(matches!(b.kind, BlockKind::Grid), |d| d.flex().w_0().map(|mut d| { d.style().flex_grow = Some(match child.kind { BlockKind::Column { ratio } => ratio, _ => 1. }); d }))
            .child(thumb_block_in(child, depth + 1, color, quote || matches!(b.kind, BlockKind::Quote), cell, list_depth + usize::from(nested), eqnos)));
    } }
    node.into_any_element()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SortDir { Asc, Desc }
impl SortDir {
    fn key(self) -> &'static str { match self { Self::Asc => "asc", Self::Desc => "desc" } }
    fn of(key: &str) -> Self { if key == "asc" { Self::Asc } else { Self::Desc } }
    fn flip(self) -> Self { match self { Self::Asc => Self::Desc, Self::Desc => Self::Asc } }
    fn label(self) -> &'static str { crate::settings::tr(if self == Self::Asc { "升序" } else { "降序" }, if self == Self::Asc { "Ascending" } else { "Descending" }) }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HomeSort { Manual, Visited, Modified, Created, Title, Kind }
impl HomeSort {
    fn key(self) -> &'static str { match self { Self::Manual => "manual", Self::Visited => "visited", Self::Modified => "modified", Self::Created => "created", Self::Kind => "kind", Self::Title => "title" } }
    fn of(key: &str) -> Self { match key { "manual" => Self::Manual, "modified" => Self::Modified, "created" => Self::Created, "kind" => Self::Kind, "title" => Self::Title, _ => Self::Visited } }
}
impl HomeSort {
    fn label(self) -> &'static str {
        match self {
            Self::Manual => crate::settings::tr("手动排序", "Manual order"),
            Self::Visited => "最近访问时间",
            Self::Modified => "最近修改时间",
            Self::Created => "创建时间",
            Self::Title => "标题", Self::Kind => crate::settings::tr("类型","Kind"),
        }
    }
    /// The direction a column sorts by the first time it is picked.
    fn default_dir(self) -> SortDir { if matches!(self,Self::Title | Self::Kind) { SortDir::Asc } else { SortDir::Desc } }
    /// 手动排序 has no direction; the others do.
    fn directional(self) -> bool { self != Self::Manual }
}

pub struct Home {
    pub(crate) favorites_expanded: bool,
    pub(crate) favorite_positions: std::collections::HashMap<String, crate::sidebar_drag::Spring<1>>,
    pub(crate) favorite_frame: Option<web_time::Instant>,
    #[cfg(any(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync")))]
    pub(crate) shared_origin: usize,
    pub tab: HomeTab,
    pub grid: bool,
    grid_scroll: UniformListScrollHandle,
    list_scroll: ScrollHandle,
    /// A folder's page has its own scroll positions, so 主页 keeps its place.
    pub(crate) folder_grid_scroll: UniformListScrollHandle,
    pub(crate) folder_list_scroll: ScrollHandle,
    grid_scrollbar: Rc<crate::design::ScrollBar>,
    list_scrollbar: Rc<crate::design::ScrollBar>,
    /// The 搜索 dialog's results (`search.rs`).
    sort: HomeSort,
    favorites_sort: HomeSort,
    favorites_sort_dir: SortDir,
    #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
    shared_sort: Option<HomeSort>,
    #[cfg(any(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync")))]
    shared_sort_dir: SortDir,
    sort_dir: SortDir,
    #[cfg(all(target_family = "wasm", feature = "web-sync"))]
    shared_sort: HomeSort,
    folders_first: bool,
    favorites_folders_first: bool,
    shared_folders_first: bool,
    /// The header's 显示 menu (view and sort) is open.
    pub sort_menu: bool,
    thumbs: RefCell<HashMap<String, (u64, Thumb, web_time::Instant)>>,
    /// Last-frame bounds of the controls the popovers hang from.
    anchors: Rc<RefCell<HashMap<&'static str, Bounds<Pixels>>>>,
    /// Folder cards and dragging into them (`home_folder.rs`).
    pub(crate) folders: crate::folder_card::HomeFolders,
    /// The level last shown, kept while the entries (`Level::key`: their
    /// `generation`) and the order stay as they were:
    /// copying and sorting a folder of 3,000 notes took most of a frame.
    level: RefCell<Option<Level>>,
    /// The list row under the pointer (its element id), so the hairlines on
    /// both sides of it hide (`ui::row_line`); the trash list shares it.
    pub(crate) list_hover: Option<SharedString>,
}

struct Level { key: u64, parent: Option<String>, order: Order, entries: Rc<Vec<Entry>> }

impl Default for Home {
    fn default() -> Self {
        Home {
            favorite_positions: Default::default(), favorite_frame: None,
            favorites_expanded: false,
            #[cfg(any(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync")))]
            shared_origin: 0,
            tab: HomeTab::Recent,
            grid: true,
            grid_scroll: Default::default(),
            list_scroll: Default::default(),
            folder_grid_scroll: Default::default(),
            folder_list_scroll: Default::default(),
            // both run down to the window's bottom corner
            grid_scrollbar: Rc::new(crate::design::ScrollBar::corners(0., crate::design::scroll::WINDOW_R)),
            list_scrollbar: Rc::new(crate::design::ScrollBar::corners(0., crate::design::scroll::WINDOW_R)),
            // Manual: the sidebar's order (`Meta::place`), so both lists read the same.
            sort: HomeSort::Manual,
            favorites_sort: HomeSort::Modified,
            favorites_sort_dir: SortDir::Desc,
            #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
            shared_sort: None,
            #[cfg(any(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync")))]
            shared_sort_dir: SortDir::Desc,
            sort_dir: SortDir::Desc,
            #[cfg(all(target_family = "wasm", feature = "web-sync"))]
            shared_sort: HomeSort::Modified,
            folders_first: false,
            favorites_folders_first: false,
            shared_folders_first: false,
            sort_menu: false,
            thumbs: Default::default(),
            anchors: Default::default(),
            folders: Default::default(),
            level: Default::default(),
            list_hover: None,
        }
    }
}

impl Home {
    #[cfg(any(target_os = "ios", all(target_os = "macos", feature = "cloudkit-sync")))]
    pub(crate) fn inherit_list_order(&mut self, source: &Self) {
        self.sort = source.sort;
        self.favorites_sort = source.favorites_sort;
        self.favorites_sort_dir = source.favorites_sort_dir;
        self.shared_sort = source.shared_sort;
        self.shared_sort_dir = source.shared_sort_dir;
        self.folders_first = source.folders_first;
        self.favorites_folders_first = source.favorites_folders_first;
        self.shared_folders_first = source.shared_folders_first;
        self.sort_dir = source.sort_dir;
    }

    pub(crate) fn order_rule(&self) -> Order {
        Order { field: self.sort, dir: self.sort_dir, folders_first: self.folders_first }
    }

    #[cfg(all(target_family = "wasm", feature = "web-sync"))]
    pub(crate) fn invalidate_thumbs(&self) { self.thumbs.borrow_mut().clear(); }
    /// Tracks the hovered list row; true when it changed.
    pub(crate) fn hover_row(&mut self, key: &SharedString, on: bool) -> bool {
        let was = self.list_hover.clone();
        if on { self.list_hover = Some(key.clone()) } else if self.list_hover.as_ref() == Some(key) { self.list_hover = None }
        was != self.list_hover
    }

    pub(crate) fn anchor(&self, key: &str) -> Option<Bounds<Pixels>> {
        self.anchors.borrow().get(key).copied()
    }

    /// Records the element's bounds under `key` each frame.
    pub(crate) fn track(&self, key: &'static str) -> impl IntoElement {
        let rec = self.anchors.clone();
        canvas(move |b, _, _| {
            rec.borrow_mut().insert(key, b);
        }, |_, _, _, _| {})
        .absolute()
        .inset_0()
    }

    /// Tracks a submenu trigger within the scrolled part of its parent menu.
    #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
    pub(crate) fn track_visible(&self, key: &'static str) -> impl IntoElement {
        let anchors = self.anchors.clone();
        canvas(move |bounds, window, _| {
            let bounds = bounds.intersect(&window.content_mask().bounds);
            if anchors.borrow_mut().insert(key, bounds) != Some(bounds) {
                window.request_animation_frame();
            }
        }, |_, _, _, _| {}).absolute().inset_0()
    }

    pub(crate) fn shared(&self) -> bool {
        #[cfg(any(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync")))]
        { self.tab == HomeTab::Shared }
        #[cfg(not(any(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync"))))]
        { false }
    }

    fn current_folders_first(&self) -> bool {
        if self.shared() { self.shared_folders_first }
        else if self.tab == HomeTab::Starred { self.favorites_folders_first }
        else { self.folders_first }
    }

    fn toggle_current_folders_first(&mut self) {
        let setting = if self.shared() { &mut self.shared_folders_first }
            else if self.tab == HomeTab::Starred { &mut self.favorites_folders_first }
            else { &mut self.folders_first };
        *setting = !*setting;
    }

    fn order(&self) -> HomeSort {
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        if self.shared() { return self.shared_sort; }
        if self.tab == HomeTab::Starred { return self.favorites_sort; }
        self.sort
    }

    fn direction(&self) -> SortDir {
        #[cfg(any(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync")))]
        if self.shared() { return self.shared_sort_dir; }
        if self.tab == HomeTab::Starred { self.favorites_sort_dir } else { self.sort_dir }
    }

    fn set_direction(&mut self, dir: SortDir) {
        #[cfg(any(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync")))]
        if self.shared() { self.shared_sort_dir = dir; return; }
        if self.tab == HomeTab::Starred { self.favorites_sort_dir = dir; } else { self.sort_dir = dir; }
    }

    fn cols(&self) -> Vec<Col> {
        match self.tab {
            HomeTab::Recent => RECENT_COLS.to_vec(),
            HomeTab::Starred => STARRED_COLS.to_vec(),
            #[cfg(any(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync")))]
            HomeTab::Shared => RECENT_COLS.to_vec(),
        }
    }

    fn sort_col(order: HomeSort) -> Col {
        match order {
            HomeSort::Visited => Col::Visited,
            HomeSort::Modified => Col::Modified,
            HomeSort::Created => Col::Created,
            HomeSort::Kind | HomeSort::Title | HomeSort::Manual => Col::Visited,
        }
    }
}

/// The arrow on a sorted column: down for 降序, up for 升序. A chevron turned
/// over, rather than a second icon, so both directions share one glyph.
fn sort_glyph(dir: SortDir, size: f32) -> Svg {
    let g = icon("chevron-down", size, Theme::icon());
    if dir == SortDir::Asc { g.with_transformation(Transformation::rotate(radians(std::f32::consts::PI))) } else { g }
}

/// Sort 主页 and a folder's page. 手动排序 is the sidebar's order; the
/// automatic ones never write it, and fall back to it (then the id) for equal
/// values, so equal pages keep the order the user arranged by hand.
pub(crate) fn sort_entries(v: &mut [Entry], order: Order) {
    v.sort_by(|a, b| order.cmp(a, b));
}

/// How pages are ordered, as one value: 主页's setting, used there and by the
/// sidebar's tree so both lists always agree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Order {
    pub field: HomeSort,
    pub dir: SortDir,
    pub folders_first: bool,
}

impl Order {
    pub(crate) fn cmp(&self, a: &Entry, b: &Entry) -> std::cmp::Ordering {
        // 多个顶层文件夹: their rows keep folders.json's order; only what is in a top-level folder is sorted.
        let row = |e: &Entry| crate::shared_store::top_of_row(&e.id).is_some();
        if row(a) || row(b) {
            return row(b).cmp(&row(a)).then_with(|| (a.meta.place(), &a.id).cmp(&(b.meta.place(), &b.id)));
        }
        if self.field == HomeSort::Manual {
            return (a.meta.place(), &a.id).cmp(&(b.meta.place(), &b.id));
        }
        let asc = |o: std::cmp::Ordering| if self.dir == SortDir::Asc { o } else { o.reverse() };
        let order = match self.field {
            HomeSort::Kind => asc(kind_class(a).cmp(&kind_class(b)).then_with(||fdl_core::natural::cmp(&a.title,&b.title))),
            HomeSort::Title => asc(fdl_core::natural::cmp(&a.title,&b.title)),
            HomeSort::Visited => asc(visited(a).cmp(&visited(b))),
            HomeSort::Modified => asc(a.meta.modified.cmp(&b.meta.modified)),
            HomeSort::Created => asc(a.meta.created.cmp(&b.meta.created)),
            HomeSort::Manual => std::cmp::Ordering::Equal,
        };
        let group = if self.folders_first { b.meta.folder.is_some().cmp(&a.meta.folder.is_some()) } else { std::cmp::Ordering::Equal };
        group.then(order).then_with(|| a.meta.place().cmp(&b.meta.place())).then_with(|| a.id.cmp(&b.id))
    }
}

fn kind_class(e: &Entry) -> u8 {
    use crate::store::DocKind;
    if e.meta.folder.is_some() { return 0 }
    match e.meta.kind { DocKind::Doc => if e.meta.markdown { 2 } else { 1 }, DocKind::Board => 3, DocKind::Table => 4 }
}

fn visited(e: &Entry) -> u64 {
    if e.meta.opened > 0 { e.meta.opened } else { e.meta.modified }
}

fn cell_text(e: &Entry, c: Col) -> String {
    let time = match c {
        Col::Modified => e.meta.modified,
        Col::Created => e.meta.created,
        Col::Visited => visited(e),
        Col::Starred => e.meta.starred,
    };
    if time == 0 && crate::web_shared_route(&e.id) { "—".into() } else { crate::ui::format_visit(time) }
}

/// The title column grows three times as fast as the others.
fn weight3(mut d: Div) -> Div {
    d.style().flex_grow = Some(3.);
    d
}

/// A document's icon: its emoji, or the monochrome page glyph.
fn entry_icon(e: &Entry, mark_shared: bool, cx: &App) -> AnyElement {
    if let Some(glyph) = crate::sidebar::folder_glyph(e, false, mark_shared, cx) { return icon(glyph, 22., Theme::icon()).mr(px(13.)).into_any_element(); }
    match &e.icon {
        _ if e.meta.named_by_file() => crate::search::doc_icon_named(crate::search::file_glyph(&e.meta)).mr(px(12.)).into_any_element(),
        Some(em) => div().size(px(24.)).mr(px(12.)).flex_none().flex().items_center().justify_center().text_size(px(18.)).child(em.clone()).into_any_element(),
        None => doc_icon().mr(px(12.)).into_any_element(),
    }
}

impl Workspace {
    /// In 批量管理 a click checks or unchecks; otherwise it opens.
    pub(crate) fn home_click(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        if id.starts_with("collection-") { self.sharing.collection = Some(id.into()); cx.notify(); return; }
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        if self.shared_batch() && self.shared_list_room(id, cx).is_some_and(|room| room.scope.folder) { return; }
        if self.batch.is_some() { self.toggle_check(id, cx); cx.notify(); return; }
        if self.is_shared() && self.view == crate::app::View::Folder { self.open(id, window, cx); return; }
        #[cfg(all(target_os = "macos", feature = "cloudkit-sync"))]
        if matches!(self.view, crate::app::View::Home | crate::app::View::Folder) && !self.is_shared()
            && (self.view == crate::app::View::Folder || self.home.tab == HomeTab::Recent)
            && self.open_personal_sidebar_item(id, crate::sidebar::SidebarSection::Personal, window, cx) { return; }
        #[cfg(all(target_os = "macos", feature = "cloudkit-sync"))]
        if self.home.tab == HomeTab::Shared && let Some(room) = self.shared_list_room(id, cx) {
            self.navigate_shared_sidebar(room, crate::sidebar::SidebarEntry::new(crate::sidebar::SidebarSection::Shared, id), window, cx);
            return;
        }
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        if let Some(room) = self.shared_list_room(id, cx) { self.open_shared_note(&room, window, cx); return; }
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        if self.home.tab == HomeTab::Starred
            && let Some(room) = self.shared_child_room(id, cx) {
            self.open_shared_item_interactive(room, id.into(), None, window, cx);
            return;
        }
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        if self.home.tab == HomeTab::Shared {
            return;
        }
        if self.batch.is_none() { return self.open(id, window, cx) }
        if !self.toggle_check(id, cx) {
            self.show_toast_kind(crate::ui::ToastKind::Error, &crate::localized_format!("一次最多选择 {} 项", "Select up to {} items at a time", crate::sidebar::BATCH_LIMIT), cx);
        }
        cx.notify();
    }

    /// The row's / card's checkbox while 批量管理 is on.
    pub(crate) fn home_check(&self, e: &Entry) -> Option<crate::design::Checkbox> {
        use crate::sidebar::{BATCH_LIMIT, Check, checkbox};
        let sel = self.batch.as_ref()?;
        if self.shared_batch() && e.meta.folder.is_some() { return None; }
        if !self.web_batch_eligible(e) { return None; }
        let on = sel.contains(&e.id);
        Some(checkbox(if on { Check::On } else { Check::Off }, !on && sel.len() >= BATCH_LIMIT))
    }

    pub(crate) fn home_entries(&self, cx: &App) -> Rc<Vec<Entry>> {
        let _ = cx;
        match self.home.tab {
            // 我的文档 is the library's top level.
            HomeTab::Recent => self.home_level_entries(None),
            #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
            HomeTab::Shared => {
                let rows=self.filtered_shared_entries(cx);
                Rc::new(self.sorted_shared_entries(rows))
            },
            #[cfg(all(target_family = "wasm", feature = "web-sync"))]
            HomeTab::Shared => {
                let mut roots:Vec<_> = self.scope_sidebar_entries(cx).into_iter().filter(|e|e.meta.parent.is_none()).collect();
                let order=self.shared_sidebar_order(&roots);
                sort_entries(&mut roots,order);
                Rc::new(roots)
            },
            HomeTab::Starred => Rc::new(self.sorted_favorites(cx)),
        }
    }

    #[cfg(any(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync")))]
    pub(crate) fn shared_sidebar_order(&self, entries:&[Entry]) -> Order {
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        let field=self.home.shared_sort.unwrap_or_else(|| if entries.iter().any(|e|e.meta.parent.is_none() && e.meta.place().0) {HomeSort::Manual} else {HomeSort::Modified});
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        let field={ let _=entries; self.home.shared_sort };
        Order { field,dir:self.home.shared_sort_dir,folders_first:self.home.shared_folders_first }
    }
    #[cfg(any(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync")))]
    pub(crate) fn scope_sidebar_entries(&self,cx:&App)->Vec<Entry> {
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        let mut rows=self.shared_sidebar_entries(cx);
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        let mut rows={ let _=cx; crate::browser_sync::shared_entries() };
        if self.home.shared_origin == 0 { return rows; }
        let tree=crate::tree::Tree::new(&rows);
        let retained:std::collections::HashSet<_>=rows.iter().filter(|e|e.meta.parent.is_none()).filter(|e| {
            #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
            let owned=self.shared_list_room(&e.id,cx).map(|r|r.scope.owner.is_none());
            #[cfg(all(target_family = "wasm", feature = "web-sync"))]
            let owned=crate::browser_shared::route_scope(&e.id).map(|s|s.owned);
            owned==Some(self.home.shared_origin==1)
        }).flat_map(|e|tree.subtree(&e.id)).collect();
        rows.retain(|e|retained.contains(&e.id));
        rows
    }

    pub(crate) fn sorted_favorites(&self, cx:&App) -> Vec<Entry> {
        let _ = cx;
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        let entries = crate::browser_shared::dedup_owned_shortcuts(self.entries.iter()
                    .filter(|e| e.meta.starred > 0)
                    .cloned().collect());
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        let entries = self.favorite_entries(cx);
        #[cfg(not(any(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync"))))]
        let entries = self.entries.iter().filter(|e| e.meta.starred > 0).cloned().collect();
        let mut entries:Vec<Entry> = entries;
        sort_entries(&mut entries,Order { field:self.home.favorites_sort,dir:self.home.favorites_sort_dir,folders_first:self.home.favorites_folders_first });
        entries
    }

    #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
    pub(crate) fn filtered_shared_entries(&self,cx:&App)->Vec<Entry> {
                let mut rows=self.shared_collection_entries(cx);
                if self.sharing.collection.is_none() && self.home.shared_origin != 0 {
                    rows.retain(|e|self.shared_list_room(&e.id,cx).is_some_and(|r|if self.home.shared_origin == 1 { r.scope.owner.is_none() } else { r.scope.owner.is_some() }));
                }
        rows
    }
    #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
    pub(crate) fn favorite_entries(&self, cx: &App) -> Vec<Entry> {
        let mut ids = std::collections::HashSet::new();
        self.shared_sidebar_entries(cx).into_iter().chain(self.personal_navigation_entries(cx))
            .filter(|entry| entry.meta.starred > 0 && ids.insert(entry.id.clone())).collect()
    }

    #[cfg(target_os = "ios")]
    pub(crate) fn mobile_home_sort_key(&self) -> &'static str { self.home.order().key() }

    #[cfg(target_os = "ios")]
    pub(crate) fn folder_priority(&self) -> bool { self.home.current_folders_first() }

    #[cfg(target_os = "ios")]
    pub(crate) fn toggle_folder_priority(&mut self, cx: &mut Context<Self>) {
        self.home.toggle_current_folders_first();
        self.save_home();
        cx.notify();
    }

    #[cfg(target_os = "ios")]
    pub(crate) fn mobile_sort(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        let sort = HomeSort::of(key);
        if self.home.shared() { self.home.shared_sort = Some(sort); cx.notify(); return true; }
        if sort == HomeSort::Manual && !self.prepare_home_manual_order(cx) { return false; }
        self.home.sort = sort;
        self.save_home();
        cx.notify();
        true
    }

    /// One level of the tree as 主页 shows it (a folder's page uses it too).
    /// Cards show no body, links or reminders: the entries come without them (`tree::face`).
    pub(crate) fn home_level_entries(&self, parent: Option<&str>) -> Rc<Vec<Entry>> {
        #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
        let order = Order { field: self.home.order(), dir: self.home.direction(), folders_first: self.home.current_folders_first() };
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        let (shared, order) = if parent.is_some_and(crate::web_shared_route) {
            (true, self.shared_sidebar_order(&self.entries))
        } else { (false, self.home.order_rule()) };
        let key = self.entries.generation();
        let mut level = self.home.level.borrow_mut();
        if let Some(l) = level.as_ref().filter(|l| l.key == key && l.order == order && l.parent.as_deref() == parent) { return l.entries.clone(); }
        // A folder's 正文 is the folder's own card, not one inside it.
        let notes: std::collections::HashSet<&str> = self.entries.iter().filter_map(|e| e.note.as_deref()).collect();
        let entries = self.entries.iter().filter(|e| e.meta.parent.as_deref() == parent && !notes.contains(e.id.as_str())
            && (parent.is_some() || !crate::web_shared_route(&e.id))).map(crate::tree::face).collect();
        let mut entries = if self.is_shared() && parent.is_some() { Self::shared_folder_order(entries) } else {
            #[cfg(all(target_family = "wasm", feature = "web-sync"))]
            if shared && parent.is_some_and(|id| !crate::browser_sync::is_collection(id)) {
                Self::shared_folder_order(entries)
            } else {
                let mut entries = entries;
                sort_entries(&mut entries, order);
                entries
            }
            #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
            self.sorted_entries(entries)
        };
        entries.sort_by_key(|entry| !entry.meta.pinned);
        let entries = Rc::new(entries);
        *level = Some(Level { key, parent: parent.map(str::to_string), order, entries: entries.clone() });
        entries
    }

    pub(crate) fn shared_folder_order(mut entries: Vec<Entry>) -> Vec<Entry> {
        entries.sort_by_cached_key(|entry| { let (rank, id) = crate::tree::shared_rank_key(entry); (rank.into_owned(), id.to_owned()) });
        entries
    }

    pub(crate) fn prepare_home_manual_order(&mut self, cx: &mut Context<Self>) -> bool {
        if self.tree_writes_pending() { return false; }
        let previous = self.store.track_file_changes();
        match self.store.initialize_manual_order() {
            Err(e) => { self.show_toast_kind(crate::ui::ToastKind::Error, &e.to_string(), cx); return false; }
            // Already in order: nothing written, the rows stand.
            Ok(false) => return true,
            Ok(true) => self.entries.set(self.store.list()),
        }
        self.remember_files(previous, crate::settings::tr("初始化手动排序", "Initialize manual order"));
        true
    }

    pub(crate) fn manual_home_sort(&self) -> bool { self.home.order() == HomeSort::Manual && self.home.tab == HomeTab::Recent }

    #[cfg(target_os = "ios")]
    pub(crate) fn sorted_entries_with_rule(&self, entries: Vec<Entry>, rule: &str) -> Vec<Entry> {
        self.sorted_entries_by(entries, HomeSort::of(rule))
    }

    /// Mix folders and documents unless the user explicitly groups folders first.
    pub(crate) fn sorted_entries(&self, v: Vec<Entry>) -> Vec<Entry> {
        self.sorted_entries_by(v, self.home.order())
    }

    #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
    fn shared_order(&self, entries: &[Entry]) -> HomeSort {
        self.home.shared_sort.unwrap_or_else(|| {
            if entries.iter().any(|entry| entry.meta.place().0) { HomeSort::Manual } else { HomeSort::Modified }
        })
    }

    #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
    pub(crate) fn sorted_shared_entries(&self, entries: Vec<Entry>) -> Vec<Entry> {
        let order = self.shared_order(&entries);
        self.sorted_entries_by(entries, order)
    }

    fn active_library_order(&self, cx: &App) -> HomeSort {
        #[cfg(all(target_os = "macos", feature = "cloudkit-sync"))]
        if self.home.shared() {
            return self.home.shared_sort.unwrap_or_else(|| self.shared_order(&self.filtered_shared_entries(cx)));
        }
        let _ = cx;
        self.home.order()
    }

    fn displayed_order(&self, entries: &[Entry]) -> HomeSort {
        if self.view == crate::app::View::Folder && self.is_shared() { return HomeSort::Manual; }
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        if self.home.shared() { return self.shared_order(entries); }
        let _ = entries;
        self.home.order()
    }

    /// A list header: clicking it sorts by that column; clicking the sorted
    /// one flips the direction. Headers without an order are not clickable.
    fn home_sort_head(&self, id: SharedString, label: &'static str, sorted: bool, on: Option<HomeSort>, cx: &mut Context<Self>) -> Stateful<Div> {
        let dir = self.home.direction();
        div()
            .id(id)
            .relative()
            .px(px(4.))
            .flex()
            .items_center()
            .gap(px(4.))
            .rounded(px(ROW_RADIUS))
            .text_size(px(13.))
            .line_height(px(24.))
            .text_color(if sorted { Theme::text() } else { list_header_text() })
            .when(sorted, |d| d.font_weight(FontWeight::SEMIBOLD))
            .when(on.is_some(), |d| d.cursor_pointer().hover(|s| s.bg(Theme::fill_hover())))
            .child(crate::settings::label(label))
            .when(sorted, |d| d.child(sort_glyph(dir, 12.)))
            .when_some(on, |d, field| d.on_click(cx.listener(move |w, _, _, cx| w.home_sort_by(field, cx))))
    }

    /// Pick a sort field. Picking the current one flips 升序 / 降序; picking
    /// 手动排序 freezes the order shown right now, so later edits cannot
    /// reshuffle it.
    fn home_sort_by(&mut self, field: HomeSort, cx: &mut Context<Self>) {
        let current = self.active_library_order(cx);
        if field == HomeSort::Manual {
            if current != HomeSort::Manual && !self.home.shared() && !self.prepare_home_manual_order(cx) { return; }
        } else if current == field { self.home.set_direction(self.home.direction().flip()); }
        else { self.home.set_direction(field.default_dir()); }
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        if self.home.shared() { self.home.shared_sort = Some(field); }
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        if self.home.shared() { self.home.shared_sort = field; }
        if !self.home.shared() {
            if self.home.tab == HomeTab::Starred { self.home.favorites_sort = field; }
            else { self.home.sort = field; }
        }
        self.save_home();
        self.home.grid_scroll.scroll_to_item(0, ScrollStrategy::Top);
        self.home.folder_grid_scroll.scroll_to_item(0, ScrollStrategy::Top);
        self.home.list_scroll.set_offset(point(px(0.), px(0.)));
        self.home.folder_list_scroll.set_offset(point(px(0.), px(0.)));
        cx.notify();
    }

    fn sorted_entries_by(&self, mut v: Vec<Entry>, field: HomeSort) -> Vec<Entry> {
        let dir = if (crate::FEI_MAC && self.home.shared()) || field == self.home.order() { self.home.direction() } else { field.default_dir() };
        sort_entries(&mut v, Order { field, dir, folders_first: self.home.current_folders_first() });
        v
    }

    fn home_thumb(&self, e: &Entry) -> Thumb {
        use std::hash::{Hash, Hasher};
        let mut stamp = rustc_hash::FxHasher::default();
        e.meta.modified.hash(&mut stamp);
        crate::settings::feishu().hash(&mut stamp);
        // a 数据表's rows live in its file, saved apart from the index: its time is the card's too
        let file_time = (e.meta.kind == crate::store::DocKind::Table).then(|| self.store.file_path(&e.id).and_then(|p| std::fs::metadata(p).ok()?.modified().ok())).flatten();
        file_time.hash(&mut stamp);
        // and a page's embedded tables: a row changed there redraws the card
        let cached_tables = self.home.thumbs.borrow().get(&e.id).map(|(_, t, _)| tables_time(&t.tables)).unwrap_or(0);
        let mut page_stamp = stamp.clone();
        cached_tables.hash(&mut stamp);
        let base_stamp = stamp.finish();
        // If the preview contains no sibling subpages, modified + settings uniquely
        // identifies it without rebuilding the whole tree on every frame.
        if let Some((m, t, used)) = self.home.thumbs.borrow_mut().get_mut(&e.id)
            && !t.has_subpages && *m == base_stamp { *used = web_time::Instant::now(); return t.clone(); }
        // A child-page list shows the other pages in the document's folder, as in
        // the open document (`sync_sub_pages`).
        let tree = crate::tree::Tree::new(&self.entries);
        // A document with children (a folder's 正文) lists them.
        let level = if e.note.is_some() { Some(e.id.as_str()) } else { e.meta.parent.as_deref() };
        let children: Vec<&Entry> = tree.children(level).iter().copied().filter(|p| p.id != e.id).collect();
        let mut full_stamp = rustc_hash::FxHasher::default();
        e.meta.modified.hash(&mut full_stamp);
        file_time.hash(&mut full_stamp);
        crate::settings::feishu().hash(&mut full_stamp);
        for child in &children { (&child.id, &child.title, &child.icon).hash(&mut full_stamp); }
        let mut children_stamp = full_stamp.clone();
        cached_tables.hash(&mut full_stamp);
        let full_stamp = full_stamp.finish();
        if let Some((m, t, used)) = self.home.thumbs.borrow_mut().get_mut(&e.id)
            && *m == full_stamp { *used = web_time::Instant::now(); return t.clone(); }
        // The derived rows exist only in this preview tree and never enter the editor/store.
        fn subpages(blocks: &mut [crate::model::Block], entries: &[&Entry], budget: &mut usize) {
            for b in blocks {
                if matches!(b.kind, BlockKind::SubPageList) {
                    b.children = entries.iter().take(*budget).map(|e| crate::model::Block::text(&format!("{}{}", e.icon.as_ref().map(|i| format!("{i} ")).unwrap_or_default(), display_title(&e.title)))).collect();
                    *budget -= b.children.len();
                } else {
                    subpages(&mut b.children, entries, budget);
                    if let BlockKind::Table(t) = &mut b.kind { for row in &mut t.rows { for cell in row { subpages(&mut cell.blocks, entries, budget); } } }
                }
            }
        }
        let mut budget = 32;
        let mut eqnos = HashMap::new();
        #[allow(unused_mut)]
        let mut loaded_root = self.store.document_root(e.note.as_deref().unwrap_or(&e.id));
        let loaded = self.store.load(e.note.as_deref().unwrap_or(&e.id));
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        let loaded = loaded.or_else(|error| {
            if let Ok(root) = crate::cloud_sync::shared::room_root(&crate::store::Store::root_dir(), &e.id) { loaded_root = root.clone(); return crate::store::Store::read_cached_note(&root, &e.id); }
            Err(error)
        });
        let mut tables = vec![];
        let loaded = loaded.map(|mut doc| {
            if crate::FEI_NOTES && let Some(cover) = database_cover(&doc) {
                return vec![cover];
            }
            if crate::DATATABLE { table_srcs(&doc.blocks, &mut tables); }
            fn scope(blocks: &mut [crate::model::Block], root: &std::path::Path) {
                for block in blocks {
                    if let BlockKind::Board(board) = &mut block.kind {
                        for file in std::sync::Arc::make_mut(board).files.values_mut() {
                            if let Some(path) = file.path.as_deref().and_then(|p| crate::store::image_path_in(root, p)) {
                                file.path = Some(path.to_string_lossy().into_owned());
                            }
                        }
                    }
                    scope(&mut block.children, root);
                    if let BlockKind::Table(table) = &mut block.kind { for cell in table.rows.iter_mut().flatten() { scope(&mut cell.blocks, root); } }
                }
            }
            scope(&mut doc.blocks, &loaded_root);
            let numbers = crate::editor::equation_numbers(&doc);
            thumb_blocks(&doc.blocks, &mut budget, 0, &numbers, &mut eqnos)
        });
        let read = loaded.is_ok();
        let mut blocks = loaded.unwrap_or_default();
        let has_subpages = has_subpage_list(&blocks);
        if has_subpages { subpages(&mut blocks, &children, &mut budget); }
        // stamped with the tables just found, so the next frame finds it
        let tt = tables_time(&tables);
        let stamp = if has_subpages { tt.hash(&mut children_stamp); children_stamp.finish() } else { tt.hash(&mut page_stamp); page_stamp.finish() };
        let t: Thumb = Rc::new(ThumbContent { blocks, eqnos, has_subpages, tables });
        // A failed read (mid-write by another process, still in iCloud) is not
        // remembered: the card would stay blank until the document changes.
        if !read { return t; }
        let mut thumbs = self.home.thumbs.borrow_mut();
        // Keep recent previews warm without retaining every document ever visited.
        if thumbs.len() >= 128 && !thumbs.contains_key(&e.id) {
            let oldest = thumbs.iter().min_by_key(|(_, (_, _, used))| *used).map(|(id, _)| id.clone());
            if let Some(id) = oldest { thumbs.remove(&id); }
        }
        thumbs.insert(e.id.clone(), (stamp, t.clone(), web_time::Instant::now()));
        t
    }

    fn open_home_row_menu(&mut self, id: &str, key: &str, cx: &mut Context<Self>) {
        let b = self.more_bounds.borrow().get(key).copied();
        let Some(b) = b else { return };
        let (pos, corner) = crate::design::hang(b, crate::design::Align::End, None);
        self.row_menu = Some(RowMenu { id: id.to_string(), pos, corner, sub: false, batch: false, from: Some(key.to_string()) });
        cx.notify();
    }

    pub(crate) fn home_more(&self, e: &Entry, key: String, cx: &mut Context<Self>) -> crate::design::Button {
        let id = e.id.clone();
        let (rec, k2) = (self.more_bounds.clone(), key.clone());
        let open = self.row_menu.as_ref().is_some_and(|m| m.id == e.id && m.from.as_deref() == Some(key.as_str()));
        crate::design::Button::ghost(SharedString::from(key.clone()))
            .sized(crate::design::ButtonSize::Xs)
            .relative()
            .icon("ellipsis")
            .selected(open)
            .child(canvas(move |b, _, _| {
                rec.borrow_mut().insert(key.clone(), b);
            }, |_, _, _, _| {}).absolute().inset_0())
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |w, _, _, cx| {
                cx.stop_propagation();
                w.open_home_row_menu(&id, &k2, cx);
            }))
    }

    pub(crate) fn view_switch(&self, cx: &mut Context<Self>) -> crate::design::Segmented {
        let toggle = |id: &'static str, ic: &'static str, on: bool, tip: &'static str, grid: bool| {
            crate::ui::navigation_segment(id, "").icon(ic).selected(on)
                .when(!on, |d| d.tip(tip, None))
                .on_click(cx.listener(move |w, _, _, cx| {
                    w.home.grid = grid;
                    w.save_home();
                    w.home.sort_menu = false;
                    cx.notify();
                }))
        };
        crate::design::Segmented::new().h(px(crate::ui::navigation_segments_height()))
            .child(toggle("home-grid", "view-grid", self.home.grid, crate::settings::text("切换为宫格视图"), true))
            .child(toggle("home-list", "view-list", !self.home.grid, crate::settings::text("切换为列表视图"), false))
    }

    /// A newly opened folder page starts at its top.
    pub(crate) fn reset_home_folder_scroll(&self) {
        self.home.folder_grid_scroll.scroll_to_item(0, ScrollStrategy::Top);
        self.home.folder_list_scroll.set_offset(point(px(0.), px(0.)));
    }

    /// 主页's view and sort order are remembered (`settings.json`).
    pub(crate) fn load_home(&mut self) {
        let s = self.store.settings();
        self.home.grid = !s.home_list;
        self.home.folders_first = s.home_folders_first;
        self.home.favorites_folders_first = s.favorites_folders_first;
        self.home.shared_folders_first = s.shared_folders_first;
        self.home.sort = s.home_sort.as_deref().map(HomeSort::of).unwrap_or(HomeSort::Manual);
        self.home.favorites_sort = s.home_favorites_sort.as_deref().map(HomeSort::of).filter(|sort| *sort != HomeSort::Manual).unwrap_or(HomeSort::Modified);
        self.home.favorites_sort_dir = s.home_favorites_sort_dir.as_deref().map(SortDir::of).unwrap_or_else(|| self.home.favorites_sort.default_dir());
        // Settings from before directions existed keep the order they used to show.
        self.home.sort_dir = s.home_sort_dir.as_deref().map(SortDir::of).unwrap_or_else(|| self.home.sort.default_dir());
        self.store.set_place_by_hand(self.home.sort == HomeSort::Manual);
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        {
            self.home.shared_sort = s.home_shared_sort.as_deref().map(HomeSort::of).unwrap_or(HomeSort::Modified);
            self.home.shared_sort_dir = s.home_shared_sort_dir.as_deref().map(SortDir::of).unwrap_or_else(|| self.home.shared_sort.default_dir());
        }
    }

    fn save_home(&mut self) {
        let mut s = self.store.settings();
        s.home_folders_first = self.home.folders_first;
        s.favorites_folders_first = self.home.favorites_folders_first;
        s.shared_folders_first = self.home.shared_folders_first;
        (s.home_list, s.home_sort) = (!self.home.grid, Some(self.home.sort.key().to_string()));
        s.home_favorites_sort = Some(self.home.favorites_sort.key().into());
        s.home_favorites_sort_dir = Some(self.home.favorites_sort_dir.key().into());
        s.home_sort_dir = Some(self.home.sort_dir.key().to_string());
        self.store.set_place_by_hand(self.home.sort == HomeSort::Manual);
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        {
            s.home_shared_sort = Some(self.home.shared_sort.key().into());
            s.home_shared_sort_dir = Some(self.home.shared_sort_dir.key().into());
        }
        if let Err(e) = self.store.save_settings(&s) { eprintln!("无法保存主页视图：{e}"); }
    }

    /// 主页: the one-row header (`topbar`), then the top level in the view chosen.
    pub(crate) fn render_home(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        let can_create = crate::browser_sync::personal_writable();
        #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
        let can_create = true;
        let mobile = crate::ui::web_compact();
        let personal_destination = self.home.tab != HomeTab::Recent;
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        let shared_create = self.home.shared() && self.sharing.collection.is_none() && !crate::cloud_restore::local_only();
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        let shared_create=self.home.shared() && (can_create || crate::browser_sync::invitation_preview());
        #[cfg(not(any(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync"))))]
        let shared_create = false;
        let create_target = if shared_create {
            #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
            { crate::folders::CreateTarget::ShareNew }
            #[cfg(all(target_family = "wasm", feature = "web-sync"))]
            { crate::folders::CreateTarget::Shared }
            #[cfg(not(any(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync"))))]
            { unreachable!() }
        } else { crate::folders::CreateTarget::Library(None) };
        let title = div().px(px(4.)).whitespace_nowrap().text_size(px(crate::ui::navigation_font_size()))
            .line_height(px(crate::ui::navigation_line_height())).text_color(crate::ui::crumb_page()).child(self.home.tab.library_title());
        let desktop_shared = crate::WEB_LIBRARY && !mobile && self.home.shared();
        let can_batch = self.batch_available() && !self.store.roots().is_empty();
        let header = if desktop_shared {
            let search = self.header_search(window, cx);
            let narrow = search.is_none();
            crate::trash::page_header(self, self.home.tab.library_title(), 26., cx).relative().children(search)
                .when(narrow, |d| d.child(crate::ui::header_icon("home-search", "search").mr(px(4.))
                    .tip(crate::settings::tr("搜索文档", "Search documents"), Some(crate::shortcuts::hint("workspace::FocusSearch", "⌘ + J")))
                    .on_click(cx.listener(|w, _, window, cx| w.open_search(window, cx)))))
        } else {
            self.library_topbar(title, can_batch, window, cx)
        }
            .when(!personal_destination && !crate::WEB_LIBRARY && !crate::FEI_MAC, |d| d.child(self.place_button("home-more", None, cx)))
            .when(!mobile && !personal_destination && can_create && !crate::FEI_MAC, |d| d.child(self.import_button("home-import", None, cx)))
            .when(can_create && !personal_destination || shared_create, |d| d.child(crate::ui::header_icon("home-new", "plus")
                .when(mobile, |d| d.size(px(crate::ui::compact_navigation_action_size())))
                .child(self.home.track("create-home"))
                .selected(self.create_menu.as_ref().is_some_and(|(_, pos)| self.home.anchor("create-home").is_some_and(|b| point(b.left(), b.bottom() + px(4.)) == *pos)))
                .tip(if shared_create { crate::settings::tr("新建并共享", "Create and share") } else { crate::settings::tr("新建", "New") }, (!shared_create).then(|| crate::shortcuts::hint("workspace::NewDoc", "⌘ + N")))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |w, ev: &ClickEvent, _, cx| {
                    let pos = w.home.anchor("create-home").map_or(ev.position(), |b| point(b.left(), b.bottom() + px(4.)));
                    let open = w.create_menu.as_ref().is_some_and(|(target, at)| target == &create_target && *at == pos);
                    w.create_menu = (!open).then(|| (create_target.clone(), pos));
                    cx.notify();
                }))));
        if self.store.roots().is_empty() {
            return div().flex_1().min_w_0().h_full().flex().flex_col().child(header).child(self.empty_main(cx)).into_any_element();
        }
        let entries = self.home_entries(cx);
        // Tabs as segmented items: the current one on a quiet fill, no accent.
        let tab = |id: &'static str, label: &'static str, t: HomeTab| {
            crate::design::Segment::new(id, crate::settings::label(label)).selected(self.home.tab == t)
                .when(mobile, |segment| segment.h(px(44.)).min_w_0())
                .on_click(cx.listener(move |w, _, _, cx| {
                    w.row_menu = None;
                    w.create_menu = None;
                    w.home.tab = t;
                    w.home.sort_menu = false;
                    #[cfg(all(target_family = "wasm", feature = "web-sync"))]
                    if t == HomeTab::Shared { crate::browser_sync::action("shared"); }
                    else { crate::browser_sync::action("cancel-shared-return"); }
                    cx.notify();
                }))
        };
        let toolbar = div()
            .mt(px(12.))
            .h(px(if mobile { 44. } else { 28. }))
            .flex_none()
            .px(px(if mobile { 14. } else { 24. }))
            .flex()
            .items_center();
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        let has_toolbar_actions = if crate::WEB_LIBRARY { !mobile && self.home.shared() && entries.is_empty() } else { mobile };
        #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
        let has_toolbar_actions = mobile;
        let toolbar = (has_toolbar_actions && self.batch.is_none()).then(|| toolbar
            .when(mobile, |d| d
            .child(tab("home-tab-recent", crate::settings::text("我的文档"), HomeTab::Recent))
            .child(tab("home-tab-star", if crate::WEB_LIBRARY { crate::settings::tr("全部收藏", if mobile { "Favorites" } else { "All Favorites" }) }
                else { crate::settings::text("收藏") }, HomeTab::Starred))
            .children({
                #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
                { (!crate::cloud_restore::local_only()).then(|| tab("home-tab-shared", crate::settings::tr("共享文档", "Shared documents"), HomeTab::Shared)) }
                #[cfg(all(target_family = "wasm", feature = "web-sync"))]
                { crate::browser_sync::restored_library().is_none().then(|| tab("home-tab-shared", crate::settings::tr("共享文档", if mobile { "Shared" } else { "Shared documents" }), HomeTab::Shared)) }
                #[cfg(not(any(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync"))))]
                { None::<crate::design::Segment> }
            }))
            .child(div().flex_1())
            .children({
                #[cfg(all(target_family = "wasm", feature = "web-sync"))]
                { (!mobile && self.home.shared() && self.home_entries(cx).is_empty()).then(|| {
                    let label = if crate::browser_sync::cloud_connected() { crate::settings::tr("刷新共享文档", "Refresh shared documents") }
                        else { crate::settings::tr("连接 iCloud…", "Connect to iCloud…") };
                    crate::design::Button::ghost("shared-refresh").icon("share").label(label)
                        .on_click(|_, _, _| crate::browser_sync::action("shared-request"))
                }) }
                #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
                { None::<Stateful<Div>> }
            }));
        let header = if self.batch.is_some() {
            self.library_batch_bar(&entries, window, cx).into_any_element()
        } else { header.into_any_element() };

        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        let shared_body = (self.home.tab == HomeTab::Shared).then(|| self.render_shared_documents(&entries, window, cx));
        #[cfg(not(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync")))]
        let shared_body = None::<AnyElement>;
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        let shared_body = if self.home.shared() && entries.is_empty() {
            Some(empty_state("illus/empty-list.svg", crate::browser_sync::shared_status())
                .when(crate::browser_sync::shared_needs_connection(), |d| d.child(
                    crate::settings::button("shared-cloud-settings", crate::settings::tr("查看 iCloud 设置", "View iCloud Settings"))
                        .mt(px(12.)).on_click(cx.listener(|w, _, _, cx| w.open_settings(crate::settings::Page::Cloud, cx)))))
                .into_any_element())
        } else { shared_body };
        let body = if let Some(body) = shared_body { body } else if entries.is_empty() && (self.home.grid || self.home.tab == HomeTab::Recent) {
            empty_state("illus/empty-list.svg", crate::settings::text("当前列表暂无内容")).into_any_element()
        } else if self.home.grid {
            self.render_home_grid(&entries, false, window, cx)
        } else {
            self.render_home_list(&entries, false, cx)
        };
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        let shared_toolbar = (desktop_shared && self.batch.is_none()).then(|| div().mt(px(12.)).min_h(px(crate::ui::navigation_segments_height()))
            .px(px(24.)).flex_none().flex().flex_wrap().gap_y(px(6.)).items_center().child(self.shared_source_tabs(cx))
            .child(div().flex_1()).child(self.library_actions(can_batch, false, true, window, cx)));
        #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
        let shared_toolbar = None::<Div>;
        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .child(header)
            .children(shared_toolbar)
            .children(toolbar)
            .children({
                #[cfg(all(target_family = "wasm", feature = "web-sync"))]
                { let status = crate::browser_sync::shared_status();
                  (self.home.shared() && !entries.is_empty() && !status.is_empty()).then(|| div().mx(px(24.)).mt(px(10.))
                    .text_size(px(theme::ui_font())).text_color(Theme::text_caption()).child(status)) }
                #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
                { None::<Div> }
            })
            .child(body)
            .into_any_element()
    }


    #[cfg(any(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync")))]
    fn shared_source_tabs(&self, cx: &Context<Self>) -> crate::design::Segmented {
        let mut tabs = crate::design::Segmented::new().flex_none().h(px(crate::ui::navigation_segments_height()));
        for (index, label) in [crate::settings::tr("全部", "All"), crate::settings::tr("我发起的", "Shared by me"), crate::settings::tr("我收到的", "Shared with me")].into_iter().enumerate() {
            tabs = tabs.child(crate::ui::navigation_segment(("shared-origin", index), label)
                .selected(index == self.home.shared_origin)
                .on_click(cx.listener(move |workspace, _, _, cx| {
                    workspace.home.shared_origin = index;
                    cx.notify();
                })));
        }
        tabs
    }

    pub(crate) fn render_home_list(&self, entries: &[Entry], in_folder: bool, cx: &mut Context<Self>) -> AnyElement {
        self.clear_home_card_bounds();
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        self.home.folders.web_drop_bounds.borrow_mut().clear();
        let list_scroll = if in_folder { &self.home.folder_list_scroll } else { &self.home.list_scroll };
        let mobile = crate::ui::web_compact();
        let cols = if mobile { Vec::new() } else { self.home.cols() };
        let order = self.displayed_order(entries);
        let sort = Home::sort_col(order);
        // The title is sized at about three times a column.
        let title_cell = || div().flex_1().flex_basis(relative(0.)).min_w(px(if mobile { 0. } else { 200. }));
        let col_cell = || div().flex_1().flex_basis(relative(0.)).max_w(px(240.)).min_w(px(120.));
        // The list: 13pt tertiary headers over a hairline; the
        // sorted column in the text colour, semibold, with its arrow.
        // A row is lit while hovered or holding its menu; the lines touching it hide.
        let lit = |i: usize| entries.get(i).is_some_and(|e| {
            self.home.list_hover.as_ref().is_some_and(|h| *h == format!("home-row-{}", e.id))
                || self.row_menu.as_ref().is_some_and(|m| m.id == e.id)
        });
        let mut header = div()
            .h(px(33.))
            .mt(px(10.))
            .flex_none()
            .flex()
            .items_center()
            .border_b_1()
            .border_color(row_line(lit(0)))
            .child(
                weight3(title_cell()).pl(px(20.)).child(
                    self.home_sort_head(SharedString::from("home-col-title"), "标题", self.home.sort == HomeSort::Title, Some(HomeSort::Title), cx),
                ),
            );
        for c in &cols {
            let sorted = !matches!(order, HomeSort::Kind | HomeSort::Title | HomeSort::Manual) && *c == sort;
            header = header.child(
                col_cell().pl(px(20.)).child(
                    self.home_sort_head(SharedString::from(format!("home-col-{}", c.label())), c.label(), sorted, c.sort(), cx),
                ),
            );
        }
        header = header.child(div().w(px(60.)).flex_none());
        let mut rows = div().id("home-rows").flex_1().min_h_0().overflow_y_scroll().track_scroll(list_scroll).px(px(if mobile { 12. } else { 24. })).pb(px(24.));
        if entries.is_empty() {
            rows = rows.child(div().pt(px(72.)).child(empty_state("illus/empty-list.svg", crate::settings::text("当前列表暂无内容"))));
        }
        for (i, e) in entries.iter().enumerate() {
            let (id, id2) = (e.id.clone(), e.id.clone());
            let menu_on = self.row_menu.as_ref().is_some_and(|m| m.id == e.id);
            let check = self.home_check(e);
            let key = SharedString::from(format!("home-row-{}", e.id));
            let mut row = div()
                .id(key.clone())
                .h(px(56.))
                .when(cfg!(feature = "devtools"), |d| d.relative().child(self.record_home_card(&e.id)))
                .flex()
                .items_center()
                .when(i > 0, |d| d.border_t_1().border_color(row_line(lit(i - 1) || lit(i))))
                .cursor_pointer()
                .hover(row_hover)
                .on_hover(cx.listener(move |w, on: &bool, _, cx| if w.home.hover_row(&key, *on) { cx.notify() }))
                .when(menu_on, |d| d.bg(Theme::fill_hover()).rounded(px(ROW_RADIUS)))
                .on_click(cx.listener(move |w, _, window, cx| w.home_click(&id, window, cx)))
                .when(self.batch.is_none(), |d| d.on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |w, ev: &MouseDownEvent, _, cx| {
                        w.row_menu = Some(RowMenu { id: id2.clone(), pos: ev.position, corner: Anchor::TopLeft, sub: false, batch: false, from: None });
                        cx.notify();
                    }),
                ))
                .child(
                    weight3(title_cell())
                        .pl(px(if mobile { 8. } else { 24. }))
                        .pr(px(if mobile { 4. } else { 16. }))
                        .flex()
                        .items_center()
                        .when_some(check, |d, c| d.child(c.mr(px(12.))))
                        .child(entry_icon(e, self.home.shared(), cx))
                        .child(div().id("entry-title").relative().min_w_0().text_size(px(15.)).line_height(px(22.)).overflow_hidden().whitespace_nowrap().text_ellipsis()
                            .when(crate::WEB_LIBRARY, |d| d.tip(&display_title(&e.title), None)).child(ui_text(display_title(&e.title))))
                        .children(crate::sidebar::web_entry_badge(e).map(|badge| badge.ml(px(6.))))
                        .children(crate::sidebar::web_entry_pin(e.meta.pinned && (self.view==crate::app::View::Folder || self.home.tab==HomeTab::Recent)).map(|pin| pin.ml(px(6.))))
                        .when(!crate::WEB_LIBRARY && e.meta.pinned, |d| d.child(icon("pin-filled", 14., Theme::pinned()).ml(px(6.))))
                        .children({
                            #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
                            { (self.home.tab == HomeTab::Shared && cx.try_global::<crate::cloud_sync::activity::ActivityView>().is_some_and(|view| view.0.iter().any(|row| row.room.scope.note == e.id && row.unread)))
                                .then(|| crate::sidebar::shared_unread_dot().ml(px(8.))) }
                            #[cfg(not(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync")))]
                            { None::<Div> }
                        }),
                );
            #[cfg(all(target_family = "wasm", feature = "web-sync"))]
            if e.meta.folder.is_some() {
                let bounds = self.home.folders.web_drop_bounds.clone();
                let id = e.id.clone();
                row = row.relative().child(canvas(move |b, _, _| { bounds.borrow_mut().insert(id.clone(), b); }, |_, _, _, _| {}).absolute().inset_0());
            }
            for c in &cols {
                row = row.child(col_cell().pl(px(24.)).text_size(px(13.)).text_color(Theme::text_caption()).whitespace_nowrap().overflow_hidden().child(cell_text(e, *c)));
            }
            row = row.child(div().w(px(if mobile { 44. } else { 60. })).flex_none().flex().items_center().justify_end().pr(px(if mobile { 0. } else { 12. }))
                .when(self.batch.is_none(), |d| d.child(self.home_more(e, format!("home-more-{}", e.id), cx).when(mobile, |button| button.size(px(44.))))));
            rows = rows.child(row);
        }
        div().flex_1().min_h_0().flex().flex_col().when(!mobile, |d| d.child(header.mx(px(24.))))
            .child(div().relative().flex_1().min_h_0().flex().flex_col().child(rows).child(self.home.list_scrollbar.render(list_scroll))).into_any_element()
    }

    pub(crate) fn render_home_grid(&self, entries: &Rc<Vec<Entry>>, in_folder: bool, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        self.clear_home_card_bounds();
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        self.home.folders.web_drop_bounds.borrow_mut().clear();
        let grid_scroll = if in_folder { &self.home.folder_grid_scroll } else { &self.home.grid_scroll };
        let avail = (self.pane_w(window) - 48.).max(1.);
        let entries = entries.clone();
        let mixed = entries.iter().any(|e| e.meta.folder.is_some() && e.note.is_none());
        // Folders spill past their cell (shadow, tab, the front flaring open), so
        // a level holding them gets more air between cells.
        let gap = if mixed { 24. } else { 16. };
        let wide_cols = (((avail + gap) / (200. + gap)).floor() as usize).max(1);
        let n = if wide_cols >= 4 { (((avail + gap) / (240. + gap)).floor() as usize).max(4) } else { (((avail + gap) / (160. + gap)).floor() as usize).clamp(1, 3) };
        // A document card is always 5:6 at its column's width; folders stand
        // taller by their tab so the pages line up beside them.
        let col_w = (avail - gap * (n - 1) as f32) / n as f32;
        let doc_h = col_w * (6. / 5.);
        let card_h = if mixed { doc_h / (1. - crate::folder_card::TAB) } else { doc_h };
        let rows = entries.len().div_ceil(n);
        let grid = uniform_list("home-grid-area", rows, cx.processor(move |workspace, range: std::ops::Range<usize>, window, cx| {
            range.map(|row| {
                let start = row * n;
                let end = (start + n).min(entries.len());
                div().w_full().h(px(card_h + gap)).px(px(24.)).pb(px(gap))
                    .grid().grid_cols(n as u16).gap(px(gap))
                    .children(entries[start..end].iter().map(|e| {
                        // A folder with a 正文 is a document with child pages: a document's card (#357).
                        if e.meta.folder.is_some() && e.note.is_none() { workspace.render_home_folder_card(e, col_w, card_h, window, cx) }
                        else if mixed { div().w_full().min_w_0().h(px(card_h)).flex().flex_col().justify_end()
                            .child(workspace.render_home_card(e, doc_h, cx)).into_any_element() }
                        else { workspace.render_home_card(e, card_h, cx) }
                    }))
            }).collect()
        }))
        // The last row's own 16 plus 32 more: 48 below the cards at the end,
        // clear of the window's rounded corner. (32: GPUI 0.2's uniform_list
        // counted its padding twice, and the cards end where that put them.)
        // The top padding sits inside the list's clip, so a folder's papers can
        // rise above the first row without being cut off — and that clip line is
        // where a row scrolling out of sight stops. It used to sit 4pt higher,
        // the list lifted into the tab row above it, so a scrolling row drew over
        // 我的文档 / 收藏 and the buttons beside them (#238). 28 under that lift is
        // 24 without it: the cards stay exactly where they were.
        .flex_1().min_h_0().pt(px(24.)).pb(px(32.));
        let scroll = grid_scroll.0.borrow().base_handle.clone();
        div().relative().flex_1().min_h_0().flex().flex_col()
            .child(crate::gpui_compat::track_scroll(grid, grid_scroll)).child(self.home.grid_scrollbar.render(&scroll)).into_any_element()
    }

    #[cfg(all(target_family = "wasm", feature = "web-sync"))]
    pub(crate) fn web_drop_destination(&self, at: Point<Pixels>, window: &Window, cx: &App) -> Option<(Option<String>, bool)> {
        use crate::app::View;
        if self.search_open || self.confirm.is_some() || self.batch.is_some() || self.move_dlg.is_some()
            || matches!(self.view, View::Settings | View::Trash) { return None; }
        if self.sidebar_open && at.x < px(self.sidebar_w(window)) {
            let target = self.sidebar_target(at, false)?;
            return target.parent.filter(|_| target.slot.is_none()).map(|id| (Some(id), true));
        }
        if at.y < px(crate::ui::navigation_height(crate::ui::web_compact())) || self.view == View::Home && self.home.shared() { return None; }
        let (parent, entries) = match self.view {
            View::Home => (None, self.home_entries(cx)),
            View::Folder => (self.folder_current.clone(), self.home_level_entries(self.folder_current.as_deref())),
            _ => return None,
        };
        if parent.as_deref().is_some_and(crate::web_shared_route) { return None; }
        let scroll_bounds = if self.home.grid {
            let handle = if parent.is_some() { &self.home.folder_grid_scroll } else { &self.home.grid_scroll };
            handle.0.borrow().base_handle.bounds()
        } else {
            (if parent.is_some() { &self.home.folder_list_scroll } else { &self.home.list_scroll }).bounds()
        };
        let bounds = self.home.folders.web_drop_bounds.borrow();
        let folder = scroll_bounds.contains(&at).then(|| entries.iter().find(|entry|
            entry.meta.folder.is_some() && bounds.get(&entry.id).is_some_and(|bounds| bounds.contains(&at)))).flatten();
        Some((folder.map(|entry| entry.id.clone()).or(parent), false))
    }

    /// A document's first page in miniature: a card's face, and the papers
    /// in a folder that show one (`home_folder.rs`). `pad`: its margin.
    pub(crate) fn home_thumb_page(&self, e: &Entry, pad: f32) -> Div {
        let thumb = self.home_thumb(e);
        self.home_thumb_page_with(e, &thumb, pad, false)
    }

    fn home_thumb_page_with(&self, e: &Entry, thumb: &Thumb, pad: f32, shared: bool) -> Div {
        if thumb.blocks.is_empty() && e.title.trim().is_empty() {
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .child(img(crate::trash::illus_for("illus/blank-doc.svg")).size(px(64.)))
                    .child(div().mt(px(4.)).flex().items_center().gap(px(6.)).text_size(px(14.)).line_height(px(22.))
                        .text_color(Theme::text_placeholder()).child(crate::settings::text("空白文档"))
                        .when(shared, |d| d.child(crate::sidebar::shared_document_badge())))
            } else {
                let mut p = div().size_full().p(px(pad)).overflow_hidden().flex().flex_col();
                p = p.child(div().flex_none().flex().items_start().gap(px(6.)).mb(px(8.))
                    .when_some(e.icon.as_ref(), |d, emoji| d.child(div().flex_none().text_size(px(14.)).line_height(px(20.)).child(emoji.clone())))
                    .child(div().id("card-entry-title").relative().min_w_0().text_size(px(14.)).line_height(px(20.)).font_weight(FontWeight::BOLD)
                        .child(e.title.clone()))
                    .children(crate::sidebar::web_entry_pin(e.meta.pinned && (self.view==crate::app::View::Folder || self.home.tab==HomeTab::Recent))));
                // A 画板: its board, drawn to fit the rest of the card.
                if e.meta.kind == crate::store::DocKind::Board {
                    let board = thumb.blocks.iter().find_map(|b| match &b.kind { BlockKind::Board(bd) => Some(bd.clone()), _ => None }).unwrap_or_default();
                    return p.child(canvas(|_, _, _| {}, move |bounds, _, window, cx| crate::board::render::paint_card(&board, bounds, window, cx)).flex_1().w_full());
                }
                for (i, block) in thumb.blocks.iter().enumerate() {
                    let (mt, _) = bs::gap(&block.kind);
                    let prev = if i == 0 { 0. } else { bs::gap(&thumb.blocks[i - 1].kind).1 };
                    p = p.child(div().flex_none().mt(px(mt.max(prev) * bs::SCALE)).child(thumb_block(block, 0, Theme::text(), false, &thumb.eqnos)));
                }
                p
            }
    }

    fn render_home_card(&self, e: &Entry, card_h: f32, cx: &mut Context<Self>) -> AnyElement {
            const RING: f32 = 3.;
            let id = e.id.clone();
            let id2 = e.id.clone();
            let thumb = self.home_thumb(e);
            let shared = !self.home.shared() && self.document_has_shared_status(e, cx);
            let page = self.home_thumb_page_with(e, &thumb, 18., shared);
            let radius = 32.;
            let menu_on = self.row_menu.as_ref().is_some_and(|m| m.id == e.id);
            let accent = crate::design::color::interface_accent();
            let ring_selected = menu_on || accent.is_some() && self.batch.as_ref().is_some_and(|batch| batch.contains(&e.id));
            let ring = accent.map_or_else(Theme::ring_sheet, |color| color.opacity(if ring_selected { 1. } else { 0.45 }));
            let check = self.home_check(e);
            let arm = e.id.clone();
            #[cfg(all(target_os = "macos", feature = "cloudkit-sync"))]
            let draggable = self.grid_document_can_drag(e, cx);
            #[cfg(all(target_os = "ios", feature = "cloudkit-sync"))]
            let draggable = self.shared_list_room(&e.id, cx).is_none();
            #[cfg(not(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync")))]
            let draggable = true;
            // Carried away as a paper: its place stays as an empty slot of the
            // card's shape (no page, no cover), so nothing half-shows through.
            if self.home_dragging(&e.id) {
                return div().id(SharedString::from(format!("home-card-{}", e.id))).w_full().min_w_0().h(px(card_h)).relative()
                    .child(self.record_home_card(&e.id))
                    .child(crate::ui::squircle_surface(radius, Theme::fill_hover()).size_full())
                    .into_any_element();
            }
                div()
                    .id(SharedString::from(format!("home-card-{}", e.id)))
                    .when(check.is_none() && draggable, |d| d.on_mouse_down(MouseButton::Left, cx.listener(move |w, ev: &MouseDownEvent, _, cx| w.arm_home_drag(&arm, ev.position, cx))))
                    .child(self.record_home_card(&e.id))
                    .w_full().min_w_0().h(px(card_h)).relative().group("home-card")
                    .flex_none()
                    // A loose sheet on the home page: squircle corners, a 0.5pt
                    // hairline and the faintest lift; hover darkens the hairline.
                    .cursor_pointer()
                    // Inset as the folder card's shadow box is (6 a side, 10 from the top).
                    .child(div().absolute().left(px(6.)).right(px(6.)).top(px(10.)).bottom_0().rounded(px(radius * 0.6)).shadow(theme::shadow_sheet()))
                    .on_click(cx.listener(move |w, _, window, cx| w.home_click(&id, window, cx)))
                    .when(check.is_none(), |d| d.on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |w, ev: &MouseDownEvent, _, cx| {
                            w.row_menu = Some(RowMenu { id: id2.clone(), pos: ev.position, corner: Anchor::TopLeft, sub: false, batch: false, from: None });
                            cx.notify();
                        }),
                    ))
                    .child(crate::ui::squircle_surface(radius, Theme::bg_body()).size_full().overflow_hidden().child(page.relative()))
                    .child(crate::ui::squircle_outline(radius, 0.5, Theme::line_sheet()))
                    .child(div().absolute().left(px(-RING)).right(px(-RING)).top(px(-RING)).bottom(px(-RING))
                        .when(!ring_selected, |d| d.opacity(0.).group_hover("home-card", |s| s.opacity(1.)))
                        .child(crate::ui::squircle_outline(radius + RING, RING, ring)))
                    .when_some(check, |d, c| d.child(div().absolute().top(px(12.)).left(px(12.)).child(c)))
                    .when(self.batch.is_none(), |d| d.child(
                        div().absolute().top(px(8.)).right(px(8.))
                            .when(!menu_on, |d| d.opacity(0.).group_hover("home-card", |s| s.opacity(1.)))
                            .child(self.home_more(e, format!("home-gmore-{}", e.id), cx).rounded_full().bg(Theme::bg_overlay())),
                    ))
            .into_any_element()
    }


}

#[cfg(test)]
mod cover_tests {
    #[test]
    fn database_cards_render_header_and_records_from_the_full_document() {
        use fdl_core::table;
        assert!(super::database_cover(&crate::model::Document::default()).is_none());
        for count in [0, 35] {
            let base = table::sample::large(count);
            let doc = table::document::encode(&base, None, "封面").unwrap();
            let cover = super::database_cover(&doc).unwrap();
            let crate::model::BlockKind::Table(grid) = cover.kind else { panic!("expected a grid") };
            assert_eq!((grid.rows.len(), grid.col_widths.len(), grid.header_rows), (1 + count.min(8), 5, 1));
            assert_eq!(grid.rows[0][0].blocks[0].text.text, "名称");
            if count > 0 {
                let t = &base.tables[0];
                assert_eq!(grid.rows[1][0].blocks[0].text.text,
                    table::field::display_in(&base, &t.fields[0], t.records[0].get(t.fields[0].id)));
            }
        }
    }
}

#[cfg(test)]
mod sort_tests {
    // Not `use super::*`: it would bring in gpui's `test` attribute macro.
    use super::{Home, HomeTab, HomeSort, Order, SortDir, sort_entries};
    use crate::store::Entry;

    fn page(id: &str, title: &str, modified: u64, created: u64, order: u64, folder: bool) -> Entry {
        Entry {
            id: id.into(),
            meta: crate::store::Meta {
                modified,
                created,
                order,
                // A page inside a folder: its hand order is `order`, not
                // `top_order` (which is only for the top level).
                parent: Some("p".into()),
                folder: folder.then(|| format!("{id}-dir")),
                ..Default::default()
            },
            title: title.into(),
            icon: None,
            body: "".into(),
            reminders: vec![],
            links: vec![],
            note: None,
            top: String::new(),
        }
    }

    fn ids(v: &[Entry]) -> Vec<&str> { v.iter().map(|e| e.id.as_str()).collect() }

    #[cfg(all(target_os = "macos", feature = "cloudkit-sync"))]
    #[test]
    fn shared_window_inherits_independent_sidebar_orders() {
        let mut source = Home::default();
        source.sort = HomeSort::Title; source.sort_dir = SortDir::Asc;
        source.shared_sort = Some(HomeSort::Modified); source.shared_sort_dir = SortDir::Desc;
        source.favorites_sort = HomeSort::Visited; source.favorites_sort_dir = SortDir::Asc;
        source.shared_folders_first = true;
        let mut room = Home::default();
        room.inherit_list_order(&source);
        room.tab = HomeTab::Shared;
        assert_eq!(room.shared_sort, Some(HomeSort::Modified));
        assert_eq!(room.direction(), SortDir::Desc);
        assert!(room.current_folders_first());
        room.tab = HomeTab::Starred;
        assert_eq!(room.order(), HomeSort::Visited);
        assert_eq!(room.direction(), SortDir::Asc);
        assert!(!room.current_folders_first());
        let mut rows = vec![page("b", "Banana", 30, 0, 1, true), page("a", "Apple", 10, 0, 2, false)];
        sort_entries(&mut rows, room.order_rule());
        assert_eq!(ids(&rows), ["a", "b"]);
    }

    #[test]
    fn changing_favorites_direction_keeps_personal_sidebar_order() {
        let mut home = Home::default();
        home.sort = HomeSort::Title; home.sort_dir = SortDir::Asc;
        home.favorites_sort = HomeSort::Modified;
        home.tab = HomeTab::Starred; home.set_direction(SortDir::Desc);
        let mut rows = vec![page("b", "Banana", 30, 0, 1, false), page("a", "Apple", 10, 0, 2, false)];
        sort_entries(&mut rows, home.order_rule());
        assert_eq!(ids(&rows), ["a", "b"]);
        sort_entries(&mut rows, Order { field: home.order(), dir: home.direction(), folders_first: false });
        assert_eq!(ids(&rows), ["b", "a"]);
        home.set_direction(SortDir::Asc);
        sort_entries(&mut rows, Order { field: home.order(), dir: home.direction(), folders_first: false });
        assert_eq!(ids(&rows), ["a", "b"]);
        home.tab = HomeTab::Recent;
        assert_eq!(home.direction(), SortDir::Asc);
    }

    #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
    #[test]
    fn shared_overview_direction_does_not_change_personal_or_favorites() {
        let mut home = Home::default();
        home.sort = HomeSort::Title; home.sort_dir = SortDir::Asc;
        home.favorites_sort_dir = SortDir::Desc;
        home.tab = HomeTab::Shared; home.shared_sort = Some(HomeSort::Created);
        home.set_direction(SortDir::Desc);
        let mut rows = vec![page("b", "Banana", 0, 30, 1, false), page("a", "Apple", 0, 10, 2, false)];
        sort_entries(&mut rows, home.order_rule());
        assert_eq!(ids(&rows), ["a", "b"]);
        sort_entries(&mut rows, Order { field: home.order(), dir: home.direction(), folders_first: false });
        assert_eq!(ids(&rows), ["b", "a"]);
        home.set_direction(SortDir::Asc);
        home.tab = HomeTab::Starred;
        assert_eq!(home.direction(), SortDir::Desc);
        home.tab = HomeTab::Recent;
        assert_eq!(home.direction(), SortDir::Asc);
    }

    #[test]
    fn directions_apply_to_every_field() {
        let mut v = vec![
            page("a", "Banana", 20, 200, 3, false),
            page("b", "Apple", 10, 100, 2, false),
            page("c", "Cherry", 30, 300, 1, false),
        ];
        sort_entries(&mut v, Order { field: HomeSort::Modified, dir: SortDir::Desc, folders_first: false });
        assert_eq!(ids(&v), ["c", "a", "b"]);
        sort_entries(&mut v, Order { field: HomeSort::Modified, dir: SortDir::Asc, folders_first: false });
        assert_eq!(ids(&v), ["b", "a", "c"]);
        sort_entries(&mut v, Order { field: HomeSort::Created, dir: SortDir::Desc, folders_first: false });
        assert_eq!(ids(&v), ["c", "a", "b"]);
        sort_entries(&mut v, Order { field: HomeSort::Title, dir: SortDir::Asc, folders_first: false });
        assert_eq!(ids(&v), ["b", "a", "c"]);
        sort_entries(&mut v, Order { field: HomeSort::Title, dir: SortDir::Desc, folders_first: false });
        assert_eq!(ids(&v), ["c", "a", "b"]);
    }

    #[test]
    fn title_sort_orders_numbers_naturally() {
        let mut entries = vec![
            page("ten", "第10章", 1, 1, 1, false),
            page("two", "第２章", 1, 1, 2, false),
            page("banana", "banana", 1, 1, 3, false),
            page("apple", "Apple", 1, 1, 4, false),
        ];
        sort_entries(&mut entries, Order { field: HomeSort::Title, dir: SortDir::Asc, folders_first: false });
        assert_eq!(ids(&entries), ["apple", "banana", "two", "ten"]);
        sort_entries(&mut entries, Order { field: HomeSort::Title, dir: SortDir::Desc, folders_first: false });
        assert_eq!(ids(&entries), ["ten", "two", "banana", "apple"]);
    }

    #[test]
    fn manual_order_is_the_sidebar_order() {
        let mut v = vec![
            page("a", "A", 10, 10, 2, false),
            page("b", "B", 99, 99, 1, false),
            // Never placed by hand: above the placed ones, newest first.
            page("c", "C", 50, 50, 0, false),
        ];
        sort_entries(&mut v, Order { field: HomeSort::Manual, dir: SortDir::Desc, folders_first: false });
        assert_eq!(ids(&v), ["c", "b", "a"]);
    }

    #[test]
    fn equal_values_keep_the_hand_order() {
        // Same modification time: the hand order decides, in either direction.
        let mut v = vec![page("a", "A", 10, 10, 2, false), page("b", "B", 10, 10, 1, false)];
        sort_entries(&mut v, Order { field: HomeSort::Modified, dir: SortDir::Desc, folders_first: false });
        assert_eq!(ids(&v), ["b", "a"]);
        sort_entries(&mut v, Order { field: HomeSort::Modified, dir: SortDir::Asc, folders_first: false });
        assert_eq!(ids(&v), ["b", "a"]);
        // Title has no eponymous column, but sorts the same way.
        let mut v = vec![page("a", "Same", 10, 10, 2, false), page("b", "Same", 20, 20, 1, false)];
        sort_entries(&mut v, Order { field: HomeSort::Title, dir: SortDir::Asc, folders_first: false });
        assert_eq!(ids(&v), ["b", "a"]);
    }

    #[test]
    fn folders_first_groups_only_when_asked() {
        let mut v = vec![page("d", "Doc", 30, 30, 2, false), page("f", "Folder", 20, 20, 3, true)];
        sort_entries(&mut v, Order { field: HomeSort::Modified, dir: SortDir::Desc, folders_first: false });
        assert_eq!(ids(&v), ["d", "f"]);
        sort_entries(&mut v, Order { field: HomeSort::Modified, dir: SortDir::Desc, folders_first: true });
        assert_eq!(ids(&v), ["f", "d"]);
        // 手动排序 never groups: it is the order the sidebar shows.
        sort_entries(&mut v, Order { field: HomeSort::Manual, dir: SortDir::Desc, folders_first: true });
        assert_eq!(ids(&v), ["d", "f"]);
    }

    #[test]
    fn top_rows_keep_their_order() {
        // 多个顶层文件夹: the rows stay in folders.json's order (`top_order`) whatever the sort.
        let row = |key: &str, title: &str, at: u64| {
            let mut e = page(&crate::shared_store::top_row(key), title, 0, 0, 0, true);
            (e.meta.parent, e.meta.top_order) = (None, Some(at));
            e
        };
        let mut v = vec![row("b", "Alpha", 2), row("a", "Zulu", 1), page("x", "Middle", 5, 5, 0, false)];
        for field in [HomeSort::Title, HomeSort::Modified, HomeSort::Manual] {
            for dir in [SortDir::Asc, SortDir::Desc] {
                sort_entries(&mut v, Order { field, dir, folders_first: false });
                assert_eq!(ids(&v), ["top:a", "top:b", "x"]);
            }
        }
    }
}
