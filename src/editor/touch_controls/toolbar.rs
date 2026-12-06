use super::*;

impl Editor {
    pub(super) fn touch_row_button(
        &self,
        key: &str,
        title: &str,
        selected: bool,
        cx: &Context<Self>,
    ) -> AnyElement {
        let id = SharedString::from(format!("document-touch-{key}"));
        let object = self.mobile_context_object().and_then(|o|self.mobile_object_shortcut_state(&o)).unwrap_or_default();
        let selected = selected || match key {
            "wrap-code" => object["code_wrap"] == true,
            "fold-code" => object["code_folded"] == true,
            _ => key.strip_prefix("timer-").and_then(|s|s.parse::<u64>().ok()).is_some_and(|n| object["duration_minutes"] == n)
        };
        let mut b = Button::ghost(id)
            .h(px(42.))
            .min_w(px(if key.starts_with("timer-") {64.} else {44.}))
            .px(px(6.))
            .selected(selected).when(selected, |b| b.bg(color::accent_tint()).border_1().border_color(color::control_fill()))
            .disabled(key == "undo" && !self.core.can_undo())
            .tip(title, None);
        let icon = match key {
            "code-view" => Some(if object["code_source"] == true { "flowchart" } else { "code" }),
            "callout-properties" => Some("ellipsis"),
            "fold-code" if selected => Some("code-fold-right"),
            "slash-back" => Some("chevron-left"),
            "container" => self.mobile_enclosing_container().as_deref().and_then(|s|match s.split(':').next()? {
                "columns"=>Some("columns-2"),"quote"=>Some("quote"),"database"=>Some("table"),"divider"=>Some("divider"),"subpages"=>Some("list-tree"),_=>Some("callout")}),
            _ => tool_icon(key),
        };
        if key == "callout-emoji" {
            b = b.child(div().text_size(px(20.)).child(self.enclosing_callout_emoji().unwrap_or_default().to_owned()));
        } else if let Some(icon) = icon {
            b = b.child(touch_icon(icon, 21.));
        } else {
            b = b.child(div().text_size(px(if key == "format" {20.} else {15.})).child(title.to_string()));
        }
        let key = key.to_string();
        self.measured_control(
            key.clone(),
            b.on_mouse_down(
                MouseButton::Left,
                cx.listener(move |e, _, w, cx| {
                    cx.stop_propagation();
                    w.prevent_default();
                    e.touch_command(&key, w, cx);
                }),
            ),
        )
    }

    pub(super) fn touch_grip(
        &self,
        origin: Point<Pixels>,
        visible: Bounds<Pixels>,
        width: Pixels,
        cx: &Context<Self>,
    ) -> AnyElement {
        let editor = cx.weak_entity();
        let events = canvas(
            |b, w, _| (b,w.insert_hitbox(b, HitboxBehavior::Normal)),
            move |_, (bounds,_hit), w, _| {
                let e = editor.clone();
                w.on_mouse_event(move |ev: &TouchDragEvent, phase, w, cx| {
                    if !phase.bubble() {
                        return;
                    }
                    let _ = e.update(cx, |ed, cx| {
                        if ev.phase == TouchPhase::Started {
                            if !bounds.contains(&ev.start_position) {
                                return;
                            }
                            ed.touch_controls.settle = None;
                            ed.touch_controls.grip_drag = Some((ev.start_position, origin, false));
                            w.prevent_default();
                        }
                        if ed.touch_controls.grip_drag.is_some() {
                            ed.touch_grip_move(ev.position, ev.phase, visible, width, cx);
                            cx.stop_propagation();
                        }
                    });
                });
                let e = editor.clone();
                w.on_mouse_event(move |ev: &MouseMoveEvent, phase, _, cx| {
                    if phase.bubble() && ev.pressed_button == Some(MouseButton::Left) {
                        let _ = e.update(cx, |ed, cx| {
                            ed.touch_grip_move(ev.position, TouchPhase::Moved, visible, width, cx)
                        });
                    }
                });
                let e = editor.clone();
                w.on_mouse_event(move |ev: &MouseUpEvent, phase, _, cx| {
                    if phase.bubble() && ev.button == MouseButton::Left {
                        let _ = e.update(cx, |ed, cx| {
                            ed.touch_grip_move(ev.position, TouchPhase::Ended, visible, width, cx)
                        });
                    }
                });
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        let button = Button::ghost("touch-grip")
            .child(crate::editor_ui::icon("grip-vertical",20.,color::muted_foreground()))
            .w(px(if self.touch_controls.folded {34.} else {30.}))
            .h(px(if self.touch_controls.folded {34.} else {44.}))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |ed, ev: &MouseDownEvent, w, cx| {
                    w.prevent_default();
                    cx.stop_propagation();
                    ed.touch_controls.grip_drag = Some((ev.position, origin, false));
                }),
            );
        self.measured_control("grip".into(), div().relative().child(button).child(events))
    }

