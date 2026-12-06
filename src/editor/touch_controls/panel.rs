use super::*;

impl Editor {
    pub(super) fn panel_button(
        &self,
        key: &str,
        title: &str,
        value: Option<&str>,
        checked: bool,
        enabled: bool,
        swatch: &Value,
        cx: &Context<Self>,
    ) -> AnyElement {
        let id = SharedString::from(format!("doc-control-{key}-{}", value.unwrap_or("")));
        let name = key.trim_start_matches("page/").trim_start_matches("format:");
        let slash = key.strip_prefix("slash/").or_else(||key.strip_prefix("slash:"))
            .and_then(|i| i.parse::<usize>().ok()).and_then(|i| menus::SLASH_ITEMS.get(i));
        let icon = match (name,value) {
            _ if key.starts_with("preview|") => Some("eye"),
            ("code-view",_) => None,
            ("find/previous",_) => Some("caret-up"), ("find/next",_) => Some("caret-down"),
            ("cell-colors",_)=>Some("palette"),
            ("alignment",Some("left"))=>Some("align-left"), ("alignment",Some("center"))=>Some("align-center"),
            ("alignment",Some("right"))=>Some("align-right"), ("folded",_) if checked =>Some("code-fold-right"),
            ("color",Some(_)) | ("whole",Some(_)) | ("select-cell"|"select-row"|"select-column"|"select-table",_) => None,
            _ if key.starts_with("input/") => None,
            _ => slash.map(|i|i.icon).or_else(||tool_icon(name)),
        };
        let mut b = Button::ghost(id)
            .selected(checked).when(checked,|b| b.bg(color::accent_tint()).border_1().border_color(color::control_fill()))
            .disabled(!enabled)
            .min_h(px(42.))
            .min_w(px(42.))
            .px(px(7.));
        if let Some(rgba) = swatch.as_array().filter(|c| c.len() >= 3) {
            let color = Rgba {
                r: rgba[0].as_f64().unwrap_or(0.) as f32,
                g: rgba[1].as_f64().unwrap_or(0.) as f32,
                b: rgba[2].as_f64().unwrap_or(0.) as f32,
                a: 1.,
            };
            b = b.child(div().size(px(22.)).rounded_md().bg(color));
        } else if let Some(label) = match name {
            "row-before" if self.touch_controls.page == "structure" => Some("上方"),
            "row-after" if self.touch_controls.page == "structure" => Some("下方"),
            "column-before" if self.touch_controls.page == "structure" => Some("左侧"),
            "column-after" if self.touch_controls.page == "structure" => Some("右侧"),
            "row-before" => Some("上插行"), "row-after" => Some("下插行"),
            "column-before" => Some("左插列"), "column-after" => Some("右插列"),
            "row-up" => Some("上移"), "row-down" => Some("下移"), "column-left" => Some("左移"), "column-right" => Some("右移"),
            "extend-right" => Some("右扩"), "extend-down" => Some("下扩"),
            "header-row" => Some("标题行"), "header-column" => Some("标题列"), "distribute" => Some("均宽"),
            "merge" => Some("合并"), "split" => Some("拆分"), "width-narrow" => Some("变窄"), "width-wide" => Some("变宽"),
            "delete-row" => Some("删行"), "delete-column" => Some("删列"), "delete-table" => Some("删表"),
            "column-first" | "column-last" | "equalize" | "fill" | "stroke" | "ink" |
            "random" | "reset" if self.touch_controls.route == "layout" => Some(title),
            "whole" if value.is_none() => Some(title),
            "open" => Some("预览"),
            "export" => Some(if cfg!(target_os="ios") {"分享"} else {"下载"}),
            _ => None,
        } {
            if let Some(icon) = icon { b = b.child(touch_icon(icon, 17.)); }
            b = b.label(label.to_owned()).tip(title,None);
        } else if let Some(icon) = icon {
            b = b.child(touch_icon(icon, 20.)).tip(title,None);
            if slash.is_some() && !self.slash_query().is_empty() { b = b.label(title.to_string()); }
        } else {
            b = b.label(title.to_string());
        }
        if key == "index-scope" || key == "color" && self.touch_controls.request.as_ref().is_some_and(|r| r["kind"] == "countdown") {
            b = b.w_full().min_w_0();
        }
        if key.starts_with("input/") {
            b = b.when(!matches!(key,"input/width"|"input/height"|"input/days"|"input/minutes"|"input/hours"|"input/seconds"),|b|b.w_full()).bg(color::field()).border_1().border_color(color::input());
        }
        let key = key.to_string();
        let value = value.map(str::to_string);
        self.measured_control(
            format!("panel/{key}/{}", value.as_deref().unwrap_or("")),
            b.on_mouse_down(
                MouseButton::Left,
                cx.listener(move |e, _, w, cx| {
                    w.prevent_default();
                    cx.stop_propagation();
                    if enabled {
                        e.touch_activate(&key, value.as_deref(), w, cx);
                    }
                }),
            ),
        )
    }

