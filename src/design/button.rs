//! Buttons (shadcn's `Button`): five variants in four sizes, a label and / or a glyph.
//!
//! ```ignore
//! Button::primary("ok").label("确定").on_click(…)
//! Button::ghost("undo").icon("undo").sized(ButtonSize::Tool).tip("撤销", None)
//! ```

use super::base::{element, icon, label, under};
use super::{color, geo, shadow};
use crate::ui::TipExt;
use gpui::prelude::FluentBuilder;
use gpui::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ButtonVariant {
    /// `primary` under `primary-foreground`; `primary/80` under the pointer.
    Primary,
    /// A `border` hairline with shadow-xs on the page (`input` on `input/30` in the dark); `muted`
    /// under the pointer.
    Outline,
    /// `secondary`, a shade deeper under the pointer.
    Secondary,
    /// Text only: `muted` under the pointer (`muted/50` in the dark) and when on (`selected`, as
    /// shadcn's `Toggle` and an `aria-expanded` trigger). On a raised surface in the dark, where
    /// `muted` is the surface, a step up: `accent_hover` under the pointer, `accent` when on.
    Ghost,
    /// `destructive` text on `destructive/10`.
    Destructive,
    /// `primary` text, underlined under the pointer.
    Link,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ButtonSize {
    /// Finger-sized action with a larger glyph.
    Touch,
    /// h-9: dialogs and forms.
    Default,
    /// h-8: panels.
    Sm,
    /// 28: toolbars, a panel's tools (ours: shadcn has 24 and 32, see DESIGN_SYSTEM.md).
    Tool,
    /// h-6 (`xs` / `icon-xs`): the small ✕ and arrows inside a field or a bar; text-xs, 12pt glyphs.
    Xs,
    /// h-10 (`lg` / `icon-lg`).
    Lg,
}

impl ButtonSize {
    fn h(self) -> f32 { let g = geo(); match self { ButtonSize::Default => g.button_h, ButtonSize::Sm => g.button_sm_h, ButtonSize::Tool => g.tool_h, ButtonSize::Xs => 24., ButtonSize::Lg => 40., ButtonSize::Touch => 48. } }
    /// `[&_svg]:size-4`, `size-3` at xs beside a label. An icon-only xs button keeps the 16pt glyph
    /// (maintainer 2026-11-24: shadcn's 12 read thin and small where the app had 15–16).
    fn icon(self, square: bool) -> f32 { match self { ButtonSize::Touch => 21., ButtonSize::Xs if !square => 12., _ => 16. } }
    /// px-2.5, px-2 at xs.
    fn px(self) -> f32 { match self { ButtonSize::Default | ButtonSize::Sm | ButtonSize::Lg | ButtonSize::Touch => geo().button_px, ButtonSize::Tool | ButtonSize::Xs => 8. } }
    /// The side a glyph is on (`has-data-[icon=inline-start]`): pl-2, pl-1.5 at sm and xs.
    fn px_icon(self) -> f32 { match self { ButtonSize::Default | ButtonSize::Lg | ButtonSize::Touch => 8., _ => 6. } }
    /// gap-1.5, gap-1 at sm and xs.
    fn gap(self) -> f32 { match self { ButtonSize::Default | ButtonSize::Lg | ButtonSize::Touch => 6., _ => 4. } }
}

#[derive(IntoElement)]
pub struct Button {
    base: Stateful<Div>,
    variant: ButtonVariant,
    size: ButtonSize,
    scale: f32,
    icon: Option<SharedString>,
    icon_size: Option<f32>,
    editor: bool,
    icon_end: Option<SharedString>,
    label: Option<SharedString>,
    selected: bool,
    disabled: bool,
    on_wash: bool,
    still: bool,
    accent: Option<(Hsla, Hsla)>,
}
element!(Button, parent);

impl Button {
    pub fn new(id: impl Into<ElementId>, variant: ButtonVariant) -> Self {
        Button { base: div().id(id), variant, size: ButtonSize::Default, scale: 1., icon: None, icon_size: None, editor: false, icon_end: None, label: None, selected: false, disabled: false, on_wash: false, still: false, accent: None }
    }
    pub fn primary(id: impl Into<ElementId>) -> Self { Self::new(id, ButtonVariant::Primary) }
    pub fn outline(id: impl Into<ElementId>) -> Self { Self::new(id, ButtonVariant::Outline) }
    pub fn secondary(id: impl Into<ElementId>) -> Self { Self::new(id, ButtonVariant::Secondary) }
    /// A quiet button; its size is a toolbar's (28) unless asked otherwise.
    pub fn ghost(id: impl Into<ElementId>) -> Self { Self::new(id, ButtonVariant::Ghost).sized(ButtonSize::Tool) }
    /// Dismisses a panel from its header.
    pub fn close(id: impl Into<ElementId>) -> Self {
        Self::ghost(id).sized(ButtonSize::Xs).icon("x").tip(crate::settings::tr("关闭", "Close"), None)
    }
    pub fn destructive(id: impl Into<ElementId>) -> Self { Self::new(id, ButtonVariant::Destructive) }
    pub fn link(id: impl Into<ElementId>) -> Self { Self::new(id, ButtonVariant::Link) }

    pub fn sized(mut self, s: ButtonSize) -> Self { self.size = s; self }
    /// Scales the glyph, label, padding and hit area together.
    pub fn scaled(mut self, scale: f32) -> Self { self.scale = scale; self }
    /// Another look for a button built elsewhere (a shared ⋯ button floating on a tile).
    pub fn variant(mut self, v: ButtonVariant) -> Self { self.variant = v; self }
    pub fn label(mut self, s: impl Into<SharedString>) -> Self { self.label = Some(s.into()); self }
    /// A glyph before the label; alone, the button is square.
    pub fn icon(mut self, name: impl Into<SharedString>) -> Self { let n = name.into(); if !n.is_empty() { self.icon = Some(n) } self }
    pub(crate) fn icon_size(mut self, size: f32) -> Self { self.icon_size = Some(size); self }
    /// The editor's glyph of that name before the label (its set draws the marks and block types).
    pub fn editor_icon(mut self, name: impl Into<SharedString>) -> Self { self.editor = true; self.icon(name) }
    /// A glyph after the label (a chevron); with `icon` and no label, a menu's trigger (not square).
    pub fn icon_end(mut self, name: impl Into<SharedString>) -> Self { self.icon_end = Some(name.into()); self }
    /// Pressed or in use (a toolbar tool with a filter on, a menu's trigger while it is open:
    /// `aria-expanded` / `aria-pressed`): `muted` (one step up on a raised surface in the dark).
    pub fn selected(mut self, on: bool) -> Self { self.selected = on; self }
    /// A ghost on a sidebar row that has its own hover wash: under the pointer and when on it takes
    /// `background` instead of `muted`, which on the wash over the glass sidebar reads as no step at
    /// all (docs/design/SHADCN_AUDIT.md).
    pub fn on_wash(mut self) -> Self { self.on_wash = true; self }
    /// Keeps its face under the pointer: the editor's block handle, white beside the white card
    /// it lifts (maintainer 2026-11-25: the hover grey read as a different control).
    pub fn still(mut self) -> Self { self.still = true; self }
    /// A theme accent for a primary button and its label, or the border and fill of a selected outline.
    pub fn accent(mut self, fill: Hsla, ink: Hsla) -> Self { self.accent = Some((fill, ink)); self }
    /// Not available: the whole button at 50% (`disabled:opacity-50`), no pointer.
    pub fn disabled(mut self, on: bool) -> Self { self.disabled = on; self }
}

impl RenderOnce for Button {
    fn render(mut self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let (g, dark, v, sz) = (geo(), crate::theme::dark(), self.variant, self.size);
        // the press nudge moves a relative box; one the caller placed absolutely keeps still
        let placed = self.base.style().position == Some(Position::Absolute) || self.base.style().inset.top.is_some();
        let square = self.label.is_none() && self.icon_end.is_none();
        // the glyph takes the text's colour (`[&_svg]` inherits `currentColor`)
        let interface_fill = color::interface_accent();
        let accent_selection = v == ButtonVariant::Outline && self.selected && self.accent.is_some() && interface_fill.is_some();
        let accent = self.accent.or_else(|| interface_fill.map(|fill| (fill, color::control_foreground())));
        let fg = match v {
            ButtonVariant::Primary => accent.map_or_else(color::primary_foreground, |(_, ink)| ink),
            ButtonVariant::Outline if accent_selection => color::control_foreground(),
            ButtonVariant::Destructive => color::destructive(),
            ButtonVariant::Link => color::primary(),
            _ => color::foreground(),
        };
        // `rounded-md`; `rounded-[min(var(--radius-md),8px)]` at xs and `…10px` at sm: 8 either way at R = 10
        let r = g.button_r.min(if sz == ButtonSize::Xs { 8. } else { 10. });
        let (icon_l, icon_r, label_s, disabled, selected, editor) = (self.icon, self.icon_end, self.label, self.disabled, self.selected, self.editor);
        let still = self.still;
        let scale = self.scale;
        let side = px(sz.h() * scale);
        let glyph = self.icon_size.unwrap_or_else(|| sz.icon(square)) * scale;
        let text = if sz == ButtonSize::Xs { g.text_xs } else { g.text };
        // a ghost's fills: `muted` (`muted/50` under the pointer in the dark); on a raised surface in the dark, a step up
        let (ghost_hover, ghost_on) = if self.on_wash { (color::background(), color::background()) } else { super::toolbar::ghost_fills(false) };
        under(self.base, |d| {
            let d = d.flex_none().h(side).flex().items_center().justify_center().gap(px(sz.gap() * scale)).rounded(px(r))
                .text_size(px(text * scale)).text_color(fg).whitespace_nowrap()
                .when(square, |d| d.w(side))
                .when(!square, |d| d.pl(px(scale * if icon_l.is_some() { sz.px_icon() } else { sz.px() })).pr(px(scale * if icon_r.is_some() { sz.px_icon() } else { sz.px() })))
                .when(!disabled, |d| d.cursor_pointer()).when(disabled, |d| d.opacity(0.5));
            let d = match v {
                ButtonVariant::Primary => {
                    let (fill, hover) = accent.map_or_else(|| (color::primary(), color::primary_hover()),
                        |(fill, _)| (fill, super::alpha(fill, 0.88)));
                    d.bg(fill).when(!disabled, |d| d.hover(move |s| s.bg(hover)))
                }
                ButtonVariant::Outline => {
                    if let Some(fill) = interface_fill.filter(|_| accent_selection) {
                        d.bg(fill).border_1().border_color(gpui::transparent_black())
                            .when(!disabled && !still, |d| d.hover(move |s| s.bg(super::alpha(fill, 0.88))))
                    } else {
                        let selected_accent = self.accent.filter(|_| selected).map(|(fill, _)| fill);
                        let border = selected_accent.unwrap_or_else(|| if dark { color::input() } else { color::border() });
                        let fill = selected_accent.map_or_else(
                            || if selected { color::muted() } else if dark { color::field() } else { color::background() },
                            |accent| super::alpha(accent, 0.16));
                        let hover = selected_accent.map_or_else(
                            || if dark { color::field_hover() } else { color::muted() },
                            |accent| super::alpha(accent, 0.22));
                        d.border_1().border_color(border).bg(fill).shadow(shadow::xs())
                            .when(!disabled && !still, |d| d.hover(move |s| s.bg(hover)))
                    }
                }
                ButtonVariant::Secondary => d.bg(color::secondary()).when(!disabled, |d| d.hover(|s| s.bg(color::secondary_hover()))),
                ButtonVariant::Ghost => d.when(selected, |d| d.bg(ghost_on))
                    .when(!disabled, |d| d.hover(move |s| s.bg(if selected { ghost_on } else { ghost_hover }))),
                ButtonVariant::Destructive => d.bg(color::destructive_soft()).when(!disabled, |d| d.hover(|s| s.bg(color::destructive_hover()))),
                ButtonVariant::Link => d.when(!disabled, |d| d.hover(|s| s.underline())),
            };
            // `active:translate-y-px`, not on a menu's trigger (`aria-haspopup`): those come `selected` while open
            let d = d.when(!disabled && !selected && !placed, |d| d.relative().active(|s| s.top(px(1.))));
            d.when_some(icon_l, |d, n| d.child(if editor { crate::editor_ui::icon(&n, glyph, fg) } else { icon(&n, glyph, fg) }))
                .when_some(label_s, |d, s| d.child(label(s)))
                .when_some(icon_r, |d, n| d.child(icon(&n, glyph, fg)))
        })
    }
}
