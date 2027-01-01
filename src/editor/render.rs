//! Rendering of the document page: title, meta row and every block kind
//! (design-spec §2–§3). Floating panels are in `overlays.rs`.

use super::core::{self, Pos, TITLE, Unit};
use super::drag::{Flow, Shift};
use super::text::{LayoutCache, RichTextElement, TextSpec};
use super::view::{BoundsMap, Editor, Menu};
use crate::model::*;
use crate::editor_theme::{self as theme, Theme, craft};
use crate::editor_ui::{TipExt, icon};
use gpui::{prelude::FluentBuilder, *};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use rustc_hash::FxHasher;
use std::hash::{Hash, Hasher};
use std::rc::Rc;
use crate::design::Pointer;

/// Per-frame render context shared by all blocks.
pub(super) struct R<'a> {
    pub ed: &'a Editor,
    pub units: Rc<Vec<Unit>>,
    /// Equation numbers before each block that has equations.
    pub eqnos: Rc<HashMap<BlockId, u32>>,
    pub focused: bool,
    pub selected: Rc<HashSet<BlockId>>,
    pub targets: RefCell<Vec<BlockId>>,
    #[cfg(any(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync")))]
    pub cursor_texts: RefCell<Vec<BlockId>>,
    /// A block whose children are list rows of their own (not drawn inside it).
    pub flat: Option<BlockId>,
    pub cache: LayoutCache,
    pub bounds: BoundsMap,
    /// Drawing the drag ghost: a static copy (no handle, selection or caret)
    /// laid out apart from the page.
    pub ghost: bool,
}

/// State computed once per frame and shared by every list item.
#[derive(Default)]
pub(super) struct Frame {
    /// `core.generation` that `units` / `eqnos` were computed at.
    generation: Option<u64>,
    units: Rc<Vec<Unit>>,
    pub eqnos: Rc<HashMap<BlockId, u32>>,
    selected: Rc<HashSet<BlockId>>,
    /// The block selection `selected` was computed for.
    sel: Option<core::BlockSel>,
    focused: bool,
}

/// One row of the virtualized page.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Item {
    /// Title and meta row.
    Header,
    /// A block (child indices from the top level) and the collapsed margin
    /// above it. The children of text, heading and list blocks get rows of
    /// their own, so a long nested list doesn't make one huge row.
    Block { path: Vec<usize>, gap: f32 },
    /// The click area below the last block.
    Below,
}

/// What to bring into view once the frame is laid out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Reveal {
    /// The caret (or the block-selection head), kept 40px from the edges.
    Caret,
    /// A find hit, centred when it isn't comfortably visible.
    Find(Pos),
    /// A block, put 24px below the top.
    Block(BlockId),
    /// Place the original card at its previous offset below the visible top.
    BoardReturn(BlockId, Pixels),
    /// Reflow retains the text that sat at the top of the window.
    Reading(Pos, Pixels),
    /// The caret's line back at this many px below the page's top (a zoom
    /// keeps the line being read where it was).
    At(f32),
    /// This share of a block's height back at this many px below the page's top (a zoom
    /// with no caret on the page keeps the line in its middle where it was).
    Keep(BlockId, f32, f32),
}

/// How long 放大 / 缩小 takes to reach its size.
const ZOOM_SECS: f32 = 0.16;

/// 放大 / 缩小 on its way: the body size glides `from` → `to` (pt), easing out, `now` being
/// what the last frame drew, and the line being read held where it was each frame.
#[derive(Clone, Copy)]
pub(crate) struct ZoomAnim {
    from: f32, to: f32, now: f32, start: web_time::Instant, hold: Option<Reveal>,
    /// The held line as a row of the list, the share of its height and px below the page's top:
    /// the list puts it back while it lays the rows out (`ListState::keep_at`), so each frame draws
    /// it in place, `hold` mending what is left once they are drawn.
    pin: Option<(usize, f32, f32)>,
}

pub(super) struct ViewportAnchor {
    flow: (f32, f32, f32),
    size: Size<Pixels>,
    reading: Option<(Pos, Pixels, usize)>,
    editing: Option<Pos>,
    reveal_frames: u8,
}

/// `box-shadow: 0 0 0 1px` around a radius-8 bordered box. (A GPUI shadow
/// fills its whole rect, which shows through a box without a fill.)
fn outer_ring(color: Hsla) -> Div {
    div().absolute().top(px(-2.)).left(px(-2.)).right(px(-2.)).bottom(px(-2.)).rounded(px(9.)).border_1().border_color(color)
}

impl Editor {
    /// Fill and radius of selected blocks: `.block.hovered` while the handle
    /// menu is open, else `.selected-mask`.
    pub(super) fn block_tint(&self) -> (Hsla, f32) {
        if matches!(self.menu, Some(Menu::Block { .. } | Menu::Add { .. })) { (Theme::block_hover(), 8.) } else { (Theme::block_selected(), 6.) }
    }
}

/// Text, heading and list blocks whose children are drawn as separate rows.
pub(super) fn flattens(b: &Block) -> bool {
    !b.children.is_empty()
        && !b.folded
        && b.kind.nests()
}

/// Changes whenever a block's subtree may lay out differently (its own row
/// only when its children are rows of their own).
///
/// Text is keyed by length only: the list re-measures every visible row each
/// frame anyway, so a same-length edit (⌘B on a whole paragraph) can at worst
/// leave an off-screen row's cached height stale until it scrolls into view.
/// Hashing the text itself costs ~3ms per keystroke on a 1M-character page
/// (73k blocks), measured with harness/perf/b1m.txt.
pub(super) fn hash_block(b: &Block, orders: &rustc_hash::FxHashMap<BlockId, String>, h: &mut impl Hasher) {
    b.id.hash(h);
    std::mem::discriminant(&b.kind).hash(h);
    b.text.text.len().hash(h);
    b.text.runs.len().hash(h);
    b.folded.hash(h);
    match &b.kind {
        BlockKind::Heading { level, .. } => (level, orders.get(&b.id)).hash(h),
        BlockKind::Bullet { dash } => dash.hash(h),
        BlockKind::Code { wrap, show_code, .. } => (wrap, show_code).hash(h),
        BlockKind::Image { src, width, height, caption, crop, .. } => {
            (src, width.map(f32::to_bits), height.map(f32::to_bits), caption.as_ref().map(String::len), crop.map(|c| c.map(f32::to_bits))).hash(h)
        }
        BlockKind::Column { ratio } => ratio.to_bits().hash(h),
        BlockKind::File(f) => (&f.src, &f.name, f.view, f.preview).hash(h),
        BlockKind::Board(bd) => bd.height.to_bits().hash(h),
        BlockKind::DataTable(t) => (&t.src, t.height.to_bits()).hash(h),
        BlockKind::Table(t) => {
            t.col_widths.iter().for_each(|w| w.to_bits().hash(h));
            (t.header_rows, t.header_col, t.caption.as_ref().map(String::len)).hash(h);
            for row in &t.rows {
                for cell in row {
                    (cell.colspan, cell.rowspan, &cell.bg, &cell.valign).hash(h);
                    cell.blocks.iter().for_each(|b| hash_block(b, orders, h));
                }
            }
        }
        _ => {}
    }
    b.children.len().hash(h);
    if !flattens(b) {
        b.children.iter().for_each(|c| hash_block(c, orders, h));
    }
}

/// Inherited per-subtree settings.
#[derive(Clone, Copy)]
pub(super) struct Env {
    /// List nesting depth (marker style cycles with it).
    pub depth: usize,
    /// Inside a table cell (14/22 text, no handles).
    pub cell: bool,
    pub table_header: bool,
    /// Text color override from a quote or callout.
    pub color: Option<Hsla>,
    /// Inside a callout: its children show no handle of their own; hovering
    /// them targets the callout.
    pub in_callout: bool,
    /// A block of the page itself (not nested in another block).
    pub root: bool,
    /// Inside a grid column (no bottom margins).
    pub column: bool,
    /// Inside a quote (marks dimmed, see `TextSpec::dim_marks`).
    pub quote: bool,
    /// Width of the text column this subtree lays out in (0 in table cells).
    pub width: f32,
}

const TEXT_PLACEHOLDER: &str = "输入“/”快速插入内容";
/// 打字机模式 holds the caret's line this far down the page (0.5: the middle).
pub(super) const TYPEWRITER_LINE: f32 = 0.5;
/// 段落聚焦: the other paragraphs' opacity, and how long a change of paragraph eases (s).
const FOCUS_DIM: f32 = 0.3;
const FOCUS_FADE: f32 = 0.15;

const COMPACT_CODE_TOOLS_H: f32 = 24.;

fn compact_code(b: &Block) -> bool {
    theme::style().compact_code && matches!(&b.kind, BlockKind::Code { caption, .. } if caption.as_deref().is_none_or(str::is_empty))
}

pub(super) fn margins(b: &Block, env: Env) -> (f32, f32) {
    if env.cell {
        return (0., 0.);
    }
    let (mt, mb) = match &b.kind {
        BlockKind::Heading { level, .. } => {
            let m = theme::heading_metrics(*level);
            (m.mt, m.mb)
        }
        // Decorated blocks and code keep a little more air than text.
        BlockKind::File(_) | BlockKind::Image { .. } if theme::style().num_override("attachment.mt").is_some() => (theme::style().num("attachment.mt"), theme::style().num("attachment.mb")),
        BlockKind::Code { .. } if theme::style().code_tools_inside => (4., 4.),
        BlockKind::Code { .. } if compact_code(b) => (COMPACT_CODE_TOOLS_H, 16.),
        BlockKind::Code { .. } | BlockKind::Callout { .. } => (16., 16.),
        BlockKind::Table(_) => if crate::settings::feishu() { (29.5, 22.) } else { (theme::style().num("table.mt"), 16.) },
        BlockKind::Bullet { .. } | BlockKind::Ordered { .. } | BlockKind::Todo { .. } => {
            let gap = theme::style().list_gap();
            (gap, gap)
        }
        // `.paragraph` padding: one block every 35pt.
        _ => (theme::block_gap(), theme::block_gap()),
    };
    // Grid columns: no bottom margins inside a column.
    (mt, if env.column { 0. } else { mb })
}

pub(super) fn gap_before(b: &Block, env: Env, top: f32, previous: Option<(&Block, f32)>) -> f32 {
    let Some((prev, bottom)) = previous else { return 0.; };
    let st = theme::style();
    if !env.cell && matches!(prev.kind, BlockKind::File(_) | BlockKind::Image { .. }) && matches!(b.kind, BlockKind::File(_) | BlockKind::Image { .. })
        && let Some(gap) = st.num_override("attachment.gap")
    { return bottom.max(top).max(gap); }
    if !env.cell && matches!(prev.kind, BlockKind::Heading { level: 2, .. }) && b.kind.is_list()
        && let Some(gap) = st.num_override("h2.list-follow")
    {
        return bottom.max(gap.max(0.));
    }
    if !env.cell && matches!(prev.kind, BlockKind::Heading { level: 2, .. }) && matches!(b.kind, BlockKind::Text)
        && let Some(gap) = st.num_override("h2.follow")
    {
        return bottom.max(gap.max(0.));
    }
    if !env.cell && prev.kind.is_list() && b.kind.is_list()
        && let Some(todo_gap) = st.todo_gap
    {
        let todos = matches!(prev.kind, BlockKind::Todo { .. }) as u8 + matches!(b.kind, BlockKind::Todo { .. }) as u8;
        return match todos { 2 => todo_gap, 1 => st.list_gap().midpoint(todo_gap), _ => bottom.max(top) };
    }
    if !env.cell && matches!(prev.kind, BlockKind::Text)
        && let Some(gap) = st.compact_code_gap_after_paragraph
        && compact_code(b)
    {
        return gap;
    }
    bottom.max(top)
}

/// Indices of the blocks shown in `list` (a folded heading hides what follows
/// it up to the next heading of the same or a higher level), each with the
/// collapsed margin above it.
pub(super) fn visible_with_gaps(list: &[Block], env: Env) -> Vec<(usize, f32)> {
    let mut out = vec![];
    let mut previous = None;
    let mut hide_below: Option<u8> = None;
    for (i, b) in list.iter().enumerate() {
        if let Some(level) = hide_below {
            match b.kind {
                BlockKind::Heading { level: l, .. } if l <= level => hide_below = None,
                _ => continue,
            }
        }
        if let BlockKind::Heading { level, .. } = b.kind
            && b.folded
        {
            hide_below = Some(level);
        }
        let (mt, mb) = margins(b, env);
        out.push((i, gap_before(b, env, mt, previous)));
        previous = Some((b, mb));
    }
    out
}

