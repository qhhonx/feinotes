use crate::app::Workspace;
use crate::sidebar::INDENT;
use crate::store::Entry;
use crate::theme::{self, Theme};
use crate::ui::{icon, ui_text};
use gpui::{prelude::FluentBuilder, *};
use rustc_hash::FxHashMap;
use std::{cell::Cell, collections::{HashSet, VecDeque}, rc::Rc};
use web_time::Instant;

fn pitch() -> f32 { crate::sidebar::row_height() + crate::sidebar::ROW_GAP }
/// Whether clicking a folder open or shut animates (the drawer below): 外观 ›
/// 动画 › 丰富. Otherwise rows appear and go in the same frame. Lifting and
/// dropping an open folder keep their drawers either way.
fn animate_folding() -> bool { crate::settings::motion_high() }
/// Where a row at tree depth `depth` is drawn: a top-level folder is a group heading at the left
/// edge, and what it holds starts there too (no indent for the heading's level).
fn vx(depth: usize) -> f32 { depth.saturating_sub(1) as f32 * crate::sidebar::INDENT }
/// Room above every top-level folder's heading but the first, so the groups stand apart:
/// `g[s]` is what the headings before slot `s` add, and row `i` sits `g[i + 1]` further down.
fn group_gaps(rows: &[Row]) -> Vec<f32> {
    let mut acc = 0.;
    std::iter::once(0.).chain(rows.iter().enumerate().map(|(i, r)| { if i > 0 && r.depth == 0 { acc += crate::sidebar::TOP_GAP; } acc })).collect()
}

/// Where a top-level folder's heading dragged to `y` (its middle, in the list) goes among `rows`
/// (the others'): before the heading whose top is nearest, or after the last group.
fn top_slot(rows: &[Row], g: &[f32], y: f32) -> usize {
    // how far slot `i`'s middle (row `i`'s, as it stands with no slot open) is from `y`
    let off = |i: usize| (i as f32 * pitch() + g[(i + 1).min(rows.len())] + crate::sidebar::ROW_H / 2. - y).abs();
    rows.iter().enumerate().filter(|(_, r)| r.depth == 0).map(|(i, _)| i).chain([rows.len()])
        .min_by(|a, b| off(*a).total_cmp(&off(*b))).unwrap_or(rows.len())
}

fn projected_slot(y: f32, open: Option<usize>, rows: usize) -> usize {
    let pitch = pitch();
    let center = crate::sidebar::row_height() / 2.;
    if let Some(index) = open && (index as f32 * pitch..=(index + 1) as f32 * pitch).contains(&y) { return index; }
    (0..rows).filter(|i| y > (*i + usize::from(open.is_some_and(|index| *i >= index))) as f32 * pitch + center).count()
}

/// A row of the tree; its entry is shared with the cached rows (`RowCache`).
#[derive(Clone)]
struct Row { entry: Rc<Entry>, depth: usize }

/// The tree's rows, kept while nothing they are made of changes: building them
/// walks every entry, most of a frame in a vault of 15,000 notes.
#[derive(Default)]
struct RowCache {
    key: u64,
    order: Option<crate::folder_page::Order>,
    overrides: Rc<crate::folder_page::FolderSorts>,
    expanded: HashSet<String>,
    rows: Rc<Vec<Row>>,
    parents: HashSet<String>,
}

/// A row whose middle a drop goes into: a plain folder. A document, one with child pages (#357)
/// too, only opens a slot before or after it (#418): dropping on a page reorders, never nests.
fn takes_drop(e: &Entry) -> bool { e.meta.folder.is_some() && e.note.is_none() }

/// How deep a slot between `prev` and `next` sits, `desired` by the pointer's x: one under `prev`
/// only when it is a folder or its children are shown right below it (among a page's child pages).
fn slot_depth(prev: Option<&Row>, next: Option<&Row>, desired: usize) -> usize {
    let max = prev.map_or(0, |p| p.depth + usize::from(takes_drop(&p.entry) || next.is_some_and(|n| n.depth > p.depth)));
    let min = next.map_or(0, |r| r.depth);
    desired.clamp(min.min(max), max)
}

/// Seconds a dragged row must rest on a collapsed folder before it opens.
const DWELL: f32 = 0.45;

/// A damped spring per axis; the layout uses (x, y, width), the drop wash (x, y, width, height).
#[derive(Clone, Copy)]
pub(crate) struct Spring<const N: usize = 3> { pub p: [f32; N], pub v: [f32; N], pub target: [f32; N], remainder: [f32; N] }
impl<const N: usize> Spring<N> {
    pub(crate) fn new(p: [f32; N]) -> Self { Self::from_to(p, p) }
    pub(crate) fn from_to(p: [f32; N], target: [f32; N]) -> Self { Self { p, v: [0.; N], target, remainder: [0.; N] } }
    pub(crate) fn step(&mut self, dt: f32) -> bool {
        if self.p == self.target && self.v == [0.; N] { self.remainder = [0.; N]; return false; }
        let mut moving = false;
        for i in 0..N {
            if self.p[i] == self.target[i] && self.v[i] == 0. { self.remainder[i] = 0.; continue; }
            // Integrate relative to the target. At a deep row's absolute y a substep can be
            // smaller than one float increment, leaving the spring requesting frames forever.
            let mut distance = (self.p[i] - self.target[i]) + self.remainder[i];
            for _ in 0..4 {
                self.v[i] += (-420. * distance - 31. * self.v[i]) * dt / 4.;
                distance += self.v[i] * dt / 4.;
            }
            self.p[i] = self.target[i] + distance;
            self.remainder[i] = distance - (self.p[i] - self.target[i]);
            if distance.abs() < 0.05 && self.v[i].abs() < 0.1 { self.p[i] = self.target[i]; self.v[i] = 0.; self.remainder[i] = 0.; }
            else { moving = true; }
        }
        moving
    }
}

/// A scalar spring for opacities and scales: `k` stiffness, `c` damping
/// (critical at 2√k; below that it overshoots, which is what the pops want).
#[derive(Clone, Copy)]
pub(crate) struct Fade { pub p: f32, pub v: f32, pub to: f32, k: f32, c: f32 }
impl Fade {
    pub(crate) const fn new(p: f32, k: f32, c: f32) -> Self { Self { p, v: 0., to: p, k, c } }
    pub(crate) fn from(mut self, p: f32, to: f32) -> Self { self.p = p; self.to = to; self.v = 0.; self }
    pub(crate) fn step(&mut self, dt: f32) -> bool {
        if self.p == self.to && self.v == 0. { return false; }
        for _ in 0..4 {
            self.v += (self.k * (self.to - self.p) - self.c * self.v) * dt / 4.;
            self.p += self.v * dt / 4.;
        }
        if (self.p - self.to).abs() < 0.002 && self.v.abs() < 0.02 { self.p = self.to; self.v = 0.; false } else { true }
    }
    pub(crate) fn unit(&self) -> f32 { self.p.clamp(0., 1.) }
}

const SHOW: Fade = Fade::new(1., 260., 30.);
const HOVER_IN: (f32, f32) = (1100., 66.);
const HOVER_OUT: (f32, f32) = (300., 35.);
/// The row the pointer just left for another one: gone in about 80 ms.
const HOVER_SWITCH: (f32, f32) = (2500., 100.);
pub(crate) const QUICK: Fade = Fade::new(0., 520., 46.);
const VANISH: Fade = Fade::new(0., 900., 60.);

/// Everything a row animates besides its place: entering, hover wash, the glow
/// after landing, the icon's bounce and the card it sinks back from.
#[derive(Clone, Copy)]
struct RowFx { show: Fade, hover: Fade, glow: Fade, pop: Fade, lift: Fade }
impl RowFx {
    fn new() -> Self {
        Self { show: SHOW, hover: Fade::new(0., HOVER_IN.0, HOVER_IN.1), glow: Fade::new(0., 22., 9.4),
            pop: Fade::new(1., 600., 15.), lift: Fade::new(0., 170., 26.) }
    }
    fn step(&mut self, dt: f32) -> bool {
        let mut m = false;
        for f in [&mut self.show, &mut self.hover, &mut self.glow, &mut self.pop, &mut self.lift] { m |= f.step(dt); }
        m
    }
}

/// A row that just left the list some other way than its folder closing (it was
/// deleted, or lifted with a dragged folder): it fades out where it stood.
struct Leaving { row: Row, pos: Spring, alpha: Fade }

/// A folder opening or closing, as one drawer: a clip under the folder's row
/// that grows or shrinks, its rows already in their final places inside, so
/// the edge reveals them in reading order and nothing ever overlaps. The rows
/// below ride on the edge. `folder: None`: the whole list as one drawer;
/// `anchor`: a lifted folder has no row on screen, so its drawer closes at
/// that row index instead (the slot the row left).
///
/// Timed, not sprung: the edge only travels the part of the drawer that can
/// be seen (the rest appears or goes at once), in a time that grows with that
/// distance — a couple of rows in 0.15 s, a screenful in 0.25 s — on an
/// ease-out, so it starts at once and stops without a crawl. Closing takes
/// four fifths of that. Reversing starts a new run from where the edge is.
struct Drawer { folder: Option<String>, rows: Vec<Row>, opening: bool, anchor: Option<usize>, h: f32, from: f32, t: f32, dur: Option<f32>, done: bool }
impl Drawer {
    fn new(folder: Option<String>, rows: Vec<Row>, opening: bool, anchor: Option<usize>, h: f32) -> Self {
        Self { folder, rows, opening, anchor, h, from: h, t: 0., dur: None, done: false }
    }
    /// One frame: `span` is how far the edge can travel on screen, `full` the drawer's whole height.
    fn step(&mut self, dt: f32, span: f32, full: f32) {
        let span = span.clamp(pitch().min(full), full.max(0.));
        let goal = if self.opening { span } else { 0. };
        let dur = *self.dur.get_or_insert_with(|| {
            self.from = self.h.min(span);
            let open = (0.13 + 0.012 * (goal - self.from).abs() / pitch()).clamp(0.15, 0.25);
            if self.opening { open } else { open * 0.8 }
        });
        self.t += dt;
        let x = (self.t / dur).min(1.);
        self.h = self.from + (goal - self.from) * (1. - (1. - x).powi(3));
        if x >= 1. { self.done = true; if self.opening { self.h = full; } }
    }
}

/// The selection: drawn under its row, moving with it (folders opening, rows
/// making room in a drag). A click moves it to the new row at once; with
/// 动画 › 丰富 it glides there instead.
struct Pill { id: String, pos: Spring, travel: bool, fill: Hsla }

#[derive(Clone)]
enum SharedDragRoom {
    #[cfg(all(target_os = "macos", feature = "cloudkit-sync"))]
    Native(crate::cloud_sync::shared::Room),
    #[cfg(all(target_family = "wasm", feature = "web-sync"))]
    Web { source: String, root: String },
}

#[derive(Clone)]
#[cfg(any(all(target_os = "macos", feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync")))]
pub(crate) struct SharedFolderInsertion {
    pub parent: String,
    pub before: Option<String>,
}

#[cfg(not(any(all(target_os = "macos", feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync"))))]
type SharedFolderInsertion = ();

pub(crate) struct Drag {
    id: String,
    start: Point<Pixels>,
    at: Point<Pixels>,
    offset: Point<Pixels>,
    started: bool,
    navigation_only: bool,
    room: Option<SharedDragRoom>,
    insertion: Option<SharedFolderInsertion>,
    shared_parent: Option<String>,
    shared_slot: bool,
    excluded: HashSet<String>,
    index: usize,
    depth: usize,
    initial_depth: usize,
    parent: Option<String>,
    original_index: usize,
    original_depth: usize,
    hover: Option<FolderHover>,
    ghost: Spring,
    lift: Fade,
}

impl Drag {
    fn slot(&self) -> Option<(usize, usize)> {
        if self.moves_shared_item() && !self.shared_slot { return None; }
        Some((self.index, self.depth))
    }

    fn moves_shared_item(&self) -> bool { self.room.is_some() }
}

struct FolderHover {
    id: String,
    at: Point<Pixels>,
    started: Instant,
}

