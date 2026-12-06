//! The emoji picker: search
//! with 随机 beside it, 最近 plus seven categories under sticky titles, and
//! the category bar at the bottom. Rows are laid out by hand (every size is
//! fixed) so only the visible ones are built.

use super::emoji::{self, Emoji, PER_LINE};
use super::overlays::at;
use super::view::{Editor, Menu};
use crate::input::TextFieldEvent;
use crate::model::*;
use crate::feishu_theme as theme;
use crate::editor_theme::Theme;
use crate::editor_ui::{ROW_RADIUS, TipExt, icon};
use crate::design::{Button, ButtonSize, Field, Popover, color};
use gpui::{prelude::FluentBuilder, *};
use crate::design::Pointer;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EmojiTarget {
    Callout(BlockId),
    /// 文档图标: a tab bar (表情符号 only — no 图标 tab) and 移除.
    DocIcon,
}

/// 456 wide; the picker's 380 plus 10 of padding above it (no tab bar).
const W: f32 = 456.;
const H: f32 = 390.;
/// Popover offset from the trigger, and the window inset it keeps.
const OFFSET: f32 = 9.;
const BOUNDARY: f32 = 20.;
const SCROLL_H: f32 = 262.;
/// The tab bar (pickers with tabs) replaces the 10px top padding.
const TABS_H: f32 = 54.;
const TITLE_H: f32 = 32.5;
/// The search results' section has an empty title (`padding-small` only).
const RESULTS_TITLE_H: f32 = 16.;
const ROW_H: f32 = 36.;
const CELL: f32 = 36.;
/// Rows start 24px in from the popover edge (23 inside its border).
const INSET: f32 = 23.;

const NAV: [(&str, &str); 8] = [
    ("最近", "emoji-frequent"),
    ("表情符号", "emoji-people"),
    ("动物", "emoji-nature"),
    ("食物", "emoji-foods"),
    ("活动", "emoji-activity"),
    ("地点", "emoji-places"),
    ("物件", "emoji-objects"),
    ("符号", "emoji-symbols"),
];

struct Section {
    title: &'static str,
    emojis: Vec<&'static Emoji>,
    top: f32,
    title_h: f32,
}

impl Section {
    fn height(&self,columns:usize) -> f32 {
        self.title_h + self.emojis.len().div_ceil(columns) as f32 * ROW_H
    }
}

fn layout(groups: Vec<(&'static str, Vec<&'static Emoji>, f32)>,columns:usize) -> Vec<Section> {
    let mut top = 0.;
    groups
        .into_iter()
        .map(|(title, emojis, title_h)| {
            let s = Section { title, emojis, top, title_h };
            top += s.height(columns);
            s
        })
        .collect()
}

/// 最近 and the categories; one untitled section of results while searching.
fn sections(query: &str,columns:usize,compact_titles:bool) -> Vec<Section> {
    let title_height = if compact_titles { 0. } else { TITLE_H };
    if query.is_empty() {
        let mut g = vec![(crate::settings::text("最近"), emoji::frequent(), title_height)];
        for (i, t) in emoji::CATEGORIES.iter().enumerate() {
            g.push((*t, emoji::category(i).iter().collect(), title_height));
        }
        layout(g,columns)
    } else {
        layout(vec![("", emoji::search(query), if compact_titles { 0. } else { RESULTS_TITLE_H })],columns)
    }
}

struct PickerLayout { width:f32, height:f32, inset:f32, boundary:f32, columns:usize, scroll_height:f32 }

