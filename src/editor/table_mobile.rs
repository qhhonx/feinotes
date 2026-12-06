//! Native controls dispatch the same table operations as the desktop editor.
use super::{format_mobile::{SelectionStamp,group,palette,submenu}, table_ops::{CellSel, CellSelKind}, table_actions::TableAction, view::{BlockAct, Editor}};
use crate::{model::{BlockId, ColorName}, settings::tr};
use gpui::*;
pub(super) struct MenuStamp { stamp: SelectionStamp, table: BlockId, preview: Option<(usize,f32)> }

impl Editor {
    #[cfg(feature="mobile-qa")]
    pub(crate) fn mobile_scroll_probe(&self) -> String {
        let top=self.list.logical_scroll_top();
        let tables=self.tables.hscroll.borrow().iter().map(|(id,(scroll,_))| {
            let rect=scroll.bounds();
            serde_json::json!({"id":id.0,"x":f32::from(scroll.offset().x),"rect":[f32::from(rect.origin.x),f32::from(rect.origin.y),f32::from(rect.size.width),f32::from(rect.size.height)]})
        }).collect::<Vec<_>>();
        let bounds=self.block_bounds.borrow();
        let mut blocks=vec![];
        self.core.doc.for_each_block(|b| { if let Some(rect)=bounds.get(&b.id) { blocks.push(serde_json::json!({"kind":format!("{:?}",b.kind),"text":b.text.text.chars().take(80).collect::<String>(),"rect":[f32::from(rect.origin.x),f32::from(rect.origin.y),f32::from(rect.size.width),f32::from(rect.size.height)]})); } });
        let cell = self.mobile_table_target().map(|(id,row,col)| {
            let range = self.core.cell_range().map(|(_,r)|[r.top,r.left,r.bottom,r.right]);
            let shape = self.core.table(id).map(|t|[t.rows.len(),t.ncols()]);
            let active = self.core.table(id).and_then(|t|t.rows.get(row)?.get(col));
            let text = active.map(|c|c.blocks.iter().map(|b|b.text.text.as_str()).collect::<Vec<_>>().join("\n"));
            let marks = active.into_iter().flat_map(|c|c.blocks.iter()).map(|block| {
                let bold = block.text.spans().filter_map(|(r,m)| m.bold.then_some([r.start,r.end])).collect::<Vec<_>>();
                use unicode_segmentation::UnicodeSegmentation;
                let cache = self.cache.borrow();
                let words = cache.get(&block.id).map(|layout| {
                    block.text.text.unicode_word_indices().take(24).map(|(start, word)| {
                        let boxes = layout.rects_for(start..start + word.len()).into_iter().map(|r|
                            [f32::from(r.left()), f32::from(r.top()), f32::from(r.size.width), f32::from(r.size.height)]
                        ).collect::<Vec<_>>();
                        serde_json::json!({"text":word,"boxes":boxes})
                    }).collect::<Vec<_>>()
                });
                let selection = self.core.sel;
                let offsets = (selection.anchor.block == block.id && selection.head.block == block.id)
                    .then_some([selection.anchor.offset.min(selection.head.offset),selection.anchor.offset.max(selection.head.offset)]);
                serde_json::json!({"block":block.id.0,"text":block.text.text,"bold":bold,"words":words,"selection":offsets})
            }).collect::<Vec<_>>();
            serde_json::json!({"row":row,"col":col,"range":range,"widths":self.core.table(id).map(|t|&t.col_widths),"shape":shape,"text":text,"marks":marks})
        });
        serde_json::json!({"touch_controls": &*self.touch_controls.hits.borrow(),"page":[top.item_ix as f32,f32::from(top.offset_in_item)],"tables":tables,"blocks":blocks,"cell":cell,"databaseOpen":self.table_open(),"outlineMode":format!("{:?}",self.layout.cat),"outlineRect":super::touch_native::catalogue_bounds(false),"outlineToggle":super::touch_native::catalogue_bounds(true),"pageMargins":[self.layout.ml,self.layout.mr],"outlineCount":self.cat_entries.len(),"outlineActive":self.cat_active.map(|id|id.0),"tableControls":super::touch_native::table_controls_probe(),"files":self.mobile_file_rects(),"images":self.mobile_image_probe(),"catalog":matches!(self.menu,Some(super::view::Menu::Add { .. })) || self.slash.is_some(),"catalog_items":self.slash_results().len(),"catalog_labels":self.slash_results().iter().map(|i|crate::settings::text(super::menus::SLASH_ITEMS[*i].label)).collect::<Vec<_>>(),"body_size":crate::editor_theme::body_size(),"code_size":crate::editor_theme::code_size(),"code_line":crate::editor_theme::code_line()}).to_string()
    }

