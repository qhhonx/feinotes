//! Native forms adapt the shared inline-object editors without changing persistence.
use super::{core::Pos,format_mobile::{SelectionStamp,control,group},view::{Editor,Menu}};
use crate::{model::{BlockId,BlockKind,InlineKind},settings::tr};
use gpui::*;
use serde_json::{Value,json};

pub(super) fn field(key: &str, title: &str, kind: &str, value: &str) -> Value { json!({"key":key,"title":title,"kind":kind,"value":value}) }
pub(super) fn date_millis(value: &str) -> Option<i64> { value.parse().ok().filter(|v|(-62_135_596_800_000..=253_402_300_799_999).contains(v)) }
pub(super) fn date_field(key: &str, title: &str, value: i64, whole: bool) -> Value {
    let offset = crate::time::local_offset();
    let title = format!("{title} (GMT{}{hours:02}:{minutes:02})",if offset < 0 { "-" } else { "+" },hours=offset.abs()/3600,minutes=offset.abs()%3600/60);
    let mut field = field(key,&title,"date",&value.to_string());
    field["offset"] = json!(offset);
    field["date_mode"] = json!(if whole { "date" } else { "dateAndTime" });
    field
}
pub(super) fn dismiss_form() { unsafe { fei_ios_dismiss_object_form(); } }

fn container_info(kind: &BlockKind) -> Option<(&'static str,&'static str)> {
    Some(match kind {
        BlockKind::Callout { .. } => ("callout", tr("高亮块","Callout")),
        BlockKind::Grid => ("columns", tr("分栏","Columns")),
        BlockKind::Quote => ("quote", tr("引用","Quote")),
        BlockKind::Divider => ("divider", tr("分隔线","Divider")),
        BlockKind::SubPageList => ("subpages", tr("子页面列表","Subpage list")),
        BlockKind::DataTable(_) => ("database", tr("数据表","Database")),
        _ => return None
    })
}

impl Editor {
    pub(crate) fn mobile_enclosing_container(&self) -> Option<String> {
        if self.read_only || self.core.cell_sel.is_some() { return None }
        let mut id = self.core.block_sel.map_or(self.core.sel.head.block,|s|s.head);
        loop {
            if let Some((kind,_)) = container_info(self.core.kind_of(id)?) { return Some(format!("{kind}:{}:0",id.0)) }
            id = self.core.parent_of(id)?.id;
        }
    }

    pub(crate) fn callout_emoji_picker_open(&self) -> bool {
        matches!(self.menu, Some(super::view::Menu::Emoji { target: super::emoji_picker::EmojiTarget::Callout(_), .. }))
    }

    pub(super) fn enclosing_callout_id(&self) -> Option<BlockId> {
        let key = self.mobile_enclosing_container()?;
        key.strip_prefix("callout:")?.split(':').next()?.parse().ok().map(BlockId)
    }

    pub(crate) fn enclosing_callout_emoji(&self) -> Option<&str> {
        match self.core.kind_of(self.enclosing_callout_id()?) {
            Some(BlockKind::Callout { emoji, .. }) => Some(emoji.as_str()),
            _ => None,
        }
    }

    pub(super) fn open_callout_emoji(&mut self, block: BlockId, window: &mut Window, cx: &mut Context<Self>) {
        if self.read_only || self.composing() || !crate::cloud_sync::shared::can_edit_in(&self.library_root,cx) { return; }
        self.invalidate_table_controls();
        self.toggle_emoji_picker(super::emoji_picker::EmojiTarget::Callout(block), window, cx);
    }

    /// Drafts leave the persisted body, selection, redo stack and typed slash untouched.
    /// The existing selection stamp must still match when their command arrives.
    pub(super) fn start_mobile_object_insert(&mut self, kind: super::menus::SlashKind, action: crate::model::ButtonAction, after: Option<BlockId>, window: &mut Window, cx: &mut Context<Self>) {
        use super::core::{ObjectInsertTarget, Selection};
        let caret = self.core.sel.head;
        let target = if let Some(block) = after {
            ObjectInsertTarget::After(block)
        } else if let Some(slash) = self.slash.as_ref() {
            ObjectInsertTarget::Replace(Selection { anchor: Pos::new(slash.block,slash.trigger), head: Pos::new(slash.block,caret.offset.max(slash.start)) })
        } else {
            match self.menu {
                Some(Menu::Block { block, sub: Some(super::view::BlockSub::Add(_)) }) => ObjectInsertTarget::After(block),
                Some(Menu::Add { block,.. }) => ObjectInsertTarget::At(Pos::new(block,0)),
                _ => ObjectInsertTarget::Selection,
            }
        };
        self.slash = None;
        self.hover = None;
        self.menu = None;
        match kind {
            super::menus::SlashKind::Button => self.draft_new_button(target,action,window,cx),
            super::menus::SlashKind::Countdown => self.draft_new_countdown(target,window,cx),
            _ => {}
        }
    }

