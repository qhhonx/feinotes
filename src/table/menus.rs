//! The chrome around the view: the bar (the views, the tools), 表内搜索, the bar for ticked rows, and every menu
//! that is a plain list (field, cell, view, table, 统计, more). Forms and
//! panels are `fields` and `panels`; cell editors are `editors`.

use super::style::*;
use super::*;
use crate::ui::{ui_text, TipExt};

fn label(s: &str) -> String { crate::settings::label(s) }

#[derive(Clone, Copy, PartialEq, Eq)]
enum ToolLayout { Icons, Labels, Shortcuts, Panel }

/// The mouse toolbar uses its compact metrics as the base of the three table size presets.
fn keyboard_tool_scale(v: &TableView) -> f32 {
    if v.full && !v.touch_layout { 1. + 0.25 * f32::from(v.content_size) } else { 1. }
}

/// The desktop row, touch shortcuts and wrapped tool picker share buttons and panel actions.
pub(super) fn touch_action(v: &TableView, button: crate::design::Button) -> crate::design::Button {
    let scale = v.touch_scale();
    button.sized(crate::design::ButtonSize::Touch).scaled(scale).flex_col()
        .min_w(px(44.)).h(px(v.touch_height(48.))).px(px(3. * scale)).gap(px(1. * scale))
        .text_size(px(12. * scale)).line_height(px(15. * scale))
}

fn tool_icons(v: &TableView, t: &Table, view: &View, layout: ToolLayout, cx: &Context<TableView>) -> Div {
    let o = &view.opts;
    let hidden = o.hidden.iter().filter(|f| t.field(**f).is_some()).count();
    let tools = [
        ("tb-t-fields", "view-settings", "字段配置", hidden, panels::Kind::Fields),
        ("tb-t-filter", "text-search", "筛选", o.filter.conds.len(), panels::Kind::Filter),
        ("tb-t-group", "view-list", "分组", o.groups.len(), panels::Kind::Group),
        ("tb-t-sort", "sort-down", "排序", o.sorts.len(), panels::Kind::Sort),
        ("tb-t-height", "list", "行高", 0, panels::Kind::RowHeight),
        ("tb-t-color", "palette", "填色", o.colors.len(), panels::Kind::Color)];
    let panel = layout == ToolLayout::Panel;
    let scale = keyboard_tool_scale(v);
    let mut row = div().flex_none().flex().items_center().gap(px(4. * scale))
        .when(panel, |d| d.grid().grid_cols(2).p(px(4.)));
    for (id, glyph, tip, n, kind) in tools {
        if layout == ToolLayout::Shortcuts && !matches!(kind, panels::Kind::Filter | panels::Kind::Sort) { continue; }
        let b = if layout == ToolLayout::Icons {
            tool_btn(id, glyph, n).tip_above(crate::settings::text(tip), None)
        } else {
            let name = label(tip);
            crate::design::Button::ghost(id).icon(glyph).selected(n > 0).label(if n > 0 { format!("{name} {n}") } else { name })
        };
        let anchor = if panel { "tb-view-tools" } else { id };
        row = row.child(b.scaled(scale).relative().when(panel, |b| b.sized(crate::design::ButtonSize::Touch).scaled(v.touch_scale()).min_h(px(v.touch_height(48.))).text_size(px(v.grid_font())))
            .when(layout == ToolLayout::Shortcuts, |b| touch_action(v, b))
            .when(panel, |b| b.w_full()).when(!panel, |b| b.child(v.anchor(id)))
            .on_click(cx.listener(move |v, _, window, cx| v.hang_popup(anchor, crate::design::Align::End,
                |v, pos| panels::open(v, kind, pos, window, cx)))));
    }
    row
}

/// A square tool of the bar (`design::Button`, ghost, 28); `off` greys it out and makes it inert.
fn icon_button(id: &'static str, glyph: &'static str, off: bool) -> crate::design::Button { crate::design::Button::ghost(id).icon(glyph).disabled(off) }