/// The same dwell, feedback and expansion for ordinary and shared folders.
fn hover_folder(drag: &mut Drag, id: &str, fx: &mut FxHashMap<String, RowFx>, expanded: &mut HashSet<String>) -> bool {
    let entered = drag.hover.as_ref().is_none_or(|hover| hover.id != id);
    if entered {
        drag.hover = Some(FolderHover { id: id.to_owned(), at: drag.at, started: Instant::now() });
        if let Some(f) = fx.get_mut(id) { f.pop.v += 3.2; }
    }
    let hover = drag.hover.as_mut().expect("active folder hover");
    hover.at = drag.at;
    if hover.started.elapsed().as_secs_f32() >= DWELL
        && expanded.insert(id.to_owned()) && let Some(f) = fx.get_mut(id) { f.pop.v += 4.; }
    entered
}

fn project_inside_folder(drag: &mut Drag, index: usize, row: &Row, fx: &mut FxHashMap<String, RowFx>, expanded: &mut HashSet<String>) {
    if hover_folder(drag, &row.entry.id, fx, expanded) {
        drag.initial_depth = row.depth + 1;
        drag.start.x = drag.at.x;
    }
    drag.index = index + 1;
    drag.depth = row.depth + 1;
    drag.parent = Some(row.entry.id.clone());
}

#[derive(Clone)]
struct PendingMove { id: String, parent: Option<String>, before: Option<String>, history: u64 }

#[derive(Default)]
pub(crate) struct SidebarDrag {
    pub active: Option<Drag>,
    pub(crate) shared_rows: Option<Vec<Entry>>,
    pub(crate) personal_rows: Option<Vec<Entry>>,
    bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    measured_offset: Rc<Cell<Pixels>>,
    springs: FxHashMap<String, Spring>,
    last_frame: Option<Instant>,
    pending: VecDeque<PendingMove>,
    saving: bool,
    fx: FxHashMap<String, RowFx>,
    shown: Vec<Row>,
    /// Width and hovered row when every row spring reached rest in the ordinary tree layout.
    settled: Option<(f32, Option<String>)>,
    leaving: FxHashMap<String, Leaving>,
    hovered: Option<String>,
    primed: bool,
    pill: Option<Pill>,
    zone: Option<(Spring<4>, Fade)>,
    slot: Option<(Spring, Fade)>,
    drawers: Vec<Drawer>,
    /// The folders open last frame, to notice one opening or closing.
    was_open: HashSet<String>,
    /// A dropped folder whose rows should open back out under it.
    reopen: Option<String>,
    /// The rename field fading in over its row.
    rename_fx: Option<(String, Fade)>,
    /// The press that is about to click a row landed on a folder's icon
    /// (its chevron), and whether ⌥ was down: that folds the whole subtree.
    pub icon_press: bool,
    pub icon_alt: bool,
    /// The press held ⌘ (Ctrl elsewhere): the row opens in a tab of its own, behind (tabs.rs).
    pub tab_press: bool,
    /// The tree's rows, and the folders with something in them (they get a chevron).
    rows: std::cell::RefCell<RowCache>,
    /// 置顶's rows, dragged into an order of their own (`pin_drag`).
    pub pins: crate::pin_drag::PinRows,
}

impl SidebarDrag {
    pub(crate) fn reset(&mut self) {
        self.springs.clear(); self.fx.clear(); self.shown.clear(); self.leaving.clear(); self.pill = None; self.drawers.clear();
        self.primed = false; self.rows.replace(RowCache::default());
    }

    /// How far a row's hover has faded in (0–1): drives its wash and its buttons.
    pub(crate) fn reveal(&self, id: &str) -> f32 { self.fx.get(id).map_or(0., |f| f.hover.unit()) }
    /// The folder icon's scale (rests at 1, bounces when kicked).
    pub(crate) fn pop(&self, id: &str) -> f32 { self.fx.get(id).map_or(1., |f| f.pop.p.max(0.5)) }
    pub(crate) fn has_children(&self, id: &str) -> bool { self.rows.borrow().parents.contains(id) }
    /// How far the rename field on `id` has faded in (0–1).
    pub(crate) fn rename_in(&self, id: &str) -> f32 { self.rename_fx.as_ref().filter(|(r, _)| r == id).map_or(1., |(_, f)| f.unit()) }
    fn settle_drag(&mut self, d: &Drag, index: usize, depth: usize, accepted: bool) {
        // Drop the overlay immediately: normal row color and hit testing resume this frame.
        // Seed the real row at the pointer so it settles without a second visual swap.
        let bounds = self.bounds.get();
        // The card keeps its lifted size and shadow and sinks back from there.
        let lift = d.lift.unit();
        let mut spring = d.ghost;
        if let Some(b) = bounds { spring.p[0] -= f32::from(b.left()); spring.p[1] -= f32::from(b.top()); }
        spring.p[0] -= 3. * lift; spring.p[1] -= lift; spring.p[2] += 6. * lift;
        spring.target = [depth as f32 * INDENT, index as f32 * pitch(), spring.p[2]];
        self.springs.insert(d.id.clone(), spring);
        let fx = self.fx.entry(d.id.clone()).or_insert_with(RowFx::new);
        fx.show = SHOW;
        fx.lift = fx.lift.from(lift, 0.);
        if accepted { fx.glow = fx.glow.from(1., 0.); }
        // The card covers the slot as it lands; the slot goes at once instead of stacking under it.
        self.slot = None;
    }

    pub(crate) fn kick(&mut self, id: &str, v: f32) { if let Some(f) = self.fx.get_mut(id) { f.pop.v += v; } }
}

/// A row's face without its controls: the drag ghost and rows on their way out.
fn scoped_row_face(e: &Entry, open: bool, shared: bool, cx: &App) -> Div {
    let folder = crate::sidebar::folder_glyph(e, open, !shared, cx);
    div().h(px(crate::sidebar::row_height())).w_full().pl(px(6.)).flex().items_center()
        .child(div().size(px(20.)).flex_none().flex().items_center().justify_center().map(|d| match &e.icon {
            _ if let Some(glyph) = folder => d.child(icon(glyph, crate::sidebar::row_icon(), crate::sidebar::folder_color())),
            _ if e.meta.named_by_file() => d.child(icon(crate::search::file_glyph(&e.meta), crate::sidebar::row_icon(), Theme::icon())),
            Some(em) => d.text_size(px(13.)).line_height(px(20.)).child(em.clone()),
            None => d.child(icon("doc", crate::sidebar::row_icon(), Theme::icon())),
        }))
        .child(div().pl(px(9.)).flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().text_size(px(13.))
            .child(ui_text(crate::settings::display_title(&e.title))))
}

/// A row's face without its controls: the drag ghost and rows on their way out. Folders keep one glyph, open or not.
pub(crate) fn row_face(e: &Entry) -> Div {
    div().h(px(crate::sidebar::ROW_H)).w_full().pl(px(6.)).flex().items_center()
        .child(div().size(px(20.)).flex_none().flex().items_center().justify_center().map(|d| match &e.icon {
            _ if e.meta.folder.is_some() && e.note.is_none() => d.child(icon("folder", crate::sidebar::row_icon(), Theme::icon())),
            _ if e.meta.named_by_file() => d.child(icon(crate::search::file_glyph(&e.meta), crate::sidebar::row_icon(), Theme::icon())),
            Some(em) => d.text_size(px(13.)).line_height(px(20.)).child(em.clone()),
            None => d.child(icon("doc", crate::sidebar::row_icon(), Theme::icon())),
        }))
        .child(div().pl(px(9.)).flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().text_size(px(13.))
            .child(ui_text(crate::settings::display_title(&e.title))))
}

pub(crate) fn faded(shadows: Vec<BoxShadow>, a: f32) -> Vec<BoxShadow> {
    shadows.into_iter().map(|mut s| { s.color = s.color.opacity(a); s }).collect()
}


impl Workspace {
    pub(crate) fn with_sidebar<R>(&mut self, shared: bool, f: impl FnOnce(&mut Self) -> R) -> R {
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        if shared {
            std::mem::swap(&mut self.folder_drag, &mut self.web_shared_drag);
            // The library scopes share one scroll viewport. Only the legacy
            // sidebar mounts an independent scroll container for shared rows.
            if !crate::WEB_LIBRARY {
                std::mem::swap(&mut self.list_scroll, &mut self.web_shared_scroll);
            }
        }
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        if shared {
            std::mem::swap(&mut self.folder_drag, &mut self.sharing.sidebar);
            std::mem::swap(&mut self.expanded, &mut self.sharing.expanded);
        }
        #[cfg(not(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync")))]
        let _ = shared;
        let result = f(self);
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        if shared {
            std::mem::swap(&mut self.folder_drag, &mut self.web_shared_drag);
            if !crate::WEB_LIBRARY {
                std::mem::swap(&mut self.list_scroll, &mut self.web_shared_scroll);
            }
        }
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        if shared {
            std::mem::swap(&mut self.folder_drag, &mut self.sharing.sidebar);
            std::mem::swap(&mut self.expanded, &mut self.sharing.expanded);
        }
        result
    }

    fn drag_entries(&self) -> &[Entry] {
        self.folder_drag.shared_rows.as_deref().or(self.folder_drag.personal_rows.as_deref()).unwrap_or(&self.entries)
    }

    fn drag_order(&self) -> Option<crate::home::Order> {
        #[cfg(any(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync")))]
        if let Some(entries)=&self.folder_drag.shared_rows { return Some(self.shared_sidebar_order(entries)); }
        Some(self.home.order_rule())
    }

    pub(crate) fn tree_rows(&self) -> Vec<(String, usize)> { self.drag_rows().iter().map(|r| (r.entry.id.clone(), r.depth)).collect() }
    /// Whether row `id` opens (a folder, a page with child pages).
    pub(crate) fn tree_opens(&self, id: &str) -> bool {
        self.folder_drag.has_children(id) || self.entries.iter().any(|e| e.id == id && e.meta.folder.is_some())
    }
    /// Row `i`'s box in the window as last laid out, the list scrolled as it is now.
    pub(crate) fn tree_row_box(&self, i: usize) -> Option<Bounds<Pixels>> {
        let rows = self.drag_rows();
        let g = self.tree_group_gaps(&rows);
        let b = self.folder_drag.bounds.get()?;
        let top = b.top() + (self.list_scroll.offset().y - self.folder_drag.measured_offset.get()) + px(i as f32 * pitch() + g.get(i + 1).copied().unwrap_or(0.));
        Some(Bounds::new(point(b.left(), top), size(b.size.width, px(crate::sidebar::row_height()))))
    }
    /// Scrolls the list so row `i` shows whole.
    pub(crate) fn tree_reveal(&mut self, i: usize) {
        let (Some(r), sb) = (self.tree_row_box(i), self.list_scroll.bounds()) else { return };
        let mut o = self.list_scroll.offset();
        if r.top() < sb.top() { o.y += sb.top() - r.top(); } else if r.bottom() > sb.bottom() { o.y -= r.bottom() - sb.bottom(); } else { return }
        self.list_scroll.set_offset(o);
    }

    fn tree_group_gaps(&self, rows: &[Row]) -> Vec<f32> {
        if crate::FEI_NOTES || self.store.is_session() || self.folder_drag.shared_rows.is_some() {
            return vec![0.; rows.len() + 1];
        }
        group_gaps(rows)
    }

    fn drag_rows(&self) -> Vec<Row> {
        let entries = self.drag_entries();
        let key = crate::tree::shape_key(entries);
        let order = if crate::FEI_NOTES || self.folder_drag.shared_rows.is_some() {
            self.drag_order().map(crate::folder_page::Order::from_home)
        } else {
            Some(self.folder_page.order())
        };
        let overrides = self.folder_page.overrides().clone();
        let mut c = self.folder_drag.rows.borrow_mut();
        if c.key != key || c.order != order || c.expanded != self.expanded || !Rc::ptr_eq(&c.overrides, &overrides) {
            c.rows = crate::tree::Tree::with_root_options(entries, order, Some(&overrides), self.folder_drag.shared_rows.is_none()).rows(|id| self.expanded.contains(id)).into_iter()
                .map(|(e, depth)| Row { entry: Rc::new(crate::tree::face(e)), depth }).collect::<Vec<_>>().into();
            // A folder's 正文 is its own row, not something inside it.
            let notes: HashSet<&str> = entries.iter().filter_map(|e| e.note.as_deref()).collect();
            let parents = entries.iter().filter(|e| !notes.contains(e.id.as_str())).filter_map(|e| e.meta.parent.clone()).collect();
            *c = RowCache { key, order, overrides, expanded: self.expanded.clone(), rows: std::mem::take(&mut c.rows), parents };
        }
        c.rows.iter().filter(|r| self.folder_drag.shared_rows.is_some() || !crate::web_shared_route(&r.entry.id))
            .filter(|r| self.folder_drag.active.as_ref().is_none_or(|d| !d.started || !d.excluded.contains(&r.entry.id))).cloned().collect()
    }

