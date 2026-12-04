//! Project personal shared placements between browser routes and the private catalogue.
use std::collections::{BTreeMap, BTreeSet};
use anyhow::{Context, Result, ensure};
use crate::{shared_placement::Placement, store::{Entry, Meta}, tree::DropPosition, web_protocol::{Journal, SharedCollection}};

const COLLECTION_ROUTE: &str = "collection:";
const COLLECTION_KEY: &str = "collection-";
const RANK_STEP: u64 = 1 << 32;

fn collection_key(route: &str) -> Option<String> {
    let id = route.strip_prefix(crate::WEB_SHARED_PREFIX)?.strip_prefix(COLLECTION_ROUTE)?;
    uuid::Uuid::parse_str(id).ok().filter(|uuid| uuid.to_string() == id)?;
    Some(format!("{COLLECTION_KEY}{id}"))
}

fn collection_route(key: &str) -> Option<String> {
    let id = key.strip_prefix(COLLECTION_KEY)?;
    uuid::Uuid::parse_str(id).ok().filter(|uuid| uuid.to_string() == id)?;
    Some(format!("{}{COLLECTION_ROUTE}{id}", crate::WEB_SHARED_PREFIX))
}

pub(crate) fn is_collection(journal: &Journal, id: &str, cloud: bool) -> bool {
    journal.state.shared_collections.contains_key(id)
        || (cloud && collection_key(id).is_some_and(|key| journal.has_shared_collection(&key)))
}

pub(crate) struct Organizer {
    rows: BTreeMap<String, Placement>,
    // Native placements use the original root ID. A browser route also binds
    // its owner and zone. Only a currently unambiguous root can be translated.
    roots: BTreeSet<String>,
    native_keys: Option<BTreeMap<String, String>>,
}

impl Organizer {
    pub(crate) fn open(journal: &Journal, entries: &[Entry], cloud: bool) -> Self {
        let roots = entries.iter().filter(|entry| entry.meta.share_root.as_ref() == Some(&entry.id))
            .map(|entry| entry.id.clone()).collect::<BTreeSet<_>>();
        let native_keys = cloud.then(|| {
            let mut candidates = BTreeMap::<&str, Option<&str>>::new();
            for entry in entries {
                let route = &entry.id;
                if let Some((_, id)) = route.rsplit_once(':') {
                    candidates.entry(id).and_modify(|item| *item = None).or_insert(Some(route));
                }
            }
            candidates.into_iter().filter_map(|(id, route)| Some((route.filter(|route| roots.contains(*route))?.into(), id.into()))).collect()
        });
        let rows = if cloud { journal.shared_placements() } else { BTreeMap::new() };
        let mut organizer = Self { rows, roots, native_keys };
        for (route, folder) in &journal.state.shared_collections {
            if let Ok(key) = organizer.key(route) {
                let parent = folder.parent.as_deref().and_then(|id| organizer.key(id).ok());
                organizer.rows.entry(key).or_insert_with(|| Placement { title: Some(folder.title.clone()), parent });
            }
        }
        for (route, state) in &journal.state.shared_organization {
            if let Some(parent) = &state.parent && let Ok(key) = organizer.key(route) {
                let parent = organizer.key(parent).ok();
                organizer.rows.entry(key).or_insert(Placement { title: None, parent });
            }
        }
        organizer
    }

    fn key(&self, route: &str) -> Result<String> {
        let folder = collection_key(route);
        if let Some(keys) = &self.native_keys {
            return folder.or_else(|| keys.get(route).cloned()).context("无法确认共享项目的原文档标识");
        }
        ensure!(folder.is_some() || self.roots.contains(route), "共享文档暂不可用");
        Ok(route.into())
    }

    fn route(&self, key: &str) -> Option<String> {
        if self.native_keys.is_some() { collection_route(key) }
        else { collection_key(key).map(|_| key.to_owned()) }
    }

