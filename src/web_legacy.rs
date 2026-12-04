// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
//! Stage a selected Quiet.md library and queue its native records in one batch.
use super::{ASSETS, B64, CATALOGUE, Journal, Life, NewEntry};
use anyhow::{Context, Result, ensure};
use base64::Engine as _;
use fdl_core::{store::{LegacyItem, Store}, vfs};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, path::{Path, PathBuf}};

const MAX_SELECTION: usize = 64 * 1024 * 1024;

impl Journal {
    pub(crate) fn import_legacy(&mut self, files: BTreeMap<String, String>) -> Result<usize> {
        ensure!(!self.state.pending.contains_key(CATALOGUE), "请先完成当前文档库的同步");
        ensure!(files.len() <= 10_000 && files.values().map(String::len).sum::<usize>() <= MAX_SELECTION.div_ceil(3)*4 + 40_000,
            "所选文档库超过 Web 迁移容量");
        let root = vfs::temp_dir().join(format!("quiet-migration-{}", uuid::Uuid::new_v4()));
        let result = (|| {
            let mut size = 0;
            for (path, raw) in files {
                ensure!(path.len() <= 4096 && path.split('/').all(|part|
                    !part.is_empty() && !matches!(part, "." | "..") && !part.contains('\\') &&
                        !part.chars().any(char::is_control)), "所选文档库包含无效路径");
                let path = root.join(path);
                let bytes = B64.decode(raw)?;
                size += bytes.len();
                ensure!(size <= MAX_SELECTION, "所选文档库超过 Web 迁移容量");
                vfs::create_dir_all(path.parent().context("文档库目录无效")?)?;
                vfs::write(path, bytes)?;
            }
            let mut items = Store::read_legacy_stage(&root)?;
            self.validate_legacy_entries(&items)?;
            let mut assets = BTreeMap::new();
            let batch = format!("assets/legacy-{}", uuid::Uuid::new_v4());
            let source_assets = Store::assets_in(&root);
            for item in &mut items {
                let parent = Path::new(&item.meta.rel).parent().unwrap_or(Path::new(""));
                let parent = parent.to_string_lossy().into_owned();
                item.rewrite_assets(|src| replace_asset(src, &parent, &root, &source_assets, &batch, &mut assets))?;
            }
            let count = items.len();
            let entries = items.into_iter().map(|LegacyItem { id, mut meta, document, deleted }| {
                let modified = meta.modified;
                // A cloud seed holds the parsed content. It has no live backing file.
                meta.markdown = false;
                meta.rel.clear();
                meta.opened = 0;
                let life = deleted.map_or(Life::Live, |(deleted, root)| Life::Trash { deleted, root });
                (NewEntry { id, meta, document }, life, Some(modified))
            });
            self.import_entries(entries, assets)?;
            Ok(count)
        })();
        let _ = vfs::remove_dir_all(&root);
        result
    }

    fn validate_legacy_entries(&self, items: &[LegacyItem]) -> Result<()> {
        let map: BTreeMap<_, _> = items.iter().map(|item| (item.id.as_str(), item)).collect();
        ensure!(map.len() == items.len(), "Quiet.md 文档库的文档标识重复");
        for item in items {
            let id = item.id.as_str();
            ensure!(uuid::Uuid::parse_str(id).is_ok() && !matches!(id, CATALOGUE | ASSETS)
                && item.meta.share_root.is_none(), "未能识别 Quiet.md 文档标识");
            ensure!(self.life(id).is_none() && !self.docs.contains_key(id) &&
                !self.state.pending.contains_key(id) && !self.state.conflicts.contains_key(id),
                "当前文档库已有同一份文档。请检查是否已导入此 Quiet.md 文档库。");
            if item.deleted.is_none() {
                let mut parent = item.meta.parent.as_deref();
                let mut depth = 0;
                while let Some(next) = parent {
                    let folder = map.get(next).filter(|p| p.meta.folder.is_some() && p.deleted.is_none())
                        .context("Quiet.md 文档的父文件夹无效")?;
                    depth += 1;
                    ensure!(depth <= 128 && next != id, "Quiet.md 文档库的文件夹层级无效");
                    parent = folder.meta.parent.as_deref();
                }
            }
            if let Some((_, Some(root))) = &item.deleted {
                ensure!(root != id && map.get(root.as_str()).is_some_and(|top| matches!(top.deleted, Some((_, None)))),
                    "Quiet.md 回收站的删除分组无效");
            }
        }
        Ok(())
    }
}

fn replace_asset(src: &mut String, parent: &str, root: &Path, asset_dir: &Path, batch: &str,
    assets: &mut BTreeMap<String, Vec<u8>>) -> Result<()> {
    let file_url = src.starts_with("file://");
    if !file_url && (src.contains("://") || src.starts_with("data:")) { return Ok(()); }
    let decoded;
    let raw = if let Some(value) = src.strip_prefix("file://") {
        decoded = crate::markdown::percent_decode(value);
        decoded.as_str()
    } else { src.as_str() };
    if raw.is_empty() || raw.starts_with('#') { return Ok(()); }
    let path = Path::new(raw);
    let folder = |name: &std::ffi::OsStr| name == ".assets" || name == "assets";
    let relative_to_assets = path.components().next().is_some_and(|part| folder(part.as_os_str()));
    let candidate: Option<PathBuf> = if relative_to_assets {
        Some(asset_dir.join(path.components().skip(1).collect::<PathBuf>()))
    } else if raw.starts_with('/') {
        path.ancestors().find(|p| p.file_name().is_some_and(folder))
            .and_then(|base| path.strip_prefix(base).ok()).map(|suffix| asset_dir.join(suffix))
    } else {
        crate::store::resolve(parent, raw).map(|p| root.join(p))
    };
    let Some(path) = candidate else { return Ok(()); };
    let relative = path.strip_prefix(root)?;
    ensure!(relative.components().all(|p| matches!(p, std::path::Component::Normal(_))), "Quiet.md 附件路径无效");
    let bytes = match vfs::read(&path) {
        Ok(bytes) => bytes,
        Err(_) if !relative_to_assets && !raw.starts_with('/') => return Ok(()),
        Err(_) => anyhow::bail!("Quiet.md 文档库中有缺少文件的附件"),
    };
    let extension = path.extension().and_then(|p| p.to_str())
        .filter(|p| p.len() <= 12 && p.bytes().all(|b| b.is_ascii_alphanumeric())).unwrap_or("bin");
    let path = format!("{batch}/{:x}.{extension}", Sha256::digest(&bytes));
    assets.entry(path.clone()).or_insert(bytes);
    *src = path;
    Ok(())
}
