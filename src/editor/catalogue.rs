//! 文档目录: the heading outline at the top left of the page, and the page
//! margins that make room for it.

use super::core::TITLE;
use super::render::{TOP, flattens, visible_with_gaps};
use super::view::{Editor, EditorEvent};
use crate::model::*;
use crate::feishu_theme as theme;
use crate::editor_theme::Theme;
use crate::editor_ui::{TipExt, TipSide, icon, ui_text};
use gpui::{prelude::FluentBuilder, *};
use std::cell::Cell;
use std::rc::Rc;

/// The page margin also reserves room for block handles.
fn padding() -> f32 { crate::editor_theme::style().num("page.padding").clamp(24., 120.) }
/// Full block handle, fold arrow and four points clear of the pane or outline.
const HANDLE_GUTTER: f32 = 66.;
fn left_padding() -> f32 { padding().max(HANDLE_GUTTER) }
/// CATALOGUE_MAX_UNFOLD_WIDTH.
const UNFOLD: f32 = 236.5;
/// EDITOR_MIN_EXTRUDING_WIDTH: the narrowest text column beside a pinned catalogue.
const EDITOR_MIN: f32 = 520.;
/// RESPONSE_MIN: the narrowest pinned catalogue.
const RESPONSE_MIN: f32 = 144.;
/// RESPONSE_MAX.
const RESPONSE_MAX: f32 = 265.;
/// Catalogue padding-top; the pin row (PIN_HEIGHT 40) sits below it.
const CAT_TOP: f32 = 54.;
const PIN_H: f32 = 40.;
/// Item height: a 22px line plus 8px padding-bottom.
const ROW_H: f32 = 30.;
/// Indent per level.
const INDENT: f32 = 8.;
const ROW_INSET: f32 = 8.;
/// A heading this close below the viewport top already counts as current.
const ACTIVE_LINE: f32 = 90.;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum CatMode {
    /// No headings: no catalogue at all.
    #[default]
    None,
    /// The list is shown in an area this wide.
    Pinned(f32),
    /// Only the 展开目录 button.
    Unpinned,
    /// The list floats above the page without reserving a column.
    Forced,
}

/// Side margins of the text column and the catalogue state for one pane width.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PageLayout {
    pub ml: f32,
    pub mr: f32,
    /// Width of the text column.
    pub content: f32,
    pub cat: CatMode,
}

#[cfg(target_os = "ios")]
fn compact_catalogue(width: f32) -> bool {
    width < RESPONSE_MIN + left_padding() + EDITOR_MIN + padding()
        || unsafe { crate::ipad::fei_ios_compact_catalogue() }
}

fn fits_pinned(pane: f32, max: Option<f32>, outline: f32, pad: f32) -> bool {
    max.is_none_or(|limit| limit >= EDITOR_MIN)
        && pane >= outline + pad.max(HANDLE_GUTTER) + EDITOR_MIN + pad
}

fn page_layout_with_padding(pane: f32, max: Option<f32>, has_cat: bool, pinned: bool, pad: f32, outline: f32) -> PageLayout {
    let cat = if !has_cat { CatMode::None }
        else if !pinned { CatMode::Unpinned }
        else if fits_pinned(pane, max, outline, pad) { CatMode::Pinned(outline) }
        else { CatMode::Forced };
    let reserved = match cat { CatMode::Pinned(w) => w, _ => 0. };
    let margin = max.map_or(pad, |w| ((pane - w) / 2.).max(pad));
    let ml = margin.max(reserved + pad.max(HANDLE_GUTTER));
    let mr = if reserved > 0. { (pane - ml - max.unwrap_or(pane)).max(pad) } else { margin };
    PageLayout { ml, mr, content: pane - ml - mr, cat }
}

/// Centre the document inside the area beside a docked outline. Floating
/// controls do not participate in measuring the text column.
fn mobile_page_layout(width: f32, max: Option<f32>, pad: f32, cat: CatMode) -> PageLayout {
    let outline = match cat { CatMode::Pinned(w) => w.min(RESPONSE_MAX), _ => 0. };
    let available = (width - outline).max(0.);
    let inset = pad.clamp(0., available * 0.25);
    let margin = max.map_or(inset, |limit| ((available - limit) / 2.).max(inset));
    PageLayout { ml: outline + margin, mr: margin, content: (available - 2. * margin).max(1.), cat }
}