    pub(super) fn touch_index(&mut self, r: &Value, w: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let files = r["index_attachments"] == true;
        let input = if let Some((field,_)) = self.touch_controls.inputs.get("index-query") {
            field.clone()
        } else {
            let field = cx.new(|cx| {
                let mut field = TextField::new(tr("搜索名称或类型","Search name or type"),cx);
                field.set_text(str_at(r,"index_query"),cx);
                field
            });
            let sub = cx.subscribe_in(&field,w,|_,_,ev:&crate::input::TextFieldEvent,_,cx| {
                if matches!(ev,crate::input::TextFieldEvent::Changed) { cx.notify(); }
            });
            self.touch_controls.inputs.insert("index-query".into(),(field.clone(),sub));
            field
        };
        let query = input.read(cx).text.trim().to_lowercase();
        let mut scope = div().w_full().flex().rounded_lg().bg(color::secondary());
        for (label,value,selected) in [(tr("全部","All"),"all",!files),(tr("附件","Attachments"),"files",files)] {
            scope = scope.child(div().flex_1().min_w_0().child(self.panel_button("index-scope",label,Some(value),selected,true,&Value::Null,cx)));
        }
        let mut rows = div().id("touch-index-list").w_full().min_h_0().overflow_y_scroll();
        let mut count = 0;
        for item in array(&r["sections"]).iter().flat_map(|s| array(&s["actions"])) {
            let key = str_at(item,"key");
            let title = str_at(item,"title");
            let kind = key.split(':').next().unwrap_or("");
            let file = matches!(kind,"file-preview" | "image");
            if key == "empty" || files && !file || !title.to_lowercase().contains(&query) { continue; }
            let icon = match kind {
                "image"=>"image", "file-preview"=>"paperclip", "board"=>"board", "countdown"=>"timer",
                "reminder"=>"alarm-clock","equation"=>"sigma","button"=>"button","code"=>"code",
                "table"|"database"=>"table","columns"=>"columns-2","quote"=>"quote","callout"=>"callout",
                "divider"=>"divider","subpages"=>"list-tree","document-link"=>"link",_=>"file-text",
            };
            let command=key.to_owned();
            let locate=div().id(SharedString::from(format!("index-item-{key}"))).flex_1().min_w_0().h(px(46.))
                .flex().items_center().px(px(8.)).gap(px(10.)).child(touch_icon(icon,18.))
                .child(div().flex_1().min_w_0().truncate().child(title.to_owned()))
                .child(touch_icon("chevron-right",14.)).on_click(cx.listener(move |ed,_,w,cx| {
                    cx.stop_propagation(); ed.touch_activate(&command,None,w,cx);
                }));
            let mut row=div().w_full().flex().items_center().border_b_1().border_color(color::border())
                .child(locate);
            if file {
                row=row.child(self.panel_button(&format!("preview|{key}"),tr("预览","Preview"),None,false,true,&Value::Null,cx));
            }
            rows=rows.child(row);
            count+=1;
        }
        if count == 0 { rows=rows.child(Self::section_title(tr("没有匹配的对象","No matching objects"))); }
        vec![scope.into_any_element(), self.measured_control("index-query".into(), Self::search_surface(input)),rows.into_any_element()]
    }

    pub(super) fn search_surface(input: Entity<TextField>) -> Div {
        div().w_full().h(px(44.)).min_w_0().flex().items_center().gap(px(8.)).px(px(10.))
            .bg(color::field()).border_1().border_color(color::input()).rounded_lg()
            .child(touch_icon("search",17.)).child(input)
    }

    pub(super) fn panel_groups(&self, r: &Value, cx: &Context<Self>) -> Vec<AnyElement> {
        if self.touch_controls.route == "insert" {
            return self.insert_controls(r,cx);
        }
        if self.touch_controls.route == "block" && self.touch_controls.page.is_empty() && r["compact"] != true {
            let find = |id:&str| array(&r["sections"]).iter().flat_map(|s|array(&s["actions"])).find(|a|a["key"]==id);
            let mut rows = Vec::new();
            for keys in [&["add-below","convert","direct","range"][..], &["up","down","indent","outdent","left","center","right"], &["colors","cut","copy","delete"]] {
                let mut row = div().w_full().flex().items_center().justify_between();
                for key in keys {
                    if let Some(a)=find(key) {
                        let cmd=a["submenu"].as_str().map(|s|format!("page/{s}")).unwrap_or_else(||key.to_string());
                        row=row.child(self.panel_button(&cmd,str_at(a,"title"),None,a["checked"]==true,a["enabled"]!=false,&a["swatch"],cx));
                    }
                }
                rows.push(row.into_any_element());
            }
            if let Some(a)=find("paste-after").filter(|a|a["enabled"]==true) {
                rows.push(self.panel_button("paste-after",str_at(a,"title"),None,false,true,&Value::Null,cx));
            }
            return rows;
        }
        let mut out = vec![];
        let page = self.touch_controls.page.as_str();
        for section in array(&r["sections"]) {
            let id = str_at(section, "key");
            let visible = if page.is_empty() {
                !section["hidden"].as_bool().unwrap_or(false)
            } else {
                id == page
            };
            if !visible {continue;}
            let mut group = div().w_full().flex().flex_wrap().items_center().gap(px(3.))
                .when(page.is_empty(),|g|g.justify_between());
            for action in array(&section["actions"]) {
                let key = str_at(action, "key");
                if self.touch_controls.route == "layout" && key == "whole" { continue; }
                let title = str_at(action, "title");
                let key = action["submenu"]
                    .as_str()
                    .map(|v| format!("page/{v}"))
                    .unwrap_or_else(|| key.to_string());
                let control = self.panel_button(
                    &key,
                    title,
                    None,
                    action["checked"] == true,
                    action["enabled"] != false,
                    &action["swatch"],
                    cx,
                );
                group = if self.touch_controls.route == "layout" && page.is_empty() {
                    group.child(div().flex_1().min_w_0().flex().justify_center().child(control))
                } else {group.child(control)};
            }
            if !matches!(self.touch_controls.route.as_str(),"insert"|"block") && !str_at(section, "title").is_empty() {
                out.push(Self::section_title(str_at(section, "title")));
            }
            out.push(group.into_any_element());
        }
        out
    }