/// A file is one table with one view: the pane's chrome is one line. Left, 添加记录; right, 撤销 and
/// 重做, the view's tools (字段配置 … 填色), 表内搜索, the 「…」 menu (and, for a page's table opened
/// full, back to the page).
pub(crate) fn bar(v: &TableView, t: &Table, view: &View, compact: bool, cx: &Context<TableView>) -> AnyElement {
    let state = v.state.read(cx);
    let show_close = !v.standalone && !(cfg!(target_os = "ios") && crate::FEI_NOTES);
    let touch = v.touch_layout;
    let scale = keyboard_tool_scale(v);
    let bar_height = if touch { v.touch_height(48.) } else { BAR_H + (scale - 1.) * crate::design::geo().tool_h };
    let size_button = |button: crate::design::Button, name: &str| button.scaled(scale).when(touch, |b| touch_action(v, b.label(label(name)).aria_label(label(name)).tip_above(&label(name), None)));
    let more_open = v.popup_open_from("tb-more");
    let more = size_button(icon_button("tb-more", "ellipsis", false).has_popup().selected(more_open), "更多").relative().child(v.anchor("tb-more"))
        .on_click(cx.listener(move |v, _, window, cx| {
            if more_open { v.close_popup(window, cx); }
            else { v.hang_popup("tb-more", crate::design::Align::End, |v, pos| v.open_popup(pos, Popup::More, cx)); }
        }));
    if state.read_only {
        let mut tabs = div().id("tb-read-views").overflow_x_scroll().flex_none().h(px(bar_height)).flex().items_center().gap(px(6.)).px(px(12.)).border_b_1().border_color(line());
        for table in &state.doc.base.tables {
            for shown in &table.views {
                let (tid, vid) = (table.id, shown.id);
                tabs = tabs.child(div().id(("tb-read-view", vid as usize)).flex_none().px(px(6.)).rounded(px(4.)).cursor_pointer()
                    .when((v.table, v.view) == (tid, vid), |d| d.bg(Theme::fill_hover()))
                    .child(ui_text(format!("{} · {}", table.name, shown.name)))
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.table = tid; v.view = vid; v.expanded = None; v.scroll = point(0., 0.); cx.notify();
                    })));
            }
        }
        return tabs.when(crate::ui::touch_editor_controls() && crate::FEI_NOTES, |d| d.justify_between().child(more)).when(show_close, |d| d.child(icon_button("tb-collapse", "x", false)
            .tip_above(crate::settings::text("退出全屏"), None)
            .on_click(cx.listener(|_, _, _, cx| cx.emit(TableEvent::Close))))).into_any_element();
    }
    let (can_undo, can_redo) = { let d = &v.state.read(cx).doc; (d.can_undo(), d.can_redo()) };
    let divider = || div().flex_none().w(px(1.)).h(px(16. * scale)).mx(px(4. * scale)).bg(line());
    let left = size_button(crate::design::Button::ghost("tb-add").icon("plus"), "添加记录").relative().child(v.anchor("tb-add"))
        .when(!touch && !compact, |b| b.label(label("添加记录"))).on_click(cx.listener(|v, _, window, cx| v.add_record(None, window, cx)));
    let tools = touch_action(v, crate::design::Button::ghost("tb-view-tools").icon("view-settings").label(crate::settings::tr("视图工具", "View tools")).aria_label(crate::settings::tr("视图工具", "View tools")).tip_above(crate::settings::tr("视图工具", "View tools"), None))
        .selected(matches!(v.popup, Some((_, Popup::ViewTools | Popup::Panel(_)))))
        .min_h(px(44.)).relative().child(v.anchor("tb-view-tools"))
        .on_click(cx.listener(|v, _, window, cx| {
            let close = matches!(v.popup, Some((_, Popup::ViewTools)));
            v.close_popup(window, cx);
            if !close { v.hang_popup("tb-view-tools", crate::design::Align::End, |v, pos| v.open_popup(pos, Popup::ViewTools, cx)); }
        }));
    let right = div().flex_none().flex().items_center().gap(px(if touch { 0. } else { 4. * scale }))
        .child(size_button(icon_button("tb-undo", "undo", !can_undo), "撤销").relative().child(v.anchor("tb-undo")).on_click(cx.listener(|v, _, _, cx| v.undo(cx))))
        .child(size_button(icon_button("tb-redo", "redo", !can_redo), "重做").relative().child(v.anchor("tb-redo")).on_click(cx.listener(|v, _, _, cx| v.redo(cx))))
        .when(!touch, |d| d.child(divider()).child(tool_icons(v, t, view, if compact { ToolLayout::Icons } else { ToolLayout::Labels }, cx)).child(divider()))
        .when(touch && !compact, |d| d.child(tool_icons(v, t, view, ToolLayout::Shortcuts, cx)))
        .child(size_button(icon_button("tb-find", "search", false), "查找").relative().child(v.anchor("tb-find")).on_click(cx.listener(|v, _, window, cx| v.open_find(window, cx))))
        .when(touch, |d| d.child(tools));
    div().id("tb-bar").flex_none().h(px(bar_height)).flex().items_center().gap(px(4. * scale)).px(px(if touch { 0. } else { 12. }))
        .when(!touch, |d| d.border_b_1()).border_color(line())
        .child(div().id("tb-bar-actions").flex_1().min_w_0().flex().items_center().justify_between().gap(px(4.))
            .when(crate::ui::touch_editor_controls(), |d| d.overflow_x_scroll()).child(left).child(right))
        .child(more)
        .when(show_close, |d| d.child(icon_button("tb-collapse", "x", false).tip_above(crate::settings::text("退出全屏"), None)
            .on_click(cx.listener(|_, _, _, cx| cx.emit(TableEvent::Close)))))
        .into_any_element()
}