/// Preserve the selected interface hue while making small text readable on this surface.
fn outline_ink(mut ink: Hsla, surface: Hsla) -> Hsla {
    let bg = crate::theme::luminance(surface) + 0.05;
    let target = if bg > 0.23 { 0. } else { 1. };
    for _ in 0..100 {
        let fg = crate::theme::luminance(ink) + 0.05;
        if fg.max(bg) / fg.min(bg) >= 4.5 { break; }
        ink.l += (target - ink.l).clamp(-0.01, 0.01);
    }
    ink
}

/// One catalogue row.
#[derive(Clone, Debug)]
pub struct CatEntry {
    pub id: BlockId,
    pub text: SharedString,
    /// 1 for the title and the top heading level present.
    pub level: usize,
    /// The page list item showing it (or the one hiding it).
    pub item: usize,
}

impl CatEntry {
    fn row_metrics(&self, parent: bool, roomy: bool, can_pin: bool) -> (f32, f32, f32) {
        let title = self.id == TITLE;
        let indent = if title { 0. } else { INDENT * self.level as f32 };
        let control = if parent || (title && can_pin) { if roomy { 44. } else { 32. } } else { 0. };
        (if title { 14. } else { 13. }, indent, control)
    }
}

/// The title plus every heading outside tables and callouts, in page order.
/// Levels are ranks among the heading levels present, so a document of h2
/// and h4 indents only once.
pub fn entries(doc: &Document) -> Vec<CatEntry> {
    fn walk(list: &[Block], item: &mut usize, shown: bool, raw: &mut Vec<(BlockId, String, u8, usize)>) {
        if list.is_empty() {
            return;
        }
        let mut visible = vec![false; list.len()];
        if shown {
            visible_with_gaps(list, TOP).into_iter().for_each(|(i, _)| visible[i] = true);
        }
        for (i, b) in list.iter().enumerate() {
            let row = visible[i];
            if row {
                *item += 1;
            }
            if let BlockKind::Heading { level, .. } = b.kind {
                raw.push((b.id, b.text.text.clone(), level, *item));
            }
            match b.kind {
                BlockKind::Table(_) | BlockKind::Callout { .. } => {}
                _ => walk(&b.children, item, row && flattens(b), raw),
            }
        }
    }
    let mut raw = vec![];
    walk(&doc.blocks, &mut 0, true, &mut raw);
    if raw.is_empty() {
        return vec![];
    }
    // Numbered headings read "1.2 Title".
    let orders = super::core::heading_orders(&doc.blocks);
    for r in &mut raw {
        if let Some(o) = orders.get(&r.0) {
            r.1 = format!("{o} {}", r.1);
        }
    }
    let mut levels: Vec<u8> = raw.iter().map(|r| r.2).collect();
    levels.sort();
    levels.dedup();
    let title = crate::settings::display_title(&doc.title.text);
    // The 文档图标 leads the title entry.
    let title = match &doc.icon {
        Some(icon) => format!("{icon} {title}"),
        None => title.to_string(),
    };
    let mut out = vec![CatEntry { id: TITLE, text: title.into(), level: 1, item: 0 }];
    out.extend(raw.into_iter().map(|(id, text, l, item)| CatEntry {
        id,
        text: text.replace('\n', " ").into(),
        level: levels.iter().position(|x| *x == l).unwrap_or(0) + 1,
        item,
    }));
    out
}

thread_local! {
    /// Last pane size any editor was laid out at, so a newly opened document
    /// gets its margins right on the first frame.
    static PANE: Cell<Size<Pixels>> = const { Cell::new(size(px(1012.), px(736.))) };
}

impl Editor {
    /// Theme widths retain the Standard / Wide / Full reading choices.
    pub(super) fn column_max(&self) -> Option<f32> {
        match self.page_width {
            crate::store::PageWidth::Standard => Some(crate::editor_theme::style().num("page.width")),
            crate::store::PageWidth::Wide => crate::editor_theme::style().num_override("page.wide").or(self.page_width.max()),
            w => w.max(),
        }
    }

