//! Native actions for the focused or selected block, shared by the toolbar and grip.
use super::{core, format_mobile::{SelectionStamp, control, group, submenu},
    menus::MenuShape, view::{BlockAct, Editor}};
use crate::{model::{Align, BlockId, BlockKind, ColorName}, settings::tr, theme};
use gpui::*;
use serde_json::json;

#[cfg(target_os = "ios")]
unsafe extern "C" { fn fei_ios_pasteboard_revision() -> i64; }

#[cfg(target_os = "ios")]
#[derive(serde::Serialize)]
pub(crate) struct MobileBlockRange {
    count: usize,
    up: bool,
    down: bool,
}

impl Editor {
    #[cfg(target_os = "ios")]
    pub(crate) fn mobile_block_range(&self) -> Option<MobileBlockRange> {
        if !self.mobile_block_picking || self.read_only { return None; }
        let ids = self.core.block_sel_ids();
        Some(MobileBlockRange {
            count: ids.len(),
            up: self.core.adjacent_move_target(&ids,false).is_some(),
            down: self.core.adjacent_move_target(&ids,true).is_some(),
        })
    }

    pub(crate) fn begin_mobile_block_picking(&mut self, anchor: Option<BlockId>, cx: &mut Context<Self>) {
        if self.read_only || self.marked.is_some() || !self.touch_edit_allowed(cx) { return; }
        self.mobile_block_picking = true;
        self.core.clear_block_sel();
        self.core.cell_sel = None;
        if let Some(id) = anchor { self.core.select_block(id); }
        self.menu = None;
        self.slash = None;
        self.table_menu = None;
        self.format_menu = None;
        #[cfg(target_os="ios")]
        self.dismiss_touch_menu();
        cx.notify();
    }

    pub(super) fn pick_mobile_block(&mut self, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        if self.read_only || self.marked.is_some() || !self.touch_edit_allowed(cx) { return; }
        let Some((pos,_)) = self.pos_at_row(position) else { return };
        if !self.block_bounds.borrow().get(&pos.block).is_some_and(|bounds| bounds.contains(&position)) { return; }
        if self.mobile_block_kind(pos.block).is_none() { return; }
        if self.core.block_sel.is_none() {
            self.core.select_block(pos.block);
            cx.notify();
            return;
        }
        let mut id = pos.block;
        loop {
            if self.extend_block_range_to(id,window,cx) { return; }
            let Some(parent) = self.core.parent_of(id) else { return };
            id = parent.id;
        }
    }

    pub(crate) fn finish_mobile_block_picking(&mut self, cx: &mut Context<Self>) {
        self.mobile_block_picking = false;
        cx.notify();
    }

    pub(crate) fn move_picked_mobile_blocks(&mut self, down: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.mobile_block_picking {
            self.move_adjacent_blocks(&self.core.block_sel_ids(),down,window,cx);
        }
    }

    pub(crate) fn mobile_block_target(&self) -> Option<(BlockId,bool)> {
        if self.read_only || self.marked.is_some() || self.core.cell_sel.is_some() { return None; }
        let (id,selected) = match self.core.block_sel {
            Some(selection) => (selection.head,true),
            None if self.core.sel.is_collapsed() => (self.core.sel.head.block,false),
            _ => return None,
        };
        self.mobile_block_kind(id)?;
        Some((id,selected))
    }

    pub(crate) fn mobile_block_toolbar_target(&self) -> Option<(BlockId,bool)> {
        if self.read_only { return None; }
        self.mobile_block_target().or_else(|| self.mobile_table_block_from_cell().map(|id|(id,false)))
    }

    pub(super) fn mobile_table_block_from_cell(&self) -> Option<BlockId> {
        if self.core.in_block_mode() { return None; }
        let (table,_,_) = self.mobile_table_target()?;
        // A text range spanning outside the table has no single table target.
        if self.core.cell_sel.is_none() && self.core.cell_of(self.core.sel.anchor.block).map(|(id,_,_)|id) != Some(table) {
            return None;
        }
        self.mobile_block_kind(table)?;
        Some(table)
    }

