//! What a cell shows, by field type: tags, people, stars, a progress bar,
//! link chips, plain text. `value_view` is the still picture (cards, 记录详情
//! reuse it); `content` adds what can be clicked in the grid itself.

use super::style::*;
use super::*;
use crate::ui::ui_text;

/// `s` on one line: each line break (`\r\n`, `\n`, `\r`, U+2028/9) a space, as a one-line row shows a
/// cell typed with ⇧⏎ (#840: a single-line layout given the `\n` drew its lines over one another).
pub(crate) fn one_line(s: &str) -> String {
    if !s.contains(['\n', '\r', '\u{2028}', '\u{2029}']) { return s.to_string() }
    s.replace("\r\n", "\n").replace(['\n', '\r', '\u{2028}', '\u{2029}'], " ")
}

/// One line of text that ends in an ellipsis, or (in a tall row) wraps.
fn text_line(s: String, color: Hsla, wrap: bool) -> Div {
    if wrap { div().w_full().text_color(color).line_height(px(20.)).overflow_hidden().child(SharedString::from(s)) }
    // the in-place editor's line height (`TextField`: 20), so typing and the finished cell put the text at the same place
    else { div().w_full().text_color(color).line_height(px(20.)).overflow_hidden().whitespace_nowrap().text_ellipsis().child(ui_text(one_line(&s)).strut()) }
}

/// A value as shown, without anything to click. `wrap`: there is room for more than one line.
pub(crate) fn value_view(base: &Base, f: &Field, v: &Value, wrap: bool) -> AnyElement {
    let chips = || div().w_full().flex().items_center().gap(px(4.)).overflow_hidden().when(wrap, |d| d.flex_wrap().gap_y(px(4.)));
    match v {
        Value::Empty => div().into_any_element(),
        Value::Error(e) => text_line(e.clone(), Theme::danger(), false).into_any_element(),
        Value::Bool(b) => div().w_full().flex().justify_center().child(checkbox(*b)).into_any_element(),
        Value::Select(ids) => chips().children(ids.iter().filter_map(|id| f.option(*id)).map(|o| if f.ty == FieldType::Person { person(&o.name, o.color).into_any_element() } else { tag(&o.name, o.color).into_any_element() })).into_any_element(),
        Value::Links(ids) => {
            let other = f.opts.link_table.and_then(|t| base.table(t));
            chips().children(ids.iter().map(|id| {
                let title = other.and_then(|t| t.record(*id).map(|r| t.title(r))).unwrap_or_default();
                link_chip(&if title.is_empty() { crate::settings::text("未命名记录").to_string() } else { one_line(&title) })
            })).into_any_element()
        }
        Value::Files(fs) => chips().children(fs.iter().map(|a| div().flex_none().h(px(22.)).max_w(px(160.)).px(px(6.)).rounded(px(4.)).border_1().border_color(line()).flex().items_center().gap(px(4.))
            .child(icon("paperclip", 12., Theme::text_caption()))
            .child(div().text_size(px(12.)).overflow_hidden().whitespace_nowrap().text_ellipsis().child(ui_text(a.name.clone()))))).into_any_element(),
        Value::Number(n) if f.ty == FieldType::Rating => div().flex().items_center().gap(px(2.)).children((1..=f.stars()).map(|s| icon("star", 15., if (s as f64) <= *n { star() } else { crate::design::color::border() }))).into_any_element(),
        Value::Number(n) if f.ty == FieldType::Progress => div().w_full().flex().items_center().gap(px(8.))
            .child(div().flex_1().min_w(px(20.)).h(px(6.)).rounded(px(3.)).bg(crate::design::color::muted()).child(div().h_full().rounded(px(3.)).bg(Theme::primary()).w(relative(n.clamp(0., 1.) as f32))))
            .child(div().flex_none().text_color(Theme::text()).child(field::format_number(*n, f))).into_any_element(),
        Value::Number(n) => div().w_full().flex().justify_end().text_color(Theme::text()).line_height(px(20.)).whitespace_nowrap().child(ui_text(field::format_number(*n, f)).strut().end()).into_any_element(),
        Value::Text(s) if f.ty == FieldType::Url || f.ty == FieldType::Email => text_line(s.clone(), Theme::link(), false).into_any_element(),
        Value::Text(s) => text_line(s.clone(), Theme::text(), wrap).into_any_element(),
        Value::Date(_) | Value::List(_) => text_line(field::display_in(base, f, v), Theme::text(), wrap).into_any_element(),
    }
}

