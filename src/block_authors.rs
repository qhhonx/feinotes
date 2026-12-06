//! Verified authors of surviving text and inserted content in a shared document.
use std::{collections::HashMap, mem::Discriminant, ops::Range};
use crate::model::{BlockId, BlockKind};

pub(crate) type View = HashMap<BlockId, BlockAuthors>;

#[cfg_attr(not(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync")), allow(dead_code))]
#[derive(Debug, PartialEq)]
pub(crate) enum BlockAuthors {
    Text(Paragraph),
    Insertion { kind: Discriminant<BlockKind>, author: Author },
}

#[derive(Debug, PartialEq)]
pub(crate) struct Paragraph {
    pub text: String,
    pub authors: Vec<Author>,
    pub marks: Vec<(Range<usize>, usize)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Author {
    identity: String,
    pub name: Option<String>,
    pub own: bool,
    color: usize,
}

const COLORS: [&str; 7] = ["green", "purple", "orange", "red", "yellow", "blue", "gray"];

impl Author {
    pub(crate) fn id(&self) -> &str { &self.identity }

    pub(crate) fn label(&self) -> String {
        if self.own { return crate::settings::tr("你", "You").into(); }
        self.name.clone().unwrap_or_else(|| crate::localized_format!("协作者 {}", "Collaborator {}", &self.identity[..6]))
    }

    pub(crate) fn color(&self) -> gpui::Hsla {
        crate::editor_theme::text_color(COLORS[self.color])
            .unwrap_or_else(crate::editor_theme::Theme::caret)
    }
}

#[cfg(any(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync")))]
pub(crate) use evidence::*;

#[cfg(any(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync")))]
mod evidence {
    use super::*;
    use crate::{editor::core::TITLE, model::{Block, Document}};
    use loro::{EncodedBlobMode, LoroDoc, VersionVector, ID};
    use serde::{Deserialize, Serialize};

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub(crate) struct Identity {
        pub id: String,
        pub name: Option<String>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        pub owner: bool,
    }