    pub(super) fn mobile_block_kind(&self, id: BlockId) -> Option<&BlockKind> {
        self.core.kind_of(id).filter(|kind| {
            id != core::TITLE && !matches!(kind,BlockKind::Grid | BlockKind::Column { .. })
                && (matches!(kind,BlockKind::Table(_)) || self.core.cell_of(id).is_none())
        })
    }

    pub(crate) fn present_block_controls(&mut self, id: BlockId, cx: &mut Context<Self>) {
        if self.read_only || self.marked.is_some() || !self.touch_edit_allowed(cx) { return; }
        if matches!(self.core.kind_of(id),Some(BlockKind::Grid|BlockKind::Callout {..})) {
            self.core.select_block(id);
            self.present_layout_controls(id,false,cx);
            return;
        }
        let Some(kind) = self.mobile_block_kind(id) else { return };
        let table = matches!(kind,BlockKind::Table(_));
        let previous = self.core.block_sel;
        if previous.is_some_and(|range| range.anchor != range.head
            && (range.head == id || self.core.block_sel_ids().contains(&id)))
        {
            self.present_block_range_controls(cx);
            return;
        }
        // Opening from a cell leaves its selection in place for keyboard return.
        if !table || self.mobile_table_block_from_cell() != Some(id) {
            self.core.select_block(id);
        }
        let from_caret = previous.is_none() && self.core.block_sel.is_some();
        self.present_single_block_controls(id, table, from_caret, cx);
    }

    fn present_single_block_controls(&mut self, id: BlockId, table: bool, from_caret: bool, cx: &mut Context<Self>) {
        let Some(kind) = self.mobile_block_kind(id) else { return };
        let shape = MenuShape::of(kind);
        let title=if table { tr("整表块操作","Table block actions") } else { match kind { BlockKind::DataTable(_)=>tr("数据表","Database"),BlockKind::Divider=>tr("分隔线","Divider"),BlockKind::Quote=>tr("引用","Quote"),BlockKind::SubPageList=>tr("子页面列表","Subpage list"),_=>tr("块操作","Block actions") } };
        self.menu = None;
        self.slash = None;
        self.table_menu = None;
        #[cfg(target_os="ios")]
        self.dismiss_touch_menu();
        let action = |key: &str,title: &str,enabled: bool| {
            let mut row = control(key,title,false);
            row["enabled"] = json!(enabled);
            row["dismiss"] = json!(matches!(key,"direct"|"cut"|"delete"|"table"|"add-below"));
            row
        };
        let turn_title = tr("转换类型","Convert block");
        let turn: Vec<_> = shape.turn_items().into_iter().filter(|item| !self.markdown || item.label != "高亮块")
            .map(|item|action(&format!("turn:{}",item.label),crate::settings::text(item.label),true)).collect();
        let mut edit = Vec::new();
        if !turn.is_empty() { edit.push(submenu("convert",turn_title,"types")); }
        let styled = shape == MenuShape::Text && !self.markdown;
        if styled {
            edit.push(submenu("align",tr("对齐","Alignment"),"alignment"));
            edit.push(submenu("colors",tr("颜色","Color"),"colors"));
        }
        if table { edit.push(action("table",tr("表格操作","Table controls"),true)); }
        edit.push(action("add-below",tr("在下方添加","Add below"),true));
        if self.can_comment(cx) {
            edit.push(action("comment-block", if table { tr("批注整张表格","Comment on entire table") } else { tr("添加块批注","Comment on block") }, true));
        }
        let mut delete = action("delete",if table { tr("删除整张表格","Delete entire table") } else { tr("删除块","Delete block") },true);
        delete["destructive"] = json!(true);
        let align = self.core.block(id).map(|b|b.align).unwrap_or(Align::Left);
        let alignment = [("left",tr("左对齐","Align left"),Align::Left),("center",tr("居中对齐","Align center"),Align::Center),
            ("right",tr("右对齐","Align right"),Align::Right)].into_iter().map(|(key,title,value)| {
            let mut row = action(key,title,true);
            row["checked"] = json!(align == value);
            row
        }).collect();
        let block_bg = self.core.block(id).and_then(|b|b.bg.as_ref().map(|color|theme::bg_canon(&color.0)));
        let colors = super::format_mobile::palette("block-color:",&theme::BG_COLORS,block_bg,theme::block_bg);
        let ids = self.mobile_move_ids(id);
        let can_extend = [false,true].into_iter().any(|down| self.mobile_adjacent_selection_head(down).is_some());
        if can_extend {
            edit.push(action("direct",tr("在正文选择块","Select blocks in document"),true));
            edit.push(control("range",tr("选择相邻块","Select adjacent blocks"),false));
        }
        let stamp = SelectionStamp::capture(self,if from_caret { "block-from-caret" } else { "block" });
        let request = json!({"serial":stamp.serial,"namespace":"block","command":"block-action",
            "title":title,"done":tr("完成","Done"),"context":"",
            "close_command":from_caret.then_some("block-cancel"),
            "sections":[group("edit","",false,edit),
                group("position",tr("位置","Position"),false,vec![
                    action("up",tr("上移","Move up"),self.core.adjacent_move_target(&ids,false).is_some()),
                    action("down",tr("下移","Move down"),self.core.adjacent_move_target(&ids,true).is_some()),
                    action("indent",tr("增加缩进","Indent"),self.core.can_indent(id)),
                    action("outdent",tr("减少缩进","Outdent"),self.core.can_outdent(id))]),
                group("clipboard","",false,vec![
                    action("cut",if table { tr("剪切整张表格","Cut entire table") } else { tr("剪切块","Cut block") },true),
                    action("copy",if table { tr("复制整张表格","Copy entire table") } else { tr("复制块","Copy block") },true),action("paste-after",tr("粘贴","Paste"),self.copied_mobile_block.as_ref().is_some_and(|(revision,_)| *revision == pasteboard_revision(cx))),delete]),
                group("types",turn_title,true,turn),group("alignment",tr("对齐","Alignment"),true,alignment),
                group("colors",tr("块背景色","Block background color"),true,colors)]});
        self.format_menu = Some(stamp);
        if self.receive_touch_panel(&request, "block") { return; }
        super::format_mobile::show_format_request(&request);
        cx.notify();
    }

