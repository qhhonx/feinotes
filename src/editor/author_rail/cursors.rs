//! Resolve presence against the actual wrapped text rows before drawing a margin target.
use super::*;
use crate::editor::core::Pos;
use super::super::text::TextLayout;
#[cfg(any(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync")))]
use std::rc::Rc;

#[derive(Clone)]
pub(super) struct CursorLine {
    anchor: Pos,
    #[cfg(any(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync")))]
    texts: Rc<[BlockId]>,
}

pub(super) struct CursorPerson {
    pub label: SharedString,
    pub color: Hsla,
    pub devices: Vec<SharedString>,
    #[cfg(any(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync")))]
    member: u64,
}

fn line_at(layout: &TextLayout, pos: Pos) -> Option<(Pos, Pixels, Pixels)> {
    let row = layout.rows.get(layout.row_index_for_caret(pos.offset, false))?;
    let top = layout.bounds.top() + row.y + row.base_dy;
    Some((Pos::new(pos.block, row.range.start), top, top + layout.line_height))
}

impl CursorLine {
    pub(super) fn resolve(&self, ed: &Editor) -> Option<(Pixels, Pixels, Vec<CursorPerson>)> {
        let cache = ed.cache.borrow();
        let (_, top, bottom) = line_at(cache.get(&self.anchor.block)?, self.anchor)?;
        #[cfg(not(any(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync"))))]
        let people = Vec::new();
        #[cfg(any(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync")))]
        let mut people = Vec::<CursorPerson>::new();
        #[cfg(any(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync")))]
        for remote in &ed.remote_selections {
            let pos = remote.selection.head;
            if !self.texts.contains(&pos.block) { continue; }
            let Some((_, y, end)) = cache.get(&pos.block).and_then(|l| line_at(l, pos)) else { continue };
            let center = (y + end) / 2.;
            if center < top || center >= bottom { continue; }
            #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
            let (member, name, color) = (remote.collaborator.member, remote.collaborator.name.clone(), remote.collaborator.color());
            #[cfg(all(target_family = "wasm", feature = "web-sync"))]
            let (member, name, color) = (remote.alias as u64, (!remote.name.is_empty()).then(|| remote.name.clone()), crate::browser_sync::online_color(remote.alias));
            if let Some(existing) = people.iter_mut().find(|p| p.member == member) {
                if name.is_some() && let Some(d) = &remote.device && !existing.devices.contains(d) {
                    existing.devices.push(d.clone());
                }
            } else {
                let label = name.clone().or_else(|| remote.device.clone())
                    .unwrap_or_else(|| crate::settings::tr("其他设备", "Other device").into());
                people.push(CursorPerson { label, color, member,
                    devices: remote.device.iter().filter(|_| name.is_some()).cloned().collect() });
            }
        }
        Some((top, bottom, people))
    }
}

#[cfg(any(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync")))]
impl Editor {
    pub(in crate::editor) fn cursor_margin(&self, (root, row): (BlockId, BlockId), texts: Vec<BlockId>, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.preview || texts.is_empty() { return None; }
        let heads: Vec<_> = self.remote_selections.iter().map(|r| r.selection.head).filter(|p| texts.contains(&p.block)).collect();
        if heads.is_empty() { return None; }
        let texts: Rc<[BlockId]> = texts.into();
        let editor = cx.weak_entity();
        let author_group = self.author_rail.rails.get(&root).map(|rail| rail.group);
        // Author names can be tapped across the full margin in reading mode.
        // In edit mode the outside lane belongs to the block grip and fold arrow.
        let extent = if self.read_only || author_group.is_some() { 86. } else { 20. };
        // A shared rail includes the author's transparent inset next to the text.
        let right_inset = px(if author_group.is_some() { 0. } else { 3. });
        let width = (px(self.layout.ml.min(extent)) - right_inset).max(px(1.));
        Some(canvas(move |bounds, window, cx| {
            let mut elements = Vec::new();
            let Some(entity) = editor.upgrade() else { return elements; };
            let ed = entity.read(cx);
            let mut lines: Vec<_> = {
                let cache = ed.cache.borrow();
                heads.iter().filter_map(|p| line_at(cache.get(&p.block)?, *p)).collect()
            };
            lines.sort_by_key(|(_, top, _)| *top);
            let mut edge = bounds.top();
            for (anchor, y, end) in lines {
                if (y + end) / 2. < edge { continue; }
                let top = y.max(edge);
                let height = end.min(bounds.bottom()) - top;
                if height <= px(0.) { continue; }
                edge = top + height;
                let line = CursorLine { anchor, texts: texts.clone() };
                let group = author_group.unwrap_or(root);
                let ed = entity.read(cx);
                let mut target = div().id(SharedString::from(format!("cursor-margin-{}-{}", anchor.block.0, anchor.offset)))
                    .relative().w(width).h(height).cursor_pointer();
                // The author's original label, colour and count stay visible under this shared target.
                if author_group.is_none() && let Some((_, _, people)) = line.resolve(ed) {
                    let rail_h = height.min(px(20.));
                    let mut stripe = div().absolute().right_0().top((height-rail_h)/2.).w(px(2.)).h(rail_h).flex().flex_col();
                    for p in people { stripe = stripe.child(div().flex_1().w_full().bg(p.color)); }
                    target = target.child(stripe);
                }
                let target_editor = editor.clone();
                let mut target = target.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        let _ = target_editor.update(cx, |ed, cx| {
                            let opened = ed.author_rail.detail.as_ref().is_some_and(|d| d.row == row && d.cursor.as_ref().is_some_and(|l| l.anchor == anchor));
                            ed.author_rail.detail = (!opened).then(|| Detail { group, row, filter: None, cursor: Some(line.clone()) });
                            crate::gpui_compat::focus(window, &ed.focus_handle(cx), cx);
                            cx.notify();
                        });
                    }).into_any_element();
                target.prepaint_as_root(point(bounds.left(), top), size(width, height).into(), window, cx);
                elements.push(target);
            }
            elements
        }, |_, elements, window, cx| {
            for mut element in elements { element.paint(window, cx); }
        }).absolute().left(-width-right_inset).top_0().bottom_0().w(width).into_any_element())
    }
}
