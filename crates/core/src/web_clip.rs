//! Web clip → native blocks: a page or selection's HTML becomes a
//! document the editor can keep changing. Used by 飞记剪存.

use crate::model::{Block, BlockKind, ColorName, Document, Marks, RichText};
use markup5ever_rcdom::{Handle, NodeData};
use url::Url;

/// Largest HTML a clip will parse (the import file cap is the same size).
pub const CLIP_LIMIT: usize = 32 * 1024 * 1024;
const TITLE_LIMIT: usize = 500;
const URL_LIMIT: usize = 8 * 1024;

/// How the user asked to save the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipMode {
    /// 全文: the extracted article, or the whole page if none was found.
    Article,
    /// 选区: the user's highlighted HTML.
    Selection,
    /// 链接: title and URL only.
    Link,
    /// 粘贴: content supplied directly by the user.
    Paste,
}

impl ClipMode {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "article" | "full" | "全文" => Some(Self::Article),
            "selection" | "sel" | "选区" | "fragment" => Some(Self::Selection),
            "link" | "链接" => Some(Self::Link),
            "paste" | "粘贴" => Some(Self::Paste),
            _ => None,
        }
    }
}

/// What was extracted. A web clip without usable content keeps its source link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipResult {
    Article,
    Selection,
    Link,
    Paste,
    LinkFallback,
}

impl ClipResult {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Article => "article",
            Self::Selection => "selection",
            Self::Link => "link",
            Self::Paste => "paste",
            Self::LinkFallback => "link-fallback",
        }
    }
}

/// JSON the extension and the inbox file share (`version` 1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipPayload {
    pub version: u32,
    pub mode: ClipMode,
    pub title: String,
    pub url: String,
    pub html: String,
}

impl ClipPayload {
    pub fn from_json(v: &serde_json::Value) -> anyhow::Result<Self> {
        let version = v.get("version").map_or(Some(1), serde_json::Value::as_u64);
        let version = version.ok_or_else(|| anyhow::anyhow!("invalid clip version"))?;
        anyhow::ensure!(version == 1, "unsupported clip version {version}");
        let mode = v.get("mode").and_then(|x| x.as_str()).and_then(ClipMode::parse)
            .ok_or_else(|| anyhow::anyhow!("clip mode missing"))?;
        let title = v.get("title").and_then(|x| x.as_str()).unwrap_or("").trim().chars().take(TITLE_LIMIT).collect();
        let url = v.get("url").and_then(|x| x.as_str()).unwrap_or("").trim();
        anyhow::ensure!(if mode == ClipMode::Paste { url.is_empty() }
            else { url.len() <= URL_LIMIT && url_ok(url) }, "unsupported clip URL");
        let html = v.get("html").and_then(|x| x.as_str()).unwrap_or("").to_string();
        anyhow::ensure!(html.len() <= CLIP_LIMIT, "clip HTML is too large");
        Ok(Self { version: version as u32, mode, title, url: url.to_string(), html })
    }

    pub fn from_slice(bytes: &[u8]) -> anyhow::Result<Self> {
        anyhow::ensure!(bytes.len() <= CLIP_LIMIT, "clip file is too large");
        let v: serde_json::Value = serde_json::from_slice(bytes)?;
        Self::from_json(&v)
    }
}

/// A library document from a clip, and whether the body was kept.
pub fn document_from_clip(p: &ClipPayload) -> (Document, ClipResult) {
    let title = display_title(p);
    let want_body = p.mode != ClipMode::Link;
    let mut blocks = if want_body { blocks_from_html(&p.html, &p.url) } else { vec![] };
    if p.mode == ClipMode::Article && blocks.iter().skip(1).any(block_has_text) {
        drop_repeated_heading(&mut blocks, &title);
    }
    let result = match p.mode {
        ClipMode::Link => ClipResult::Link,
        _ if !blocks.iter().any(block_has_text) => { blocks.clear(); ClipResult::LinkFallback }
        ClipMode::Article => ClipResult::Article,
        ClipMode::Selection => ClipResult::Selection,
        ClipMode::Paste => ClipResult::Paste,
    };
    if let Some(url) = web_url(&p.url) {
        let mut source = RichText::plain("来源：");
        let label = if p.mode == ClipMode::Link || result == ClipResult::LinkFallback {
            &p.url
        } else {
            url.host_str().unwrap_or(&p.url)
        };
        source.push(label, Marks { link: Some(p.url.clone()), ..Marks::default() });
        let (year, month, day, _, _) = crate::time::civil(crate::time::now());
        let date = format!("日期：{year:04}-{month:02}-{day:02}");
        let callout = BlockKind::Callout {
            emoji: "↗".into(), bg: Some(ColorName("light-gray".into())),
            border: Some(ColorName("gray".into())), text_color: None, md: None,
        };
        blocks.insert(0, Block::new(callout, RichText::default())
            .with_children(vec![Block::new(BlockKind::Text, source), Block::text(&date)]));
    }
    if blocks.is_empty() { blocks.push(Block::text("")); }
    (Document { title: RichText::plain(title), blocks, ..Default::default() }, result)
}

