//! File transfer for the Web workspace. The selected paths are virtual
//! names used to resolve relative links; they never grant filesystem access.
use crate::{model::Document, web_protocol::{Journal, NewEntry}};
use anyhow::{Context, Result, ensure};
use fdl_core::browser_import::{self, Kind};
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use sha2::{Digest, Sha256};
use std::{collections::{BTreeMap, BTreeSet}, path::Path};

const MAX_DOCUMENT: usize = 32 * 1024 * 1024;
const MAX_ATTACHMENT: usize = 64 * 1024 * 1024;

#[derive(serde::Deserialize)]
pub(crate) struct Source { pub path: String, pub text: String }

#[derive(serde::Deserialize)]
pub(crate) struct Selection { pub directory: bool, pub documents: Vec<Source> }

#[derive(Default, serde::Serialize)]
pub(crate) struct Imported {
    pub opened: Option<String>,
    #[serde(skip)]
    pub created: BTreeSet<String>,
    count: usize,
    failed: usize,
    missing: usize,
}

pub(crate) fn markdown_bundle(doc: &Document, sub_pages: &[String], name: &str, shared_route: Option<&str>) -> Result<crate::markdown::archive::Archive> {
    let resolve = |src: &str| crate::browser_sync::asset_size(src, shared_route).is_some().then(|| src.into());
    let read = |src: &str| crate::browser_sync::asset_base64(src, shared_route);
    let board_asset = |file: &fdl_core::board::types::FileData| crate::html::browser_board_image(file, &read);
    crate::markdown::archive::pack(doc, name, crate::markdown::Options {
        sub_pages, archive_asset: Some(&resolve), board_asset: Some(&board_asset), ..Default::default()
    }, |src| {
        let bytes = read(src.to_str().context("Invalid attachment path")?).context("Attachment is unavailable")?;
        Ok(B64.decode(bytes)?)
    })
}

fn source_path(value: &str, directory: bool) -> Result<Vec<&str>> {
    let path = fdl_core::paths::selection_parts(value).context("Invalid import path")?;
    ensure!(directory || path.len() == 1, "Invalid import path");
    Ok(path)
}

fn document(path: &str, text: &str) -> Result<(Kind, Document)> {
    ensure!(text.len() <= MAX_DOCUMENT, "Document exceeds import limit");
    let path = Path::new(path);
    let kind = Kind::of(path).context("Unsupported file type")?;
    let doc = match kind {
        Kind::DocxXml => browser_import::parse_docxxml(text)?,
        Kind::Markdown => {
            let title = path.file_stem().and_then(|name| name.to_str()).unwrap_or_default().trim();
            crate::markdown::import_page(text, title, crate::paste::Off { file: true, image_caption: true, ..Default::default() })
        }
    };
    Ok((kind, doc))
}

pub(crate) fn attachment_paths(selection: &Selection) -> Vec<String> {
    if !selection.directory { return vec![]; }
    let mut paths = BTreeSet::new();
    for source in &selection.documents {
        let Ok(mut path) = source_path(&source.path, true) else { continue; };
        let Some(file) = path.pop() else { continue; };
        let Ok((kind, mut doc)) = document(file, &source.text) else { continue; };
        doc.map_sources(|src| {
            paths.extend(fdl_core::paths::selection_attachment_paths(&path, src, kind == Kind::DocxXml));
            None
        });
    }
    paths.into_iter().collect()
}