    /// Pane size for this frame's layout (last frame's list viewport).
    pub(super) fn pane_size(&self) -> Size<Pixels> {
        let v = self.list.viewport_bounds().size;
        if v.width > px(0.) {
            PANE.with(|p| p.set(v));
            v
        } else {
            PANE.with(|p| p.get())
        }
    }

    pub(crate) fn open_with_catalogue(&mut self, pinned: bool) {
        self.cat_pinned = pinned;
        // A saved pin resumes in a wide pane. In a narrow pane the reader opens the overlay explicitly.
        self.cat_pin_dismissed = pinned;
    }

    #[cfg(feature = "cloudkit-sync")]
    pub(crate) fn restore_catalogue(&mut self, pinned: bool) {
        self.cat_pinned = pinned;
        self.cat_pin_dismissed = false;
        self.cat_overlay_open = !pinned;
    }

    pub fn outline(&self) -> Option<bool> { (!self.cat_entries.is_empty()).then_some(self.catalogue_visible()) }

    pub fn toggle_outline(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.catalogue_visible() { self.close_catalogue(cx); }
        else if !self.cat_entries.is_empty() { self.cat_pin_dismissed = false; self.cat_overlay_open = true; self.step_aside(window, cx); cx.notify(); }
    }

    /// Something opens over the note (a drawer, the outline): the keyboard
    /// goes with the focus, and with it the touch edit menu, the selection's
    /// handles and the format toolbar (all drawn only while focused).
    pub fn step_aside(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.touch.menu = false;
        self.touch.handle = None;
        self.touch.format = false;
        if self.focus.is_focused(window) { window.blur(cx); }
        cx.notify();
    }

    pub(crate) fn catalogue_visible(&self) -> bool { matches!(self.layout.cat, CatMode::Pinned(_) | CatMode::Forced) }

    /// Width of the text column.
    pub(super) fn content_width(&self) -> f32 {
        self.layout.content
    }

    /// How far a wide page-level table may reach past the text column on
    /// each side: to the page's minimum margin, as in Feishu, but not over
    /// a pinned catalogue (nor nearer to it than that margin).
    pub(super) fn bleed(&self) -> (f32, f32) {
        let pad = padding();
        let l = match self.layout.cat {
            CatMode::Pinned(u) => self.layout.ml - left_padding() - u.min(RESPONSE_MAX),
            _ => self.layout.ml - left_padding(),
        };
        (l.max(0.), (self.layout.mr - pad).max(0.))
    }

    fn compact_outline_mode(&self, shown: bool) -> CatMode {
        if !shown { CatMode::None }
        else if self.cat_overlay_open || (self.cat_pinned && !self.cat_pin_dismissed) { CatMode::Forced }
        else { CatMode::Unpinned }
    }

    /// Recomputes the outline and the page margins for this frame.
    pub(super) fn update_catalogue(&mut self, window: &Window) {
        if self.cat_generation != Some(self.core.generation) {
            self.cat_generation = Some(self.core.generation);
            self.cat_entries = Rc::new(entries(&self.core.doc));
            self.cat_measured_width = [None; 2];
        }
        let o = f32::from(self.pane_size().width);
        let shown = !self.cat_entries.is_empty();
        if crate::ui::web_compact() {
            let edge = if o <= 360. { 16. } else { 20. };
            self.layout = PageLayout { ml: edge, mr: edge, content: (o - 2. * edge).max(1.), cat: self.compact_outline_mode(shown) };
            return;
        }
        let max = self.column_max();
        let outline = if shown && self.cat_pinned { self.catalogue_natural_width(true, window) } else { RESPONSE_MIN };
        #[cfg(target_os = "ios")]
        {
            if compact_catalogue(o) {
                let cat = self.compact_outline_mode(shown);
                if o < 700. || unsafe { crate::ipad::fei_ios_is_phone() } {
                    let pad = crate::editor_theme::style().num_override("mobile.page.padding").unwrap_or(18.);
                    self.layout = mobile_page_layout(o, None, pad, cat);
                } else {
                    self.layout = mobile_page_layout(o, max, padding(), cat);
                }
                return;
            }
            let cat = page_layout_with_padding(o, max, shown, self.cat_pinned, padding(), outline).cat;
            self.layout = mobile_page_layout(o, max, padding(), cat);
        }
        #[cfg(not(target_os = "ios"))]
        { self.layout = page_layout_with_padding(o, max, shown, self.cat_pinned, padding(), outline); }
        if self.layout.cat == CatMode::Forced && self.cat_pin_dismissed {
            self.layout.cat = CatMode::Unpinned;
        } else if self.layout.cat != CatMode::Forced {
            self.cat_pin_dismissed = false;
        }
        if self.layout.cat == CatMode::Unpinned && self.cat_overlay_open { self.layout.cat = CatMode::Forced; }
    }