    pub(super) fn present_layout_controls(&mut self,id:BlockId,emoji_shortcut:bool,cx:&mut Context<Self>) {
        let (title,mut sections) = match self.core.kind_of(id) {
            Some(BlockKind::Grid) => {
                let ratios = self.core.column_ratios(id);
                let mut actions = vec![control("column-first",tr("左侧加栏","Add on left"),false),control("column-last",tr("右侧加栏","Add on right"),false)];
                for item in &mut actions { item["enabled"]=json!(ratios.len()<core::MAX_COLUMNS); }
                actions.push(control("equalize",tr("均分栏宽","Equal widths"),false));
                (tr("分栏","Columns"),vec![group("layout","",false,actions)])
            }
            Some(BlockKind::Callout {bg,border,text_color,emoji,..}) => {
                let names=&crate::theme::CALLOUT_BG_COLORS;
                let hues=theme::FONT_COLORS.map(|(n,_)|n);
                let colors=|key:&str,title:&str,value:Option<&ColorName>,names:&[Option<&str>],fill:fn(&str)->Option<Hsla>| {
                    group(key,title,true,super::format_mobile::palette(&format!("{key}:"),names,value.map(|v|v.0.as_str()),fill))
                };
                (tr("高亮块","Callout"),vec![
                    group("attributes","",false,vec![control("callout-emoji",emoji,false),submenu("background",tr("底色","Fill"),"fill"),submenu("border",tr("边框","Border"),"stroke"),submenu("text-color",tr("文字","Text"),"ink"),control("whole",tr("整块操作","Block actions"),false)]),
                    colors("fill",tr("底色","Fill"),bg.as_ref(),names,crate::editor_theme::callout_bg),
                    colors("stroke",tr("边框","Border"),border.as_ref(),&hues,crate::editor_theme::callout_border_swatch),
                    colors("ink",tr("文字","Text"),text_color.as_ref(),&hues,crate::editor_theme::text_color)])
            }
            _=>return
        };
        if matches!(self.core.kind_of(id),Some(BlockKind::Callout{..})) {
            sections.push(group("presets","",false,vec![control("random",tr("随机配色","Random colors"),false),control("reset",tr("恢复默认配色","Restore default colors"),false)]));
        }
        self.menu=None; self.table_menu=None; self.slash=None;
        #[cfg(target_os="ios")] self.dismiss_touch_menu();
        let stamp=SelectionStamp::capture(self,if emoji_shortcut {"emoji-shortcut"} else {"container"});
        let request=json!({"serial":stamp.serial,"namespace":"layout","initial":emoji_shortcut.then_some("emoji"),"command":"block-action","title":title,"done":tr("完成","Done"),"context":"","sections":sections});
        self.format_menu=Some(stamp);
        if self.receive_touch_panel(&request, "block") { return; }
        super::format_mobile::show_format_request(&request);
        cx.notify();
    }