pub(crate) fn import(journal: &mut Journal, selection: Selection, parent: Option<&str>, mut files: BTreeMap<String, String>) -> Result<Imported> {
    journal.import_destination(parent)?;
    ensure!(selection.documents.len() <= crate::transfer::IMPORT_FOLDER_LIMIT, "Too many documents");
    let mut result = Imported::default();
    let mut entries = Vec::new();
    let mut folders: BTreeMap<Vec<&str>, String> = BTreeMap::new();
    let mut assets = BTreeMap::new();
    let mut localized: BTreeMap<String, String> = BTreeMap::new();
    let mut documents = selection.documents.iter().collect::<Vec<_>>();
    documents.sort_by(|a,b| a.path.cmp(&b.path));
    for source in documents {
        let parsed = source_path(&source.path, selection.directory).and_then(|mut path| {
            let file = path.pop().context("Missing file name")?;
            let (kind, doc) = document(file, &source.text)?;
            Ok((path, kind == Kind::DocxXml, doc))
        });
        let Ok((dirs, from_library, mut doc)) = parsed else { result.failed += 1; continue; };
        doc.map_sources(|src| {
            if src.is_empty() || src.starts_with("https://") || src.starts_with("http://") { return None; }
            let relative = if selection.directory {
                fdl_core::paths::selection_attachment_paths(&dirs, src, from_library).into_iter()
                    .find(|p| localized.contains_key(p) || files.contains_key(p))
            } else { None };
            if let Some(path) = relative.as_ref().and_then(|path| localized.get(path)) { return Some(path.clone()); }
            // A document may refer to an attachment already in this library.
            if journal.state.assets.contains_key(src) && relative.as_ref().is_none_or(|p| !files.contains_key(p)) { return None; }
            let local = relative.as_ref().and_then(|path| {
                let encoded = files.remove(path)?;
                let bytes = B64.decode(encoded).ok().filter(|b| b.len() <= MAX_ATTACHMENT)?;
                let ext = Path::new(path).extension().and_then(|ext| ext.to_str()).unwrap_or_default();
                let ext = if ext.len() <= 12 && ext.bytes().all(|byte| byte.is_ascii_alphanumeric()) { ext } else { "" };
                Some((bytes, ext.to_ascii_lowercase()))
            });
            let embedded = || fdl_core::data_images::inline_image(src).map(|(data, ext)| (data, ext.into()));
            if let Some((bytes, ext)) = local.or_else(embedded) {
                let mut path = format!("assets/imports/{:x}", Sha256::digest(&bytes));
                if !ext.is_empty() { path.push('.'); path.push_str(&ext); }
                assets.entry(path.clone()).or_insert(bytes);
                if let Some(relative) = relative { localized.insert(relative, path.clone()); }
                Some(path)
            } else {
                result.missing += 1;
                None
            }
        });
        let mut destination = parent.map(str::to_owned);
        for (index, folder) in dirs.iter().enumerate() {
            let path = &dirs[..=index];
            if let Some(id) = folders.get(path) { destination = Some(id.clone()); continue; }
            let id = uuid::Uuid::new_v4().to_string();
            entries.push(NewEntry { id: id.clone(), meta: crate::store::Meta {
                parent: destination, folder: Some((*folder).into()), ..Default::default()
            }, document: None });
            folders.insert(path.to_vec(), id.clone());
            destination = Some(id);
        }
        let id = uuid::Uuid::new_v4().to_string();
        if selection.directory {
            if result.opened.is_none() {
                result.opened = dirs.get(..1).and_then(|first| folders.get(first)).cloned().or_else(|| Some(id.clone()));
            }
        } else { result.opened = Some(id.clone()); }
        entries.push(NewEntry { id, meta: crate::store::Meta { parent: destination, ..Default::default() }, document: Some(doc) });
        result.count += 1;
    }
    result.created.extend(entries.iter().map(|entry| entry.id.clone()));
    journal.import_tree(entries, assets)?;
    Ok(result)
}