pub(super) fn record_bounds(id: BlockId, map: BoundsMap) -> impl IntoElement {
    canvas(
        move |b, _, _| {
            map.borrow_mut().insert(id, super::drag::undrawn(b));
        },
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// The document-wide `katexEqnNo` counter at each block with equations.
pub(crate) fn equation_numbers(doc: &crate::model::Document) -> HashMap<BlockId, u32> {
    let mut out = HashMap::new();
    let mut n = 0;
    doc.for_each_block(|b| {
        if !b.text.text.contains('\u{fffc}') {
            return;
        }
        let mut here = 0;
        for (r, m) in b.text.spans() {
            if let Some(src) = m.inline.as_ref().and_then(crate::model::Inline::equation) {
                here += crate::editor::math::numbers_in(src) * (r.len() / 3) as u32;
            }
        }
        if here > 0 || n > 0 {
            out.insert(b.id, n);
        }
        n += here;
    });
    out
}

impl R<'_> {
    fn editing_caret(&self) -> bool {
        #[cfg(target_os = "ios")]
        if !crate::ipad::editor_input_active() { return false; }
        self.focused && !self.ed.read_only
    }

    fn text_el(&self, id: BlockId, text: &RichText, mut spec: TextSpec, align: Align, placeholder: Option<SharedString>) -> RichTextElement {
        let core = &self.ed.core;
        let bm = core.in_block_mode() || self.ghost;
        let sel = core.sel;
        spec.link_underline = !bm && self.focused && sel.head.block == id;
        // Vim's Visual covers the character under the caret, and the caret stays shown in it.
        let visual = !bm && self.ed.vim_in_visual();
        let selection = if bm { None } else if visual { self.ed.vim_visual_range_in(id, &self.units) } else if sel.is_collapsed() { None } else { core.range_in(id, &self.units) };
        let caret_here = !bm && core.cell_sel.is_none() && sel.head.block == id && (sel.is_collapsed() || visual);
        #[cfg(any(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync")))]
        if !self.ghost && !self.ed.remote_selections.is_empty() { self.cursor_texts.borrow_mut().push(id); }
        RichTextElement {
            id,
            text: text.clone(),
            spec,
            align,
            placeholder,
            placeholder_color: None,
            placeholder_dx: 0.,
            selection,
            #[cfg(any(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"),
                all(target_family = "wasm", feature = "web-sync")))]
            remote: if self.ghost { vec![] } else {
                self.ed.remote_selections.iter().filter_map(|device| {
                    let sel = device.selection;
                    let range = if sel.is_collapsed() { None } else { core.range_for(sel, id, &self.units) };
                    let caret = (sel.head.block == id).then_some(sel.head.offset);
                    if range.is_none() && caret.is_none() { return None; }
                    #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
                    let color = device.collaborator.color();
                    #[cfg(all(target_family = "wasm", feature = "web-sync"))]
                    let color = crate::browser_sync::online_color(device.alias);
                    Some(super::text::RemoteMark { range, caret, color, local_here: caret_here && self.editing_caret() && caret == Some(core.sel.head.offset) })
                }).collect()
            },
            caret: caret_here.then_some(sel.head.offset),
            caret_row_end: caret_here && self.ed.caret_row_end == Some((id, sel.head.offset)),
            marked: self.ed.marked.as_ref().filter(|(b, _)| *b == id && !self.ghost).map(|(_, r)| r.clone()),
            cache: self.cache.clone(),
            show_caret: caret_here && self.editing_caret() && self.ed.caret_visible,
            block_caret: !self.ghost && self.ed.vim_block_caret(),
            line_select: visual && self.ed.vim.is_visual_line(),
            highlight: None,
            found: if self.ghost { vec![] } else { self.ed.find_hits(id) },
            spelling: if self.ghost { vec![] } else { self.ed.spell_marks(id, text) },
            comments: if self.ghost { vec![] } else { self.ed.comment_runs(id, text) },
            fei_comments: if self.ghost { vec![] } else { self.ed.comment_marks(id) },
            author_marks: self.author_paragraph(id, &text.text).map(|paragraph|
                self.ed.author_rail.marks(id, paragraph)
            ).unwrap_or_default(),
            eq_counter: self.eqnos.get(&id).copied().unwrap_or(0),
            button_edit: if self.ghost { None } else { self.ed.button_preview(id) },
            scroll: None,
            fit_content: false,
            inert: false,
        }
    }

    /// The code column. Unwrapped code scrolls sideways in it, with the wide
    /// table's thin scrollbar in the padding `below` the last line (#161).
    fn code_column(&self, id: BlockId, wrap: bool, el: RichTextElement, below: f32) -> AnyElement {
        if wrap {
            return div().flex_1().min_w_0().overflow_hidden().child(el).into_any_element();
        }
        let (scroll, bar) = self.ed.code_hscroll.borrow_mut().entry(id).or_insert_with(|| (ScrollHandle::new(), Default::default())).clone();
        #[cfg(target_os = "ios")]
        let touch_viewport = (!self.ghost).then(|| {
            let scroll = scroll.clone();
            canvas(|_, _, _| (), move |bounds, _, window, _| {
                super::touch_native::record_horizontal_viewport(super::touch_native::HorizontalScroll::Code, bounds, &scroll, window);
            }).absolute().inset_0()
        });
        div()
            .relative()
            .flex_1()
            .min_w_0()
            .child(div().id(("code-scroll", id.0)).w_full().flex().overflow_x_scroll().map(|d| { #[cfg(target_os="ios")] let d=d.restrict_scroll_to_axis(); d }).track_scroll(&scroll).child(RichTextElement { fit_content: true, ..el }))
            .map(|d| { #[cfg(target_os = "ios")] let d = d.children(touch_viewport); d })
            .child(super::scrollbar::table_scrollbar(scroll, bar).absolute().left_0().right_0().bottom(px(-below)).h(px(12.)))
            .into_any_element()
    }

    fn caret_in_empty(&self, b: &Block) -> bool {
        let s = self.ed.core.sel;
        self.focused && !self.ed.core.in_block_mode() && s.is_collapsed() && s.head.block == b.id && b.text.is_empty()
    }

    /// An empty body (a single empty paragraph) keeps its hint even while the caret is in the title.
    fn only_empty_block(&self, b: &Block) -> bool {
        matches!(self.ed.core.doc.blocks.as_slice(), [only] if only.id == b.id && b.text.is_empty() && b.children.is_empty())
    }

    fn spec_for(&self, b: &Block, env: Env) -> TextSpec {
        if crate::settings::feishu() && !cfg!(target_os="ios") { return self.spec_for_feishu(b, env); }

        let st = theme::style();
        let mut spec = TextSpec::body();
        if env.cell {
            spec.size = theme::table_size();
            spec.line_height = theme::table_line();
            if env.table_header && st.bold_table_headings { spec.weight = FontWeight::BOLD; }
        }
        if let BlockKind::Heading { level, .. } = b.kind {
            let m = theme::heading_metrics(level);
            spec.size = m.size;
            spec.line_height = m.line_height;
            spec.weight = theme::heading_weight(level);
            if let Some(c) = theme::heading_color(level) { spec.color = c; }
            let f = theme::heading_font(level);
            if f != theme::body_font() { spec.font = Some(f); }
        }
        spec.dim_marks = env.quote;
        if env.quote {
            if let Some(c) = st.color("quote.color") { spec.color = c; }
            spec.italic = st.flag("quote.italic");
        }
        if let Some(c) = env.color {
            spec.color = c;
        }
        if let BlockKind::Todo { done: true } = b.kind {
            spec.color = Theme::todo_done();
            spec.strike_all = st.flag("done.strike");
        }
        footnote_def_style(b, &mut spec, Theme::text_caption());
        spec
    }

    /// A column of sibling blocks with collapsed margins and heading folding.
    pub fn blocks(&self, list: &[Block], env: Env, cx: &mut Context<Editor>) -> Div {
        let mut col = div().flex().flex_col().w_full();
        // While blocks move: the container these are in, to make room in.
        let flow = list.first().filter(|_| !self.ghost && self.ed.drag_fx_live()).and_then(|b| self.ed.core.parent_of(b.id)).map(|p| Flow::In(p.id));
        let mut slot = flow.and_then(|f| self.ed.drag_slot_at(f));
        for (i, gap) in visible_with_gaps(list, env) {
            if slot.is_some_and(|at| at <= i) {
                slot = None;
                col = col.child(self.ed.slot_el());
            }
            // Nested rows are drawn here rather than by `render_item`, so the
            // 版本历史 tint has to be applied on this wrapper.
            let el = div()
                .mt(px(gap))
                .when_some(self.ed.mark_fill(list[i].id), |d, fill| d.rounded(px(3.)).bg(fill))
                .child(self.block(&list[i], list, i, Env { root: false, ..env }, gap, cx));
            col = col.child(Shift::wrap(el, flow.and_then(|f| self.ed.drawn_shift(f, i, list[i].id))));
        }
        if slot.is_some() {
            col = col.child(self.ed.slot_el());
        }
        col
    }

    pub(super) fn block(&self, b: &Block, siblings: &[Block], idx: usize, env: Env, gap_above: f32, cx: &mut Context<Editor>) -> AnyElement {
        self.block_body(b, siblings, idx, env, gap_above, cx)
    }

    fn author_entry(&self, id: BlockId) -> Option<&crate::block_authors::BlockAuthors> {
        if self.ghost || self.ed.preview || self.ed.marked.as_ref().is_some_and(|(block, _)| *block == id) { return None; }
        self.ed.block_authors.as_ref()?.get(&id)
    }

    fn author_paragraph(&self, id: BlockId, text: &str) -> Option<&crate::block_authors::Paragraph> {
        match self.author_entry(id)? {
            crate::block_authors::BlockAuthors::Text(paragraph) if paragraph.text == text => Some(paragraph),
            _ => None,
        }
    }

    fn block_body(&self, b: &Block, siblings: &[Block], idx: usize, env: Env, gap_above: f32, cx: &mut Context<Editor>) -> AnyElement {
        if crate::settings::feishu() && !cfg!(target_os="ios") { return self.block_feishu(b, siblings, idx, env, cx); }

        if !env.cell && !env.in_callout && !matches!(b.kind, BlockKind::Column { .. }) && !self.ghost {
            self.targets.borrow_mut().push(b.id);
        }
        let content: AnyElement = match &b.kind {
            BlockKind::Text | BlockKind::Heading { .. } => self.text_block(b, env, cx),
            BlockKind::Bullet { .. } | BlockKind::Ordered { .. } | BlockKind::Todo { .. } => self.list_item(b, siblings, idx, env, cx),
            BlockKind::Code { lang, wrap, .. } => self.code_block(b, lang, *wrap, (idx > 0 && !env.cell && gap_above > 0.).then_some(gap_above), cx),
            // The focus decoration: a 4pt bar at the column edge, the text
            // 12pt after it and unchanged.
            BlockKind::Quote => {
                let (indent, bar) = (theme::style().num("quote.indent"), theme::style().num("quote.bar"));
                div()
                    .relative()
                    .pl(px(indent))
                    .child(div().absolute().left_0().top_0().bottom_0().w(px(bar)).rounded(px((bar / 4.).min(1.))).bg(Theme::quote_bar()))
                    .child(self.blocks(&b.children, Env { quote: true, width: env.width - indent, ..env }, cx))
                    .into_any_element()
            }
            BlockKind::Callout { emoji, bg, border, text_color, .. } => {
                let bgc = bg.as_ref().and_then(|c| theme::callout_bg(&c.0)).unwrap_or(theme::c(craft::O50));
                let bc = border.as_ref().and_then(|c| theme::callout_border(&c.0)).unwrap_or(theme::c(craft::O200));
                let tc = text_color.as_ref().and_then(|c| theme::text_color(&c.0)).or(env.color);
                let id = b.id;
                // `.docx-callout-block.hovered` (handle menu open): `--B200` ring;
                // `.selected`: `--text-link-hover` border. Both drop the fill
                // so the block tint shows.
                let menu_on = matches!(&self.ed.menu, Some(Menu::Block { block, .. }) | Some(Menu::Add { block, .. }) if *block == id);
                let selected = !menu_on && self.selected.contains(&id) && !self.ed.touch_controls.editing_container_style();
                // Block decoration: a tinted field, radius 3; the rim
                // is the chosen border colour, faint.
                let st = theme::style();
                let first_kind = b.children.first().map(|c| &c.kind);
                let (icon_top, icon_size) = if crate::FEI_NOTES {
                    let line = b.children.first().map(|child| self.spec_for(child, env)).unwrap_or_else(TextSpec::body);
                    // Apple Color Emoji sits optically above the adjacent system text.
                    ((line.line_height - 24.) / 2. + 2., line.size.clamp(14., 20.))
                } else {
                    ((super::emoji_picker::callout_emoji_height(first_kind) - 24.) / 2., 20.)
                };

                div()
                    .relative()
                    .flex()
                    .px(px(st.num("callout.pad-x")))
                    .py(px(st.num("callout.pad-y")))
                    .rounded(px(st.num("callout.radius")))
                    .map(|d| match st.num("callout.border").round() as i32 { ..=0 => d, 1 => d.border_1(), _ => d.border_2() })
                    .border_color(if menu_on {
                        Theme::code_hover_ring()
                    } else if selected {
                        Theme::primary_500()
                    } else {
                        bc.opacity(0.45)
                    })
                    .when(!menu_on && !selected, |d| d.bg(bgc))
                    .when(menu_on, |d| {
                        d.child(outer_ring(Theme::code_hover_ring()))
                    })
                    .child(
                        div()
                            .id(("callout-emoji", id.0))
                            .flex_none()
                            .size(px(24.))
                            .mt(px(icon_top))
                            .rounded(px(4.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(icon_size))
                            .line_height(px(24.))
                            .cursor_control()
                            .hover(|s| s.bg(Theme::fill_hover()))
                            .tip_above(crate::settings::text("点击更换图标"), None)
                            .child(emoji.clone())
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |e, _, window, cx| {
                                    cx.stop_propagation();
                                    e.toggle_emoji_picker(super::emoji_picker::EmojiTarget::Callout(id), window, cx);
                                }),
                            ),
                    )
                    .child(div().flex_1().min_w_0().ml(px(10.)).child(self.blocks(&b.children, Env { color: tc, in_callout: true, width: env.width - 64., ..env }, cx)))
                    .into_any_element()
            }
            // The default separator ('light'): a dotted rule, 1.5pt dots
            // every 5pt at half the text colour.
            BlockKind::Divider => divider(20., Theme::separator_dots()),
            BlockKind::Image { .. } => self.image(b, env, cx),
            BlockKind::SubPageList => self.sub_page_list(b, cx),
            BlockKind::Countdown(c) => self.countdown(b, c, cx),
            BlockKind::Board(bd) => self.board_block(b, bd, env.width, cx),
            BlockKind::DataTable(t) => self.datatable_block(b, t, cx),
            BlockKind::File(f) => self.file(b, f, env, cx),
            BlockKind::Table(t) if self.ghost => self.ghost_table(b, t, env.width, cx),
            BlockKind::Table(t) => self.table(b, t, env.root, env.width, cx),
            BlockKind::Grid => self.grid(b, env, cx),
            BlockKind::Column { .. } => self.blocks(&b.children, env, cx).into_any_element(),
            BlockKind::Raw { tag, .. } => if let Some(card) = crate::feishu::ui::raw_card(b.id.0, tag, self.ed.feishu_url.clone()) { card } else { div()
                .px(px(12.))
                .py(px(8.))
                .rounded(px(5.))
                .bg(Theme::bg_overlay())
                .text_size(px(13.))
                .line_height(px(20.))
                .text_color(Theme::text_caption())
                .child(crate::localized_format!("<{tag}> 本地版暂不支持编辑，已原样保留", "<{tag}> Editing is not supported; original content is preserved"))
                .into_any_element() },
        };
        let atomic_sel = !self.ghost
            && !b.kind.has_text()
            && !b.kind.is_container()
            && !self.ed.core.in_block_mode()
            && !self.ed.core.sel.is_collapsed()
            && self.ed.core.atomic_selected(b.id, &self.units);
        let atomic_caret = !self.ghost
            && !b.kind.has_text()
            && !b.kind.is_container()
            && !matches!(b.kind, BlockKind::Table(_) | BlockKind::Image { .. } | BlockKind::File(_))
            && self.ed.core.sel.is_collapsed()
            && self.ed.core.sel.head.block == b.id
            && !self.ed.core.in_block_mode();
        let previewing_callout = matches!(b.kind, BlockKind::Callout { .. }) && self.ed.touch_controls.editing_container_style();
        let selected = (self.selected.contains(&b.id) || atomic_sel) && !previewing_callout;
        let handle = (!env.cell && !env.in_callout && !self.ghost && self.ed.shows_block_handle(b.id))
            .then(|| {
                let first_line = match &b.kind {
                    BlockKind::Text | BlockKind::Heading { .. } | BlockKind::Bullet { .. } | BlockKind::Ordered { .. } | BlockKind::Todo { .. } => {
                        self.spec_for(b, env).line_height
                    }
                    // Level with the toolbar row at the block top.
                    BlockKind::Code { .. } => 32.,
                    _ => 26.,
                };
                self.ed.handle(b.id, first_line, cx)
            })
            .flatten();
        // `.background-mask`: behind the block, inset like the selection
        // mask; a flattened subtree's rows continue it below.
        let bg = b.bg.as_ref().filter(|_| b.kind.takes_bg()).and_then(|c| theme::block_bg(&c.0)).map(|fill| {
            // Block decoration: 7pt past the column, 9pt above and
            // below (so neighbours with the same decoration merge), radius 3.
            // Compact Fei note rows can touch. Keep the fill inside their line box.
            let extension = if crate::FEI_NOTES { 0. } else { 9. };
            let m = div().absolute().top(px(-extension)).left(px(-7.)).right(px(-7.)).bottom(px(-extension)).bg(fill);
            if self.flat == Some(b.id) { m.rounded_t(px(3.)) } else { m.rounded(px(3.)) }
        });
        div()
            .relative()
            .w_full()
            .children(bg)
            .child(content)
            .child(record_bounds(b.id, self.bounds.clone()))
            .children(handle)
            .children(self.fold_button(b, env, cx))
            .when(!self.ghost && self.ed.is_dragged(b.id), |d| d.opacity(0.))
            .children(self.ed.drop_flash_el(b.id).filter(|_| !self.ghost))
            .children((!self.ghost).then(|| self.ed.comment_object_outline(b.id)).flatten())
            .children((!self.ghost && !env.cell).then(|| self.ed.block_comment_marker(b.id, cx)).flatten())
            .when(atomic_caret && self.editing_caret(), |d| {
                d.child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .rounded(px(4.))
                        .border_2()
                        .border_color(Theme::primary_500()),
                )
            })
            // A table draws its own selection (tinted bars and cells).
            .when(selected && !matches!(b.kind, BlockKind::Table(_) | BlockKind::File(_)), |d| {
                // Rows of a flattened subtree continue the highlight below.
                let (tint, r) = self.ed.block_tint();
                let hl = div().absolute().top_0().left(px(-2.)).right(px(-2.)).bottom_0().bg(tint);
                d.child(if self.flat == Some(b.id) { hl.rounded_t(px(r)) } else { hl.rounded(px(r)) })
            })
            .into_any_element()
    }

    /// `.fold-handler`: an 18×16 box (2px left padding) 20px left of the
    /// block, shown while the block is hovered and always once folded. The
    /// triangle turns −90° over .2s ease-out.
    fn fold_button(&self, b: &Block, env: Env, cx: &mut Context<Editor>) -> Option<AnyElement> {
        if env.cell || env.in_callout || self.ghost || !self.ed.core.can_fold(b.id) {
            return None;
        }
        if !b.folded && self.ed.handle_block() != Some(b.id) {
            return None;
        }
        let top = (self.spec_for(b, env).line_height - 16.) / 2.;
        // Grid columns drop the padding; a quote's own children sit left of its bar.
        let (left, pad) = match self.ed.core.parent_of(b.id).map(|p| &p.kind) {
            Some(BlockKind::Column { .. }) => (-20., 0.),
            Some(BlockKind::Quote) => (-34., 2.),
            _ => (-20., 2.),
        };
        let k = match self.ed.fold_anim {
            Some((id, t0)) if id == b.id => (t0.elapsed().as_secs_f32() / 0.2).min(1.),
            _ => 1.,
        };
        let eased = 1. - (1. - k).powi(3);
        let turn = if b.folded { eased } else { 1. - eased };
        let id = b.id;
        Some(
            div()
                // A new id per state, so the open tooltip restarts with the new label.
                .id((if b.folded { "unfold" } else { "fold" }, id.0))
                .group("fold-handler")
                .absolute()
                .left(px(left - self.ed.cursor_control_inset(id)))
                .top(px(top))
                .w(px(16. + pad))
                .h(px(16.))
                .pl(px(pad))
                .cursor_control()
                .child(
                    icon("triangle-down", 16., Theme::icon())
                        .group_hover("fold-handler", |s| s.text_color(Theme::text()))
                        .with_transformation(Transformation::rotate(radians(-std::f32::consts::FRAC_PI_2 * turn))),
                )
                .tip_above(if b.folded { crate::settings::text("展开") } else { crate::settings::text("收起") }, None)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |e, _, window, cx| {
                        cx.stop_propagation();
                        let selection = (e.core.sel, e.core.block_sel);
                        e.core.toggle_fold(id);
                        e.core.fix_selection();
                        e.keep_read_only_fold();
                        e.fold_anim = Some((id, web_time::Instant::now()));
                        if selection == (e.core.sel, e.core.block_sel) {
                            e.changed_preserving_viewport(window, cx);
                        } else {
                            // A caret hidden by the fold was moved to its heading.
                            e.changed(window, cx);
                        }
                    }),
                )
                .into_any_element(),
        )
    }

    fn text_block(&self, b: &Block, env: Env, cx: &mut Context<Editor>) -> AnyElement {
        if crate::settings::feishu() && !cfg!(target_os="ios") { return self.text_block_feishu(b, env, cx); }

        let spec = self.spec_for(b, env);
        let placeholder = match b.kind {
            // Table cells never show the hint (only the caret does).
            BlockKind::Text if !env.cell && (self.caret_in_empty(b) || self.only_empty_block(b)) && self.ed.slash.is_none() && (!cfg!(target_os = "ios") || self.editing_caret()) => {
                Some(crate::settings::text(TEXT_PLACEHOLDER).into())
            }
            // Empty headings always show "H1"…"H9", focused or not.
            BlockKind::Heading { level, .. } if b.text.is_empty() => Some(format!("H{level}").into()),
            _ => None,
        };
        let (lh, size, weight) = (spec.line_height, spec.size, spec.weight);
        let align = if b.align == Align::Justify && (env.cell || matches!(b.kind, BlockKind::Heading { .. })) { Align::Left } else { b.align };
        let mut el = self.text_el(b.id, &b.text, spec, align, placeholder);
        // A doc whose only block is empty shows the "first-line placeholder"
        // instead: #8f959e (measured) and 2px in from the content edge.
        if matches!(b.kind, BlockKind::Text) && self.only_empty_block(b) {
            el.placeholder_color = Some(Theme::text_placeholder());
            el.placeholder_dx = 2.;
        }
        let BlockKind::Heading { .. } = b.kind else {
            return div().child(el).child(self.children_of(b, env, cx)).into_any_element();
        };
        // `.heading-order`: a flex row of number + text, on one baseline.
        let line = match self.ed.heading_orders.get(&b.id) {
            Some(order) => div()
                .flex()
                .child(
                    div()
                        .flex_none()
                        .h(px(lh))
                        .px(px(2.))
                        .mr(px(6.))
                        .rounded(px(2.))
                        .flex()
                        .items_center()
                        .whitespace_nowrap()
                        .font_family(theme::DOC_UI_FONT)
                        .font_weight(weight)
                        .text_size(px(size))
                        .text_color(Theme::text_caption())
                        .child(order.clone()),
                )
                .child(div().flex_1().min_w_0().child(el))
                .into_any_element(),
            None => el.into_any_element(),
        };
        div().child(line).child(self.children_of(b, env, cx)).into_any_element()
    }

    fn children_of(&self, b: &Block, env: Env, cx: &mut Context<Editor>) -> Div {
        if crate::settings::feishu() && !cfg!(target_os="ios") { return self.children_of_feishu(b, env, cx); }

        if b.children.is_empty() || b.folded || self.flat == Some(b.id) {
            // The first child about to be dropped in.
            if b.children.is_empty() && !self.ghost && self.ed.drag_slot_at(Flow::In(b.id)) == Some(0) {
                return div().pl(px(theme::style().num("list.indent"))).child(self.ed.slot_el());
            }
            return div();
        }
        let indent = theme::style().num("list.indent");
        let gap = if b.kind.is_list() { theme::style().list_gap() } else { theme::block_gap() };
        div().pl(px(indent)).mt(px(gap)).child(self.blocks(&b.children, Env { depth: env.depth + 1, width: env.width - indent, ..env }, cx))
    }

    fn list_item(&self, b: &Block, siblings: &[Block], idx: usize, env: Env, cx: &mut Context<Editor>) -> AnyElement {
        if crate::settings::feishu() && !cfg!(target_os="ios") { return self.list_item_feishu(b, siblings, idx, env, cx); }

        let spec = self.spec_for(b, env);
        let lh = spec.line_height;
        let id = b.id;
        // An item that reads right to left (see `text::row_starts`) keeps its
        // marker on the right, beside the text.
        let rtl = b.align == crate::model::Align::Left && super::bidi::rtl_line(b.text.text.split('\n').next().unwrap_or(""));
        let marker: AnyElement = match b.kind {
            // Drawn rather than typeset so the dot size (5.5) and its centring
            // on the line don't depend on how the font's bullet glyph renders.
            // Bullets: text-coloured dots (hollow on the second level).
            BlockKind::Bullet { .. } => {
                let st = theme::style();
                let c = st.color("bullet.color").unwrap_or_else(Theme::text);
                let dash = matches!(b.kind, BlockKind::Bullet { dash: true }) || st.flag("list.dash");
                let marker = if dash {
                    div().w(px(6.)).h(px(1.)).rounded_full().bg(c)
                } else {
                    let dot = div().size(px(5.));
                    match env.depth % 3 {
                        0 => dot.rounded_full().bg(c),
                        1 => dot.rounded_full().border_1().border_color(c),
                        _ => dot.size(px(4.5)).rounded(px(1.)).bg(c),
                    }
                };
                div().w(px(18.)).when(!rtl, |d| d.pl(px(if dash { 7. } else { 5. })).mr(px(6.))).when(rtl, |d| d.pr(px(if dash { 7. } else { 5. })).ml(px(6.)).justify_end()).flex().child(marker.flex_none()).into_any_element()
            }
            BlockKind::Ordered { .. } => div()
                .id(("ordered-number", id.0))
                .rounded(px(3.))
                .when(!self.ed.read_only, |d| d.cursor_control().hover(|s| s.bg(Theme::fill_hover())))
                .on_mouse_down(MouseButton::Left, cx.listener(move |e, ev: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    if !e.read_only { e.open_ordered_number(id, env.depth, ev.position, window, cx); }
                }))
                .min_w(px(18.))
                .px(px(1.))
                .when(!rtl, |d| d.mr(px(6.)))
                .when(rtl, |d| d.ml(px(6.)))
                .whitespace_nowrap()
                .font_family(theme::DOC_UI_FONT)
                .text_size(px(spec.size))
                .text_color(theme::style().color("number.color").unwrap_or_else(Theme::text))
                .child(core::ordered_marker(core::ordered_number(siblings, idx), env.depth))
                .into_any_element(),
            _ => {
                // The task box: a rounded square, hairline grey open,
                // accent-filled with a white check when done.
                let done = matches!(b.kind, BlockKind::Todo { done: true });
                let st = theme::style();
                let (box_size, fill) = (st.num("task.size"), st.color("task.checked").unwrap_or_else(Theme::primary));
                let check = st.color("task.check").unwrap_or_else(gpui::white);
                let circular = st.num("task.radius") >= box_size / 2. - 0.1;
                let task_scale = if cfg!(target_os = "ios") && circular { spec.size / st.num("page.size").max(1.) } else { 1. };
                let box_size = box_size * task_scale;
                div()
                    .id(("todo", id.0))
                    .size(px(box_size))
                    .when(!rtl, |d| d.mr(px(8.)))
                    .when(rtl, |d| d.ml(px(8.)))
                    .rounded(px(st.num("task.radius") * task_scale))
                    .border_1()
                    .when(!done, |d| d.border_color(crate::theme::lift(Theme::todo_box(), 3.)).bg(crate::theme::raised(Theme::bg_body())).hover(|s| s.border_color(Theme::primary())))
                    .when(done, |d| d.border_color(fill).bg(fill))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_control()
                    .when(done, |d| d.child(icon(if circular { "notes-todo-check" } else { "todo-check" }, if circular { box_size } else { (box_size * 13. / 17.).round() }, check)))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |e, _, window, cx| {
                            cx.stop_propagation();
                            crate::gpui_compat::focus(window, &e.focus, cx);
                            e.core.toggle_todo(id);
                            e.changed_preserving_viewport(window, cx);
                        }),
                    )
                    .into_any_element()
            }
        };
        let el = self.text_el(b.id, &b.text, spec, b.align, None);
        // To-do rows get a faint 4px-rounded fill while hovered or holding the caret.
        let todo = matches!(b.kind, BlockKind::Todo { .. });
        let core = &self.ed.core;
        let caret_here = self.focused && core.sel.is_collapsed() && core.sel.head.block == id && !core.in_block_mode();
        div()
            .child(
                div()
                    .id(("row", id.0))
                    .flex()
                    .when(rtl, |d| d.flex_row_reverse())
                    .when(todo, |d| {
                        d.mx(px(-3.))
                            .px(px(3.))
                            .rounded(px(6.))
                            .when(caret_here, |d| d.bg(Theme::block_bg_area()))
                            .hover(|s| s.bg(Theme::block_bg_area()))
                    })
                    .child(
                        div()
                            .flex_none()
                            .h(px(lh))
                            .flex()
                            .items_center()
                            .child(marker),
                    )
                    .child(div().flex_1().min_w_0().child(el)),
            )
            .child(self.children_of(b, env, cx))
            .into_any_element()
    }

    fn code_block(&self, b: &Block, lang: &str, wrap: bool, gap_above: Option<f32>, cx: &mut Context<Editor>) -> AnyElement {
        if crate::settings::feishu() && !cfg!(target_os="ios") { return self.code_block_feishu(b, lang, wrap, cx); }

        let id = b.id;
        let g = SharedString::from(format!("code-{}", id.0));
        let st = theme::style();
        let (code_size, code_line, radius) = (theme::code_size(), theme::code_line(), st.num("pre.radius"));
        let gutter_w = if st.flag("pre.numbers") { GUTTER_W } else { 0. };
        // SF Mono 13 on a 20pt line.
        let spec = TextSpec {
            size: code_size,
            line_height: code_line,
            weight: FontWeight::NORMAL,
            color: Theme::code_text(),
            mono: true,
            strike_all: false,
            wrap,
            letter_spacing: 0.,
            dim_marks: false,
            link_underline: false,
            doc_font: true,
            font: None,
            italic: false,
            font_runs: None,
            metrics: None,
            breaks: None,
            shift: Point::default(),
            caption_math: false,
        };
        // Line numbers follow the wrapped rows of the last layout.
        let rows_per_line: Vec<usize> = {
            let hard = b.text.text.split('\n').count();
            let mut v = vec![1; hard];
            if wrap && let Some(rows) = self.ed.code_rows.get(&id) {
                for (n, r) in v.iter_mut().zip(rows) {
                    *n = (*r).max(1);
                }
            }
            v
        };
        let mut el = self.text_el(id, &b.text, spec, Align::Left, None);
        if lang != "Plain Text" {
            let lang = lang.to_string();
            el.highlight = Some(Box::new(move |t| crate::highlight::spans(&lang, t)));
        }
        // Header: fold triangle, caption at x 29, then the toolbar (22 tall,
        // right-aligned), revealed on hover / while editing.
        let editing = self.focused && self.ed.core.sel.head.block == id;
        let folded = b.folded;
        let compact = !folded && compact_code(b);
        let inside = st.code_tools_inside;
        // Keep the labels above the rim when the paragraph gap is shorter than the tool row.
        let tools_above = gap_above.map_or(COMPACT_CODE_TOOLS_H, |gap| (gap + 5.5).min(COMPACT_CODE_TOOLS_H));
        let show_code = matches!(b.kind, BlockKind::Code { show_code: true, .. });
        let mermaid = !folded && lang == crate::mermaid::LANG;
        // A Mermaid block shows its diagram, under the code while the caret is in it.
        let touch_edit = crate::ui::touch_editor_controls() && !self.ed.read_only;
        let reveal = editing && !self.ed.read_only && !touch_edit;
        let diagram = if mermaid && !show_code { self.diagram(b, reveal, 36., 16., cx) } else { None };
        let (diagram, code_too) = diagram.map_or((None, false), |(d, c)| (Some(d), c));
        // Handle hovered / its menu open (`.hovered`): light blue ring
        // over a clear body so the block tint shows; block-selected: blue
        // border on the gray body.
        let menu_on = matches!(&self.ed.menu, Some(Menu::Block { block, .. }) | Some(Menu::Add { block, .. }) if *block == id);
        let selected = !menu_on && self.selected.contains(&id);
        // Toolbar items sit in a floating white pill (top right).
        let header_btn = |id_s: &'static str| {
            div()
                .id((id_s, id.0))
                .relative()
                .h(px(22.))
                .pl(px(2.))
                .pr(px(4.))
                .flex()
                .items_center()
                .gap(px(4.))
                .rounded(px(4.))
                .text_size(px(14.))
                .line_height(px(22.))
                .text_color(Theme::text_caption())
                .cursor_control()
                .hover(|s| s.bg(Theme::fill_hover_strong()))
                .active(|s| s.bg(crate::theme::adapt(rgba(0x1f232933).into())))
        };
        // 1px divider centred in the 17px gap after a toolbar item.
        let sep = |right: f32| div().absolute().top(px(3.)).right(px(right)).w(px(1.)).h(px(16.)).bg(Theme::line_divider());
        let lang_btn = if folded {
            // Folded: the language is a plain label.
            div()
                .relative()
                .h(px(22.))
                .px(px(4.))
                .flex()
                .items_center()
                .text_size(px(14.))
                .text_color(Theme::text_caption())
                .child(SharedString::from(lang.to_string()))
                .child(sep(-8.))
                .into_any_element()
        } else {
            header_btn("code-lang")
                .px(px(0.))
                .gap(px(0.))
                .text_color(Theme::text())
                .child(div().px(px(4.)).child(SharedString::from(lang.to_string())))
                .child(icon("caret-down", 14., Theme::icon()))
                .child(sep(-8.))
                .child(record_bounds(id, self.ed.lang_btns.clone()))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |e, _, window, cx| {
                        cx.stop_propagation();
                        e.open_lang_menu(id, window, cx);
                    }),
                )
                .into_any_element()
        };
        let caption = self.ed.caption_field(id).map(|f| {
            div()
                .id(("code-caption", id.0))
                .flex_1()
                .min_w(px(50.))
                .ml(px(if inside || compact { 36. } else if gutter_w > 0. { gutter_w + 10. } else { 16. }))
                .mr(px(if inside { 64. } else { 16. }))
                .h(px(if inside { 30. } else { 28. }))
                .flex()
                .child(f)
                // The field takes the click; keep the page from moving the caret.
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|e, _, _, cx| {
                        cx.stop_propagation();
                        e.core.clear_block_sel();
                        e.menu = None;
                        cx.notify();
                    }),
                )
        });
        let fold_btn = div()
            .id(("code-fold", id.0))
            .absolute()
            .when(inside && !folded, |d| d.right(px(30.)))
            .when(!inside || folded, |d| d.left(px(6.)))
            .top(px(if inside { 4. } else if compact { -tools_above } else { 7. }))
            .size(px(24.))
            .when(inside && folded, |d| d.top_0().bottom_0().h_auto())
            .flex()
            .items_center()
            .justify_center()
            .cursor_control()
            .when(!folded, |d| d.opacity(0.).group_hover(g.clone(), |s| s.opacity(1.)))
            .child(
                div()
                    .size(px(16.))
                    .rounded(px(4.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .hover(|s| s.bg(Theme::fill_hover()))
                    .child(icon(if folded { "code-fold-right" } else { "code-fold-down" }, 12., Theme::icon())),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |e, _, window, cx| {
                    cx.stop_propagation();
                    // Saved with the document; a caret in the hidden code leaves for the
                    // block (it opens again if the caret comes back).
                    e.set_code_fold(id, !folded, window, cx);
                }),
            );
        let border = if menu_on {
            Theme::code_hover_ring()
        } else if selected {
            Theme::primary_500()
        } else {
            Theme::code_border()
        };
        // The code block: #FBFBFB in a 1pt rim, radius 6, a #F8F8F8 line-number
        // gutter split off by a hairline.
        let pane = div()
            .relative()
            .when(!compact || inside, |d| d.group(g.clone()))
            .rounded(px(radius))
            .when(inside, |d| d.min_h(px(if cfg!(target_os="ios") { 52. } else { 32. })))
            .border_1()
            .border_color(border)
            .when(!menu_on, |d| d.bg(Theme::code_bg()))
            .when(menu_on, |d| {
                d.child(outer_ring(Theme::code_hover_ring()))
            })
            // With a diagram the gutter runs beside the code only (below).
            .when(!folded && !menu_on && gutter_w > 0. && diagram.is_none(), |d| {
                d.child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left_0()
                        .w(px(gutter_w))
                        .rounded_l(px(radius))
                        .bg(Theme::code_gutter())
                        .border_r_1()
                        .border_color(Theme::code_gutter_line()),
                )
            })
            // Pointer over the block: the rim darkens a step.
            .when(!folded && !menu_on && !selected, |d| d.hover(|s| s.border_color(theme::c(craft::N400))))
            .when(!inside || folded || !compact, |d| d.child(
                div()
                    .absolute()
                    .top(px(if compact && !inside { -tools_above } else { 0. }))
                    .left_0()
                    .right_0()
                    .h(px(if compact { COMPACT_CODE_TOOLS_H } else { 32. }))
                    .pt(px(if compact { 0. } else { 6. }))
                    .when(inside && folded, |d| d.top_0().bottom_0().h_auto().pt(px(0.)))
                    .pr(px(6.))
                    .flex()
                    .items_center()
                    .font_family(theme::DOC_UI_FONT)
                    .when(compact && !editing, |d| d.opacity(0.).group_hover(g.clone(), |s| s.opacity(1.)))
                    .children(caption)
                    .when(!inside && !touch_edit, |d| d.child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(px(17.))
                            .when(!editing, |d| d.opacity(0.).group_hover(g.clone(), |s| s.opacity(1.)))
                            .when(!self.ed.read_only, |d| d.child(lang_btn))
                            .when(!folded && !self.ed.read_only, |d| {
                                d.child(
                                    header_btn("code-wrap")
                                        .child(icon("wrap-text", 14., Theme::icon()))
                                        .child(if wrap { crate::settings::text("取消换行") } else { crate::settings::text("自动换行") })
                                        .child(sep(-3.))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |e, _, window, cx| {
                                                cx.stop_propagation();
                                                e.toggle_code_wrap(id, window, cx);
                                            }),
                                        ),
                                )
                            })
                            .when(mermaid && !self.ed.read_only, |d| {
                                d.child(
                                    header_btn("code-view")
                                        .child(icon(if show_code { "view-preview" } else { "code" }, 14., Theme::icon()))
                                        .child(if show_code { crate::settings::tr("显示图表", "Show diagram") } else { crate::settings::tr("隐藏图表", "Hide diagram") })
                                        .child(sep(-3.))
                                        .on_mouse_down(MouseButton::Left, cx.listener(move |e, _, window, cx| {
                                            cx.stop_propagation();
                                            e.toggle_diagram(id, window, cx);
                                        })),
                                )
                            })
                            .child(
                                header_btn("code-copy")
                                    .child(icon("copy", 14., Theme::icon()))
                                    .child(crate::settings::tr("复制", "Copy"))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |e, _, _, cx| {
                                            cx.stop_propagation();
                                            e.copy_code(id, cx);
                                        }),
                                    ),
                            ),
                    )),
            ))
            .when(!touch_edit, |d| d.child(fold_btn))
            .when(inside && !touch_edit && !self.ed.read_only, |d| d.child(
                div().id(("code-tools", id.0)).absolute().right(px(4.)).top(px(4.)).size(px(crate::mobile::control(24.)))
                    .when(folded, |d| d.top_0().bottom_0().h_auto())
                    .rounded(px(4.)).flex().items_center().justify_center().cursor_pointer()
                    .bg(Theme::code_bg()).hover(|s| s.bg(Theme::fill_hover_strong()))
                    .tip_above(crate::settings::tr("代码块操作", "Code actions"), None)
                    .child(icon("ellipsis", 16., Theme::text_caption()))
                    .on_mouse_down(MouseButton::Left, cx.listener(move |e, _, _, cx| {
                        cx.stop_propagation();
                        #[cfg(target_os = "ios")]
                        { e.open_native_code(id,false,cx); }
                        #[cfg(not(target_os = "ios"))]
                        { e.menu = if matches!(e.menu, Some(Menu::CodeTools { block }) if block == id) { None } else { Some(Menu::CodeTools { block: id }) }; }
                        cx.notify();
                    }))
            ))
            .when(folded, |d| d.child(div().h(px(36.))))
            .when(!folded && (diagram.is_none() || reveal || code_too), |d| {
                d.child(
                    div()
                        .relative()
                        .pt(px(if cfg!(target_os = "ios") && inside && compact { st.num("pre.pad-y").max(14.) } else if cfg!(target_os = "ios") && inside { 48. } else if compact { st.num("pre.pad-y") } else { 36. }))
                        .pb(px(if cfg!(target_os="ios") && inside && compact { st.num("pre.pad-y").max(14.) } else if compact { st.num("pre.pad-y") } else { 12. }))
                        .pr(px(if inside && !touch_edit { 64. } else if compact { st.num("pre.pad-x") } else { 16. }))
                        .flex()
                        .when(!menu_on && gutter_w > 0. && diagram.is_some(), |d| {
                            d.child(div().absolute().top_0().bottom_0().left_0().w(px(gutter_w)).rounded_tl(px(radius)).bg(Theme::code_gutter()).border_r_1().border_color(Theme::code_gutter_line()))
                        })
                        .when(gutter_w == 0., |d| d.pl(px(if compact { st.num("pre.pad-x") } else { 16. })))
                        .when(gutter_w > 0., |d| d.child(
                            // Numbers right-aligned in the gutter, code 10pt past its hairline.
                            div()
                                .flex_none()
                                .w(px(gutter_w))
                                .pr(px(9.))
                                .mr(px(10.))
                                .flex()
                                .flex_col()
                                .items_end()
                                .font_family(theme::MONO_FONT)
                                .text_size(px(12.))
                                .line_height(px(code_line))
                                .text_color(Theme::code_line_number())
                                .children(
                                    rows_per_line
                                        .iter()
                                        .enumerate()
                                        .map(|(i, n)| div().h(px(code_line * *n as f32)).child(format!("{}", i + 1))),
                                ),
                        ))
                        .child(self.code_column(id, wrap, el, 12.)),
                )
            })
            .children(diagram);
        if compact && !inside {
            // Include the tools in the hover area without reserving space inside the code panel.
            div().group(g).pt(px(tools_above))
                .when(gap_above.is_some(), |d| d.mt(px(-tools_above)))
                .child(pane).into_any_element()
        } else {
            pane.into_any_element()
        }
    }
}