    impl Identity {
        fn validated(mut self) -> Option<Self> {
            if self.id.len() != 32 || !self.id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) { return None; }
            self.name = self.name.and_then(|name| {
                let name = name.trim();
                (!name.is_empty() && name.chars().count() <= 100 && !name.contains('@')
                    && !name.chars().any(|c| c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')))
                    .then(|| name.to_owned())
            });
            Some(self)
        }
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub(crate) struct Span {
        // Use a string so a Web host round-trip cannot round a 64-bit peer.
        peer: String,
        start: i32,
        end: i32,
        author: Identity,
    }

    impl Span {
        #[cfg(any(test,target_os = "ios"))]
        pub(crate) fn author_for_peer(&self, peer: u64) -> Option<&Identity> {
            (self.peer.parse::<u64>().ok() == Some(peer)).then_some(&self.author)
        }

        pub(crate) fn collaborator_peer(&self, local: &str) -> Option<u64> {
            (self.author.id != local).then(|| self.peer.parse().ok()).flatten()
        }

        pub(crate) fn original(bytes: &[u8], author: Identity) -> Option<Self> {
            let meta = LoroDoc::decode_import_blob_meta(bytes, true).ok()?;
            if meta.mode != EncodedBlobMode::Updates || meta.partial_end_vv.len() != 1 { return None; }
            let (&peer, &end) = meta.partial_end_vv.iter().next()?;
            let start = meta.partial_start_vv.get(&peer).copied().unwrap_or_default();
            Self { peer: peer.to_string(), start, end, author }.validated(&meta.partial_end_vv)
        }

        pub(crate) fn validated(mut self, version: &VersionVector) -> Option<Self> {
            let peer = self.peer.parse::<u64>().ok()?;
            if peer <= 1 || self.start < 0 || self.start >= self.end || self.end > version.get(&peer).copied().unwrap_or_default() {
                return None;
            }
            self.author = self.author.validated()?;
            Some(self)
        }

        #[cfg(not(target_family = "wasm"))]
        pub(crate) fn local(version: &VersionVector, peer: u64, id: String) -> Option<Self> {
            let end = version.get(&peer).copied()?;
            Self { peer: peer.to_string(), start: 0, end, author: Identity { id, name: None, owner: false } }.validated(version)
        }
    }

    pub(crate) fn checkpoint(snapshot: &[u8], spans: Vec<Span>, author: Identity) -> Vec<Span> {
        if !author.owner || spans.is_empty() { return vec![]; }
        let Ok(meta) = LoroDoc::decode_import_blob_meta(snapshot, true) else { return vec![]; };
        if !meta.mode.is_snapshot() { return vec![]; }
        spans.into_iter().filter_map(|span| span.validated(&meta.partial_end_vv)).collect()
    }

    // One editing peer belongs to one account. Conflicting evidence is ignored.
    pub(crate) fn compact(spans: Vec<Span>) -> Vec<Span> {
        let mut groups = std::collections::BTreeMap::<_, Vec<Span>>::new();
        for span in spans { groups.entry(span.peer.clone()).or_default().push(span); }
        let mut merged: Vec<Span> = vec![];
        for (_, mut group) in groups {
            group.sort_unstable_by_key(|span| (span.start, span.end));
            let first = &group[0].author.id;
            if group.iter().any(|span| &span.author.id != first) { continue; }
            let name = group.iter().filter_map(|span| span.author.name.as_ref()).min().cloned();
            for mut span in group {
                span.author.name = name.clone();
                if let Some(previous) = merged.last_mut().filter(|previous| previous.peer == span.peer && previous.end >= span.start) {
                    previous.end = previous.end.max(span.end);
                } else { merged.push(span); }
            }
        }
        merged
    }

    pub(crate) fn project(doc: &LoroDoc, body: &Document, spans: Vec<Span>, local: Option<&str>,
        characters: impl Fn(BlockId, &str) -> Option<Vec<Option<ID>>>,
        insertion: impl Fn(&Block) -> Option<ID>) -> View
    {
        let mut peers: HashMap<u64, Vec<Span>> = HashMap::new();
        let version = doc.oplog_vv();
        for span in compact(spans.into_iter().filter_map(|span| span.validated(&version)).collect()) {
            if let Ok(peer) = span.peer.parse() { peers.entry(peer).or_default().push(span); }
        }
        let mut blocks = View::new();
        if peers.is_empty() { return blocks; }
        let identities: std::collections::BTreeSet<_> = peers.values().map(|spans| spans[0].author.id.as_str()).collect();
        let mut used = [false; COLORS.len()];
        let mut colors = HashMap::new();
        for identity in identities {
            let start = u8::from_str_radix(&identity[..2], 16).unwrap_or_default() as usize % COLORS.len();
            let slot = (0..COLORS.len()).map(|offset| (start + offset) % COLORS.len()).find(|&slot| !used[slot]).unwrap_or(start);
            used[slot] = true;
            colors.insert(identity, slot);
        }
        let identity = |ID { peer, counter }| {
            let spans = peers.get(&peer)?;
            let at = spans.partition_point(|span| span.end <= counter);
            spans.get(at).filter(|span| span.start <= counter).map(|span| &span.author)
        };
        let author = |identity: &Identity| Author { identity: identity.id.clone(), name: identity.name.clone(),
            own: local == Some(identity.id.as_str()), color: colors[identity.id.as_str()] };
        let paragraph = |id, text: &str| {
            if text.trim().is_empty() { return None; }
            let ids = characters(id, text)?;
            let mut paragraph = Paragraph { text: text.to_owned(), authors: vec![], marks: vec![] };
            for ((start, ch), id) in text.char_indices().zip(ids) {
                let Some(identity) = id.and_then(identity) else { continue };
                let end = start + ch.len_utf8();
                let author = match paragraph.authors.iter().position(|a| a.identity == identity.id) {
                    Some(at) => at,
                    None => {
                        paragraph.authors.push(author(identity));
                        paragraph.authors.len() - 1
                    }
                };
                if let Some((range, _)) = paragraph.marks.last_mut().filter(|(range, previous)| range.end == start && *previous == author) {
                    range.end = end;
                } else {
                    paragraph.marks.push((start..end, author));
                }
            }
            (!paragraph.authors.is_empty()).then_some(BlockAuthors::Text(paragraph))
        };
        if let Some(title) = paragraph(TITLE, &body.title.text) {
            blocks.insert(TITLE, title);
        }
        body.for_each_block(|block| {
            let entry = if block.kind.has_text() {
                paragraph(block.id, &block.text.text)
            } else {
                insertion(block).and_then(identity).map(|identity| BlockAuthors::Insertion {
                    kind: std::mem::discriminant(&block.kind), author: author(identity),
                })
            };
            if let Some(entry) = entry { blocks.insert(block.id, entry); }
        });
        blocks
    }
}

impl crate::app::Workspace {
    pub(crate) fn can_view_block_authors(&self, cx: &gpui::App) -> bool {
        let _ = cx;
        if self.view != crate::app::View::Doc || self.preview.is_some()
            || self.editor.as_ref().is_none_or(|ed| ed.read(cx).personal_database || ed.read(cx).table_block_open())
        { return false; }
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        if self.is_shared() { return self.sharing_access(cx).is_some_and(|access| access != crate::cloud_sync::shared::Access::Revoked); }
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        if let Some(id) = self.current.as_deref() { return crate::browser_shared::meta(id).is_some(); }
        false
    }