    fn mobile_objects(&self) -> Vec<(String,String)> {
        let mut objects = Vec::new();
        let mut board_number = 0;
        let mut image_number = 0;
        self.core.doc.for_each_block(|block| {
            if let BlockKind::Code { caption,lang,.. } = &block.kind { objects.push((format!("code:{}:0",block.id.0),format!("{}：{} ({lang})",tr("代码块","Code block"),caption.as_deref().unwrap_or(crate::settings::text(super::caption::CODE_CAPTION))))); }
            if matches!(block.kind,BlockKind::Table(_)) { objects.push((format!("table:{}:0",block.id.0),tr("正文表格","Table").into())); }
            if let Some((kind,title))=container_info(&block.kind) {
                objects.push((format!("{kind}:{}:0",block.id.0),title.to_owned()));
            }
            if let BlockKind::Image { caption,.. } = &block.kind {
                image_number += 1;
                let title = caption.as_ref().filter(|s|!s.trim().is_empty()).map_or_else(|| format!("{} {image_number}",tr("图片","Image")),
                    |text|format!("{}：{text}",tr("图片","Image")));
                objects.push((format!("image:{}:0",block.id.0),title));
            }
            if let BlockKind::File(file) = &block.kind {
                objects.push((format!("file-preview:{}:0",block.id.0),format!("{}：{}",tr("附件","Attachment"),file.name)));
            }
            if matches!(block.kind,BlockKind::Countdown(_)) { objects.push((format!("countdown:{}:0",block.id.0),tr("倒计时","Countdown").into())); }
            if matches!(block.kind,BlockKind::Board(_)) {
                board_number += 1;
                objects.push((format!("board:{}:0",block.id.0),format!("{} {board_number}",tr("画板","Board"))));
            }
            for (range,marks) in block.text.spans() {
                let Some(inline) = &marks.inline else { continue };
                let (kind,title,detail) = match &inline.kind {
                    InlineKind::File(file)=>("file-preview",tr("附件","Attachment"),file.name.clone()),
                    InlineKind::Equation(source)=>("equation",tr("公式","Equation"),source.clone()),
                    InlineKind::Button(button)=>("button",tr("按钮","Button"),button.text.clone()),
                    InlineKind::DocLink(link)=>("document-link",tr("文档链接","Document link"),link.title.clone()),
                    InlineKind::Reminder(reminder)=>("reminder",tr("日期提醒","Date reminder"),super::reminder::reminder_label(reminder," ")),
                    _=>continue,
                };
                for offset in (range.start..range.end).step_by(super::core::EQUATION.len()) {
                    let detail: String = detail.chars().take(60).collect();
                    objects.push((format!("{kind}:{}:{offset}",block.id.0),if detail.is_empty() { title.into() } else { format!("{title}：{detail}") }));
                }
            }
        });
        objects
    }

    pub(crate) fn present_object_list(&mut self, cx: &mut Context<Self>) {
        self.present_object_index(false,"",cx);
    }

    pub(crate) fn present_object_index(&mut self, attachments: bool, query: &str, _cx: &mut Context<Self>) {
        let stamp = SelectionStamp::capture(self,"object-list");
        let mut actions: Vec<_> = self.mobile_objects().into_iter().map(|(key,title)| { let mut a = control(&key,&title,false); a["dismiss"] = json!(true); a }).collect();
        if actions.is_empty() { let mut a = control("empty",tr("暂无文内对象","No objects in this document"),false); a["enabled"] = json!(false); actions.push(a); }
        let request = json!({"serial":stamp.serial,"namespace":"objects","index_attachments":attachments,"index_query":query,"command":"object-open","title":tr("文内索引","Document index"),"done":tr("完成","Done"),"context":"","sections":[group("objects",tr("当前文档","Current document"),false,actions)]});
        self.table_menu = None;
        self.format_menu = Some(stamp);
        self.dismiss_touch_menu();
        if let Ok(json) = std::ffi::CString::new(request.to_string()) { unsafe { fei_ios_present_format_controls(json.as_ptr()); } }
    }