    pub(crate) fn arm_folder_drag(&mut self, id: &str, at: Point<Pixels>, cx: &mut Context<Self>) {
        let rows = self.drag_rows();
        let Some(index) = rows.iter().position(|r| r.entry.id == id) else { return };
        let Some(bounds) = self.folder_drag.bounds.get() else { return };
        let Some(s) = self.folder_drag.springs.get(id) else { return };
        let origin = bounds.origin + point(px(s.p[0]), px(s.p[1]));
        let share_root = rows[index].entry.meta.share_root.as_deref();
        let navigation_only = share_root.is_some_and(|root| self.folder_drag.shared_rows.is_some() || root != id);
        let _ = cx;
        #[cfg(all(target_os = "macos", feature = "cloudkit-sync"))]
        let room = share_root.filter(|root| *root != id).and_then(|root| self.shared_drag_room(root, cx)).map(SharedDragRoom::Native);
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        let room = crate::browser_sync::sidebar_shared_drag(&rows[index].entry).map(|(source, root)| SharedDragRoom::Web { source, root });
        #[cfg(not(any(all(target_os = "macos", feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync"))))]
        let room: Option<SharedDragRoom> = None;
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        let navigation_only = navigation_only || self.folder_drag.shared_rows.is_some();
        let navigation_only = navigation_only && room.is_none();
        self.folder_drag.active = Some(Drag {
            id: id.to_string(), start: at, at, offset: at - origin, started: false,
            navigation_only,
            room,
            insertion: None,
            shared_parent: rows[index].entry.meta.parent.clone(),
            shared_slot: true,
            excluded: crate::tree::Tree::new(self.drag_entries()).subtree(id).into_iter().collect(),
            index, depth: rows[index].depth, initial_depth: rows[index].depth, parent: rows[index].entry.meta.parent.clone(),
            original_index: index, original_depth: rows[index].depth, hover: None,
            ghost: Spring::new([f32::from(origin.x), f32::from(origin.y), s.p[2]]), lift: Fade::new(0., 520., 24.),
        });
        cx.notify();
    }

    pub(crate) fn move_folder_drag(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        if self.folder_drag.pins.active.is_some() {
            self.move_pin_drag(at, true, window, cx);
            return;
        }
        let Some(d) = self.folder_drag.active.as_mut() else { return };
        d.at = at;
        let file_root_movable = !crate::FEI_NOTES && !self.store.is_session() && self.folder_drag.shared_rows.is_none();
        if !d.started && (crate::shared_store::root_of_row(&d.id).is_none() || file_root_movable) && (f32::from(at.x - d.start.x).hypot(f32::from(at.y - d.start.y)) >= 4.) {
            // A read-only projection still supports clicks.
            if d.navigation_only {
                self.folder_drag.active = None;
                self.folder_drag.icon_press = false; self.folder_drag.icon_alt = false;
                return;
            }
            d.started = true; d.lift.to = 1.;
            self.folder_drag.icon_press = false;
            self.folder_drag.icon_alt = false;
            self.row_menu = None; self.create_menu = None;
            crate::gpui_compat::focus(window, &self.focus, cx);
        }
        self.project_folder_drop(cx);
        cx.notify();
    }

    fn lift_folder_drag(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(drag) = self.folder_drag.active.as_mut().filter(|drag| !drag.navigation_only) else { return false; };
        drag.started = true;
        drag.lift.to = 1.;
        self.folder_drag.icon_press = false;
        self.folder_drag.icon_alt = false;
        self.row_menu = None;
        self.create_menu = None;
        crate::gpui_compat::focus(window, &self.focus, cx);
        true
    }

    /// Touch: a long press on a row lifts it at once (as a press and a 4pt move
    /// does with the mouse). Returns whether it did.
    fn touch_row_press(&mut self, id: &str, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if crate::FEI_NOTES || crate::shared_store::top_of_row(id).is_some() { return false; }
        // A phone's drawer: the row's menu first; the finger moving on carries the row (`on_row_long_press`).
        if self.drawer(window) { self.hold_drawer_row(id, at, cx); return true; }
        self.lift_row(id, at, window, cx)
    }

    fn lift_row(&mut self, id: &str, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.arm_folder_drag(id, at, cx);
        if self.folder_drag.active.is_none() { return false; }
        log::info!("touch: sidebar row {id} picked up at {at:?}");
        crate::phone::haptic(crate::phone::Haptic::Medium);
        if !self.lift_folder_drag(window, cx) { return false; }
        self.project_folder_drop(cx);
        true
    }

    /// Touch: the rest of a long press that lifted a row.
    pub(crate) fn on_row_long_press(&mut self, ev: &LongPressEvent, window: &mut Window, cx: &mut Context<Self>) {
        match self.held_moved(ev, cx) {
            Ok(id) => { if !self.lift_row(&id, ev.position, window, cx) { return; } }
            Err(true) => return,
            Err(false) => {}
        }
        if !self.folder_drag.active.as_ref().is_some_and(|d| d.started) { return; }
        match ev.phase {
            TouchPhase::Started => {}
            TouchPhase::Moved => self.move_folder_drag(ev.position, window, cx),
            TouchPhase::Ended => {
                log::info!("touch: sidebar row let go at {:?}", ev.position);
                self.move_folder_drag(ev.position, window, cx);
                self.end_folder_drag(false, window, cx);
            }
            TouchPhase::Cancelled => { log::info!("touch: sidebar row drag cancelled"); self.end_folder_drag(true, window, cx); }
        }
    }

    /// Touch: a row's long press, which lifts it. The hitbox keeps a menu over
    /// the row from passing the press through.
    pub(crate) fn sidebar_row_hold(&self, id: &str, cx: &mut Context<Self>) -> AnyElement {
        let (id, ws) = (id.to_string(), cx.entity());
        canvas(|b, window, _| window.insert_hitbox(b, HitboxBehavior::Normal), move |_, hitbox, window, _| {
            window.on_mouse_event(move |ev: &LongPressEvent, phase, window, cx| {
                if phase != DispatchPhase::Bubble || ev.phase != TouchPhase::Started || !hitbox.is_hovered(window) { return; }
                if ws.update(cx, |w, cx| w.touch_row_press(&id, ev.position, window, cx)) { window.prevent_default(); cx.stop_propagation(); }
            });
        }).absolute().inset_0().into_any_element()
    }

    fn project_folder_drop(&mut self, _cx: &App) {
        let Some(bounds) = self.folder_drag.bounds.get() else { return };
        let rows = self.drag_rows();
        let Some(drag) = self.folder_drag.active.as_ref().filter(|d| d.started) else { return };
        let pointer = drag.at - bounds.origin;
        // Hit the folder where its row is currently drawn, even while rows are making room.
        let over_folder = |i: usize, row: &Row| {
            let top = self.folder_drag.springs.get(&row.entry.id).map_or(
                (i + usize::from(drag.slot().is_some_and(|(index, _)| i >= index))) as f32 * pitch(), |s| s.p[1]);
            row.entry.meta.folder.is_some() && f32::from(pointer.y) > top + 5.
                && f32::from(pointer.y) < top + 26. && f32::from(pointer.x) >= row.depth as f32 * INDENT
        };
        if let Some(room) = &drag.room {
            let available = match room {
                #[cfg(all(target_os = "macos", feature = "cloudkit-sync"))]
                SharedDragRoom::Native(_) => true,
                #[cfg(all(target_family = "wasm", feature = "web-sync"))]
                SharedDragRoom::Web { source, root } => crate::browser_sync::shared_move_root(std::slice::from_ref(source))
                    .is_some_and(|(scope, _)| scope == *root),
                #[cfg(not(any(all(target_os = "macos", feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync"))))]
                _ => false,
            };
            let slot = available.then(|| self.shared_sibling_slot(drag, &rows)).flatten();
            let in_slot = drag.insertion.is_some() && slot.is_some()
                && (drag.index as f32 * pitch()..(drag.index + 1) as f32 * pitch()).contains(&f32::from(pointer.y));
            let inside = available && self.list_scroll.bounds().contains(&drag.at) && bounds.contains(&drag.at);
            // Opening or closing a row slot can move the folder under a stationary
            // pointer. Keep the captured target until the pointer actually moves.
            let allowed = |row: &Row| {
                let _ = row;
                match room {
                    #[cfg(all(target_os = "macos", feature = "cloudkit-sync"))]
                    SharedDragRoom::Native(room) => Self::shared_drop_allowed(self.drag_entries(), room, &drag.id, &row.entry.id),
                    #[cfg(all(target_family = "wasm", feature = "web-sync"))]
                    SharedDragRoom::Web { source, root } => self.drag_entries().iter().find(|entry| entry.id == drag.id)
                        .is_some_and(|entry| entry.meta.parent.as_ref() != Some(&row.entry.id))
                        && crate::browser_sync::sidebar_shared_target(root, &row.entry)
                            .is_some_and(|target| target != *source && crate::browser_sync::can_create_in_shared_folder(&target)),
                    #[cfg(not(any(all(target_os = "macos", feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync"))))]
                    _ => false,
                }
            };
            let folder = inside.then(|| {
                drag.hover.as_ref().filter(|hover| hover.at == drag.at)
                    .and_then(|hover| rows.iter().enumerate().find(|(_, row)| row.entry.id == hover.id && allowed(row)))
                    .or_else(|| rows.iter().enumerate().find(|(i, row)| !in_slot && over_folder(*i, row) && allowed(row)))
            }).flatten();
            if let Some(d) = self.folder_drag.active.as_mut() {
                if let Some((index, row)) = folder {
                    project_inside_folder(d, index, row, &mut self.folder_drag.fx, &mut self.expanded);
                    d.insertion = None;
                } else {
                    d.hover = None;
                    d.parent = None;
                    d.insertion = slot.map(|(index, position)| {
                        d.index = index;
                        d.depth = d.original_depth;
                        position
                    });
                }
                d.shared_slot = d.parent.is_some() || d.insertion.is_some();
            }
            return;
        }
        let shared = self.folder_drag.shared_rows.is_some();
        let file_root_drag = !shared && !crate::FEI_NOTES && !self.store.is_session() && crate::shared_store::top_of_row(&drag.id).is_some();
        let group_gaps = self.tree_group_gaps(&rows);
        let drop_folder = |row: &Row| takes_drop(&row.entry) && (!shared || row.entry.id.starts_with("collection-"));
        let folder = rows.iter().enumerate().find(|(i, row)| drop_folder(row) && over_folder(*i, row));
        let Some(d) = self.folder_drag.active.as_mut().filter(|d| d.started) else { return };
        let y = f32::from(d.at.y - d.offset.y - bounds.top()) + crate::sidebar::row_height() / 2.;
        if file_root_drag {
            d.parent = None;
            d.depth = 0;
            d.index = top_slot(&rows, &group_gaps, y);
            d.hover = None;
            return;
        }
        let desired = (d.initial_depth as i32 + (f32::from(d.at.x - d.start.x) / INDENT).round() as i32).max(0) as usize;
        // Hit the visible folder row with the pointer, including collapsed folders.
        // Accept immediately; the dwell timer only controls automatic expansion.
        if let Some((i, r)) = folder {
            project_inside_folder(d, i, r, &mut self.folder_drag.fx, &mut self.expanded);
            return;
        }
        d.hover = None;
        let index = projected_slot(y, Some(d.index), rows.len());
        let depth = slot_depth(index.checked_sub(1).and_then(|i| rows.get(i)), rows.get(index), desired);
        let parent = if depth == 0 { None } else { rows[..index].iter().rev().find(|r| r.depth + 1 == depth && drop_folder(r)).map(|r| r.entry.id.clone()) };
        d.index = index; d.depth = depth; d.parent = parent;
    }

