//! Bundled acceptance document for the independently installed, offline editor preview.
use crate::store::Store;
use anyhow::Result;
use std::{fs, path::Path};

const MAIN: &str = "4caf11dc-3681-4c22-97d8-aea1c111547b";
const CHILD: &str = "cb2292de-dd6d-4321-b4a6-7c305695f5f8";
const XML: &str = include_str!("../packaging/ios/UITests/PanelFixtures/river.xml");

macro_rules! sample {
    ($name:literal) => { ($name, include_bytes!(concat!("../packaging/ios/UITests/PanelFixtures/samples/", $name)).as_slice()) };
}
const ASSETS: &[(&str, &[u8])] = &[
    sample!("canopy.jpg"), sample!("two-pages.pdf"), sample!("video-15s.mp4"),
    sample!("audio-15s.wav"), sample!("file.txt"), sample!("riverside-supplies-v7.sqlite"),
];

pub(crate) fn prepare(mut store: Store, shared: bool) -> Store {
    if !shared && store.root().file_name().is_some_and(|name| name == "local-only")
        && let Err(error) = seed(&mut store) {
        eprintln!("Could not prepare bundled editor example: {error:#}");
    }
    store
}

fn seed(store: &mut Store) -> Result<()> {
    let receipt = store.root().join(".riverside-editor-example-v1");
    if receipt.exists() { return Ok(()); }
    let lock = fs::OpenOptions::new().create(true).truncate(false).write(true).open(receipt.with_extension("lock"))?;
    lock.lock()?;
    if receipt.exists() { return Ok(()); }
    let assets = Store::assets_in(store.root());
    fs::create_dir_all(&assets)?;
    let mut xml = XML.to_owned();
    for &(name, bytes) in ASSETS {
        let target = assets.join(format!("riverside-preview-{name}"));
        if !target.exists() { install_asset(&target, bytes)?; }
        let reference = crate::store::asset_source_in(store.root(), &target);
        xml = xml.replace(&format!("@{name}@"), &reference);
    }
    // The archived document includes a navigable citation and its companion page.
    xml = xml.replace("8d7cef1f-3a67-5f42-a051-c449c194fb58", CHILD)
        .replace("file-type=\"docx\">河岸散步计划</cite>", "file-type=\"docx\">旧码头集合说明</cite>");
    for (id, body) in [(CHILD, "<title>旧码头集合说明</title><p>在石桥南侧的路牌下集合。</p>"), (MAIN, xml.as_str())] {
        if !store.has(id) && !store.trashed(id) {
            let mut doc = crate::docxml::parse(body)?;
            if store.list().iter().any(|entry| entry.title == doc.title.text) {
                doc.title = crate::model::RichText::plain(&format!("{}（完整示例）",doc.title.text));
            }
            store.save(id, &doc)?;
        }
    }
    fs::write(receipt, MAIN)?;
    Ok(())
}

fn install_asset(target: &Path, bytes: &[u8]) -> Result<()> {
    let temp = target.with_extension("pending");
    fs::write(&temp, bytes)?;
    if target.extension().is_some_and(|ext| ext == "sqlite") {
        // The original sample is a plain SQLite table. Import its three original records and views
        // into the editor's current file format before publishing the asset.
        let base = crate::table::Doc::new(crate::table::sqlite::load(&temp)?).base;
        let converted = target.with_extension(format!("{}.sqlite", uuid::Uuid::new_v4()));
        crate::table::sqlite::create(&converted, &base)?;
        fs::rename(converted, target)?;
        fs::remove_file(temp)?;
    } else {
        fs::rename(temp, target)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn existing_notes_and_edited_examples_survive_relaunch() -> Result<()> {
        let root = std::env::temp_dir().join(format!("fei-editor-example-{}", uuid::Uuid::new_v4())).join("local-only");
        fs::create_dir_all(&root)?;
        Store::initialize_local_sqlite(&root)?;
        let mut store = Store::open_at(root.clone())?;
        let old = store.create_from(&crate::docxml::parse("<title>河岸散步计划</title><p>我原有的文字</p>")?)?;
        seed(&mut store)?;
        assert_eq!(store.load(&old)?.blocks[0].text.text, "我原有的文字");
        assert_eq!(store.load(MAIN)?.title.text, "河岸散步计划（完整示例）");
        assert_eq!(store.load(CHILD)?.title.text, "旧码头集合说明");
        let assets = Store::assets_in(&root);
        for &(name, source) in ASSETS {
            let target = assets.join(format!("riverside-preview-{name}"));
            if name.ends_with(".sqlite") {
                assert!(crate::table::sqlite::is_table_file(&target));
                let base = crate::table::sqlite::load(&target)?;
                assert_eq!((base.tables[0].name.as_str(), base.tables[0].records.len()), ("河岸补给", 3));
            } else {
                assert_eq!(fs::read(target)?, source);
            }
        }
        let mut doc = store.load(MAIN)?;
        doc.title = crate::model::RichText::plain("我已改名");
        store.save(MAIN, &doc)?;
        drop(store);
        let mut reopened = Store::open_at(root.clone())?;
        seed(&mut reopened)?;
        assert_eq!(reopened.load(MAIN)?.title.text, "我已改名");
        assert_eq!(reopened.list().len(), 3);
        drop(reopened);
        fs::remove_dir_all(root.parent().unwrap())?;
        Ok(())
    }
}