/// A table in a page: one line. Left, the data table's mark and its name (a library file's name, or the
/// table's for one made inside the page, which can be renamed here); right, while the pointer is over the
/// block (or a panel of theirs is open), the tools as icons and 全屏.
pub(crate) fn inline_header(v: &TableView, t: &Table, view: &View, cx: &Context<TableView>) -> AnyElement {
    if v.state.read(cx).read_only || crate::ui::touch_editor_controls() && crate::FEI_NOTES {
        return div().flex_none().h(px(INLINE_HEAD_H)).px(px(6.)).flex().items_center().justify_between()
            .child(ui_text(format!("{} · {}", t.name, view.name)))
            .child(icon_button("tb-in-full", "maximize", false).tip_above(crate::settings::text("全屏"), None)
                .on_click(cx.listener(|_, _, _, cx| cx.emit(TableEvent::Expand)))).into_any_element();
    }
    let o = &view.opts;
    let tid = t.id;
    // a library file goes by its name (rename it in the sidebar); one made inside a page sits in .assets under an id, and goes by its table's
    let (name, own) = { let p = &v.state.read(cx).path; if p.components().any(|c| c.as_os_str() == ".assets") { (t.name.clone(), true) } else { (p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(), false) } };
    let renaming = matches!(v.rename, Some(Rename::Table(id)) if id == tid);
    let left = div().flex_none().flex().items_center().gap(px(6.)).px(px(4.)).group("tb-in-name")
        .child(img("illus/kinds/datatable.svg").flex_none().size(px(16.)))
        .child(if renaming { rename_box(v, cx).into_any_element() } else {
            div().id("tb-in-name").max_w(px(260.)).h(px(28.)).flex().items_center().overflow_hidden().whitespace_nowrap().text_ellipsis().font_weight(FontWeight::MEDIUM).child(ui_text(name))
                .when(own, |d| d.cursor_text().on_click(cx.listener(move |v, ev: &ClickEvent, window, cx| if ev.click_count() >= 2 { v.begin_rename(Rename::Table(tid), window, cx); })))
                .into_any_element() })
        .when(own && !renaming, |d| d.child(div().id("tb-in-rename").flex_none().size(px(24.)).rounded(px(4.)).flex().items_center().justify_center().cursor_control()
            .invisible().group_hover("tb-in-name", |s| s.visible()).hover(|s| s.bg(Theme::fill_hover()))
            .child(icon("pen-line", 14., Theme::text_caption())).tip_above(crate::settings::text("重命名"), None)
            .on_click(cx.listener(move |v, _, window, cx| v.begin_rename(Rename::Table(tid), window, cx)))));
    let open = v.popup.is_some();
    let right = div().flex_none().flex().items_center().gap(px(4.)).when(!open, |d| d.invisible().group_hover("tb-block", |s| s.visible()))
        .child(tool_icons(v, t, view, ToolLayout::Icons, cx))
        .child(div().flex_none().w(px(1.)).h(px(16.)).mx(px(4.)).bg(line()))
        .child(icon_button("tb-in-full", "maximize", false).tip_above(crate::settings::text("全屏"), None).on_click(cx.listener(|_, _, _, cx| cx.emit(TableEvent::Expand))));
    // an active filter / sort / group shows even at rest: the rows are not all there
    let hint = (!open && (!o.filter.conds.is_empty() || !o.sorts.is_empty() || !o.groups.is_empty())).then(|| div().flex_none().group_hover("tb-block", |s| s.invisible())
        .size(px(6.)).rounded_full().bg(crate::design::color::foreground()));
    // the dot sits where the tools will appear, at the right end
    div().id("tb-inline-head").flex_none().h(px(INLINE_HEAD_H)).flex().items_center().justify_between()
        .child(left).child(div().relative().flex_none().flex().items_center().child(right).children(hint.map(|h| div().absolute().right(px(4.)).top(px(11.)).child(h))))
        .into_any_element()
}