    #[cfg(target_os = "ios")]
    pub(super) fn previewing_callout_colors(&self, selection: &core::BlockSel) -> bool {
        unsafe extern "C" { fn fei_ios_edit_panel_kind() -> u8; }
        selection.anchor == selection.head && matches!(self.core.kind_of(selection.head), Some(BlockKind::Callout { .. }))
            && self.format_menu.as_ref().is_some_and(|stamp| stamp.matches(self, stamp.serial, "container"))
            && unsafe { fei_ios_edit_panel_kind() } == 3
    }

    fn apply_layout_control(&mut self,id:BlockId,name:&str,window:&mut Window,cx:&mut Context<Self>) {
        match self.core.kind_of(id) {
            Some(BlockKind::Grid) => {
                let n=self.core.column_ratios(id).len();
                match name {
                    "column-first"|"column-last" if n<core::MAX_COLUMNS=>self.add_column(id,if name=="column-first"{0}else{n},window,cx),
                    "equalize" if n>0 => {self.core.set_column_ratios(id,&vec![1./n as f32;n]); self.changed_preserving_viewport(window,cx);}
                    _=>return
                }
            }
            Some(BlockKind::Callout{bg,border,..}) => {
                if name=="callout-emoji" { self.open_callout_emoji(id,window,cx); return; }
                if name=="whole" { self.present_single_block_controls(id,false,false,cx); return }
                if matches!(name,"random"|"reset") {
                    let hue = if name=="random" {
                        let fill = bg.as_ref().map_or("orange", |c| c.0.as_str());
                        let fill = fill.strip_prefix("light-").or_else(||fill.strip_prefix("medium-")).unwrap_or(fill);
                        let border = border.as_ref().map_or("orange", |c| c.0.as_str());
                        let available: Vec<_> = theme::HUES.into_iter().filter(|h| *h != fill && *h != border).collect();
                        available[super::menus::random_index(available.len())]
                    } else {"orange"};
                    self.set_callout(id,|bg,b,t,_|{*bg=Some(ColorName(format!("light-{hue}")));*b=Some(ColorName(hue.into()));if name=="reset" {*t=None;}},window,cx);
                    self.core.select_block(id);
                    self.present_layout_controls(id,false,cx);
                    return;
                }
                let Some((field,name))=name.split_once(':') else {return};
                let hues=theme::FONT_COLORS.map(|(n,_)|n);
                let palette: &[Option<&str>]=if field=="fill"{&theme::CALLOUT_BG_COLORS}else{&hues};
                if !matches!(field,"fill"|"ink"|"stroke") || !palette.iter().any(|s|s.unwrap_or("none")==name) {return}
                let color=(name!="none").then(||ColorName(name.into()));
                self.set_callout(id,|bg,border,text,_| match field {"fill"=>*bg=color,"stroke"=>*border=color,_=>*text=color},window,cx);
            }
            _=>return
        }
        self.core.select_block(id);
        self.present_layout_controls(id,false,cx);
    }

    fn mobile_move_ids(&self, id: BlockId) -> Vec<BlockId> {
        if self.core.in_block_mode() { self.core.block_sel_ids() } else { vec![id] }
    }

    fn mobile_adjacent_selection_head(&self, down: bool) -> Option<BlockId> {
        self.core.adjacent_selection_head(down).filter(|id| self.mobile_block_kind(*id).is_some())
    }

