//! Device-local library navigation. Only identifiers are retained. Reopening
//! a document still goes through the normal store and shared-access checks.
use crate::{app::{View, Workspace}, home::HomeTab};
use gpui::{Context, Window};
use serde::{Deserialize, Serialize};

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct LibraryLocation {
    scope: String,
    folder: Option<String>,
    document: Option<String>,
    collection: Option<String>,
}

impl Workspace {
    fn library_location_path(&self) -> std::path::PathBuf {
        self.store.root().join(".library-window.json")
    }

    pub(crate) fn remember_library_location(&mut self) {
        if self.quick_note || self.is_shared() || !self.store.is_session() { return; }
        if !matches!(self.view, View::Home | View::Folder | View::Doc) { return; }
        if self.view == View::Doc && self.current.is_none() { return; }
        let scope = match self.home.tab { HomeTab::Recent => "personal", HomeTab::Starred => "favorites", HomeTab::Shared => "shared" };
        let folder = (self.view != View::Home).then_some(self.folder_current.as_ref()).flatten();
        let document = (self.view == View::Doc).then_some(self.current.as_ref()).flatten();
        let collection = (self.home.tab == HomeTab::Shared).then_some(self.sharing.collection.as_ref()).flatten();
        if self.last_library_location.as_ref().is_some_and(|saved| saved.scope == scope && saved.folder.as_ref() == folder
            && saved.document.as_ref() == document && saved.collection.as_ref() == collection) { return; }
        let loc = LibraryLocation {scope:scope.into(), folder:folder.cloned(), document:document.cloned(), collection:collection.cloned()};
        let path = self.library_location_path();
        let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
        let saved = serde_json::to_vec(&loc).ok().is_some_and(|bytes| std::fs::write(&temporary,bytes).and_then(|_| std::fs::rename(&temporary,&path)).is_ok());
        if saved { self.last_library_location = Some(loc); }
        else { let _ = std::fs::remove_file(&temporary); }
    }

    pub(crate) fn restore_library_location(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.is_shared() || !self.store.is_session() { return false; }
        let Some(place) = std::fs::read(self.library_location_path()).ok().and_then(|data|serde_json::from_slice::<LibraryLocation>(&data).ok()) else { return false; };
        let tab = match place.scope.as_str() {
            "personal" => HomeTab::Recent, "favorites" => HomeTab::Starred,
            "shared" if !crate::cloud_restore::local_only() => HomeTab::Shared, _ => HomeTab::Recent,
        };
        let folder = place.folder.filter(|id| self.entries.iter().any(|e| &e.id == id && e.meta.folder.is_some()));
        self.home.tab = tab;
        if tab == HomeTab::Shared { self.sharing.collection = place.collection.filter(|id|self.collection_exists(id,cx)); }
        self.folder_current = folder.clone();
        let target = place.document.filter(|id| self.entries.iter().any(|e| &e.id == id)).or(folder);
        if target.is_none_or(|id| !self.try_open(&id,window,cx)) { self.view = View::Home; }
        true
    }
}