/// The rename box: the name, all of it selected, in `rename_frame`.
pub(crate) fn rename_box(v: &TableView, cx: &Context<TableView>) -> Div {
    rename_frame(div().flex_none().w(px(160.)).h(px(28.)).px(px(8.)), cx).child(div().flex_1().child(v.aux.clone()))
}

/// The edge of a rename box: a ring drawn as two shadows (a 1pt line and a faint halo) rather than a
/// border, so a box that lands on half a pixel in a page shows the same weight on all four sides.
/// A press anywhere outside it keeps the name typed and ends renaming.
fn rename_frame(d: Div, cx: &Context<TableView>) -> Div {
    let ring = |a: f32, spread: f32, blur: f32| { let mut c = Theme::primary(); c.a = a; BoxShadow { color: c, offset: point(px(0.), px(0.)), blur_radius: px(blur), spread_radius: px(spread), inset: false } };
    d.flex().items_center().rounded(px(crate::design::geo().tool_r)).bg(Theme::bg_body()).shadow(vec![ring(0.9, 1., 0.5), ring(0.15, 3., 1.)])
        .on_mouse_down_out(cx.listener(|v, _, _, cx| v.finish_rename(true, cx)))
}


/// 表内搜索: a box at the top right of the view, with the match count and ‹ ›.
pub(crate) fn find_bar(v: &TableView, cx: &Context<TableView>) -> Option<AnyElement> {
    let f = v.find.as_ref()?;
    let n = f.hits.len();
    let empty = v.find_input.read(cx).text.is_empty();
    let touch = v.touch_grid();
    let button = |id: &'static str, glyph: &'static str| mini_btn(id, glyph)
        .when(touch, |b| b.sized(crate::design::ButtonSize::Touch).scaled(v.touch_scale()).min_h(px(44.))
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default()));
    let step = |id: &'static str, glyph: &'static str, by: i32| button(id, glyph).disabled(n == 0).on_click(cx.listener(move |v, _, _, cx| v.find_step(by, cx)));
    let bar = div().id("tb-findbar").occlude().px(px(if touch { 6. } else { 10. })).flex().items_center().gap(px(if touch { 2. } else { 6. }))
        .child(icon("search", if touch { 21. * v.touch_scale() } else { 14. }, Theme::text_placeholder()))
        .child(div().flex_1().min_w_0().child(v.find_input.clone()))
        .child(div().flex_none().text_size(px(12.)).text_color(Theme::text_caption()).child(if empty { String::new() } else if n == 0 { label("无结果") } else { format!("{}/{n}", f.at + 1) }))
        .child(step("tb-find-prev", "chevron-left", -1)).child(step("tb-find-next", "chevron-right", 1))
        .child(button("tb-find-close", "x").on_click(cx.listener(|v, _, window, cx| v.close_find(window, cx))));
    Some(if touch {
        bar.flex_none().w_full().h(px(v.touch_height(60.))).border_t_1().border_color(line()).into_any_element()
    } else {
        div().absolute().top(px(8.)).right(px(16.)).child(crate::design::Popover::new("tb-find-popover").w(px(320.)).child(bar.h(px(40.)))).into_any_element()
    })
}

/// Rows are ticked: how many, and what can be done with them.
pub(crate) fn selection_bar(v: &TableView, _t: &Table, cx: &Context<TableView>) -> Option<AnyElement> {
    let n = v.rows_sel.len();
    if n == 0 || v.touch_mode == TouchMode::Rows { return None; }
    let btn = |id: &'static str, glyph: &'static str, text: &str, danger: bool| ghost_btn(id, glyph, label(text)).variant(if danger { crate::design::ButtonVariant::Destructive } else { crate::design::ButtonVariant::Ghost });
    Some(div().absolute().bottom(px(16.)).left_0().right_0().flex().justify_center().child(crate::design::Popover::new("tb-selbar").occlude().h(px(44.)).px(px(12.)).flex().items_center().gap(px(8.))
        .child(div().text_color(Theme::text()).child(crate::localized_count!(n, "已选 {n} 条记录", "{n} record selected", "{n} records selected")))
        .child(div().w(px(1.)).h(px(16.)).bg(Theme::line_divider()))
        .child(btn("tb-sel-dup", "copy", "创建副本", false).on_click(cx.listener(|v, _, _, cx| { let (tid, ids) = (v.table, v.rows_sel.iter().copied().collect::<Vec<_>>()); v.edit(cx, |d| d.duplicate_records(tid, &ids)); })))
        .child(btn("tb-sel-del", "bin", "删除", true).on_click(cx.listener(|v, _, window, cx| delete_rows(v, window, cx))))
        .child(btn("tb-sel-none", "x", "取消选择", false).on_click(cx.listener(|v, _, _, cx| { v.rows_sel.clear(); cx.notify(); })))).into_any_element())
}