/// Code blocks: SF Mono 13 / 20, a 36pt line-number gutter.
const GUTTER_W: f32 = 36.;

impl R<'_> {
    /// A Mermaid block's diagram (mermaid.rs) with its state: below the code
    /// (`below`) while the caret is in the block, else in its place (`top`
    /// clears the toolbar), where a click puts the caret in the code.
    /// The flag: the code shows too (an error with no earlier diagram to keep).
    fn diagram(&self, b: &Block, below: bool, top: f32, side: f32, cx: &mut Context<Editor>) -> Option<(AnyElement, bool)> {
        if b.text.text.trim().is_empty() { return None; }
        let id = b.id;
        // Shrunk to the text column (inside columns or cells it may still clip).
        let avail = (self.ed.content_width() - 2. * side - 2.).max(40.);
        let (shown, note, code_too) = match crate::mermaid::look(id.0, &b.text.text, avail, cx) {
            crate::mermaid::Look::Ready(d) => (Some(d), None, false),
            crate::mermaid::Look::Pending(d) => {
                let note = d.is_none().then(|| crate::settings::tr("正在绘制图表…", "Drawing the diagram…").to_string());
                (d, note, false)
            }
            // With no earlier diagram to keep, the code shows above the error.
            crate::mermaid::Look::Failed(m, d) => {
                let m: Vec<&str> = m.lines().take(6).collect();
                let code_too = d.is_none();
                (d, Some(format!("{}{}", crate::settings::tr("图表有误：", "Diagram error: "), m.join("\n"))), code_too)
            }
        };
        let below = below || code_too;
        let pic = shown.map(|d| {
            let k = (avail / d.size.0).min(1.);
            div().w(px(d.size.0 * k)).h(px(d.size.1 * k)).max_w_full().child(img(d.source()).size_full().object_fit(ObjectFit::Contain))
        });
        Some((
            div()
                .id(("code-diagram", id.0))
                .when(below, |d| d.mt(px(-4.)).pt(px(12.)).border_t_1().border_color(Theme::line_divider()))
                .when(!below, |d| d.pt(px(top)))
                .pb(px(12.))
                .px(px(side))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(8.))
                .children(pic)
                .children(note.map(|n| {
                    div().w_full().font_family(theme::MONO_FONT).text_size(px(12.)).line_height(px(18.)).text_color(Theme::text_caption()).child(n)
                }))
                .when(!below && !self.ed.read_only, |d| {
                    d.cursor_text().on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |e, _, window, cx| {
                            cx.stop_propagation();
                            e.core.clear_block_sel();
                            e.menu = None;
                            e.core.caret_to_end_of(id);
                            if crate::ui::document_touch_layout() { e.touch_controls.begin_editing(); }
                            window.focus(&e.focus, cx);
                            cx.notify();
                        }),
                    )
                })
                .into_any_element(),
            code_too,
        ))
    }
}

impl Editor {
    /// 隐藏图表 / 显示图表 on a Mermaid block: a saved property, like 自动换行.
    pub(super) fn toggle_diagram(&mut self, id: BlockId, window: &mut Window, cx: &mut Context<Self>) {
        if self.read_only { return; }
        self.core.checkpoint(core::EditKind::Other);
        if let Some(b) = self.core.block_mut(id)
            && let BlockKind::Code { show_code, .. } = &mut b.kind
        {
            *show_code = !*show_code;
        }
        self.changed_preserving_viewport(window, cx);
    }