fn display_title(p: &ClipPayload) -> String {
    let title = p.title.trim();
    if title.is_empty() { p.url.clone() } else { title.to_string() }
}

fn drop_repeated_heading(blocks: &mut Vec<Block>, title: &str) {
    if blocks.first().is_some_and(|b| matches!(b.kind, BlockKind::Heading { .. })
        && b.children.is_empty() && b.text.text.split_whitespace().eq(title.split_whitespace())) {
        blocks.remove(0);
    }
}

/// Prepare the existing paste parser's DOM without altering code or text.
fn blocks_from_html(html: &str, base: &str) -> Vec<Block> {
    let base = web_url(base);
    crate::paste::html_to_blocks_with(html, |root| prepare_urls(root, base.as_ref()))
}

fn prepare_urls(node: &Handle, base: Option<&Url>) {
    if let NodeData::Element { name, attrs, .. } = &node.data {
        let mut attrs = attrs.borrow_mut();
        attrs.retain_mut(|attr| {
            let value = attr.value.trim();
            match (name.local.as_ref(), attr.name.local.as_ref()) {
                ("a", "href") if value.starts_with("mailto:") => true,
                ("img", "src") if value.starts_with("data:image/") => true,
                ("a", "href") | ("img", "src") => {
                    if let Some(url) = resolve_url(base, value) {
                        attr.value = url.as_str().into();
                        true
                    } else {
                        false
                    }
                }
                _ => true,
            }
        });
    }
    for child in node.children.borrow().iter() { prepare_urls(child, base); }
}

fn block_has_text(b: &Block) -> bool {
    if matches!(b.kind, BlockKind::Image { .. } | BlockKind::Table(_) | BlockKind::Divider | BlockKind::Code { .. }) {
        return true;
    }
    if !b.text.text.trim().is_empty() { return true; }
    b.children.iter().any(block_has_text)
}

fn web_url(s: &str) -> Option<Url> {
    let url = Url::parse(s).ok()?;
    (matches!(url.scheme(), "http" | "https") && !s.chars().any(char::is_control)).then_some(url)
}

pub fn url_ok(s: &str) -> bool { web_url(s).is_some() }

fn resolve_url(base: Option<&Url>, href: &str) -> Option<Url> {
    if href.is_empty() || href.chars().any(char::is_control) { return None; }
    let url = if let Some(base) = base { base.join(href).ok()? } else { Url::parse(href).ok()? };
    matches!(url.scheme(), "http" | "https").then_some(url)
}

/// `feinotes://clip/<uuid>` or `feinotes://clip?id=<uuid>`.
pub fn clip_id_from_url(url: &str) -> Option<String> {
    let url = url.trim();
    let rest = url.strip_prefix("feinotes://clip").or_else(|| url.strip_prefix("FEINOTES://clip"))?;
    if rest.is_empty() || rest == "/" { return None; }
    if let Some(q) = rest.strip_prefix('?') {
        for part in q.split('&') {
            let (k, v) = part.split_once('=').unwrap_or((part, ""));
            if k == "id" || k == "inbox" { return uuid_ok(v).then(|| v.to_ascii_lowercase()); }
        }
        return None;
    }
    let id = rest.strip_prefix('/')?.split(['?', '#']).next()?;
    uuid_ok(id).then(|| id.to_ascii_lowercase())
}