    pub(crate) fn mobile_table_target(&self) -> Option<(BlockId,usize,usize)> {
        if let Some(s) = self.core.cell_sel { return self.core.table(s.table).map(|_| (s.table,s.anchor.0,s.anchor.1)); }
        let caret = self.core.cell_of(self.core.sel.head.block);
        if let Some(s) = self.core.block_sel {
            if s.anchor != s.head || self.core.table(s.head).is_none() { return None; }
            return Some(caret.filter(|(id,_,_)|*id == s.head).unwrap_or((s.head,0,0)));
        }
        caret
    }

    pub(crate) fn close_table_controls(&mut self, serial: u64) {
        if self.table_menu.as_ref().is_some_and(|m| m.stamp.serial == serial) { self.table_menu = None; }
    }

    pub(super) fn invalidate_table_controls(&mut self) {
        self.table_menu = None;
        self.format_menu = None;
        #[cfg(target_os="ios")]
        unsafe { fei_ios_dismiss_table_controls(); }
        super::media_mobile::dismiss_link_form();
        super::object_mobile::dismiss_form();
    }

    #[cfg(target_os = "ios")]
    pub(super) fn mobile_width_preview(&self) -> Option<(BlockId,usize,f32)> {
        let menu = self.table_menu.as_ref()?;
        let (col,width) = menu.preview?;
        Some((menu.table,col,width))
    }

    #[cfg(target_os = "ios")]
    pub(super) fn refresh_table_panel_after_history(&mut self,cx:&mut Context<Self>) {
        let Some(menu) = self.table_menu.as_ref() else { return };
        if menu.stamp.matches(self,menu.stamp.serial,"table") { return; }
        if self.mobile_table_target().is_some_and(|(id,_,_)|id == menu.table) {
            self.present_table_controls(cx);
        } else {
            self.invalidate_table_controls();
        }
    }