    /// Scroll-spy: the last heading at most 90px below the viewport top. A
    /// caret move without scrolling selects the heading above the caret.
    /// Runs at paint time, once this frame's block bounds are known; returns
    /// whether the active row changed.
    pub(super) fn update_active(&mut self) -> bool {
        let before = self.cat_active;
        self.spy();
        self.cat_active != before
    }

    fn spy(&mut self) {
        let top = self.list.logical_scroll_top();
        let scroll = (top.item_ix, f32::from(top.offset_in_item).to_bits());
        let head = self.core.sel.head.block;
        let entries = self.cat_entries.clone();
        if entries.is_empty() {
            self.cat_active = None;
            return;
        }
        let scrolled = self.cat_seen.0 != scroll;
        let moved = self.cat_seen.1 != head;
        self.cat_seen = (scroll, head);
        // A clicked entry stays active through its jump (even when the page
        // can't scroll it up to the top).
        if let Some(id) = self.cat_jump
            && entries.iter().any(|e| e.id == id)
            && !moved
        {
            if self.reveal.is_none() {
                self.cat_jump = None;
            }
            return;
        }
        self.cat_jump = None;
        if moved && !scrolled {
            let at = self.item_of_block(head);
            self.cat_active = entries.iter().rev().find(|e| e.item <= at).map(|e| e.id);
        } else if scrolled || self.cat_active.is_none_or(|id| !entries.iter().any(|e| e.id == id)) {
            let view = self.list.viewport_bounds();
            let bounds = self.block_bounds.borrow();
            self.cat_active = entries
                .iter()
                .rev()
                .find(|e| {
                    e.id == TITLE
                        || e.item < top.item_ix
                        || bounds.get(&e.id).is_some_and(|b| b.top() - view.top() <= px(ACTIVE_LINE))
                })
                .map(|e| e.id);
        }
    }

    fn item_of_block(&self, id: BlockId) -> usize {
        self.item_of(id).unwrap_or(0)
    }

    pub(super) fn set_cat_pinned(&mut self, pinned: bool, cx: &mut Context<Self>) {
        self.cat_pinned = pinned;
        cx.emit(EditorEvent::Catalogue(pinned));
        cx.notify();
    }

    pub(super) fn close_catalogue(&mut self, cx: &mut Context<Self>) {
        self.cat_overlay_open = false;
        if matches!(self.layout.cat, CatMode::Pinned(_)) { self.set_cat_pinned(false, cx); }
        else { self.cat_pin_dismissed = self.cat_pinned; cx.notify(); }
    }

    pub(super) fn unfold_navigation_target(&mut self, id: BlockId, cx: &mut Context<Self>) {
        if self.item_of(id).is_some() { return; }
        self.core.unfold_to(id);
        if self.core.dirty {
            self.core.dirty = false;
            self.keep_read_only_fold();
            cx.emit(super::view::EditorEvent::Changed);
        }
    }

    pub(super) fn jump_to_heading(&mut self, id: BlockId, cx: &mut Context<Self>) {
        self.cat_active = Some(id);
        self.cat_jump = Some(id);
        self.drop_flash = Some((vec![id], web_time::Instant::now()));
        if id == TITLE {
            self.list.scroll_to(ListOffset { item_ix: 0, offset_in_item: px(0.) });
        } else {
            self.unfold_navigation_target(id,cx);
            self.reveal = Some((super::render::Reveal::Block(id), 0));
        }
        cx.notify();
    }