pub fn is_clip_url(url: &str) -> bool { clip_id_from_url(url).is_some() }

pub fn uuid_ok(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 36
        && b[8] == b'-' && b[13] == b'-' && b[18] == b'-' && b[23] == b'-'
        && b.iter().enumerate().all(|(i, c)| matches!(i, 8 | 13 | 18 | 23) || c.is_ascii_hexdigit())
}

pub fn clip_url(id: &str) -> String { format!("feinotes://clip/{id}") }

#[cfg(test)]
mod tests {
    use super::*;
    use crate::docxml;

    fn xml(doc: &Document) -> String { docxml::serialize(doc) }

    fn payload(mode: ClipMode, title: &str, url: &str, html: &str) -> ClipPayload {
        ClipPayload { version: 1, mode, title: title.into(), url: url.into(), html: html.into() }
    }

    #[test]
    fn article_html_becomes_editable_blocks() {
        let html = r#"<article>
            <h1>Clip Title</h1>
            <p>A <b>bold</b> intro with a <a href="/w/a">relative link</a>.</p>
            <h2>List</h2>
            <ul><li>one</li><li>two</li></ul>
            <blockquote><p>quoted</p></blockquote>
            <pre><code class="language-rust">fn x() {}</code></pre>
            <table><tr><th>A</th><th>B</th></tr><tr><td>1</td><td>2</td></tr></table>
            <p><img src="pic.png" alt="A picture"></p>
        </article>"#;
        let (doc, result) = document_from_clip(&payload(ClipMode::Article, "Clip Title", "https://ex.test/w/page", html));
        assert_eq!(result, ClipResult::Article);
        assert_eq!(doc.title.text, "Clip Title");
        let x = xml(&doc);
        // The repeated H1 is dropped; the rest become native blocks, not a raw HTML blob.
        assert!(!x.contains("<article>"), "{x}");
        assert!(x.contains("<h2>List</h2>"), "{x}");
        assert!(x.contains("<b>bold</b>"), "{x}");
        assert!(x.contains("https://ex.test/w/a"), "{x}");
        assert!(x.contains("<li>one"), "{x}");
        assert!(x.contains("<blockquote>"), "{x}");
        assert!(x.contains("lang=\"rust\""), "{x}");
        assert!(x.contains("<table"), "{x}");
        assert!(x.contains("https://ex.test/w/pic.png"), "{x}");
        assert!(x.contains("来源"), "{x}");
        assert!(x.contains("https://ex.test/w/page"), "{x}");
        assert!(matches!(&doc.blocks[0].kind, BlockKind::Callout { emoji, bg, border, .. }
            if emoji == "↗" && bg.as_ref().is_some_and(|color| color.0 == "light-gray")
            && border.as_ref().is_some_and(|color| color.0 == "gray")));
        assert_eq!(doc.blocks[0].children.len(), 2);
        let date = doc.blocks[0].children[1].text.text.strip_prefix("日期：").unwrap();
        assert!(crate::time::parse_date(date).is_some(), "{date}");
    }

    #[test]
    fn clipped_infobox_fits_columns_without_losing_merged_cells() {
        let html = r#"<table style="width:22em">
            <tr><td colspan="2"><img src="/image.jpg" data-feinotes-width="310"></td></tr>
            <tr><th>Names</th><td>Next Generation Space Telescope</td></tr>
            <tr><th>Launch</th><td><a href="/more">Ariane 5</a></td></tr>
            </table>"#;
        let (doc, result) = document_from_clip(&payload(ClipMode::Article, "Clip", "https://ex.test/page", html));
        assert_eq!(result, ClipResult::Article);
        let BlockKind::Table(table) = &doc.blocks[1].kind else { panic!("missing editable table") };
        assert!(table.col_widths[1] > 3. * table.col_widths[0], "{:?}", table.col_widths);
        assert!(table.col_widths.iter().sum::<f32>() >= 334.);
        assert_eq!(table.rows[0][0].colspan, 2);
        assert!(matches!(table.rows[0][0].blocks[0].kind, BlockKind::Image { .. }));
        assert_eq!(table.rows[2][1].blocks[0].text.runs[0].marks.link.as_deref(), Some("https://ex.test/more"));
    }