    /// First tap in editing mode inspects the inline object. A second tap can
    /// activate it, using the same action as a tap while reading.
    pub(super) fn select_mobile_inline_object(&mut self, at:Pos,cx:&mut Context<Self>) -> bool {
        if self.read_only || self.marked.is_some() { return false; }
        let selection = super::core::Selection { anchor:at,head:Pos::new(at.block,at.offset+super::core::EQUATION.len()) };
        if self.core.sel == selection && self.core.block_sel.is_none() && self.core.cell_sel.is_none() { return false; }
        self.core.clear_block_sel();
        self.core.cell_sel = None;
        self.core.sel = selection;
        self.core.break_coalescing();
        self.dismiss_touch_menu();
        cx.notify();
        true
    }

    pub(crate) fn mobile_context_object(&self) -> Option<String> {
        if self.read_only || self.core.cell_sel.is_some() { return None; }
        let selection = self.core.sel;
        let block = match self.core.block_sel {
            Some(range) if range.head == range.anchor => range.head,
            Some(_) => return None,
            None => selection.head.block,
        };
        let block_key = |kind: &str| Some(format!("{kind}:{}:0",block.0));
        match self.core.kind_of(block)? {
            BlockKind::Code { .. } => block_key("code"),
            BlockKind::File(_) => block_key("file-preview"),
            BlockKind::Board(_) => block_key("board"),
            BlockKind::Countdown(_) => block_key("countdown"),
            _ if self.core.block_sel.is_none() && selection.anchor.block == block => {
                let text = self.core.text_of(block)?;
                let start = selection.head.offset.min(selection.anchor.offset);
                let end = selection.head.offset.max(selection.anchor.offset);
                let len = super::core::EQUATION.len();
                let at = if text.text.get(start..)?.starts_with(super::core::EQUATION) && (start == end || end-start == len) { start }
                    else if start == end && text.text.get(..start)?.ends_with(super::core::EQUATION) { start - len } else { return None };
                let inline = text.spans().find(|(range,_)|range.contains(&at))?.1.inline.as_ref()?;
                let kind = match inline.kind { InlineKind::File(_) => "file-preview", InlineKind::Equation(_) => "equation", InlineKind::Button(_) => "button",InlineKind::Reminder(_) => "reminder",_ => return None };
                Some(format!("{kind}:{}:{at}",block.0))
            }
            _ => None,
        }
    }

    pub(crate) fn mobile_object_shortcut_state(&self, key: &str) -> Option<Value> {
        let mut parts = key.split(':');
        let kind = parts.next()?;
        let block = BlockId(parts.next()?.parse().ok()?);
        match kind {
            "countdown" => {
                let BlockKind::Countdown(timer) = &self.core.block(block)?.kind else { return None };
                let minutes = match timer.dhms {
                    [0, 0, m, 0] if !timer.by_date => Some(m),
                    _ => None,
                };
                Some(json!({"duration_minutes": minutes}))
            }
            "code" => {
                let block = self.core.block(block)?;
                let BlockKind::Code { wrap, lang, show_code, .. } = &block.kind else { return None };
                Some(json!({"code_wrap": wrap, "code_folded": block.folded, "code_source": (lang == crate::mermaid::LANG && crate::mermaid::SUPPORTED).then_some(show_code)}))
            }
            "file-preview" => {
                use fdl_core::vfs::PathExt as _;
                let offset = parts.next()?.parse().ok()?;
                let (file,_) = self.mobile_file_at(Pos::new(block,offset))?;
                let can_export = super::file::local_path(&self.library_root,&file).is_some_and(|p|p.fs_is_file());
                Some(json!({"can_export": can_export}))
            }
            _ => None,
        }
    }

    pub(crate) fn open_context_object(&mut self, target: Option<&str>,window: &mut Window,cx: &mut Context<Self>) {
        if self.read_only || !crate::cloud_sync::shared::can_edit_in(&self.library_root,cx) { return; }
        if let Some(key) = [self.mobile_context_object(),self.mobile_enclosing_container()].into_iter().flatten().find(|key|Some(key.as_str()) == target) { self.open_object_key(&key,window,cx); }
    }