    /// A `#heading` link: the outline's jump, with the caret at the heading.
    pub(super) fn go_to_heading(&mut self, id: BlockId, cx: &mut Context<Self>) {
        self.jump_to_heading(id, cx);
        self.core.sel = super::core::Selection::caret(super::core::Pos::new(id, 0));
    }

    pub(super) fn render_catalogue(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        #[cfg(target_os = "ios")]
        if self.find.is_some() || self.board_open() || self.table_open() { return None; }
        let mode = self.layout.cat;
        if mode == CatMode::None {
            return None;
        }
        let floating = mode == CatMode::Forced;
        let mobile = crate::ui::touch_editor_controls();
        let pane = self.pane_size();
        let width = f32::from(pane.width);
        let open = mode != CatMode::Unpinned;
        let pinned = matches!(mode, CatMode::Pinned(_));
        let float_first = crate::FEI_NOTES;
        let mut can_pin = float_first && !crate::ui::web_compact()
            && fits_pinned(width, self.column_max(), RESPONSE_MIN, padding());
        #[cfg(target_os = "ios")]
        { can_pin &= !compact_catalogue(width); }
        if can_pin { can_pin = fits_pinned(width, self.column_max(), self.catalogue_natural_width(true, window), padding()); }
        // Keep the hit box inside the pane even when the glyph is centred in a narrow margin.
        let closed_margin = if pinned && mobile {
            mobile_page_layout(width, self.column_max(), padding(), CatMode::Unpinned).ml
        } else { self.layout.ml };
        let center = if mobile { closed_margin / 2. } else { 24. };
        let hit = if mobile { 44. } else { 32. };
        let hit_left = (center - hit / 2.).max(0.);
        let toggle = div().id("catalogue-toggle").absolute().left(px(hit_left))
            .top(px(if mobile { 0. } else { 6. })).size(px(hit)).rounded(px(4.))
            .role(gpui::Role::Button).accessibility_id("fei.catalogue.toggle").cursor_pointer()
            .aria_label(crate::settings::text(if open { "收起目录" } else { "展开目录" }))
            .hover(|s| s.bg(Theme::fill_hover_strong()))
            .map(|d| {
                #[cfg(target_os = "ios")]
                let d = d.child(super::touch_native::catalogue_target(true));
                d
            })
            .child(div().absolute().left(px((center - hit_left - 9.).max(0.))).top(px((hit - 18.) / 2.))
                .child(icon(if open { "catalogue-collapse" } else { "catalogue-list" }, 18., Theme::icon())))
            .tip_label(crate::settings::text(if open { "收起目录" } else { "展开目录" }).into(), TipSide::Above)
            .on_click(cx.listener(move |ed, _, _, cx| {
                if open { ed.close_catalogue(cx); }
                else if float_first { ed.cat_pin_dismissed = false; ed.cat_overlay_open = true; cx.notify(); }
                else { ed.set_cat_pinned(true, cx); }
            }));
        let narrow_pane = width < 600.;
        let inset = if pinned { 0. } else if narrow_pane && mobile { self.layout.mr } else { 12. };
        let list_w = match mode {
            CatMode::Pinned(w) => Some(w),
            CatMode::Forced => {
                let available = if narrow_pane { self.layout.content / 2. } else { width - 2. * inset };
                Some(self.catalogue_natural_width(can_pin, window).min(available.max(hit)))
            }
            _ => None,
        };
        // Below the cover while it is in view.
        let top = CAT_TOP + self.core.doc.cover.as_ref().map_or(0., |_| {
            let at = self.list.logical_scroll_top();
            if at.item_ix == 0 { (super::cover::cover_height(window) - f32::from(at.offset_in_item)).max(0.) } else { 0. }
        });
        let top = if mobile { super::render::editor_chrome_insets().0 + 2. } else { top };
        let pin_h = if mobile { 44. } else { PIN_H };
        let bottom = if mobile { super::render::editor_chrome_insets().1 + 16. } else { 40. };
        let body = list_w.map(|w| {
            let row_h = if floating || mobile { 44. } else { ROW_H };
            let mut surface = div().relative().ml(px(inset)).w(px(w)).overflow_hidden()
                .when(floating, |d| d.occlude().bg(crate::design::color::popover()).rounded(px(8.)).shadow_sm())
                .map(|d| {
                    #[cfg(target_os = "ios")]
                    let d = d.child(super::touch_native::catalogue_target(false));
                    d
                })
                .child(self.catalogue_list(w, f32::from(pane.height) - top - pin_h - bottom, can_pin, window, cx));
            if can_pin {
                let label = crate::settings::text(if pinned { "取消固定目录" } else { "固定目录" });
                surface = surface.child(div().id("catalogue-pin").occlude().absolute().right(px(ROW_INSET)).top(px(ROW_INSET))
                    .w(px(if floating || mobile { 44. } else { 32. })).h(px(row_h)).flex().items_center().justify_center().cursor_pointer()
                    .role(gpui::Role::Button).accessibility_id("fei.catalogue.pin").aria_label(label)
                    .hover(|s| s.bg(Theme::fill_hover_strong()))
                    .child(icon(if pinned { "pin-off" } else { "pin" }, 16., Theme::icon()))
                    .tip_label(label.into(), TipSide::Right)
                    .on_click(cx.listener(move |ed, _, _, cx| {
                        cx.stop_propagation();
                        ed.cat_overlay_open = pinned;
                        ed.set_cat_pinned(!pinned, cx);
                    })));
            }
            surface
        });
        Some(div().id("catalogue").absolute().left_0().top(px(top)).pt(px(pin_h))
            .w(px(list_w.map_or(hit_left + hit, |w| (inset + w).max(hit_left + hit))))
            .when(body.is_none(), |d| d.h(px(pin_h)).pt_0())
            .block_mouse_except_scroll().cursor(CursorStyle::Arrow)
            .when(floating, |d| d.on_mouse_down_out(cx.listener(|ed, ev: &MouseDownEvent, w, cx| {
                if ev.button == MouseButton::Left {
                    ed.close_catalogue(cx);
                    w.prevent_default();
                    cx.stop_propagation();
                }
            })))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .children(body).child(toggle).into_any_element())
    }