    fn rank_id(&self, journal: &Journal, route: &str) -> Option<String> {
        self.native_keys.as_ref()?;
        let id = self.key(route).ok()?;
        (!journal.has_catalogue_entry(&id) || crate::browser_shared::owned_source(route).is_some_and(|(root, _)|
            journal.meta(&id).ok().and_then(|meta| meta.share_root).as_deref() == Some(root.as_str()))).then_some(id)
    }

    fn validate_target(&self, moving: &[String], parent: Option<&str>) -> Result<()> {
        let mut seen = BTreeSet::new();
        let mut next = parent;
        while let Some(key) = next {
            ensure!(seen.insert(key) && !moving.iter().any(|own| own == key), "不能移动到自己的子文件夹");
            let row = self.rows.get(key).filter(|row| row.title.is_some()).context("目标个人文件夹暂不可用")?;
            next = row.parent.as_deref();
        }
        Ok(())
    }

    fn parent_route(&self, id: &str, parent: Option<&str>) -> Option<String> {
        let parent = parent?;
        self.validate_target(&[id.to_owned()], Some(parent)).ok()?;
        self.route(parent)
    }

    pub(crate) fn project(&self, entries: &mut Vec<Entry>, journal: &Journal) {
        for entry in entries.iter_mut() {
            if let Some(org) = journal.state.shared_organization.get(&entry.id) {
                entry.meta.pinned = org.pinned;
                entry.meta.starred = org.starred;
            }
            if let Ok(id) = self.key(&entry.id) && let Some(row) = self.rows.get(&id) {
                entry.meta.parent = self.parent_route(&id, row.parent.as_deref());
            }
        }
        entries.extend(self.rows.iter().filter_map(|(key, row)| {
            let title = row.title.clone()?;
            let id = self.route(key)?;
            let meta = Meta { folder: Some(title.clone()), parent: self.parent_route(key, row.parent.as_deref()), ..Default::default() };
            Some(Entry { id, title, meta, icon: None, body: "".into(), note: None, top: String::new(), reminders: vec![], links: vec![] })
        }));
        for entry in entries.iter_mut().filter(|entry| can_reorder(entry)) {
            let rank = self.rank_id(journal, &entry.id).and_then(|id| journal.shared_rank(&id))
                .or_else(|| journal.state.shared_ranks.get(&entry.id).copied()).unwrap_or_default();
            entry.meta.order = rank;
            entry.meta.top_order = (rank != 0 && entry.meta.parent.is_none()).then_some(rank);
        }
    }

    pub(crate) fn create(&mut self, title: &str, parent: Option<&str>) -> Result<String> {
        let parent = parent.map(|id| self.key(id)).transpose()?;
        self.validate_target(&[], parent.as_deref())?;
        let route = format!("{}{COLLECTION_ROUTE}{}", crate::WEB_SHARED_PREFIX, uuid::Uuid::new_v4());
        self.rows.insert(self.key(&route)?, Placement { title: Some(title.into()), parent });
        Ok(route)
    }

    pub(crate) fn move_items(&mut self, ids: &[String], parent: Option<&str>) -> Result<()> {
        let parent = parent.map(|id| self.key(id)).transpose()?;
        let ids = ids.iter().map(|id| {
            let key = self.key(id)?;
            ensure!(self.roots.contains(id) || self.rows.get(&key).is_some_and(|row| row.title.is_some()), "共享文档暂不可用");
            Ok(key)
        }).collect::<Result<Vec<_>>>()?;
        self.validate_target(&ids, parent.as_deref())?;
        for key in ids { self.rows.entry(key).or_default().parent = parent.clone(); }
        Ok(())
    }

    pub(crate) fn rename(&mut self, route: &str, title: &str) -> Result<Meta> {
        ensure!(!title.is_empty() && title.chars().count() <= 255, "请输入 1 到 255 个字符的文件夹名称");
        let key = self.key(route)?;
        let row = self.rows.get_mut(&key).filter(|row| row.title.is_some()).context("个人文件夹暂不可用")?;
        row.title = Some(title.into());
        let parent = row.parent.clone();
        Ok(Meta { folder: Some(title.into()), parent: self.parent_route(&key, parent.as_deref()), ..Default::default() })
    }