    /// The row of a Mermaid block the caret is in shows its code too.
    fn diagram_nonce(&self, focused: bool) -> Option<(BlockId, u64)> {
        let id = self.core.sel.head.block;
        let on = focused && !self.read_only
            && matches!(self.core.kind_of(id), Some(BlockKind::Code { lang, show_code: false, .. }) if lang == crate::mermaid::LANG);
        on.then(|| (id, 0x6d65_726d_u64.wrapping_mul(id.0 | 1)))
    }
}

pub(super) const TOP: Env = Env { depth: 0, cell: false, table_header: false, color: None, in_callout: false, root: true, column: false, quote: false, width: 0. };

#[cfg(target_os = "ios")]
unsafe extern "C" {
    fn fei_ios_editor_top_inset() -> f32;
    fn fei_ios_editor_bottom_inset() -> f32;
    fn fei_ios_handoff_reading_inset() -> f32;
}

pub(crate) fn editor_chrome_insets() -> (f32, f32) {
    #[cfg(target_os = "ios")]
    unsafe { (fei_ios_editor_top_inset(), fei_ios_editor_bottom_inset()) }
    #[cfg(not(target_os = "ios"))]
    (0., 0.)
}

impl Editor {
    pub(crate) fn set_block_authors(&mut self, authors: Option<crate::block_authors::View>, cx: &mut Context<Self>) {
        if self.block_authors == authors { return; }
        self.block_authors = authors;
        self.author_rail = Default::default();
        cx.notify();
    }

