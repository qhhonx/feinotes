mod cursors;
use cursors::CursorLine;
use std::collections::HashMap;
use gpui::{prelude::FluentBuilder, *};
use crate::block_authors::{Author, BlockAuthors, View};
use crate::design::{MenuItem, MenuLabel, Popover};
use crate::editor_theme::Theme;
use crate::model::{Block, BlockId, BlockKind};
use super::view::Editor;

struct Group {
    authors: Vec<Author>,
    insertion: bool,
}

#[derive(Clone, Copy)]
struct Rail {
    group: BlockId,
    last: bool,
}

struct Detail {
    group: BlockId,
    row: BlockId,
    filter: Option<String>,
    cursor: Option<CursorLine>,
}

#[derive(Default)]
pub(super) struct AuthorRail {
    generation: Option<u64>,
    rails: HashMap<BlockId, Rail>,
    groups: HashMap<BlockId, Group>,
    members: HashMap<BlockId, BlockId>,
    authors: Vec<Author>,
    detail: Option<Detail>,
}

fn include(authors: &mut Vec<Author>, author: &Author) {
    if !authors.iter().any(|current| current.id() == author.id()) { authors.push(author.clone()); }
}

fn collect(block: &Block, view: &View, authors: &mut Vec<Author>, members: &mut Vec<BlockId>) {
    members.push(block.id);
    match view.get(&block.id) {
        Some(BlockAuthors::Text(p)) if p.text == block.text.text => {
            for author in &p.authors { include(authors, author); }
        }
        Some(BlockAuthors::Insertion { kind, author }) if *kind == std::mem::discriminant(&block.kind) => {
            include(authors, author);
        }
        _ => {}
    }
    if block.folded { return; }
    for child in &block.children { collect(child, view, authors, members); }
    if let BlockKind::Table(table) = &block.kind {
        for (_, _, cell) in table.cells() {
            for child in &cell.blocks { collect(child, view, authors, members); }
        }
    }
}

impl AuthorRail {
    fn refresh(&mut self, generation: u64, blocks: &[Block], view: &View) {
        if self.generation == Some(generation) { return; }
        *self = Self { generation: Some(generation), ..Self::default() };
        let mut previous: Option<(BlockId, BlockId)> = None;
        for block in blocks {
            let mut authors = vec![];
            let mut members = vec![];
            collect(block, view, &mut authors, &mut members);
            let prose = block.kind.nests() && authors.len() == 1;
            let old = previous.take();
            if authors.is_empty() { continue; }
            let mut group = block.id;
            if prose && !matches!(block.kind, BlockKind::Heading { .. })
                && let Some((prior, id)) = old
                && self.groups[&id].authors[0].id() == authors[0].id() {
                group = id;
                self.rails.get_mut(&prior).unwrap().last = false;
            }
            if group == block.id {
                for author in &authors { include(&mut self.authors, author); }
                let insertion = !block.kind.has_text() && !block.kind.is_container()
                    && !matches!(block.kind, BlockKind::Table(_));
                self.groups.insert(group, Group { authors, insertion });
            }
            self.rails.insert(block.id, Rail { group, last: true });
            self.members.extend(members.into_iter().map(|id| (id, group)));
            if prose { previous = Some((block.id, group)); }
        }
    }

    pub(super) fn close_detail(&mut self) -> bool { self.detail.take().is_some() }

    pub(super) fn marks(&self, id: BlockId, paragraph: &crate::block_authors::Paragraph) -> Vec<(std::ops::Range<usize>, Hsla)> {
        let Some(detail) = &self.detail else { return vec![]; };
        if self.members.get(&id) != Some(&detail.group) { return vec![]; }
        paragraph.marks.iter().filter_map(|(range, index)| {
            let author = &paragraph.authors[*index];
            detail.filter.as_deref().is_none_or(|filter| filter == author.id())
                .then(|| (range.clone(), author.color()))
        }).collect()
    }
}

impl Editor {
    pub(super) fn refresh_author_rail(&mut self) {
        if let Some(view) = &self.block_authors {
            self.author_rail.refresh(self.core.generation, &self.core.doc.blocks, view);
        }
    }

    fn compact_author_rail(&self) -> bool { self.layout.ml < 54. }