    fn present_block_range_controls(&mut self, cx: &mut Context<Self>) {
        let ids = self.core.block_sel_ids();
        let context = if crate::settings::english() {
            if ids.len() == 1 { "1 block selected".into() } else { format!("{} blocks selected", ids.len()) }
        } else { format!("已选择 {} 个块", ids.len()) };
        let row = |key: &str, title: &str, enabled: bool| {
            let mut row = control(key,title,false);
            row["enabled"] = json!(enabled);
            row
        };
        let mut clear = control("deselect",tr("取消整块选择","Deselect blocks"),false);
        clear["dismiss"] = json!(true);
        clear["restore_input"] = json!(true);
        let stamp = SelectionStamp::capture(self,"block-range");
        let request = json!({"serial":stamp.serial,"namespace":"block","command":"block-action",
            "title":tr("整块选择","Select blocks"),"done":tr("完成","Done"),"context":context,
            "compact":true,"restore_input_on_close":false,
            "sections":[group("range","",false,vec![
                row("select-previous",tr("选择上一个块","Select previous block"),self.mobile_adjacent_selection_head(false).is_some()),
                row("select-next",tr("选择下一个块","Select next block"),self.mobile_adjacent_selection_head(true).is_some()),
            ]),group("position","",false,vec![
                row("up",tr("上移","Move up"),self.core.adjacent_move_target(&ids,false).is_some()),
                row("down",tr("下移","Move down"),self.core.adjacent_move_target(&ids,true).is_some()),
                row("collapse",tr("收回到单块","Select one block"),ids.len() > 1),
                clear,
            ])]});
        self.format_menu = Some(stamp);
        if self.receive_touch_panel(&request, "block") { return; }
        super::format_mobile::show_format_request(&request);
        cx.notify();
    }

    pub(crate) fn cancel_mobile_block_controls(&mut self, serial: u64, cx: &mut Context<Self>) {
        if self.format_menu.as_ref().is_some_and(|stamp|stamp.matches(self,serial,"block-from-caret")) {
            self.format_menu = None;
            self.core.clear_block_sel();
            cx.notify();
        }
    }