    /// Rebuilds the list items from the document and tells the list which of
    /// them changed (only those are re-measured; off-screen ones keep their
    /// heights).
    fn sync_items(&mut self, focused: bool, cover_h: f32, viewport_width: Pixels) {
        let mut items = vec![Item::Header];
        let mut h = FxHasher::default();
        // Every row re-measures when the text column changes width.
        let seed = (self.layout.ml.to_bits(), self.layout.mr.to_bits(), self.column_max().map(f32::to_bits), self.img.generation, (crate::themes::generation(), self.displayed_theme()), &self.sub_pages, self.links.generation, crate::mermaid::generation());
        seed.hash(&mut h);
        if cfg!(target_os = "ios") {
            f32::from(viewport_width).to_bits().hash(&mut h);
        }
        let seed = h.finish();
        self.core.doc.title.text.len().hash(&mut h);
        self.core.doc.icon.is_some().hash(&mut h);
        self.core.doc.cover.as_ref().map(|_| cover_h.to_bits()).hash(&mut h);
        self.info.hidden.hash(&mut h);
        let (chrome_top, chrome_bottom) = editor_chrome_insets();
        chrome_top.to_bits().hash(&mut h);
        (crate::settings::title_mode(), self.title_hidden()).hash(&mut h);
        let mut keys = vec![h.finish()];
        // The space below the last block changes with 打字机模式 and the page's height.
        let links = self.links_key() ^ (self.below_h.to_bits() as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ self.page_comments_key().rotate_left(17);
        // Rows whose look depends on editor state, not the document.
        let mut nonces = self.grid_overrides();
        nonces.extend(self.image_nonces(focused).into_iter().chain(self.button_nonce()).chain(self.diagram_nonce(focused)));
        // Cloud sync's conflict bars ride on the rows they sit over (the title's on the header).
        let bars = self.place_cloud_bars();
        if bars != 0 {
            nonces.extend(self.cloud_place.at.keys().map(|id| (*id, bars)));
            if !self.cloud_place.head.is_empty() { keys[0] ^= bars; }
        }
        // Walking a long document costs ~1.5ms (1M chars): skip it when
        // nothing the rows depend on changed, as on every scrolling frame.
        let mut fh = FxHasher::default();
        (self.core.generation, seed, keys[0], links, chrome_bottom.to_bits(), &nonces).hash(&mut fh);
        let frame_key = fh.finish();
        if self.items_key == Some(frame_key) {
            self.apply_handoff_scroll();
            return;
        }
        self.items_key = Some(frame_key);
        self.heading_orders = core::heading_orders(&self.core.doc.blocks);
        let orders = &self.heading_orders;
        #[allow(clippy::too_many_arguments)]
        fn rows(list: &[Block], orders: &rustc_hash::FxHashMap<BlockId, String>, path: &mut Vec<usize>, lead: f32, seed: u64, items: &mut Vec<Item>, keys: &mut Vec<u64>) {
            for (n, (ix, gap)) in visible_with_gaps(list, TOP).into_iter().enumerate() {
                let gap = gap + if n == 0 { lead } else { 0. };
                path.push(ix);
                let mut h = FxHasher::default();
                seed.hash(&mut h);
                gap.to_bits().hash(&mut h);
                path.len().hash(&mut h);
                hash_block(&list[ix], orders, &mut h);
                items.push(Item::Block { path: path.clone(), gap });
                keys.push(h.finish());
                if flattens(&list[ix]) {
                    let lead = if list[ix].kind.is_list() { theme::style().flat_list_lead() } else { 8. };
                    rows(&list[ix].children, orders, path, lead, seed, items, keys);
                }
                path.pop();
            }
        }
        rows(&self.core.doc.blocks, orders, &mut vec![], 0., seed, &mut items, &mut keys);
        items.push(Item::Below);
        keys.push(links ^ u64::from(chrome_bottom.to_bits()));
        for (id, nonce) in nonces {
            if let Some(ix) = super::grid::item_containing(&items, &self.core.doc.blocks, id) {
                keys[ix] ^= nonce;
            }
        }

        let old = &self.item_keys;
        let pre = old.iter().zip(&keys).take_while(|(a, b)| a == b).count();
        if pre < old.len() || old.len() != keys.len() {
            let room = old.len().min(keys.len()) - pre;
            let suf = old.iter().rev().zip(keys.iter().rev()).take(room).take_while(|(a, b)| a == b).count();
            let range = pre..old.len() - suf;
            let count = keys.len() - suf - pre;
            // Keep the page still while the item under the top edge changes
            // (the list would otherwise snap to its first line).
            let top = self.list.logical_scroll_top();
            #[cfg(target_os = "ios")]
            self.list.splice_with_estimated_heights(range.clone(), items[pre..pre + count].iter()
                .map(|item| self.estimated_row_height(item, f32::from(viewport_width), cover_h, chrome_top, chrome_bottom)));
            #[cfg(not(target_os = "ios"))]
            self.list.splice(range.clone(), count);
            if range.contains(&top.item_ix) {
                self.list.scroll_to(match count {
                    0 => ListOffset { item_ix: pre, offset_in_item: px(0.) },
                    _ => ListOffset { item_ix: top.item_ix.min(pre + count - 1), offset_in_item: top.offset_in_item },
                });
            }
        }
        // 阅读位置: the document reopens where it was left. Applied here, after
        // the rows are known, because the item count is what `scroll_to` clamps
        // against.
        if let Some((ix, y)) = self.restore_top.take()
            && ix < keys.len()
        {
            self.list.scroll_to(ListOffset { item_ix: ix, offset_in_item: px(y) });
        }
        self.items = items;
        self.item_keys = keys;
        self.apply_handoff_scroll();
    }

    #[cfg(target_os = "ios")]
    fn estimated_row_height(&self, item: &Item, viewport_width: f32, cover_h: f32, chrome_top: f32, chrome_bottom: f32) -> Pixels {
        let Item::Block { path, gap } = item else {
            return px(match item {
                Item::Header => theme::title().line_height + 48. + chrome_top
                    + self.core.doc.cover.as_ref().map_or(0., |_| cover_h),
                _ => 200. + chrome_bottom,
            });
        };
        let Some((&index, parents)) = path.split_last() else { return px(theme::body_line()); };
        let mut blocks = self.core.doc.blocks.as_slice();
        for &index in parents {
            blocks = &blocks[index].children;
        }
        let block = &blocks[index];
        let column = (viewport_width - self.layout.ml - self.layout.mr - 25. * parents.len() as f32).max(64.);
        let text_height = |font_size: f32, line_height: f32, wraps: bool| {
            let lines = block.text.text.split('\n').map(|line| {
                if !wraps { return 1.; }
                let units = line.chars().map(|c| if c.is_ascii() { 0.52 } else { 1. }).sum::<f32>();
                (units * font_size / column).ceil().max(1.)
            }).sum::<f32>();
            lines * line_height
        };
        let height = match &block.kind {
            BlockKind::Heading { level, .. } => {
                let metrics = theme::heading_metrics(*level);
                text_height(metrics.size, metrics.line_height, true)
            }
            BlockKind::Code { wrap, .. } => text_height(theme::code_size(), theme::code_line(), *wrap) + 32.,
            BlockKind::Table(table) => table.rows.len() as f32 * (theme::table_line() + 12.),
            BlockKind::Image { width, height, caption, crop, .. } => {
                super::image::estimated_height(*width, *height, *crop, column)
                    + caption.as_ref().filter(|text| !text.is_empty()).map_or(0., |_| 26.)
            }
            _ => text_height(theme::body_size(), theme::body_line(), true),
        };
        px((height + gap).max(1.))
    }

    /// 外观 › 标题 隐藏 (#558) leaves the title out while it has text and the caret is elsewhere.
    pub(super) fn title_hidden(&self) -> bool {
        crate::settings::title_mode() == 2 && !self.core.doc.title.is_empty() && self.core.sel.head.block != TITLE
    }

    /// The list item showing `id` (the deepest row on its path).
    pub(super) fn item_of(&self, id: BlockId) -> Option<usize> {
        if id == TITLE {
            return Some(0);
        }
        super::grid::item_containing(&self.items, &self.core.doc.blocks, id)
    }

    fn apply_handoff_scroll(&mut self) {
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        if let Some((block, row)) = self.handoff_scroll {
            #[cfg(target_os = "ios")]
            let inset = unsafe { fei_ios_handoff_reading_inset() };
            #[cfg(target_os = "macos")]
            let inset = 0.;
            // A cold Handoff may reach the editor before UIKit attaches it
            // to the document route and lays out the navigation bar.
            if inset < 0. { return; }
            self.handoff_scroll = None;
            let item_ix = block.and_then(|block| self.item_of(block)).unwrap_or_else(|| row.min(self.items.len().saturating_sub(2)));
            self.list.scroll_to(ListOffset { item_ix, offset_in_item: px(0.) });
            if inset > 0. { self.list.scroll_by(-px(inset + 12.)); }
        }
    }

    fn render_item(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        self.tables.row_at(ix);
        let Some(item) = self.items.get(ix).cloned() else { return div().into_any_element() };
        if let Item::Block { path, .. } = &item {
            let mut list = self.core.doc.blocks.as_slice();
            let mut b = None;
            for &i in path {
                b = list.get(i);
                list = b.map_or(&[][..], |b| b.children.as_slice());
            }
            if let Some(&top) = path.first() {
                let r = self.rendered_top.get().map_or((top, top), |(a, z)| (a.min(top), z.max(top)));
                self.rendered_top.set(Some(r));
            }
            let found = b.map(super::caption::captions_in).unwrap_or_default();
            if !found.is_empty() {
                self.ensure_captions(found, window, cx);
            }
        }
        let mut r = R {
            ed: self,
            units: self.frame.units.clone(),
            eqnos: self.frame.eqnos.clone(),
            focused: self.frame.focused,
            selected: self.frame.selected.clone(),
            targets: RefCell::new(vec![]),
            #[cfg(any(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync")))]
            cursor_texts: RefCell::default(),
            flat: None,
            cache: self.cache.clone(),
            bounds: self.block_bounds.clone(),
            ghost: false,
        };
        let mut cover = None;
        #[cfg(any(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync")))]
        let mut margin_owner = (TITLE, TITLE);
        let content = match item {
            Item::Header => {
                // The page title above the document body.
                let mut spec = TextSpec::body();
                spec.size = theme::title().size;
                spec.line_height = theme::title().line_height;
                spec.weight = FontWeight(theme::style().num("title.weight"));
                if let Some(c) = theme::style().color("title.color") { spec.color = c; }
                let tf = theme::title_font();
                if tf != theme::body_font() { spec.font = Some(tf); }
                cover = self.cover_el(window, cx);
                let bars = self.cloud_bars_el(None, false, cx);
                let top = if crate::ui::web_compact() { 18. }
                    else if cfg!(target_os = "ios") { (f32::from(window.viewport_size().height) - spec.line_height - 8.).clamp(0., 32.) }
                    else { theme::style().num("page.top").max(32.) };
                let header = div().relative().group("doc-header").pt(px(top))
                    .children(bars.map(|bar| div().pt(px(16.)).child(bar)))
                    .children(self.header_entries(window, cx))
                    .children(self.author_legend());
                if self.title_hidden() {
                    header.children(self.doc_icon_el(cx).map(|icon| div().pb(px(8.)).child(icon)))
                        .children(self.props_el(cx))
                        .into_any_element()
                } else {
                    header.pb(px(theme::title_gap_for(theme::style())))
                        .child(
                            div().relative().flex().items_start()
                                .child(record_bounds(TITLE, self.block_bounds.clone()))
                                .children(self.block_comment_marker(TITLE, cx))
                                .children(self.doc_icon_el(cx))
                                .child(div().flex_1().min_w_0().child(r.text_el(TITLE, &self.core.doc.title, spec, Align::Left, Some(crate::settings::text("请输入标题").into())))),
                        )
                        .children(self.props_el(cx))
                        .into_any_element()
                }
            }
            Item::Block { path, gap } => {
                let Some((&bi, outer)) = path.split_last() else { return div().into_any_element() };
                let mut list = self.core.doc.blocks.as_slice();
                // Depth of the outermost selected ancestor, whose highlight
                // spans its children's rows too.
                let mut sel_depth = None;
                // Rows of a dragged block's subtree go with it.
                let mut dimmed = false;
                // A dropped block gliding in takes the rows under it along.
                let mut glide = None;
                // Ancestors whose background spans this row.
                let mut bgs = vec![];
                for (d, &i) in outer.iter().enumerate() {
                    let Some(b) = list.get(i) else { return div().into_any_element() };
                    if sel_depth.is_none() && r.selected.contains(&b.id) {
                        sel_depth = Some(d);
                    }
                    if let Some(fill) = b.bg.as_ref().filter(|_| b.kind.takes_bg()).and_then(|c| theme::block_bg(&c.0)) {
                        bgs.push((d, fill));
                    }
                    dimmed |= self.is_dragged(b.id);
                    if glide.is_none() && self.gliding(b.id) {
                        glide = Some(b.id);
                    }
                    list = &b.children;
                }
                let Some(b) = list.get(bi) else { return div().into_any_element() };
                let depth = outer.len();
                let root_ix = path[0];
                let root = self.core.doc.blocks[root_ix].id;
                let last_row = !matches!(self.items.get(ix + 1), Some(Item::Block { path: next, .. }) if next.first() == Some(&root_ix));
                #[cfg(any(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync")))]
                { margin_owner = (root, b.id); }
                let author_margin = self.author_margin(root, b.id, depth == 0, last_row, gap, cx);
                // 版本历史 显示改动: this block is new or was rewritten here.
                if let Some(fill) = self.mark_fill(b.id) { bgs.push((depth, fill)) }
                r.flat = flattens(b).then_some(b.id);
                let ends = |d: usize| !matches!(self.items.get(ix + 1), Some(Item::Block { path: next, .. }) if next.starts_with(&path[..=d]));
                let last = sel_depth.is_some_and(ends);
                let shift = self.drawn_shift(Flow::Rows, ix, glide.unwrap_or(b.id));
                let row = div()
                    .relative()
                    .pt(px(gap))
                    .pl(px(25. * depth as f32))
                    .when(dimmed, |d| d.opacity(0.))
                    .children(bgs.into_iter().map(|(d, fill)| {
                        div()
                            .absolute()
                            .top_0()
                            .bottom_0()
                            .left(px(25. * d as f32 - 2.))
                            .right(px(-2.))
                            .when(ends(d), |e| e.rounded_b(px(3.)))
                            .bg(fill)
                    }))
                    .child(r.block(b, list, bi, Env { depth, root: depth == 0, width: self.layout.content - 25. * depth as f32, ..TOP }, gap, cx))
                    .children(author_margin)
                    .when_some(sel_depth, |d, sd| {
                        d.child(
                            div()
                                .absolute()
                                .top_0()
                                .bottom_0()
                                .left(px(25. * sd as f32 - 2.))
                                .right(px(-2.))
                                .when(last, |d| d.rounded_b(px(self.block_tint().1)))
                                .bg(self.block_tint().0),
                        )
                    });
                if self.drag_fx_moving() {
                    window.request_animation_frame();
                }
                let (over, under) = (self.cloud_bars_el(Some(b.id), false, cx), self.cloud_bars_el(Some(b.id), true, cx));
                if over.is_none() && under.is_none() { Shift::wrap(row, shift) } else {
                    let left = 25. * depth as f32;
                    div().w_full().children(over.map(|o| div().pt(px(gap)).pl(px(left)).child(o))).child(Shift::wrap(row, shift)).children(under.map(|u| div().pl(px(left)).child(u))).into_any_element()
                }
            }
            Item::Below => div()
                .id("below")
                .w_full()
                .children(self.page_comments(window, cx))
                .children(self.refs_list(window, cx))
                .child(div().h(px(self.below_h + editor_chrome_insets().1)).w_full())
                .on_mouse_down(MouseButton::Left, cx.listener(Self::on_click_below))
                .into_any_element(),
        };
        #[cfg(any(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync")))]
        let content = match self.cursor_margin(margin_owner, r.cursor_texts.into_inner(), cx) {
            Some(margin) => div().relative().child(content).child(margin).into_any_element(),
            None => content,
        };
        let targets = r.targets.into_inner();
        self.handle_targets.extend(targets);
        self.spell_kick(cx);
        let opacity = self.item_opacity(ix);
        let top = self.tables.row_top.clone();
        let padded = div().w_full().pl(px(self.layout.ml)).pr(px(self.layout.mr)).when(opacity < 1., |d| d.opacity(opacity))
            .when(matches!(self.items.get(ix), Some(Item::Block { .. })), |d| d.child(canvas(move |b, _, _| top.set(Some(b.top())), |_, _, _, _| {}).absolute().top_0().left_0()))
            .child(content);
        if ix == 0 && cfg!(target_os = "ios") {
            div().w_full().pt(px(editor_chrome_insets().0)).children(cover).child(padded).into_any_element()
        } else {
            match cover {
                // The cover spans the whole pane, above the padded header.
                Some(c) => div().w_full().child(c).child(padded).into_any_element(),
                None => padded.into_any_element(),
            }
        }
    }


    pub(super) fn usable_viewport(&self) -> Bounds<Pixels> {
        let raw = self.list.viewport_bounds();
        let (top, bottom) = editor_chrome_insets();
        let tools=if crate::ui::document_touch_layout(){self.touch_controls.inset()}else{px(0.)};
        Bounds::new(point(raw.left(), raw.top() + px(top)), size(raw.size.width, (raw.size.height - px(top + bottom)-tools).max(px(1.))))
    }

    fn caret_rect(&self, p: Pos) -> Option<Bounds<Pixels>> {
        self.cache.borrow().get(&p.block).map(|l| {
            let at = if self.caret_row_end == Some((p.block, p.offset)) {
                l.position_at_row_end(p.offset)
            } else {
                l.position_for(p.offset)
            };
            Bounds::new(at, size(px(2.), l.line_height))
        })
    }

    fn editing_rect(&self) -> Option<Bounds<Pixels>> {
        if let Some(selection) = self.core.block_sel {
            return self.block_bounds.borrow().get(&selection.head).copied();
        }
        let head = self.core.sel.head;
        self.caret_rect(head).or_else(|| self.img.boxes.borrow().get(&head.block).copied())
    }

    fn reading_anchor(&self, top: Pixels) -> Option<(Pos, Pixels, usize)> {
        let layouts = self.cache.borrow();
        let (&id, text) = layouts.iter()
            .filter(|(_, text)| text.bounds.top() <= top && text.bounds.bottom() > top)
            .min_by_key(|(id, text)| (text.bounds.left(), id.0))?;
        let row = text.rows.iter().find(|row| text.bounds.top() + row.y + row.h > top)?;
        Some((Pos::new(id, row.range.start), text.bounds.top() + row.y + row.base_dy - top, row.range.end))
    }

    fn preserve_viewport_on_resize(&mut self, view: Bounds<Pixels>, window: &Window) {
        let flow = (self.layout.content, theme::body_size(), theme::body_line());
        let target = self.core.block_sel.map_or(self.core.sel.head, |b| Pos::new(b.head, 0));
        let visible = !self.read_only && self.editing_rect().is_some_and(|rect| {
            rect.top() >= view.top() && rect.top() + rect.size.height.min(view.size.height) <= view.bottom()
        });
        let mut editing = (visible && self.focus.is_focused(window)).then_some(target);
        let mut reading = self.reading_anchor(view.top());
        let mut reveal_frames = 0;
        if let Some(previous) = &self.viewport_anchor {
            let reflowed = previous.flow != flow || previous.size.width != view.size.width;
            if !self.read_only && previous.editing == Some(target)
                && matches!(self.reveal, None | Some((Reveal::Caret, _)))
            {
                // The list, keyboard guide and line wrapping can settle on
                // different frames. Retain the target through those layouts.
                reveal_frames = if reflowed || previous.size.height != view.size.height {
                    4
                } else {
                    previous.reveal_frames.saturating_sub(1)
                };
                if reveal_frames > 0 {
                    editing = Some(target);
                    if !visible && self.reveal.is_none() { self.reveal = Some((Reveal::Caret, 0)); }
                }
            } else if self.reveal.is_none() && reflowed && previous.editing.is_none()
                && let Some((pos, y, _)) = previous.reading
            {
                reading = previous.reading;
                self.reveal = Some((Reveal::Reading(pos, y), 0));
            }
        }
        self.viewport_anchor = Some(ViewportAnchor { flow, size: view.size, reading, editing, reveal_frames });
    }

    #[cfg(all(target_os = "ios", feature = "mobile-qa"))]
    pub(crate) fn mobile_document_viewport_probe(&self) -> serde_json::Value {
        let view = self.usable_viewport();
        let selection = self.core.sel;
        let caret = self.editing_rect().map(|b| [f32::from(b.top() - view.top()), f32::from(b.size.height)]);
        let reading = self.reading_anchor(view.top()).map(|(p, y, end)| (p, f32::from(y), end));
        let blocks = self.block_bounds.borrow();
        let mut board = None;
        let mut visible_blocks = Vec::new();
        let mut block_order = Vec::new();
        self.core.doc.for_each_block(|b| {
            block_order.push(b.id.0);
            let Some(rect) = blocks.get(&b.id) else { return };
            let bounds = [rect.left(), rect.top(), rect.size.width, rect.size.height].map(f32::from);
            if matches!(b.kind, BlockKind::Board(_)) { board = Some(bounds); }
            if rect.bottom() > view.top() && rect.top() < view.bottom() && visible_blocks.len() < 32 {
                let bold: Vec<_> = b.text.spans().filter_map(|(range,marks)| marks.bold.then_some([range.start,range.end])).collect();
                let runs: Vec<_> = b.text.spans().map(|(r,m)| serde_json::json!({"start":r.start,"end":r.end,"bold":m.bold,"italic":m.italic,"underline":m.underline,"strike":m.strike,"code":m.code,"color":m.text_color.as_ref().map(|c|&c.0),"highlight":m.bg_color.as_ref().map(|c|&c.0),"link":m.link})).collect();
                let layout = self.cache.borrow();
                let atoms: Vec<_> = b.text.spans().filter_map(|(range,marks)| {
                    let kind = match &marks.inline.as_ref()?.kind {
                        InlineKind::Button(_) => "button", InlineKind::Reminder(_) => "reminder",
                        InlineKind::Equation(_) => "equation", InlineKind::File(_) => "file-preview", _ => return None,
                    };
                    let pos = super::core::Pos::new(b.id,range.start);
                    let rect = self.button_rect(pos).or_else(|| layout.get(&b.id)?.rects_for(range).into_iter().next())?;
                    let bounds = [rect.left(),rect.top(),rect.size.width,rect.size.height].map(f32::from);
                    Some(serde_json::json!({"kind":kind,"rect":bounds}))
                }).collect();
                visible_blocks.push(serde_json::json!({"kind":format!("{:?}",b.kind),"text":b.text.text.chars().take(80).collect::<String>(),"rect":bounds,"bold":bold,"runs":runs,"atoms":atoms}));
            }
        });
        serde_json::json!({
            "emojiChoice": self.emoji_first_result.get().filter(|_| self.callout_emoji_picker_open()).map(|(glyph, rect)| {
                let bounds = [rect.left(),rect.top(),rect.size.width,rect.size.height].map(f32::from);
                serde_json::json!({"glyph":glyph,"rect":bounds})
            }),
            "touchControls": &*self.touch_controls.hits.borrow(),
            "reading":reading,"selection":selection,"caret":caret,"board":board,"blocks":visible_blocks,"blockOrder":block_order,"databaseOpen":self.table_open(),
            "body":self.core.doc.plain_text().chars().take(12000).collect::<String>(),"marked":self.marked.is_some(),"editing":!self.read_only,
            "viewport":[f32::from(view.top()),f32::from(view.size.width),f32::from(view.size.height)]
        })
    }

    /// 打字机模式 applies: the caret is a caret in an editable page, not a
    /// selection, a word the input method is composing, or a mouse drag.
    pub(super) fn typewriter_on(&self) -> bool {
        crate::settings::typewriter() && !self.read_only && self.marked.is_none() && !self.dragging
            && self.core.block_sel.is_none() && self.core.cell_sel.is_none() && self.core.sel.is_collapsed()
    }

    /// 放大 / 缩小 from `pt` to `next`: the text glides there (`tick_zoom`) and the line being
    /// read stays where it is. A caret on the page keeps its height (in 打字机模式 the middle);
    /// otherwise the line in the page's middle does. A step taken while one glides goes on from
    /// where that one is, holding the same line.
    pub fn start_zoom(&mut self, pt: f32, next: f32) {
        let (hold, pin) = match self.zoom_anim { Some(a) => (a.hold, a.pin), None => (self.zoom_hold(), None) };
        let pin = pin.or_else(|| self.zoom_pin(hold?));
        let now = self.zoom_anim.map_or(pt, |a| a.now);
        self.zoom_anim = Some(ZoomAnim { from: now, to: next, now, start: web_time::Instant::now(), hold, pin });
    }

    fn zoom_hold(&self) -> Option<Reveal> {
        let view = self.list.viewport_bounds();
        let h = self.core.sel.head;
        let at = self.cache.borrow().get(&h.block).map(|l| l.position_for(h.offset).y);
        if let Some(y) = at.filter(|y| *y >= view.top() && *y < view.bottom()) && self.core.block_sel.is_none() {
            return Some(if self.typewriter_on() { Reveal::Caret } else { Reveal::At(f32::from(y - view.top())) });
        }
        // The innermost block across the middle, else the one nearest it.
        let mid = view.center().y;
        let bounds = self.block_bounds.borrow();
        let (id, b) = bounds.iter().filter(|(_, b)| b.top() <= mid && b.bottom() > mid).min_by(|a, b| f32::from(a.1.size.height).total_cmp(&f32::from(b.1.size.height)))
            .or_else(|| bounds.iter().min_by(|a, b| f32::from((a.1.center().y - mid).abs()).total_cmp(&f32::from((b.1.center().y - mid).abs()))))?;
        let share = if b.size.height > px(0.) { f32::from(mid - b.top()) / f32::from(b.size.height) } else { 0. };
        Some(Reveal::Keep(*id, share, f32::from(mid - view.top())))
    }

    /// `hold` as the list's row it falls in: the row, the share of its height (its gap above
    /// included) and px below the page's top.
    fn zoom_pin(&self, hold: Reveal) -> Option<(usize, f32, f32)> {
        let view = self.list.viewport_bounds();
        let (block, y) = match hold {
            Reveal::At(y) => (self.core.sel.head.block, y),
            Reveal::Keep(id, _, y) => (id, y),
            _ => return None,
        };
        let ix = self.item_of(block)?;
        let Some(Item::Block { path, gap }) = self.items.get(ix) else { return None };
        let mut list = self.core.doc.blocks.as_slice();
        let mut row = None;
        for &i in path { row = list.get(i); list = row.map_or(&[][..], |b| b.children.as_slice()); }
        let b = self.block_bounds.borrow().get(&row?.id).copied()?;
        let (top, h) = (f32::from(b.top() - view.top()) - gap, f32::from(b.size.height) + gap);
        (h > 0.).then(|| (ix, (y - top) / h, y))
    }

    /// A frame of 放大 / 缩小: the size this frame draws at, the top row scaled with it before the
    /// rows are laid out and the held line put back exactly once they are (`apply_reveal`).
    fn tick_zoom(&mut self, window: &mut Window) {
        let Some(mut a) = self.zoom_anim else { return };
        let t = (a.start.elapsed().as_secs_f32() / ZOOM_SECS).min(1.);
        let pt = if t >= 1. { a.to } else { a.from + (a.to - a.from) * (1. - (1. - t).powi(3)) };
        crate::themes::set_doc_live(if t >= 1. { 0. } else { pt });
        if pt != a.now {
            match a.pin {
                #[cfg(not(fei_uikit))]
                Some((ix, share, y)) => self.list.keep_at(ix, share, px(y)),
                #[cfg(fei_uikit)]
                Some((ix, share, y)) => {
                    if let Some(bounds) = self.list.bounds_for_item(ix) {
                        self.list.scroll_to(ListOffset { item_ix: ix, offset_in_item: bounds.size.height * share - px(y) });
                    }
                }
                // Nothing to hold on the page: the top row keeps its share scrolled past.
                None => {
                    let top = self.list.logical_scroll_top();
                    self.list.scroll_to(ListOffset { item_ix: top.item_ix, offset_in_item: top.offset_in_item * (pt / a.now) });
                }
            }
        }
        a.now = pt;
        if let Some(r) = a.hold {
            self.reveal = Some((r, 0));
            // 打字机模式: on the middle at once, not a glide.
            self.tw_snap = matches!(r, Reveal::Caret);
        }
        self.zoom_anim = (t < 1.).then_some(a);
        window.request_animation_frame();
    }

    /// 放大 / 缩小's percentage in the note's corner.
    /// A pinch over the note, as `amount` steps of 放大 (up) or 缩小: whole steps go to the window's ZoomInText / ZoomOutText, as ⌘+ and ⌘− do; a part
    /// waits for the rest of the gesture, and turning back starts afresh (group report).
    pub(super) fn zoom_gesture(&mut self, amount: f32, window: &mut Window, cx: &mut App) {
        if amount == 0. { return }
        if amount.signum() != self.zoom_acc.signum() { self.zoom_acc = 0. }
        self.zoom_acc += amount;
        while self.zoom_acc.abs() >= 1. {
            let up = self.zoom_acc > 0.;
            self.zoom_acc -= self.zoom_acc.signum();
            if up { window.dispatch_action(Box::new(crate::zoom::ZoomInText), cx) } else { window.dispatch_action(Box::new(crate::zoom::ZoomOutText), cx) }
        }
    }

    pub fn show_zoom_badge(&mut self, pct: u32, cx: &mut Context<Self>) {
        self.zoom_badge = Some((pct, web_time::Instant::now()));
        cx.notify();
    }

    /// For scripts (`caret`): the caret line's middle and the page's height,
    /// both from the page's top, and the page's top in the window, as last drawn.
    #[cfg(feature = "devtools")]
    pub fn caret_probe(&self) -> Option<(f32, f32, f32)> {
        let h = self.core.sel.head;
        let view = self.list.viewport_bounds();
        let y = self.cache.borrow().get(&h.block).map(|l| l.position_for(h.offset).y + l.line_height / 2.)?;
        Some((f32::from(y - view.top()), f32::from(view.size.height), f32::from(view.top())))
    }

    /// devtools `sel`: the caret's unit (in document order), offset, x and y on the page, the
    /// text just after it, and the goal column `j`/`k` keep.
    #[cfg(feature = "devtools")]
    pub fn sel_probe(&self) -> String {
        let h = self.core.sel.head;
        let unit = self.core.units().iter().position(|u| u.id == h.block).map_or(-1, |i| i as i64);
        let at = self.cache.borrow().get(&h.block).map(|l| l.position_for(h.offset)).map_or((-1., -1.), |p| (f32::from(p.x), f32::from(p.y)));
        let next: String = self.core.text_of(h.block).map(|t| t.text[h.offset.min(t.len())..].chars().take(6).collect()).unwrap_or_default();
        format!("unit {unit} off {} x {:.1} y {:.1} goal {:?} next {next:?}", h.offset, at.0, at.1, self.goal_x.map(f32::from))
    }

    /// 段落聚焦: the rows that stay clear, first to last (the title is row 0):
    /// the caret's, or every one the selection spans. `None` dims nothing.
    fn lit_rows(&self) -> Option<(usize, usize)> {
        if !crate::settings::paragraph_focus() || self.read_only { return None }
        let (a, b) = match self.core.block_sel {
            Some(s) => (s.anchor, s.head),
            None => (self.core.sel.anchor.block, self.core.sel.head.block),
        };
        let (a, b) = (self.item_of(a)?, self.item_of(b)?);
        Some((a.min(b), a.max(b)))
    }

    /// 段落聚焦's opacity for row `ix`, easing over `FOCUS_FADE` from the rows
    /// lit before (丰富 motion; 克制 switches at once).
    fn item_opacity(&self, ix: usize) -> f32 {
        let Some(now) = self.lit else { return 1. };
        let at = |r: (usize, usize)| if (r.0..=r.1).contains(&ix) { 1. } else { FOCUS_DIM };
        match self.lit_fade {
            Some((before, t0)) => {
                let k = (t0.elapsed().as_secs_f32() / FOCUS_FADE).min(1.);
                let (from, to) = (at(before), at(now));
                from + (to - from) * (1. - (1. - k).powi(3))
            }
            None => at(now),
        }
    }

    /// Follows the selection to the rows 段落聚焦 keeps clear (before the list
    /// draws). Turning it on or off eases too: off is every row lit.
    fn sync_lit(&mut self, window: &mut Window) {
        const ALL: (usize, usize) = (0, usize::MAX);
        let (to, from) = (self.lit_rows().unwrap_or(ALL), self.lit.unwrap_or(ALL));
        if to != from {
            self.lit_fade = crate::settings::motion_high().then(|| (from, web_time::Instant::now()));
            self.lit = Some(to);
        }
        if let Some((_, t0)) = self.lit_fade {
            if t0.elapsed().as_secs_f32() < FOCUS_FADE { window.request_animation_frame(); return }
            self.lit_fade = None;
        }
        if self.lit == Some(ALL) { self.lit = None }
    }

    /// The space below the last block: 200px, or with 打字机模式 half the page,
    /// so the last line can come up to the middle too. Read before the list
    /// draws (its state is borrowed while it does) and kept in `below_h`.
    fn below_height(&self) -> f32 {
        let half = f32::from(self.list.viewport_bounds().size.height) * TYPEWRITER_LINE;
        if crate::settings::typewriter() && !self.read_only { 200f32.max((half / 8.).ceil() * 8.) } else { 200. }
    }

    /// Applies the pending scroll request against this frame's layout. A
    /// target outside the rendered items is first brought on screen by its
    /// item and refined on the next frame.
    fn apply_reveal(&mut self, window: &mut Window) {
        let view = self.usable_viewport();
        #[cfg(target_os = "ios")]
        if let Some(find) = &mut self.find && find.native_viewport != Some(view.size) {
            find.native_viewport = Some(view.size);
            if let Some((id, range)) = find.current.and_then(|index|find.matches.get(index)) {
                self.reveal = Some((Reveal::Find(Pos::new(*id,range.start)),0));
            }
        }
        #[cfg(target_os = "ios")]
        let resized = self.viewport_anchor.as_ref().is_some_and(|previous|previous.size != view.size);
        self.preserve_viewport_on_resize(view, window);
        #[cfg(target_os = "ios")]
        if resized && !self.read_only {
            let selected = self.core.block_sel.map_or(self.core.sel.head.block,|s|s.head);
            let object = self.inspected_block().or_else(|| self.core.kind_of(selected)
                .filter(|k|matches!(k,BlockKind::Countdown(_) | BlockKind::Image {..} | BlockKind::File(_))).map(|_|selected));
            if let Some(id) = object {
                let fits = self.block_bounds.borrow().get(&id).is_some_and(|r| r.top() >= view.top()
                    && r.top()+r.size.height.min(view.size.height) <= view.bottom()+px(1.));
                if !fits { self.reveal = Some((Reveal::Block(id),0)); }
            }
        }
        let Some((req, tries)) = self.reveal.take() else { return };
        let mut view = view;
        #[cfg(not(target_os = "ios"))]
        if let Some(top) = self.key_bar_top(window) && top < view.bottom() {
            view.size.height = (top - view.top()).max(px(0.));
        }
        let (block, target) = match req {
            Reveal::Caret | Reveal::At(_) => (self.core.block_sel.map_or(self.core.sel.head.block, |b| b.head), self.editing_rect()),
            Reveal::Find(p) | Reveal::Reading(p, _) => (p.block, self.caret_rect(p)),
            Reveal::Block(id) | Reveal::BoardReturn(id, _) | Reveal::Keep(id, ..) => (id, self.block_bounds.borrow().get(&id).copied()),
        };
        let Some(t) = target else {
            if tries < 3
                && let Some(ix) = self.item_of(block)
            {
                self.list.scroll_to(ListOffset { item_ix: ix, offset_in_item: px(0.) });
                self.reveal = Some((req, tries + 1));
                // A caret off the page lands in the middle in one go, not a glide from the top.
                self.tw_snap = true;
                // `refresh` is a no-op while drawing.
                window.request_animation_frame();
            }
            return;
        };
        let margin = px(40.).min(((view.size.height - t.size.height) / 2.).max(px(0.)));
        // 打字机模式: a caret (not a selection, nor a word being composed) keeps
        // its line in the middle; a line taller than the page reveals as usual.
        let tw = matches!(req, Reveal::Caret) && self.typewriter_on() && t.size.height <= view.size.height - margin * 2.;
        let d = match req {
            Reveal::Caret if tw => {
                let d = t.center().y - (view.top() + view.size.height * TYPEWRITER_LINE);
                if d.abs() < px(1.) { px(0.) } else { d }
            }
            Reveal::Caret if t.top() < view.top() + margin => t.top() - (view.top() + margin),
            Reveal::Caret if t.bottom() > view.bottom() - margin => {
                (t.bottom() - (view.bottom() - margin)).min(t.top() - view.top() - margin)
            }
            Reveal::Caret => px(0.),
            // The iOS navigator docks below the document, above the keyboard.
            Reveal::Find(_) if cfg!(target_os = "ios") => t.top() - (view.top() + px(16.).min(((view.size.height - t.size.height) / 2.).max(px(0.)))),
            Reveal::At(y) => t.top() - (view.top() + px(y)),
            Reveal::Keep(_, share, y) => t.top() + t.size.height * share - (view.top() + px(y)),
            // The find box covers the top right of the page.
            // 打字机模式 brings a find hit to the middle too, where the caret will write.
            Reveal::Find(_) if crate::settings::typewriter() && !self.read_only => t.center().y - (view.top() + view.size.height * TYPEWRITER_LINE),
            Reveal::Find(_) if t.top() >= view.top() + px(250.) && t.bottom() <= view.bottom() - margin => px(0.),
            Reveal::Find(_) => t.top() - (view.top() + view.size.height / 2.),
            Reveal::Block(_) => t.top() - view.top() - px(24.),
            Reveal::BoardReturn(_, y) => {
                let visible = px(44.).min(view.size.height);
                let y = y.clamp(visible.min(t.size.height) - t.size.height, view.size.height - visible);
                t.top() - view.top() - y
            }
            Reveal::Reading(_, y) => t.top() - view.top() - y,
        };
        let at = self.list.scroll_px_offset_for_scrollbar().y;
        // The page's start or end held the last glide steps: the line goes no
        // further. (Some frames draw before a step lands: one still frame is no stop.)
        let still = self.glide.map_or(0, |(_, before, n)| if (at - before).abs() < px(0.25) { n + 1 } else { 0 });
        let held = tw && still >= 3;
        // The caret's line is (or is on its way to) the middle: a resize keeps it there.
        if matches!(req, Reveal::Caret) { self.tw_centred = tw; }
        // A window resize, the sidebar or 专注模式 reflowed the page: no glide.
        let snap = std::mem::take(&mut self.tw_snap);
        if d == px(0.) || held {
            self.glide = None;
        } else {
            // 丰富 glides there (the rest of the way shrinks by e^(−t/60ms),
            // re-aimed each frame as the text moves); 克制 jumps, and so does a
            // jump of more than a page (a big paste, undo far away).
            let step = match tw && crate::settings::motion_high() && !snap && d.abs() <= view.size.height {
                true => {
                    let dt = self.glide.map_or(1. / 60., |(t, _, _)| t.elapsed().as_secs_f32().min(0.05));
                    let s = d * (1. - (-dt / 0.06).exp());
                    if s.abs() < px(1.) { d } else { s }
                }
                false => d,
            };
            self.list.scroll_by(step);
            self.glide = (step != d).then(|| (web_time::Instant::now(), at, still));
            if self.glide.is_some() { self.reveal = Some((req, 0)); }
            window.request_animation_frame();
        }
        if matches!(req, Reveal::Find(_) | Reveal::Block(_))
            && let Some((table, _, _)) = self.core.cell_of(block)
            && let Some((scroll, _)) = self.tables.hscroll.borrow().get(&table)
        {
            let bounds = scroll.bounds();
            let offset = scroll.offset();
            let dx = if t.left() < bounds.left() || t.size.width > bounds.size.width { bounds.left() - t.left() }
                else { (bounds.right() - t.right()).min(px(0.)) };
            let x = (offset.x + dx).clamp(-crate::gpui_compat::max_scroll_x(scroll), px(0.));
            if x != offset.x { scroll.set_offset(point(x, offset.y)); window.request_animation_frame(); }
        }
        // Unwrapped code scrolls sideways to keep the caret (or find hit) in view.
        if matches!(req, Reveal::Caret | Reveal::Find(_))
            && let Some((scroll, _)) = self.code_hscroll.borrow().get(&block)
        {
            let (b, off, max) = (scroll.bounds(), scroll.offset(), crate::gpui_compat::max_scroll_x(scroll));
            let pad = px(16.);
            let dx = if t.left() < b.left() + pad { b.left() + pad - t.left() } else if t.right() > b.right() - pad { b.right() - pad - t.right() } else { px(0.) };
            let x = (off.x + dx).clamp(-max, px(0.));
            if dx != px(0.) && x != off.x {
                scroll.set_offset(point(x, off.y));
                window.request_animation_frame();
            }
        }
    }

    fn render_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page_top = self.list.logical_scroll_top();
        self.sync_crop(window, cx);
        self.tick_image_ui(window, cx);
        self.tick_props_ui(window, cx);
        // Overlays are positioned from last frame's layout, so build them
        // before the caches are reset for this frame.
        self.refresh_author_rail();
        let author_detail = self.author_detail(window, cx);
        let comment_detail = self.comment_detail(window, cx);
        let overlays = self.render_overlays(window, cx);
        let comments = self.comment_layer(window, cx);
        let lightbox = self.lightbox_el(window, cx);
        let board = self.board_el();
        self.sync_tables(window, cx);
        let probes = std::mem::take(&mut *self.probes.borrow_mut());
        let origin0 = self.content_origin.get();
        let zoom_badge = self.zoom_badge_el(window);
        // 框选's box: the blocks' selected fill, edged.
        let marquee = self.marquee_box().map(|b| {
            let o = self.rel(b.origin);
            div().absolute().left(o.x).top(o.y).w(b.size.width).h(b.size.height).rounded(px(2.)).bg(Theme::block_selected().opacity(0.5)).border_1().border_color(Theme::block_selected())
        });
        let find_box = self.find_box(window, cx);
        self.tick_zoom(window);
        if std::mem::take(&mut self.autoscroll) && self.reveal.is_none() {
            self.reveal = Some((Reveal::Caret, 0));
        }
        // 打字机模式: a page resized (the window, the sidebar, 专注模式) under a
        // centred caret keeps its line in the middle, at once.
        let size = window.viewport_size();
        if self.tw_size.replace(size).is_some_and(|was| was != size) && self.tw_centred && self.typewriter_on() && self.reveal.is_none() {
            self.reveal = Some((Reveal::Caret, 0));
            self.tw_snap = true;
        }
        // The handle floats above everything (deferred), so the page viewport
        // doesn't clip it: hide it once its block's top scrolls out of view.
        let viewport = self.list.viewport_bounds();
        self.hover_clipped = self
            .hover
            .and_then(|id| self.block_bounds.borrow().get(&id).copied())
            .is_some_and(|b| b.top() < viewport.top() || b.top() + px(26.) > viewport.bottom());
        self.code_rows = code_rows(&self.cache.borrow());
        // Sets the margins `sync_items` keys on.
        self.update_catalogue(window);
        let catalogue = self.render_catalogue(window, cx);
        // Reads last frame's bar segments.
        self.table_autoscroll(window);
        self.block_autoscroll(window);
        self.tick_drag_fx(window);
        self.text_autoscroll(window, cx);
        self.tick_drop_flash(window);
        if let Some((_, t0)) = self.fold_anim {
            if t0.elapsed().as_secs_f32() >= 0.2 {
                self.fold_anim = None;
            }
            window.request_animation_frame();
        }
        self.cache.borrow_mut().clear();
        self.block_bounds.borrow_mut().clear();
        self.rendered_top.set(None);
        self.tables.page = (self.list.logical_scroll_top(), f32::from(self.list.viewport_bounds().size.height).max(f32::from(window.viewport_size().height)));
        self.tables.row_top.set(None);
        self.tables.geo.borrow_mut().clear();
        self.tables.stuck.borrow_mut().clear();
        self.img.boxes.borrow_mut().clear();

        if self.tick_grid_animations() {
            window.request_animation_frame();
        }
        let focused = self.focus.is_focused(window);
        // The which-key card goes when the note or the window loses the focus: it does not wait to come back.
        let active = window.is_window_active();
        if (!focused || (self.which_key.2 && !active)) && (self.which_key.0 || self.which_key.1.is_some()) { self.which_key.0 = false; self.which_key.1 = None; }
        self.which_key.2 = active;
        #[cfg(not(target_os = "ios"))]
        self.touch_frame(focused, window, cx);
        self.below_h = self.below_height();
        self.sync_items(focused, super::cover::cover_height(window), window.viewport_size().width);
        self.sync_lit(window);
        let generation = self.core.generation;
        let (units, eqnos) = match self.frame.generation == Some(generation) {
            true => (self.frame.units.clone(), self.frame.eqnos.clone()),
            false => (Rc::new(self.core.units()), Rc::new(equation_numbers(&self.core.doc))),
        };
        // Walking a long document for the selected blocks costs ~10ms
        // (1M chars): only when the selection or the document changed.
        let selection = self.core.block_sel;
        // A native callout inspector owns a block selection for its commands. Show
        // the actual fill and border while editing them; keep the model selection.
        #[cfg(target_os = "ios")]
        let selection = selection.filter(|s| !self.previewing_callout_colors(s));
        let selected = if self.frame.generation == Some(generation) && self.frame.sel == selection {
            self.frame.selected.clone()
        } else if selection.is_some() {
            Rc::new(self.core.block_sel_ids().into_iter().collect())
        } else {
            Rc::default()
        };
        self.frame = Frame { generation: Some(generation), units, eqnos, selected, sel: selection, focused };
        // Filled in as the list renders its visible items.
        self.handle_targets.clear();

        let entity = cx.entity();
        let focus = self.focus.clone();
        let dragging = self.dragging;
        let col_dragging = self.col_drag.is_some();
        let col_overlay = self.col_drag_overlay();
        let table_dragging = self.tables.drag.is_some();
        let table_overlay = self.table_drag_overlay();
        let block_dragging = self.block_drag.is_some();
        let block_overlay = self.block_drag_overlay(cx);
        let image_dragging = self.resizing_image() || self.crop_dragging();
        let cover_grab = self.cover_grabbed();
        let image_layer = self.image_drag_layer();
        let file_line = self.file_drop_line();
        let pointer_hidden = self.pointer_hidden;
        let read_only = self.read_only;
        let takes_text = !read_only && self.vim_accepts_text();
        #[cfg(not(target_os = "ios"))]
        let ime_off = focused && self.vim_wants_ime_off();
        let vim_keys = !read_only && !takes_text;
        let vim_corner = (focused && !self.history_drawer && self.vim_enabled()).then(|| {
            div().absolute().bottom(px(12.)).right(px(34.)).flex().flex_col().items_end().gap(px(6.))
                .children(self.render_which_key()).children(self.render_vim_badge())
        });
        let flash = self.render_flash_overlay(cx);
        let origin = self.content_origin.clone();
        let pane0 = self.pane_size();
        let link_rects = self.pointer_rects();
        let root_canvas = canvas(
            move |b, window, _| {
                origin.set(b.origin);
                link_rects.into_iter().map(|r| window.insert_hitbox(r, HitboxBehavior::Normal)).collect::<Vec<_>>()
            },
            move |bounds, link_hitboxes, window, cx| {
                if takes_text {
                    window.handle_input(&focus, ElementInputHandler::new(bounds, entity.clone()), cx);
                }
                #[cfg(target_family = "wasm")]
                if !read_only && crate::ui::document_touch_layout() {
                    super::selection_handles::paint(&entity, window, cx);
                    let editor = entity.clone();
                    window.on_mouse_event(move |event: &TouchDragEvent, phase, w, cx| {
                        if !phase.bubble() { return; }
                        editor.update(cx, |ed, cx| {
                            match event.phase {
                                TouchPhase::Started if !w.default_prevented() && ed.menu.is_none() => {
                                    let Some((fixed, offset)) = ed.hit_selection_handle(event.start_position) else { return };
                                    ed.core.break_coalescing(); ed.handle_drag = Some((fixed, offset, ed.core.sel));
                                }
                                TouchPhase::Moved => {
                                    let Some((fixed, offset, _)) = ed.handle_drag else { return };
                                    if let Some((pos, _)) = ed.pos_at_row(event.position - offset)
                                        && ed.core.cell_of(pos.block) == ed.core.cell_of(fixed.block) {
                                        ed.core.sel = super::core::Selection { anchor: fixed, head: pos };
                                        ed.core.pending_marks = None;
                                    }
                                }
                                TouchPhase::Cancelled if ed.handle_drag.is_some() => {
                                    if let Some((_, _, before)) = ed.handle_drag.take() { ed.core.sel = before; }
                                }
                                TouchPhase::Ended if ed.handle_drag.take().is_some() => {}
                                _ => return,
                            }
                            w.prevent_default(); cx.stop_propagation(); cx.notify();
                        });
                    });
                    let editor = entity.clone();
                    window.on_mouse_event(move |event: &LongPressEvent, phase, window, cx| {
                        if !phase.bubble() || window.default_prevented() { return; }
                        editor.update(cx, |ed,cx| {
                            match event.phase {
                                TouchPhase::Started if ed.menu.is_none() && !ed.composing() && bounds.contains(&event.start_position) && !ed.touch_controls.contains(event.start_position) => {
                                    if let Some(at) = ed.button_under(event.start_position)
                                        && ed.core.button_at(at).is_some() {
                                        ed.btn_press_reset();
                                        ed.open_button_panel(at, window, cx);
                                        window.capture_long_press(&editor);
                                        window.prevent_default(); cx.stop_propagation(); return;
                                    }
                                    let Some((pos, _)) = ed.pos_at_row(event.start_position) else { return };
                                    let Some(text) = ed.core.text_of(pos.block) else { return };
                                    let word = super::core::word_at(&text.text, pos.offset);
                                    if word.is_empty() { return; }
                                    ed.touch_panel_open = false;
                                    crate::gpui_compat::focus(window, &ed.focus, cx);
                                    ed.core.clear_block_sel();
                                    ed.set_caret(super::core::Pos::new(pos.block, word.start), false);
                                    ed.core.sel.head = super::core::Pos::new(pos.block, word.end);
                                    ed.dragging = false; ed.toolbar_hidden = false;
                                    window.capture_long_press(&editor);
                                }
                                TouchPhase::Moved if window.has_long_press_capture(&editor) => {
                                    if let Some((pos, _)) = ed.pos_at_row(event.position) { ed.set_caret(pos, true); }
                                }
                                TouchPhase::Ended if window.has_long_press_capture(&editor) => {}
                                _ => return,
                            }
                            window.prevent_default();
                            cx.stop_propagation();
                            cx.notify();
                        });
                    });
                }
                #[cfg(target_os = "ios")]
                super::touch_native::paint(&entity,bounds,window,cx);
                {
                    if (cfg!(target_os = "ios") || crate::ui::document_touch_layout()) && entity.read(cx).mobile_block_picking && !read_only {
                        let editor = entity.clone();
                        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                            if phase != DispatchPhase::Capture || event.button != MouseButton::Left || !bounds.contains(&event.position) { return; }
                            editor.update(cx, |ed,cx| {
                                if ed.mobile_block_picking && !ed.touch_controls.contains(event.position) && ed.list.viewport_bounds().contains(&event.position) {
                                    window.prevent_default();
                                    cx.stop_propagation();
                                    ed.pick_mobile_block(event.position,window,cx);
                                }
                            });
                        });
                    }
                }
                #[cfg(not(target_os = "ios"))]
                {
                    window.set_ime_active(!(ime_off && window.is_window_active()));
                    // A pinch over the note zooms its text, as ⌘+ / ⌘− do, and never scrolls it: `PINCH_STEP`
                    // of a pinch is one step (a board or a 数据库 in front keeps its own). ⌘-wheel only scrolls:
                    // zooming on it surprised people (group report, 2026-12-04).
                    const PINCH_STEP: f32 = 0.08;
                    let e = entity.clone();
                    window.on_mouse_event(move |ev: &PinchEvent, phase, window, cx| {
                        if phase != DispatchPhase::Capture || !bounds.contains(&ev.position) { return }
                        cx.stop_propagation();
                        e.update(cx, |ed, cx| ed.zoom_gesture(ev.delta / PINCH_STEP, window, cx));
                    });
                }
                // Links point (`cursor: pointer`).
                for h in &link_hitboxes {
                    window.set_cursor_style(CursorStyle::PointingHand, h);
                }
                {
                    let ed = entity.read(cx);
                    let stale = ed.content_origin.get() != origin0
                        || bounds.size != pane0
                        || probes.iter().any(|(p, v)| ed.probe(*p) != *v)
                        || code_rows(&ed.cache.borrow()) != ed.code_rows;
                    if stale {
                        // Painting: `refresh` would be dropped.
                        let e = entity.clone();
                        window.on_next_frame(move |_, cx| e.update(cx, |_, cx| cx.notify()));
                    }
                }
                if pointer_hidden {
                    crate::gpui_compat::hide_cursor(cx);
                    let e = entity.clone();
                    window.on_mouse_event(move |_: &MouseMoveEvent, phase, _, cx| {
                        if phase == DispatchPhase::Bubble {
                            e.update(cx, |ed, cx| {
                                ed.pointer_hidden = false;
                                cx.notify();
                            });
                        }
                    });
                }
                // GPUI touch selection. The native Apple shell uses touch_native.
                #[cfg(not(target_os = "ios"))]
                {
                    let e = entity.clone();
                    window.on_mouse_event(move |ev: &LongPressEvent, phase, window, cx| {
                        if phase == DispatchPhase::Bubble && (ev.phase != TouchPhase::Started || bounds.contains(&ev.start_position)) {
                            e.update(cx, |ed, cx| ed.on_long_press(ev, window, cx));
                        }
                    });
                    let e = entity.clone();
                    window.on_mouse_event(move |ev: &TouchDragEvent, phase, window, cx| {
                        if phase == DispatchPhase::Bubble && (ev.phase != TouchPhase::Started || bounds.contains(&ev.start_position)) {
                            e.update(cx, |ed, cx| ed.on_touch_drag(ev, window, cx));
                        }
                    });
                }
                if dragging {
                    let e = entity.clone();
                    window.on_mouse_event(move |ev: &MouseMoveEvent, phase, _, cx| {
                        if phase == DispatchPhase::Bubble {
                            e.update(cx, |ed, cx| match ev.pressed_button {
                                Some(MouseButton::Left) => ed.drag_to(ev.position, cx),
                                // The button went up somewhere we didn't see.
                                _ => ed.end_drag(None, cx),
                            });
                        }
                    });
                    let e = entity.clone();
                    window.on_mouse_event(move |ev: &MouseUpEvent, phase, _, cx| {
                        if phase == DispatchPhase::Bubble {
                            e.update(cx, |ed, cx| ed.end_drag(Some(ev.position), cx));
                        }
                    });
                }
                if col_dragging {
                    let e = entity.clone();
                    window.on_mouse_event(move |ev: &MouseMoveEvent, phase, window, cx| {
                        if phase == DispatchPhase::Bubble {
                            e.update(cx, |ed, cx| match ev.pressed_button {
                                Some(MouseButton::Left) => ed.col_drag_to(ev.position.x, cx),
                                _ => ed.end_col_drag(window, cx),
                            });
                        }
                    });
                    let e = entity.clone();
                    window.on_mouse_event(move |_: &MouseUpEvent, phase, window, cx| {
                        if phase == DispatchPhase::Bubble {
                            e.update(cx, |ed, cx| ed.end_col_drag(window, cx));
                        }
                    });
                }
                if table_dragging {
                    let e = entity.clone();
                    window.on_mouse_event(move |ev: &MouseMoveEvent, phase, window, cx| {
                        if phase == DispatchPhase::Bubble {
                            e.update(cx, |ed, cx| ed.table_drag_move(ev.position, ev.pressed_button == Some(MouseButton::Left), window, cx));
                        }
                    });
                    let e = entity.clone();
                    window.on_mouse_event(move |_: &MouseUpEvent, phase, window, cx| {
                        if phase == DispatchPhase::Bubble {
                            e.update(cx, |ed, cx| ed.end_table_drag(window, cx));
                        }
                    });
                }
                if block_dragging {
                    let e = entity.clone();
                    window.on_mouse_event(move |ev: &MouseMoveEvent, phase, window, cx| {
                        if phase == DispatchPhase::Bubble {
                            e.update(cx, |ed, cx| ed.block_drag_move(ev.position, ev.pressed_button == Some(MouseButton::Left), window, cx));
                        }
                    });
                    let e = entity.clone();
                    window.on_mouse_event(move |ev: &MouseUpEvent, phase, window, cx| {
                        if phase == DispatchPhase::Bubble {
                            e.update(cx, |ed, cx| ed.end_block_drag(Some(ev.position), window, cx));
                        }
                    });
                }
                if cover_grab {
                    // 调整图片位置 follows the pointer outside the cover.
                    let e = entity.clone();
                    window.on_mouse_event(move |ev: &MouseMoveEvent, phase, _, cx| {
                        if phase == DispatchPhase::Bubble {
                            e.update(cx, |ed, cx| match ev.pressed_button {
                                Some(MouseButton::Left) => ed.cover_drag_to(ev.position, cx),
                                _ => ed.end_cover_grab(cx),
                            });
                        }
                    });
                    let e = entity.clone();
                    window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                        if phase == DispatchPhase::Bubble {
                            e.update(cx, |ed, cx| ed.end_cover_grab(cx));
                        }
                    });
                }
                if image_dragging {
                    // The handle or crop box keeps following the pointer
                    // outside the page.
                    let e = entity.clone();
                    window.on_mouse_event(move |ev: &MouseMoveEvent, phase, window, cx| {
                        if phase == DispatchPhase::Bubble {
                            e.update(cx, |ed, cx| match ev.pressed_button {
                                Some(MouseButton::Left) if ed.resizing_image() => ed.resize_to(ev.position, ev.modifiers.shift, cx),
                                Some(MouseButton::Left) => ed.crop_drag_to(ev.position, ev.modifiers.shift, cx),
                                _ => {
                                    ed.end_resize(window, cx);
                                    ed.end_crop_drag(cx);
                                }
                            });
                        }
                    });
                    let e = entity.clone();
                    window.on_mouse_event(move |_: &MouseUpEvent, phase, window, cx| {
                        if phase == DispatchPhase::Bubble {
                            e.update(cx, |ed, cx| {
                                ed.end_resize(window, cx);
                                ed.end_crop_drag(cx);
                            });
                        }
                    });
                }
                entity.update(cx, |ed, cx| {
                    ed.start_downloads(cx);
                    ed.start_thumbs(cx);
                    // A notify during the draw is dropped (even a deferred
                    // one); send it from a task, after the frame.
                    if ed.update_active() {
                        cx.spawn(async |this, cx| this.update(cx, |_, cx| cx.notify())).detach();
                    }
                    ed.apply_reveal(window);
                });
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();

        let root = div()
            .key_context(if read_only { "EditorRO" } else if vim_keys { "EditorVim" } else { "Editor" })
            .on_key_down(cx.listener(|ed, ev: &KeyDownEvent, window, cx| {
                if ed.read_only {
                    if ed.focus.is_focused(window) { ed.read_only_key(ev, cx); }
                } else {
                    ed.handle_vim_key(ev, window, cx);
                }
            }))
            .track_focus(&self.focus)
            .size_full()
            .relative()
            // No fill of its own: the note panel behind it is white and rounded.
            .font_family(theme::ui_family())
            .text_color(Theme::text())
            .on_mouse_move(cx.listener(Self::on_hover_move))
            .on_scroll(cx.listener(move |ed, _: &ScrollEvent, _, _| {
                ed.wheel_stops_glide();
                // Nested scrolling must not hide the handle on a stationary page.
                if (crate::FEI_MAC || crate::WEB_LIBRARY) && ed.hover.is_some() && ed.menu.is_none()
                    && !ed.dragging && ed.block_drag.is_none() && ed.tables.drag.is_none()
                    && ed.list.logical_scroll_top() != page_top {
                    ed.hover = None;
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|ed, ev: &MouseUpEvent, window, cx| {
                    ed.end_resize(window, cx);
                    ed.end_crop_drag(cx);
                    ed.end_col_drag(window, cx);
                    ed.end_table_drag(window, cx);
                    ed.end_block_drag(Some(ev.position), window, cx);
                    ed.button_release(ev.position, cx);
                    ed.gap_release(ev.position, window, cx);
                    ed.end_drag(Some(ev.position), cx);
                    #[cfg(target_os = "ios")]
                    if ev.click_count >= 2 && !ed.core.sel.is_collapsed() { ed.present_touch_menu(ev.position,cx); }
                    #[cfg(not(target_os = "ios"))]
                    ed.touch_up(ev, window, cx);
                }),
            );
        self.register_actions(root, cx)
            .child(
                div()
                    .id("editor-page")
                    .size_full()
                    // The note's own labels (list numbers, captions) keep the
                    // platform face; the menus over it follow 界面字体.
                    .font_family(theme::DOC_UI_FONT)
                    .cursor(CursorStyle::IBeam)
                    .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
                    .on_mouse_down(MouseButton::Right, cx.listener(Self::on_right_click))
                    .on_drag_move(cx.listener(Self::file_drag_move))
                    .on_drop(cx.listener(Self::drop_files))
                    .child(list(self.list.clone(), cx.processor(Self::render_item)).size_full()),
            )
            .map(|el| {
                #[cfg(target_os = "ios")]
                let el = el.when(super::touch_native::native_scroll_enabled(), |el| el.child(super::touch_native::native_scroll_surface()));
                el
            })
            .children(comments)
            .when(!self.platform_vertical_scrollbar(), |el| el.child(self.page_scrollbar()))
            .children(file_line)
            .children(catalogue)
            .children(overlays)
            .children(author_detail)
            .children(comment_detail)
            .children(col_overlay)
            .children(table_overlay)
            .children(block_overlay)
            .children(image_layer)
            .children(flash)
            .children(if zoom_badge.is_some() { None } else { vim_corner })
            .children(if zoom_badge.is_none() { self.word_counter() } else { None })
            .children(zoom_badge)
            .children(marquee)
            .children(find_box)
            .children(lightbox)
            .children(board)
            .child(root_canvas)
    }
}