    pub(crate) fn present_table_controls(&mut self, cx: &mut Context<Self>) {
        let Some((id,row,col)) = self.mobile_table_target() else { self.invalidate_table_controls(); return };
        let Some(table) = self.core.table(id) else { return };
        if table.rows.is_empty() || table.ncols() == 0 { return; }
        let stamp = SelectionStamp::capture(self,"table");
        let serial = stamp.serial;
        self.table_menu = Some(MenuStamp { stamp,table: id,preview: None });
        self.format_menu = None;
        let mut sections = Vec::new();
        let mut section = |title: &str, actions: Vec<(&str,&str,bool,bool)>| {
            sections.push(serde_json::json!({"title": title,"actions": actions.into_iter().map(|(key,title,enabled,checked)|
                serde_json::json!({"key": key,"title": title,"enabled": enabled,"checked": checked,"destructive": key.starts_with("delete-"),"dismiss": key == "comment-cells"})).collect::<Vec<_>>() }));
        };
        let editable = !self.read_only && self.touch_edit_allowed(cx);
        let scope = self.core.cell_sel.map(|s| s.kind);
        section(tr("定位和选择","Cell and selection"),vec![
            ("select-cell",tr("选择单元格","Select cell"),true,self.core.cell_sel.is_some_and(|s| s.kind == CellSelKind::Range && s.anchor == s.head)),
            ("select-row",tr("选择当前行","Select row"),true,self.core.cell_sel.is_some_and(|s| s.kind == CellSelKind::Rows && s.anchor.0 == s.head.0)),
            ("select-column",tr("选择当前列","Select column"),true,self.core.cell_sel.is_some_and(|s| s.kind == CellSelKind::Cols && s.anchor.1 == s.head.1)),
            ("select-table",tr("选择整个表格","Select entire table"),true,scope == Some(CellSelKind::Table)),
            ("extend-right",tr("向右扩选单元格","Extend selection right"),self.core.cell_sel.map_or(col,|s| s.head.1)+1 < table.ncols(),false),
            ("extend-down",tr("向下扩选单元格","Extend selection down"),self.core.cell_sel.map_or(row,|s| s.head.0)+1 < table.rows.len(),false),
        ]);
        if self.can_comment(cx) {
            section(tr("批注","Comments"),vec![("comment-cells",tr("批注单元格","Comment on cells"),true,false)]);
        }
        if editable {
            section(tr("插入","Insert"),vec![
                ("row-before",tr("在上方插入行","Insert row above"),true,false),("row-after",tr("在下方插入行","Insert row below"),true,false),
                ("column-before",tr("在左侧插入列","Insert column left"),true,false),("column-after",tr("在右侧插入列","Insert column right"),true,false),
            ]);
            let cell = self.core.first_selected_cell().or_else(|| table.rows.get(row).and_then(|r| r.get(col)));
            let merged = cell.is_some_and(|c| c.colspan > 1 || c.rowspan > 1) && self.core.selected_cells().len() <= 1;
            section(tr("单元格","Cells"),vec![
                ("merge",tr("合并单元格","Merge cells"),self.core.selected_cells().len() >= 2,false),
                ("split",tr("拆分单元格","Split cell"),merged,false),
                ("vertical-top",tr("顶部对齐","Align top"),true,cell.is_some_and(|c| c.valign.is_none())),
                ("vertical-middle",tr("垂直居中","Align middle"),true,cell.is_some_and(|c| c.valign.as_deref() == Some("middle"))),
                ("vertical-bottom",tr("底部对齐","Align bottom"),true,cell.is_some_and(|c| c.valign.as_deref() == Some("bottom"))),
            ]);
            section(tr("表格样式","Table style"),vec![
                ("header-row",tr("标题行","Header row"),true,table.header_rows > 0),("header-column",tr("标题列","Header column"),true,table.header_col),
                ("distribute",tr("均分列宽","Distribute columns"),true,false),
                ("width-narrow",tr("当前列更窄","Narrow current column"),table.col_widths.get(col).is_some_and(|w| *w > crate::model::Table::MIN_WIDTH),false),
                ("width-wide",tr("当前列更宽","Widen current column"),true,false),
            ]);
            section(tr("排列","Arrange"),vec![
                ("row-up",tr("当前行上移","Move row up"),row > 0,false),("row-down",tr("当前行下移","Move row down"),row+1 < table.rows.len(),false),
                ("column-left",tr("当前列左移","Move column left"),col > 0,false),("column-right",tr("当前列右移","Move column right"),col+1 < table.ncols(),false),
            ]);
            section(tr("删除","Delete"),vec![
                ("delete-row",tr("删除选中行","Delete selected rows"),true,false),("delete-column",tr("删除选中列","Delete selected columns"),true,false),
                ("delete-table",tr("删除表格","Delete table"),true,false),
            ]);
            let background = cell.and_then(|c|c.bg.as_ref()).map(|c|crate::theme::bg_canon(&c.0));
            sections.insert(2,group("cell-appearance",tr("文字与颜色","Text and colors"),false,vec![
                submenu("cell-text",tr("文字样式","Text style"),"styles"),submenu("cell-paragraph",tr("段落样式","Paragraph style"),"paragraph"),
                submenu("background-palette",tr("单元格背景色","Cell background"),"cell-colors"),
            ]));
            sections.push(group("cell-colors",tr("单元格背景色","Cell background"),true,palette("background-color:",&crate::theme::CELL_BG_COLORS,background,crate::theme::bg_swatch)));
            sections.extend(self.native_format_sections("format:",true));
            // Derive the mixed state from the same set of real cells that receives the edit.
            let mut positions = self.core.selected_cells();
            if positions.is_empty() { positions.push((row,col)); }
            let cells: Vec<_> = positions.iter().filter_map(|&(r,c)| table.rows.get(r)?.get(c)).collect();
            for group in &mut sections {
                let Some(actions) = group["actions"].as_array_mut() else { continue };
                for action in actions {
                    let Some(key) = action["key"].as_str() else { continue };
                    let (matching,total) = match key {
                        "vertical-top" | "vertical-middle" | "vertical-bottom" => {
                            let value = key.trim_start_matches("vertical-");
                            (cells.iter().filter(|c| c.valign.as_deref().unwrap_or("top") == value).count(),cells.len())
                        }
                        "format:align-left" | "format:align-center" | "format:align-right" => {
                            let align = match key { "format:align-right" => crate::model::Align::Right, "format:align-center" => crate::model::Align::Center, _ => crate::model::Align::Left };
                            let blocks = cells.iter().flat_map(|c| c.blocks.iter());
                            (blocks.clone().filter(|b| b.align == align).count(),blocks.count())
                        }
                        _ => continue,
                    };
                    action["checked"] = serde_json::json!(matching != 0 && matching == total);
                    action["mixed"] = serde_json::json!(matching != 0 && matching < total);
                }
            }
        }
        let label = match scope {
            Some(CellSelKind::Table) => tr("整表","Entire table"),
            Some(CellSelKind::Rows) => tr("行选择","Row selection"),
            Some(CellSelKind::Cols) => tr("列选择","Column selection"),
            Some(CellSelKind::Range) => tr("单元格选择","Cell selection"),
            None => tr("单元格","Cell"),
        };
        if editable {
            let mut edit = super::format_mobile::control("edit-cell",tr("编辑当前单元格","Edit current cell"),false);
            edit["dismiss"] = serde_json::json!(true);
            sections[0]["actions"].as_array_mut().unwrap().insert(0,edit);
        }
        let request = serde_json::json!({"serial":serial,"title":tr("表格操作","Table controls"),"done":tr("完成","Done"),"close_command":"table-close",
            "row_count": table.rows.len(), "column_count": table.ncols(),
            "column_width": table.col_widths.get(col).filter(|_|editable),
            "context": format!("{} × {} · {} · {} {}, {} {}",table.rows.len(),table.ncols(),label,tr("行","row"),row+1,tr("列","column"),col+1),"sections":sections});
        #[cfg(target_os="ios")]
        self.dismiss_touch_menu();
        if !self.receive_touch_panel(&request, "table") {
            #[cfg(target_os="ios")]
            if let Ok(json) = std::ffi::CString::new(request.to_string()) { unsafe { fei_ios_present_table_controls(json.as_ptr()); } }
        }
    }