    pub(crate) fn mobile_object_open(&mut self, serial: u64, name: &str, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(stamp) = self.format_menu.as_ref() else { return };
        if stamp.serial != serial { return; }
        if !stamp.matches(self,serial,"object-list") { self.invalidate_table_controls(); return; }
        let (preview, key) = name.strip_prefix("preview|").map_or((false,name),|key|(true,key));
        if !self.mobile_objects().iter().any(|(value,_)|value == key) { return; }
        let mut parts = key.split(':');
        let (Some(kind),Some(block),Some(offset)) = (parts.next(),parts.next().and_then(|v|v.parse().ok()).map(BlockId),parts.next().and_then(|v|v.parse().ok())) else { return };
        self.format_menu = None;
        self.unfold_navigation_target(block,cx);
        let pos = Pos::new(block,offset);
        self.autoscroll = false;
        self.reveal = Some((if offset > 0 { super::render::Reveal::Find(pos) } else { super::render::Reveal::Block(block) },0));
        if preview {
            if kind == "file-preview" && let Some((file,_)) = self.mobile_file_at(pos) { self.preview_file(&file,cx); }
            if kind == "image" { self.preview_mobile_image(block,cx); }
        }
        cx.notify();
    }

    pub(crate) fn mobile_object_shortcut(&mut self, token: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        let Some((action,key)) = token.and_then(|s|s.split_once('|')) else { return };
        let Some(block) = key.split(':').nth(1).and_then(|s|s.parse().ok()).map(BlockId) else { return };
        if !crate::cloud_sync::shared::can_edit_in(&self.library_root,cx) || self.read_only { return; }
        if action == "callout-emoji" && self.mobile_enclosing_container().as_deref() == Some(key) && key.starts_with("callout:") {
            self.open_callout_emoji(block,window,cx);
            return;
        }
        if self.mobile_context_object().as_deref() != Some(key) { return; }
        match (action,self.core.kind_of(block)) {
            ("code-language", Some(BlockKind::Code { .. })) if !self.composing() => self.open_native_code(block,true,cx),
            ("code-view", Some(BlockKind::Code { lang, .. })) if lang == crate::mermaid::LANG && crate::mermaid::SUPPORTED && !self.composing() => self.toggle_diagram(block,window,cx),
            ("copy-code",Some(BlockKind::Code {..})) => { if self.copy_code(block,cx) { self.toast(tr("已复制","Copied"),cx); } }
            ("wrap-code",Some(BlockKind::Code { .. })) if !self.composing() => self.toggle_code_wrap(block,window,cx),
            ("fold-code",Some(BlockKind::Code { .. })) if !self.composing() => {
                if let Some(folded) = self.core.block(block).map(|b|b.folded) { self.set_code_fold(block,!folded,window,cx); }
            }
            ("open-preview" | "export-file",_) => {
                if let Some(offset) = key.split(':').nth(2).and_then(|v|v.parse().ok())
                    && let Some((f,_)) = self.mobile_file_at(Pos::new(block,offset)) {
                    if action == "export-file" { self.download_file(&f,cx); } else { self.open_attachment(&f,cx); }
                }
            }
            ("block-actions",Some(BlockKind::Board(_))) if !self.composing() => self.present_block_controls(block,cx),
            ("edit-board",Some(BlockKind::Board(_))) => self.open_board(block,window,cx),
            _ => {}
        }
    }

    pub(super) fn inspected_block(&self) -> Option<BlockId> {
        match &self.menu {
            Some(Menu::NativeImage { block } | Menu::NativeFilePreview { block, .. } | Menu::NativeCode { block,.. } |
                Menu::Button { block,.. } | Menu::Reminder { block,.. } | Menu::Equation { block,.. } | Menu::Link { block,.. }) => Some(*block),
            _ => self.inspected_countdown(),
        }
    }

    fn open_object_key(&mut self,name: &str,window: &mut Window,cx: &mut Context<Self>) {
        self.show_object_key(name, true, window, cx);
    }