    fn insert_controls(&self, r: &Value, cx: &Context<Self>) -> Vec<AnyElement> {
        let actions: Vec<_> = array(&r["sections"])
            .iter()
            .flat_map(|s| array(&s["actions"]))
            .collect();
        let mut top = div()
            .w_full()
            .flex()
            .items_center()
            .justify_between()
            .rounded_lg()
            .bg(color::secondary());
        for key in ["photos", "image", "file", "table", "link", "divider"] {
            if let Some(a) = actions.iter().find(|a| a["key"] == key) {
                top = top.child(self.panel_button(
                    key,
                    str_at(a, "title"),
                    None,
                    false,
                    a["enabled"] != false,
                    &Value::Null,
                    cx,
                ));
            }
        }
        let mut grid = div().w_full().flex().flex_col().gap(px(2.));
        let tiles = [
            ("quote", "引用", "quote"),
            ("callout", "高亮块", "callout"),
            ("code", "代码块", "code"),
            ("equation", "公式", "sigma"),
            ("reminder", "日期提醒", "alarm-clock"),
            ("countdown", "倒计时", "timer"),
            ("button", "文内按钮", "button"),
            ("columns", "分栏", "columns-2"),
            ("board", "画板", "board"),
            ("database", "数据表", "table"),
            ("subpages", "子页面列表", "list-tree"),
            ("bullet", "项目列表", "list"),
            ("ordered", "编号列表", "list-ordered"),
            ("todo", "待办列表", "list-todo"),
            ("heading1", "标题", "heading"),
        ];
        for line in tiles.chunks(5) {
            let mut row = div().w_full().flex();
            for &(kind, title, icon) in line {
                let action = actions
                    .iter()
                    .find(|a| a["panel_kind"] == kind || a["key"] == kind);
                let command = action.map(|a| str_at(a, "key")).unwrap_or(kind).to_owned();
                let enabled = action.is_some_and(|a| a["enabled"] != false);
                let content = div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(3.))
                    .child(touch_icon(icon, 20.))
                    .child(div().text_size(px(12.)).child(title));
                let tile = Button::ghost(SharedString::from(format!("insert-tile-{kind}")))
                    .w_full()
                    .h(px(53.))
                    .disabled(!enabled)
                    .child(content)
                    .on_click(cx.listener(move |ed, _, w, cx| {
                        cx.stop_propagation();
                        if enabled {
                            ed.touch_activate(&command, None, w, cx);
                        }
                    }));
                row = row.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(self.measured_control(format!("insert-tile/{kind}"), tile)),
                );
            }
            grid = grid.child(row);
        }
        vec![top.into_any_element(), grid.into_any_element()]
    }

    pub(super) fn format_groups(&self, r: &Value, cx: &Context<Self>) -> Vec<AnyElement> {
        if !matches!(self.touch_controls.page.as_str(),""|"cell-format") {
            return self.panel_groups(r, cx);
        }
        let sections = array(&r["sections"]);
        let cell = self.touch_controls.route=="table";
        let find = |key:&str| sections.iter().flat_map(|s|array(&s["actions"])).find(|a|a["key"]==key || cell && a["key"]==format!("format:{key}"));
        let mut rows = Vec::new();
        let groups: &[(&str,&[&str],&[&str])] = &[
            ("heading",&["text","heading1","heading2","heading3","heading4","heading5","heading6","heading7","heading8","heading9","dash"], &["quote","callout","code"]),
            ("inline",&["bold","italic","underline","strike","link","inline-code"], &["text-colors","text-highlights"]),
            ("paragraph",&["bullet","ordered","todo","outdent","indent"], &["align-left","align-center","align-right"]),
        ];
        for &(id, scrolling, pinned) in groups {
            let buttons = |keys:&[&str]| keys.iter().filter_map(|&key| {
                let a = find(key)?;
                let command = a["submenu"].as_str().map(|p|format!("page/{p}")).unwrap_or_else(||str_at(a,"key").into());
                let title = if let Some(level) = key.strip_prefix("heading") { format!("H{level}") } else { str_at(a,"title").to_string() };
                Some(self.panel_button(&command,&title,None,a["checked"]==true || a["mixed"]==true,a["enabled"]!=false,&a["swatch"],cx))
            }).collect::<Vec<_>>();
            rows.push(div().flex().items_center().gap(px(6.)).child(div().id(id).flex().flex_1().min_w_0().overflow_x_scroll()
                .items_center().children(buttons(scrolling))).child(div().flex().flex_none().rounded_lg().bg(color::secondary()).children(buttons(pinned))).into_any_element());
        }
        rows
    }

    pub(super) fn table_groups(&self, r: &Value, cx: &Context<Self>) -> Vec<AnyElement> {
        let groups = array(&r["sections"]);
        let actions = |key: &str| {
            groups
                .iter()
                .flat_map(|s| array(&s["actions"]))
                .find(|a| a["key"] == key)
        };
        let page = self.touch_controls.page.as_str();
        if page == "cell-format" { return self.format_groups(r,cx); }
        if !matches!(page,""|"structure"|"cell-style") { return self.panel_groups(r,cx); }
        let mut rows = vec![];
        if page.is_empty() {
            let mut scopes=div().w_full().flex().justify_between().rounded_lg().bg(color::secondary());
            let mut scope="select-cell";
            for (key,title) in [("select-cell","格"),("select-row","行"),("select-column","列"),("select-table","整表")] {
                if actions(key).is_some_and(|a|a["checked"]==true) {scope=key;}
                scopes=scopes.child(self.panel_button(key,title,None,actions(key).is_some_and(|a|a["checked"]==true),true,&Value::Null,cx));
            }
            rows.push(scopes.into_any_element());
            let commands:&[&str]=match scope {
                "select-row"=> &["row-before","row-after","row-up","row-down","delete-row"],
                "select-column"=> &["column-before","column-after","column-left","column-right","delete-column"],
                "select-table"=> &["header-row","header-column","distribute","delete-table"],
                _=> &["row-after","column-after","extend-right","extend-down","merge","split"],
            };
            let mut quick=div().flex().flex_wrap().w_full().justify_between();
            for &key in commands {
                if let Some(a)=actions(key) {
                    if matches!(key,"merge"|"split") && a["enabled"]==false {continue;}
                    quick=quick.child(self.panel_button(key,str_at(a,"title"),None,a["checked"]==true,a["enabled"]!=false,&Value::Null,cx));
                }
            }
            rows.push(quick.into_any_element());
            rows.push(div().w_full().flex().justify_between().bg(color::secondary()).rounded_lg()
                .children([("cell-format","格式"),("cell-style","单元格样式"),("structure","结构")].map(|(key,title)|
                    self.panel_button(&format!("page/{key}"),title,None,false,true,&Value::Null,cx))).into_any_element());
            return rows;
        }
        let selections: &[(&str, &[&str])] = match page {
            "structure" => &[
                (
                    "插入",
                    &["row-before", "row-after", "column-before", "column-after"],
                ),
                (
                    "移动",
                    &["row-up", "row-down", "column-left", "column-right"],
                ),
                ("样式", &["header-row","header-column","distribute"]),
                ("合并", &["merge","split"]),
                ("列宽", &["width-narrow", "width-wide"]),
                ("删除", &["delete-row", "delete-column", "delete-table"]),
            ],
            "cell-style" => &[
                ("颜色", &["text-colors", "background-palette"]),
                (
                    "水平",
                    &[
                        "format:align-left",
                        "format:align-center",
                        "format:align-right",
                    ],
                ),
                (
                    "垂直",
                    &["vertical-top", "vertical-middle", "vertical-bottom"],
                ),

            ],
            _ => &[
                (
                    "操作范围",
                    &["select-cell", "select-row", "select-column", "select-table"],
                ),
                ("选择", &["extend-right", "extend-down", "edit-cell"]),
                ("单元格", &["merge", "split"]),
                ("整表", &["header-row", "header-column", "distribute"]),
            ],
        };
        for (label, keys) in selections {
            let mut row = div().flex().flex_wrap().gap(px(3.));
            for &key in *keys {
                if let Some(a) = actions(key) {
                    let k = a["submenu"]
                        .as_str()
                        .map(|p| format!("page/{p}"))
                        .unwrap_or_else(|| key.into());
                    row = row.child(self.panel_button(
                        &k,
                        str_at(a, "title"),
                        None,
                        a["checked"] == true,
                        a["enabled"] != false,
                        &a["swatch"],
                        cx,
                    ));
                }
            }
            rows.push(div().flex().items_center().gap(px(8.)).child(div().w(px(48.)).child(Self::section_title(label))).child(row.flex_1().min_w_0()).into_any_element());
        }
        rows
    }

    pub(super) fn section_title(title: &str) -> AnyElement {
        div()
            .pt(px(5.))
            .text_size(px(13.))
            .text_color(color::muted_foreground())
            .child(title.to_string())
            .into_any_element()
    }

    pub(super) fn calendar_controls(
        &self,
        key: &str,
        ms: i64,
        whole: bool,
        cx: &Context<Self>,
    ) -> AnyElement {
        use crate::editor::{
            countdown::from_days,
            reminder::{DAY, day_of, day_start},
        };
        let (year, month, day) = from_days(day_of(ms));
        let mins = (ms - day_start(ms)).div_euclid(60000);
        let label = if whole {
            format!("{year:04}-{month:02}-{day:02}")
        } else {
            format!(
                "{year:04}-{month:02}-{day:02}  {:02}:{:02}",
                mins / 60,
                mins % 60
            )
        };
        let page = format!("date/{key}/");
        let mut box_ = div().flex().flex_col().gap(px(3.));
        let Some(cursor) = self
            .touch_controls
            .page
            .strip_prefix(&page)
            .and_then(|v| v.parse::<i64>().ok())
        else {
            return box_
                .child(self.panel_button(
                    &format!("page/{page}{}", 12 * year + month as i64 - 1),
                    &label,
                    None,
                    false,
                    true,
                    &Value::Null,
                    cx,
                ))
                .into_any_element();
        };
        let y = cursor.div_euclid(12);
        let m = cursor.rem_euclid(12) as u32 + 1;
        let nav = div()
            .flex()
            .items_center()
            .justify_between()
            .child(self.panel_button(
                &format!("page/{page}{}", cursor - 1),
                "‹",
                None,
                false,
                true,
                &Value::Null,
                cx,
            ))
            .child(format!("{y} / {m:02}"))
            .child(self.panel_button(
                &format!("page/{page}{}", cursor + 1),
                "›",
                None,
                false,
                true,
                &Value::Null,
                cx,
            ));
        box_ = box_.w_full().child(nav);
        let mut weekdays = div().w_full().flex();
        for label in [tr("日","Su"),tr("一","Mo"),tr("二","Tu"),tr("三","We"),tr("四","Th"),tr("五","Fr"),tr("六","Sa")] {
            weekdays = weekdays.child(div().flex_1().flex().justify_center().child(Self::section_title(label)));
        }
        box_ = box_.child(weekdays);
        let start =
            (day_of(crate::time::local_to_unix(y, m, 1, 12, 0) * 1000) + 4).rem_euclid(7) as u32;
        let days = crate::time::days_in_month(y, m) as u32;
        for week in 0..(start + days).div_ceil(7) {
            let mut row = div().flex().w_full();
            for col in 0..7 {
                let cell = week * 7 + col;
                let mut slot = div().flex_1().min_w_0().flex().justify_center();
                if cell >= start && cell < start + days {
                    let d = cell - start + 1;
                    let value = (crate::time::local_to_unix(
                        y,
                        m,
                        d,
                        (mins / 60) as u32,
                        (mins % 60) as u32,
                    ) * 1000)
                        .to_string();
                    slot = slot.child(self.panel_button(
                        key,
                        &d.to_string(),
                        Some(&value),
                        (y, m, d) == (year, month, day),
                        true,
                        &Value::Null,
                        cx,
                    ));
                }
                row = row.child(slot);
            }
            box_ = box_.child(row);
        }
        if !whole {
            let mut time = div().w_full().flex().items_center().justify_between().child(format!(
                "{:02}:{:02}",
                mins / 60,
                mins % 60
            ));
            for (title, step) in [("−1 时", -60), ("−1 分", -1), ("+1 分", 1), ("+1 时", 60)]
            {
                let next = day_start(ms) + (mins + step).rem_euclid(DAY / 60000) * 60000;
                time = time.child(self.panel_button(
                    key,
                    title,
                    Some(&next.to_string()),
                    false,
                    true,
                    &Value::Null,
                    cx,
                ));
            }
            box_ = box_.child(time);
        }
        box_.into_any_element()
    }

    pub(super) fn crop_pointer(
        &mut self,
        phase: TouchPhase,
        p: Point<Pixels>,
        b: Bounds<Pixels>,
        rect: [f32; 4],
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if phase == TouchPhase::Started {
            if self.touch_controls.crop_gesture.is_some() {
                return;
            }
            let local = p - b.origin;
            let left = b.size.width * rect[0];
            let right = b.size.width * rect[2];
            let top = b.size.height * rect[1];
            let bottom = b.size.height * rect[3];
            let reach = px(22.);
            if local.x < left - reach
                || local.x > right + reach
                || local.y < top - reach
                || local.y > bottom + reach
            {
                return;
            }
            let edge = |v: Pixels, lo: Pixels, hi: Pixels| {
                if (v - lo).abs().min((v - hi).abs()) > reach {
                    0
                } else if (v - lo).abs() <= (v - hi).abs() {
                    -1
                } else {
                    1
                }
            };
            self.touch_controls.crop_gesture = Some(CropGesture {
                start: p,
                original: rect,
                horizontal: edge(local.x, left, right),
                vertical: edge(local.y, top, bottom),
            });
        } else if let Some(drag) = self.touch_controls.crop_gesture {
            let [mut l, mut t, mut r, mut bot] = drag.original;
            let delta = p - drag.start;
            let width = f32::from(b.size.width).max(1.);
            let height = f32::from(b.size.height).max(1.);
            let dx = f32::from(delta.x) / width;
            let dy = f32::from(delta.y) / height;
            let min_w = (90. / width).min(r - l);
            let min_h = (90. / height).min(bot - t);
            if drag.horizontal == 0 && drag.vertical == 0 {
                let x = dx.clamp(-l, 1. - r);
                let y = dy.clamp(-t, 1. - bot);
                l += x;
                r += x;
                t += y;
                bot += y;
            } else {
                match drag.horizontal {
                    -1 => l = (l + dx).clamp(0., (r - min_w).max(0.)),
                    1 => r = (r + dx).clamp((l + min_w).min(1.), 1.),
                    _ => {}
                }
                match drag.vertical {
                    -1 => t = (t + dy).clamp(0., (bot - min_h).max(0.)),
                    1 => bot = (bot + dy).clamp((t + min_h).min(1.), 1.),
                    _ => {}
                }
            }
            self.update_touch_crop(
                if phase == TouchPhase::Cancelled {
                    drag.original
                } else {
                    [l, t, r, bot]
                },
                cx,
            );
            if matches!(phase, TouchPhase::Ended | TouchPhase::Cancelled) {
                self.touch_controls.crop_gesture = None;
            }
        } else {
            return;
        }
        w.prevent_default();
        cx.stop_propagation();
    }

    pub(super) fn crop_preview(&self, f: &Value, cx: &Context<Self>) -> AnyElement {
        let rect = self.touch_crop_rect().unwrap_or([0., 0., 1., 1.]);
        let aspect = (f["aspect"].as_f64().unwrap_or(1.) as f32).max(0.01);
        let viewport = self.list.viewport_bounds().size;
        let available = f32::from(viewport.width).min(556.) - 60.;
        let max_height = (f32::from(viewport.height) * 0.48 - 72.).clamp(44., 230.);
        let width = (max_height * aspect).min(available.max(1.));
        let height = width / aspect;
        let image = crate::editor::image::picture(
            std::path::Path::new(str_at(f, "path")),
            width.max(height),
        )
        .size_full()
        .object_fit(ObjectFit::Fill);
        let [l, t, r, b] = [
            width * rect[0],
            height * rect[1],
            width * rect[2],
            height * rect[3],
        ];
        let mut preview = div().relative().w(px(width)).h(px(height)).child(image);
        for (x, y, w, h) in [
            (0., 0., width, t),
            (0., b, width, height - b),
            (0., t, l, b - t),
            (r, t, width - r, b - t),
        ] {
            preview = preview.child(
                div()
                    .absolute()
                    .left(px(x))
                    .top(px(y))
                    .w(px(w))
                    .h(px(h))
                    .bg(color::overlay()),
            );
        }
        preview = preview.child(
            div()
                .absolute()
                .left(px(l))
                .top(px(t))
                .w(px(r - l))
                .h(px(b - t))
                .border_1()
                .border_color(gpui::white()),
        );
        for (x, y, w, h) in [
            (l, t, 10., 10.),
            (r, t, 10., 10.),
            (l, b, 10., 10.),
            (r, b, 10., 10.),
            (l, (t + b) / 2., 5., 18.),
            (r, (t + b) / 2., 5., 18.),
            ((l + r) / 2., t, 18., 5.),
            ((l + r) / 2., b, 18., 5.),
        ] {
            preview = preview.child(
                div()
                    .absolute()
                    .left(px(x - w / 2.))
                    .top(px(y - h / 2.))
                    .w(px(w))
                    .h(px(h))
                    .rounded_sm()
                    .bg(gpui::white())
                    .border_1()
                    .border_color(color::border()),
            );
        }
        let events = Self::field_drag(cx, move |ed, phase, p, bounds, w, cx| {
            let photo = Bounds::new(
                bounds.origin + point(px(10.), px(10.)),
                size(px(width), px(height)),
            );
            ed.crop_pointer(phase, p, photo, rect, w, cx)
        });
        let frame = div()
            .relative()
            .p(px(10.))
            .child(self.measured_control("crop-preview".into(), preview))
            .child(events);
        div()
            .w_full()
            .flex()
            .justify_center()
            .child(frame)
            .into_any_element()
    }

    fn field_drag(
        cx: &Context<Self>,
        handle: impl Fn(
            &mut Self,
            TouchPhase,
            Point<Pixels>,
            Bounds<Pixels>,
            &mut Window,
            &mut Context<Self>,
        ) + Clone
        + 'static,
    ) -> AnyElement {
        let ed = cx.weak_entity();
        canvas(
            |b, w, _| (b, w.insert_hitbox(b, HitboxBehavior::Normal)),
            move |_, (b, _hit), w, _| {
                let ed2 = ed.clone();
                let callback = handle.clone();
                w.on_mouse_event(move |ev: &TouchDragEvent, phase, w, cx| {
                    if phase.bubble() && (ev.phase != TouchPhase::Started || b.contains(&ev.start_position)) {
                        let _ =
                            ed2.update(cx, |e, cx| callback(e, ev.phase, if ev.phase==TouchPhase::Started {ev.start_position} else {ev.position}, b, w, cx));
                    }
                });
                let ed2 = ed.clone();
                let callback = handle.clone();
                w.on_mouse_event(move |ev: &MouseDownEvent, phase, w, cx| {
                    if phase.bubble() && ev.button == MouseButton::Left && b.contains(&ev.position)
                    {
                        let _ = ed2.update(cx, |e, cx| {
                            callback(e, TouchPhase::Started, ev.position, b, w, cx)
                        });
                    }
                });
                let ed2 = ed.clone();
                let callback = handle.clone();
                w.on_mouse_event(move |ev: &MouseMoveEvent, phase, w, cx| {
                    if phase.bubble() && ev.pressed_button == Some(MouseButton::Left) {
                        let _ = ed2.update(cx, |e, cx| {
                            callback(e, TouchPhase::Moved, ev.position, b, w, cx)
                        });
                    }
                });
                let ed2 = ed.clone();
                let callback = handle.clone();
                w.on_mouse_event(move |ev: &MouseUpEvent, phase, w, cx| {
                    if phase.bubble() && ev.button == MouseButton::Left {
                        let _ = ed2.update(cx, |e, cx| {
                            callback(e, TouchPhase::Ended, ev.position, b, w, cx)
                        });
                    }
                });
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .into_any_element()
    }

    fn range_field(&self, f: &Value, cx: &Context<Self>) -> AnyElement {
        let key = str_at(f, "key").to_owned();
        let n = str_at(f, "value").parse::<f32>().unwrap_or_default();
        let min = f["minimum"].as_f64().unwrap_or(0.) as f32;
        let max = (f["maximum"].as_f64().unwrap_or(100.) as f32).max(min + 1.);
        let fraction = ((n - min) / (max - min)).clamp(0., 1.);
        let area = f32::from(self.list.viewport_bounds().size.width);
        let file = self.touch_controls.request.as_ref().is_some_and(|r|r["kind"]=="file-preview");
        let width = if file { (area/2.-116.).clamp(46.,95.) } else { (area-215.).clamp(72.,180.) };
        let thumb = 18.;
        let accent = color::control_fill();
        let input = self.panel_button(
            &format!("input/{key}"),
            &n.round().to_string(),
            Some(str_at(f, "value")),
            false,
            true,
            &Value::Null,
            cx,
        );
        let track = div()
            .relative()
            .w(px(width))
            .h(px(44.))
            .flex()
            .items_center()
            .child(
                div()
                    .w_full()
                    .h(px(4.))
                    .rounded_full()
                    .bg(color::muted())
                    .child(div().w(relative(fraction)).h_full().bg(accent)),
            )
            .child(
                div()
                    .absolute()
                    .left(px(fraction * (width - thumb)))
                    .top(px(13.))
                    .size(px(thumb))
                    .rounded_full()
                    .border_1()
                    .border_color(color::border())
                    .bg(color::popover()),
            );
        let name = format!("slider/{key}");
        let events = Self::field_drag(cx, move |ed, phase, p, b, w, cx| {
            if phase == TouchPhase::Started && b.contains(&p) {
                ed.touch_controls.slider = Some(key.clone());
            }
            if ed.touch_controls.slider.as_deref() != Some(key.as_str()) {
                return;
            }
            if phase == TouchPhase::Ended || phase == TouchPhase::Cancelled {
                ed.touch_controls.slider = None;
                ed.touch_panel_action("object", "resize-end", None, w, cx);
            } else {
                let ratio = ((f32::from(p.x - b.left()) - thumb / 2.)
                    / (f32::from(b.size.width) - thumb).max(1.))
                .clamp(0., 1.);
                ed.touch_panel_action(
                    "object",
                    &key,
                    Some(&(min + ratio * (max - min)).round().to_string()),
                    w,
                    cx,
                );
            }
            w.prevent_default();
            cx.stop_propagation();
            cx.notify();
        });
        div()
            .flex()
            .items_center()
            .gap(px(4.))
            .child(input)
            .child(self.measured_control(name, track.child(events)))
            .into_any_element()
    }
    pub(super) fn object_fields(&self, r: &Value, cx: &Context<Self>) -> Vec<AnyElement> {
        let fields = array(&r["fields"]);
        let kind = str_at(r,"kind");
        let groups: &[&[&str]] = match kind {
            "image" => &[&["caption","alignment"],&["width","reset-size","crop","reset"]],
            "file-preview" => &[&["view","alignment"],&["width","height","reset"],&["open","export"]],
            "code" => &[&["caption","language"],&["code-view","wrap","folded","copy"]],
            "button" => &[&["text"],&["action","color"],&["url"]],
            "reminder" => &[&["whole","when"],&["notify","advance","permission"]],
            "countdown" => &[&["mode","notify"],&["days","hours","minutes","seconds"],&["end"],&["color"]],
            _ => &[],
        };
        let mut out = Vec::new();
        let mut compose = |fs:Vec<&Value>| {
            let mut row = div().w_full().flex().flex_wrap().items_center().justify_between().gap(px(4.));
            let mut visible = false;
            let fs_units=fs.first().is_some_and(|f|f["key"]=="days");
            for f in fs {
                let key = str_at(f,"key");
                let page = &self.touch_controls.page;
                if !page.is_empty() && page != key && !page.starts_with(&format!("date/{key}/")) { continue; }
                visible = true;
                let control = self.object_field(f,kind,cx);
                if kind == "code" && matches!(key,"wrap"|"folded"|"copy") {
                    row = row.child(div().flex_1().min_w_0().flex().justify_center().child(control));
                } else {
                    row = row.child(control);
                }
            }
            if visible && kind=="countdown" && fs_units {
                let current = |id:&str| fields.iter().find(|f| f["key"]==id).and_then(|f|str_at(f,"value").parse::<u32>().ok()).unwrap_or(0);
                let mut presets=div().flex().items_center();
                for m in [5,15,30] { presets=presets.child(self.panel_button(&format!("preset/{m}"),&format!("{m}分"),None,
                    current("days")==0 && current("hours")==0 && current("minutes")==m && current("seconds")==0,true,&Value::Null,cx)); }
                row=row.child(presets);
            }
            if visible { out.push(row.into_any_element()); }
        };
        for group in groups {
            compose(group.iter().filter_map(|key|fields.iter().find(|f|f["key"]==*key)).collect());
        }
        for f in fields {
            if !groups.iter().any(|g|g.contains(&str_at(f,"key"))) {compose(vec![f]);}
        }
        out
    }

    pub(super) fn touch_field_surface(input: Entity<TextField>) -> Div {
        div().h(px(44.)).min_w_0().w_full().px(px(8.)).flex().items_center()
            .border_1().border_color(color::input()).bg(color::field()).rounded_lg().child(input)
    }

    fn object_field(&self, f:&Value, object:&str, cx:&Context<Self>) -> AnyElement {
        let (key,title,val) = (str_at(f,"key"),str_at(f,"title"),str_at(f,"value"));
        let enabled = f["enabled"] != false;
        let button = |key:&str,t:&str,v:Option<&str>,on:bool|self.panel_button(key,t,v,on,enabled,&Value::Null,cx);
        let field_key = format!("input/{key}");
        let edit = || {
            let full = matches!(key,"source"|"text"|"url");
            let unit = matches!(key,"days"|"hours"|"minutes"|"seconds");
            let available = f32::from(self.list.viewport_bounds().size.width);
            let width = if unit {46.} else if full {(available-50.).min(490.)} else {(available-208.).clamp(96.,260.)};
            let mut box_ = div().w(px(width)).min_w_0().overflow_hidden();
            if let Some((input,_))=self.touch_controls.inputs.get(key) {
                let height=if key=="source" {80.} else {44.};
                box_=box_.child(self.measured_control(format!("object-field/{key}"),Self::touch_field_surface(input.clone()).h(px(height))));
            } else {
                box_=box_.child(button(&field_key,if val.is_empty(){title}else{val},Some(val),false));
            }
            box_.into_any_element()
        };
        match str_at(f,"kind") {
            "image-crop" => self.crop_preview(f,cx),
            "date" => self.calendar_controls(key,val.parse().unwrap_or(0),f["date_mode"]=="date",cx),
            "number" => div().flex().flex_col().items_center().child(edit()).child(Self::section_title(title)).into_any_element(),
            "slider" => div().flex().items_center().gap(px(3.)).child(Self::section_title(title)).child(self.range_field(f,cx)).into_any_element(),
            "toggle" => button(key,title,Some(if val=="true" {"false"}else{"true"}),val=="true"),
            "action" => button(key,title,None,false),
            "info" => div().child(val.to_string()).into_any_element(),
            "choice" => {
                let options=array(&f["options"]);
                if self.touch_controls.page!=key && (key=="language" || options.len()>8 || key=="color" && object=="button" || key=="advance") {
                    let current=options.iter().find(|o|o["value"]==val);
                    let swatch=current.map(|o|&o["swatch"]).unwrap_or(&Value::Null);
                    return self.panel_button(&format!("page/{key}"),current.map(|o|str_at(o,"title")).unwrap_or(val),None,false,enabled,swatch,cx);
                }
                let palette = object == "countdown" && key == "color";
                let mut rail=div().flex().items_center().flex_wrap().rounded_lg().bg(color::secondary()).when(palette,|r|r.w_full());
                for opt in options {
                    let v=str_at(opt,"value");
                    let label=match (key,v) {("mode","duration")=>"时长",("mode","date")=>"日期",_=>str_at(opt,"title")};
                    let control=self.panel_button(key,label,Some(v),v==val,enabled,&opt["swatch"],cx);
                    rail=if palette { rail.child(div().flex_1().min_w_0().child(control)) } else { rail.child(control) };
                }
                rail.into_any_element()
            }
            _ => edit(),
        }
    }
}
