//! Touch commands use the same selection and document operations as the grid.
use super::*;
use crate::settings::tr;
use crate::ui::TipExt;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum TouchMode {
    #[default]
    Browse,
    Range,
    Rows,
    Column(FieldId),
}

impl TableView {
    pub(super) fn touch_scale(&self) -> f32 {
        if self.touch_grid() { [0.92, 1., 1.18][self.content_size as usize] } else { 1. }
    }

    pub(super) fn touch_height(&self, base: f32) -> f32 { (base * self.touch_scale()).max(44.) }

    pub(super) fn panel_control<E: Styled>(&self, element: E) -> E {
        if self.touch_grid() { element.min_h(px(self.touch_height(48.))).text_size(px(self.grid_font())) } else { element }
    }

    pub(super) fn panel_button(&self, button: crate::design::Button) -> crate::design::Button {
        if self.touch_grid() { self.panel_control(button.sized(crate::design::ButtonSize::Touch).scaled(self.touch_scale())) } else { button }
    }

    pub(super) fn calendar_day_size(&self) -> f32 {
        let size = 40. * self.touch_scale();
        #[cfg(target_os = "ios")]
        if self.compact_width > 0. { return size.min((self.compact_width - 24.) / 7.); }
        size
    }

    pub(super) fn group_height(&self) -> f32 {
        if self.touch_grid() { self.touch_height(group_h()) } else { group_h() }
    }

    pub(super) fn enter_touch_mode(&mut self, mode: TouchMode, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_cell(true, window, cx);
        self.touch_mode = mode;
        self.rows_sel.clear();
        self.col_sel.clear();
        if mode != TouchMode::Range { self.sel = None; }
        if let TouchMode::Column(fid) = mode { self.col_sel.push(fid); }
        if self.find.is_some() { self.close_find(window, cx); }
        window.focus(&self.focus, cx);
        cx.notify();
    }

    pub(super) fn select_touch_cell(&mut self, cell: CellId, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match self.touch_mode {
            TouchMode::Range => {
                if let Some(sel) = &mut self.sel { sel.head = cell; } else { self.sel = Some(Sel { anchor: cell, head: cell }); }
                cx.notify();
            }
            TouchMode::Rows => self.tick_row(cell.0, false, window, cx),
            _ => return false,
        }
        true
    }
}