fn picker_layout(viewport:Size<Pixels>,tabs:bool,mobile:bool) -> PickerLayout {
    let boundary = if mobile { 8. } else { BOUNDARY };
    let inset = if mobile { 12. } else { INSET };
    let width = if mobile { W.min((f32::from(viewport.width)-2.*boundary).max(1.)) } else { W };
    let default_height = if tabs { H+TABS_H-10. } else { H };
    let height = if mobile { default_height.min((f32::from(viewport.height)-2.*boundary).max(1.)) } else { default_height };
    let columns = if mobile { (((width-2.*inset+1.)/(CELL+1.)).floor() as usize).clamp(1,PER_LINE) } else { PER_LINE };
    let chrome = if mobile { (if tabs { 42. } else { 0. })+inset+36.+6.+36.+2. } else { default_height-SCROLL_H };
    PickerLayout { width,height,inset,boundary,columns,scroll_height:SCROLL_H.min((height-chrome).max(1.)) }
}

/// Height of the callout's emoji box: it follows the first child's line so
/// the glyph sits on that line.
pub fn callout_emoji_height(first: Option<&BlockKind>) -> f32 {
    match first {
        Some(BlockKind::Heading { level: 1, .. }) => 36.,
        Some(BlockKind::Heading { level: 2, .. }) => 30.,
        Some(BlockKind::Heading { level: 3, .. }) => 28.,
        Some(BlockKind::Heading { level: 4, .. }) => 24.,
        _ => 26.,
    }
}

impl Editor {
    fn emoji_edit_allowed(&self, _cx: &App) -> bool {
        #[cfg(all(any(target_os = "ios", target_os = "macos"), feature = "cloudkit-sync"))]
        if !crate::cloud_sync::shared::can_edit_in(&self.library_root, _cx) { return false; }
        !self.read_only
    }

    pub(super) fn emoji_query(&self, cx: &App) -> String {
        self.emoji_field.read(cx).query().trim().to_string()
    }

    /// Click on a trigger: open the picker, or close it if it is open there.
    pub fn toggle_emoji_picker(&mut self, target: EmojiTarget, window: &mut Window, cx: &mut Context<Self>) {
        if let EmojiTarget::Callout(block) = target
            && (self.marked.is_some() || !self.emoji_edit_allowed(cx) || !matches!(self.core.kind_of(block),Some(BlockKind::Callout {..}))) {
            return;
        }
        if matches!(self.menu, Some(Menu::Emoji { target: t, .. }) if t == target) {
            return self.close_menu_focus(window, cx);
        }
        if crate::ui::touch_editor_controls() && let EmojiTarget::Callout(block) = target {
            let key = format!("callout:{}:0", block.0);
            if self.mobile_enclosing_container().as_deref() != Some(key.as_str())
                && let Some(child) = self.core.block(block).and_then(|b|b.children.first()).map(|b|b.id)
            {
                self.core.clear_block_sel();
                self.set_caret(super::core::Pos::new(child,0), false);
            }
            #[cfg(target_os = "ios")]
            {
                self.present_layout_controls(block, true, cx);
                return;
            }
            #[cfg(not(target_os = "ios"))]
            self.touch_controls.begin_editing();
        }
        // A 13pt search field (it is made at 16pt).
        self.emoji_field.update(cx, |f, cx| {
            f.size = 13.;
            f.line_height = 20.;
            f.set_text("", cx)
        });
        self.emoji_scroll.set_offset(Point::default());
        self.set_emoji_search_active(false, cx);
        self.menu = Some(Menu::Emoji { target, selected: 0 });
        // Keys go to the search box (typing must not reach the block), but it
        // only looks focused once clicked or typed into.
        let fh = self.emoji_field.read(cx).focus_handle(cx);
        crate::gpui_compat::focus(window, &fh, cx);
        #[cfg(target_os = "ios")]
        if crate::ui::document_touch_layout() && matches!(target, EmojiTarget::Callout(_)) {
            gpui_mobile::hide_keyboard();
        }
        cx.notify();
    }