/// Wrapped rows per hard line of every laid-out code block.
fn code_rows(cache: &HashMap<BlockId, super::text::TextLayout>) -> HashMap<BlockId, Vec<usize>> {
    cache.iter().filter(|(_, l)| l.mono).map(|(id, l)| (*id, l.rows_per_line())).collect()
}

impl Editor {
    pub(super) fn with_object_attribution(&self, id: BlockId, body: AnyElement) -> AnyElement {
        use crate::block_authors::BlockAuthors;
        let Some(BlockAuthors::Insertion { kind, author }) = self.block_authors.as_ref().and_then(|view| view.get(&id)) else { return body; };
        if self.preview || self.core.kind_of(id).is_none_or(|current| std::mem::discriminant(current) != *kind) {
            return body;
        }
        div().relative().size_full().child(body).child(
            div().absolute().bottom(px(8.)).left(px(12.)).flex().items_center().gap(px(5.))
                .text_color(Theme::text_caption()).text_size(px(11.))
                .child(div().size(px(6.)).rounded_full().bg(author.color()))
                .child(crate::localized_format!("{} 插入", "Inserted by {}", author.label())),
        ).into_any_element()
    }
}

// Virtualized rows resolve their metrics during layout and their colors during paint.
struct ThemedPage { style: Option<&'static crate::themes::Style>, child: AnyElement }

impl Element for ThemedPage {
    type RequestLayoutState = ();
    type PrepaintState = ();
    fn id(&self) -> Option<ElementId> { None }
    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> { None }
    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        (crate::themes::with_style(self.style, || self.child.request_layout(window, cx)), ())
    }
    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) {
        crate::themes::with_style(self.style, || { self.child.prepaint(window, cx); });
    }
    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), _: &mut (), window: &mut Window, cx: &mut App) {
        crate::themes::with_style(self.style, || self.child.paint(window, cx));
    }
}