pub(super) fn render(v: &TableView, t: &Table, view: &View, cx: &Context<TableView>) -> Option<AnyElement> {
    let read_only = v.state.read(cx).read_only;
    let button = |id: &'static str, icon, title: &'static str| {
        menus::touch_action(v, crate::design::Button::ghost(id).icon(icon).label(title).aria_label(title))
            .tip_above(title, None).relative().child(v.anchor(id))
    };
    let mut bar = div().id("tb-touch-selection-actions").overflow_x_scroll().flex_1().min_w_0().flex().items_center();
    let title = match v.touch_mode {
        TouchMode::Browse => return None,
        TouchMode::Range => {
            let (r0, r1, c0, c1) = v.sel_rect(&v.cols(t, view))?;
            bar = bar.child(button("tb-range-copy", "copy", tr("复制", "Copy")).on_click(cx.listener(|v, _, _, cx| keys::copy(v, false, cx))));
            if !read_only {
                bar = bar.child(button("tb-range-cut", "scissors", tr("剪切", "Cut")).on_click(cx.listener(|v, _, _, cx| { keys::copy(v, false, cx); v.clear_cells(cx); })))
                    .child(button("tb-range-paste", "paste", tr("粘贴", "Paste")).on_click(cx.listener(|v, _, _, cx| keys::paste(v, cx))))
                    .child(button("tb-range-clear", "excalidraw/eraser", tr("清空", "Clear")).on_click(cx.listener(|v, _, _, cx| v.clear_cells(cx))));
            }
            format!("{} × {}", r1-r0+1, c1-c0+1)
        }
        TouchMode::Rows => {
            let n = v.rows_sel.len();
            bar = bar.child(button("tb-rows-all", "list-todo", tr("全选", "Select all")).on_click(cx.listener(|v, _, _, cx| {
                if let Some(t) = v.state.read(cx).doc.base.table(v.table) {
                    v.rows_sel = v.result.records.iter().map(|i| t.records[*i].id).collect();
                }
                cx.notify();
            }))).child(button("tb-rows-copy", "copy", tr("复制", "Copy")).disabled(n == 0).on_click(cx.listener(|v, _, _, cx| keys::copy(v, false, cx))));
            if !read_only {
                bar = bar.child(button("tb-rows-duplicate", "excalidraw/duplicate", tr("创建副本", "Duplicate")).disabled(n == 0).on_click(cx.listener(|v, _, _, cx| {
                    let tid = v.table;
                    let ids = menus::target_rows(v, None, cx);
                    v.edit(cx, |d| d.duplicate_records(tid, &ids));
                }))).child(button("tb-rows-delete", "bin", tr("删除", "Delete")).disabled(n == 0).on_click(cx.listener(|v, _, window, cx| menus::delete_rows(v, window, cx))));
            }
            if !read_only && view.opts.sorts.is_empty() && view.opts.groups.is_empty() {
                let ids = &v.result.records;
                let first = ids.iter().position(|i| v.rows_sel.contains(&t.records[*i].id));
                let last = ids.iter().rposition(|i| v.rows_sel.contains(&t.records[*i].id));
                let up = first.and_then(|p| p.checked_sub(1)).map(|p| ids[p]);
                let down = last.and_then(|p| ids.get(p+1)).map(|i| i+1);
                for (id, glyph, name, to) in [("tb-rows-up", "caret-up", tr("上移", "Move up"), up), ("tb-rows-down", "chevron-down", tr("下移", "Move down"), down)] {
                    bar = bar.child(button(id, glyph, name).disabled(to.is_none()).on_click(cx.listener(move |v, _, _, cx| {
                        if let Some(to) = to {
                            let ids = menus::target_rows(v, None, cx);
                            let tid = v.table;
                            v.edit(cx, |d| d.move_records(tid, &ids, to));
                        }
                    })));
                }
            }
            format!("{n} {}", tr("行", "rows"))
        }
        TouchMode::Column(fid) => {
            let cols = v.cols(t, view);
            let i = cols.index(fid)?;
            let width = cols.w[i];
            for (id, glyph, name, by) in [("tb-col-narrow", "minus", tr("变窄", "Narrower"), -24.), ("tb-col-wide", "plus", tr("变宽", "Wider"), 24.)] {
                bar = bar.child(button(id, glyph, name).disabled(by < 0. && width <= MIN_WIDTH)
                    .on_click(cx.listener(move |v, _, _, cx| v.edit_view(cx, |view| { view.opts.widths.insert(fid, (width + by).max(MIN_WIDTH)); }))));
            }
            for (id, glyph, name, target) in [
                ("tb-col-left", "chevron-left", tr("左移", "Move left"), i.checked_sub(1).filter(|j| *j > 0)),
                ("tb-col-right", "chevron-right", tr("右移", "Move right"), (i > 0 && i+1 < cols.ids.len()).then_some(i+1)),
            ] {
                let destination = target.and_then(|j| t.ordered_fields(view).iter().skip(1).position(|f| f.id == cols.ids[j]));
                bar = bar.child(button(id, glyph, name).disabled(destination.is_none()).on_click(cx.listener(move |v, _, _, cx| {
                    if let Some(to) = destination { panels::move_field(v, fid, to, cx); }
                })));
            }
            bar = bar.child(button("tb-column-menu", "ellipsis", tr("列操作", "Column tools")).relative().child(v.anchor("tb-column-menu"))
                .on_click(cx.listener(move |v, _, _, cx| v.hang_popup("tb-column-menu", crate::design::Align::End, |v, p| v.open_popup(p, Popup::FieldMenu(fid), cx)))));
            format!("{width:.0} pt")
        }
    };
    let done = button("tb-selection-done", "check", tr("完成", "Done")).on_click(cx.listener(|v, _, window, cx| v.enter_touch_mode(TouchMode::Browse, window, cx)));
    Some(div().w_full().h(px(v.touch_height(48.))).flex().items_center()
        .child(div().flex_none().px(px(4.)).text_size(px(12. * v.touch_scale())).text_color(Theme::text_caption()).child(title))
        .child(bar.justify_around()).child(div().flex_none().w(px(1.)).h(px(22. * v.touch_scale())).bg(line())).child(done).into_any_element())
}
