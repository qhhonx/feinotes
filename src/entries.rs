//! `Workspace.entries`: every page and folder the window shows. Read as a
//! slice; changed only through `set`, `edit` and `take`, each of which gives
//! it a new `generation`. The sidebar's rows and the folder page's cards are rebuilt when `generation`
//! moves, instead of hashing every entry each frame to find out.
//!
//! The list is shared: windows on the same library hold one copy (`SharedStore::rows`), and a
//! window's own change copies it first (`edit`). 15,000 entries are about 14 MB.
use crate::store::Entry;
use std::sync::{Arc, atomic::{AtomicU64, Ordering}};

/// One counter for every list, so a list replaced whole never comes back to a
/// number a cache has seen.
static GEN: AtomicU64 = AtomicU64::new(1);
fn next() -> u64 { GEN.fetch_add(1, Ordering::Relaxed) }

pub struct Entries { list: Arc<Vec<Entry>>, generation: u64 }

impl Default for Entries { fn default() -> Self { Entries { list: Arc::default(), generation: next() } } }

impl From<Vec<Entry>> for Entries { fn from(list: Vec<Entry>) -> Self { Arc::new(list).into() } }
impl From<Arc<Vec<Entry>>> for Entries {
    fn from(mut list: Arc<Vec<Entry>>) -> Self {
        localize_system_titles(&mut list, crate::settings::clipper_inbox_name());
        Entries { list, generation: next() }
    }
}

fn localize_system_titles(list: &mut Arc<Vec<Entry>>, title: &str) -> bool {
    let needs_title = |entry: &Entry| entry.meta.has_system_clipper_title(&entry.id) && entry.title != title;
    if !list.iter().any(needs_title) { return false; }
    for entry in Arc::make_mut(list).iter_mut().filter(|entry| needs_title(entry)) {
        entry.title = title.into();
    }
    true
}

impl Entries {
    /// Moves with every change: equal means the same entries.
    pub fn generation(&self) -> u64 { self.generation }
    /// The list replaced is freed off the main thread: 15,000 entries take milliseconds.
    pub fn set(&mut self, list: impl Into<Arc<Vec<Entry>>>) {
        let mut list = list.into();
        localize_system_titles(&mut list, crate::settings::clipper_inbox_name());
        fdl_core::drop_later::drop_later(std::mem::replace(&mut self.list, list));
        self.generation = next();
    }
    pub(crate) fn refresh_system_titles(&mut self) -> bool {
        if !localize_system_titles(&mut self.list, crate::settings::clipper_inbox_name()) { return false; }
        self.generation = next();
        true
    }
    /// To change them in place, copied first while another window shares them; counts as a
    /// change whether or not one is made.
    pub fn edit(&mut self) -> &mut Vec<Entry> {
        self.generation = next();
        if Arc::get_mut(&mut self.list).is_none() { let mine = Arc::new((*self.list).clone()); fdl_core::drop_later::drop_later(std::mem::replace(&mut self.list, mine)); }
        Arc::get_mut(&mut self.list).expect("just made our own")
    }
    pub fn take(&mut self) -> Vec<Entry> { self.generation = next(); Arc::try_unwrap(std::mem::take(&mut self.list)).unwrap_or_else(|l| (*l).clone()) }
    /// The list itself, for another window to hold too.
    pub fn shared(&self) -> Arc<Vec<Entry>> { self.list.clone() }
}

impl crate::app::Workspace {
    /// A change the library made to a row (a visit, `touch`): made once, and every other window
    /// holding the same list takes the new one, so they keep sharing it instead of each window
    /// copying the whole list for one row. Theirs after this update (one may be updating now).
    pub(crate) fn edit_rows_everywhere(&mut self, cx: &mut gpui::Context<Self>, f: impl FnOnce(&mut Vec<Entry>)) {
        let old = self.entries.shared();
        // (this window's and `old`: no other window holds it)
        if Arc::strong_count(&old) <= 2 { drop(old); return f(self.entries.edit()) }
        f(self.entries.edit());
        share_rows(cx, old, self.entries.shared());
    }
}

/// Every window takes `rows` (the library listed again), after this update, unless it holds them already.
pub(crate) fn share_with_all(cx: &mut gpui::App, rows: Arc<Vec<Entry>>) {
    cx.defer(move |cx| for handle in cx.windows().into_iter().filter_map(|w| w.downcast::<crate::app::Workspace>()) {
        let _ = handle.update(cx, |ws, _, cx| if !Arc::ptr_eq(&ws.entries.shared(), &rows) { ws.entries.set(rows.clone()); ws.sort(); cx.notify(); });
    });
}