    pub(crate) fn mobile_block_action(&mut self, serial: u64, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(stamp) = self.format_menu.as_ref().filter(|stamp|stamp.serial == serial) else { return };
        let shortcut = stamp.matches(self, serial, "emoji-shortcut");
        if let Some(choice) = name.strip_prefix("emoji:") {
            if !(shortcut || stamp.matches(self, serial, "container"))
                || self.read_only || self.composing() || !self.touch_edit_allowed(cx) { return; }
            let Some(block) = self.enclosing_callout_id() else { return };
            let emoji = if choice == "@random" { super::emoji::random_pick() }
                else if let Some(emoji) = super::emoji::by_id(choice) { emoji } else { return };
            self.pick_emoji(super::emoji_picker::EmojiTarget::Callout(block), emoji, choice != "@random", window, cx);
            if !shortcut { self.present_layout_controls(block, false, cx); }
            return;
        }
        if stamp.matches(self,serial,"container") && !self.read_only && self.marked.is_none() && self.touch_edit_allowed(cx) {
            if let Some(range)=self.core.block_sel.filter(|r|r.head==r.anchor) {self.apply_layout_control(range.head,name,window,cx);}
            return
        }
        let range = stamp.matches(self,serial,"block-range");
        let from_caret = stamp.matches(self,serial,"block-from-caret");
        let single = stamp.matches(self,serial,"block") || from_caret;
        if self.read_only || self.marked.is_some() || !(range || single)
            || !self.touch_edit_allowed(cx)
        {
            self.invalidate_table_controls();
            return;
        }
        self.format_menu = None;
        let Some((id,selected)) = self.mobile_block_toolbar_target() else { self.invalidate_table_controls(); return };
        if range {
            match name {
                "select-previous" | "select-next" => {
                    if let Some(head) = self.mobile_adjacent_selection_head(name == "select-next") {
                        self.extend_block_range_to(head,window,cx);
                    }
                }
                "up" | "down" => {
                    self.move_adjacent_blocks(&self.core.block_sel_ids(),name == "down",window,cx);
                }
                "collapse" => {
                    if let Some(range)=self.core.block_sel { self.core.select_block(range.anchor); }
                }
                "deselect" => {
                    self.core.clear_block_sel();
                    cx.notify();
                    return;
                }
                _ => {}
            }
            self.present_block_range_controls(cx);
            return;
        }
        if !selected && self.mobile_table_block_from_cell() != Some(id) { return; }
        // Keep the document clipboard format and use the same structural insertion transaction as drag-copy.
        if name == "copy" {
            let Some(block) = self.core.block(id).cloned() else { return };
            let saved = self.core.block_sel;
            let cells = self.core.cell_sel;
            self.core.select_block(id);
            #[cfg(all(target_family="wasm",feature="web-sync"))]
            self.copy_mobile_block_to_browser(window,cx);
            if self.copy_selection(cx) {
                self.copied_mobile_block = Some((pasteboard_revision(cx),block));
            }
            self.core.block_sel = saved;
            self.core.cell_sel = cells;
            self.present_single_block_controls(id,matches!(self.core.kind_of(id),Some(BlockKind::Table(_))),from_caret,cx);
            return;
        }
        if name == "paste-after" {
            let Some((revision,block)) = self.copied_mobile_block.as_ref() else { return };
            if *revision == pasteboard_revision(cx) {
                let copy = block.fresh_ids();
                self.core.insert_blocks_at(vec![copy],id,core::DropPlace::After);
                self.changed(window,cx);
            }
            self.present_single_block_controls(id,matches!(self.core.kind_of(id),Some(BlockKind::Table(_))),from_caret,cx);
            return;
        }
        let action = match name {
            "comment-block" => { self.start_block_comment(id, window, cx); return; }
            "cut" => BlockAct::Cut, "delete" => BlockAct::Delete,
            "indent" if self.core.can_indent(id) => BlockAct::Indent,
            "outdent" if self.core.can_outdent(id) => BlockAct::Outdent,
            "left" => BlockAct::Align(Align::Left), "center" => BlockAct::Align(Align::Center), "right" => BlockAct::Align(Align::Right),
            "direct" if selected => {
                self.begin_mobile_block_picking(Some(id),cx);
                return;
            }
            "range" if selected => {
                self.present_block_range_controls(cx);
                return;
            }
            "up" | "down" => {
                self.move_adjacent_blocks(&self.mobile_move_ids(id),name == "down",window,cx);
                self.present_single_block_controls(id,matches!(self.core.kind_of(id),Some(BlockKind::Table(_))),from_caret,cx);
                return;
            }
            "add-below" => {
                self.present_insert_controls_below(cx);
                return;
            }
            "table" if matches!(self.core.kind_of(id),Some(BlockKind::Table(_))) => { self.present_table_controls(cx); return; }
            name if name.starts_with("block-color:") => {
                let Some(color) = theme::BG_COLORS.iter().copied().find(|c|Some(c.unwrap_or("none")) == name.strip_prefix("block-color:")) else { return };
                if !self.markdown && self.mobile_block_kind(id).is_some_and(|kind|MenuShape::of(kind) == MenuShape::Text) {
                    self.set_block_bg(id,color.map(|c|ColorName(c.into())),window,cx);
                }
                self.present_single_block_controls(id,false,from_caret,cx);
                return;
            }
            _ => {
                let Some(kind) = self.mobile_block_kind(id) else { return };
                let Some(item) = MenuShape::of(kind).turn_items().into_iter().find(|item|Some(item.label)==name.strip_prefix("turn:")) else { return };
                if self.markdown && item.label == "高亮块" { return; }
                BlockAct::Turn((item.kind)())
            }
        };
        if !selected && matches!(action,BlockAct::Indent | BlockAct::Outdent) {
            let cells = self.core.cell_sel;
            self.apply_block_menu_action(id,action,window,cx);
            self.core.clear_block_sel();
            self.core.cell_sel = cells;
            self.changed(window,cx);
        } else {
            self.block_menu_action(id,action,window,cx);
        }
        if !matches!(name,"copy"|"cut"|"delete") && self.mobile_block_kind(id).is_some() {
            if selected { self.core.select_block(id); }
            self.present_single_block_controls(id,matches!(self.core.kind_of(id),Some(BlockKind::Table(_))),from_caret,cx);
        }
    }
}

fn pasteboard_revision(_cx:&mut App)->i64 {
    #[cfg(target_os="ios")]
    { unsafe { fei_ios_pasteboard_revision() } }
    #[cfg(not(target_os="ios"))]
    {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut h=DefaultHasher::new();
        _cx.read_from_clipboard().and_then(|item|item.text()).hash(&mut h);
        h.finish() as i64
    }
}