    #[cfg(all(target_family = "wasm", feature = "web-sync"))]
    fn commit_web_sidebar_drop(&mut self, source: &str, root: &str, insertion: Option<SharedFolderInsertion>,
        folder: Option<String>, cx: &mut Context<Self>) {
        let result = (|| {
            let resolve = |id: &str| self.entries.iter().find(|entry| entry.id == id)
                .and_then(|entry| crate::browser_sync::sidebar_shared_target(root, entry))
                .ok_or_else(|| anyhow::anyhow!("目标位置已改变，请重试"));
            if let Some(slot) = insertion {
                let parent = resolve(&slot.parent)?;
                let before = slot.before.as_deref().map(resolve).transpose()?;
                crate::browser_sync::reorder_shared_child(source, &parent, before.as_deref())
            } else if let Some(folder) = folder {
                crate::browser_sync::move_shared_children(&[source.to_owned()], &resolve(&folder)?)
            } else { Ok(()) }
        })();
        if let Err(error) = result { self.show_toast_kind(crate::ui::ToastKind::Error, &error.to_string(), cx); }
        else { self.refresh_web_library(cx); }
    }

    fn shared_sibling_slot(&self, d: &Drag, rows: &[Row]) -> Option<(usize, SharedFolderInsertion)> {
        let parent = d.shared_parent.as_ref()?;
        let bounds = self.folder_drag.bounds.get()?;
        if !self.list_scroll.bounds().contains(&d.at) || !bounds.contains(&d.at) { return None; }
        let parent_index = rows.iter().position(|row| &row.entry.id == parent)?;
        let first = parent_index + 1;
        let end = rows[first..].iter().position(|row| row.depth <= rows[parent_index].depth).map_or(rows.len(), |n| first + n);
        let open = d.slot().map(|(index, _)| index);
        let visible_end = end + usize::from(open.is_some());
        let y = f32::from(d.at.y - bounds.top());
        if y < first as f32 * pitch() - 3. || y > visible_end as f32 * pitch() + 3. { return None; }
        let y = y - f32::from(d.offset.y) + 15.;
        let projected = projected_slot(y, open, rows.len());
        // Only the gaps between direct siblings are legal. An expanded folder
        // and all of its descendants occupy a single position in this order.
        let (index, before) = rows[first..end].iter().enumerate()
            .filter(|(_, row)| row.entry.meta.parent.as_ref() == Some(parent))
            .map(|(i, row)| (first + i, Some(row.entry.id.clone())))
            .chain(std::iter::once((end, None)))
            .min_by_key(|(index, _)| index.abs_diff(projected))?;
        #[cfg(any(all(target_os = "macos", feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync")))]
        { Some((index, SharedFolderInsertion { parent: parent.clone(), before })) }
        #[cfg(not(any(all(target_os = "macos", feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync"))))]
        { let _ = before; Some((index, ())) }
    }

    /// Where something dragged in from outside the tree lands at `at`: into the
    /// folder row under it (`takes_drop`), or a slot between rows (as a row being moved gets),
    /// beside the row below it.
    /// tree, not back in its own section.
    pub(crate) fn sidebar_target(&self, at: Point<Pixels>, local: bool) -> Option<crate::sidebar_drop::SidebarDropAt> {
        use crate::sidebar_drop::SidebarDropAt;
        if !self.list_scroll.bounds().contains(&at) { return None; }
        let Some(b) = self.folder_drag.bounds.get() else { return (!local).then(SidebarDropAt::top) };
        let rows = self.drag_rows();
        let y = f32::from(at.y - b.top());
        let g = self.tree_group_gaps(&rows);
        // Below the tree: the end of 我的文档 (a 本机文件 row over its own section: nowhere).
        if y > (rows.len() + 1) as f32 * pitch() + g[rows.len()] + 6. { return (!local).then_some(SidebarDropAt { parent: None, slot: Some((rows.len(), 0)), before: None }); }
        // Rows where they stand with the open slot, as for a row being moved: the hit stays put while they make room.
        let cur = self.sidebar_drop.as_ref().and_then(|t| t.slot).map(|s| s.0);
        let top_of = |i: usize| (i + usize::from(cur.is_some_and(|c| i >= c))) as f32 * pitch() + g[i + 1];
        if let Some((_, r)) = rows.iter().enumerate().find(|(i, r)| takes_drop(&r.entry) && y > top_of(*i) + 5. && y < top_of(*i) + 26.) {
            return Some(SidebarDropAt { parent: Some(r.entry.id.clone()), slot: None, before: None });
        }
        let index = rows.iter().enumerate().filter(|(i, _)| y > top_of(*i) + crate::sidebar::row_height() / 2.).count();
        Some(match rows.get(index) {
            Some(r) => SidebarDropAt { parent: r.entry.meta.parent.clone(), slot: Some((index, r.depth)), before: Some(r.entry.id.clone()) },
            None => SidebarDropAt { parent: None, slot: Some((index, 0)), before: None },
        })
    }

    pub(crate) fn folder_drop_target(&self, id: &str) -> bool {
        self.sidebar_drop.as_ref().is_some_and(|t| t.parent.as_deref() == Some(id)) || self.folder_drag.active.as_ref().is_some_and(|d| {
            let b = self.list_scroll.bounds();
            d.started && d.parent.as_deref() == Some(id)
                && d.at.x >= b.left() && d.at.x <= b.right() && d.at.y >= b.top() && d.at.y <= b.bottom()
        })
    }

    pub(crate) fn end_folder_drag(&mut self, cancel: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.folder_drag.pins.active.is_some() {
            self.end_pin_drag(cancel, cx);
            return;
        }
        if self.folder_drag.active.as_ref().is_some_and(Drag::moves_shared_item) {
            if let Some(d) = self.folder_drag.active.take() && d.started
                && let Some(room) = d.room.clone() {
                let accepted = !cancel && (d.insertion.is_some() || d.parent.is_some());
                let (index, depth) = if accepted { (d.index, d.depth) } else { (d.original_index, d.original_depth) };
                self.folder_drag.settle_drag(&d, index, depth, accepted);
                if self.expanded.contains(&d.id) { self.folder_drag.reopen = Some(d.id.clone()); }
                if accepted {
                    if let Some(parent) = &d.parent { self.folder_drag.kick(parent, 4.5); }
                    // The shared sidebar temporarily swaps its state during pointer dispatch.
                    let workspace = cx.weak_entity();
                    cx.defer(move |cx| { let _ = workspace.update(cx, |w, cx| {
                        let _ = (&w, &cx, &d.insertion);
                        match room {
                            #[cfg(all(target_os = "macos", feature = "cloudkit-sync"))]
                            SharedDragRoom::Native(room) => {
                                if let Some(position) = d.insertion { w.reorder_shared_drop(room, d.id, position, cx); }
                                else if let Some(target) = d.parent { w.move_shared_drop(room, d.id, target, cx); }
                            }
                            #[cfg(all(target_family = "wasm", feature = "web-sync"))]
                            SharedDragRoom::Web { source, root } => w.commit_web_sidebar_drop(&source, &root, d.insertion, d.parent, cx),
                        }
                    }); });
                }
            }
            cx.notify();
            return;
        }
        let rows = self.drag_rows();
        // 自动排序 decides the order among siblings: a drop that only reorders them springs back.
        let sorted = self.drag_order().is_some_and(|order| order.field != crate::home::HomeSort::Manual);
        let held = self.folder_drag.active.as_ref().and_then(|d| self.entries.iter().find(|e| e.id == d.id)).map(|e| e.meta.parent.clone());
        let Some(d) = self.folder_drag.active.as_mut() else { return };
        if !d.started { self.folder_drag.active = None; cx.notify(); return; }
        let b = self.list_scroll.bounds();
        let cancel = cancel || d.at.x < b.left() || d.at.x > b.right() || d.at.y < b.top() || d.at.y > b.bottom();
        let cancel = cancel || (self.folder_drag.shared_rows.is_some() && (d.depth > 0 && d.parent.is_none()
            || rows.get(d.index).is_some_and(|row| row.entry.meta.share_root.is_some())));
        let top = (!crate::FEI_NOTES && !self.store.is_session() && self.folder_drag.shared_rows.is_none())
            .then(|| crate::shared_store::top_of_row(&d.id).map(str::to_owned)).flatten();
        let reorder = !cancel && sorted && top.is_none() && held.as_ref() == Some(&d.parent);
        let cancel = cancel || reorder;
        let before = rows.get(d.index).filter(|r| r.entry.meta.parent == d.parent).map(|r| r.entry.id.clone());
        let movement = PendingMove { id: d.id.clone(), parent: d.parent.clone(), before, history: 0 };
        let depth = if cancel { d.original_depth } else { d.depth };
        let index = if cancel { d.original_index } else { d.index };
        let drag = self.folder_drag.active.take().expect("active drag");
        self.folder_drag.settle_drag(&drag, index, depth, !cancel);
        if let Some(top) = top {
            if !cancel {
                let previous: Vec<String> = self.store.top_folders().into_iter().map(|folder| folder.0).collect();
                let mut next: Vec<String> = previous.iter().filter(|key| **key != top).cloned().collect();
                let insert = movement.before.as_deref().and_then(crate::shared_store::top_of_row)
                    .and_then(|before| next.iter().position(|key| key == before)).unwrap_or(next.len());
                next.insert(insert, top);
                if previous != next {
                    match self.store.arrange_tops(&next) {
                        Ok(()) => self.remember_places(crate::file_history::Places { pins: vec![], tops: Some((previous, next)) }, crate::settings::tr("拖拽移动", "Drag move")),
                        Err(error) => self.show_toast_kind(crate::ui::ToastKind::Error, &error.to_string(), cx),
                    }
                }
            }
            if self.expanded.contains(&movement.id) { self.folder_drag.reopen = Some(movement.id); }
            cx.notify();
            return;
        }
        if !cancel && let Some(parent) = &movement.parent { self.folder_drag.kick(parent, 4.5); }
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        if self.folder_drag.shared_rows.is_some() {
            if !cancel { self.reorder_shared_sidebar(&movement.id, movement.parent.as_deref(), movement.before.as_deref(), cx); }
            cx.notify(); return;
        }
        if cancel {
            if self.expanded.contains(&movement.id) { self.folder_drag.reopen = Some(movement.id); }
        } else {
            self.personal_action(window, cx, move |w, _, cx| {
                #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
                if w.confirm_shared_move(std::slice::from_ref(&movement.id), movement.parent.as_deref(), cx) { return; }
                // A folder carried open comes back open: its rows open out under it.
                if w.expanded.contains(&movement.id) { w.folder_drag.reopen = Some(movement.id.clone()); }
                if let Some(parent) = &movement.parent { w.expanded.insert(parent.clone()); }
                w.queue_tree_move(&movement.id, movement.parent, movement.before, cx);
            });
        }
        if reorder { self.show_toast_with(crate::design::Toast::new(crate::ui::ToastKind::Info, crate::settings::tr("当前按自动顺序排列", "Pages are sorted automatically"))
            .description(crate::settings::tr("在文件夹页的「显示」里选「手动排序」后可以拖动", "Choose Manual order in a folder's View menu to drag them")), cx); }
        cx.notify();
    }

    /// Put `id` last in `folder` (a drop on a folder card), saved like a sidebar drop.
    pub(crate) fn move_into_folder(&mut self, id: &str, folder: &str, cx: &mut Context<Self>) {
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        self.move_docs(&[id.into()], Some(folder.into()), cx);
        #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
        self.queue_tree_move(id,Some(folder.to_string()),None,cx);
    }

    pub(crate) fn queue_tree_move(&mut self, id: &str, parent: Option<String>, before: Option<String>, cx: &mut Context<Self>) {
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        if self.confirm_shared_move(&[id.into()], parent.as_deref(), cx) { return; }
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        {
            use crate::tree::DropPosition;
            if self.confirm_web_owner_move(&[id.into()], parent.as_deref(), cx) { return; }
            let tail = parent.is_none().then(|| crate::tree::Tree::new(&self.entries)
                .children(None).iter().rev().find(|entry| entry.id != id && !crate::web_shared_route(&entry.id))
                .map(|entry| entry.id.clone())).flatten();
            let result = if let Some(anchor) = before.as_deref() {
                crate::browser_sync::reorder_personal(id, anchor, DropPosition::Before)
            } else if let Some(folder) = parent.as_deref() {
                crate::browser_sync::reorder_personal(id, folder, DropPosition::Into)
            } else if let Some(anchor) = tail.as_deref() {
                crate::browser_sync::reorder_personal(id, anchor, DropPosition::After)
            } else {
                crate::browser_sync::move_entries(&[id.into()], None)
            };
            match result {
                Ok(changes) => {
                    self.entries.set(self.store.list());
                    self.sort();
                    self.sync_sub_pages(cx);
                    self.remember_file_changes(changes, crate::settings::tr("拖拽移动", "Drag move"));
                    cx.notify();
                }
                Err(e) => self.show_toast_kind(crate::ui::ToastKind::Error, &e.to_string(), cx),
            }
            return;
        }
        #[cfg(not(all(target_family = "wasm", feature = "web-sync")))]
        {
        let mut movement = PendingMove { id:id.to_string(),parent,before,history:0 };
        let file_before = self.entries.to_vec();
        self.apply_sidebar_tree_move(&movement);
        movement.history = self.remember_tree_move(file_before, crate::settings::tr("拖拽移动", "Drag move"));
        self.folder_drag.pending.push_back(movement);
        self.save_next_tree_move(cx);
        self.sync_sub_pages(cx);
        cx.notify();
        }
    }


