//! The touch cell editor. The grid, the dock and keyboard commands share the
//! same selection, text field, typed pickers and document edits.
use super::*;
use crate::design::{Button, ButtonSize};
use crate::settings::tr;
use crate::ui::TipExt;

impl TableView {
    pub(super) fn docked_picker(&self) -> bool {
        let Some(cell) = self.cell_dock.filter(|_| self.touch_grid()) else { return false };
        matches!(&self.popup, Some((_, Popup::Select { rec, field, .. } | Popup::Date { rec, field, .. }
            | Popup::Links { rec, field } | Popup::Files { rec, field } | Popup::NotePick { rec, field, .. })) if (*rec, *field) == cell)
    }

    pub(super) fn leave_cell(&mut self, save: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_edit(save, window, cx);
        self.close_popup(window, cx);
        self.cell_dock = None;
        self.cell_tools = false;
        cx.notify();
    }

    pub(super) fn open_touch_cell(&mut self, cell: CellId, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_cell(true, window, cx);
        self.touch_mode = TouchMode::Browse;
        self.rows_sel.clear();
        self.col_sel.clear();
        self.sel = Some(Sel { anchor: cell, head: cell });
        self.cell_dock = Some(cell);
        let state = self.state.read(cx);
        let ty = state.doc.base.table(self.table).and_then(|t| t.field(cell.1)).map(|f| f.ty);
        if !state.read_only && ty.is_some_and(|ty| !ty.computed() && !matches!(ty, FieldType::Checkbox | FieldType::Rating | FieldType::Note)) {
            self.begin_edit(cell, None, window, cx);
        }
        self.reveal(cell, cx);
        cx.notify();
    }
}

fn command(v: &TableView, id: &'static str, glyph: &'static str, name: &str) -> Button {
    menus::touch_action(v, Button::ghost(id).icon(glyph).label(name.to_owned()).aria_label(name.to_owned()))
        .relative().child(v.anchor(id)).tip_above(name, None)
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
}

fn action(v: &TableView, id: &'static str, glyph: &'static str, name: &str) -> Button {
    Button::ghost(id).icon(glyph).label(name.to_owned()).sized(ButtonSize::Touch).scaled(v.touch_scale()).min_h(px(v.touch_height(44.))).justify_start().relative().child(v.anchor(id))
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
}

