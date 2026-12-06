//! Shared code-block controls for desktop headers and the native mobile form.
use super::{core,view::Editor};
use crate::model::{BlockId,BlockKind};
use gpui::*;

impl Editor {
    pub(super) fn toggle_code_wrap(&mut self, id: BlockId, window: &mut Window, cx: &mut Context<Self>) {
        if self.read_only { return; }
        self.core.checkpoint(core::EditKind::Other);
        if let Some(b) = self.core.block_mut(id) && let BlockKind::Code { wrap,.. } = &mut b.kind { *wrap = !*wrap; }
        self.changed_preserving_viewport(window,cx);
    }

    pub(super) fn set_code_fold(&mut self, id: BlockId, folded: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.core.set_code_folded(id, folded) {
            self.keep_read_only_fold();
            self.changed_preserving_viewport(window, cx);
        }
    }

    pub(super) fn copy_code(&mut self, id: BlockId, cx: &mut Context<Self>) {
        let Some(block) = self.core.block(id).filter(|b|matches!(b.kind,BlockKind::Code { .. })) else {return};
        #[cfg(all(target_family="wasm",feature="web-sync"))]
        {
            let pending=crate::browser_sync::write_code_clipboard(&block.text.text);
            cx.spawn(async move |this,cx| {
                let ok=wasm_bindgen_futures::JsFuture::from(pending).await.is_ok();
                let _=this.update(cx,|ed,cx| {
                    let msg=if ok {crate::settings::tr("已复制","Copied")} else {crate::settings::tr("无法写入剪贴板，请检查浏览器权限。","Could not write to the clipboard. Check browser permissions.")};
                    ed.toast(msg,cx);
                });
            }).detach();
        }
        #[cfg(not(all(target_family="wasm",feature="web-sync")))]
        {
            cx.write_to_clipboard(ClipboardItem::new_string(block.text.text.clone()));
            if crate::ui::touch_editor_controls() {self.toast(crate::settings::tr("已复制","Copied"),cx);}
        }
    }
}

impl Editor {
    #[cfg(target_os = "ios")]
    pub(crate) fn has_code_blocks(&self) -> bool {
        let mut found = false;
        self.core.doc.for_each_block(|block| { found |= matches!(block.kind,BlockKind::Code { .. }); });
        found
    }

    pub(super) fn open_native_code(&mut self, block: BlockId, language: bool, cx: &mut Context<Self>) {
        if !matches!(self.core.kind_of(block),Some(BlockKind::Code { .. })) { return; }
        self.lang_field.update(cx,|f,cx|f.set_text("",cx));
        self.menu = Some(super::view::Menu::NativeCode { block,language });
        self.present_native_object(cx);
    }

    pub(super) fn native_code_request(&self, block: BlockId, language: bool, cx: &App) -> Option<serde_json::Value> {
        use super::object_mobile::field;
        use crate::settings::tr;
        use serde_json::json;
        let Some(BlockKind::Code { caption,lang,wrap,show_code }) = self.core.kind_of(block) else { return None };
        let editable = !self.read_only && self.touch_edit_allowed(cx);
        let mut name = field("caption",tr("名称","Name"),"text",caption.as_deref().unwrap_or(crate::settings::text(super::caption::CODE_CAPTION)));
        name["enabled"] = json!(editable);
        let mut languages = field("language",tr("语言","Language"),"choice",lang);
        languages["enabled"] = json!(editable);
        let query = &self.lang_field.read(cx).text;
        languages["options"] = json!(super::menus::filter_languages(query).into_iter().map(|name|json!({"value":name,"title":name})).collect::<Vec<_>>());
        languages["search_key"] = json!("language-search");
        languages["search_text"] = json!(query);
        languages["search_placeholder"] = json!(tr("搜索语言","Search languages"));
        let mut wrapping = field("wrap",tr("自动换行","Wrap lines"),"toggle",if *wrap { "true" } else { "false" });
        wrapping["enabled"] = json!(editable);
        let mut fields = vec![name,languages];
        if lang == crate::mermaid::LANG && crate::mermaid::SUPPORTED {
            let mut view = field("code-view",tr("视图","View"),"choice",if *show_code {"source"} else {"diagram"});
            view["enabled"] = json!(editable);
            view["options"] = json!([{"value":"source","title":tr("源码","Source")},{"value":"diagram","title":tr("图表","Diagram")}]);
            fields.push(view);
        }
        fields.extend([wrapping,
            field("folded",tr("折叠代码","Fold code"),"toggle",if self.core.block(block).is_some_and(|b| b.folded) { "true" } else { "false" }),
            field("copy",tr("复制代码","Copy code"),"action","")]);
        Some(json!({"kind":"code","title":tr("代码块工具","Code tools"),"live":true,"initial":(language && editable).then_some("language"),"fields":fields}))
    }

    pub(super) fn mobile_code_event(&mut self, block: BlockId, action: &str, edit: Option<(&str,&str)>, window: &mut Window, cx: &mut Context<Self>) {
        use super::view::Menu;
        match action {
            "object-close" | "object-submit"=>{ self.menu = None; crate::gpui_compat::focus(window,&self.focus,cx); cx.notify(); },
            "object-action" if edit == Some(("copy",""))=>{
                self.copy_code(block,cx);
                cx.notify();
            }
            "object-edit"=>match edit {
                Some(("caption",value))=>self.set_caption_text(block,value, cx),
                Some(("language-search",value))=>self.lang_field.update(cx,|f,cx|f.set_text(value,cx)),
                Some(("language",value)) if crate::lang::LANGS.iter().any(|(name,_,_)|*name == value)=>{
                    let from_shortcut = crate::ui::document_touch_layout() && matches!(self.menu,Some(Menu::NativeCode { language:true,.. }));
                    self.set_lang(block,value,window,cx);
                    if from_shortcut { self.format_menu=None; self.touch_controls.reset(); }
                    else { self.menu=Some(Menu::NativeCode { block,language:false }); }
                },
                Some(("code-view",value @ ("source" | "diagram"))) if !self.read_only && !self.composing() && matches!(self.core.kind_of(block),Some(BlockKind::Code { lang,show_code,.. }) if lang == crate::mermaid::LANG && *show_code != (value == "source")) => self.toggle_diagram(block,window,cx),
                Some(("wrap",value)) if value == "true" || value == "false"=>if matches!(self.core.kind_of(block),Some(BlockKind::Code { wrap,.. }) if *wrap != (value == "true")) { self.toggle_code_wrap(block,window,cx); },
                Some(("folded",value)) if value == "true" || value == "false"=>self.set_code_fold(block, value == "true", window, cx),
                _=>{},
            },
            _=>{},
        }
    }
}