    pub(crate) fn reapply_pending_tree_moves(&mut self) {
        for movement in self.folder_drag.pending.clone() { self.apply_sidebar_tree_move(&movement); }
    }

    fn apply_sidebar_tree_move(&mut self, movement: &PendingMove) {
        let tree = crate::tree::Tree::new(&self.entries);
        let mut siblings: Vec<String> = tree.children(movement.parent.as_deref()).iter()
            .filter(|e| e.id != movement.id).map(|e| e.id.clone()).collect();
        let pos = movement.before.as_ref().and_then(|id| siblings.iter().position(|key| key == id)).unwrap_or(siblings.len());
        siblings.insert(pos, movement.id.clone());
        for e in self.entries.edit() {
            if e.id == movement.id { e.meta.parent = movement.parent.clone(); }
            if let Some(i) = siblings.iter().position(|id| *id == e.id) {
                if movement.parent.is_none() { e.meta.top_order = Some(i as u64 + 1); }
                else { e.meta.order = i as u64 + 1; e.meta.top_order = None; }
            }
        }
    }

    pub(crate) fn folder_writes_pending(&self) -> bool { self.folder_drag.saving || !self.folder_drag.pending.is_empty() }

    fn save_next_tree_move(&mut self, cx: &mut Context<Self>) {
        if self.folder_drag.saving { return; }
        let Some(movement) = self.folder_drag.pending.front().cloned() else { return self.run_after_tree_writes(cx) };
        self.folder_drag.saving = true;
        let history = movement.history;
        let Some((key, mut writer)) = self.store.tree_writer(Some(&movement.id)) else { self.folder_drag.saving = false; self.folder_drag.pending.pop_front(); return; };
        // Moves stay inside a top-level folder (W7); a top-level folder's row is its top level.
        let allowed = self.store.same_top(&movement.id, movement.parent.as_deref());
        let (parent, before) = (self.store.real_parent(movement.parent.as_deref()).map(str::to_string), self.store.real_parent(movement.before.as_deref()).map(str::to_string));
        let task = cx.background_executor().spawn(async move {
            let journal = writer.track_file_changes();
            let result = allowed.and_then(|_| writer.move_in_tree(&movement.id, parent.as_deref(), before.as_deref()));
            let restored = writer.list();
            (result, restored, journal.take())
        });
        cx.spawn(async move |this, cx| {
            let (result, restored, changes) = task.await;
            let _ = this.update(cx, |w, cx| {
                let restored = w.store.merge_entries(&key, restored);
                w.store.adopt_listing(&restored);
                w.folder_drag.pending.pop_front();
                w.folder_drag.saving = false;
                if let Err(ref e) = result {
                    #[cfg(target_os = "ios")]
                    if let Some(session) = &mut w.mobile_reorder { session.error = Some(crate::settings::diagnostic(&e.to_string())); }
                    w.forget_file_change(history);
                    // Restore only hierarchy, preserving edits made while the write was pending.
                    {
                        for entry in w.entries.edit() {
                            if let Some(saved) = restored.iter().find(|e| e.id == entry.id) {
                                entry.meta.parent = saved.meta.parent.clone();
                                entry.meta.order = saved.meta.order;
                                entry.meta.top_order = saved.meta.top_order;
                            }
                        }
                    }
                    w.reapply_pending_tree_moves();
                    w.sync_sub_pages(cx);
                    w.show_toast_kind(crate::ui::ToastKind::Error, &e.to_string(), cx);
                }
                if result.is_ok() { w.confirm_tree_history(history, changes); }
                w.save_next_tree_move(cx);
                cx.notify();
            });
        }).detach();
    }

    /// Move within a folder page without bypassing the sidebar's ordered write queue.
    pub(crate) fn reorder_page_item(&mut self, id: &str, before: Option<String>, cx: &mut Context<Self>) {
        let parent = self.entries.iter().find(|entry| entry.id == id).and_then(|entry| entry.meta.parent.clone());
        self.queue_tree_move(id, parent, before, cx);
    }

    /// The row the selection pill sits on: the open doc, or the open folder.
    fn sidebar_pick(&self) -> Option<String> {
        use crate::sidebar::SidebarSection;
        if !crate::FEI_NOTES && !self.store.is_session() && self.folder_drag.shared_rows.is_none() {
            return self.sidebar_here.clone();
        }
        let section = if self.folder_drag.shared_rows.is_some() { SidebarSection::Shared } else { SidebarSection::Personal };
        self.sidebar_selection_row.as_ref().filter(|entry| entry.section == section).map(|entry| entry.id.clone())
    }