    pub(super) fn touch_grip_move(
        &mut self,
        pos: Point<Pixels>,
        phase: TouchPhase,
        area: Bounds<Pixels>,
        width: Pixels,
        cx: &mut Context<Self>,
    ) {
        let c = &mut self.touch_controls;
        let Some((start, origin, moved)) = c.grip_drag else {
            return;
        };
        let delta = pos - start;
        let moved = moved || delta.x.abs() + delta.y.abs() > px(6.);
        let size = width;
        let p = point(
            (origin.x + delta.x).clamp(area.left(), (area.right() - size).max(area.left())),
            (origin.y + delta.y).clamp(
                area.top() + px(48.),
                area.bottom().max(area.top() + px(48.)),
            ),
        );
        match phase {
            TouchPhase::Moved if moved => {
                c.grip_position = Some(p);
                c.grip_drag = Some((start, origin, true));
            }
            TouchPhase::Ended => {
                if moved {
                    let right = delta.x >= px(16.) && p.x + width >= area.right() - px(18.);
                    let left = delta.x <= px(-16.) && p.x <= area.left() + px(18.);
                    let fraction = (f32::from(p.x - area.left() - px(6.)) / f32::from((area.size.width-width-px(12.)).max(px(1.)))).clamp(0.,1.);
                    let x = if c.folded { if pos.x>=area.center().x {1.} else {0.} } else if right {1.} else if left {0.} else {fraction};
                    let ratio = (f32::from(p.y - area.top() - px(50.))
                        / f32::from((area.size.height - px(56.)).max(px(1.))))
                    .clamp(0., 1.);
                    c.dock = Some((x, ratio));
                    c.folded |= left || right;
                } else if c.folded {
                    c.folded = false;
                } else {
                    c.dock = None;
                }
                c.settle = Some((web_time::Instant::now(),c.grip_position.unwrap_or(origin),width));
                c.grip_drag = None;
                c.grip_position = None;
            }
            TouchPhase::Cancelled => {
                c.grip_drag = None;
                c.grip_position = None;
            }
            _ => return,
        }
        cx.notify();
    }