    // Measure the same label, indentation and real controls that the row paints.
    // The cached natural width is independent of the viewport and of folded sections.
    fn catalogue_natural_width(&mut self, can_pin: bool, window: &Window) -> f32 {
        let family = theme::ui_family();
        if let Some((cached_family, width)) = self.cat_measured_width[usize::from(can_pin)]
            && family == cached_family { return width; }
        let mut width = RESPONSE_MIN;
        for (index, entry) in self.cat_entries.iter().enumerate() {
            let parent = entry.id != TITLE && self.cat_entries.get(index + 1).is_some_and(|next| next.level > entry.level);
            let (size, indent, control) = entry.row_metrics(parent, true, can_pin);
            let style = TextStyle { font_family: family.into(), font_size: px(size).into(), font_weight: FontWeight::SEMIBOLD, ..window.text_style() };
            let runs = crate::editor_ui::ui_runs(&entry.text, &style, &[], style.color);
            let label = window.text_system().shape_line(entry.text.clone(), px(size), &runs, None).width;
            width = width.max(f32::from(label).ceil() + 2. * ROW_INSET + indent + control).min(UNFOLD);
            if width == UNFOLD { break; }
        }
        self.cat_measured_width[usize::from(can_pin)] = Some((family, width));
        width
    }

    fn catalogue_list(&mut self, width: f32, max_h: f32, can_pin: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        // Catalogue-only folding: hide everything deeper below a folded row.
        let entries = self.cat_entries.clone();
        let mut rows: Vec<(CatEntry, bool)> = vec![];
        let mut hide_below: Option<usize> = None;
        for (i, e) in entries.iter().enumerate() {
            if let Some(l) = hide_below {
                if e.level > l {
                    continue;
                }
                hide_below = None;
            }
            let parent = e.id != TITLE && entries.get(i + 1).is_some_and(|n| n.level > e.level);
            if parent && self.cat_collapsed.contains(&e.id) {
                hide_below = Some(e.level);
            }
            rows.push((e.clone(), parent));
        }
        let active = self.cat_active;
        if active != self.cat_shown_active {
            self.cat_shown_active = active;
            if let Some(ix) = rows.iter().position(|(e, _)| Some(e.id) == active) {
                self.cat_scroll.scroll_to_item(ix, ScrollStrategy::Top);
            }
        }
        let collapsed = self.cat_collapsed.clone();
        let roomy = self.layout.cat == CatMode::Forced || crate::ui::touch_editor_controls();
        let mut style = window.text_style();
        style.font_family = theme::ui_family().into();
        let entity = cx.entity();
        let n = rows.len();
        let rows = Rc::new(rows);
        let row_h = if roomy { 44. } else { ROW_H };
        let rows_height = n as f32 * row_h;
        let h = rows_height.min((max_h - 2. * ROW_INSET).max(row_h));
        let scrolls = rows_height > h;
        let surface = if self.layout.cat == CatMode::Forced { crate::design::color::popover() } else { Theme::bg_body() };
        let active_ink = crate::design::color::interface_ink().map_or_else(Theme::text, |ink| outline_ink(ink, surface));
        let list = uniform_list("catalogue-list", n, move |range, window, _| {
            range
                .map(|ix| {
                    let (e, parent) = &rows[ix];
                    let folded = collapsed.contains(&e.id);
                    let title = e.id == TITLE;
                    let (size, indent, control) = e.row_metrics(*parent, roomy, can_pin);
                    let avail = width - 2. * ROW_INSET - indent - control;
                    let runs = crate::editor_ui::ui_runs(&e.text, &TextStyle { font_size: px(size).into(), ..style.clone() }, &[], style.color);
                    let full_w = window.text_system().shape_line(e.text.clone(), px(size), &runs, None).width;
                    // The outline: quiet secondary rows, the current one in full text colour.
                    let on = Some(e.id) == active;
                    let color = if on { active_ink } else { Theme::text_caption() };
                    let (id, ent, ent2) = (e.id, entity.clone(), entity.clone());
                    let row = div()
                        .id(("cat-row", ix))
                        .role(gpui::Role::Button).aria_label(e.text.clone())
                        .w(px(width))
                        .h(px(row_h))
                        .items_center().pl(px(ROW_INSET + indent)).pr(px(ROW_INSET))
                        .flex().cursor_pointer()
                        .child(
                            div().flex_1().min_w_0().h(px(22.))
                                .text_size(px(size))
                                .line_height(px(22.))
                                .when(title && can_pin, |d| d.mr(px(control)))
                                .when(title || on, |d| d.font_weight(FontWeight::SEMIBOLD))
                                .text_color(color)
                                .when(!on, |d| d.hover(|s| s.text_color(Theme::text())))
                                .whitespace_nowrap()
                                .overflow_hidden()
                                .text_ellipsis()
                                .child(ui_text(e.text.clone())),
                        )
                        .when(*parent, |d| d.child(div().id(("cat-fold", ix)).occlude().flex_none().w(px(control)).h(px(row_h))
                            .flex().items_center().justify_center().role(gpui::Role::Button)
                            .aria_label(crate::settings::text(if folded { "展开" } else { "折叠" }))
                            .child(icon(if folded { "triangle-right" } else { "triangle-down" }, 10., Theme::icon()))
                            .on_click(move |_, _, cx| {
                                cx.stop_propagation();
                                ent2.update(cx, |ed, cx| {
                                    if !ed.cat_collapsed.remove(&id) { ed.cat_collapsed.insert(id); }
                                    cx.notify();
                                });
                            })))
                        .on_click(move |_, _, cx| ent.update(cx, |ed, cx| {
                            if ed.layout.cat == CatMode::Forced { ed.close_catalogue(cx); }
                            ed.jump_to_heading(id, cx)
                        }));
                    if f32::from(full_w) > avail { row.tip_label(e.text.to_string(), TipSide::Right) } else { row }
                })
                .collect()
        })
        .track_scroll(&self.cat_scroll)
        .w(px(width))
        .h(px(h));
        // A list that scrolls keeps the wheel: the page under it stays put.
        div().w(px(width)).py(px(ROW_INSET)).when(scrolls, |d| d.on_scroll(|_, _, cx| cx.stop_propagation())).child(list).into_any_element()
    }
}