    pub(super) fn on_emoji_field(&mut self, ev: &TextFieldEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Menu::Emoji { target, selected }) = self.menu.clone() else { return };
        let geometry = picker_layout(window.viewport_size(),target==EmojiTarget::DocIcon,cfg!(target_os = "ios"));
        let q = self.emoji_query(cx);
        let n = if q.is_empty() { 0 } else { emoji::search(&q).len() };
        let step = |d: isize| (selected as isize + d).clamp(0, n.saturating_sub(1) as isize) as usize;
        let sel = match ev {
            TextFieldEvent::Changed => {
                self.set_emoji_search_active(true, cx);
                self.emoji_scroll.set_offset(Point::default());
                0
            }
            TextFieldEvent::Up if n > 0 => step(-(geometry.columns as isize)),
            TextFieldEvent::Down if n > 0 => step(geometry.columns as isize),
            TextFieldEvent::LeftEdge if n > 0 => step(-1),
            TextFieldEvent::RightEdge if n > 0 => step(1),
            TextFieldEvent::Submit => {
                if let Some(e) = emoji::search(&q).get(selected).copied().filter(|_| n > 0) {
                    self.pick_emoji(target, e, true, window, cx);
                }
                return;
            }
            TextFieldEvent::Cancel => return self.close_menu_focus(window, cx),
            _ => return,
        };
        if sel != selected {
            // Keep the highlighted row in view.
            let y = RESULTS_TITLE_H + (sel / geometry.columns) as f32 * ROW_H;
            let off = -f32::from(self.emoji_scroll.offset().y);
            let off = if y < off { y } else if y + ROW_H > off + geometry.scroll_height { y + ROW_H - geometry.scroll_height } else { off };
            self.emoji_scroll.set_offset(point(px(0.), px(-off)));
        }
        self.menu = Some(Menu::Emoji { target, selected: sel });
        cx.notify();
    }

    /// The search box takes keys from the start but shows its caret and
    /// focus ring only once clicked or typed into.
    fn set_emoji_search_active(&mut self, on: bool, cx: &mut Context<Self>) {
        self.emoji_search_active = on;
        self.emoji_field.update(cx, |f, _| f.hide_caret = !on);
    }

    /// `record`: picked from the grid (counts for 最近); 随机 doesn't.
    pub(super) fn pick_emoji(&mut self, target: EmojiTarget, e: &'static Emoji, record: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let EmojiTarget::Callout(block) = target
            && (self.marked.is_some() || !self.emoji_edit_allowed(cx) || !matches!(self.core.kind_of(block),Some(BlockKind::Callout {..}))) {
            return;
        }
        if record {
            emoji::add_frequent(e.id);
        }
        self.close_menu_focus(window, cx);
        match target {
            EmojiTarget::Callout(block) => self.set_callout(block, |_, _, _, em| *em = e.char.to_string(), window, cx),
            EmojiTarget::DocIcon => self.pick_doc_icon(Some(e), cx),
        }
    }

    /// Where the trigger is (window coordinates, last frame).
    fn emoji_anchor(&self, target: EmojiTarget) -> Option<Bounds<Pixels>> {
        match target {
            EmojiTarget::Callout(block) => {
                let b = self.block_rect(block)?;
                let h = callout_emoji_height(self.core.block(block).and_then(|b| b.children.first()).map(|c| &c.kind));
                // 1px border + 16 padding.
                Some(Bounds::new(b.origin + point(px(17.), px(17.)), size(px(24.), px(h))))
            }
            EmojiTarget::DocIcon => self.cover_ui.icon_bounds.get(),
        }
    }

    pub(super) fn emoji_picker(&self, target: EmojiTarget, selected: usize, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let a = match self.emoji_anchor(target) {
            Some(anchor) => anchor,
            None if crate::ui::touch_editor_controls() => Bounds::new(Point::default(),size(px(1.),px(1.))),
            None => return None,
        };
        let tabs = target == EmojiTarget::DocIcon;
        let viewport = window.viewport_size();
        let docked = matches!(target, EmojiTarget::Callout(_)) && crate::ui::touch_editor_controls();
        let mobile = cfg!(target_os = "ios") || docked;
        let phone = !mobile && crate::theme::compact(f32::from(self.pane_size().width));
        // Native navigation and the single editing toolbar can overlay the GPUI frame.
        // Keep the picker in the visible editor and keep the triggering glyph in sight.
        let (chrome_top,chrome_bottom) = if mobile { super::render::editor_chrome_insets() } else { (0.,0.) };
        let viewport_bottom = f32::from(viewport.height) - chrome_bottom;
        let below = (viewport_bottom - 8. - f32::from(a.bottom()) - OFFSET).max(0.);
        let above = (f32::from(a.top()) - OFFSET - chrome_top - 8.).max(0.);
        let usable = (viewport_bottom - chrome_top).max(1.);
        let panel_space = if !docked && mobile && above.max(below) >= 160. {
            (above.max(below) + 16.).min(usable)
        } else { usable };
        let panel_space = if phone {
            let ime = f32::from(window.insets().ime.bottom);
            ((f32::from(viewport.height) - ime) * 0.5).max(SCROLL_H) + H - SCROLL_H
        } else { panel_space };
        let PickerLayout { width,height,inset,boundary,columns,scroll_height } =
            picker_layout(size(if docked { self.list.viewport_bounds().size.width } else { viewport.width },px(panel_space)),tabs,mobile || phone);
        // A short iPad window with the keyboard open can fit the search bar and
        // one row of choices. Give that row priority over the title and tabs.
        let short_picker = cfg!(target_os = "ios") && docked && height < 200.;
        // At keyboard height the inset and the empty results caption can
        // otherwise consume the entire first row in a narrow iPad window.
        let compact_titles = short_picker && height < 120.;
        let (height, boundary) = if compact_titles {
            ((panel_space - 4.).max(1.), 2.)
        } else { (height, boundary) };
        let scroll_height = if compact_titles {
            (height - 36. - 2. - 2. - 2.).max(1.)
        } else if short_picker {
            (height - 36. - 6. - 6. - 2.).max(1.)
        } else if docked { (scroll_height - 28.).max(1.) } else { scroll_height };
        let q = self.emoji_query(cx);
        let searching = !q.is_empty();
        #[cfg(all(target_os = "ios", feature = "mobile-qa"))]
        self.emoji_first_result.set(None);
        let secs = sections(&q,columns,compact_titles);
        let content_h = secs.last().map_or(0., |s| s.top + s.height(columns));
        let off = (-f32::from(self.emoji_scroll.offset().y)).clamp(0., (content_h - scroll_height).max(0.));

        // Rows in view, positioned by hand inside a box of the full height.
        let mut content = div().relative().w_full().h(px(content_h));
        let current = secs.iter().rposition(|s| s.top <= off + 0.5).unwrap_or(0);
        let hover_bg = Theme::fill_hover_strong();
        for (si, s) in secs.iter().enumerate() {
            if s.top > off + scroll_height || s.top + s.height(columns) < off {
                continue;
            }
            // The current section's title is drawn stuck to the top instead.
            if !compact_titles && (searching || si != current) {
                content = content.child(title_el(s.title, s.title_h).absolute().top(px(s.top)).left_0());
            }
            for (ri, row) in s.emojis.chunks(columns).enumerate() {
                let y = s.top + s.title_h + ri as f32 * ROW_H;
                if y > off + scroll_height || y + ROW_H < off {
                    continue;
                }
                let mut r = div().absolute().top(px(y)).left(px(inset)).flex().gap(px(1.));
                for (ci, e) in row.iter().enumerate() {
                    let e: &'static Emoji = e;
                    let i = ri * columns + ci;
                    let lit = searching && i == selected;
                    let cell = div().id(("emoji", si * 10_000 + i));
                    #[cfg(all(target_os = "ios", feature = "mobile-qa"))]
                    let cell = cell.when(searching && i == 0, |d| {
                        let first = self.emoji_first_result.clone();
                        d.relative().child(canvas(move |bounds, window, _| {
                            let visible = bounds.intersect(&window.content_mask().bounds);
                            if visible.size.height >= px(12.) && visible.size.width >= px(12.) {
                                first.set(Some((e.char, visible)));
                            }
                        }, |_, _, _, _| {}).absolute().inset_0())
                    });
                    #[cfg(feature = "mobile-qa")]
                    let cell = cell.when(docked && searching && i == 0, |d| d.relative().child(self.touch_hit_probe(format!("emoji-option/{}",e.char))));
                    r = r.child(
                        cell
                            .size(px(CELL))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(ROW_RADIUS))
                            .cursor_control()
                            .text_size(px(24.))
                            .line_height(px(CELL))
                            .when(lit, |d| d.bg(hover_bg))
                            .hover(move |s| s.bg(hover_bg))
                            .tip(e.name, None)
                            .child(e.char)
                            .when(searching, |d| {
                                d.on_hover(cx.listener(move |ed, hovered: &bool, _, cx| {
                                    if *hovered && let Some(Menu::Emoji { selected, .. }) = &mut ed.menu {
                                        *selected = i;
                                        cx.notify();
                                    }
                                }))
                            })
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(move |ed, _, window, cx| ed.pick_emoji(target, e, true, window, cx))),
                    );
                }
                content = content.child(r);
            }
        }
        let sticky = (!searching && !compact_titles).then(|| {
            let s = &secs[current];
            let next = secs.get(current + 1).map_or(f32::INFINITY, |n| n.top);
            let y = (next - off - TITLE_H).min(0.);
            title_el(s.title, TITLE_H).absolute().top(px(y)).left_0().bg(theme::ta(255, 255, 255, 0.8))
        });
        // the shared scrollbar (shadcn's ScrollArea), square-edged: the area sits inside the picker's padding;
        // a phone's sheet scrolls under the finger, with no bar
        let thumb = (!phone).then(|| self.emoji_bar.render(&self.emoji_scroll));
        let scroll = div()
            .id("emoji-scroll-area")
            .group("emoji-scroll")
            .relative()
            .flex_none()
            .mt(px(if compact_titles { 2. } else { 6. }))
            .h(px(scroll_height))
            .overflow_hidden()
            .child(div().id("emoji-scroll").size_full().overflow_y_scroll().track_scroll(&self.emoji_scroll).child(content))
            .children(sticky)
            .children(thumb);

        let field_on = self.emoji_search_active && self.emoji_field.read(cx).is_focused(window);
        let has_text = !self.emoji_field.read(cx).text.is_empty();
        // The search box: a field, focused once active.
        let search = Field::new("emoji-search")
            .focused(field_on)
            .relative()
            .when(mobile || phone,|d|d.flex_1().min_w_0())
            .when(!mobile && !phone,|d|d.w(px(363.)))
            .pl(px(39.))
            .pr(px(43.))
            .child(div().absolute().left(px(11.)).top(px(9.)).child(icon("search", 16., color::muted_foreground())))
            .child(div().flex_1().min_w_0().child(self.emoji_field.clone()))
            .when(has_text, |d| {
                d.child(
                    Button::ghost("emoji-search-clear")
                        .sized(ButtonSize::Xs)
                        .icon("x")
                        .absolute()
                        .right(px(5.))
                        .top(px(5.))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|ed, _, window, cx| {
                                cx.stop_propagation();
                                ed.emoji_field.update(cx, |f, cx| f.set_text("", cx));
                                ed.emoji_scroll.set_offset(Point::default());
                                if let Some(Menu::Emoji { selected, .. }) = &mut ed.menu {
                                    *selected = 0;
                                }
                                let fh = ed.emoji_field.read(cx).focus_handle(cx);
                                crate::gpui_compat::focus(window, &fh, cx);
                                cx.notify();
                            }),
                        ),
                )
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |ed, _, _window, cx| {
                    #[cfg(target_os = "ios")]
                    if docked && crate::ui::document_touch_layout() {
                        let handle = ed.emoji_field.read(cx).focus_handle(cx);
                        crate::gpui_compat::focus(_window, &handle, cx);
                        gpui_mobile::show_keyboard();
                    }
                    ed.set_emoji_search_active(true, cx);
                    cx.notify();
                }),
            );
        #[cfg(feature = "mobile-qa")]
        let search = search.child(self.touch_hit_probe("emoji-query".into()));
        // 随机: an outline icon button.
        let random = Button::outline("emoji-random")
            .tip_above(crate::settings::text("随机"), None)
            .child(icon("shuffle", 16., color::muted_foreground()))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |ed, _, window, cx| {
                let mut picked = emoji::random_pick();
                if let EmojiTarget::Callout(block) = target
                    && let Some(BlockKind::Callout { emoji, .. }) = ed.core.kind_of(block) {
                    while picked.char == emoji { picked = super::emoji::random_pick(); }
                }
                ed.pick_emoji(target, picked, false, window, cx)
            }));

        #[cfg(feature = "mobile-qa")]
        let random = random.relative().child(self.touch_hit_probe("emoji-random".into()));
        let nav_size = ((width-2.*inset)/NAV.len() as f32).clamp(1.,30.);
        let mut nav = div().relative().flex_1().when(mobile,|d|d.min_h(px(36.))).px(px(inset)).flex().items_center().justify_between().child(
            div()
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .h(px(2.))
                .bg(linear_gradient(180., linear_color_stop(theme::rgbaf(0, 0, 0, if crate::theme::dark() { 0.35 } else { 0.05 }), 0.), linear_color_stop(theme::rgbaf(0, 0, 0, 0.), 1.))),
        );
        for (i, (label, ic)) in NAV.iter().enumerate() {
            let on = !searching && i == current;
            nav = nav.child(
                Button::ghost(("emoji-nav", i))
                    .w(px(nav_size)).h(px(30.))
                    .selected(on)
                    .tip_above(label, None)
                    .child(icon(ic, 16., if on { color::foreground() } else { color::muted_foreground() }))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |ed, _, _, cx| {
                        // A category click leaves search.
                        ed.emoji_field.update(cx, |f, cx| f.set_text("", cx));
                        let top = sections("",columns,false).get(i).map_or(0., |s| s.top);
                        ed.emoji_scroll.set_offset(point(px(0.), px(-top)));
                        cx.notify();
                    })),
            );
        }

        let el = Popover::new("emoji-picker")
            .relative()
            .when(!phone, |d| d.w(px(width)))
            .h(px(height))
            .flex()
            .flex_col()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_scroll(cx.listener(|_, _, _, cx| cx.notify()))
            .when(tabs, |d| {
                d.child(
                    div().flex_none().h(px(if mobile { 42. } else { TABS_H })).pl(px(inset+1.)).flex().child(
                        div().pt(px(if mobile { 10. } else { 20. })).pb(px(12.)).text_size(px(13.)).line_height(px(22.)).font_weight(FontWeight::SEMIBOLD).text_color(crate::design::color::foreground()).child(crate::settings::text("表情符号")),
                    ),
                )
                .child(
                    Button::ghost("emoji-remove")
                        .absolute()
                        .top(px(if mobile { 10. } else { 18. }))
                        .right(px(21.))
                        .text_color(color::muted_foreground())
                        .label(crate::settings::text("移除"))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(|ed, _, window, cx| {
                            ed.close_menu_focus(window, cx);
                            ed.pick_doc_icon(None, cx);
                        })),
                )
            })
            .when(docked && !short_picker, |d| d.child(div().flex_none().px(px(inset)).pt(px(8.)).text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(crate::settings::tr("更换表情","Change emoji"))))
            .child(div().flex_none().pt(px(if compact_titles { 2. } else if short_picker { 6. } else if tabs && !mobile { inset-10. } else { inset })).pl(px(inset))
                .when(mobile,|d|d.pr(px(inset))).flex().gap(px(7.)).child(search).child(random)
                .when(mobile,|d|d.child(div().id("emoji-close").size(px(36.)).flex_none().flex().items_center().justify_center()
                    .child(icon("x",16.,Theme::icon())).tip(crate::settings::tr("关闭","Close"),None)
                    .on_mouse_down(MouseButton::Left,|_,_,cx|cx.stop_propagation())
                    .on_click(cx.listener(|ed,_,window,cx|ed.close_menu_focus(window,cx))))))
            .child(scroll)
            .when(!short_picker, |d| d.child(nav));

        if phone { return Some(self.emoji_sheet(el, window, cx)); }
        // bottomLeft, else right-start, whichever overflows the window less,
        // then shifted inside it (`boundaryPadding: 20`).
        let (vw, vh) = (f32::from(viewport.width), f32::from(viewport.height));
        let (l, t, r, b) = (f32::from(a.left()), f32::from(a.top()), f32::from(a.right()), f32::from(a.bottom()));
        let over_below = (b + OFFSET + height - (vh - boundary)).max(0.);
        let over_right = (t + height - (vh - boundary)).max(0.);
        let (x, y) = if docked {
            let body = self.list.viewport_bounds().intersect(&window.fully_visible_bounds());
            (f32::from(body.left()) + (f32::from(body.size.width) - width) / 2.,
             f32::from(body.bottom()).min(viewport_bottom) - height - boundary)
        } else if mobile {
            (l, if below >= height || below >= above { b + OFFSET } else { t - OFFSET - height })
        } else if over_below <= over_right { (l, b + OFFSET) } else { (r + OFFSET, t) };
        let x = x.min(vw - boundary - width).max(boundary);
        let y = y.min(viewport_bottom - boundary - height).max(chrome_top + boundary);
        Some(at(self.rel(point(px(x), px(y))), Anchor::TopLeft, el))
    }
}