#[cfg(target_os = "ios")]
impl IntoElement for ThemedPage {
    type Element = Self;
    fn into_element(self) -> Self { self }
}

impl Render for Editor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(target_os = "ios")]
        { self.publish_native_find(cx); self.publish_native_comments(window, cx); }
        self.refresh_comment_groups();
        let t0 = web_time::Instant::now();
        // A board open over the whole window covers the note: only the board
        // renders (the note would otherwise be laid out again on every frame
        // the board draws, and its keys and pointer handlers sit under it).
        #[cfg(target_os = "ios")]
        if self.board_open() || self.table_open() { super::touch_native::clear_native_scroll_layout(); }
        // Which caption (if any) is being typed in this frame. Captions that
        // are not focused render their inline formulas instead of the source.
        let editing = self.captions.iter()
            .find(|(_, (f, _))| f.read(cx).focus_handle(cx).is_focused(window))
            .map(|(id, _)| *id);
        self.caption_editing = (!self.read_only).then_some(editing).flatten();
        let editor = if self.board_open() {
            div().size_full().children(self.board_el()).into_any_element()
        } else if self.personal_database {
            self.product_database(window, cx)
        } else if self.table_open() {
            div().size_full().children(self.table_el()).into_any_element()
        } else {
            let style = crate::themes::document_style(self.displayed_theme());
            let child = crate::themes::with_style(style, || self.render_editor(window, cx).into_any_element());
            ThemedPage { style, child }.into_any_element()
        };
        #[cfg(not(target_os = "ios"))]
        let el = if let Some(comments) = self.comment_panel(window, cx) {
            div().relative().size_full().child(editor).child(comments).into_any_element()
        } else { editor };
        #[cfg(target_os = "ios")]
        let el = editor;
        crate::devtools::RENDER_NS.fetch_add(t0.elapsed().as_nanos() as u64, std::sync::atomic::Ordering::Relaxed);
        el
    }
}

impl Editor {
    /// 版本历史 显示改动: the fill behind a block this snapshot added or
    /// rewrote. None while the toggle is off (the map itself is dropped).
    pub(super) fn mark_fill(&self, id: BlockId) -> Option<Hsla> {
        use fdl_core::changes::Change;
        Some(match self.diff_marks.as_ref()?.get(&id)? {
            Change::Added => crate::theme::ca(crate::theme::craft::old::G500, 0.10),
            Change::Changed => crate::theme::ca(crate::theme::craft::old::O500, 0.12),
        })
    }

    /// "N 字" chip at the bottom right while text is selected (§2).
    fn word_counter(&self) -> Option<AnyElement> {
        #[cfg(target_os = "ios")]
        if self.mobile_block_picking { return None; }
        let n = if let Some(sel) = self.core.block_sel {
            // Walking a long document for the selected blocks costs ~10ms
            // (1M chars): once per selection and edit, not every frame.
            let key = (self.core.generation, sel);
            match self.sel_words.get() {
                Some((k, n)) if k == key => n,
                _ => {
                    let n = self.core.block_sel_ids().iter().filter_map(|id| self.core.block(*id)).map(|b| crate::docinfo::blocks_word_count(std::slice::from_ref(b))).sum();
                    self.sel_words.set(Some((key, n)));
                    n
                }
            }
        } else if self.core.sel.is_collapsed() {
            return None;
        } else {
            crate::docinfo::word_count(&self.core.selected_text())
        };
        // Selection word count at the note's bottom right: an outline xs
        // button's face (1px `border`, shadow-xs, radius 8, text-xs), not a
        // button; opaque (`background`) as it floats over the text.
        Some(
            div()
                .absolute()
                .bottom(px(10.))
                .right(px(34.))
                .h(px(24.))
                .px(px(8.))
                .flex()
                .items_center()
                .rounded(px(8.))
                .bg(crate::design::color::background())
                .border_1()
                .border_color(crate::design::color::border())
                .shadow(crate::design::shadow::xs())
                .font_family(crate::theme::ui_family())
                .text_size(px(12.))
                .text_color(crate::design::color::muted_foreground())
                .child(crate::settings::localized(crate::settings::lang(), "{n} 字", || format!("{n} 字"), || format!("{n} {}", if n == 1 { "word" } else { "words" })))
                .into_any_element(),
        )
    }

    /// 放大 / 缩小's percentage at the note's bottom right (shadcn's `Badge`), a
    /// second, then it fades.
    fn zoom_badge_el(&self, window: &mut Window) -> Option<AnyElement> {
        let (pct, t0) = self.zoom_badge.as_ref()?;
        let e = t0.elapsed().as_secs_f32();
        if e >= ZOOM_BADGE + 0.2 { return None }
        window.request_animation_frame();
        let a = if e > ZOOM_BADGE { (ZOOM_BADGE + 0.2 - e) / 0.2 } else { 1. };
        Some(div().absolute().bottom(px(12.)).right(px(34.)).opacity(a).child(crate::design::Badge::new(format!("{pct}%"))).into_any_element())
    }
}

/// A divider (`hr`) in the theme's line style and width, centred in `height`.
fn divider(height: f32, color: Hsla) -> AnyElement {
    div()
        .h(px(height))
        .w_full()
        .child(
            canvas(
                |_, _, _| {},
                move |b, _, window, _| {
                    let y = b.center().y;
                    let st = theme::style();
                    let w = st.num("hr.width");
                    match st.line("hr.style") {
                        crate::themes::LineStyle::Dotted => {
                            let n = (f32::from(b.size.width) / 5.).floor() as usize;
                            let left = b.left() + (b.size.width - px(5. * n as f32 - 3.5)) / 2.;
                            for i in 0..n {
                                let x = left + px(5. * i as f32);
                                window.paint_quad(fill(Bounds::new(point(x, y - px(w / 2.)), size(px(w), px(w))), color).corner_radii(px(w / 2.)));
                            }
                        }
                        crate::themes::LineStyle::Solid => window.paint_quad(fill(Bounds::new(point(b.left(), y - px(w / 2.)), size(b.size.width, px(w))), color)),
                        crate::themes::LineStyle::Dashed => {
                            let mut x = b.left();
                            while x < b.right() {
                                window.paint_quad(fill(Bounds::new(point(x, y - px(w / 2.)), size(px(6.).min(b.right() - x), px(w))), color));
                                x += px(10.);
                            }
                        }
                    }
                },
            )
            .size_full(),
        )
        .into_any_element()
}

/// How long 放大 / 缩小's percentage stays before it fades (s).
const ZOOM_BADGE: f32 = 1.;

impl R<'_> {
fn spec_for_feishu(&self, b: &Block, env: Env) -> TextSpec {
        // The feishu base only supplies defaults: whatever the theme sets wins, as on craft.
        let st = theme::style();
        let mut spec = TextSpec::body();
        if env.cell {
            spec.size = theme::doc_len(st.num("table.size"));
            spec.line_height = theme::doc_len(st.num("table.line-height"));
            if env.table_header && crate::editor_theme::style().bold_table_headings { spec.weight = FontWeight::BOLD; }
        }
        if let BlockKind::Heading { level, .. } = b.kind {
            let m = theme::heading_metrics(level);
            spec.size = m.size;
            spec.line_height = m.line_height;
            spec.weight = theme::heading_weight(level);
            spec.letter_spacing = spec.size * -0.02;
            if let Some(c) = theme::heading_color(level) { spec.color = c; }
            let f = theme::heading_font(level);
            if f != theme::body_font() { spec.font = Some(f); }
        }
        spec.dim_marks = env.quote;
        if env.quote {
            spec.italic = st.flag("quote.italic");
        }
        if let Some(c) = env.color {
            spec.color = c;
        }
        if let BlockKind::Todo { done: true } = b.kind {
            spec.color = Theme::todo_done();
            spec.strike_all = st.flag("done.strike");
        }
        footnote_def_style(b, &mut spec, Theme::text_caption());
        spec
    }
}

/// A Markdown footnote's `[^id]: …` line: as footnotes are set, smaller (.875em) and in the caption colour.
fn footnote_def_style(b: &Block, spec: &mut TextSpec, caption: Hsla) {
    if b.kind != BlockKind::Text || fdl_core::paste::footnote_def(&b.text.text).is_none() { return }
    spec.size *= 0.875;
    spec.line_height *= 0.875;
    spec.color = caption;
}

impl R<'_> {
pub(super) fn block_feishu(&self, b: &Block, siblings: &[Block], idx: usize, env: Env, cx: &mut Context<Editor>) -> AnyElement {
        if !env.cell && !env.in_callout && !matches!(b.kind, BlockKind::Column { .. }) && !self.ghost {
            self.targets.borrow_mut().push(b.id);
        }
        let content: AnyElement = match &b.kind {
            BlockKind::Text | BlockKind::Heading { .. } => self.text_block(b, env, cx),
            BlockKind::Bullet { .. } | BlockKind::Ordered { .. } | BlockKind::Todo { .. } => self.list_item(b, siblings, idx, env, cx),
            BlockKind::Code { lang, wrap, .. } => self.code_block(b, lang, *wrap, None, cx),
            BlockKind::Quote => {
                let st = theme::style();
                let (indent, bar) = (st.num("quote.indent"), st.num("quote.bar"));
                div()
                    .relative()
                    .pl(px(indent))
                    .child(div().absolute().left_0().top_0().bottom_0().w(px(bar)).rounded(px((bar / 2.).min(1.))).bg(Theme::quote_bar()))
                    .child(self.blocks(&b.children, Env { color: st.color("quote.color").or(env.color), quote: true, width: env.width - indent, ..env }, cx))
                    .into_any_element()
            }
            BlockKind::Callout { emoji, bg, border, text_color, .. } => {
                // No colour of its own: the base's light orange, or the theme's.
                let bgc = bg.as_ref().and_then(|c| theme::callout_bg(&c.0)).or_else(|| theme::callout_bg("light-orange")).unwrap_or(theme::c(0xfff5eb));
                let bc = border.as_ref().and_then(|c| theme::callout_border(&c.0)).or_else(|| theme::callout_border("orange")).unwrap_or(theme::c(0xfed4a4));
                let tc = text_color.as_ref().and_then(|c| theme::text_color(&c.0)).or(env.color);
                let id = b.id;
                // `.docx-callout-block.hovered` (handle menu open): `--B200` ring;
                // `.selected`: `--text-link-hover` border. Both drop the fill
                // so the block tint shows.
                let menu_on = matches!(&self.ed.menu, Some(Menu::Block { block, .. }) | Some(Menu::Add { block, .. }) if *block == id);
                let selected = !menu_on && self.selected.contains(&id) && !self.ed.touch_controls.editing_container_style();
                let st = theme::style();
                div()
                    .relative()
                    .flex()
                    .px(px(st.num("callout.pad-x")))
                    .py(px(st.num("callout.pad-y")))
                    .rounded(px(st.num("callout.radius")))
                    .map(|d| match st.num("callout.border").round() as i32 { ..=0 => d, 1 => d.border_1(), _ => d.border_2() })
                    .border_color(if menu_on {
                        Theme::code_hover_ring()
                    } else if selected {
                        Theme::primary_500()
                    } else {
                        bc
                    })
                    .when(!menu_on && !selected, |d| d.bg(bgc))
                    .when(menu_on, |d| {
                        d.child(outer_ring(Theme::code_hover_ring()))
                    })
                    .child(
                        div()
                            .id(("callout-emoji", id.0))
                            .flex_none()
                            .size(px(24.))
                            .mt(px((super::emoji_picker::callout_emoji_height(b.children.first().map(|c| &c.kind)) - 24.) / 2.))
                            .rounded(px(4.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(20.))
                            .line_height(px(24.))
                            .cursor_control()
                            .hover(|s| s.bg(Theme::fill_hover()))
                            .tip_above(crate::settings::text("点击更换图标"), None)
                            .child(SharedString::from(emoji.clone()))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |e, _, window, cx| {
                                    cx.stop_propagation();
                                    e.toggle_emoji_picker(super::emoji_picker::EmojiTarget::Callout(id), window, cx);
                                }),
                            ),
                    )
                    .child(div().flex_1().min_w_0().ml(px(8.)).child(self.blocks(&b.children, Env { color: tc, in_callout: true, width: env.width - (2. * st.num("callout.pad-x") + 32. + 2. * st.num("callout.border").round().clamp(0., 2.)), ..env }, cx)))
                    .into_any_element()
            }
            BlockKind::Divider => divider(25., theme::style().color("hr.color").unwrap_or_else(Theme::line_divider)),
            BlockKind::Image { .. } => self.image(b, env, cx),
            BlockKind::SubPageList => self.sub_page_list(b, cx),
            BlockKind::Countdown(c) => self.countdown(b, c, cx),
            BlockKind::Board(bd) => self.board_block(b, bd, env.width, cx),
            BlockKind::DataTable(t) => self.datatable_block(b, t, cx),
            BlockKind::File(f) => self.file(b, f, env, cx),
            BlockKind::Table(t) if self.ghost => self.ghost_table(b, t, env.width, cx),
            BlockKind::Table(t) => self.table(b, t, env.root, env.width, cx),
            BlockKind::Grid => self.grid(b, env, cx),
            BlockKind::Column { .. } => self.blocks(&b.children, env, cx).into_any_element(),
            BlockKind::Raw { tag, .. } => if let Some(card) = crate::feishu::ui::raw_card(b.id.0, tag, self.ed.feishu_url.clone()) { card } else { div()
                .px(px(12.))
                .py(px(8.))
                .rounded(px(8.))
                .bg(Theme::bg_overlay())
                .text_size(px(14.))
                .line_height(px(22.))
                .text_color(Theme::text_caption())
                .child(crate::localized_format!("<{tag}> 本地版暂不支持编辑，已原样保留", "<{tag}> Editing is not supported; original content is preserved"))
                .into_any_element() },
        };
        let atomic_sel = !self.ghost
            && !b.kind.has_text()
            && !b.kind.is_container()
            && !self.ed.core.in_block_mode()
            && !self.ed.core.sel.is_collapsed()
            && self.ed.core.atomic_selected(b.id, &self.units);
        let atomic_caret = !self.ghost
            && !b.kind.has_text()
            && !b.kind.is_container()
            && !matches!(b.kind, BlockKind::Table(_) | BlockKind::Image { .. } | BlockKind::File(_))
            && self.ed.core.sel.is_collapsed()
            && self.ed.core.sel.head.block == b.id
            && !self.ed.core.in_block_mode();
        let previewing_callout = matches!(b.kind, BlockKind::Callout { .. }) && self.ed.touch_controls.editing_container_style();
        let selected = (self.selected.contains(&b.id) || atomic_sel) && !previewing_callout;
        let handle = (!env.cell && !env.in_callout && !self.ghost && self.ed.shows_block_handle(b.id))
            .then(|| {
                let first_line = match &b.kind {
                    BlockKind::Text | BlockKind::Heading { .. } | BlockKind::Bullet { .. } | BlockKind::Ordered { .. } | BlockKind::Todo { .. } => {
                        self.spec_for(b, env).line_height
                    }
                    // Centered on the first code line (3px below the block top).
                    BlockKind::Code { .. } => 32.,
                    _ => 26.,
                };
                self.ed.handle(b.id, first_line, cx)
            })
            .flatten();
        // `.background-mask`: behind the block, inset like the selection
        // mask; a flattened subtree's rows continue it below.
        let bg = b.bg.as_ref().filter(|_| b.kind.takes_bg()).and_then(|c| theme::block_bg(&c.0)).map(|fill| {
            let m = div().absolute().top_0().left(px(-2.)).right(px(-2.)).bottom_0().bg(fill);
            if self.flat == Some(b.id) { m.rounded_t(px(6.)) } else { m.rounded(px(6.)) }
        });
        div()
            .relative()
            .w_full()
            .children(bg)
            .child(content)
            .child(record_bounds(b.id, self.bounds.clone()))
            .children(handle)
            .children(self.fold_button(b, env, cx))
            .when(!self.ghost && self.ed.is_dragged(b.id), |d| d.opacity(0.))
            .children(self.ed.drop_flash_el(b.id).filter(|_| !self.ghost))
            .children((!self.ghost).then(|| self.ed.comment_object_outline(b.id)).flatten())
            .children((!self.ghost && !env.cell).then(|| self.ed.block_comment_marker(b.id, cx)).flatten())
            .when(atomic_caret && self.editing_caret(), |d| {
                d.child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .rounded(px(4.))
                        .border_2()
                        .border_color(Theme::primary_500()),
                )
            })
            // A table draws its own selection (tinted bars and cells).
            .when(selected && !matches!(b.kind, BlockKind::Table(_) | BlockKind::File(_)), |d| {
                // Rows of a flattened subtree continue the highlight below.
                let (tint, r) = self.ed.block_tint();
                let hl = div().absolute().top_0().left(px(-2.)).right(px(-2.)).bottom_0().bg(tint);
                d.child(if self.flat == Some(b.id) { hl.rounded_t(px(r)) } else { hl.rounded(px(r)) })
            })
            .into_any_element()
    }
}