    pub(crate) fn render_folder_rows(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let now = Instant::now();
        let dt = self.folder_drag.last_frame.replace(now).map_or(1. / 120., |last| now.duration_since(last).as_secs_f32().min(0.032));
        self.project_folder_drop(cx);
        let row_height = crate::sidebar::row_height();
        let pitch = row_height + crate::sidebar::ROW_GAP;
        let rows = self.drag_rows();
        let g = self.tree_group_gaps(&rows);
        let width = self.sidebar_w(window) - 2. * crate::sidebar::SB_X;
        let active = self.folder_drag.active.as_ref().filter(|d| d.started);
        // A row being moved, or something dragged in from outside, opens a slot.
        let shared = self.folder_drag.shared_rows.is_some();
        let slot = active.and_then(Drag::slot).or_else(|| (!shared).then(|| self.sidebar_drop.as_ref().and_then(|t| t.slot)).flatten());
        let dragged = active.map(|d| d.id.clone());
        let dwell = active.and_then(|d| d.hover.as_ref()).filter(|hover| !self.expanded.contains(&hover.id))
            .map(|hover| (hover.id.clone(), (hover.started.elapsed().as_secs_f32() / DWELL).min(1.)));
        let receiving = rows.iter().position(|r| {
            if !shared { return self.folder_drop_target(&r.entry.id); }
            active.is_some_and(|d| d.moves_shared_item()) && self.folder_drop_target(&r.entry.id)
        });
        let receiving_end = receiving.map(|start| rows.iter().enumerate().skip(start + 1)
            .find(|(_, r)| r.depth <= rows[start].depth).map_or(rows.len(), |(i, _)| i));
        let pick = self.sidebar_pick();
        let selection = self.sidebar_selection(pick.as_ref().is_some_and(|id| self.drag_entries().iter().any(|e| &e.id == id && e.meta.folder.is_some())));
        let mut moving = false;

        let section = if shared { crate::sidebar::SidebarSection::Shared } else { crate::sidebar::SidebarSection::Personal };
        let renaming = self.rename.as_ref().and_then(|rename| self.sidebar_rename(&rename.id, section))
            .filter(|rename| rows.iter().any(|row| row.entry.id == rename.id)).map(|r| r.id.clone());
        let high = crate::settings::motion_high();
        // The visible band in this list's coordinates, from last frame's layout. Both edges are
        // measured against the list itself (sections above it scroll too), and padded so a
        // scroll since that frame doesn't uncover rows that were skipped.
        let visible = self.folder_drag.bounds.get().map(|mut bounds| {
            bounds.origin.y += self.list_scroll.offset().y - self.folder_drag.measured_offset.get();
            bounds
        });
        let sb = self.list_scroll.bounds();
        let pad = f32::from(sb.size.height).max(200.);
        // No frame laid out yet (a new window, or one opened on a folder of 15,000 pages): the list
        // starts at or below the window's top, so nothing past the window's height, plus what is
        // scrolled away, can show. Building every row instead left GPUI's element arena hundreds of MB large.
        let unmeasured = f32::from(window.viewport_size().height - self.list_scroll.offset().y) + pad;
        let vis_bottom = visible.map_or(unmeasured, |b| f32::from(sb.bottom() - b.top()) + pad);
        let vis_top = visible.map_or(f32::MIN, |b| f32::from(sb.top() - b.top()) - pad);
        // ---- Step every spring; nothing below this block mutates.
        let fd = &mut self.folder_drag;
        let positions: FxHashMap<_, _> = rows.iter().enumerate().map(|(i, row)| (row.entry.id.as_str(), i)).collect();
        let position = |id: &str| positions.get(id).copied();
        let targets: Vec<[f32; 3]> = rows.iter().enumerate().map(|(i, r)| {
            let y = (i + usize::from(slot.is_some_and(|(index, _)| i >= index))) as f32 * pitch + g[i + 1];
            let x = if crate::FEI_NOTES || self.store.is_session() { r.depth as f32 * INDENT } else { vx(r.depth) };
            let inset = if receiving.zip(receiving_end).is_some_and(|(start, end)| i >= start && i < end) { 8. } else { 0. };
            [x, y, width - x - inset]
        }).collect();
        // The rows under row `i` that open and close with it.
        let under = |rows: &[Row], i: usize| -> Vec<Row> {
            rows[i + 1..].iter().take_while(|r| r.depth > rows[i].depth).cloned().collect()
        };
        let primed = std::mem::replace(&mut fd.primed, true);
        let open_now = self.expanded.clone();
        let mut started = false;
        // Rows that appear at once, without fading in (folding is instant).
        let mut instant: HashSet<String> = HashSet::new();
        if primed {
            for f in open_now.difference(&fd.was_open) {
                let Some(i) = position(f.as_str()) else { continue };
                if under(&rows, i).is_empty() { continue; }
                if !animate_folding() {
                    instant.extend(under(&rows, i).into_iter().map(|r| r.entry.id.clone()));
                    started = true;
                    continue;
                }
                // Reopened while closing: carry on from the current height.
                let h = fd.drawers.iter().position(|d| d.folder.as_ref() == Some(f)).map_or(0., |k| fd.drawers.remove(k).h);
                fd.drawers.push(Drawer::new(Some(f.clone()), vec![], true, None, h));
                started = true;
            }
            for f in fd.was_open.difference(&open_now) {
                if position(f.as_str()).is_none() { continue; }
                let Some(i) = fd.shown.iter().position(|r| &r.entry.id == f) else { continue };
                let gone = under(&fd.shown, i);
                if gone.is_empty() { continue; }
                let full = gone.len() as f32 * pitch;
                let h = fd.drawers.iter().position(|d| d.folder.as_ref() == Some(f)).map_or(full, |k| fd.drawers.remove(k).h);
                // A drawer inside one that is closing goes with it.
                let inside: HashSet<&str> = gone.iter().map(|r| r.entry.id.as_str()).collect();
                fd.drawers.retain(|d| d.folder.as_deref().is_none_or(|x| !inside.contains(x)));
                for r in &gone { fd.springs.remove(&r.entry.id); fd.fx.remove(&r.entry.id); }
                started = true;
                if !animate_folding() { continue; }
                fd.drawers.push(Drawer::new(Some(f.clone()), gone, false, None, h));
            }
        }
        fd.was_open = open_now;
        // Lifting an open folder closes its rows into the place it left ...
        if let Some(id) = &dragged && let Some(i) = fd.shown.iter().position(|r| &r.entry.id == id) && position(id.as_str()).is_none() {
            let gone = under(&fd.shown, i);
            if !gone.is_empty() && !gone.iter().any(|r| position(r.entry.id.as_str()).is_some()) {
                for r in &gone { fd.springs.remove(&r.entry.id); fd.fx.remove(&r.entry.id); }
                // Still opening when it was picked up: close from where it got to.
                let full = fd.drawers.iter().position(|d| d.folder.as_ref() == Some(id)).map_or(gone.len() as f32 * pitch, |k| fd.drawers.remove(k).h);
                fd.drawers.push(Drawer::new(Some(id.clone()), gone, false, Some(i), full));
                started = true;
            }
        }
        // ... and dropping it opens them back out under it.
        if let Some(id) = fd.reopen.take() && let Some(i) = position(id.as_str()) && !under(&rows, i).is_empty() {
            // One drawer per folder: the one it closed into (if still running) gives way.
            fd.drawers.retain(|d| d.folder.as_ref() != Some(&id));
            fd.drawers.push(Drawer::new(Some(id), vec![], true, None, 0.));
            started = true;
        }
        // Rows that vanished without their folder closing fade out where they were.
        let same_rows = fd.shown.len() == rows.len() && fd.shown.iter().zip(&rows).all(|(a, b)| a.depth == b.depth && Rc::ptr_eq(&a.entry, &b.entry));
        if !same_rows {
            for r in fd.shown.iter() {
                if position(r.entry.id.as_str()).is_some() || dragged.as_ref() == Some(&r.entry.id) { continue; }
                let Some(pos) = fd.springs.remove(&r.entry.id) else { continue };
                let a = fd.fx.remove(&r.entry.id).map_or(1., |f| f.show.unit());
                fd.leaving.insert(r.entry.id.clone(), Leaving { row: r.clone(), pos, alpha: VANISH.from(a, 0.) });
            }
        }
        // Opening drawers hold the rows under their folder, refreshed as those change.
        for d in &mut fd.drawers {
            if !d.opening { continue; }
            d.rows = match &d.folder { None => rows.to_vec(), Some(f) => position(f.as_str()).map_or(vec![], |i| under(&rows, i)) };
        }
        let in_drawer: HashSet<String> = fd.drawers.iter().filter(|d| d.opening).flat_map(|d| d.rows.iter().map(|r| r.entry.id.clone())).collect();
        let ordinary = dragged.is_none() && slot.is_none() && receiving.is_none() && fd.drawers.is_empty();
        let at_rest = ordinary && same_rows && fd.settled.as_ref().is_some_and(|(w, h)| *w == width && *h == fd.hovered);
        let mut drawn = if at_rest { targets.clone() } else { Vec::with_capacity(rows.len()) };
        if !at_rest {
            let hovered = fd.hovered.as_deref().filter(|id| dragged.is_none() && position(id).is_some());
            for (i, r) in rows.iter().enumerate() {
                let target = targets[i];
                let id = &r.entry.id;
                if !fd.springs.contains_key(id) {
                    let mut s = Spring::new(target);
                    let mut fx = RowFx::new();
                    if let Some(l) = fd.leaving.remove(id) {
                        // Came back before it finished leaving: carry on from where it is.
                        s = l.pos; fx.show = SHOW.from(l.alpha.unit(), 1.);
                    } else if primed && !in_drawer.contains(id) && !instant.contains(id) {
                        // A row that simply appears (a new page) settles in from just above.
                        s.p[1] = target[1] - 6.;
                        fx.show = SHOW.from(0., 1.);
                    }
                    fd.springs.insert(id.clone(), s);
                    fd.fx.insert(id.clone(), fx);
                }
                let fx = fd.fx.get_mut(id).expect("created with the row spring");
                // Hover: one row at a time. Sweeping the pointer down the list must not
                // leave a trail, so a row the pointer moved on from clears at once (丰富:
                // in a few frames); only leaving the list lets the last wash linger.
                let hot = hovered == Some(id.as_str());
                let elsewhere = hovered.is_some() && !hot;
                fx.hover.to = if hot { 1. } else { 0. };
                (fx.hover.k, fx.hover.c) = if hot { HOVER_IN } else if elsewhere { HOVER_SWITCH } else { HOVER_OUT };
                if !high && fx.hover.p != fx.hover.to { fx.hover.p = fx.hover.to; fx.hover.v = 0.; }
                let spring = fd.springs.get_mut(id).expect("inserted above");
                spring.target = target;
                // A drawer starting moves the rows below it itself: their places
                // jump to the new layout and the drawer's edge carries them there.
                if started && fx.lift.p < 0.005 { spring.p[1] = target[1]; spring.v[1] = 0.; }
                moving |= spring.step(dt);
                drawn.push(spring.p);
                moving |= fx.step(dt);
            }
            fd.settled = (ordinary && !moving).then(|| (width, fd.hovered.clone()));
        }
        match (&renaming, &mut fd.rename_fx) {
            (Some(id), Some((r, _))) if r == id => {}
            (Some(id), _) => fd.rename_fx = Some((id.clone(), Fade::new(0., 900., 60.).from(0., 1.))),
            (None, _) => fd.rename_fx = None,
        }
        if let Some((_, f)) = &mut fd.rename_fx { moving |= f.step(dt); }
        // Rows on their way out fade where they stood, then go.
        fd.leaving.retain(|_, l| {
            moving |= l.pos.step(dt);
            let fading = l.alpha.step(dt);
            moving |= fading;
            fading && l.alpha.p > 0.01
        });
        // An opening drawer whose folder left the list (lifted, deleted) has nothing to hold.
        fd.drawers.retain(|d| !(d.opening && d.folder.as_ref().is_some_and(|f| position(f.as_str()).is_none())));
        // Where every row is drawn this frame: its spring, moved by the drawers
        // above it, and clipped by the drawers it sits in. A drawer hangs from its
        // folder's place in the layout, not from where the row is drawn: a folder
        // just dropped is still sinking into that place.
        let base_y = |i: usize| targets[i][1];
        let mut shift = vec![0f32; rows.len()];
        let mut clip: Vec<Option<(f32, f32)>> = vec![None; rows.len()];
        let mut reveal = vec![1f32; rows.len()];
        let mut closing: Vec<(Row, [f32; 3], (f32, f32), f32)> = vec![];
        // Outer drawers first, so an inner one's edge rides on the outer's.
        let mut order: Vec<usize> = (0..fd.drawers.len()).collect();
        order.sort_by_key(|&k| if fd.drawers[k].anchor.is_some() { 0 } else { fd.drawers[k].folder.as_ref().and_then(|f| position(f.as_str())).map_or(0, |i| rows[i].depth + 1) });
        for k in order {
            let d = &mut fd.drawers[k];
            let full = d.rows.len() as f32 * pitch;
            if let Some(at) = d.anchor {
                // Closing at the slot a lifted folder left (one row tall, so the edge starts below it).
                let top = (at as f32 + 1.) * pitch + shift.get(at).copied().unwrap_or(0.);
                d.step(dt, vis_bottom - top, full);
                moving = true;
                let edge = (top, top + d.h.max(0.));
                for (n, r) in d.rows.iter().enumerate() {
                    let x = r.depth as f32 * INDENT;
                    let local = ((d.h - n as f32 * pitch) / (pitch * 0.7)).clamp(0., 1.);
                    closing.push((r.clone(), [x, top + n as f32 * pitch, width - x], edge, local * local * (3. - 2. * local)));
                }
                for s in shift.iter_mut().skip(at) { *s += d.h; }
                continue;
            }
            let fi = match &d.folder { None => None, Some(f) => match position(f.as_str()) { Some(i) => Some(i), None => { d.done = true; continue } } };
            let top = fi.map_or(0., |i| base_y(i) + shift[i] + pitch);
            d.step(dt, vis_bottom - top, full);
            moving = true;
            let edge = (top, top + d.h.max(0.));
            if d.opening {
                let first = fi.map_or(0, |i| i + 1);
                let end = first + d.rows.len();
                for i in first..end.min(rows.len()) {
                    let (lo, hi) = clip[i].unwrap_or((f32::MIN, f32::MAX));
                    clip[i] = Some((lo.max(edge.0), hi.min(edge.1)));
                    // Each row is fully in by the time the edge is most of the way past it.
                    let local = ((d.h - (i - first) as f32 * pitch) / (pitch * 0.7)).clamp(0., 1.);
                    reveal[i] = reveal[i].min(local * local * (3. - 2. * local));
                }
                for s in shift.iter_mut().skip(end) { *s += d.h - full; }
            } else {
                let fi = fi.unwrap_or(0);
                for (n, r) in d.rows.iter().enumerate() {
                    let x = r.depth as f32 * INDENT;
                    let local = ((d.h - n as f32 * pitch) / (pitch * 0.7)).clamp(0., 1.);
                    closing.push((r.clone(), [x, top + n as f32 * pitch, width - x], edge, local * local * (3. - 2. * local)));
                }
                for s in shift.iter_mut().skip(fi + 1) { *s += d.h; }
            }
        }
        let extra: f32 = fd.drawers.iter().map(|d| if d.opening { d.h - d.rows.len() as f32 * pitch } else { d.h }).sum();
        fd.drawers.retain(|d| !d.done);
        let drawn: Vec<[f32; 3]> = (0..rows.len()).map(|i| { let p = fd.springs[&rows[i].entry.id].p; [p[0], p[1] + shift[i], p[2]] }).collect();
        let on_screen = |y: f32| y + row_height >= vis_top && y <= vis_bottom;
        // The receiving folder's wash springs to its subtree's bounds and fades in and out.
        let zone = receiving.zip(receiving_end).map(|(start, end)| {
            let top = drawn[start][1];
            let mut bottom = (start..end).map(|i| drawn[i][1] + row_height).fold(top, f32::max);
            if let Some((index, _)) = slot && index > start && index <= end { bottom = bottom.max(index as f32 * pitch + row_height); }
            let x = rows[start].depth as f32 * INDENT;
            [x - 3., top - 3., width - x + 3., bottom - top + 6.]
        });
        match (zone, &mut fd.zone) {
            (Some(r), Some((s, a))) => { if a.p < 0.02 { *s = Spring::new(r); } s.target = r; a.to = 1.; }
            (Some(r), None) => fd.zone = Some((Spring::new(r), QUICK.from(0., 1.))),
            (None, Some((_, a))) => a.to = 0.,
            (None, None) => {}
        }
        if let Some((s, a)) = &mut fd.zone {
            let m = s.step(dt) | a.step(dt);
            moving |= m;
            if !m && a.to == 0. { fd.zone = None; }
        }
        // The slot the row will land in.
        let slot_target = slot.map(|(index, depth)| [depth as f32 * INDENT, index as f32 * pitch, width - depth as f32 * INDENT - if receiving.is_some() { 8. } else { 0. }]);
        match (slot_target, &mut fd.slot) {
            (Some(t), Some((s, a))) => { if a.p < 0.02 { *s = Spring::new(t); } s.target = t; a.to = 1.; }
            (Some(t), None) => fd.slot = Some((Spring::new(t), QUICK.from(0., 1.))),
            (None, Some((_, a))) => a.to = 0.,
            (None, None) => {}
        }
        if let Some((s, a)) = &mut fd.slot {
            let m = s.step(dt) | a.step(dt);
            moving |= m;
            if !m && a.to == 0. { fd.slot = None; }
        }
        // The selection sits on its row's drawn place; hidden or lifted rows have none.
        let picked = pick.filter(|id| dragged.as_ref() != Some(id)).and_then(|id| position(id.as_str()).map(|i| (id, drawn[i])));
        match (picked, &mut fd.pill) {
            (Some((id, p)), Some(pill)) => {
                if pill.fill != selection || crate::FEI_NOTES && pill.id != id {
                    // A focused folder and a document can use different fills.
                    // Commit the new color at its destination, before drawing the row.
                    pill.travel = false;
                } else if pill.id != id && high {
                    pill.travel = true;
                }
                pill.fill = selection;
                pill.id = id; pill.pos.target = p;
                if !pill.travel { pill.pos.p = p; pill.pos.v = [0.; 3]; }
            }
            (Some((id, p)), None) => fd.pill = Some(Pill { id, pos: Spring::new(p), travel: false, fill: selection }),
            (None, _) => fd.pill = None,
        }
        if let Some(pill) = &mut fd.pill && pill.travel { pill.travel = pill.pos.step(dt); moving |= pill.travel; }
        if let Some(d) = fd.active.as_mut().filter(|d| d.started) {
            moving |= d.lift.step(dt);
            // The lifted row follows the pointer exactly; only layout and landing spring.
            d.ghost.p = [f32::from(d.at.x - d.offset.x), f32::from(d.at.y - d.offset.y), slot_target.map_or(d.ghost.p[2], |t| t[2])];
            moving |= d.hover.is_some() && dwell.is_some();
        }

        // ---- Build the elements, back to front.
        let fd = &self.folder_drag;
        let row_h = px(row_height);
        let radius = px(crate::sidebar::ROW_R);
        // Clip `el` (drawn at x, y, w) to a drawer's band, or draw it as is.
        let clipped = |el: Stateful<Div>, x: f32, y: f32, w: f32, band: Option<(f32, f32)>| -> AnyElement {
            match band {
                None => el.absolute().left(px(x)).top(px(y)).w(px(w)).into_any_element(),
                Some((lo, hi)) => div().absolute().left(px(x)).top(px(lo)).w(px(w)).h(px((hi - lo).max(0.))).overflow_hidden()
                    .child(el.absolute().left_0().top(px(y - lo)).w(px(w))).into_any_element(),
            }
        };
        let mut container = div().id(if shared { "shared-sidebar-rows" } else { "personal-sidebar-rows" }).relative().w_full().h(px(((rows.len() + usize::from(slot.is_some())) as f32 * pitch + extra + g[rows.len()]).max(0.)))
            .child({
                let bounds = fd.bounds.clone();
                let offset = fd.measured_offset.clone();
                let list = self.list_scroll.clone();
                canvas(move |b, _, _| { bounds.set(Some(b)); offset.set(list.offset().y); }, |_, _, _, _| {}).absolute().inset_0()
            });
        for l in fd.leaving.values() {
            let [x, y, w] = l.pos.p;
            container = container.child(div().absolute().left(px(x)).top(px(y)).w(px(w)).opacity(l.alpha.unit())
                .text_color(crate::sidebar::text_color()).child(scoped_row_face(&l.row.entry, false, shared, cx)));
        }
        for (r, [x, y, w], band, a) in &closing {
            if band.1 - band.0 < 0.5 { continue; }
            if !on_screen(*y) { continue; }
            let el = div().id(SharedString::from(format!("fclose-{}", r.entry.id))).h(row_h).opacity(*a).text_color(crate::sidebar::text_color())
                .child(scoped_row_face(&r.entry, self.expanded.contains(&r.entry.id), shared, cx));

            container = container.child(clipped(el, *x, *y - 4. * (1. - a), *w, Some(*band)));
        }
        if let Some((s, a)) = &fd.zone {
            let [x, y, w, h] = s.p;
            let a = a.unit();
            container = container.child(div().absolute().left(px(x)).top(px(y)).w(px(w)).h(px(h)).rounded(px(crate::sidebar::ROW_R + 3.))
                .bg(Theme::sidebar_drop().opacity(a)));
        }
        if let Some((id, t)) = &dwell && let Some(i) = position(id.as_str()) {
            // Pressure building on a closed folder: a wash sweeps across it until it opens.
            let e = 1. - (1. - t) * (1. - t);
            let [x, y, w] = drawn[i];
            container = container.child(div().absolute().left(px(x)).top(px(y)).w(px(w * e)).h(row_h).rounded(radius).bg(Theme::sidebar_drop_slot()));
        }
        if let Some(pill) = &fd.pill {
            let [x, y, w] = pill.pos.p;
            if on_screen(y) {
            let i = position(pill.id.as_str());
            let show = fd.fx.get(&pill.id).map_or(1., |f| f.show.unit()) * i.map_or(1., |i| reveal[i]);
            let el = div().id("sidebar-pill").h(row_h).rounded(radius).bg(selection.opacity(show));
            container = container.child(clipped(el, x, y, w, i.and_then(|i| clip[i]).filter(|_| !pill.travel)));
            }
        }
        if let Some((s, a)) = &fd.slot {
            let [x, y, w] = s.p;
            container = container.child(div().absolute().left(px(x)).top(px(y)).w(px(w)).h(row_h).rounded(radius).bg(Theme::sidebar_drop_slot().opacity(a.unit())));
        }
        let batch = self.batch.clone();
        // Landing cards last, so a dropped folder sinks over the rows opening under it.
        let mut order: Vec<usize> = (0..rows.len()).filter(|&i| on_screen(drawn[i][1])).collect();
        order.sort_by_key(|&i| fd.fx[&rows[i].entry.id].lift.p > 0.005);
        for i in order {
            let r = &rows[i];
            let id = r.entry.id.clone();
            let [x, y, w] = drawn[i];
            let fx = fd.fx[&id];
            let quiet = fd.pill.as_ref().is_some_and(|p| p.id == id) || batch.as_ref().is_some_and(|b| b.contains(&id)) || self.folder_drop_target(&id);
            let hover = if quiet { 0. } else { fx.hover.unit() };
            let lift = fx.lift.unit();
            // A landing card is never clipped: it is still above the list.
            let band = clip[i].filter(|_| lift < 0.005);
            if band.is_some_and(|(lo, hi)| hi - lo < 0.5 || y >= hi || y + pitch <= lo) { continue; }
            if !on_screen(y) { continue; }
            let a = reveal[i];
            let hid = id.clone();
            let el = div().id(SharedString::from(format!("frow-{id}"))).h(row_h)
                .opacity(fx.show.unit() * a)
                .on_hover(cx.listener(move |w, on: &bool, _, cx| {
                    w.with_sidebar(shared, |w| {
                        if *on { w.folder_drag.hovered = Some(hid.clone()); }
                        else if w.folder_drag.hovered.as_ref() == Some(&hid) { w.folder_drag.hovered = None; }
                    });
                    cx.notify();
                }))
                .when(lift > 0.005, |d| d.child(div().absolute().inset_0().rounded(radius)
                    .bg(theme::raised(Theme::bg_body()).opacity(lift)).shadow(faded(crate::design::shadow::toast(), lift))))
                .when(fx.glow.unit() > 0.005, |d| d.child(div().absolute().inset_0().rounded(radius).bg(Theme::sidebar_landed().opacity(fx.glow.unit()))))
                .when(hover > 0.005, |d| d.child(div().absolute().inset_0().rounded(radius).bg(crate::sidebar::hover().opacity(hover))))
                .child({
                    #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
                    if shared { self.shared_sidebar_row(&r.entry, cx).into_any_element() } else { self.doc_row(&r.entry, "doc", 0, cx).into_any_element() }
                    #[cfg(not(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync")))]
                    self.doc_row(&r.entry, if shared { "web-shared" } else { "doc" }, 0, cx).into_any_element()
                });
            // Revealed rows settle the last few pixels as they fade in.
            container = container.child(clipped(el, x, y - 4. * (1. - a), w, band));
        }
        if let Some(d) = self.folder_drag.active.as_ref().filter(|d| d.started) {
            let b = self.list_scroll.bounds();
            let delta = if d.at.y < b.top() + px(24.) { 1. } else if d.at.y > b.bottom() - px(24.) { -1. } else { 0. };
            if delta != 0. && d.at.x >= b.left() && d.at.x <= b.right() {
                let mut offset = self.list_scroll.offset(); offset.y += px(delta * dt * 420.); self.list_scroll.set_offset(offset); moving = true;
            }
        }
        self.folder_drag.shown = rows;
        if moving { window.request_animation_frame(); }
        container.into_any_element()
    }