    /// A live inspector follows a tap on the page without first presenting the keyboard.
    pub(crate) fn retarget_native_panel(&mut self, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        if self.read_only || self.composing() || self.mobile_block_picking || !crate::cloud_sync::shared::can_edit_in(&self.library_root, cx) { return; }
        let Some((mut pos, row_end)) = self.pos_at_row(position) else { return };
        let atom = self.cache.borrow().get(&pos.block).and_then(|layout| layout.equation_at(position).or_else(|| layout.button_at(position)));
        if let Some(offset) = atom { pos.offset = offset; }
        self.dismiss_touch_menu();
        self.core.clear_block_sel();
        self.set_caret(pos, false);
        self.caret_row_end = row_end.then_some((pos.block, pos.offset));
        self.menu = None;
        self.format_menu = None;
        self.table_menu = None;
        if self.core.cell_of(pos.block).is_some() {
            self.present_table_controls(cx);
        } else if matches!(self.core.kind_of(pos.block), Some(BlockKind::Image { .. })) {
            self.open_native_image(pos.block, window, cx);
        } else if let Some(key) = self.mobile_context_object() {
            if key.starts_with("board:") { self.present_block_controls(pos.block, cx); }
            else { self.show_object_key(&key, false, window, cx); }
        } else if let Some((block, range)) = self.link_under(position) {
            self.open_link_panel(block, range, false, window, cx);
        } else if pos.block == super::core::TITLE || self.core.kind_of(pos.block).is_some_and(|kind| kind.has_text()) {
            self.present_format_controls(None, cx);
        } else {
            self.present_block_controls(pos.block, cx);
        }
        cx.notify();
    }

    fn show_object_key(&mut self,name: &str,reveal: bool,window: &mut Window,cx: &mut Context<Self>) {
        let mut parts = name.split(':');
        let (Some(kind),Some(block),Some(offset)) = (parts.next(),parts.next().and_then(|v|v.parse::<u64>().ok()).map(BlockId),parts.next().and_then(|v|v.parse::<usize>().ok())) else { return };
        if reveal { self.reveal = Some((super::render::Reveal::Block(block),0)); }
        self.format_menu = None;
        match kind {
            "code"=>self.open_native_code(block,false,cx),
            "image"=>self.open_native_image(block,window,cx),
            "file-preview"=>self.open_native_file_preview(Pos::new(block,offset),window,cx),
            "equation"=>self.open_equation_editor(Pos::new(block,offset),window,cx),
            "button"=>self.open_button_panel(Pos::new(block,offset),window,cx),
            "reminder"=>self.open_reminder(Pos::new(block,offset),cx),
            "countdown"=>self.open_countdown(block,window,cx),
            "board"=>self.open_board(block,window,cx),
            "quote"|"divider"|"database"|"subpages"|"callout"|"columns"=>self.present_block_controls(block,cx),
            _=>{},
        }
    }

    pub(super) fn present_native_object(&mut self, cx: &mut Context<Self>) {
        if (self.read_only || !crate::cloud_sync::shared::can_edit_in(&self.library_root,cx)) && !matches!(self.menu,Some(Menu::NativeCode { .. })) { return; }
        let stamp = SelectionStamp::capture(self,"object-form");
        let serial = stamp.serial;
        self.table_menu = None;
        self.format_menu = Some(stamp);
        self.dismiss_touch_menu();
        self.publish_native_object(serial,cx);
    }

