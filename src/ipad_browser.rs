//! The workspace browser remains independent of the live document view.
use crate::{app::{Workspace,View}, settings::{self,tr,display_title}};
use gpui::*;
use std::{cell::RefCell,collections::HashMap};

thread_local! { static QUERIES: RefCell<HashMap<String,String>> = RefCell::new(HashMap::new()); }

pub(crate) fn scope(w: &Workspace,cx: &App) -> String { format!("{:?}|{:?}|{:?}|{:?}",if w.mobile_personal_browser(cx) { crate::store::Store::root_dir() } else { w.store.root().to_path_buf() },w.folder_current,w.home.tab,w.sharing.collection) }

fn entries(w: &Workspace,cx: &App) -> Vec<crate::store::Entry> { w.mobile_visible_entries(cx) }

pub(crate) fn project(w: &Workspace,cx: &App) -> Option<serde_json::Value> {
    if !unsafe { crate::ipad::fei_ios_supports_workspace_browser() } { return None; }
    let personal = !w.is_shared() || w.mobile_personal_browser(cx);
    let shared = personal && w.home.tab==crate::home::HomeTab::Shared;
    let mut path = if shared { w.mobile_collection_path(cx) } else { vec![] };
    if path.is_empty() && w.folder_current.is_some() {
        let personal_entries = (personal && w.is_shared()).then(||w.personal_navigation_entries(cx));
        let entries = personal_entries.as_deref().unwrap_or(&w.entries);
        let mut folder = w.folder_current.clone();
        while let Some(id) = folder {
            if path.iter().any(|(seen,_)|seen==&id) { break; }
            let Some(entry) = entries.iter().find(|entry|entry.id==id && entry.meta.folder.is_some()) else { break; };
            let favorite_root=w.mobile_navigation.favorite_folder.as_deref()==Some(id.as_str());
            path.push((id,display_title(&entry.title)));
            if favorite_root {break;}
            folder = entry.meta.parent.clone();
        }
        path.reverse();
    }
    let from_favorites=path.first().is_some_and(|(id,_)|Some(id)==w.mobile_navigation.favorite_folder.as_ref());
    let folder = path.last().map(|(id,_)|id.clone());
    let title = path.last().map(|(_,title)|title.clone()).unwrap_or_else(|| if w.home.tab==crate::home::HomeTab::Recent {tr("文档库","Library")}else{w.home.tab.library_title()}.into());
    let path = path.into_iter().map(|(id,title)|serde_json::json!({"key":format!("folder:{id}"),"title":title})).collect::<Vec<_>>();
    let query = w.query(cx);
    let notice = w.mobile_list_notice();
    let visible=entries(w,cx);
    let counts=w.folder_counts(&visible,cx);
    let rows = visible.into_iter().map(|entry|serde_json::json!({"id":entry.id,"title":display_title(&entry.title),"folder":entry.meta.folder.is_some(),"pinned":entry.meta.pinned,"reorderable":w.mobile_row_reorderable(&entry),
        "shared_badge":!w.mobile_shared_list_context(cx) && w.published_document_share(&entry,cx),"shared_folder":w.mobile_folder_share_mark(&entry,cx),"unread_update":shared && w.shared_document_unread(&entry.id,cx),
        "clipper_destination":entry.meta.clipper_destination && entry.meta.share_root.is_none(),
        "summary":if let Some(count)=counts.get(&entry.id) { crate::localized_format!("{} 个项目","{} items",count) } else { crate::mobile::list_summary(&entry.body,&query) }})).collect::<Vec<_>>();
    Some(serde_json::json!({"folder":folder,"favorites":from_favorites || w.home.tab==crate::home::HomeTab::Starred,"shared":shared,"personal":personal,"can_create":if personal { !shared && w.home.tab == crate::home::HomeTab::Recent } else { w.can_create_in_shared_folder(folder.as_deref(),cx) },"title":title,"path":path,
        "listing":{"favorite_count":w.favorite_entries(cx).len(),"shared_origin":w.home.shared_origin,"kind":if shared { "shared" } else { "notes" },"can_select":w.mobile_can_select(cx),"can_sort":w.mobile_can_sort(cx),"can_reorder":w.mobile_can_reorder(cx),"shared_create":shared && folder.is_none() && query.is_empty() && !crate::cloud_restore::local_only(),"sort_rule":w.mobile_sort_key(cx),"folders_first":w.mobile_folders_first(cx),"selection":w.mobile_batch_state(cx),"shared_count":w.shared_entries(cx).len(),"notice_kind":notice.map(|(kind, _)| kind),"interface_size":settings::prefs().ui_font,"notice":notice.map(|(_, text)| text),"scope":scope(w,cx),"query":w.search.read(cx).text,"tab":match w.home.tab { crate::home::HomeTab::Starred=>1,crate::home::HomeTab::Shared=>2,_=>0 },"shared_available":!crate::cloud_restore::local_only(),"tabs":folder.is_none() && query.is_empty() && personal,
        "empty":if !query.is_empty() { tr("没有找到匹配的结果","No matching documents") } else if w.home.tab==crate::home::HomeTab::Starred { tr("暂无收藏文档","No favorite documents yet") } else if w.home.tab==crate::home::HomeTab::Shared { tr("暂无共享文档。你可以从菜单接受邀请，或邀请他人一起编辑文档。","No shared documents yet. Accept an invitation from the menu, or invite someone to edit a document with you.") } else { tr("点新建按钮创建文档","Tap New to start a document") },"rows":rows}}))
}

