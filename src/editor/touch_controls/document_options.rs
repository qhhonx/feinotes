use super::*;
use crate::editor::{cover, emoji, emoji_picker::EmojiTarget, view::Menu};

impl Editor {
    pub(super) fn touch_option_title(&self) -> Option<&'static str> {
        if self.find.is_some() {
            return Some(tr("查找", "Find"));
        }
        match self.menu {
            Some(Menu::CoverEdit | Menu::CoverPick { .. }) => Some(tr("封面", "Cover")),
            Some(Menu::Emoji { .. }) => Some(tr("表情图标", "Emoji")),
            Some(Menu::OrderedNumber { .. }) => Some(tr("列表编号", "List numbering")),
            _ => None,
        }
    }

    pub(super) fn touch_options(&self, cx: &Context<Self>) -> Vec<AnyElement> {
        let mut out = Vec::new();
        let button = |key: &str, label: &str| {
            self.panel_button(key, label, None, false, true, &Value::Null, cx)
        };
        let row = || div().flex().flex_wrap().gap(px(4.));
        if let Some(f) = &self.find {
            let position = f.current.map_or(0, |i| i + 1);
            let search = Self::search_surface(self.find_field.clone())
                .child(Self::section_title(&format!("{position} / {}", f.matches.len())));
            out.push(div().w_full().flex().items_center().gap(px(4.))
                .child(div().min_w_0().flex_1().child(self.measured_control("find-input".into(),search)))
                .child(button("find/previous", tr("上一个","Previous")))
                .child(button("find/next", tr("下一个","Next"))).into_any_element());
            if !self.read_only {
                if f.replace {
                    out.push(div().w_full().flex().items_center().gap(px(4.))
                        .child(div().flex_1().min_w_0().child(Self::touch_field_surface(self.replace_field.clone())))
                        .child(button("find/one",tr("替换","Replace")))
                        .child(button("find/all",tr("全部替换","Replace all"))).into_any_element());
                } else {
                    out.push(button("find/replace", tr("替换","Replace")));
                }
            }
            return out;
        }
        match self.menu {
            Some(Menu::CoverEdit | Menu::CoverPick { .. }) => {
                out.push(
                    row()
                        .child(button("cover/upload", "上传图片"))
                        .child(button("cover/random", "随机"))
                        .when(self.core.doc.cover.is_some(), |r| {
                            r.child(button("cover/position", "调整位置"))
                                .child(button("cover/remove", "移除"))
                        })
                        .into_any_element(),
                );
                for (title, prefix, n) in cover::SERIES {
                    let mut thumbs = row();
                    for i in 1..=n {
                        let name = format!("{prefix}-{i}");
                        let thumb = img(SharedString::from(format!("covers/thumb/{name}.jpg")))
                            .size_full()
                            .object_fit(ObjectFit::Cover);
                        thumbs = thumbs.child(
                            div()
                                .id(SharedString::from(name.clone()))
                                .w(px(78.))
                                .h(px(48.))
                                .rounded_md()
                                .overflow_hidden()
                                .child(thumb)
                                .on_click(cx.listener(move |e, _, _, cx| {
                                    e.apply_preset(&name, cx);
                                    e.menu = None;
                                    cx.notify();
                                })),
                        );
                    }
                    out.push(Self::section_title(crate::settings::text(title)));
                    out.push(thumbs.into_any_element());
                }
            }
            Some(Menu::Emoji { target, .. }) => {
                out.push(
                    div()
                        .min_h(px(44.))
                        .child(self.emoji_field.clone())
                        .into_any_element(),
                );
                let q = self.emoji_query(cx);
                let mut items = if q.is_empty() {
                    emoji::frequent()
                } else {
                    emoji::search(&q)
                };
                if q.is_empty() {
                    let mut groups = row().child(button("page/", "最近"));
                    for (i, name) in emoji::CATEGORIES.iter().enumerate() {
                        groups = groups.child(button(&format!("page/emoji-{i}"), name));
                    }
                    out.push(groups.into_any_element());
                    if let Some(i) = self
                        .touch_controls
                        .page
                        .strip_prefix("emoji-")
                        .and_then(|s| s.parse().ok())
                        .filter(|&i: &usize| i < emoji::CATEGORIES.len())
                    {
                        items = emoji::category(i).iter().collect();
                    }
                }
                let mut choices = row();
                for e in items {
                    choices = choices.child(button(&format!("emoji/{}", e.id), e.char));
                }
                out.push(choices.into_any_element());
                if target == EmojiTarget::DocIcon {
                    out.push(button("emoji-remove", "移除图标"));
                }
            }
            Some(Menu::OrderedNumber { block, depth, .. }) => {
                if let Some((n, previous)) = self.core.ordered_number_options(block) {
                    out.push(
                        row()
                            .when(previous.is_some(), |r| {
                                r.child(button("number/continue", "续接编号"))
                            })
                            .child(button("number/restart", "从 1 开始"))
                            .into_any_element(),
                    );
                    out.push(self.panel_button(
                        "input/number/value",
                        "修改编号",
                        Some(super::super::core::ordered_marker(n, depth).trim_end_matches('.')),
                        false,
                        true,
                        &Value::Null,
                        cx,
                    ));
                }
            }
            _ => {}
        }
        out
    }

    pub(super) fn touch_option_action(
        &mut self,
        key: &str,
        value: Option<&str>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.find.is_some() && key.starts_with("find/") {
            match key {
                "find/next" | "find/previous" => self.step_find(key == "find/next", w, cx),
                "find/replace" if self.touch_edit_allowed(cx) => {
                    if let Some(f) = &mut self.find {
                        f.replace = !f.replace;
                    }
                }
                "find/one" if self.touch_edit_allowed(cx) => self.replace_one(w, cx),
                "find/all" if self.touch_edit_allowed(cx) => self.replace_all(w, cx),
                _ => {}
            }
            cx.notify();
            return true;
        }
        match (&self.menu, key) {
            (Some(Menu::Emoji { target, .. }), "emoji-remove")
                if *target == EmojiTarget::DocIcon =>
            {
                self.pick_doc_icon(None, cx);
                self.menu = None;
            }
            (Some(Menu::Emoji { target, .. }), k) if k.starts_with("emoji/") => {
                if let Some(item) = emoji::by_id(&k[6..]) {
                    self.pick_emoji(*target, item, true, w, cx);
                }
            }
            (Some(Menu::CoverEdit | Menu::CoverPick { .. }), "cover/upload") => {
                self.menu = None;
                self.upload_cover(w, cx);
            }
            (Some(Menu::CoverEdit | Menu::CoverPick { .. }), "cover/position") => {
                self.start_cover_drag(cx)
            }
            (Some(Menu::CoverEdit | Menu::CoverPick { .. }), "cover/remove") => {
                self.menu = None;
                self.set_cover(None, cx);
            }
            (Some(Menu::CoverEdit | Menu::CoverPick { .. }), "cover/random") => {
                self.menu = None;
                self.random_cover(cx);
            }
            (Some(Menu::OrderedNumber { block, depth, .. }), k) if k.starts_with("number/") => {
                let block = *block;
                let n = match k {
                    "number/continue" => {
                        self.core.ordered_number_options(block).and_then(|(_, v)| v)
                    }
                    "number/restart" => Some(1),
                    "number/value" => {
                        value.and_then(|s| super::super::numbering::parse_number(s, *depth))
                    }
                    _ => None,
                };
                if let Some(n) = n {
                    self.core
                        .set_ordered_number(block, n, k == "number/continue");
                    self.close_menu_focus(w, cx);
                    self.changed(w, cx);
                }
            }
            _ => return false,
        }
        cx.notify();
        true
    }
}