impl R<'_> {
fn text_block_feishu(&self, b: &Block, env: Env, cx: &mut Context<Editor>) -> AnyElement {
        let spec = self.spec_for(b, env);
        let placeholder = match b.kind {
            // Table cells never show the hint (only the caret does).
            BlockKind::Text if !env.cell && (self.caret_in_empty(b) || self.only_empty_block(b)) && self.ed.slash.is_none() && (!cfg!(target_os = "ios") || self.editing_caret()) => {
                Some(crate::settings::text(TEXT_PLACEHOLDER).into())
            }
            // Empty headings always show "H1"…"H9", focused or not.
            BlockKind::Heading { level, .. } if b.text.is_empty() => Some(format!("H{level}").into()),
            _ => None,
        };
        let (lh, size, weight) = (spec.line_height, spec.size, spec.weight);
        let align = if b.align == Align::Justify && (env.cell || matches!(b.kind, BlockKind::Heading { .. })) { Align::Left } else { b.align };
        let mut el = self.text_el(b.id, &b.text, spec, align, placeholder);
        // A doc whose only block is empty shows the "first-line placeholder"
        // instead: #8f959e (measured) and 2px in from the content edge.
        if matches!(b.kind, BlockKind::Text) && self.only_empty_block(b) {
            el.placeholder_color = Some(Theme::text_placeholder());
            el.placeholder_dx = 2.;
        }
        let BlockKind::Heading { .. } = b.kind else {
            return div().child(el).child(self.children_of(b, env, cx)).into_any_element();
        };
        // `.heading-order`: a flex row of number + text, on one baseline.
        let line = match self.ed.heading_orders.get(&b.id) {
            Some(order) => div()
                .flex()
                .child(
                    div()
                        .flex_none()
                        .h(px(lh))
                        .px(px(2.))
                        .mr(px(6.))
                        .rounded(px(2.))
                        .flex()
                        .items_center()
                        .whitespace_nowrap()
                        .font_family(crate::theme::NUMERAL_FONT)
                        .font_weight(weight)
                        .text_size(px(size))
                        .text_color(Theme::primary())
                        .child(order.clone()),
                )
                .child(div().flex_1().min_w_0().child(el))
                .into_any_element(),
            None => el.into_any_element(),
        };
        div().child(line).child(self.children_of(b, env, cx)).into_any_element()
    }
}

impl R<'_> {
fn list_item_feishu(&self, b: &Block, siblings: &[Block], idx: usize, env: Env, cx: &mut Context<Editor>) -> AnyElement {
        let spec = self.spec_for(b, env);
        let lh = spec.line_height;
        let id = b.id;
        // An item that reads right to left (see `text::row_starts`) keeps its
        // marker on the right, beside the text.
        let rtl = b.align == crate::model::Align::Left && super::bidi::rtl_line(b.text.text.split('\n').next().unwrap_or(""));
        let marker: AnyElement = match b.kind {
            // Drawn rather than typeset so the dot size (5.5) and its centring
            // on the line don't depend on how the font's bullet glyph renders.
            BlockKind::Bullet { .. } => {
                let c = theme::style().color("bullet.color").unwrap_or_else(Theme::primary);
                let dot = div().size(px(5.5)).flex_none();
                let dot = if matches!(b.kind, BlockKind::Bullet { dash: true }) { div().w(px(6.)).h(px(1.)).bg(c).flex_none() } else { match env.depth % 3 {
                    0 => dot.rounded_full().bg(c),
                    1 => dot.rounded_full().border_1().border_color(c),
                    _ => dot.size(px(5.)).bg(c),
                } };
                div().w(px(18.)).when(!rtl, |d| d.pl(px(4.)).mr(px(6.))).when(rtl, |d| d.pr(px(4.)).ml(px(6.)).justify_end()).flex().child(dot).into_any_element()
            }
            BlockKind::Ordered { .. } => div()
                .id(("ordered-number", id.0))
                .rounded(px(3.))
                .when(!self.ed.read_only, |d| d.cursor_control().hover(|s| s.bg(Theme::fill_hover())))
                .on_mouse_down(MouseButton::Left, cx.listener(move |e, ev: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    if !e.read_only { e.open_ordered_number(id, env.depth, ev.position, window, cx); }
                }))
                .min_w(px(18.))
                .px(px(2.))
                .when(!rtl, |d| d.mr(px(6.)))
                .when(rtl, |d| d.ml(px(6.)))
                .whitespace_nowrap()
                .font_family(crate::theme::NUMERAL_FONT)
                .text_size(px(spec.size))
                .text_color(theme::style().color("number.color").unwrap_or_else(Theme::primary))
                .child(core::ordered_marker(core::ordered_number(siblings, idx), env.depth))
                .into_any_element(),
            _ => {
                let done = matches!(b.kind, BlockKind::Todo { done: true });
                let st = theme::style();
                let box_size = st.num("task.size");
                let check = st.color("task.check").unwrap_or_else(Theme::primary_500);
                div()
                    .id(("todo", id.0))
                    .size(px(box_size))
                    .when(!rtl, |d| d.mr(px(8.)))
                    .when(rtl, |d| d.ml(px(8.)))
                    .rounded(px(st.num("task.radius")))
                    .border_1()
                    .border_color(st.color("task.border").unwrap_or_else(Theme::text))
                    .hover(|s| s.border_color(Theme::primary()))
                    .bg(crate::theme::raised(Theme::bg_body()))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_control()
                    .when(done, |d| d.child(icon("todo-check", box_size * 0.875, check)))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |e, _, window, cx| {
                            cx.stop_propagation();
                            crate::gpui_compat::focus(window, &e.focus, cx);
                            e.core.toggle_todo(id);
                            e.changed_preserving_viewport(window, cx);
                        }),
                    )
                    .into_any_element()
            }
        };
        let el = self.text_el(b.id, &b.text, spec, b.align, None);
        // To-do rows get a faint 4px-rounded fill while hovered or holding the caret.
        let todo = matches!(b.kind, BlockKind::Todo { .. });
        let core = &self.ed.core;
        let caret_here = self.focused && core.sel.is_collapsed() && core.sel.head.block == id && !core.in_block_mode();
        div()
            .child(
                div()
                    .id(("row", id.0))
                    .flex()
                    .when(rtl, |d| d.flex_row_reverse())
                    .when(todo, |d| {
                        d.mx(px(-2.))
                            .px(px(2.))
                            .rounded(px(4.))
                            .when(caret_here, |d| d.bg(Theme::block_bg_area()))
                            .hover(|s| s.bg(Theme::block_bg_area()))
                    })
                    .child(
                        div()
                            .flex_none()
                            .h(px(lh))
                            .flex()
                            .items_center()
                            .child(marker),
                    )
                    .child(div().flex_1().min_w_0().child(el)),
            )
            .child(self.children_of(b, env, cx))
            .into_any_element()
    }
}

impl R<'_> {
fn code_block_feishu(&self, b: &Block, lang: &str, wrap: bool, cx: &mut Context<Editor>) -> AnyElement {
        let st = theme::style();
        let id = b.id;
        let g = SharedString::from(format!("code-{}", id.0));
        let line = theme::doc_len(st.num("pre.line"));
        let spec = TextSpec {
            size: theme::doc_len(st.num("pre.size")),
            line_height: line,
            weight: FontWeight::NORMAL,
            color: st.color("pre.color").unwrap_or_else(Theme::text_code),
            mono: true,
            strike_all: false,
            wrap,
            letter_spacing: 0.,
            dim_marks: false,
            link_underline: false,
            doc_font: true,
            font: None,
            italic: false,
            font_runs: None,
            metrics: None,
            breaks: None,
            shift: Point::default(),
            caption_math: false,
        };
        // Line numbers follow the wrapped rows of the last layout.
        let rows_per_line: Vec<usize> = {
            let hard = b.text.text.split('\n').count();
            let mut v = vec![1; hard];
            if wrap && let Some(rows) = self.ed.code_rows.get(&id) {
                for (n, r) in v.iter_mut().zip(rows) {
                    *n = (*r).max(1);
                }
            }
            v
        };
        let mut el = self.text_el(id, &b.text, spec, Align::Left, None);
        if lang != "Plain Text" {
            let lang = lang.to_string();
            el.highlight = Some(Box::new(move |t| crate::highlight::spans(&lang, t)));
        }
        // Header: fold triangle, caption at x 29, then the toolbar (22 tall,
        // right-aligned), revealed on hover / while editing.
        let editing = self.focused && self.ed.core.sel.head.block == id;
        let folded = b.folded;
        let show_code = matches!(b.kind, BlockKind::Code { show_code: true, .. });
        let mermaid = !folded && lang == crate::mermaid::LANG;
        // A Mermaid block shows its diagram, under the code while the caret is in it.
        let touch_edit = crate::ui::touch_editor_controls() && !self.ed.read_only;
        let reveal = editing && !self.ed.read_only && !touch_edit;
        let diagram = if mermaid && !show_code { self.diagram(b, reveal, 40., 20., cx) } else { None };
        let (diagram, code_too) = diagram.map_or((None, false), |(d, c)| (Some(d), c));
        // Handle hovered / its menu open (`.hovered`): light blue ring
        // over a clear body so the block tint shows; block-selected: blue
        // border on the gray body.
        let menu_on = matches!(&self.ed.menu, Some(Menu::Block { block, .. }) | Some(Menu::Add { block, .. }) if *block == id);
        let selected = !menu_on && self.selected.contains(&id);
        let header_btn = |id_s: &'static str| {
            div()
                .id((id_s, id.0))
                .relative()
                .h(px(22.))
                .pl(px(2.))
                .pr(px(4.))
                .flex()
                .items_center()
                .gap(px(4.))
                .rounded(px(4.))
                .text_size(px(14.))
                .line_height(px(22.))
                .text_color(Theme::text_caption())
                .cursor_control()
                .hover(|s| s.bg(Theme::fill_hover_strong()))
                .active(|s| s.bg(crate::theme::adapt(rgba(0x1f232933).into())))
        };
        // 1px divider centred in the 17px gap after a toolbar item.
        let sep = |right: f32| div().absolute().top(px(3.)).right(px(right)).w(px(1.)).h(px(16.)).bg(Theme::line_divider());
        let lang_btn = if folded {
            // Folded: the language is a plain label.
            div()
                .relative()
                .h(px(22.))
                .px(px(4.))
                .flex()
                .items_center()
                .text_size(px(14.))
                .text_color(Theme::text_caption())
                .child(SharedString::from(lang.to_string()))
                .child(sep(-8.))
                .into_any_element()
        } else {
            header_btn("code-lang")
                .px(px(0.))
                .gap(px(0.))
                .text_color(Theme::text())
                .child(div().px(px(4.)).child(SharedString::from(lang.to_string())))
                .child(icon("caret-down", 14., Theme::icon()))
                .child(sep(-8.))
                .child(record_bounds(id, self.ed.lang_btns.clone()))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |e, _, window, cx| {
                        cx.stop_propagation();
                        e.open_lang_menu(id, window, cx);
                    }),
                )
                .into_any_element()
        };
        let caption = self.ed.caption_field(id).map(|f| {
            div()
                .id(("code-caption", id.0))
                .flex_1()
                .min_w(px(50.))
                .ml(px(28.))
                .mr(px(16.))
                .h(px(30.))
                .flex()
                .child(f)
                // The field takes the click; keep the page from moving the caret.
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|e, _, _, cx| {
                        cx.stop_propagation();
                        e.core.clear_block_sel();
                        e.menu = None;
                        cx.notify();
                    }),
                )
        });
        let fold_btn = div()
            .id(("code-fold", id.0))
            .absolute()
            .left(px(3.))
            .top(px(7.))
            .size(px(24.))
            .flex()
            .items_center()
            .justify_center()
            .cursor_control()
            .when(!folded, |d| d.opacity(0.).group_hover(g.clone(), |s| s.opacity(1.)))
            .child(
                div()
                    .size(px(16.))
                    .rounded(px(4.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .hover(|s| s.bg(Theme::fill_hover()))
                    .child(icon(if folded { "code-fold-right" } else { "code-fold-down" }, 12., Theme::icon())),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |e, _, window, cx| {
                    cx.stop_propagation();
                    // Saved with the document; a caret in the hidden code leaves for the
                    // block (it opens again if the caret comes back).
                    e.set_code_fold(id, !folded, window, cx);
                }),
            );
        let border = if menu_on {
            Theme::code_hover_ring()
        } else if selected {
            Theme::primary_500()
        } else {
            st.color("pre.border").unwrap_or_else(Theme::line_border)
        };
        div()
            .relative()
            .group(g.clone())
            .rounded(px(st.num("pre.radius")))
            .border_1()
            .border_color(border)
            .when(!menu_on, |d| d.bg(st.color("pre.bg").unwrap_or_else(Theme::bg_overlay)))
            .when(menu_on, |d| {
                d.child(outer_ring(Theme::code_hover_ring()))
            })
            // Pointer over the block: the 1px primary outline of the resizable box.
            // (A group can't group-hover itself; its own hover is the same thing.)
            .when(!folded && !menu_on && !selected, |d| d.hover(|s| s.border_color(Theme::primary_500())))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h(px(32.))
                    .pt(px(8.))
                    .pr(px(8.))
                    .flex()
                    .items_center()
                    .font_family(theme::DOC_UI_FONT)
                    .children(caption)
                    .when(!touch_edit, |d| d.child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(px(17.))
                            .when(!editing, |d| d.opacity(0.).group_hover(g.clone(), |s| s.opacity(1.)))
                            .when(!self.ed.read_only, |d| d.child(lang_btn))
                            .when(!folded && !self.ed.read_only, |d| {
                                d.child(
                                    header_btn("code-wrap")
                                        .child(icon("wrap-text", 16., Theme::icon()))
                                        .child(if wrap { crate::settings::text("取消换行") } else { crate::settings::text("自动换行") })
                                        .child(sep(-9.))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |e, _, window, cx| {
                                                cx.stop_propagation();
                                                e.toggle_code_wrap(id, window, cx);
                                            }),
                                        ),
                                )
                            })
                            .when(mermaid && !self.ed.read_only, |d| {
                                d.child(
                                    header_btn("code-view")
                                        .child(icon(if show_code { "view-preview" } else { "code" }, 16., Theme::icon()))
                                        .child(if show_code { crate::settings::tr("显示图表", "Show diagram") } else { crate::settings::tr("隐藏图表", "Hide diagram") })
                                        .child(sep(-9.))
                                        .on_mouse_down(MouseButton::Left, cx.listener(move |e, _, window, cx| {
                                            cx.stop_propagation();
                                            e.toggle_diagram(id, window, cx);
                                        })),
                                )
                            })
                            .child(
                                header_btn("code-copy")
                                    .child(icon("copy", 16., Theme::icon()))
                                    .child(crate::settings::tr("复制", "Copy"))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |e, _, _, cx| {
                                            cx.stop_propagation();
                                            e.copy_code(id, cx);
                                        }),
                                    ),
                            ),
                    )),
            )
            .when(!touch_edit, |d| d.child(fold_btn))
            .when(folded, |d| d.child(div().h(px(38.))))
            .when(!folded && (diagram.is_none() || reveal || code_too), |d| {
                d.child(
                    div()
                        .pt(px(40.))
                        .pb(px(26.))
                        .pr(px(20.))
                        .flex()
                        // Without line numbers the text keeps the right edge's 20px inset.
                        .when(!st.flag("pre.numbers"), |d| d.pl(px(20.)))
                        .when(st.flag("pre.numbers"), |d| d.child(
                            // Number box spans x 0..36 of the outer block, text starts at 60.
                            div()
                                .flex_none()
                                .w(px(35.))
                                .mr(px(24.))
                                .flex()
                                .flex_col()
                                .items_end()
                                .font_family(theme::mono_font())
                                .text_size(px(14.))
                                .line_height(px(line))
                                .text_color(st.color("pre.number-color").unwrap_or_else(Theme::text_caption))
                                .children(
                                    rows_per_line
                                        .iter()
                                        .enumerate()
                                        .map(|(i, n)| div().h(px(line * *n as f32)).child(format!("{}", i + 1))),
                                ),
                        ))
                        .child(self.code_column(id, wrap, el, 14.)),
                )
            })
            .children(diagram)
            .into_any_element()
    }
}

impl R<'_> {
fn children_of_feishu(&self, b: &Block, env: Env, cx: &mut Context<Editor>) -> Div {
        if b.children.is_empty() || b.folded || self.flat == Some(b.id) {
            if b.children.is_empty() && !self.ghost && self.ed.drag_slot_at(Flow::In(b.id)) == Some(0) {
                return div().pl(px(theme::style().num("list.indent"))).child(self.ed.slot_el());
            }
            return div();
        }
        let indent = theme::style().num("list.indent");
        div().pl(px(indent)).mt(px(theme::block_gap())).child(self.blocks(&b.children, Env { depth: env.depth + 1, width: env.width - indent, ..env }, cx))
    }
}