#[cfg(test)]
mod tests {
    use super::{page_layout_with_padding, CatMode, HANDLE_GUTTER, RESPONSE_MIN};

    #[test]
    fn outline_rows_only_reserve_space_for_controls_they_display() {
        let mut entry = super::CatEntry { id: super::TITLE, text: "Plan".into(), level: 1, item: 0 };
        for (touch, target) in [(true, 44.), (false, 32.)] {
            entry.id = super::TITLE;
            assert_eq!(entry.row_metrics(false, touch, false), (14., 0., 0.));
            assert_eq!(entry.row_metrics(false, touch, true), (14., 0., target));
            entry.id = super::BlockId(2);
            entry.level = 1;
            assert_eq!(entry.row_metrics(false, touch, true), (13., 8., 0.));
            assert_eq!(entry.row_metrics(true, touch, false), (13., 8., target));
            entry.level = 2;
            assert_eq!(entry.row_metrics(false, touch, false), (13., 16., 0.));
        }
    }

    #[test]
    fn current_heading_keeps_its_interface_hue_and_reads_on_light_and_dark_surfaces() {
        for accent in [0x1456f0, 0xffba18, 0x9245be] {
            let ink: gpui::Hsla = gpui::rgb(accent).into();
            for background in [0xffffff, 0x262626] {
                let surface = gpui::rgb(background).into();
                let result = super::outline_ink(ink, surface);
                let fg = crate::theme::luminance(result) + 0.05;
                let bg = crate::theme::luminance(surface) + 0.05;
                assert!(fg.max(bg) / fg.min(bg) >= 4.5);
                assert_eq!(result.h, ink.h);
            }
        }
    }