pub(super) fn render(v: &TableView, base: &Base, t: &Table, window: &Window, cx: &Context<TableView>) -> Option<(AnyElement, AnyElement)> {
    let cell = v.cell_dock?;
    let field = t.field(cell.1)?;
    let record = t.record(cell.0)?;
    let value = record.get(cell.1);
    let read_only = v.state.read(cx).read_only;
    let can_edit = !read_only && !field.ty.computed() && v.state.read(cx).supports_file_cell(field.ty);
    let number = v.order.get(&cell.0).map(|i| i + 1);
    let caption = number.map_or_else(|| field.name.clone(), |i| format!("{} · {}", i, field.name));
    let title = div().flex_none().h(px(32.)).px(px(12.)).flex().items_center().gap(px(8.))
        .child(icon(field_glyph(field.ty), 16., Theme::icon()))
        .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(caption.clone()))
        .child(div().text_size(px(13.)).text_color(Theme::text_caption()).child(crate::settings::label(field.ty.label())));
    let inline_value = can_edit && matches!(field.ty, FieldType::Checkbox | FieldType::Rating);
    let inline_label = |max_width| div().min_w_0().max_w(relative(max_width)).flex().items_center().gap(px(6.))
        .child(icon(field_glyph(field.ty), 16., Theme::icon()))
        .child(div().min_w_0().whitespace_nowrap().overflow_hidden().text_ellipsis().child(caption.clone()));
    let body = if v.cell_tools {
        let row = || div().flex().flex_wrap().items_center().justify_center().px(px(6.));
        let tool = |id, glyph, name: &'static str| command(v, id, glyph, name).flex_1().min_w(px((name.chars().map(|c| if c.is_ascii() { 7. } else { 12. }).sum::<f32>() + 8.).max(48.) * v.touch_scale()));
        let mut list = row();
        list = list.child(tool("tb-cell-copy", "copy", tr("复制", "Copy")).on_click(cx.listener(|v, _, _, cx| keys::copy(v, false, cx))));
        if can_edit && field.ty.copies() {
            list = list.child(tool("tb-cell-paste", "paste", tr("粘贴", "Paste")).on_click(cx.listener(|v, _, _, cx| keys::paste(v, cx))))
                .child(tool("tb-cell-clear", "excalidraw/eraser", tr("清空内容", "Clear value")).on_click(cx.listener(|v, _, _, cx| v.clear_cells(cx))));
        }
        if let Value::Text(s) = value && matches!(field.ty, FieldType::Url | FieldType::Email) && !s.trim().is_empty() {
            let link = grid::href(field.ty, s.trim());
            let name = if field.ty == FieldType::Email { tr("发送邮件", "Send email") } else { tr("打开链接", "Open link") };
            list = list.child(tool("tb-cell-link", "link", name).on_click(cx.listener(move |_, _, _, cx| {
                if !crate::editor::open_link(cx, &link) { cx.emit(TableEvent::Toast(crate::editor::link_not_opened())); }
            })));
        }
        let values = list;
        let mut list = row().child(tool("tb-range", "expand", tr("区域选格", "Select range")).on_click(cx.listener(|v, _, window, cx| v.enter_touch_mode(TouchMode::Range, window, cx))))
            .child(tool("tb-select-rows", "list", tr("多选记录", "Select records")).on_click(cx.listener(move |v, _, window, cx| {
                v.enter_touch_mode(TouchMode::Rows, window, cx); v.tick_row(cell.0, false, window, cx);
            })));
        list = list.child(tool("tb-cell-detail", "expand", tr("记录详情", "Record details")).on_click(cx.listener(move |v, _, window, cx| {
            v.leave_cell(true, window, cx); record::open(v, cell.0, window, cx);
        })));
        if !read_only {
            list = list.child(tool("tb-cell-row", "list", tr("记录操作", "Record actions")).on_click(cx.listener(move |v, _, window, cx| {
                v.leave_cell(true, window, cx);
                v.hang_popup("tb-cell-tools", crate::design::Align::End, |v, p| v.open_popup(p, Popup::CellMenu(cell.0), cx));
            })));
        }
        div().flex().flex_col().child(values).child(list).into_any_element()
    } else if v.docked_picker() {
        match &v.popup.as_ref()?.1 {
            Popup::Select { editing, .. } => editors::select_popup(v, t, cell.0, cell.1, *editing, cx),
            Popup::Date { year, month, .. } => editors::date_popup(v, t, cell.0, cell.1, *year, *month, cx),
            Popup::Links { .. } => editors::links_popup(v, base, t, cell.0, cell.1, cx),
            Popup::Files { .. } => editors::files_popup(v, t, cell.0, cell.1, cx),
            Popup::NotePick { new, .. } => notes::pick_popup(v, cell.0, cell.1, *new, cx),
            _ => return None,
        }
    } else if v.editing == Some(cell) {
        div().flex().items_center().px(px(10.)).py(px(4.)).gap(px(8.))
            .child(inline_label(0.32))
            .child(style::input_box("tb-cell-value-input").focused(v.input.focus_handle(cx).is_focused(window))
                .h(px(v.touch_height(44.))).flex_1().min_w_0().child(div().flex_1().min_w_0().child(v.input.clone())))
            .into_any_element()
    } else if can_edit && field.ty == FieldType::Checkbox {
        let on = matches!(value, Value::Bool(true));
        div().id("tb-cell-check").min_h(px(v.touch_height(44.))).px(px(12.)).flex().items_center().gap(px(8.))
            .child(inline_label(0.38)).child(div().flex_1()).child(style::checkbox(on)).child(if on { tr("已勾选", "Checked") } else { tr("未勾选", "Unchecked") })
            .on_click(cx.listener(move |v, _, _, cx| v.toggle_check(cell, cx))).into_any_element()
    } else if can_edit && field.ty == FieldType::Rating {
        let current = value.as_number().unwrap_or(0.);
        div().px(px(10.)).flex().items_center().gap(px(6.)).child(inline_label(0.38))
            .child(div().id("tb-rating-choices").min_w_0().flex_1().overflow_x_scroll().child(div().min_w(relative(1.)).w(px(f32::from(field.stars()) * v.touch_height(44.))).flex().justify_end().children((1..=field.stars()).map(|n| {
            div().id(("tb-cell-star", n as usize)).flex_none().size(px(v.touch_height(44.))).flex().items_center().justify_center()
                .child(cell::rating_star(f64::from(n) <= current, 28. * v.touch_scale()))
                .on_click(cx.listener(move |v, _, _, cx| {
                    let tid = v.table;
                    v.edit(cx, |d| d.set_cells(tid, vec![(cell.0, cell.1, if current == f64::from(n) { Value::Empty } else { Value::Number(f64::from(n)) })]));
                }))
        })))).into_any_element()
    } else if can_edit && field.ty == FieldType::Note && notes::allowed(v, cx) {
        div().flex().child(action(v, "tb-cell-note", "doc", tr("打开笔记", "Open note")).on_click(cx.listener(move |v, _, window, cx| {
            v.leave_cell(true, window, cx); notes::open_cell(v, cell, Point::default(), window, cx);
        }))).child(action(v, "tb-cell-note-pick", "link", tr("关联笔记", "Link note")).on_click(cx.listener(move |v, _, window, cx| notes::open_pick(v, cell, Point::default(), false, window, cx)))).into_any_element()
    } else {
        div().min_h(px(44.)).px(px(12.)).flex().items_center().child(div().flex_1().min_w_0().child(cell::value_view(base, field, value, true)))
            .when(can_edit && !matches!(field.ty, FieldType::Note), |d| d.child(action(v, "tb-cell-reopen", "pen-line", tr("编辑", "Edit"))
                .on_click(cx.listener(move |v, _, window, cx| v.open_touch_cell(cell, window, cx))))).into_any_element()
    };
    let step = |id, glyph, name, delta| command(v, id, glyph, name).on_click(cx.listener(move |v, _, window, cx| {
        v.leave_cell(true, window, cx);
        v.step(0, delta, false, window, cx);
        if let Some(s) = v.sel { v.open_touch_cell(s.head, window, cx); }
    }));
    let bar = div().id("tb-cell-actions").overflow_x_scroll().flex_none().h(px(v.touch_height(48.))).flex().items_center().justify_around()
        .child(step("tb-cell-prev", "chevron-left", tr("上一格", "Previous"), -1))
        .child(step("tb-cell-next", "chevron-right", tr("下一格", "Next"), 1))
        .child(command(v, "tb-cell-tools", "view-settings", if v.cell_tools { tr("返回编辑", "Cell value") } else { tr("单元格工具", "Cell tools") })
            .selected(v.cell_tools).on_click(cx.listener(move |v, _, window, cx| {
                if v.cell_tools { v.open_touch_cell(cell, window, cx); } else { v.commit_edit(true, window, cx); v.close_popup(window, cx); v.cell_tools = true; cx.notify(); }
            })))
        .when(v.editing == Some(cell), |d| d.child(command(v, "tb-cell-cancel", "x", tr("取消", "Cancel")).on_click(cx.listener(|v, _, window, cx| v.leave_cell(false, window, cx)))))
        .child(command(v, "tb-cell-done", "check", tr("完成", "Done")).on_click(cx.listener(|v, _, window, cx| v.leave_cell(true, window, cx))));
    Some((div().flex_none().w_full().border_t_1().border_color(line()).bg(Theme::bg_body()).flex().flex_col()
        .when((v.editing != Some(cell) && !inline_value) || v.cell_tools, |d| d.child(title)).child(div().id("tb-touch-cell-panel").max_h(px((f32::from(window.viewport_size().height) * 0.43).clamp(50., 340.)))
            .overflow_y_scroll().child(body)).into_any_element(), bar.into_any_element()))
}