    /// A click on a row. A folder's row folds or unfolds it in one click, as Obsidian's do, and
    /// opens its page if another is shown (#470: a folder left open over the page you came from
    /// used to take a click to open it and another to fold it); its chevron only folds and
    /// unfolds it, and ⌥ on the chevron does the same to every folder inside.
    pub(crate) fn sidebar_click(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let on_icon = std::mem::take(&mut self.folder_drag.icon_press) && self.folder_drag.has_children(id);
        let all = std::mem::take(&mut self.folder_drag.icon_alt);
        if std::mem::take(&mut self.folder_drag.tab_press) && !on_icon && !self.is_shared() && self.folder_drag.shared_rows.is_none() { let to = self.note_or(id); self.open_in_new_tab(&to, false, window, cx); return }
        // A document with children opens; its chevron folds it.
        if let Some(note) = self.entries.iter().find(|e| e.id == id).and_then(|e| e.note.clone()) {
            if on_icon {
                if !self.expanded.remove(id) { self.expanded.insert(id.to_string()); }
                cx.notify();
            } else { self.open(&note, window, cx); }
            return;
        }
        let section = if self.folder_drag.shared_rows.is_some() { crate::sidebar::SidebarSection::Shared } else { crate::sidebar::SidebarSection::Personal };
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        if section == crate::sidebar::SidebarSection::Shared {
            self.home.tab = crate::home::HomeTab::Shared;
        }
        if self.drag_entries().iter().any(|e| e.id == id && e.meta.folder.is_some()) {
            let shown = self.view == crate::app::View::Folder && self.sidebar_row_selected(section, id);
            if on_icon || shown {
                let opening = !self.expanded.contains(id);
                let folders: Vec<String> = if on_icon && all {
                    let entries = self.drag_entries();
                    crate::tree::Tree::new(entries).subtree(id).into_iter()
                        .filter(|k| entries.iter().any(|e| &e.id == k && e.meta.folder.is_some())).collect()
                } else { vec![id.to_string()] };
                for f in folders { if opening { self.expanded.insert(f); } else { self.expanded.remove(&f); } }
            } else if !self.open_sidebar_tree_item(section, id, window, cx) { return; }
            self.folder_drag.kick(id, 3.5);
            cx.notify();
        } else { self.open_sidebar_tree_item(section, id, window, cx); }
    }

    fn open_sidebar_tree_item(&mut self, section: crate::sidebar::SidebarSection, id: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        if section == crate::sidebar::SidebarSection::Shared {
            self.crumb_menu = None;
            return self.try_open(id, window, cx);
        }
        self.open_personal_sidebar_item(id, section, window, cx)
    }

    pub(crate) fn track_sidebar_press(&mut self, ev: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.folder_drag.pins.active.is_some() {
            self.move_pin_drag(ev.position, ev.pressed_button == Some(MouseButton::Left), window, cx);
            return;
        }
        if self.folder_drag.active.is_none() { return; }
        if ev.pressed_button == Some(MouseButton::Left) { self.move_folder_drag(ev.position, window, cx); }
        else { self.folder_drag.active = None; }
    }

    /// The row pressed and not yet dragged: the one a release now clicks.
    pub(crate) fn pressed_row(&self) -> Option<&str> { self.folder_drag.active.as_ref().filter(|d| !d.started).map(|d| d.id.as_str()) }

    pub(crate) fn finish_sidebar_click(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.folder_drag.pins.active.is_some() { self.end_pin_drag(false, cx); return; }
        if self.folder_drag.active.as_ref().is_some_and(|d| d.started) { self.end_folder_drag(false, window, cx); return; }
        if let Some(d) = self.folder_drag.active.take() { self.sidebar_focused = true; self.sidebar_click(&d.id, window, cx); }
    }

    #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
    pub(crate) fn finish_shared_sidebar_click(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.sharing.sidebar.active.as_ref().is_some_and(|d| d.started) {
            self.with_sidebar(true, |w| w.end_folder_drag(false, window, cx)); return;
        }
        // Navigation can replace the workspace and carry both sidebar states into it.
        let Some(d) = self.sharing.sidebar.active.take() else { return };
        self.sidebar_focused = true;
        use crate::sidebar::{SidebarEntry, SidebarSection};
        let id = d.id;
        let shown = self.sidebar_row_selected(SidebarSection::Shared, &id);
        let sidebar = &mut self.sharing.sidebar;
        let icon_press = std::mem::take(&mut sidebar.icon_press);
        let recursive = std::mem::take(&mut sidebar.icon_alt);
        let rows = sidebar.shared_rows.as_deref().unwrap_or_default();
        let Some(entry) = rows.iter().find(|entry| entry.id == id) else { return; };
        let room_id = entry.meta.share_root.clone().unwrap_or_else(|| id.clone());
        let collection = id.starts_with("collection-");
        if entry.meta.folder.is_some() {
            let shown = shown && (collection || self.view == crate::app::View::Folder);
            if (icon_press || shown) && sidebar.has_children(&id) {
                let opening = !self.sharing.expanded.contains(&id);
                let folders = if icon_press && recursive {
                    crate::tree::Tree::new(rows).subtree(&id).into_iter().filter(|key|
                        rows.iter().any(|row| row.id == *key && row.meta.folder.is_some())).collect()
                } else { vec![id.clone()] };
                for folder in folders {
                    if opening { self.sharing.expanded.insert(folder); } else { self.sharing.expanded.remove(&folder); }
                }
                sidebar.kick(&id, 3.5);
                cx.notify();
                return;
            }
            self.sharing.expanded.insert(id.clone());
        }
        if collection {
            self.personal_action(window, cx, move |w, _, cx| {
                w.show_view(crate::app::View::Shared, cx); w.sharing.collection = Some(id); cx.notify();
            });
        } else if let Some(room) = self.shared_list_room(&room_id, cx) {
            self.navigate_shared_sidebar(room, SidebarEntry::new(SidebarSection::Shared, &id), window, cx);
        }
        cx.notify();
    }