    pub(super) fn refresh_native_media_form(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.menu,Some(Menu::NativeImage { .. } | Menu::NativeFilePreview { .. })) { return; }
        if let Some(serial) = self.format_menu.as_ref().filter(|stamp|stamp.matches(self,stamp.serial,"object-form")).map(|stamp|stamp.serial) { self.publish_native_object(serial,cx); }
    }

    pub(super) fn publish_native_object(&mut self, serial: u64, cx: &App) {
        let request = match self.menu {
            Some(Menu::NativeImage { block })=>self.native_image_request(block),
            Some(Menu::NativeFilePreview { block,offset })=>self.native_file_preview_request(Pos::new(block,offset)),
            Some(Menu::NativeCode { block,language })=>self.native_code_request(block,language,cx),
            Some(Menu::Equation { block,offset })=>self.core.equation_source(Pos::new(block,offset)).map(|source|json!({"kind":"equation","title":tr("公式","Equation"),"live":true,"fields":[field("source","LaTeX","multiline",&source)]})),
            Some(Menu::Button { .. })=>self.native_button_request(cx),
            Some(Menu::Reminder { .. })=>self.native_reminder_request(),
            _ if self.cd.dialog.is_some()=>self.native_countdown_request(cx),
            _=>None,
        };
        let Some(mut request) = request else { self.format_menu = None; dismiss_form(); return };
        request["serial"] = json!(serial);
        request["save"] = json!(tr("确定","Confirm"));
        request["cancel"] = json!(tr("取消","Cancel"));
        request["done"] = json!(tr("完成","Done"));
        let mut stamp = SelectionStamp::capture(self,"object-form");
        stamp.serial = serial;
        self.format_menu = Some(stamp);
        if let Ok(json) = std::ffi::CString::new(request.to_string()) { unsafe { fei_ios_present_object_form(json.as_ptr()); } }
    }

    pub(crate) fn mobile_object_command(&mut self, serial: u64, action: &str, value: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(stamp) = self.format_menu.as_ref() else { return };
        if stamp.serial != serial { return; }
        #[derive(serde::Deserialize)] struct Edit { key: String, value: String }
        let edit = value.and_then(|value|serde_json::from_str::<Edit>(value).ok());
        let reading_action = matches!(self.menu,Some(Menu::NativeCode { .. })) && match action {
            "object-close" | "object-submit"=>true,
            "object-edit"=>edit.as_ref().is_some_and(|e|matches!(e.key.as_str(),"folded"|"language-search")),
            "object-action"=>edit.as_ref().is_some_and(|e|e.key == "copy" && e.value.is_empty()),
            _=>false,
        };
        if !stamp.matches(self,serial,"object-form") || (!reading_action && (self.read_only || !crate::cloud_sync::shared::can_edit_in(&self.library_root,cx))) {
            if matches!(self.menu,Some(Menu::NativeImage { .. })) { self.cancel_crop(cx); self.cancel_image_resize(); }
            if matches!(self.menu,Some(Menu::NativeFilePreview { .. })) { self.cancel_file_resize(); }
            self.menu = None;
            self.cd.dialog = None;
            self.invalidate_table_controls();
            self.toast(tr("文档已更新，请重新打开设置。","The document changed. Please reopen its settings."),cx);
            return;
        }
        match self.menu {
            Some(Menu::NativeImage { block })=>self.mobile_image_event(block,action,edit.as_ref().map(|e|(e.key.as_str(),e.value.as_str())),window,cx),
            Some(Menu::NativeFilePreview { block,offset })=>self.mobile_file_preview_event(Pos::new(block,offset),action,edit.as_ref().map(|e|(e.key.as_str(),e.value.as_str())),window,cx),
            Some(Menu::NativeCode { block,.. })=>self.mobile_code_event(block,action,edit.as_ref().map(|e|(e.key.as_str(),e.value.as_str())),window,cx),
            Some(Menu::Equation { .. })=>match action {
                "object-edit"=>if let Some(edit) = edit.filter(|e|e.key == "source") { self.eq_field.update(cx,|field,cx|field.set_text(&edit.value,cx)); self.update_equation_source(&edit.value,window,cx); },
                "object-submit" | "object-close"=>self.close_equation_editor(true,window,cx),
                _=>return,
            },
            Some(Menu::Button { .. })=>self.mobile_button_event(action,edit.as_ref().map(|e|(e.key.as_str(),e.value.as_str())),window,cx),
            Some(Menu::Reminder { .. })=>self.mobile_reminder_event(action,edit.as_ref().map(|e|(e.key.as_str(),e.value.as_str())),window,cx),
            _ if self.cd.dialog.is_some()=>self.mobile_countdown_event(action,edit.as_ref().map(|e|(e.key.as_str(),e.value.as_str())),window,cx),
            _=>return,
        }
        self.publish_native_object(serial,cx);
    }
}

unsafe extern "C" {
    fn fei_ios_present_format_controls(json: *const std::ffi::c_char);
    fn fei_ios_present_object_form(json: *const std::ffi::c_char);
    fn fei_ios_dismiss_object_form();
}


pub(super) fn alignment_field(align: crate::model::Align) -> Value {
    use crate::model::Align;
    use crate::settings::tr;
        let mut alignment = field("alignment",tr("对齐","Alignment"),"choice",match align { Align::Left=>"left",Align::Center=>"center",Align::Right=>"right" });
        alignment["options"] = json!([{"value":"left","title":tr("左对齐","Align left")},{"value":"center","title":tr("居中对齐","Align center")},{"value":"right","title":tr("右对齐","Align right")}]);
    alignment
}

pub(super) fn alignment_value(value: &str) -> Option<crate::model::Align> {
    use crate::model::Align;
    match value {
        "left" => Some(Align::Left),
        "center" => Some(Align::Center),
        "right" => Some(Align::Right),
        _ => None,
    }
}