/// Category title: a 12pt semibold group name in the secondary colour, 24px in.
impl Editor {
    /// A phone's picker, as iOS presents one: a sheet up from the bottom
    /// edge over a scrim, the window's width with its top corners round;
    /// tapping the scrim closes it.
    fn emoji_sheet(&self, picker: Popover, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let vp = window.viewport_size();
        let insets = window.insets();
        let (bottom, ime) = (f32::from(insets.safe_area.bottom), f32::from(insets.ime.bottom));
        // The whole window: the sheet reaches behind the keyboard, whose round corners show it.
        let (vw, vh) = (f32::from(vp.width), f32::from(vp.height));
        deferred(anchored().position(point(px(0.), px(0.))).child(
            div().id("emoji-sheet").relative().w(px(vw)).h(px(vh))
                .child(div().id("emoji-scrim").absolute().inset_0().bg(color::overlay()).occlude()
                    .on_mouse_down(MouseButton::Left, cx.listener(|ed, _, window, cx| { cx.stop_propagation(); ed.close_menu_focus(window, cx); })))
                .child(div().absolute().left_0().right_0().bottom_0().pb(px(if ime > 0. { ime } else { bottom })).bg(color::popover())
                    .rounded_t(px(crate::design::R + 6.)).shadow(crate::design::shadow::dialog()).occlude()
                    .child(picker.w_full().rounded_none().rounded_t(px(crate::design::R + 6.)).shadow_none())),
        )).with_priority(3).into_any_element()
    }
}

fn title_el(t: &'static str, h: f32) -> Div {
    div()
        .w_full()
        .h(px(h))
        .pl(px(INSET))
        .flex()
        .items_center()
        .text_size(px(12.))
        .line_height(px(20.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(Theme::text_caption())
        .child(crate::settings::text(t))
}

#[cfg(test)]
mod tests {
    use super::sections;

    #[test]
    fn section_geometry() {
        let s = sections("",super::PER_LINE,false);
        assert_eq!(s.len(), 8);
        // 最近 69 tall (one row), 表情符号 1761 (48 rows).
        assert_eq!(s[0].height(super::PER_LINE), 68.5);
        assert_eq!(s[1].top, 68.5);
        assert_eq!(s[1].height(super::PER_LINE), 1760.5);
        let r = sections("猫",super::PER_LINE,false);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].height(super::PER_LINE), 16. + 72.);
    }
}