    pub(crate) fn remove(&mut self, route: &str) -> Result<()> {
        let key = self.key(route)?;
        ensure!(self.rows.get(&key).is_some_and(|row| row.title.is_some()), "个人文件夹暂不可用");
        let folder = self.rows.remove(&key).unwrap();
        let parent = self.parent_route(&key, folder.parent.as_deref()).and(folder.parent);
        for row in self.rows.values_mut().filter(|row| row.parent.as_deref() == Some(&key)) { row.parent = parent.clone(); }
        Ok(())
    }

    pub(crate) fn save(self, journal: &mut Journal) -> Result<()> {
        self.save_with_ranks(journal, vec![])
    }

    fn save_with_ranks(self, journal: &mut Journal, ranks: Vec<(String, u64)>) -> Result<()> {
        let mut native_ranks = vec![];
        let mut local_ranks = vec![];
        for (route, rank) in ranks {
            if let Some(id) = self.rank_id(journal, &route) { native_ranks.push((id, rank)); }
            else { local_ranks.push((route, rank)); }
        }
        if let Some(keys) = self.native_keys {
            journal.save_shared_layout(&self.rows, &native_ranks)?;
            // Clear browser-local placements only after the catalogue update
            // is staged. Pins and favorites deliberately keep their own state.
            journal.state.shared_collections.retain(|id, _| collection_key(id).is_none());
            for (id, state) in &mut journal.state.shared_organization {
                if keys.contains_key(id) { state.parent = None; }
            }
        } else {
            journal.state.shared_collections.clear();
            for (id, state) in &mut journal.state.shared_organization {
                if self.roots.contains(id) { state.parent = None; }
                else if let Some(parent) = &state.parent && !self.rows.get(parent).is_some_and(|row| row.title.is_some()) { state.parent = None; }
            }
            for (id, row) in self.rows {
                if let Some(title) = row.title {
                    journal.state.shared_collections.insert(id, SharedCollection { title, parent: row.parent });
                } else if let Some(parent) = row.parent {
                    journal.state.shared_organization.entry(id).or_default().parent = Some(parent);
                }
            }
        }
        journal.state.shared_ranks.extend(local_ranks);
        journal.state.shared_organization.retain(|_, state| state.pinned || state.starred > 0 || state.parent.is_some());
        Ok(())
    }

    pub(crate) fn reorder(mut self, journal: &mut Journal, entries: &[Entry], id: &str, anchor: &str, position: DropPosition) -> Result<()> {
        if id == anchor { return Ok(()); }
        let find = |id: &str| entries.iter().find(|entry| entry.id == id && can_reorder(entry)).context("共享列表已变更，请重试");
        let entry = find(id)?;
        let target = find(anchor)?;
        let parent = if matches!(position, DropPosition::Into) {
            ensure!(collection_key(anchor).is_some(), "请选择个人文件夹");
            Some(anchor)
        } else { target.meta.parent.as_deref() };
        let tree = crate::tree::Tree::new(entries);
        let mut siblings = tree.children(parent).iter().filter(|entry| can_reorder(entry)).copied().collect::<Vec<_>>();
        let previous = siblings.iter().position(|entry| entry.id == id);
        if let Some(index) = previous { siblings.remove(index); }
        let index = match position {
            DropPosition::Into => siblings.len(),
            DropPosition::Before | DropPosition::After => siblings.iter().position(|entry| entry.id == anchor)
                .context("共享列表已变更，请重试")? + usize::from(matches!(position, DropPosition::After)),
        };
        if previous == Some(index) && entry.meta.parent.as_deref() == parent { return Ok(()); }
        if entry.meta.parent.as_deref() != parent {
            ensure!(self.native_keys.is_none() || self.rank_id(journal, id).is_some(), "无法确认共享项目的原文档标识");
            self.move_items(&[id.to_owned()], parent)?;
        }

        let rank = |entry: &Entry| entry.meta.place().1;
        let left = index.checked_sub(1).map_or(0, |index| rank(siblings[index]));
        let right = siblings.get(index).map_or(u64::MAX, |entry| rank(entry));
        let ranks = if siblings.iter().all(|entry| rank(entry) != 0) && right.saturating_sub(left) > 1 {
            vec![(id.to_owned(), left + (right - left) / 2)]
        } else {
            siblings.insert(index, entry);
            siblings.into_iter().enumerate().filter_map(|(index, entry)| {
                let next = (index as u64 + 1) * RANK_STEP;
                (rank(entry) != next).then(|| (entry.id.clone(), next))
            }).collect()
        };
        self.save_with_ranks(journal, ranks)
    }
}