    #[test]
    fn selection_and_link_and_fallback() {
        let (doc, r) = document_from_clip(&payload(ClipMode::Selection, "S", "https://ex.test/", "<p>only this</p>"));
        assert_eq!(r, ClipResult::Selection);
        assert!(xml(&doc).contains("only this"), "{}", xml(&doc));

        let (doc, r) = document_from_clip(&payload(ClipMode::Link, "Just a link", "https://ex.test/a", "<p>ignored</p>"));
        assert_eq!(r, ClipResult::Link);
        let x = xml(&doc);
        assert!(!x.contains("ignored"), "{x}");
        assert!(x.contains("https://ex.test/a"), "{x}");
        assert_eq!(doc.title.text, "Just a link");

        let (doc, r) = document_from_clip(&payload(ClipMode::Article, "Empty", "https://ex.test/", "   "));
        assert_eq!(r, ClipResult::LinkFallback);
        assert!(xml(&doc).contains("https://ex.test/"), "{}", xml(&doc));
    }

    #[test]
    fn article_with_only_a_repeated_heading_is_content() {
        let (doc, result) = document_from_clip(&payload(ClipMode::Article, "Only headline", "https://ex.test/", "<h1>Only headline</h1>"));
        assert_eq!(result, ClipResult::Article);
        assert!(xml(&doc).contains("<h1>Only headline</h1>"));
    }

    #[test]
    fn resolve_and_parse_urls() {
        let html = r#"<p><a href="?q=1&amp;p=2#part">one</a> <a href="../b#here">two</a>
            <a href="javascript:alert(1)">three</a></p><img src="file:///tmp/local.png">
            <pre>href="/kept" src='/kept'</pre>"#;
        let (doc, _) = document_from_clip(&payload(ClipMode::Article, "T", "https://ex.test/w/dir/page.html", html));
        let x = xml(&doc);
        assert!(x.contains("https://ex.test/w/dir/page.html?q=1&amp;p=2#part"), "{x}");
        assert!(x.contains("https://ex.test/w/b#here"), "{x}");
        assert!(!x.contains("javascript:") && !x.contains("local.png"), "{x}");
        assert!(x.contains(r#"href="/kept" src='/kept'"#), "{x}");
        assert_eq!(clip_id_from_url("feinotes://clip/3d8a0c2a-6b1e-4c5f-9d2a-1f0e7b6a9c11").as_deref(), Some("3d8a0c2a-6b1e-4c5f-9d2a-1f0e7b6a9c11"));
        assert_eq!(clip_id_from_url("feinotes://clip?id=3d8a0c2a-6b1e-4c5f-9d2a-1f0e7b6a9c11").as_deref(), Some("3d8a0c2a-6b1e-4c5f-9d2a-1f0e7b6a9c11"));
        assert!(clip_id_from_url("feinotes://clip/../etc/passwd").is_none());
        assert!(clip_id_from_url("feinotes://share/?v=2&u=abc").is_none());
        assert!(!url_ok("file:///tmp/x"));
        assert!(ClipPayload::from_slice(br#"{"version":1,"mode":"article","title":"T","url":"https://ex.test/","html":"<p>a</p>"}"#).is_ok());
        assert!(ClipPayload::from_slice(br#"{"version":1,"mode":"article","title":"T","url":"javascript:alert(1)","html":""}"#).is_err());
    }

    #[test]
    fn feishu_like_html_keeps_native_blocks() {
        // The same shapes paste.rs already maps: a done item and a callout.
        let html = "<h2>飞书样例</h2><ul class=\"list-done1\"><li data-list=\"done\"><div>完成</div></li></ul>\
            <div class=\"zoneType-calloutBlock\"><div class=\"callout-container\" data-emoji-id=\"chestnut\">\
            <div class=\"callout-block\"><div>提示</div></div></div></div>";
        let (doc, r) = document_from_clip(&payload(ClipMode::Article, "飞书样例", "https://example.test/wiki/sample", html));
        assert_eq!(r, ClipResult::Article);
        let x = xml(&doc);
        assert!(x.contains("<checkbox done=\"true\">完成</checkbox>"), "{x}");
        assert!(x.contains("<callout emoji=\"🌰\""), "{x}");
    }
}