    pub(crate) fn showing_block_authors(&self) -> bool {
        self.authors_editor.is_some_and(|id| self.editor.as_ref().is_some_and(|ed| ed.entity_id() == id))
    }

    #[cfg(all(target_family = "wasm", feature = "web-sync"))]
    pub(crate) fn block_author_action_label(&self) -> &'static str {
        if self.showing_block_authors() { crate::settings::tr("隐藏作者", "Hide Authors") }
        else { crate::settings::tr("显示作者", "Show Authors") }
    }

    pub(crate) fn toggle_block_authors(&mut self, cx: &mut gpui::Context<Self>) {
        if self.showing_block_authors() {
            self.hide_block_authors(cx);
            return;
        }
        if !self.can_view_block_authors(cx) { return; }
        let Some(editor) = self.editor.clone() else { return; };
        if editor.read(cx).marked.is_some() || !self.flush(cx) { return; }
        let authors = self.load_block_authors(cx);
        if authors.is_empty() {
            self.show_toast(crate::settings::tr("这篇文档暂无可显示的作者", "No authors to show for this document"), cx);
            return;
        }
        self.show_block_authors(authors, cx);
    }

    #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
    pub(crate) fn restore_block_authors(&mut self, cx: &mut gpui::Context<Self>) {
        if !self.can_view_block_authors(cx) { return; }
        // The body can be ready before attribution. Keep the view open so
        // the next shared refresh can populate it.
        self.show_block_authors(self.load_block_authors(cx), cx);
    }

    fn show_block_authors(&mut self, authors: View, cx: &mut gpui::Context<Self>) {
        let Some(editor) = &self.editor else { return; };
        // Temporary reading is scoped to this editor and bypasses the saved mode preference.
        self.authors_editor = Some(editor.entity_id());
        editor.update(cx, |ed, cx| {
            ed.set_read_only(true, cx);
            ed.set_block_authors(Some(authors), cx);
        });
        #[cfg(target_os = "ios")]
        unsafe {
            use gpui_mobile::ios::ffi;
            ffi::gpui_ios_hide_keyboard(ffi::gpui_ios_get_window());
        }
        cx.notify();
    }

    pub(crate) fn hide_block_authors(&mut self, cx: &mut gpui::Context<Self>) {
        let active = self.showing_block_authors();
        self.authors_editor = None;
        if !active { return; }
        let Some(editor) = self.editor.clone() else { return; };
        let reading = self.reading();
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        let paused = crate::cloud_sync::shared::editing_paused(&self.store, cx);
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        let writable = self.sharing_access(cx).is_some_and(|access| access.can_write());
        editor.update(cx, |ed, cx| {
            ed.set_block_authors(None, cx);
            #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
            ed.set_shared_access(reading, paused, writable, cx);
            #[cfg(not(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync")))]
            {
                #[cfg(all(target_family = "wasm", feature = "web-sync"))]
                let reading = reading || !self.current.as_deref().is_some_and(|id| crate::browser_sync::can_edit(id, &ed.core.doc));
                ed.set_read_only(reading, cx);
            }
        });
        cx.notify();
    }

    pub(crate) fn refresh_block_authors(&mut self, cx: &mut gpui::Context<Self>) {
        if !self.showing_block_authors() { return; }
        if !self.can_view_block_authors(cx) {
            self.hide_block_authors(cx);
            return;
        }
        let authors = self.load_block_authors(cx);
        if let Some(editor) = &self.editor {
            editor.update(cx, |ed, cx| ed.set_block_authors(Some(authors), cx));
        }
    }

    fn load_block_authors(&self, cx: &gpui::App) -> View {
        #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
        {
            let Some((id, editor)) = self.current.as_deref().zip(self.editor.as_ref()) else { return View::new(); };
            let body = &editor.read(cx).core.doc;
            #[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"))]
            return crate::cloud_sync::block_authors(self.store.root(), id, body, cx);
        }
        #[cfg(all(target_family = "wasm", feature = "web-sync"))]
        {
            let Some((id, editor)) = self.current.as_deref().zip(self.editor.as_ref()) else { return View::new(); };
            let body = &editor.read(cx).core.doc;
            #[cfg(all(target_family = "wasm", feature = "web-sync"))]
            return crate::browser_shared::block_authors(id, body);
        }
        #[cfg(not(any(all(any(target_os = "macos", target_os = "ios"), feature = "cloudkit-sync"), all(target_family = "wasm", feature = "web-sync"))))]
        { let _ = cx; View::new() }
    }
}