    pub(crate) fn mobile_table_action(&mut self, serial: u64, action: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(stamp) = self.table_menu.as_ref().filter(|m| m.stamp.serial == serial) else { return };
        let table_id = stamp.table;
        let valid = stamp.stamp.matches(self,serial,"table");
        let selection_only = matches!(action,"select-cell"|"select-row"|"select-column"|"select-table"|"extend-right"|"extend-down");
        let width_request = action.split_once(':').and_then(|(kind,n)| {
            let width = n.parse::<u16>().ok()?;
            (matches!(kind,"width-live"|"width-set") && width >= crate::model::Table::MIN_WIDTH as u16).then_some((kind,width as f32))
        });
        let known = width_request.is_some() || selection_only || matches!(action,"comment-cells"|"edit-cell"|"row-before"|"row-after"|"column-before"|"column-after"|"merge"|"split"|"delete-row"|"delete-column"|"delete-table"
            |"vertical-top"|"vertical-middle"|"vertical-bottom"|"width-narrow"|"width-wide"|"row-up"|"row-down"|"column-left"|"column-right"|"header-row"|"header-column"|"distribute")
            || action.starts_with("format:") || action.strip_prefix("background-color:").is_some_and(|v|crate::theme::CELL_BG_COLORS.contains(&if v == "none" { None } else { Some(v) }));
        if !valid || !known || (!selection_only && (self.read_only || !self.touch_edit_allowed(cx))) { self.invalidate_table_controls(); return; }
        let Some((table,row,col)) = self.mobile_table_target().filter(|t| t.0 == table_id) else { self.invalidate_table_controls(); return };
        if let Some((kind,width)) = width_request {
            if kind == "width-live" {
                if let Some(menu) = self.table_menu.as_mut() { menu.preview = Some((col,width)); }
                cx.notify();
            } else {
                self.table_menu = None;
                self.table_action(TableAction::Width { table,col,width },window,cx);
                self.present_table_controls(cx);
            }
            return;
        }
        self.table_menu = None;
        if action == "comment-cells" {
            let range = self.core.cell_range().map(|(_, range)| range)
                .unwrap_or_else(|| crate::model::CellRange::span((row, col), (row, col)));
            self.start_cell_comment(table, range, window, cx);
            return;
        }
        if action == "edit-cell" {
            self.core.cell_sel = None;
            self.core.clear_block_sel();
            if self.core.cell_of(self.core.sel.head.block) != Some((table,row,col)) {
                self.core.caret_in_cell(table,row,col);
            }
            crate::gpui_compat::focus(window,&self.focus,cx);
            self.changed(window,cx);
            window.request_virtual_keyboard();
            #[cfg(target_os="ios")]
            gpui_mobile::show_keyboard();
            cx.notify();
            return;
        }
        let Some(t) = self.core.table(table) else { return };
        let (nr,nc) = (t.rows.len(),t.ncols());
        let span = t.rows.get(row).and_then(|r| r.get(col)).map(|c| (c.rowspan as usize,c.colspan as usize)).unwrap_or((1,1));
        let width = t.col_widths.get(col).copied().unwrap_or(120.);
        let old = self.core.cell_sel;
        let cell = CellSel { table,anchor:(row,col),head:(row,col),kind:CellSelKind::Range };
        let scoped = |kind| CellSel { kind, ..old.filter(|s| s.kind == kind).unwrap_or(cell) };
        let mut select = cell;
        match action {
            "select-cell" => {},
            "select-row" | "delete-row" | "row-up" | "row-down" => { select = scoped(CellSelKind::Rows); },
            "select-column" | "delete-column" | "column-left" | "column-right" => { select = scoped(CellSelKind::Cols); },
            "select-table" | "delete-table" => { select.kind = CellSelKind::Table; },
            "extend-right" | "extend-down" => {
                select = scoped(CellSelKind::Range);
                if action == "extend-right" { select.head.1 = (select.head.1+1).min(nc-1); }
                else { select.head.0 = (select.head.0+1).min(nr-1); }
            }
            _ => { select = old.unwrap_or(cell); }
        }
        let previous = self.core.sel;
        let inserting = matches!(action,"row-before"|"row-after"|"column-before"|"column-after");
        // A native text selection inside the cell owns its character range until
        // the user explicitly selects a cell, row, column, or block.
        let cell_address = Some((table,row,col));
        let selected_text = action.starts_with("format:") && old.is_none()
            && !self.core.in_block_mode() && !previous.is_collapsed()
            && self.core.cell_of(previous.anchor.block) == cell_address
            && self.core.cell_of(previous.head.block) == cell_address;
        if !inserting && !selected_text {
            self.core.select_cells(select);
            if self.core.cell_of(previous.head.block) == self.core.cell_of(self.core.sel.head.block) { self.core.sel = previous; }
        }
        if let Some(name) = action.strip_prefix("format:") {
            if self.apply_native_format(name,false,window,cx) { self.present_table_controls(cx); } else { self.invalidate_table_controls(); }
            return;
        }
        let command = match action {
            "row-before" => Some(TableAction::Insert { table,cols:false,at:row }),
            "row-after" => Some(TableAction::Insert { table,cols:false,at:(row+span.0).min(nr) }),
            "column-before" => Some(TableAction::Insert { table,cols:true,at:col }),
            "column-after" => Some(TableAction::Insert { table,cols:true,at:(col+span.1).min(nc) }),
            "merge" => Some(TableAction::Merge), "split" => Some(TableAction::Unmerge),
            "delete-row" | "delete-column" | "delete-table" => Some(TableAction::DeleteSelected),
            "vertical-top" => Some(TableAction::Vertical(None)),"vertical-middle" => Some(TableAction::Vertical(Some("middle"))),"vertical-bottom" => Some(TableAction::Vertical(Some("bottom"))),
            value if value.starts_with("background-color:") => Some(TableAction::Background(value.strip_prefix("background-color:").filter(|v|*v != "none").map(|v|ColorName(v.into())))),
            "width-narrow" | "width-wide" => Some(TableAction::Width { table,col,width:width+if action == "width-narrow" { -32. } else { 32. } }),
            "row-up" | "column-left" => { let r = select.raw(self.core.table(table).unwrap()); Some(TableAction::Move(if action == "row-up" { r.top.saturating_sub(1) } else { r.left.saturating_sub(1) })) },
            "row-down" | "column-right" => { let r = select.raw(self.core.table(table).unwrap()); Some(TableAction::Move(if action == "row-down" { (r.bottom+2).min(nr) } else { (r.right+2).min(nc) })) },
            _ => None,
        };
        if let Some(command) = command {
            self.table_action(command,window,cx);
            if inserting && self.core.cell_of(previous.head.block).is_some_and(|p| p.0 == table) { self.core.sel = previous; }
        }
        else if let Some(command) = match action { "header-row"=>Some(BlockAct::HeaderRow),"header-column"=>Some(BlockAct::HeaderCol),"distribute"=>Some(BlockAct::DistributeCols),_=>None } {
            self.block_menu_action(table,command,window,cx);
        } else { cx.notify(); }
        if self.mobile_table_target().is_some_and(|(id,_,_)| id == table) {
            self.present_table_controls(cx);
        } else {
            self.invalidate_table_controls();
        }
    }
}

#[cfg(target_os = "ios")]
unsafe extern "C" {
    fn fei_ios_present_table_controls(json: *const std::ffi::c_char);
    fn fei_ios_dismiss_table_controls();
}