/// Delete the ticked rows, or else the rows of the selected cells.
pub(crate) fn delete_rows(v: &mut TableView, window: &mut Window, cx: &mut Context<TableView>) {
    let ids = target_rows(v, None, cx);
    notes::remove_records(v, ids, window, cx);
}

/// The rows an action is about: the ticked ones, else those of the cell range, else `rec`.
pub(super) fn target_rows(v: &TableView, rec: Option<RecId>, cx: &App) -> Vec<RecId> {
    if !v.rows_sel.is_empty() && rec.is_none_or(|r| v.rows_sel.contains(&r)) { return v.rows_sel.iter().copied().collect(); }
    let st = v.state.read(cx);
    let from_range = st.doc.base.table(v.table).and_then(|t| t.view(v.view).map(|view| (t, v.cols(t, view)))).map(|(t, cols)| v.sel_cells(t, &cols).iter().filter_map(|row| row.first().map(|c| c.0)).collect::<Vec<_>>()).unwrap_or_default();
    match rec {
        Some(r) if !from_range.contains(&r) => vec![r],
        _ if from_range.is_empty() => rec.into_iter().collect(),
        _ => from_range,
    }
}

pub(crate) fn add_field(v: &mut TableView, at: Option<usize>, pos: Point<Pixels>, window: &mut Window, cx: &mut Context<TableView>) {
    v.commit_edit(true, window, cx);
    let form = fields::FieldForm::add(v, at, window, cx);
    v.open_popup(pos, Popup::FieldForm(form), cx);
}

pub(crate) fn edit_field(v: &mut TableView, fid: FieldId, pos: Point<Pixels>, window: &mut Window, cx: &mut Context<TableView>) {
    v.commit_edit(true, window, cx);
    let Some(form) = fields::FieldForm::edit(v, fid, window, cx) else { return };
    v.open_popup(pos, Popup::FieldForm(form), cx);
}

fn shell(id: &'static str, w: f32, room: f32, cx: &Context<TableView>) -> crate::design::Popover {
    crate::design::Popover::new(id).occlude().w(px(w)).py(px(4.)).fit(room).on_mouse_down_out(cx.listener(|v, _, window, cx| if v.dropdown.is_none() { v.close_popup(window, cx) }))
}

/// The open popup, hung at its position.
pub(crate) fn popup(v: &TableView, base: &Base, t: &Table, view: &View, window: &mut Window, cx: &Context<TableView>) -> Option<AnyElement> {
    let (pos, p) = v.popup.as_ref()?;
    let el = match p {
        Popup::FieldMenu(f) => field_menu(v, t, view, *f, *pos, cx),
        Popup::FieldForm(form) => fields::render(v, base, t, form, cx),
        Popup::CellMenu(r) => cell_menu(v, t, view, *r, cx),
        Popup::Select { rec, field, editing, .. } => editors::select_popup(v, t, *rec, *field, *editing, cx),
        Popup::Date { rec, field, year, month } => editors::date_popup(v, t, *rec, *field, *year, *month, cx),
        Popup::Links { rec, field } => editors::links_popup(v, base, t, *rec, *field, cx),
        Popup::Files { rec, field } => editors::files_popup(v, t, *rec, *field, cx),
        Popup::NotePick { rec, field, new } => notes::pick_popup(v, *rec, *field, *new, cx),
        Popup::Panel(panel) => panels::render(v, base, t, view, panel, window, cx),
        Popup::ViewTools => shell("tb-tools-list", 264., v.popup_room(), cx)
            .child(tool_icons(v, t, view, ToolLayout::Panel, cx)).into_any_element(),
        Popup::More => more_menu(v, cx),
    };
    // hung from its button by the corner `hang` gave; at the pointer, by its top left
    Some(deferred(anchored().anchor(v.popup_corner.unwrap_or(Anchor::TopLeft)).position(*pos).snap_to_window_with_margin(px(8.)).child(el)).with_priority(5).into_any_element())
}

