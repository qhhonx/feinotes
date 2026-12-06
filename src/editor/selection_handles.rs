//! Selection handle geometry shared by the GPUI touch presentations.
use super::{core::Pos, view::Editor};
use crate::editor_theme::Theme;
use gpui::*;

impl Editor {
    pub(super) fn touch_handles(&self) -> Vec<(bool,Point<Pixels>,Pixels)> {
        if self.core.sel.is_collapsed() || self.core.in_block_mode() || self.core.cell_sel.is_some() { return vec![]; }
        let (start,end) = self.core.ordered();
        [(true,start),(false,end)].into_iter().filter_map(|(first,pos)| self.point_of(pos).map(|(p,h)| (first,p,h))).collect()
    }

    pub(super) fn hit_selection_handle(&self, point: Point<Pixels>) -> Option<(Pos, Point<Pixels>)> {
        let (first, p, h, _) = self.touch_handles().into_iter().map(|(first, p, h)| {
            let knob = gpui::point(p.x, p.y + if first { -px(5.) } else { h + px(5.) });
            (first, p, h, (knob - point).magnitude())
        }).filter(|(_, _, _, distance)| *distance <= 22.).min_by(|a, b| a.3.total_cmp(&b.3))?;
        let (start, end) = self.core.ordered();
        Some((if first { end } else { start }, point - gpui::point(p.x, p.y + h / 2.)))
    }
}

pub(super) fn paint(entity: &Entity<Editor>, window: &mut Window, cx: &App) {
    if window.last_input_was_touch() && entity.read(cx).focus.is_focused(window) {
        let viewport = entity.read(cx).list.viewport_bounds();
        for (first,p,h) in entity.read(cx).touch_handles() {
            let knob = point(p.x,p.y+if first { -px(5.) } else { h+px(5.) });
            if viewport.contains(&knob) {
                window.paint_quad(fill(Bounds::new(point(p.x-px(1.),p.y),size(px(2.),h)),Theme::caret()));
                window.paint_quad(fill(Bounds::new(knob-point(px(5.),px(5.)),size(px(10.),px(10.))),Theme::caret()).corner_radii(px(5.)));
            }
        }
    }
}