pub(crate) fn verify() -> Result<()> {
    use crate::web_protocol::{ASSETS, State};
    let selection = Selection { directory: true, documents: vec![
        Source { path: "设计资料/交接/目录.md".into(),
            text: "# 目录\n\n**样式保留**\n\n![示意图](../Images/cover%20page.png)\n\n![缺失图](../../private.png)".into() },
        Source { path: "设计资料/DocxXML.xml".into(), text: concat!("<title>原样保留</title><extra type=\"test\">自定义内容</extra>",
            "<source path=\".assets/empty.txt\" name=\"空附件.txt\"/><p>再次引用 <source path=\".assets/empty.txt\"/>",
            " 和 <source path=\".assets/corrupt.txt\"/>。</p>").into() },
        Source { path: "无效/../bad.txt".into(), text: "不可导入".into() },
    ] };
    let path = "设计资料/Images/cover page.png";
    let empty = "设计资料/.assets/empty.txt";
    let corrupt = "设计资料/.assets/corrupt.txt";
    ensure!(attachment_paths(&selection) == [corrupt, empty, path], "Imports must only discover selected relative paths");
    let fixture = b"synthetic immutable asset";
    let mut journal = Journal::new(State::default())?;
    let parent = journal.create_folder("已有目录", None)?;
    let imported = import(&mut journal, selection, Some(&parent), BTreeMap::from([
        (path.into(), B64.encode(fixture)), (empty.into(), String::new()), (corrupt.into(), "!".into()),
    ]))?;
    ensure!((imported.count, imported.failed, imported.missing) == (2, 1, 2), "Incorrect import results");
    let root = imported.opened.context("Imported folder must open")?;
    let mut reopened = Journal::new(State::default())?;
    reopened.import(&journal.state.outbox, &[], None)?;
    let mut reopened = Journal::new(serde_json::from_str(&serde_json::to_string(&reopened.state)?)?)?;
    let entries = reopened.workspace_entries();
    ensure!(reopened.meta(&root)?.parent.as_deref() == Some(&parent), "The new folder must be in the selected destination");
    let nested = entries.iter().find(|entry| entry.title == "目录").context("Missing Markdown document")?;
    let nested_folder = nested.meta.parent.as_deref().context("Missing subfolder")?;
    ensure!(reopened.meta(nested_folder)?.parent.as_deref() == Some(&root), "Nested folder was flattened");
    let doc = reopened.load(&nested.id)?;
    let xml = crate::docxml::serialize(&doc);
    let asset = reopened.state.assets.iter().find(|(path, _)| path.starts_with("assets/imports/") && path.ends_with(".png"))
        .context("Missing imported asset")?;
    ensure!(xml.contains(asset.0) && B64.decode(asset.1)? == fixture, "Attachment reference or bytes changed");
    ensure!(xml.contains(r#"caption="示意图""#), "Markdown image caption was lost");
    ensure!(journal.state.outbox.iter().filter(|edit| edit.note == ASSETS).count() == 2, "Import must queue each attachment once");
    ensure!(crate::markdown::export(&doc, &Default::default()).text.contains("**样式保留**"), "Markdown round trip lost rich text");
    let custom = entries.iter().find(|row| row.title == "原样保留").context("Missing DocxXML document")?;
    let custom = crate::docxml::serialize(&reopened.load(&custom.id)?);
    ensure!(custom.contains("<extra type=\"test\">自定义内容</extra>"), "Unsupported DocxXML was lost");
    let (empty, encoded) = reopened.state.assets.iter().find(|(path, _)| path.starts_with("assets/imports/") && path.ends_with(".txt"))
        .context("A zero-byte attachment should be present after replay")?;
    ensure!(encoded.is_empty() && custom.matches(empty).count() == 2 && custom.contains(".assets/corrupt.txt"),
        "Empty attachment references or invalid input changed after replay");

    let changes: Vec<_> = entries.iter().filter(|entry| imported.created.contains(&entry.id)).map(|entry| {
        crate::store::FileDelta { id: entry.id.clone(), before: None, after: Some(crate::store::FileState::of(entry)) }
    }).collect();
    let newer = reopened.create_folder("后来新增", Some(nested_folder))?;
    let queue = reopened.state.outbox.len();
    ensure!(reopened.apply_lifecycle_history(&changes, false).is_err() &&
        reopened.state.outbox.len() == queue && reopened.can_manage(&nested.id), "Undo removed newer content");
    reopened.move_entries(&[newer.clone()], None)?;
    let queue = reopened.state.outbox.len();
    reopened.apply_lifecycle_history(&changes, false)?;
    ensure!(reopened.can_manage(&newer) && !reopened.can_manage(&nested.id) &&
        reopened.list_trash().iter().map(|entry| &entry.id).eq([&root]), "Undo did not preserve the import group");
    ensure!(reopened.state.outbox.len() == queue + 1 && reopened.state.outbox[queue].note == crate::web_protocol::CATALOGUE,
        "Undo did not send one catalogue update");
    journal.import(&reopened.state.outbox[..=queue], &[], None)?;
    ensure!(!journal.can_manage(&nested.id), "Undo did not reach another library replica");
    reopened.apply_lifecycle_history(&changes, true)?;
    ensure!(reopened.load(&nested.id)? == doc &&
        reopened.meta(&nested.id)?.parent.as_deref() == Some(nested_folder) &&
        reopened.list_trash().is_empty(), "Redo did not restore the original body and hierarchy");
    let redo = reopened.state.outbox.last().context("Missing redo record")?.clone();
    journal.import(&[redo], &[], None)?;
    ensure!(journal.load(&nested.id)? == doc, "Redo did not restore the same document on another replica");
    Ok(())
}