    pub(super) fn quick_actions(&self) -> Vec<(&'static str,&'static str)> {
        let obj = self.mobile_context_object().unwrap_or_default();
        let kind = obj.split(':').next().unwrap_or("");
        let image = self.active_image(true).is_some();
        let cell = self.touch_cell();
        let range =
            self.mobile_block_picking || self.core.block_sel.is_some_and(|s| s.anchor != s.head);
        let selection = !self.core.sel.is_collapsed();
        let mut actions: Vec<(&str, &str)> = Vec::new();
        if self.read_only {
            actions.extend([("index", "文内索引"), ("search", "查找")]);
        } else if !self.touch_controls.engaged
            && !selection
            && !image
            && kind.is_empty()
            && !cell
            && self.core.block_sel.is_none()
            && !self.touch_controls.insert_row
        {
            actions.extend([
                ("todo", "待办列表"),
                ("insert", "插入"),
                ("index", "文内索引"),
                ("search", "查找"),
            ]);
        } else if self.touch_controls.insert_row {
            actions.extend([
                ("back", "返回"),
                ("quick-table", "表格"),
                ("quick-task", "待办"),
                ("quick-image", "图片"),
                ("quick-file", "附件"),
                ("quick-link", "链接"),
                ("quick-code", "代码块"),
                ("insert-all", "全部插入"),
            ]);
        } else if self.touch_controls.format_row {
            actions.push(("back", "返回"));
            if !selection {
                actions.extend([
                    ("text", "正文"),
                    ("heading1", "一级标题"),
                    ("heading2", "二级标题"),
                    ("heading3", "三级标题"),
                ]);
            } else {
                actions.extend([
                    ("bold", "粗体"),
                    ("italic", "斜体"),
                    ("underline", "下划线"),
                    ("strike", "删除线"),
                    ("link", "链接"),
                ]);
            }
            actions.push(("more", "完整格式"));
        } else if range {
            actions.extend([
                ("range-up", "↑"),
                ("range-down", "↓"),
                ("properties", "块操作"),
                ("range-done", "完成"),
            ]);
        } else if cell {
            actions.extend([
                ("insert-table-row", "添加行"),
                ("insert-table-column", "添加列"),
                ("format", "Aa"),
                ("block", "选择整块"),
                ("properties", "表格操作"),
            ]);
        } else if image || !kind.is_empty() || self.core.block_sel.is_some() {
            if image {
                #[cfg(target_os = "ios")]
                if self.can_crop_mobile_image() {
                    actions.push(("crop", "裁剪"));
                }
                #[cfg(not(target_os = "ios"))]
                actions.push(("crop", "裁剪"));
            } else {
                match kind {
                    "countdown" => actions.extend([
                        ("timer-5", "5 分钟"),
                        ("timer-15", "15 分钟"),
                        ("timer-30", "30 分钟"),
                    ]),
                    "code" => {
                        actions.push(("code-language","选择代码语言"));
                        if let Some(source) = self.mobile_object_shortcut_state(&obj).and_then(|v|v["code_source"].as_bool()) {
                            actions.push(("code-view",if source {"显示图表"} else {"显示源码"}));
                        }
                        actions.extend([("copy-code","复制代码"),("wrap-code","自动换行")]);
                    }
                    "file-preview" => {
                        actions.extend([("open-preview", "打开附件"), ("export-file", if cfg!(target_os="ios") {"分享附件"} else {"下载附件"})])
                    }
                    "board" => actions.push(("edit-board", "编辑画板")),
                    _ => {}
                }
            }
            actions.extend([("block", "选择整块"), ("properties", "属性")]);
        } else {
            actions.push(("format", "Aa"));
            if selection {
                actions.extend([
                    ("bold", "粗体"),
                    ("italic", "斜体"),
                    ("underline", "下划线"),
                    ("strike", "删除线"),
                    ("link", "链接"),
                ]);
            } else {
                actions.push(("select-word", "选择文字"));
            }
            if self.mobile_existing_link().is_some() {
                actions.retain(|(key,_)| *key!="link");
                actions.splice(0..0,[("edit-link","编辑链接"),("open-linked-page","打开链接")]);
            }
            if self.enclosing_callout_emoji().is_some() {
                actions.insert(1, ("callout-emoji","更换表情"));
            } else if self.mobile_enclosing_container().is_some() {
                actions.insert(1, ("container", "容器属性"));
            }
            if selection { actions.extend([("insert","插入"),("block","块操作")]); } else { actions.extend([("block","块操作"),("insert","插入")]); }
            if self.enclosing_callout_emoji().is_some() { actions.push(("callout-properties","高亮块属性")); }
        }
        actions
    }

    pub(super) fn touch_quick_row(
        &self,
        width: Pixels,
        expanded: Pixels,
        visible: Bounds<Pixels>,
        origin: Point<Pixels>,
        mut actions: Vec<(&str,&str)>,
        cx: &Context<Self>,
    ) -> AnyElement {
        let state = self.inline_format_state().unwrap_or_default();
        let active = array(&state["active"]);
        let folded = self.touch_controls.folded;
        let progress = ((f32::from(width) - 36.) / (f32::from(expanded) - 36.).max(1.)).clamp(0., 1.);
        let mut row = div()
            .id("document-touch-quickbar")
            .occlude()
            .flex()
            .items_center()
            .rounded_full()
            .border_1()
            .border_color(color::border())
            .bg(color::popover())
            .px(px(3. * progress))
            .h(px(36. + 12. * progress))
            .overflow_hidden().w(width)
            .child(self.touch_grip(origin, visible, width, cx));
        if !folded || self.touch_controls.settle.is_some() && width>px(36.5) {
            let mut commands=div().flex().items_center().flex_none().w((expanded-px(36.)).max(px(1.)));
            let fixed = actions
                .last()
                .copied()
                .filter(|(k, _)| matches!(*k, "more" | "properties" | "callout-properties" | "insert-all" | "range-done"));
            if fixed.is_some() {
                actions.pop();
            }
            let middle = div()
                .id("document-touch-shortcuts")
                .flex_1()
                .min_w_0()
                .overflow_x_scroll()
                .flex()
                .items_center()
                .children(actions.into_iter().map(|(key, title)| {
                    self.touch_row_button(
                        key,
                        title,
                        active.iter().any(|v| v.as_str() == Some(key)),
                        cx,
                    )
                }));
            commands = commands.child(middle).when_some(fixed, |r, (k, t)| {
                r.child(self.touch_row_button(k, t, false, cx))
            });
            if !self.read_only {
                commands = commands
                    .child(self.touch_row_button("undo", "撤销", false, cx))
                    .child(self.touch_row_button("keyboard", "键盘", false, cx));
            }
            row = row.child(commands);
        }
        row.into_any_element()
    }
}