pub(crate) fn can_reorder(entry: &Entry) -> bool {
    crate::web_shared_route(&entry.id) && (collection_key(&entry.id).is_some() || entry.meta.share_root.as_ref() == Some(&entry.id))
}

pub(crate) fn rank_identity(entry: &Entry) -> (bool, &str) {
    let id = entry.id.rsplit_once(':').map_or(entry.id.as_str(), |(_, id)| id);
    (entry.meta.share_root.is_none(), id)
}

pub(crate) fn verify() -> Result<()> {
    use base64::{Engine, engine::general_purpose::STANDARD as B64};
    use loro::{ExportMode, LoroDoc};
    use crate::web_protocol::{CATALOGUE, Edit, State};
    let folder = "collection-00000000-0000-4000-8000-000000000020";
    let nested = "collection-00000000-0000-4000-8000-000000000021";
    let root = "00000000-0000-4000-8000-000000000022";
    let folder_route = collection_route(folder).unwrap();
    let nested_route = collection_route(nested).unwrap();
    let shared = |owner: &str| {
        let id = format!("web-shared:{owner}:{root}");
        Entry { id: id.clone(), title: "合成共享文档".into(), meta: Meta { share_root: Some(id), ..Default::default() },
            icon: None, body: "".into(), note: None, top: String::new(), reminders: vec![], links: vec![] }
    };
    let original = shared("owner-a");

    // The Mac writer stores the original root UUID and JSON placement at each
    // key. Seed one update from that writer's map, without a browser snapshot.
    let native = LoroDoc::new();
    native.set_peer_id(11)?;
    let put = |key: &str, title: Option<&str>, parent: Option<&str>| -> Result<()> {
        let placement = Placement { title: title.map(str::to_owned), parent: parent.map(str::to_owned) };
        native.get_map(crate::shared_placement::KEY).insert(key, serde_json::to_string(&placement)?)?;
        Ok(())
    };
    put(folder, Some("Mac 个人文件夹"), None)?;
    put(root, None, Some(folder))?;
    native.commit();
    let send = |bytes: Vec<u8>| Edit { id: uuid::Uuid::new_v4().to_string(), note: CATALOGUE.into(), author: None, data: B64.encode(bytes) };
    let mut web = Journal::new(State::default())?;
    web.import(&[send(native.export(ExportMode::Snapshot)?)], &[], Some("native-start".into()))?;
    let mut entries = vec![original.clone()];
    Organizer::open(&web, &entries, true).project(&mut entries, &web);
    ensure!(entries[0].meta.parent.as_deref() == Some(folder_route.as_str()) && entries[1].title == "Mac 个人文件夹", "Mac hierarchy did not project");

    // A concurrent Mac subfolder and browser rename touch different map keys.
    let native_before = native.oplog_vv();
    put(nested, Some("Mac 下的子文件夹"), Some(folder))?;
    native.commit();
    let mut layout = Organizer::open(&web, &[original.clone()], true);
    layout.rename(&folder_route, "Web 修改的文件夹")?;
    layout.save(&mut web)?;
    ensure!(web.state.outbox.len() == 1 && web.state.outbox[0].note == CATALOGUE, "Organizer wrote outside the private catalogue");
    native.import(&B64.decode(&web.state.outbox[0].data)?)?;
    web.import(&[send(native.export(ExportMode::updates(&native_before))?)], &[], Some("native-merge".into()))?;
    let mut web = Journal::new(serde_json::from_value(serde_json::to_value(web.state)?)?)?;
    let read_native = |id: &str| -> Result<Placement> {
        let value = native.get_map(crate::shared_placement::KEY).get(id).context("Native placement missing")?.into_value().ok().context("Expected native string")?;
        Ok(serde_json::from_str(value.as_string().context("Expected native string")?.as_str())?)
    };
    ensure!(read_native(folder)?.title.as_deref() == Some("Web 修改的文件夹") && web.shared_placements()[nested].parent.as_deref() == Some(folder));

    let mut layout = Organizer::open(&web, &[original.clone()], true);
    ensure!(layout.move_items(&[folder_route.clone()], Some(&nested_route)).is_err(), "Organizer accepted a cycle");
    let mut ambiguous = Organizer::open(&web, &[original.clone(), shared("owner-b")], true);
    ensure!(ambiguous.move_items(&[original.id.clone()], Some(&nested_route)).is_err(), "Ambiguous original IDs could be confused");
    let separate = Journal::new(State::default())?;
    ensure!(Organizer::open(&separate, &[original.clone()], true).rows.is_empty(), "Organizer escaped its account journal");

    // Existing browser-only personal folders and pins upgrade in place.
    let legacy_id = "web-shared:collection:00000000-0000-4000-8000-000000000023";
    web.state.shared_collections.insert(legacy_id.into(), SharedCollection { title: "旧浏览器文件夹".into(), parent: None });
    web.state.shared_organization.entry(original.id.clone()).or_default().pinned = true;
    let mut layout = Organizer::open(&web, &[original.clone()], true);
    layout.move_items(&[original.id.clone()], Some(legacy_id))?;
    layout.save(&mut web)?;
    ensure!(web.state.shared_collections.is_empty() && web.state.shared_organization[&original.id].pinned);
    ensure!(web.shared_placements()[root].parent == collection_key(legacy_id));
    let mut layout = Organizer::open(&web, &[original.clone()], true);
    layout.remove(legacy_id)?;
    layout.save(&mut web)?;
    ensure!(web.shared_placements()[root].parent.is_none(), "Removing a collection did not lift its child");

    let mut rows = vec![original.clone()];
    let layout = Organizer::open(&web, &rows, true);
    layout.project(&mut rows, &web);
    let outbox = web.state.outbox.len();
    layout.reorder(&mut web, &rows, &original.id, &nested_route, DropPosition::Before)?;
    ensure!(web.state.outbox.len() == outbox + 1 && web.state.outbox.last().unwrap().note == CATALOGUE);
    ensure!(web.shared_rank(root) == Some(RANK_STEP) && web.shared_rank(nested) == Some(2 * RANK_STEP));
    ensure!(web.shared_placements()[root].parent.as_deref() == Some(folder));
    let web = Journal::new(serde_json::from_value(serde_json::to_value(web.state)?)?)?;
    let mut rows = vec![original.clone()];
    Organizer::open(&web, &rows, true).project(&mut rows, &web);
    let tree = crate::tree::Tree::new(&rows);
    ensure!(tree.children(Some(&folder_route)).first().is_some_and(|row| row.id == original.id));
    let mut web = web;
    let layout = Organizer::open(&web, &[original], true);
    ensure!(layout.reorder(&mut web, &rows, &folder_route, &nested_route, DropPosition::Into).is_err());
    ensure!(web.state.outbox.len() == outbox + 1, "Rejected cycle changed the private catalogue");
    Ok(())
}