/// The list on top of a popup (a form's select boxes).
pub(crate) fn dropdown(v: &TableView, cx: &Context<TableView>) -> Option<AnyElement> {
    let d = v.dropdown.as_ref()?;
    let mut list = crate::design::Popover::new("tb-dropdown").occlude().w(px(d.width)).fit(crate::design::room(d.pos, d.corner).min(320.)).py(px(4.))
        .on_mouse_down_out(cx.listener(|v, _, _, cx| { v.dropdown = None; cx.notify(); }));
    for (i, it) in d.items.iter().enumerate() {
        let pick = d.pick.clone();
        list = list.child(list_row(("tb-drop", i)).map(|row| v.panel_control(row))
            .when_some(it.glyph, |d, g| d.child(icon(g, 15., Theme::icon())))
            .child(match it.tag { Some(slot) => div().flex_1().min_w_0().flex().child(tag(&it.label, slot)), None => div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().when(it.on, |d| d.text_color(crate::design::color::foreground())).child(it.label.clone()) })
            .when(it.on, |d| d.child(icon("check", 14., crate::design::color::foreground())))
            .on_click(cx.listener(move |v, _, window, cx| { v.dropdown = None; pick(v, i, window, cx); cx.notify(); })));
    }
    Some(deferred(anchored().anchor(d.corner).position(d.pos).snap_to_window_with_margin(px(8.)).child(list)).with_priority(6).into_any_element())
}

/// 飞书's column menu.
fn field_menu(v: &TableView, t: &Table, view: &View, fid: FieldId, pos: Point<Pixels>, cx: &Context<TableView>) -> AnyElement {
    let Some(at) = t.fields.iter().position(|f| f.id == fid) else { return div().into_any_element() };
    let cols = v.cols(t, view);
    let col = cols.index(fid).unwrap_or(0);
    let primary = at == 0;
    let title = t.fields.first().map(|f| f.id);
    let picked: Vec<FieldId> = if v.col_sel.len() > 1 && v.col_sel.contains(&fid) { v.col_sel.clone() } else { vec![fid] }.into_iter().filter(|f| Some(*f) != title).collect();
    let frozen_here = cols.frozen == col + 1;
    let tid = t.id;
    let close = |v: &mut TableView, window: &mut Window, cx: &mut Context<TableView>| v.close_popup(window, cx);
    // a new field lands beside this one in the view, whatever the table's own order
    let insert = move |v: &mut TableView, after: bool, window: &mut Window, cx: &mut Context<TableView>| {
        v.popup = None;
        let form = fields::FieldForm::add(v, Some(at + after as usize), window, cx).beside(fid, after);
        v.swap_popup(pos, Popup::FieldForm(form), cx);
    };
    let sort = move |v: &mut TableView, desc: bool, window: &mut Window, cx: &mut Context<TableView>| { v.edit_view(cx, |view| view.opts.sorts = vec![SortBy { field: fid, desc }]); close(v, window, cx); };
    shell("tb-field-menu", 228., v.popup_room(), cx)
        .child(menu_item("tb-fm-edit", "pen-line", label("修改字段/列"), false).map(|row| v.panel_control(row)).on_click(cx.listener(move |v, _, window, cx| { v.popup = None; edit_field(v, fid, pos, window, cx); })))
        .child(menu_item("tb-fm-dup", "copy", label("复制字段/列"), false).map(|row| v.panel_control(row)).on_click(cx.listener(move |v, _, window, cx| { v.edit(cx, |d| d.duplicate_field(tid, fid)); close(v, window, cx); })))
        .child(menu_rule())
        .when(!primary, |d| d.child(menu_item("tb-fm-left", "indent-decrease", label("向左插入字段/列"), false).map(|row| v.panel_control(row)).on_click(cx.listener(move |v, _, window, cx| insert(v, false, window, cx)))))
        .child(menu_item("tb-fm-right", "indent-increase", label("向右插入字段/列"), false).map(|row| v.panel_control(row)).on_click(cx.listener(move |v, _, window, cx| insert(v, true, window, cx))))
        .child(menu_item("tb-fm-freeze", "pin", label(if frozen_here { "取消冻结" } else { "冻结至此字段/列" }), false).map(|row| v.panel_control(row)).on_click(cx.listener(move |v, _, window, cx| {
            v.edit_view(cx, |view| view.opts.frozen = if frozen_here { 0 } else { col + 1 });
            v.scroll.x = 0.;
            close(v, window, cx);
        })))
        .child(menu_rule())
        .child(menu_item("tb-fm-asc", "sort-down", label("按 A 到 Z 排序"), false).map(|row| v.panel_control(row)).on_click(cx.listener(move |v, _, window, cx| sort(v, false, window, cx))))
        .child(menu_item("tb-fm-desc", "sort-down", label("按 Z 到 A 排序"), false).map(|row| v.panel_control(row)).on_click(cx.listener(move |v, _, window, cx| sort(v, true, window, cx))))
        .child(menu_item("tb-fm-filter", "text-search", label("按此字段筛选"), false).map(|row| v.panel_control(row)).on_click(cx.listener(move |v, _, window, cx| {
            v.edit_view(cx, |view| view.opts.filter.conds.push(Cond { field: fid, op: FilterOp::Contains, value: String::new(), date: DateRef::Exact }));
            v.popup = None;
            panels::open(v, panels::Kind::Filter, pos, window, cx);
        })))
        .child(menu_item("tb-fm-group", "view-list", label("按此字段分组"), false).map(|row| v.panel_control(row)).on_click(cx.listener(move |v, _, window, cx| { v.edit_view(cx, |view| view.opts.groups = vec![SortBy { field: fid, desc: false }]); close(v, window, cx); })))
        // with several columns selected (this one among them) hide and delete act on all of them but the title
        .when(!picked.is_empty(), |d| { let (n, hide, del) = (picked.len(), picked.clone(), picked.clone()); d.child(menu_rule())
            .child(menu_item("tb-fm-hide", "eye", if n > 1 { crate::localized_format!("隐藏 {n} 个字段", "Hide {n} fields") } else { label("隐藏字段/列") }, false).map(|row| v.panel_control(row))
                .on_click(cx.listener(move |v, _, window, cx| { let ids = hide.clone(); v.edit_view(cx, |view| view.opts.hidden.extend(ids)); v.col_sel.clear(); close(v, window, cx); })))
            .child(menu_item("tb-fm-del", "bin", if n > 1 { crate::localized_format!("删除 {n} 个字段", "Delete {n} fields") } else { label("删除字段/列") }, true).map(|row| v.panel_control(row))
                .on_click(cx.listener(move |v, _, window, cx| { close(v, window, cx); notes::remove_fields(v, del.clone(), window, cx); }))) })
        .into_any_element()
}