    pub(super) fn author_margin(&self, root: BlockId, row: BlockId, first_row: bool, last_row: bool, gap: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.preview { return None; }
        let rail = self.author_rail.rails.get(&root)?;
        let group = self.author_rail.groups.get(&rail.group)?;
        let first = first_row && rail.group == root;
        let compact = self.compact_author_rail();
        let width = self.layout.ml.min(86.);
        let id = rail.group;
        let count = group.authors.len();
        let paint = if count == 1 { group.authors[0].color() } else { Theme::text_caption() };
        let selected = self.author_rail.detail.as_ref().is_some_and(|detail| detail.group == id);
        let label = if count == 1 {
            (!compact).then(|| group.authors[0].label())
        } else if compact {
            Some(count.to_string())
        } else {
            Some(crate::localized_format!("{} 位作者", "{} authors", count))
        };
        // Use the whole gutter for this row while keeping the stroke and label inset.
        Some(div().id(("author-rail", row.0)).absolute().left(px(-width)).w(px(width))
            .top_0().bottom_0()
            .cursor_pointer()
            .child(div().absolute().left_0().right(px(3.))
                .top(px(if first { gap } else { 0. })).bottom(px(if last_row && rail.last { 1. } else { 0. }))
                .flex().justify_end().items_start().pr(px(if compact { 5. } else { 7. }))
                .text_size(px(if compact { 10. } else { 11. })).line_height(px(16.)).text_color(paint)
                .child(div().absolute().right_0().top_0().bottom_0().w(px(2.)).bg(paint.opacity(if selected { 1. } else { 0.62 })))
                .when(first, |el| el.children(label.map(|s| div().min_w_0().truncate().child(s)))))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |ed, _, window, cx| {
                cx.stop_propagation();
                let was_open = ed.author_rail.detail.as_ref().is_some_and(|detail| detail.group == id && detail.cursor.is_none());
                ed.author_rail.detail = (!was_open).then_some(Detail { group: id, row, filter: None, cursor: None });
                crate::gpui_compat::focus(window, &ed.focus_handle(cx), cx);
                cx.notify();
            })).into_any_element())
    }

    /// The compact legend uses the title's existing bottom padding.
    pub(super) fn author_legend(&self) -> Option<Div> {
        if self.preview || !self.compact_author_rail() || self.author_rail.authors.is_empty() { return None; }
        let authors = &self.author_rail.authors;
        Some(div().absolute().bottom_0().left_0().right_0().h(px(16.)).flex().items_center()
            .gap(px(9.)).overflow_hidden().text_size(px(10.)).line_height(px(15.)).text_color(Theme::text_caption())
            .children(authors.iter().take(3).map(|author| div().flex().items_center().min_w_0().gap(px(4.))
                .child(div().flex_none().size(px(5.)).rounded_full().bg(author.color()))
                .child(div().min_w_0().truncate().child(author.label()))))
            .children((authors.len() > 3).then(|| format!("+{}", authors.len() - 3))))
    }

    pub(super) fn author_detail(&mut self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let detail = self.author_rail.detail.as_ref()?;
        let group = self.author_rail.groups.get(&detail.group);
        let line = detail.cursor.as_ref().and_then(|line| line.resolve(self));
        if group.is_none() && line.as_ref().is_none_or(|(_, _, people)| people.is_empty()) {
            self.author_rail.close_detail();
            return None;
        }
        let Some(bounds) = self.block_bounds.borrow().get(&detail.row).copied() else {
            self.author_rail.close_detail();
            return None;
        };
        let viewport = self.list.viewport_bounds();
        let (top, bottom) = line.as_ref().map_or((bounds.top(), bounds.bottom()), |(y, end, _)| (*y, *end));
        if bottom <= viewport.top() || top >= viewport.bottom() {
            self.author_rail.close_detail();
            return None;
        }
        let key = detail.group;
        let max_height = (viewport.size.height - px(16.)).clamp(px(70.), px(240.));
        let mut menu = Popover::new("author-detail").menu().w(px(168.)).max_h(max_height).overflow_y_scroll()
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        let mut height = px(8.);
        if let Some(group) = group {
            height += px(30. + 32. * group.authors.len() as f32);
            menu = menu.child(MenuLabel::new(if group.insertion { crate::settings::tr("插入者", "Inserted by") } else { crate::settings::tr("作者", "Authors") }));
            for (index, author) in group.authors.iter().enumerate() {
                let id = author.id().to_owned();
                let selected = detail.filter.as_deref() == Some(id.as_str());
                menu = menu.child(MenuItem::new(("author-detail-person", index)).label(author.label())
                    .leading(div().size(px(7.)).rounded_full().bg(author.color()))
                    .checked(selected)
                    .on_click(cx.listener(move |ed, _, _, cx| {
                        cx.stop_propagation();
                        if let Some(detail) = ed.author_rail.detail.as_mut().filter(|detail| detail.group == key) {
                            detail.filter = (detail.filter.as_deref() != Some(id.as_str())).then(|| id.clone());
                        }
                        cx.notify();
                    })));
            }
        }
        if let Some((_, _, people)) = line && !people.is_empty() {
            menu = menu.child(MenuLabel::new(crate::settings::tr("光标", "Cursors")));
            height += px(30. + 32. * people.len() as f32);
            for (index, person) in people.into_iter().enumerate() {
                let devices = person.devices.iter().map(|s| s.as_ref()).collect::<Vec<_>>().join(" / ");
                menu = menu.child(MenuItem::new(("cursor-detail-person", index)).label(person.label)
                    .leading(div().size(px(7.)).rounded_full().bg(person.color))
                    .when(!devices.is_empty(), |item| item.shortcut(devices)));
            }
        }
        let height = height.min(max_height);
        let lower = bottom.min(viewport.bottom()) + px(5.);
        let (y, anchor) = if lower + height < window.viewport_size().height {
            (lower, Anchor::TopLeft)
        } else {
            (top.max(viewport.top()) - px(5.), Anchor::BottomLeft)
        };
        let origin = self.content_origin.get();
        let x = if detail.cursor.is_some() { viewport.left() + px(self.layout.ml.min(16.)) }
            else { bounds.right() - px(168.) };
        let x = x.min(viewport.right() - px(176.)).max(viewport.left() + px(8.));
        Some(super::overlays::at(point(x - origin.x, y - origin.y), anchor, menu))
    }
}