/// Every window holding `old` takes `rows` instead, after this update: windows on the same
/// library then hold one list (`edit_rows_everywhere`, a window opened, `loading::begin`).
pub(crate) fn share_rows(cx: &mut gpui::App, old: Arc<Vec<Entry>>, rows: Arc<Vec<Entry>>) {
    cx.defer(move |cx| {
        for handle in cx.windows().into_iter().filter_map(|w| w.downcast::<crate::app::Workspace>()) {
            let _ = handle.update(cx, |ws, _, cx| if Arc::ptr_eq(&ws.entries.shared(), &old) { ws.entries.set(rows.clone()); ws.sort(); cx.notify(); });
        }
    });
}

/// The order of the window's rows: most recently modified first (`Workspace::sort`, `SharedStore::rows`).
pub fn newest_first(a: &Entry, b: &Entry) -> std::cmp::Ordering { b.meta.modified.cmp(&a.meta.modified).then_with(|| a.id.cmp(&b.id)) }

impl std::ops::Deref for Entries {
    type Target = [Entry];
    fn deref(&self) -> &[Entry] { &self.list }
}

impl<'a> IntoIterator for &'a Entries {
    type Item = &'a Entry;
    type IntoIter = std::slice::Iter<'a, Entry>;
    fn into_iter(self) -> Self::IntoIter { self.list.iter() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str) -> Entry { Entry { id: id.into(), meta: Default::default(), title: String::new(), icon: None, body: "".into(), reminders: vec![], links: vec![], note: None, top: String::new() } }

    #[test]
    fn clipper_title_is_localized_only_for_the_registered_system_folder() {
        let mut inbox = entry("inbox");
        inbox.title = "Clip Inbox".into();
        inbox.meta.folder = Some(inbox.title.clone());
        inbox.meta.clipper_inbox_title = Some(crate::store::ClipperInboxTitle::System { id: inbox.id.clone(), name: inbox.title.clone() });
        let mut copy = inbox.clone();
        copy.id = "copy".into();
        let mut custom = inbox.clone();
        custom.meta.rename_folder("Clip Inbox");
        let mut list = Arc::new(vec![inbox, copy, custom]);
        assert!(localize_system_titles(&mut list, "剪存收件箱"));
        assert_eq!(list.iter().map(|e| e.title.as_str()).collect::<Vec<_>>(), ["剪存收件箱", "Clip Inbox", "Clip Inbox"]);
        assert_eq!(crate::store::FileState::of(&list[0]).title, "Clip Inbox");
        assert!(localize_system_titles(&mut list, "剪存收件匣"));
        assert_eq!(list[0].title, "剪存收件匣");
    }

    #[test]
    fn every_change_moves_the_generation() {
        let mut e = Entries::default();
        let mut seen = vec![e.generation()];
        let mut moved = |e: &Entries| { assert!(!seen.contains(&e.generation()), "a generation came back"); seen.push(e.generation()); };
        e.set(vec![entry("a"), entry("b")]); moved(&e);
        e.edit().push(entry("c")); moved(&e);
        e.edit()[0].title = "A".into(); moved(&e);
        e.edit().retain(|x| x.id != "b"); moved(&e);
        let all = e.take(); moved(&e);
        assert_eq!(all.len(), 2);
        // A list made anew does not repeat an old number either.
        let f = Entries::default(); moved(&f);
        // Shared with another window, a change copies: the other keeps its list.
        let mut e: Entries = vec![entry("a")].into();
        let other = e.shared();
        e.edit()[0].title = "A".into(); moved(&e);
        assert_eq!((other[0].title.as_str(), e[0].title.as_str()), ("", "A"));
        // Reading changes nothing.
        let g = e.generation();
        let _ = (e.len(), e.iter().count(), e.first());
        assert_eq!(e.generation(), g);
    }

    /// Two windows on the same rows (`SharedStore::rows`): one deleting, sorting or adding
    /// leaves the other's list as it was.
    #[test]
    fn windows_sharing_rows_change_their_own() {
        let rows = std::sync::Arc::new(vec![entry("a"), entry("b"), entry("c")]);
        let ids = |e: &Entries| e.iter().map(|x| x.id.clone()).collect::<Vec<_>>();
        let (mut one, two): (Entries, Entries) = (rows.clone().into(), rows.clone().into());
        one.edit().retain(|x| x.id != "b");
        one.edit().sort_by(|a, b| b.id.cmp(&a.id));
        one.edit().push(entry("d"));
        assert_eq!(ids(&one), ["c", "a", "d"]);
        assert_eq!(ids(&two), ["a", "b", "c"]);
        assert_eq!(rows.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(), ["a", "b", "c"]);
        // Taken whole, the other window's list stays too.
        let mut three: Entries = rows.clone().into();
        assert_eq!(three.take().len(), 3);
        assert_eq!(ids(&two), ["a", "b", "c"]);
    }
}