/// The cell's (row's) right-click menu.
fn cell_menu(v: &TableView, t: &Table, view: &View, rec: RecId, cx: &Context<TableView>) -> AnyElement {
    let tid = t.id;
    let n = target_rows(v, Some(rec), cx).len();
    let manual = view.opts.sorts.is_empty() && view.opts.groups.is_empty();
    let insert = move |v: &mut TableView, below: bool, window: &mut Window, cx: &mut Context<TableView>| {
        let (with, first) = { let st = v.state.read(cx); let t = st.doc.base.table(tid); (t.zip(t.and_then(|t| t.view(v.view))).map(|(t, view)| query::defaults_for(t, view, None)).unwrap_or_default(), t.and_then(|t| t.view(v.view).and_then(|view| t.visible_fields(view).first().map(|f| f.id)))) };
        // with a range (or rows ticked) the new row goes above the first of them or below the last, not beside the one clicked
        let rows = target_rows(v, Some(rec), cx);
        let ids = v.edit(cx, |d| {
            let at = d.base.table(tid).and_then(|t| { let at = rows.iter().filter_map(|r| t.index_of(*r)); if below { at.max() } else { at.min() } }).map(|i| i + below as usize);
            d.add_records(tid, at, 1, &with)
        });
        if let (Some(id), Some(f)) = (ids.first(), first) { v.sel = Some(Sel { anchor: (*id, f), head: (*id, f) }); }
        v.close_popup(window, cx);
    };
    shell("tb-cell-menu", crate::design::menu_w::SM, v.popup_room(), cx)
        .when(manual, |d| d
            .child(menu_item("tb-cm-up", "plus", label("向上插入 1 行"), false).map(|row| v.panel_control(row)).on_click(cx.listener(move |v, _, window, cx| insert(v, false, window, cx))))
            .child(menu_item("tb-cm-down", "plus", label("向下插入 1 行"), false).map(|row| v.panel_control(row)).on_click(cx.listener(move |v, _, window, cx| insert(v, true, window, cx))))
            .child(menu_rule()))
        .child(menu_item("tb-cm-open", "expand", label("查看详情"), false).map(|row| v.panel_control(row)).on_click(cx.listener(move |v, _, window, cx| { v.popup = None; record::open(v, rec, window, cx); })))
        // on a 笔记 cell: point it at a note the library has
        .when_some(v.sel.map(|s| s.head).filter(|c| c.0 == rec && t.field(c.1).is_some_and(|f| f.ty == FieldType::Note) && notes::allowed(v, cx)), |d, cell| {
            let at = v.popup.as_ref().map(|p| p.0).unwrap_or_default();
            d.child(menu_item("tb-cm-note", "link", label("指向已有笔记"), false).map(|row| v.panel_control(row)).on_click(cx.listener(move |v, _, window, cx| notes::open_pick(v, cell, at, false, window, cx))))
        })
        .child(menu_item("tb-cm-copy", "copy", label("复制"), false).map(|row| v.panel_control(row)).on_click(cx.listener(|v, _, window, cx| { keys::copy(v, false, cx); v.close_popup(window, cx); })))
        .child(menu_item("tb-cm-paste", "file-text", label("粘贴"), false).map(|row| v.panel_control(row)).on_click(cx.listener(|v, _, window, cx| { keys::paste(v, cx); v.close_popup(window, cx); })))
        .child(menu_item("tb-cm-dup", "copy", label("创建副本"), false).map(|row| v.panel_control(row)).on_click(cx.listener(move |v, _, window, cx| { let ids = target_rows(v, Some(rec), cx); v.edit(cx, |d| d.duplicate_records(tid, &ids)); v.close_popup(window, cx); })))
        .child(menu_rule())
        .child(menu_item("tb-cm-del", "bin", if n > 1 { crate::localized_format!("删除 {n} 条记录", "Delete {n} records") } else { label("删除记录") }, true).map(|row| v.panel_control(row)).on_click(cx.listener(move |v, _, window, cx| {
            let ids = target_rows(v, Some(rec), cx);
            v.close_popup(window, cx);
            notes::remove_records(v, ids, window, cx);
        })))
        .into_any_element()
}