    pub(crate) fn render_folder_drag_overlay(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if let Some(pin) = self.render_pin_drag_overlay(cx) { return Some(pin); }
        if let Some(pin) = self.render_pin_drag_overlay(cx) { return Some(pin); }
        let d = self.folder_drag.active.as_ref().filter(|d| d.started)?;
        let shared = self.folder_drag.shared_rows.is_some();
        let mut layer = div().id(if shared { "shared-drag-overlay" } else { "folder-drag-overlay" }).absolute().inset_0().occlude()
            .on_mouse_move(cx.listener(move |w, ev: &MouseMoveEvent, window, cx| w.with_sidebar(shared, |w| {
                if ev.pressed_button != Some(MouseButton::Left) { w.end_folder_drag(true, window, cx); return; }
                w.move_folder_drag(ev.position, window, cx);
            })))
            .on_mouse_up(MouseButton::Left, cx.listener(move |w, ev: &MouseUpEvent, window, cx| w.with_sidebar(shared, |w| {
                if w.folder_drag.active.as_ref().is_some_and(Drag::moves_shared_item) { w.move_folder_drag(ev.position, window, cx); }
                w.end_folder_drag(false, window, cx);
            })));

        if let Some(e) = self.drag_entries().iter().find(|e| e.id == d.id) {
            // Lifted: a touch wider and higher than the row, with a shadow that grows in.
            let [x, y, width] = d.ghost.p;
            let l = d.lift.p.max(0.);
            let inside = d.excluded.len().saturating_sub(1);
            layer = layer.child(div().absolute().left(px(x - 3. * l)).top(px(y - l)).w(px(width + 6. * l)).h(px(crate::sidebar::row_height())).pr(px(6.)).rounded(px(crate::sidebar::ROW_R))
                .bg(theme::raised(Theme::bg_body())).shadow(faded(theme::shadow_panel(), l.min(1.))).flex().items_center().text_color(Theme::text())
                .child(scoped_row_face(e, self.expanded.contains(&e.id), shared, cx).flex_1().min_w_0().pl(px(6. + 3. * l)))
                .when(inside > 0, |g| g.child(div().flex_none().h(px(18.)).min_w(px(18.)).px(px(5.)).rounded(px(9.)).flex().items_center().justify_center()
                    .bg(Theme::sidebar_drop_slot()).text_size(px(11.)).text_color(crate::sidebar::text_color()).font_weight(FontWeight::MEDIUM)
                    .opacity(d.lift.unit()).child(inside.to_string()))));
        }
        Some(deferred(layer).with_priority(5).into_any_element())
    }
}

#[cfg(all(target_os = "macos", feature = "cloudkit-sync", feature = "devtools"))]
impl Workspace {
    pub(crate) fn qa_sidebar_pick(&self, shared: bool) -> Option<&str> {
        if (shared && self.sharing.folded) || (!shared && self.folded[1]) { return None; }
        let sidebar = if shared { &self.sharing.sidebar } else { &self.folder_drag };
        sidebar.pill.as_ref().map(|pill| pill.id.as_str())
    }

    pub(crate) fn qa_rendered_sidebar_rows(&self, shared: bool) -> Vec<(String, usize)> {
        let sidebar = if shared { &self.sharing.sidebar } else { &self.folder_drag };
        sidebar.shown.iter().map(|row| (row.entry.id.clone(), row.depth)).collect()
    }


    pub(crate) fn qa_sidebar_point(&self, shared: bool, id: &str, icon: bool) -> Option<Point<Pixels>> {
        let sidebar = if shared { &self.sharing.sidebar } else { &self.folder_drag };
        let row = sidebar.springs.get(id)?;
        let bounds = sidebar.bounds.get()?;
        Some(bounds.origin + point(px(row.p[0] + if icon { 16. } else { 85. }), px(row.p[1] + 15.)))
    }

    pub(crate) fn qa_shared_sidebar_gap(&self, id: &str, before: &str) -> bool {
        let sidebar = &self.sharing.sidebar;
        let Some(drag) = sidebar.active.as_ref().filter(|drag| drag.shared_slot && drag.id == id) else { return false; };
        let Some((gap, _)) = &sidebar.slot else { return false; };
        let Some(next) = sidebar.springs.get(before) else { return false; };
        !sidebar.shown.iter().any(|row| row.entry.id == id) && next.target[1] - gap.target[1] >= pitch() - 0.05
            && drag.insertion.as_ref().and_then(|slot| slot.before.as_deref()) == Some(before)
    }

    pub(crate) fn qa_sidebar_has_children(&self, id: &str) -> bool { self.sharing.sidebar.has_children(id) }

    pub(crate) fn qa_shared_reorder(&mut self, window: &mut Window, cx: &mut Context<Self>) -> anyhow::Result<()> {
        self.with_sidebar(true, |w| -> anyhow::Result<()> {
            let rows = w.qa_shared_root_order(cx);
            anyhow::ensure!(rows.len() >= 2, "Need two shared rows");
            let bounds = w.folder_drag.bounds.get().ok_or_else(|| anyhow::anyhow!("Shared bounds missing"))?;
            let start = bounds.origin + point(px(60.), px(15.));
            w.arm_folder_drag(&rows[0], start, cx);
            w.move_folder_drag(start + point(px(0.), px((rows.len() - 1) as f32 * pitch() + 8.)), window, cx);
            w.end_folder_drag(false, window, cx);
            let ids = w.qa_shared_root_order(cx);
            anyhow::ensure!(ids.last() == Some(&rows[0]) && ids.len() == rows.len(), "Shared drag did not save its order");
            let key = crate::sharing::preferences::KEY;
            let committed = crate::store::Store::sqlite_setting(key)?.ok_or_else(|| anyhow::anyhow!("Missing saved order"))?;
            // Cancellation must not write a new order or enter the personal tree writer.
            w.arm_folder_drag(&rows[1], start, cx);
            w.move_folder_drag(start + point(px(0.), px(pitch())), window, cx);
            w.end_folder_drag(true, window, cx);
            let saved = crate::store::Store::sqlite_setting(key)?;
            anyhow::ensure!(saved == Some(committed) && !w.tree_writes_pending(), "Shared reorder crossed into personal tree persistence");
            Ok(())
        })

    }
}

/// What a click on a folder's row does, from where it landed (`on_icon`: the chevron), whether the
/// folder's page is the one shown and whether it is unfolded: (open its page, unfold it — else fold).
/// Every click flips the fold; the row also opens the page when another is shown (opening a folder
/// elsewhere, by search, links or back, leaves the tree alone, #556).
#[cfg(test)]
fn folder_click(on_icon: bool, shown: bool, unfolded: bool) -> (bool, bool) { (!on_icon && !shown, !unfolded) }

#[cfg(test)]
mod tests {
    use super::{Entry, Row, Spring, folder_click, pitch, group_gaps, slot_depth, takes_drop, top_slot};

    /// #470: a folder unfolded while a page inside it is open folds at the first click on its row
    /// (and its page opens), as Obsidian's do; a folded one unfolds and opens; on the folder's own
    /// page, and from the chevron, a click only flips the fold.
    #[test]
    fn one_click_on_a_folder_row_flips_its_fold() {
        assert_eq!(folder_click(false, false, true), (true, false));
        assert_eq!(folder_click(false, false, false), (true, true));
        assert_eq!(folder_click(false, true, true), (false, false));
        assert_eq!(folder_click(false, true, false), (false, true));
        for shown in [false, true] {
            assert_eq!(folder_click(true, shown, true), (false, false));
            assert_eq!(folder_click(true, shown, false), (false, true));
        }
    }

    /// A row thousands of rows down settles as one at the top does, in the same frames: its last
    /// substeps used to be smaller than one float step at that y, and it asked for frames forever.
    #[test]
    fn a_deep_row_settles_like_a_shallow_one() {
        let frames = |y: f32| {
            let mut s = Spring::<1>::from_to([y - 6.], [y]);
            let mut path = vec![];
            while s.step(1. / 120.) { path.push(s.p[0] - y); assert!(path.len() < 400, "still moving at y {y}"); }
            path
        };
        let top = frames(0.);
        for y in [100., 5_000., 50_000., 100_000., 450_000.] {
            let deep = frames(y);
            assert!(deep.len().abs_diff(top.len()) <= 1, "y {y}: {} frames, at the top {}", deep.len(), top.len());
        }
        // The motion near the origin is the old absolute integration's.
        let (mut p, mut v, mut old) = (-6f32, 0f32, vec![]);
        loop {
            for _ in 0..4 { v += (420. * (0. - p) - 31. * v) / 120. / 4.; p += v / 120. / 4.; }
            if p.abs() < 0.05 && v.abs() < 0.1 { break }
            old.push(p);
        }
        assert_eq!(old.len(), top.len());
        for (a, b) in old.iter().zip(&top) { assert!((a - b).abs() < 1e-4, "{a} vs {b}"); }
    }

    fn row(kind: &str, depth: usize) -> Row {
        let meta = crate::store::Meta { folder: (kind != "doc").then(String::new), ..Default::default() };
        let note = (kind == "page").then(|| "note".to_string());
        Row { entry: Entry { id: kind.into(), meta, title: String::new(), icon: None, body: "".into(), reminders: vec![], links: vec![], note, top: String::new() }.into(), depth }
    }

    /// A top-level folder's heading lands before another's heading or after the last group, never inside one.
    #[test]
    fn a_top_level_folder_lands_between_the_others() {
        // the other two: A (two rows open under it) and B (one)
        let rows = [row("folder", 0), row("doc", 1), row("doc", 1), row("folder", 0), row("doc", 1)];
        let g = group_gaps(&rows);
        let mid = |i: usize| i as f32 * pitch() + g[i + 1] + crate::sidebar::ROW_H / 2.;
        assert_eq!(top_slot(&rows, &g, mid(0) - 20.), 0);
        assert_eq!(top_slot(&rows, &g, mid(1)), 0, "nearer A's heading than B's");
        assert_eq!(top_slot(&rows, &g, mid(2) + 10.), 3);
        assert_eq!(top_slot(&rows, &g, mid(4) + 20.), 5, "after the last group");
    }

    /// #418: a drop on a document, one with child pages too, reorders; only a folder takes it in.
    #[test]
    fn only_folders_take_a_drop_into_them() {
        assert!(takes_drop(&row("folder", 0).entry));
        assert!(!takes_drop(&row("doc", 0).entry));
        assert!(!takes_drop(&row("page", 0).entry), "a document with child pages is not a drop target");
    }

    /// A slot's depth: pulled right under a document it stays beside it; under a folder it goes in.
    #[test]
    fn a_slot_nests_only_under_folders_and_among_shown_child_pages() {
        let (doc, page, folder) = (row("doc", 0), row("page", 0), row("folder", 0));
        assert_eq!(slot_depth(Some(&doc), None, 3), 0);
        assert_eq!(slot_depth(Some(&page), None, 3), 0, "a collapsed page does not take the row as a child");
        assert_eq!(slot_depth(Some(&folder), None, 3), 1);
        assert_eq!(slot_depth(Some(&folder), None, 0), 0);
        // An expanded page: the slot before its first child page is among them (reordering child pages).
        let kid = row("doc", 1);
        assert_eq!(slot_depth(Some(&page), Some(&kid), 0), 1);
        // Between two child pages, or dragged out past the last one.
        assert_eq!(slot_depth(Some(&kid), Some(&row("doc", 1)), 0), 1);
        assert_eq!(slot_depth(Some(&kid), Some(&doc), 1), 1, "after the last child page, kept among them");
        assert_eq!(slot_depth(Some(&kid), Some(&doc), 0), 0, "or pulled left, out of them");
        assert_eq!(slot_depth(Some(&kid), None, 0), 0, "out of the child pages");
        assert_eq!(slot_depth(Some(&kid), None, 1), 1);
        assert_eq!(slot_depth(None, Some(&doc), 2), 0);
    }
}