pub(super) fn rating_star(on: bool, size: f32) -> Div {
    div().text_size(px(size)).line_height(px(size + 2.)).text_color(if on { star() } else { Theme::text_caption() })
        .child(if on { "★" } else { "☆" })
}

/// A grid cell's content: `value_view`, with the checkbox and the stars taking clicks.
pub(crate) fn content(v: &TableView, base: &Base, _t: &Table, f: &Field, r: &Record, row_h: f32, cx: &Context<TableView>) -> AnyElement {
    let val = r.get(f.id);
    let cell: CellId = (r.id, f.id);
    let direct = v.touch_grid() && v.touch_mode == TouchMode::Browse && (v.popup.is_none() || v.docked_picker());
    match f.ty {
        FieldType::Checkbox if v.touch_grid() => div().w_full().flex().justify_center()
            .child(div().id(("tb-touch-check", (cell.0 as usize) << 12 | cell.1 as usize)).size(px(v.touch_height(44.))).flex().items_center().justify_center()
                .when(cfg!(feature = "mobile-qa") && v.order.get(&r.id) == Some(&0), |d| d.relative().child(v.anchor("qa-grid-check")))
                .child(checkbox(matches!(val, Value::Bool(true))))
                .when(direct, |d| d.on_click(cx.listener(move |v, _, window, cx| {
                    cx.stop_propagation();
                    v.open_touch_cell(cell, window, cx);
                    v.toggle_check(cell, cx);
                })))).into_any_element(),
        FieldType::Checkbox => div().w_full().flex().justify_center().child(div().id(("tb-chk", r.id as usize)).cursor_pointer().p(px(4.)).child(checkbox(matches!(val, Value::Bool(true))))
            .on_mouse_down(MouseButton::Left, cx.listener(move |v, _, window, cx| {
                cx.stop_propagation();
                v.commit_edit(true, window, cx);
                v.sel = Some(Sel { anchor: cell, head: cell });
                v.toggle_check(cell, cx);
            }))).into_any_element(),
        FieldType::Rating if v.touch_grid() && !direct => value_view(base, f, val, false),
        FieldType::Rating => {
            let n = val.as_number().unwrap_or(0.);
            div().group("tb-stars").flex().items_center().when(!direct, |d| d.gap(px(2.))).children((1..=f.stars()).map(|s| {
                let on = (s as f64) <= n;
                div().id(("tb-star", (r.id as usize) << 4 | s as usize)).cursor_pointer().when(!on && !v.touch_grid(), |d| d.invisible().group_hover("tb-row", |s| s.visible()))
                    .when(direct, |d| d.flex_1().min_w_0().max_w(px(26. * v.touch_scale())).h(px(v.touch_height(44.))).flex().justify_center().items_center())
                    .when(cfg!(feature = "mobile-qa") && direct && v.order.get(&r.id) == Some(&0), |d| d.relative().child(v.anchor(format!("qa-grid-star-{s}"))))
                    .child(if direct { rating_star(on, 18. * v.touch_scale()).into_any_element() } else { icon("star", 15., if on { star() } else { crate::design::color::border() }).into_any_element() })
                    .on_click(cx.listener(move |v, _, window, cx| {
                        cx.stop_propagation();
                        if direct { v.open_touch_cell(cell, window, cx); } else { v.commit_edit(true, window, cx); }
                        v.sel = Some(Sel { anchor: cell, head: cell });
                        let tid = v.table;
                        // the same star again clears it
                        v.edit(cx, |d| d.set_cells(tid, vec![(cell.0, cell.1, if s as f64 == n { Value::Empty } else { Value::Number(s as f64) })]));
                    }))
            })).into_any_element()
        }
        FieldType::Note => match val { Value::Text(href) => notes::cell_view(v, href), _ => div().into_any_element() },
        _ => value_view(base, f, val, row_h > v.grid_row_height(RowHeight::Medium)),
    }
}

#[cfg(test)]
mod tests {
    use super::one_line;

    // #840: a one-line row's text goes to a single-line layout, which draws each line of a `\n` over the last
    #[test]
    fn a_one_line_cell_has_no_line_breaks() {
        assert_eq!(one_line("123\n你好啊你好啊"), "123 你好啊你好啊");
        assert_eq!(one_line("a\r\nb\rc\u{2028}d\u{2029}e"), "a b c d e");
        assert_eq!(one_line("\n\n"), "  ");
        assert_eq!(one_line("plain"), "plain");
        for s in ["x\ny", "x\r\ny", "x\ry"] { assert!(!one_line(s).contains(['\n', '\r'])) }
    }
}