fn more_menu(v: &TableView, cx: &Context<TableView>) -> AnyElement {
    let mut menu = shell("tb-more-menu", 220., v.popup_room(), cx);
    if crate::ui::touch_editor_controls() && crate::FEI_NOTES {
        menu = menu.child(crate::design::MenuLabel::new(crate::settings::tr("表格布局", "Table layout")));
        for (key, title, touch) in [("tb-touch", crate::settings::tr("触控布局", "Touch layout"), true),
                                    ("tb-keyboard", crate::settings::tr("键鼠布局", "Keyboard and mouse"), false)] {
            menu = menu.child(crate::design::MenuItem::new(key).label(title).checked(v.touch_layout == touch).min_h(px(44.))
                .on_click(cx.listener(move |v, _, window, cx| {
                    let mut prefs = crate::settings::prefs();
                    prefs.table_keyboard_layout = !touch;
                    if let Err(err) = crate::settings::save(&prefs) { log::warn!("Saving table layout: {err}"); }
                    v.cell_dock = None;
                    v.touch_layout = touch;
                    v.result_key.0 = u64::MAX;
                    v.close_popup(window, cx);
                })));
        }
        menu = menu.child(menu_rule()).child(crate::design::MenuLabel::new(crate::settings::tr("内容大小", "Content size")));
        for (i, (zh, en)) in [("紧凑", "Compact"), ("标准", "Standard"), ("大号", "Large")].into_iter().enumerate() {
            menu = menu.child(crate::design::MenuItem::new(("tb-content-size", i)).label(crate::settings::tr(zh, en))
                .checked(v.content_size == i as u8).min_h(px(44.)).on_click(cx.listener(move |v, _, window, cx| {
                    let mut prefs = crate::settings::prefs();
                    prefs.table_content_size = i as u8;
                    if let Err(e) = crate::settings::save(&prefs) { log::warn!("Saving table content size: {e}"); }
                    v.content_size = i as u8;
                    v.close_popup(window, cx);
                    if let Some(s) = v.sel { v.sync(cx); v.reveal(s.head, cx); }
                })));
        }
        if v.state.read(cx).read_only { return menu.into_any_element(); }
        menu = menu.child(menu_rule());
    }
    menu.child(menu_item("tb-mm-export", "export", label("导出为 CSV"), false).map(|row| v.panel_control(row)).on_click(cx.listener(|v, _, window, cx| { v.close_popup(window, cx); keys::export_view(v, false, window, cx); })))
        .child(menu_item("tb-mm-md", if crate::FEI_NOTES { "export" } else { "copy" }, if crate::FEI_NOTES { crate::docmenu::export_format_label(true).to_owned() } else { label("复制为 Markdown 表格") }, false).map(|row| v.panel_control(row)).on_click(cx.listener(|v, _, window, cx| { v.close_popup(window, cx); if crate::FEI_NOTES { keys::export_view(v, true, window, cx); } else { keys::copy(v, true, cx); } })))
        .into_any_element()
}