    #[test]
    fn mobile_text_stays_centered_with_floating_controls_and_a_docked_outline() {
        for (width, pad, max) in [(402., 26., None), (440., 29., None), (650., 26., None),
            (756., 28., Some(820.)), (1194., 66., Some(820.)), (1366., 28., None)] {
            for (mode, reserved) in [(CatMode::None, 0.), (CatMode::Unpinned, 0.), (CatMode::Forced, 0.),
                (CatMode::Pinned(154.), 154.), (CatMode::Pinned(350.), super::RESPONSE_MAX)] {
                let layout = super::mobile_page_layout(width, max, pad, mode);
                assert_eq!(layout.ml - reserved, layout.mr);
                assert_eq!(layout.ml + layout.content + layout.mr, width);
                assert!(max.is_none_or(|limit| layout.content <= limit));
            }
        }
    }

    #[test]
    fn compact_pages_keep_handles_inside_the_pane_and_clear_of_the_outline() {
        for pad in [24., 28., 66., 120.] {
            for width in [480., 820., 1280., 2600.] {
                for max in [None, Some(820.), Some(1200.)] {
                    for (has_cat, pinned) in [(false, false), (true, false), (true, true)] {
                        let l = page_layout_with_padding(width, max, has_cat, pinned, pad, RESPONSE_MIN);
                        assert!(l.ml >= HANDLE_GUTTER && l.mr >= pad && l.content > 0., "{l:?}");
                        assert!((l.ml + l.content + l.mr - width).abs() < 0.01);
                        assert!(max.is_none_or(|w| l.content <= w + 0.01), "{l:?}");
                        if let CatMode::Pinned(outline) = l.cat {
                            assert!(outline >= RESPONSE_MIN && l.ml - outline >= HANDLE_GUTTER, "{l:?}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn pinned_outline_uses_measured_width_and_keeps_room_for_text() {
        for outline in [144., 146., 202., super::UNFOLD] {
            let threshold = outline + 66. + super::EDITOR_MIN + 28.;
            let layout = |pane| page_layout_with_padding(pane, Some(820.), true, true, 28., outline);
            assert_eq!(layout(threshold - 1.).cat, CatMode::Forced);
            let at = layout(threshold);
            assert_eq!((at.cat, at.content), (CatMode::Pinned(outline), super::EDITOR_MIN));
            assert_eq!(at.ml - 66., outline);
            let wide = layout(1800.);
            assert_eq!((wide.ml, wide.mr, wide.content), (490., 490., 820.));
        }
    }
}