fn select_scope(w: &mut Workspace,target: String,window: &mut Window,cx: &mut Context<Workspace>) {
    let folder = target.strip_prefix("folder:").map(str::to_owned);
    if let Some(id) = &folder {
        if !w.collection_exists(id,cx) && !w.entries.iter().chain(w.personal_navigation_entries(cx).iter()).any(|e|&e.id==id&&e.meta.folder.is_some()) { return; }
    } else if !matches!(target.as_str(),"all"|"favorites"|"shared") { return; }
    if target == "shared" && crate::cloud_restore::local_only() { return; }
    let keep_editor = w.mobile_personal_browser(cx);
    if w.is_shared() && !keep_editor && folder.as_ref().is_none_or(|id|!w.entries.iter().any(|e|&e.id==id)) {
        w.personal_action(window,cx,move|w,window,cx|select_scope(w,target,window,cx)); return;
    }
    let retry = target.clone();
    if !keep_editor && !w.save_before(cx,move|w,window,cx|select_scope(w,retry,window,cx)) { return; }
    w.cancel_shared_open();
    QUERIES.with(|queries|queries.borrow_mut().insert(scope(w,cx),w.search.read(cx).text.clone()));
    w.mobile_batch=None; w.batch=None;
    let (collection,folder) = if folder.as_ref().is_some_and(|id|w.collection_exists(id,cx)) { (folder,None) } else { (None,folder) };
    w.home.tab = if target=="shared" || collection.is_some() { crate::home::HomeTab::Shared } else if target=="favorites" { crate::home::HomeTab::Starred } else { crate::home::HomeTab::Recent };
    w.sharing.collection=collection;
    if folder.is_none() { w.mobile_navigation.favorite_folder=None; }
    w.folder_current=folder;
    let query=QUERIES.with(|queries|queries.borrow().get(&scope(w,cx)).cloned().unwrap_or_default());
    w.search.update(cx,|field,cx|field.set_text(&query,cx));
    if keep_editor {
        w.remember_personal_browser(cx);
        cx.notify();
    } else {
        w.mobile_navigation.links.clear(); w.mobile_navigation.trash=None;
        w.show_view(if w.folder_current.is_some(){View::Folder}else{View::Home},cx);
    }
}

pub(crate) fn command(w:&mut Workspace,action:&str,value:Option<&str>,id:Option<&str>,expected:Option<&str>,window:&mut Window,cx:&mut Context<Workspace>) {
    if !unsafe { crate::ipad::fei_ios_supports_workspace_browser() } || w.library_switching || w.store.file_task_busy() || w.file_history.busy
        || w.confirm.is_some() || expected!=Some(scope(w,cx).as_str()) { return; }
    match action {
        "browse-scope" if value == Some("shared-origin") => {
            if w.current_room(cx).is_some_and(|room|room.scope.folder && w.folder_current.as_ref() == Some(&room.scope.note)) {
                w.mobile_return_from_share(window,cx);
            }
        }
        "browse-scope"=>if let Some(value)=value { select_scope(w,value.into(),window,cx); },
        "browse-search"=>if let Some(value)=value {
            w.cancel_shared_open();
            w.search.update(cx,|field,cx|field.set_text(value,cx));
            if w.mobile_personal_browser(cx) { w.remember_personal_browser(cx); }
            cx.notify();
        },
        "browse-open"=>if let Some(id)=id { if let Some(entry)=entries(w,cx).iter().find(|e|e.id==id) { if entry.meta.folder.is_some() && w.shared_list_room(id,cx).is_none() {
            if w.home.tab==crate::home::HomeTab::Starred && w.folder_current.is_none() { w.mobile_navigation.favorite_folder=Some(id.to_owned()); }
            select_scope(w,format!("folder:{id}"),window,cx); } else { w.mobile_open_entry(id,window,cx); } } },
        "browse-new-folder"=>if let Some(name)=value.map(str::trim).filter(|v|!v.is_empty()) {
            if (!w.is_shared() || w.mobile_personal_browser(cx)) && w.home.tab!=crate::home::HomeTab::Recent { return; }
            if w.mobile_personal_browser(cx) {
                let name=name.to_owned(); let id=id.map(str::to_owned);
                w.personal_action(window,cx,move|w,window,cx|{ let expected=scope(w,cx); command(w,"browse-new-folder",Some(&name),id.as_deref(),Some(&expected),window,cx); });
                return;
            }
            let parent=id.map(str::to_owned).or_else(||w.folder_current.clone());
            w.new_folder(crate::folders::CreateTarget::Library(parent),Some(name.to_owned()),window,cx);
        },
        "browse-import" if !w.is_shared() || w.mobile_personal_browser(cx) =>
            w.personal_action(window,cx,|w,window,cx|w.open_import(window,cx)),
        "browse-compose" if value == Some("database") => {
            if !w.is_shared() && w.home.tab == crate::home::HomeTab::Recent { w.create_table(w.folder_current.clone(),window,cx); }
        }
        "browse-compose" if value == Some("board") => {
            let parent = w.folder_current.clone();
            if w.is_shared() && !w.mobile_personal_browser(cx) {
                w.create_board(parent,window,cx);
            } else if w.home.tab == crate::home::HomeTab::Recent {
                w.personal_action(window,cx,move|w,window,cx|w.create_board(parent,window,cx));
            }
        }
        "browse-compose" if w.mobile_personal_browser(cx) => {
            let parent = (w.home.tab==crate::home::HomeTab::Recent).then(||w.folder_current.clone()).flatten();
            w.personal_action(window,cx,move|w,window,cx|w.create_doc(false,parent,window,cx));
        }
        "browse-compose" => {
            let parent = if w.is_shared() || w.home.tab==crate::home::HomeTab::Recent { w.folder_current.clone() } else { None };
            w.create_doc(false,parent,window,cx);
        }
        _=>{}
    }
}
