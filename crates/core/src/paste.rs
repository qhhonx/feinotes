//! Clipboard import: HTML (other apps, web pages) and Markdown to DocxXML
//! blocks. Reading the pasteboard itself is `clipboard.rs`.

use crate::model::*;
use html5ever::tendril::TendrilSink;
use markup5ever_rcdom::{Handle, NodeData, RcDom};

pub fn html_to_blocks(html: &str) -> Vec<Block> { html_to_blocks_with(html, |_| {}) }

pub(crate) fn html_to_blocks_with(html: &str, prepare: impl FnOnce(&Handle)) -> Vec<Block> {
    let Ok(dom) = html5ever::parse_document(RcDom::default(), Default::default()).from_utf8().read_from(&mut html.as_bytes()) else {
        return vec![];
    };
    prepare(&dom.document);
    let root = find(&dom.document, "body").unwrap_or_else(|| dom.document.clone());
    inline_stylesheet(&dom.document);
    let mut out = vec![];
    let ctx = Ctx { native: attr(&root, "data-fei-rich-text").as_deref() == Some("rtf"), ..Ctx::default() };
    container(&root, &ctx, &mut out);
    // Markdown typed into another app's rich text still converts (inline).
    if !has_class(&dom.document, "lark-doc") {
        reparse_markdown(&mut out);
    }
    out
}

fn has_class(n: &Handle, class: &str) -> bool {
    has_own_class(n, class) || n.children.borrow().iter().any(|c| has_class(c, class))
}

fn has_own_class(n: &Handle, class: &str) -> bool {
    attr(n, "class").is_some_and(|c| c.split_whitespace().any(|c| c == class))
}

/// A callout: colours snap to the nearest swatch, the emoji id
/// (`data-emoji-id`) to its character.
fn callout(n: &Handle, ctx: &Ctx) -> Block {
    let st = style(n);
    let get = |k: &str| st.iter().find(|(p, _)| p == k).and_then(|(_, v)| parse_color(v));
    let near = |c: (u8, u8, u8, f32), names: &mut dyn Iterator<Item = &str>, f: fn(&str) -> Option<crate::palette::Rgba>| {
        names
            .filter_map(|n| Some((n, f(n)?)))
            .min_by_key(|(_, p)| {
                let d = |a: u8, b: u8| (a as i32 - b as i32).pow(2);
                d(c.0, p.r) + d(c.1, p.g) + d(c.2, p.b)
            })
            .map(|(n, _)| ColorName(n.into()))
    };
    let bg = get("background-color").and_then(|c| near(c, &mut crate::palette::CALLOUT_BG_COLORS.iter().flatten().copied(), crate::palette::callout_bg));
    let border = get("border-color").and_then(|c| near(c, &mut crate::palette::HUES.iter().copied(), crate::palette::callout_border));
    let emoji = n
        .parent
        .take()
        .and_then(|w| {
            let p = w.upgrade();
            n.parent.set(Some(w));
            p
        })
        .and_then(|p| attr(&p, "data-emoji-id"))
        .and_then(|id| crate::emoji::by_id(&id))
        .unwrap_or("💡");
    let mut kids = vec![];
    container(n, ctx, &mut kids);
    if kids.is_empty() {
        kids.push(Block::text(""));
    }
    Block::new(BlockKind::Callout { emoji: emoji.into(), bg, border, text_color: None, md: None }, RichText::default()).with_children(kids)
}

/// Unmarked runs of text blocks are read as inline Markdown.
fn reparse_markdown(blocks: &mut [Block]) {
    for b in blocks {
        reparse_markdown(&mut b.children);
        if let BlockKind::Table(t) = &mut b.kind {
            for cell in t.rows.iter_mut().flatten() {
                reparse_markdown(&mut cell.blocks);
            }
        }
        if !b.kind.has_text() || matches!(b.kind, BlockKind::Code { .. }) {
            continue;
        }
        let mut out = RichText::default();
        for (r, m) in b.text.spans() {
            if *m == Marks::default() {
                out.append(&md_inline(&b.text.text[r]));
            } else {
                out.append(&b.text.slice(r));
            }
        }
        b.text = out;
    }
}

/// Content that never becomes document text.
const SKIP: &[&str] = &[
    "head", "title", "meta", "link", "style", "script", "noscript", "template", "iframe", "object", "embed", "video", "audio",
    "canvas", "svg", "math", "button", "select", "option", "textarea", "input", "map", "area", "source", "track",
];

/// Elements that break the inline flow (their content forms new paragraphs).
const BLOCK: &[&str] = &[
    "p", "div", "section", "article", "header", "footer", "main", "aside", "nav", "figure", "figcaption", "center", "address",
    "dl", "dt", "dd", "form", "fieldset", "legend", "details", "summary", "hgroup", "html", "body", "tbody", "thead", "tfoot", "tr",
    "td", "th", "caption",
];

#[derive(Clone, Default)]
struct Ctx {
    marks: Marks,
    align: Option<Align>,
    native: bool,
    lark: bool,
    numbered_body: bool,
    answer: bool,
}

fn tag(n: &Handle) -> Option<String> {
    match &n.data {
        NodeData::Element { name, .. } => Some(name.local.to_string().to_ascii_lowercase()),
        _ => None,
    }
}

fn attr(n: &Handle, key: &str) -> Option<String> {
    match &n.data {
        NodeData::Element { attrs, .. } => attrs.borrow().iter().find(|a| &*a.name.local == key).map(|a| a.value.to_string()),
        _ => None,
    }
}

fn find(n: &Handle, name: &str) -> Option<Handle> {
    if tag(n).as_deref() == Some(name) {
        return Some(n.clone());
    }
    n.children.borrow().iter().find_map(|c| find(c, name))
}

/// Declarations of the inline `style` attribute, lowercased.
fn style(n: &Handle) -> Vec<(String, String)> {
    attr(n, "style")
        .unwrap_or_default()
        .split(';')
        .filter_map(|d| {
            let (k, v) = d.split_once(':')?;
            Some((k.trim().to_ascii_lowercase(), v.trim().to_ascii_lowercase()))
        })
        .collect()
}

/// AppKit's RTF exporter puts run attributes in `p.p1` / `span.s1` rules.
/// Resolve only local tag/class selectors; never load a stylesheet or URL.
fn inline_stylesheet(root: &Handle) {
    fn collect(n: &Handle, rules: &mut Vec<(String, String)>) {
        if tag(n).as_deref() == Some("style") {
            let mut css = String::new();
            for c in n.children.borrow().iter() { if let NodeData::Text { contents } = &c.data { css.push_str(&contents.borrow()); } }
            for rule in css.split('}') {
                let Some((selectors, body)) = rule.split_once('{') else { continue };
                for selector in selectors.split(',').map(str::trim) {
                    if !selector.is_empty() && selector.bytes().all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c)) {
                        rules.push((selector.into(), body.into()));
                    }
                }
            }
        }
        for c in n.children.borrow().iter() { collect(c, rules); }
    }
    fn apply(n: &Handle, rules: &[(String, String)]) {
        if let (Some(t), NodeData::Element { attrs, .. }) = (tag(n), &n.data) {
            let classes = attr(n, "class").unwrap_or_default();
            let mut css = String::new();
            for (selector, body) in rules {
                let mut parts = selector.split('.');
                let head = parts.next().unwrap_or("");
                if (head.is_empty() || head.eq_ignore_ascii_case(&t)) && parts.all(|c| classes.split_whitespace().any(|k| k == c)) {
                    css.push_str(body); css.push(';');
                }
            }
            if !css.is_empty() {
                css.push_str(&attr(n, "style").unwrap_or_default());
                let mut attrs = attrs.borrow_mut();
                if let Some(a) = attrs.iter_mut().find(|a| &*a.name.local == "style") { a.value = css.into(); }
                else { attrs.push(html5ever::Attribute { name: html5ever::QualName::new(None, "".into(), "style".into()), value: css.into() }); }
            }
        }
        for c in n.children.borrow().iter() { apply(c, rules); }
    }
    let mut rules = vec![];
    collect(root, &mut rules);
    rules.sort_by_key(|(s, _)| s.bytes().filter(|&c| c == b'.').count());
    if !rules.is_empty() { apply(root, &rules); }
}

fn font_px(st: &[(String, String)]) -> Option<f32> {
    let v = st.iter().find(|(k, _)| k == "font-size").map(|(_, v)| v.as_str()).or_else(|| {
        st.iter().find(|(k, _)| k == "font").and_then(|(_, v)| v.split_whitespace().find(|p| p.ends_with("px") || p.ends_with("pt")))
    })?;
    if let Some(n) = v.strip_suffix("px") {
        return n.trim().parse().ok();
    }
    v.strip_suffix("pt").and_then(|n| n.trim().parse::<f32>().ok()).map(|pt| pt * 4. / 3.)
}

fn monospace(st: &[(String, String)]) -> bool {
    st.iter().any(|(k, v)| matches!(k.as_str(), "font" | "font-family") && ["monospace", "menlo", "monaco", "courier", "sfmono"].iter().any(|f| v.contains(f)))
}

fn hidden(st: &[(String, String)]) -> bool {
    // `mso-list:Ignore`: Word's list marker, which the item kind stands for.
    st.iter().any(|(k, v)| (k == "display" && v.starts_with("none")) || (k == "visibility" && v == "hidden") || (k == "mso-list" && v == "ignore"))
}

/// Word's list paragraph (`mso-list:l0 level2 lfo1`): its level, from 1.
fn word_list_level(st: &[(String, String)]) -> Option<usize> {
    let v = &st.iter().find(|(k, _)| k == "mso-list")?.1;
    v.split_whitespace().find_map(|w| w.strip_prefix("level")?.parse().ok()).filter(|&l| l >= 1)
}

/// The text of Word's list marker (`1.`, `a)`, `一、`, `·`, `o`).
fn word_marker(n: &Handle) -> Option<String> {
    if style(n).iter().any(|(k, v)| k == "mso-list" && v == "ignore") {
        let mut s = String::new();
        raw_text(n, &mut s);
        return Some(s.trim().to_string());
    }
    n.children.borrow().iter().find_map(word_marker)
}

fn align_of(n: &Handle, st: &[(String, String)]) -> Option<Align> {
    let v = st.iter().find(|(k, _)| k == "text-align").map(|(_, v)| v.clone()).or_else(|| attr(n, "align"))?;
    match v.trim().to_ascii_lowercase().as_str() {
        "center" | "-webkit-center" => Some(Align::Center),
        "right" | "end" | "-webkit-right" => Some(Align::Right),
        "left" | "start" | "justify" => Some(Align::Left),
        _ => None,
    }
}

/// `ctx` with the marks an inline element and its style add.
fn inline_ctx(n: &Handle, t: &str, st: &[(String, String)], ctx: &Ctx) -> Ctx {
    let mut c = ctx.clone();
    let m = &mut c.marks;
    match t {
        "b" | "strong" => m.bold = true,
        "i" | "em" | "cite" | "dfn" | "var" => m.italic = true,
        "u" | "ins" => m.underline = true,
        "s" | "strike" | "del" => m.strike = true,
        "code" | "kbd" | "samp" | "tt" => m.code = true,
        "a" => {
            if let Some(h) = attr(n, "href").map(|h| h.trim().to_string()).filter(|h| link_ok(h)) {
                m.link = Some(h);
            }
        }
        _ => {}
    }
    for (k, v) in st {
        match k.as_str() {
            "font" => {
                m.bold = v.contains("bold") || v.contains("heavy");
                m.italic = v.contains("italic") || v.contains("oblique");
                m.code |= monospace(st);
            }
            "font-family" if monospace(st) => m.code = true,
            "font-weight" => {
                m.bold = match v.as_str() {
                    "bold" | "bolder" => true,
                    "normal" | "lighter" => false,
                    n => n.parse::<u32>().map_or(m.bold, |w| w >= 700),
                }
            }
            "font-style" => m.italic = v.starts_with("italic") || v.starts_with("oblique"),
            "text-decoration" | "text-decoration-line" => {
                m.underline |= v.contains("underline");
                m.strike |= v.contains("line-through");
            }
            "color" => {
                if let Some(n) = parse_color(v).and_then(palette_text) {
                    m.text_color = n;
                }
            }
            "background-color" | "background" => {
                if let Some(n) = parse_color(v).and_then(palette_bg) {
                    m.bg_color = n;
                }
            }
            _ => {}
        }
    }
    // Native default ink follows the destination appearance. Explicit
    // highlight foregrounds remain attached to their imported background.
    if c.native && m.bg_color.is_none() && m.text_color.as_ref().is_some_and(|c| matches!(c.0.as_str(), "#000000" | "#ffffff")) { m.text_color = None; }
    c
}

/// `#rgb`, `#rrggbb`, `rgb(…)` / `rgba(…)` → (r, g, b, alpha).
fn parse_color(v: &str) -> Option<(u8, u8, u8, f32)> {
    let v = v.trim().trim_end_matches("!important").trim();
    if let Some(h) = v.strip_prefix('#') {
        if !h.bytes().all(|c| c.is_ascii_hexdigit()) { return None; }
        let x = |s: &str| u8::from_str_radix(s, 16).ok();
        return match h.len() {
            3 => {
                let d: Vec<u8> = h.chars().map(|c| x(&c.to_string()).map(|n| n * 17)).collect::<Option<_>>()?;
                Some((d[0], d[1], d[2], 1.))
            }
            6 => Some((x(&h[0..2])?, x(&h[2..4])?, x(&h[4..6])?, 1.)),
            8 => Some((x(&h[0..2])?, x(&h[2..4])?, x(&h[4..6])?, x(&h[6..8])? as f32 / 255.)),
            _ => None,
        };
    }
    let named = match v { "black" => Some((0, 0, 0, 1.)), "white" => Some((255, 255, 255, 1.)), "red" => Some((255, 0, 0, 1.)), "blue" => Some((0, 0, 255, 1.)), "transparent" => Some((0, 0, 0, 0.)), _ => None };
    if named.is_some() { return named; }
    let inner = v.strip_prefix("rgba(").or_else(|| v.strip_prefix("rgb("))?.strip_suffix(')')?;
    let parts: Vec<&str> = inner.split([',', ' ', '/']).filter(|p| !p.is_empty()).collect();
    if !matches!(parts.len(), 3 | 4) { return None; }
    let n = |i: usize, scale: f32| { let s = parts.get(i)?.trim(); let v = s.trim_end_matches('%').parse::<f32>().ok()?; v.is_finite().then_some(if s.ends_with('%') { v * scale / 100. } else { v }) };
    Some((n(0, 255.)?.clamp(0., 255.).round() as u8, n(1, 255.)?.clamp(0., 255.).round() as u8, n(2, 255.)?.clamp(0., 255.).round() as u8, parts.get(3).map_or(Some(1.), |_| n(3, 1.))?.clamp(0., 1.)))
}

fn same(a: (u8, u8, u8, f32), b: (u8, u8, u8, f32)) -> bool {
    a.0 == b.0 && a.1 == b.1 && a.2 == b.2 && (a.3 - b.3).abs() < 0.02
}

/// Some(None) is the default text color.
fn palette_text(c: (u8, u8, u8, f32)) -> Option<Option<ColorName>> {
    crate::palette::FONT_COLORS
        .iter()
        .find(|(_, v)| same(c, ((v >> 16) as u8, (v >> 8) as u8, *v as u8, 1.)))
        .map(|(n, _)| n.map(|n| ColorName(n.into())))
        .or_else(|| Some(Some(ColorName(crate::palette::literal_name(crate::palette::rgba(c.0, c.1, c.2, c.3))))))
}

fn palette_bg(c: (u8, u8, u8, f32)) -> Option<Option<ColorName>> {
    if c.3 == 0. {
        return Some(None);
    }
    crate::palette::BG_COLORS
        .iter()
        .flatten()
        .find(|n| crate::palette::bg_color(n).is_some_and(|p| same(c, (p.r, p.g, p.b, p.a))))
        .map(|n| Some(ColorName(n.to_string())))
        .or_else(|| Some(Some(ColorName(crate::palette::literal_name(crate::palette::rgba(c.0, c.1, c.2, c.3))))))
}

pub fn link_ok(h: &str) -> bool {
    let l = h.to_ascii_lowercase();
    ["http://", "https://", "mailto:", "ftp://"].iter().any(|p| l.starts_with(p))
}

/// Relative Markdown file references, including fragments on the current page.
pub fn relative_link(s: &str) -> bool {
    !s.is_empty() && !s.contains([':', '\\']) && !s.starts_with('/') && !s.chars().any(char::is_control)
        && (s.starts_with(['.', '#']) || s.contains('/') || s.split('#').next().and_then(|p| std::path::Path::new(p).extension()).is_some())
}

fn container(n: &Handle, ctx: &Ctx, out: &mut Vec<Block>) {
    let mut para = RichText::default();
    for c in n.children.borrow().iter() {
        node(c, ctx, out, &mut para);
    }
    flush(&mut para, ctx, out);
}

fn node(n: &Handle, ctx: &Ctx, out: &mut Vec<Block>, para: &mut RichText) {
    match &n.data {
        NodeData::Text { contents } => push_text(para, &contents.borrow(), &ctx.marks),
        NodeData::Element { .. } => {
            let t = tag(n).unwrap_or_default();
            let st = style(n);
            if SKIP.contains(&t.as_str()) || hidden(&st) {
                return;
            }
            let mut bctx = inline_ctx(n, &t, &st, ctx);
            bctx.lark |= has_own_class(n, "lark-doc") || attr(n, "data-lark-html-role").as_deref() == Some("root")
                || (has_own_class(n, "ace-line") && attr(n, "data-list").as_deref() == Some("number"));
            bctx.answer |= attr(n, "data-message-author-role").as_deref() == Some("assistant")
                || has_own_class(n, "ds-markdown") || has_own_class(n, "qwen-markdown");
            // Take the source once. KaTeX also includes a second, visual copy of each glyph.
            if bctx.answer && has_own_class(n, "katex")
                && let Some(annotation) = find(n, "annotation")
                && attr(&annotation, "encoding").as_deref() == Some("application/x-tex") {
                let mut src = String::new();
                raw_text(&annotation, &mut src);
                if !src.trim().is_empty() {
                    let mut marks = bctx.marks.clone();
                    marks.inline = Some(crate::docxml::to_inline(InlineKind::Equation(src)));
                    para.push(crate::editor::core::EQUATION, marks);
                    return;
                }
            }
            if let Some(a) = align_of(n, &st) {
                bctx.align = Some(a);
            }
            match t.as_str() {
                "br" => {
                    trim_end_spaces(para);
                    para.push("\n", ctx.marks.clone());
                }
                // Superscript / subscript text is wrapped in parentheses.
                "sup" | "sub" => {
                    let c = inline_ctx(n, &t, &st, ctx);
                    para.push("(", c.marks.clone());
                    for ch in n.children.borrow().iter() {
                        node(ch, &c, out, para);
                    }
                    para.push(")", c.marks.clone());
                }
                "img" => {
                    flush(para, ctx, out);
                    out.extend(image(n, &bctx));
                }
                "hr" => {
                    flush(para, ctx, out);
                    out.push(Block::new(BlockKind::Divider, RichText::default()));
                }
                "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                    flush(para, ctx, out);
                    let level = t[1..].parse().unwrap_or(1);
                    let mut kids = vec![];
                    container(n, &bctx, &mut kids);
                    let mut text = RichText::default();
                    for (i, k) in kids.iter().filter(|k| k.kind.has_text()).enumerate() {
                        if i > 0 {
                            text.push("\n", Marks::default());
                        }
                        text.append(&k.text);
                    }
                    if !text.is_empty() {
                        let mut b = Block::new(BlockKind::Heading { level, seq_auto: false }, text);
                        b.align = bctx.align.unwrap_or_default();
                        out.push(b);
                    }
                    out.extend(kids.into_iter().filter(|k| !k.kind.has_text()));
                }
                "ul" | "ol" | "menu" => {
                    flush(para, ctx, out);
                    list(n, &bctx, out, t == "ol");
                }
                "li" => {
                    flush(para, ctx, out);
                    out.push(item(n, &bctx, false, None));
                }
                "blockquote" => {
                    flush(para, ctx, out);
                    let mut kids = vec![];
                    container(n, &bctx, &mut kids);
                    if !kids.is_empty() {
                        out.push(Block::new(BlockKind::Quote, RichText::default()).with_children(kids));
                    }
                }
                "pre" => {
                    flush(para, ctx, out);
                    out.push(code(n));
                }
                "table" => {
                    flush(para, ctx, out);
                    out.extend(table(n, &bctx));
                }
                // Clipped editors can have indented blocks under a plain paragraph.
                "div" if attr(n, "data-feinotes-nested").as_deref() == Some("text") => {
                    flush(para, ctx, out);
                    let mut kids = vec![];
                    container(n, &bctx, &mut kids);
                    if kids.first().is_some_and(|b| matches!(b.kind, BlockKind::Text)) {
                        let mut parent = kids.remove(0);
                        parent.children = kids;
                        out.push(parent);
                    } else {
                        out.extend(kids);
                    }
                }
                // Word's lists are paragraphs with a level; deeper ones go
                // under the item before them.
                _ if t == "p" && word_list_level(&st).is_some() => {
                    flush(para, ctx, out);
                    let ordered = word_marker(n).is_some_and(|m| m.ends_with(['.', ')', '、', '）']));
                    let b = item(n, &bctx, ordered, None);
                    let (mut depth, mut list) = (0, &*out);
                    while depth + 1 < word_list_level(&st).unwrap_or(1)
                        && let Some(l) = list.last().filter(|l| matches!(l.kind, BlockKind::Bullet { .. } | BlockKind::Ordered { .. } | BlockKind::Todo { .. }))
                    {
                        (depth, list) = (depth + 1, &l.children);
                    }
                    let mut list = &mut *out;
                    for _ in 0..depth {
                        list = &mut list.last_mut().unwrap().children;
                    }
                    list.push(b);
                }
                // 高亮块: `.callout-block` carries the colours, the container
                // above it the emoji id.
                _ if has_own_class(n, "callout-block") => {
                    flush(para, ctx, out);
                    out.push(callout(n, &bctx));
                }
                _ if bctx.native && t == "p" && monospace(&st) && find(n, "img").is_none() => {
                    flush(para, ctx, out);
                    out.push(code(n));
                }
                _ if BLOCK.contains(&t.as_str()) => {
                    flush(para, ctx, out);
                    let before = out.len();
                    container(n, &bctx, out);
                    // Big text (a styled title) reads as a heading 1.
                    let level = font_px(&st).and_then(|px| {
                        if bctx.native { if px >= 19. { Some(1) } else if px >= 16. { Some(2) } else { None } }
                        else { (px >= 20.).then_some(1) }
                    });
                    if !bctx.numbered_body && let Some(level) = level {
                        for b in &mut out[before..] {
                            if matches!(b.kind, BlockKind::Text) && b.children.is_empty()
                                && (!bctx.native || !b.text.is_empty() && b.text.runs.iter().all(|r| r.marks.bold))
                            {
                                b.kind = BlockKind::Heading { level, seq_auto: false };
                            }
                        }
                    }
                    // An empty paragraph is a blank line.
                    if out.len() == before && t == "p" && !bctx.answer {
                        let mut b = Block::text("");
                        b.align = bctx.align.unwrap_or_default();
                        out.push(b);
                    }
                }
                _ => {
                    let c = inline_ctx(n, &t, &st, ctx);
                    for ch in n.children.borrow().iter() {
                        node(ch, &c, out, para);
                    }
                }
            }
        }
        _ => {
            for ch in n.children.borrow().iter() {
                node(ch, ctx, out, para);
            }
        }
    }
}

/// HTML whitespace collapsing: runs become one space, none at line start.
fn push_text(para: &mut RichText, s: &str, marks: &Marks) {
    let mut t = String::with_capacity(s.len());
    let mut space = para.text.is_empty() || para.text.ends_with([' ', '\n']);
    for c in s.chars() {
        if c.is_ascii_whitespace() {
            if !space {
                t.push(' ');
                space = true;
            }
        } else {
            t.push(if c == '\u{a0}' { ' ' } else { c });
            space = false;
        }
    }
    if !t.is_empty() {
        para.push(&t, marks.clone());
    }
}

fn trim_end_spaces(t: &mut RichText) {
    let end = t.text.trim_end_matches(' ').len();
    if end < t.text.len() {
        *t = t.slice(0..end);
    }
}

fn flush(para: &mut RichText, ctx: &Ctx, out: &mut Vec<Block>) {
    let t = std::mem::take(para);
    let start = t.text.len() - t.text.trim_start_matches(' ').len();
    let end = t.text.trim_end_matches(' ').len();
    if end <= start || t.text[start..end].chars().all(|c| c == '\n') {
        return;
    }
    // A soft break stays in its paragraph, including the run marks on each side.
    let t = t.slice(start..end);
    let mut b = Block::new(BlockKind::Text, t);
    b.align = ctx.align.unwrap_or_default();
    out.push(b);
}

fn list(n: &Handle, ctx: &Ctx, out: &mut Vec<Block>, ordered: bool) {
    let start: Option<u32> = attr(n, "start").and_then(|s| s.trim().parse().ok()).filter(|&s| s != 1);
    let mut items: Vec<Block> = vec![];
    for c in n.children.borrow().iter() {
        match tag(c).as_deref() {
            Some("li") => {
                let seq = if items.is_empty() { start } else { None };
                if ordered && has_own_class(c, "ace-line") && attr(c, "data-list").as_deref() == Some("number") {
                    items.push(item(c, &Ctx { lark: true, ..ctx.clone() }, ordered, seq));
                } else {
                    items.push(item(c, ctx, ordered, seq));
                }
            }
            // A list nested straight in a list belongs to the item before it.
            Some(t @ ("ul" | "ol")) => {
                let mut kids = vec![];
                list(c, ctx, &mut kids, t == "ol");
                match items.last_mut() {
                    Some(last) => last.children.extend(kids),
                    None => items.extend(kids),
                }
            }
            Some(_) => {
                let mut kids = vec![];
                container(c, ctx, &mut kids);
                items.extend(kids);
            }
            None => {}
        }
    }
    out.extend(items);
}

/// One `<li>`: its first paragraph is the item's text, the rest children.
fn item(li: &Handle, ctx: &Ctx, ordered: bool, seq: Option<u32>) -> Block {
    let dash_of = |n: &Handle| style(n).into_iter().find(|(k, _)| k == "list-style-type").map(|(_, v)| {
        let v = v.trim_matches(['\'', '"']).trim();
        matches!(v, "dash" | "hyphen") || v.starts_with(['-', '–', '—', '−'])
    });
    let dash = dash_of(li).or_else(|| li.parent.take().and_then(|p| { let parent = p.upgrade(); li.parent.set(Some(p)); parent.and_then(|p| dash_of(&p)) })).unwrap_or(false);
    let kind = match checkbox(li) {
        Some(done) => BlockKind::Todo { done },
        None if ordered => BlockKind::Ordered { seq: attr(li, "value").and_then(|v| v.trim().parse().ok()).or(seq) },
        None => BlockKind::Bullet { dash },
    };
    let mut kids = vec![];
    if ctx.lark && matches!(kind, BlockKind::Ordered { .. }) {
        container(li, &Ctx { numbered_body: true, ..ctx.clone() }, &mut kids);
    } else {
        container(li, ctx, &mut kids);
    }
    // A numbered heading is one item, not an empty list item followed by a heading.
    if ctx.lark && matches!(kind, BlockKind::Ordered { .. })
        && let Some(BlockKind::Heading { level, .. }) = kids.first().map(|b| b.kind.clone()) {
        let mut heading = kids.remove(0);
        heading.kind = BlockKind::Heading { level, seq_auto: true };
        heading.children.extend(kids);
        return heading;
    }
    let text = match kids.first() {
        Some(b) if matches!(b.kind, BlockKind::Text) && b.children.is_empty() => kids.remove(0).text,
        _ => RichText::default(),
    };
    Block::new(kind, text).with_children(kids)
}

/// `Some(checked)` when the item carries a checkbox of its own (GFM task lists).
fn checkbox(li: &Handle) -> Option<bool> {
    // `<li data-list="done">` (checked) / `"check"` (inferred, unchecked).
    match attr(li, "data-list").as_deref() {
        Some("done") => return Some(true),
        Some("check" | "undone" | "todo") => return Some(false),
        _ => {}
    }
    fn walk(n: &Handle) -> Option<bool> {
        for c in n.children.borrow().iter() {
            match tag(c).as_deref() {
                Some("ul" | "ol") => {}
                Some("input") if attr(c, "type").is_some_and(|t| t.eq_ignore_ascii_case("checkbox")) => {
                    return Some(attr(c, "checked").is_some());
                }
                Some(_) => {
                    if let Some(v) = walk(c) {
                        return Some(v);
                    }
                }
                None => {}
            }
        }
        None
    }
    walk(li)
}

fn raw_text(n: &Handle, out: &mut String) {
    match &n.data {
        NodeData::Text { contents } => out.push_str(&contents.borrow().replace('\u{a0}', " ")),
        NodeData::Element { .. } => match tag(n).as_deref() {
            Some("br") => out.push('\n'),
            Some(t) if SKIP.contains(&t) => {}
            Some(t) => {
                let block = matches!(t, "div" | "p" | "li" | "tr");
                if block && !out.is_empty() && !out.ends_with('\n') {
                    out.push('\n');
                }
                for c in n.children.borrow().iter() {
                    raw_text(c, out);
                }
            }
            None => {}
        },
        _ => {
            for c in n.children.borrow().iter() {
                raw_text(c, out);
            }
        }
    }
}

fn code(pre: &Handle) -> Block {
    let mut text = String::new();
    raw_text(pre, &mut text);
    let text = text.replace("\r\n", "\n");
    let text = text.strip_suffix('\n').unwrap_or(&text).to_string();
    let lang = code_lang(pre).map_or(crate::lang::from_token(""), |l| crate::lang::resolve(&l).to_string());
    Block::new(BlockKind::Code { lang, caption: None, wrap: false, show_code: false }, RichText::plain(text))
}

/// Language from `language-x` / `lang-x` / `highlight-source-x` classes or a
/// `lang` attribute on the `<pre>`, its `<code>` or a wrapping element.
fn code_lang(pre: &Handle) -> Option<String> {
    let mut nodes = vec![pre.clone()];
    nodes.extend(pre.children.borrow().iter().filter(|c| tag(c).as_deref() == Some("code")).cloned());
    if let Some(p) = pre.parent.take() {
        if let Some(p) = p.upgrade() {
            nodes.push(p);
        }
        pre.parent.set(Some(p));
    }
    for n in &nodes {
        for key in ["data-lark-language", "data-lang", "data-language"] {
            if let Some(v) = attr(n, key).filter(|v| !v.trim().is_empty()) {
                return Some(v);
            }
        }
        let classes = attr(n, "class").unwrap_or_default();
        let classes: Vec<&str> = classes.split_whitespace().collect();
        if classes.contains(&"hljs")
            && let Some(l) = classes.iter().find(|c| **c != "hljs" && !c.starts_with("hljs-"))
        {
            return Some(l.to_string());
        }
        for c in classes {
            for p in ["language-", "lang-", "highlight-source-", "data-lark-language-"] {
                if let Some(l) = c.strip_prefix(p).filter(|l| !l.is_empty()) {
                    return Some(l.to_string());
                }
            }
        }
    }
    None
}

fn image(n: &Handle, ctx: &Ctx) -> Option<Block> {
    let src = attr(n, "src")?.trim().to_string();
    let l = src.to_ascii_lowercase();
    let src = if l.starts_with("http://") || l.starts_with("https://") || l.starts_with("data:image/") {
        src
    } else {
        let p = src.strip_prefix("file://")?;
        percent_decode(p)
    };
    let width = attr(n, "data-feinotes-width").and_then(|v| v.parse::<f32>().ok()).filter(|w| (8. ..=1200.).contains(w));
    let caption = attr(n, "data-feinotes-caption").filter(|s| !s.is_empty()).map(|s| s.chars().take(500).collect());
    let align = if width.is_some() || caption.is_some() { ctx.align.unwrap_or(Align::Center) } else { Align::Center };
    let mut b = Block::new(
        BlockKind::Image { src_kind: "src".into(), src, width, height: None, caption, crop: None },
        RichText::default(),
    );
    b.align = align;
    Some(b)
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && s.is_char_boundary(i + 3)
            && let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16)
        {
            out.push(v);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn width_px(n: &Handle) -> Option<f32> {
    let st = style(n);
    let v = st.iter().find(|(k, _)| k == "width").map(|(_, v)| v.clone()).or_else(|| attr(n, "width"))?;
    let v = v.trim();
    v.strip_suffix("px").unwrap_or(v).trim().parse::<f32>().ok().filter(|w| w.is_finite() && *w > 0.)
}

/// Column widths from `<col>`s, else the first row's single-column cells.
fn html_width_hints(table: &Handle, trs: &[(Handle, bool)], ncols: usize) -> Vec<Option<f32>> {
    let mut w: Vec<Option<f32>> = vec![None; ncols];
    let mut cols = vec![];
    for c in table.children.borrow().iter() {
        match tag(c).as_deref() {
            Some("colgroup") => cols.extend(c.children.borrow().iter().filter(|x| tag(x).as_deref() == Some("col")).cloned()),
            Some("col") => cols.push(c.clone()),
            _ => {}
        }
    }
    let mut i = 0;
    for col in &cols {
        let span: usize = attr(col, "span").and_then(|s| s.trim().parse().ok()).unwrap_or(1).max(1).min(ncols - i);
        w[i..i + span].fill(width_px(col));
        i += span;
        if i == ncols { break; }
    }
    if let Some((tr, _)) = trs.first() {
        let mut c = 0;
        for td in tr.children.borrow().iter().filter(|x| matches!(tag(x).as_deref(), Some("td" | "th"))) {
            let span: usize = attr(td, "colspan").and_then(|s| s.trim().parse().ok()).unwrap_or(1).clamp(1, 64);
            if span == 1
                && let Some(x) = w.get_mut(c)
                && x.is_none()
            {
                *x = width_px(td);
            }
            c += span;
        }
    }
    w
}

fn table(n: &Handle, ctx: &Ctx) -> Option<Block> {
    fn rows_of(n: &Handle, out: &mut Vec<(Handle, bool)>, head: bool) {
        for c in n.children.borrow().iter() {
            match tag(c).as_deref() {
                Some("thead") => rows_of(c, out, true),
                Some("tbody" | "tfoot") => rows_of(c, out, head),
                Some("tr") => out.push((c.clone(), head)),
                _ => {}
            }
        }
    }
    let mut trs = vec![];
    rows_of(n, &mut trs, false);
    let mut rows: Vec<Vec<TableCell>> = vec![];
    let mut taken: Vec<Vec<bool>> = vec![];
    let mut all_th = vec![];
    for (r, (tr, _)) in trs.iter().enumerate() {
        if rows.len() <= r {
            rows.resize_with(r + 1, Vec::new);
            taken.resize_with(r + 1, Vec::new);
        }
        let mut c = 0;
        let mut th = true;
        for td in tr.children.borrow().iter() {
            let t = tag(td).unwrap_or_default();
            if t != "td" && t != "th" {
                continue;
            }
            th &= t == "th";
            while taken[r].get(c).copied().unwrap_or(false) {
                c += 1;
            }
            let colspan: usize = attr(td, "colspan").and_then(|v| v.trim().parse().ok()).unwrap_or(1).clamp(1, 64);
            let rowspan: usize = attr(td, "rowspan").and_then(|v| v.trim().parse().ok()).unwrap_or(1).clamp(1, trs.len() - r);
            for rr in r..r + rowspan {
                if rows.len() <= rr {
                    rows.resize_with(rr + 1, Vec::new);
                    taken.resize_with(rr + 1, Vec::new);
                }
                if taken[rr].len() < c + colspan {
                    taken[rr].resize(c + colspan, false);
                }
                if rows[rr].len() < c + colspan {
                    rows[rr].resize_with(c + colspan, TableCell::covered);
                }
                for cc in c..c + colspan {
                    taken[rr][cc] = true;
                }
            }
            let mut blocks = vec![];
            container(td, &Ctx { align: align_of(td, &style(td)).or(ctx.align), lark: ctx.lark, answer: ctx.answer, ..Ctx::default() }, &mut blocks);
            // Cells hold no nested tables.
            blocks.retain(|b| !matches!(b.kind, BlockKind::Table(_)));
            if blocks.is_empty() {
                blocks.push(Block::text(""));
            }
            rows[r][c] = TableCell { blocks, colspan: colspan as u32, rowspan: rowspan as u32, ..TableCell::empty() };
            c += colspan;
        }
        all_th.push(th && c > 0);
    }
    let ncols = rows.iter().map(|r| r.len()).max().unwrap_or(0);
    if ncols == 0 {
        return None;
    }
    for (r, row) in rows.iter_mut().enumerate() {
        row.resize_with(ncols, TableCell::covered);
        for (c, cell) in row.iter_mut().enumerate() {
            if cell.is_covered() && !taken[r].get(c).copied().unwrap_or(false) {
                *cell = TableCell::empty();
            }
        }
    }
    let head = trs.iter().take_while(|(_, h)| *h).count();
    let header_rows = if head > 0 { head } else { usize::from(all_th.first().copied().unwrap_or(false)) };
    let col_widths = content_table_widths(&rows, &html_width_hints(n, &trs, ncols));
    let mut t = Table { col_widths, header_rows, rows, ..Default::default() };
    t.repair();
    Some(Block::new(BlockKind::Table(t), RichText::default()))
}

// ---- Markdown (plain-text paste, behavior-spec §2.5)

/// Parses Markdown into blocks with the same rules as the live shortcuts plus
/// fences, nesting by indentation, pipe tables, images and links.
pub fn markdown_to_blocks(text: &str, off: Off) -> Vec<Block> {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = text.trim_end_matches('\n').split('\n').collect();
    let _file = FileRules::set(off.file);
    md_blocks(&lines, off, None)
}

thread_local! { static FILE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
/// While a whole file is read (`Off::file`), its own rules: `~x~` is the text
/// itself (Obsidian, Typora and GitHub never read it as an underline, which a
/// paste from Feishu means by it). Restores the previous setting when dropped.
struct FileRules(bool);
impl FileRules {
    fn set(on: bool) -> Self { FileRules(FILE.with(|f| f.replace(on))) }
}
impl Drop for FileRules { fn drop(&mut self) { FILE.with(|f| f.set(self.0)) } }

/// `markdown_to_blocks`, and the lines (`[start, end)` of `text` split at
/// `\n`, CRs removed) each top-level block was read from.
pub fn markdown_to_blocks_with_lines(text: &str, off: Off) -> (Vec<Block>, Vec<(usize, usize)>) {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = text.trim_end_matches('\n').split('\n').collect();
    let mut spans = vec![];
    let _file = FileRules::set(off.file);
    let blocks = md_blocks(&lines, off, Some(&mut spans));
    (blocks, spans)
}

/// Inline rules only (pasting into a non-empty block): one block per line,
/// except a display equation, which becomes its own block.
pub fn markdown_inline_lines(text: &str) -> Vec<Block> {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = text.trim_end_matches('\n').split('\n').collect();
    let mut out = vec![];
    let mut i = 0;
    while i < lines.len() {
        if let Some((b, n)) = display_math(&lines[i..]) {
            if i == 0 {
                out.push(Block::text(""));
            }
            out.push(b);
            i += n;
        } else {
            out.push(Block::new(BlockKind::Text, md_inline(&tabs(lines[i]))));
            i += 1;
        }
    }
    out
}

pub fn has_math(text: &str) -> bool {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = text.trim_end_matches('\n').split('\n').collect();
    let mut in_fence = None;
    for (i, line) in lines.iter().enumerate() {
        if let Some((open, n, _)) = in_fence {
            if let Some((close, n2, rest)) = fence(line) && close == open && n2 >= n && rest.is_empty() {
                in_fence = None;
            }
            continue;
        }
        if let Some((open, n, _)) = fence(line) {
            in_fence = Some((open, n, ""));
            continue;
        }
        let math = (line.trim_start().starts_with("$$") && display_math(&lines[i..]).is_some())
            || md_inline(&tabs(line)).runs.iter().any(|r| r.marks.inline.is_some());
        if math {
            return true;
        }
    }
    false
}

/// Runs of tabs become one space.
fn tabs(s: &str) -> String {
    if !s.contains('\t') { return s.to_string() }
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if c != '\t' {
            out.push(c);
        } else if !out.ends_with('\t') {
            out.push('\t');
        }
    }
    out.replace('\t', " ")
}

/// Rules switched off by the paste target (a list item doesn't re-detect its
/// own kind, a quote no quotes, a callout no code or dividers).
#[derive(Clone, Copy, Default)]
pub struct Off {
    pub bullet: bool,
    pub ordered: bool,
    pub todo: bool,
    pub quote: bool,
    pub code_divider: bool,
    /// Importing a whole file: blank lines only separate blocks, and a line
    /// holding just `![alt](src)` is an image.
    pub file: bool,
    /// A Markdown file edited as itself: an image keeps its alt text (as its caption).
    pub alt: bool,
    /// Keep an imported image's alt text while still recognising rich blocks.
    pub image_caption: bool,
}

fn indent_of(line: &str) -> usize {
    let mut n = 0;
    for c in line.chars() {
        match c {
            ' ' => n += 1,
            '\t' => n += 4 - n % 4,
            _ => break,
        }
    }
    n
}

/// `line` without its first `n` columns of indentation.
fn dedent(line: &str, n: usize) -> &str {
    let mut col = 0;
    for (i, c) in line.char_indices() {
        if col >= n {
            return &line[i..];
        }
        match c {
            ' ' => col += 1,
            '\t' => col += 4 - col % 4,
            _ => return &line[i..],
        }
    }
    ""
}

enum Marker {
    Bullet,
    Ordered(u32),
}

/// A list item line: (marker, content column, content).
fn list_item(line: &str) -> Option<(Marker, usize, &str)> {
    let ind = indent_of(line);
    let rest = line.trim_start_matches([' ', '\t']);
    let skip = line.len() - rest.len();
    // Full-width as typed with a Chinese input method: `－ ` / `＊ ` bullets, `1．` like `1。`.
    let (marker, mlen, tight) = if let Some(c) = rest.chars().next().filter(|c| matches!(c, '-' | '*' | '+' | '－' | '＊')) {
        (Marker::Bullet, c.len_utf8(), false)
    } else {
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        if digits == 0 || digits > 9 {
            return None;
        }
        let tail = &rest[digits..];
        let d = tail.chars().next().filter(|c| matches!(c, '.' | ')' | '。' | '．'))?;
        // `1。有序` needs no space, but `2024。` or `3．14` starts no list.
        let next = tail[d.len_utf8()..].chars().next();
        let tight = matches!(d, '。' | '．') && digits <= 2 && next.is_some_and(|c| !c.is_whitespace() && !c.is_ascii_digit());
        (Marker::Ordered(rest[..digits].parse().ok()?), digits + d.len_utf8(), tight)
    };
    let after = &rest[mlen..];
    let content = if tight { after } else { after.strip_prefix([' ', '\t'])? };
    // `***` / `- - -` style rules are dividers, not items.
    if divider(rest) {
        return None;
    }
    let _ = skip;
    Some((marker, ind + mlen + usize::from(!tight), content))
}

/// `-`, `*`, `+`, `1.` or `1)` alone on its line: an empty item, as `list_item` gives one.
fn empty_item(line: &str) -> Option<(Marker, usize, &str)> {
    let rest = line.trim_start_matches([' ', '\t']);
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    let marker = match rest.trim_end() {
        "-" | "*" | "+" => Marker::Bullet,
        m if (1..=9).contains(&digits) && matches!(&m[digits..], "." | ")") => Marker::Ordered(m[..digits].parse().ok()?),
        _ => return None,
    };
    Some((marker, indent_of(line) + rest.trim_end().len() + 1, ""))
}

/// `---`, `***` or `___`, or four or five `-`, spaces anywhere. Asked of every line, so it
/// looks without building a string.
fn divider(line: &str) -> bool {
    let mut chars = line.trim().chars().filter(|c| *c != ' ');
    let Some(first) = chars.next() else { return false };
    if !matches!(first, '-' | '*' | '_') { return false }
    let mut n = 1;
    for c in chars {
        if c != first || n == 5 { return false }
        n += 1;
    }
    n == 3 || (first == '-' && n > 3)
}

fn fence(line: &str) -> Option<(char, usize, &str)> {
    let t = line.trim_start();
    let c = t.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let n = t.chars().take_while(|&x| x == c).count();
    // (a backtick fence's info string has none: ``` ``x ``` is inline code, CommonMark)
    (n >= 3 && !(c == '`' && t[n..].contains('`'))).then(|| (c, n, t[n..].trim()))
}

fn display_math(lines: &[&str]) -> Option<(Block, usize)> {
    let first = lines.first()?.trim();
    if !first.starts_with("$$") {
        return None;
    }
    let single = first.len() > 4 && first.ends_with("$$");
    // (`$$y$$ words`, `$$a$$ b $$c$$`: equations in a line of words, no lines of one)
    if first[2..first.len() - if single { 2 } else { 0 }].contains("$$") { return None }
    let (mut src, end) = if single {
        (first[2..first.len() - 2].to_string(), 1)
    } else {
        let first = first[2..].to_string();
        let end = lines.iter().skip(1).position(|l| {
            let l = l.trim();
            l == "$$" || (l.len() > 4 && l.ends_with("$$"))
        })? + 1;
        let mut parts = vec![first];
        parts.extend(lines[1..end].iter().map(|l| tabs(l)));
        let closing = lines[end - 1].trim();
        let last = if closing == "$$" { String::new() } else { closing.strip_suffix("$$").unwrap_or(closing).to_string() };
        *parts.last_mut().unwrap() = last;
        (parts.join("\n"), end + 1)
    };
    src = markdown_equation_source(src.trim());
    if src.is_empty() {
        return None;
    }
    let mut text = RichText::default();
    text.push(crate::editor::core::EQUATION, Marks { inline: Some(crate::docxml::to_inline(InlineKind::Equation(src.to_string()))), ..Marks::default() });
    let mut b = Block::new(BlockKind::Text, text);
    b.align = Align::Center;
    Some((b, end))
}

fn todo_prefix(s: &str) -> Option<(bool, &str)> {
    for (p, done) in [("[ ] ", false), ("[] ", false), ("【】 ", false), ("[x] ", true), ("[X] ", true), ("【x】 ", true)] {
        if let Some(r) = s.strip_prefix(p) {
            return Some((done, r));
        }
    }
    None
}

/// `todo_prefix` of a list item's words, which may also be an empty task (`- [ ]` and its line ends).
fn item_todo(s: &str) -> Option<(bool, &str)> {
    todo_prefix(s).or_else(|| match s.trim_end() { "[ ]" => Some((false, "")), "[x]" | "[X]" => Some((true, "")), _ => None })
}

fn md_blocks(lines: &[&str], off: Off, mut spans: Option<&mut Vec<(usize, usize)>>) -> Vec<Block> {
    let mut out: Vec<Block> = vec![];
    let mut i = 0;
    // Ordered items continue the previous item's numbering.
    let mut last_list = false;
    // Each pass adds at most one block: (blocks, line) when the pass began.
    let mut mark = (0, 0);
    loop {
        if let Some(s) = spans.as_deref_mut() && out.len() > mark.0 { s.push((mark.1, i)); }
        mark = (out.len(), i);
        if i >= lines.len() { break; }
        let line = lines[i];
        // Blank lines are empty paragraphs (none before the first block).
        if line.trim().is_empty() {
            if !out.is_empty() && !off.file {
                out.push(Block::text(""));
            }
            last_list = false;
            i += 1;
            continue;
        }
        let ind = indent_of(line);
        let body = line.trim();
        // An empty paragraph, as Markdown files are written (`markdown::BLANK`).
        if body == crate::markdown::BLANK {
            out.push(Block::text(""));
            last_list = false;
            i += 1;
            continue;
        }
        if let Some((b, n)) = display_math(&lines[i..]) {
            out.push(b);
            i += n;
            last_list = false;
            continue;
        }
        // Fenced code (closed or running to the end).
        if let Some((fc, n, info)) = fence(line).filter(|_| !off.code_divider) {
            let mut code = vec![];
            let mut j = i + 1;
            while j < lines.len() {
                if let Some((c2, n2, rest)) = fence(lines[j])
                    && c2 == fc
                    && n2 >= n
                    && rest.is_empty()
                {
                    break;
                }
                code.push(dedent(lines[j], ind));
                j += 1;
            }
            // A file's fence keeps its label as written when it names no language we know
            // (`dataview`, `query`, a plugin's): guessing one would rewrite it on the next save.
            let word = info.split_whitespace().next().unwrap_or("");
            let lang = if off.file { crate::lang::from_token(word) } else { crate::lang::resolve(word).to_string() };
            out.push(Block::new(BlockKind::Code { lang, caption: None, wrap: false, show_code: false }, RichText::plain(code.join("\n"))));
            i = j + 1;
            last_list = false;
            continue;
        }
        // An item's marker alone is an empty item (where a file ends, nothing follows it), though
        // not right under a paragraph's line, which it can't interrupt (CommonMark).
        // (an item's own lines before it, its children, are no paragraph of this list's)
        let after_block = i == 0 || last_list || lines[i - 1].trim().is_empty() || list_item(lines[i - 1]).is_some() || empty_item(lines[i - 1]).is_some();
        if let Some((marker, col, content)) = list_item(line).or_else(|| empty_item(line).filter(|_| after_block)).filter(|(m, _, c)| {
            let todo = item_todo(c).is_some();
            !(todo && off.todo || !todo && matches!(m, Marker::Bullet) && off.bullet || !todo && matches!(m, Marker::Ordered(_)) && off.ordered)
        }) {
            // The item's own lines: anything indented past its marker.
            let mut j = i + 1;
            let mut sub: Vec<&str> = vec![];
            while j < lines.len() {
                let l = lines[j];
                if l.trim().is_empty() {
                    // Blank lines end the item unless content indented to its words follows them
                    // (a code block in it may hold several in a row; CommonMark).
                    if lines[j..].iter().find(|n| !n.trim().is_empty()).is_some_and(|n| indent_of(n) > ind && indent_of(n) >= col.min(ind + 4)) {
                        sub.push(l);
                        j += 1;
                        continue;
                    }
                    break;
                }
                if indent_of(l) <= ind {
                    break;
                }
                sub.push(l);
                j += 1;
            }
            // Set back by the least indented of them, not the marker's width: a child written four
            // spaces in (as the writer does, and Obsidian under `- `) is not words starting with spaces.
            let base = sub.iter().filter(|l| !l.trim().is_empty()).map(|l| indent_of(l)).min().unwrap_or(col).min(col.max(4));
            let sub: Vec<&str> = sub.into_iter().map(|l| dedent(l, base)).collect();
            let (kind, text) = match item_todo(content) {
                Some((done, rest)) => (BlockKind::Todo { done }, rest),
                None => match marker {
                    Marker::Bullet => (BlockKind::Bullet { dash: line.trim_start().starts_with(['-', '－']) }, content),
                    Marker::Ordered(n) => {
                        let after = matches!(out.last().map(|b| &b.kind), Some(BlockKind::Ordered { .. }));
                        let cont = last_list && after;
                        // A list set apart from the one before it starts again, at 1 too: left
                        // to count on, it would go on from the other (`3.` written back).
                        (BlockKind::Ordered { seq: (!cont && (n != 1 || after)).then_some(n) }, content)
                    }
                },
            };
            out.push(Block::new(kind, md_inline(text.trim())).with_children(md_blocks(&sub, off, None)));
            last_list = true;
            i = j;
            continue;
        }
        last_list = false;
        if let Some((done, rest)) = todo_prefix(body).filter(|_| !off.todo) {
            out.push(Block::new(BlockKind::Todo { done }, md_inline(rest.trim())));
            i += 1;
            continue;
        }
        // `＃` as typed with a Chinese input method counts too.
        let hashes = body.chars().take_while(|&c| c == '#' || c == '＃').count();
        let hlen: usize = body.chars().take(hashes).map(char::len_utf8).sum();
        // A file's headings go to six levels, as anywhere Markdown is read: `####### x` is words there.
        // `###` alone is an empty heading (CommonMark; how an empty one is written).
        let empty = body.len() == hashes && !body.contains('＃');
        if (1..=if off.file { 6 } else { 9 }).contains(&hashes) && (body[hlen..].starts_with([' ', '\t']) || empty) {
            // Its closing `#`s come after a space (CommonMark): `C#`'s and an escaped one are words.
            let t = body[hlen..].trim();
            let words = t.trim_end_matches(['#', '＃']);
            let t = if words.len() < t.len() && (words.is_empty() || words.ends_with([' ', '\t'])) { words.trim_end() } else { t };
            out.push(Block::new(BlockKind::Heading { level: hashes as u8, seq_auto: false }, md_inline(t)));
            i += 1;
            continue;
        }
        if divider(body) && !off.code_divider {
            out.push(Block::new(BlockKind::Divider, RichText::default()));
            i += 1;
            continue;
        }
        if quote_line(body).is_some() && !off.quote {
            let mut sub = vec![];
            while i < lines.len() {
                let Some(r) = quote_line(lines[i].trim()) else {
                    // In a file, a line going on from a quote's words without `>` is still the quote's (CommonMark's lazy line).
                    let l = lines[i];
                    let lazy = off.file && sub.last().is_some_and(|s: &&str| !s.trim().is_empty()) && !l.trim().is_empty() && list_item(l).is_none()
                        && fence(l).is_none() && !divider(l) && !l.trim_start().starts_with(['#', '|']) && indent_of(l) < 4;
                    if !lazy { break }
                    sub.push(l.trim());
                    i += 1;
                    continue;
                };
                sub.push(r);
                i += 1;
            }
            // In a Markdown file edited as itself too: the callout keeps its `[!type]` (`md`) to be written back.
            if let Some(b) = md_callout(&sub, off) { out.push(b); continue; }
            // A file's `> >` is a quote in the quote (a paste's stays words).
            let kids = md_blocks(&sub, Off { quote: !off.file, ..off }, None);
            if !kids.is_empty() {
                out.push(Block::new(BlockKind::Quote, RichText::default()).with_children(kids));
            }
            continue;
        }
        if let Some((t, n)) = pipe_table(&lines[i..], off.file) {
            out.push(t);
            i += n;
            continue;
        }
        if off.file && let Some(b) = standalone_image(body, off.alt || off.image_caption) {
            out.push(b);
            i += 1;
            continue;
        }
        // Leading spaces stay literal; so do a file's tabs (a paste's runs of them are one space).
        let line = line.trim_end();
        out.push(Block::new(BlockKind::Text, md_inline(&if off.file { line.to_string() } else { tabs(line) })));
        i += 1;
    }
    out
}

/// `![alt](src "title")` filling the whole line: its alt and src.
fn image_line(s: &str) -> Option<(&str, &str)> {
    let rest = s.strip_prefix("![")?;
    // (the first `](` not escaped: `\]` is the alt's own bracket, as the writer escapes it)
    let at = rest.match_indices("](").map(|(k, _)| k).find(|&k| !escaped(rest.as_bytes(), k))?;
    let (alt, tail) = (&rest[..at], &rest[at + 2..]);
    let inner = tail.strip_suffix(')')?;
    let src = inner.split_once([' ', '\t']).map_or(inner, |(a, _)| a);
    let src = src.trim_start_matches('<').trim_end_matches('>');
    (!src.is_empty() && !inner.contains(')')).then_some((alt, src))
}

/// Obsidian's `![alt|300](…)` / `![alt|300x200](…)`: the alt without its size, and the width.
pub fn alt_width(alt: &str) -> (&str, Option<f32>) {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let Some((a, size)) = alt.rsplit_once('|') else { return (alt, None) };
    if escaped(alt.as_bytes(), a.len()) { return (alt, None) }
    let (w, h) = size.split_once('x').map_or((size, None), |(w, h)| (w, Some(h)));
    if !digits(w) || h.is_some_and(|h| !digits(h)) { return (alt, None) }
    (a.trim_end(), w.parse::<f32>().ok().filter(|w| *w > 0.))
}

/// `<img src="…" alt="…" width="…">` filling the whole line, as GitHub
/// READMEs and some editors write a picture: its alt, src and width in px
/// (`auto`, percentages and the height are left to the picture itself).
fn html_image_line(s: &str) -> Option<(String, String, Option<f32>)> {
    if !s.get(..4)?.eq_ignore_ascii_case("<img") || !s.ends_with('>') { return None; }
    let dom = html5ever::parse_document(RcDom::default(), Default::default()).from_utf8().read_from(&mut s.as_bytes()).ok()?;
    let body = find(&dom.document, "body")?;
    let kids = body.children.borrow();
    let [img] = &kids[..] else { return None };
    if tag(img).as_deref() != Some("img") { return None; }
    let src = attr(img, "src")?.trim().to_string();
    (!src.is_empty()).then(|| (attr(img, "alt").unwrap_or_default().trim().to_string(), src, width_px(img)))
}

/// A quote that is really a callout: GitHub's / Obsidian's `[!NOTE] Title`
/// first line, or the `💡 text` our own Markdown export writes. Unknown
/// `[!TYPE]`s still become a callout, with 💡. The type as written and its
/// folding sign (`+` / `-`) are kept (`md`), the title is a bold first paragraph.
fn md_callout(lines: &[&str], off: Off) -> Option<Block> {
    let first = lines.first()?.trim_start();
    let (emoji, hue, title, rest, md) = if let Some(r) = first.strip_prefix("[!") {
        let (ty, after) = r.split_once(']')?;
        // Ending in `-` it could not be told from a folding sign when written back.
        if ty.is_empty() || ty.ends_with('-') || !ty.chars().all(|c| c.is_ascii_alphabetic() || c == '-') { return None; }
        let (emoji, hue) = match ty.to_ascii_lowercase().as_str() {
            "note" | "info" | "todo" => ("ℹ️", "blue"),
            "abstract" | "summary" | "tldr" | "example" => ("📝", "purple"),
            "tip" | "hint" => ("💡", "green"),
            "success" | "check" | "done" => ("✅", "green"),
            "important" => ("❗", "purple"),
            "question" | "help" | "faq" => ("❓", "yellow"),
            "warning" | "attention" => ("⚠️", "yellow"),
            "caution" | "danger" | "error" | "failure" | "fail" | "missing" | "bug" => ("🚫", "red"),
            "quote" | "cite" => ("💬", "gray"),
            _ => ("💡", "orange"),
        };
        let fold = after.chars().next().filter(|c| matches!(c, '+' | '-'));
        let title = after[fold.map_or(0, char::len_utf8)..].trim();
        (emoji.to_string(), hue, (!title.is_empty()).then(|| title.to_string()), lines[1..].to_vec(), Some(format!("{ty}{}", fold.map(String::from).unwrap_or_default())))
    } else {
        // Our export: `> 💡 body`, first line only. Colours aren't exported: a new callout's.
        let (e, body) = first.split_once(' ')?;
        if !crate::emoji::is_emoji(e) { return None; }
        let mut rest = lines.to_vec();
        rest[0] = body;
        (e.to_string(), "orange", None, rest, None)
    };
    let mut kids = md_blocks(&rest, Off { quote: !off.file, ..off }, None);
    if let Some(t) = title {
        let mut t = md_inline(&t);
        let n = t.len();
        t.update_marks(0..n, |m| m.bold = true);
        kids.insert(0, Block::new(BlockKind::Text, t));
    }
    if kids.is_empty() { kids.push(Block::text("")); }
    let kind = BlockKind::Callout { emoji, bg: Some(ColorName(format!("light-{hue}"))), border: Some(ColorName(hue.into())), text_color: None, md };
    Some(Block::new(kind, RichText::default()).with_children(kids))
}

fn quote_line(s: &str) -> Option<&str> {
    if s == ">" {
        return Some("");
    }
    if let Some(r) = s.strip_prefix(['>', '\u{ff1e}']) {
        return Some(r.strip_prefix(' ').unwrap_or(r));
    }
    s.strip_prefix("》 ")
}

fn table_cells(line: &str) -> Vec<String> {
    let t = line.trim();
    let t = t.strip_prefix(['|', '\u{ff5c}']).unwrap_or(t);
    let t = t.strip_suffix(['|', '\u{ff5c}']).filter(|x| !x.ends_with('\\')).unwrap_or(t);
    let mut cells = vec![];
    let mut cur = String::new();
    let mut chars = t.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek() == Some(&'|') || chars.peek() == Some(&'\u{ff5c}') => {
                cur.push('|');
                chars.next();
            }
            '|' | '\u{ff5c}' => cells.push(std::mem::take(&mut cur).trim().to_string()),
            _ => cur.push(c),
        }
    }
    cells.push(cur.trim().to_string());
    cells
}

/// GFM pipe table at the start of `lines`: (table, lines used).
fn standalone_image(body: &str, caption_alt: bool) -> Option<Block> {
    let (alt, src, width) = image_line(body).map(|(a, s)| {
        let (a, w) = alt_width(a);
        (md_inline(a).text, s.to_string(), w)
    }).or_else(|| html_image_line(body))?;
    let caption = (caption_alt && !alt.is_empty()).then_some(alt);
    let mut b = Block::new(BlockKind::Image { src_kind: "src".into(), src, width, height: None, caption, crop: None }, RichText::default());
    b.align = Align::Center;
    Some(b)
}

// Only split a cell into blocks for standalone images. Escaped breaks and code are literal.
fn cell_blocks(raw: &str) -> Vec<Block> {
    // Its lines: split at the `<br>`s md_inline reads as line breaks (not escaped, not in code).
    let mut lines = vec![];
    let (mut start, mut i) = (0, 0);
    while let Some(c) = raw[i..].chars().next() {
        let rest = &raw[i..];
        if c == '\\' && rest[1..].chars().next().is_some_and(|n| n.is_ascii_punctuation()) { i += 2; continue; }
        if c == '`' {
            let n = rest.bytes().take_while(|&b| b == b'`').count();
            i += find_run(&rest[n..], &rest[..n], b'`').map_or(n, |end| 2 * n + end);
            continue;
        }
        if let Some(t) = ["<br>", "<br/>", "<br />"].into_iter().find(|t| rest.get(..t.len()).is_some_and(|r| r.eq_ignore_ascii_case(t))) {
            lines.push(&raw[start..i]);
            i += t.len();
            start = i;
            continue;
        }
        i += c.len_utf8();
    }
    lines.push(&raw[start..]);
    if !lines.iter().any(|line| standalone_image(line, true).is_some()) {
        return vec![Block::new(BlockKind::Text, md_inline(raw))];
    }
    lines.into_iter().map(|line| standalone_image(line, true)
        .unwrap_or_else(|| Block::new(BlockKind::Text, md_inline(line)))).collect()
}

fn pipe_table(lines: &[&str], file: bool) -> Option<(Block, usize)> {
    let head = lines.first()?;
    let sep = lines.get(1)?;
    if !head.contains(['|', '\u{ff5c}']) {
        return None;
    }
    let seps = table_cells(sep);
    let ok = |c: &String| {
        let c = c.trim_matches([':', '\u{ff1a}']);
        !c.is_empty() && c.chars().all(|x| x == '-' || x == '\u{ff0d}')
    };
    if !seps.iter().all(ok) || !sep.contains(['-', '\u{ff0d}']) {
        return None;
    }
    let header = table_cells(head);
    let ncols = header.len();
    if ncols != seps.len() {
        return None;
    }
    let aligns: Vec<Align> = seps
        .iter()
        .map(|c| match (c.starts_with([':', '\u{ff1a}']), c.ends_with([':', '\u{ff1a}'])) {
            (true, true) => Align::Center,
            (false, true) => Align::Right,
            _ => Align::Left,
        })
        .collect();
    let mut n = 2;
    let mut rows = vec![header];
    while let Some(l) = lines.get(n) {
        if l.trim().is_empty() || !l.contains(['|', '\u{ff5c}']) {
            break;
        }
        rows.push(table_cells(l));
        n += 1;
    }
    let rows: Vec<Vec<TableCell>> = rows
        .into_iter()
        .map(|r| {
            (0..ncols)
                .map(|c| {
                    let raw = r.get(c).map_or("", String::as_str);
                    // Only file imports resolve attachment sources. Plain clipboard
                    // Markdown must not start loading an image from a pasted path.
                    let mut blocks = if file { cell_blocks(raw) } else { vec![Block::new(BlockKind::Text, md_inline(raw))] };
                    for b in &mut blocks {
                        if !matches!(b.kind, BlockKind::Image { .. }) { b.align = aligns[c]; }
                    }
                    TableCell { blocks, ..TableCell::empty() }
                })
                .collect()
        })
        .collect();
    let col_widths = pipe_table_widths(&rows, ncols);
    let mut t = Table { col_widths, header_rows: 1, rows, ..Default::default() };
    t.repair();
    Some((Block::new(BlockKind::Table(t), RichText::default()), n))
}

/// Initial widths for pipe tables and importers without explicit widths.
pub(crate) fn pipe_table_widths(rows: &[Vec<TableCell>], ncols: usize) -> Vec<f32> {
    content_table_widths(rows, &vec![None; ncols])
}

fn cell_width(blocks: &[Block]) -> f32 {
    use unicode_width::UnicodeWidthStr;
    blocks.iter().map(|b| {
        let text = b.text.plain_text();
        let units = text.lines().map(UnicodeWidthStr::width).max().unwrap_or(0);
        let text_width = (units as f32 * 8. + 24.).min(480.);
        let image_width = match b.kind {
            BlockKind::Image { width: Some(width), .. } => (width + 24.).min(720.),
            _ => 0.,
        };
        text_width.max(image_width).max(cell_width(&b.children))
    }).fold(Table::MIN_WIDTH, f32::max)
}

/// HTML and Markdown fit unsized columns to editable cell contents. A merged
/// title or image contributes to the combined width rather than one column.
fn content_table_widths(rows: &[Vec<TableCell>], explicit: &[Option<f32>]) -> Vec<f32> {
    const MAX_COLUMN: f32 = 480.;
    let mut widths: Vec<_> = explicit.iter().map(|w| w.map_or(Table::MIN_WIDTH, |w| w.round().max(Table::MIN_WIDTH))).collect();
    for row in rows {
        for (c, cell) in row.iter().enumerate().take(widths.len()) {
            if cell.colspan == 1 && explicit[c].is_none() {
                widths[c] = widths[c].max(cell_width(&cell.blocks).min(MAX_COLUMN));
            }
        }
    }
    for row in rows {
        for (c, cell) in row.iter().enumerate().take(widths.len()).filter(|(_, cell)| cell.colspan > 1) {
            let end = (c + cell.colspan as usize).min(widths.len());
            let current: f32 = widths[c..end].iter().sum();
            let room = cell_width(&cell.blocks) - current;
            if room <= 0. { continue; }
            let count = (c..end).filter(|i| explicit[*i].is_none() && widths[*i] < MAX_COLUMN).count();
            if count == 0 { continue; }
            for i in (c..end).filter(|i| explicit[*i].is_none()) {
                widths[i] = (widths[i] + (room / count as f32).ceil()).min(MAX_COLUMN);
            }
        }
    }
    // Reserve the explicit widths and a minimum for the other columns. Only
    // inferred widths shrink to fit the ordinary document column budget.
    let base: f32 = widths.iter().zip(explicit).map(|(w, e)| if e.is_some() { *w } else { Table::MIN_WIDTH }).sum();
    let extra: f32 = widths.iter().zip(explicit).filter(|(_, e)| e.is_none()).map(|(w, _)| *w - Table::MIN_WIDTH).sum();
    let budget = 720f32.max(widths.len() as f32 * Table::DEFAULT_WIDTH);
    let available = (budget - base).max(0.);
    if extra > available {
        let scale = available / extra;
        for (w, e) in widths.iter_mut().zip(explicit) {
            if e.is_none() { *w = (Table::MIN_WIDTH + (*w - Table::MIN_WIDTH) * scale).floor(); }
        }
    }
    widths
}

fn is_boundary(c: Option<char>) -> bool {
    c.is_none_or(|c| c.is_whitespace() || "，。；：！？、）】》”’".contains(c))
}

/// The equation `rest` starts with (after `prev`), read as one in a line's words: its delimiter's
/// length and its source's.
pub(crate) fn math_at(prev: Option<char>, rest: &str) -> Option<(usize, usize)> {
    if !math_boundary(prev) { return None }
    for delim in ["$$", "$"] {
        if !rest.starts_with(delim) || rest[delim.len()..].starts_with('$') {
            continue;
        }
        let body = &rest[delim.len()..];
        // (an escaped `$` is none)
        let Some(end) = body.match_indices(delim).map(|(k, _)| k).find(|&k| !escaped(body.as_bytes(), k)) else { continue };
        let inner = &body[..end];
        let after = body[end + delim.len()..].chars().next();
        // A number after `$` is money only when the words run on to a later `$` (`$5 and $10`,
        // the second one after a space, as Pandoc reads it); `$2$` and `$0 < p < 2$` are math.
        let digit = delim == "$" && is_money(inner);
        if digit || inner.trim().is_empty() || inner.starts_with(' ') || !math_boundary(after) || after == Some('$') {
            continue;
        }
        return Some((delim.len(), end));
    }
    None
}

pub(crate) fn math_boundary(c: Option<char>) -> bool {
    c.is_none_or(|c| c.is_whitespace() || c.is_ascii_punctuation() || "，。；：！？、（）【】《》“”‘’".contains(c))
}

pub fn markdown_equation_source(src: &str) -> String {
    let bytes = src.as_bytes();
    let mut out = String::with_capacity(src.len());
    let mut i = 0;
    while i < src.len() {
        if bytes[i] == b'\\' && bytes.get(i + 1) == Some(&b'\\') && bytes.get(i + 2).is_some_and(u8::is_ascii_alphabetic) {
            out.push('\\');
            i += 2;
        } else {
            let c = src[i..].chars().next().unwrap();
            out.push(c);
            i += c.len_utf8();
        }
    }
    out
}

/// `$`…`$` around `inner` reads as two amounts, not an equation: a number after the first `$`,
/// no operator, and a space before the second (`$5 and $10`).
pub fn is_money(inner: &str) -> bool {
    inner.starts_with(|c: char| c.is_ascii_digit()) && !is_numeric_math(inner) && inner.ends_with(char::is_whitespace)
}

pub fn is_numeric_math(src: &str) -> bool {
    src.contains('\\') || src.contains('=') || src.contains('+') || src.contains('/') || src.contains("×") || src.contains("÷")
}

/// Inline Markdown: code spans, equations, links, bare URLs and the emphasis
/// rules of the live shortcuts (`~x~` is underline), and paired `<u>…</u>`
/// (how Markdown export writes underline; no other HTML). Paste turns escapes,
/// images and `<…>` autolinks off.
/// A numeric character reference at the start of `s` (`&#32;`, `&#xA0;`):
/// the character and the reference's length.
pub(crate) fn char_ref(s: &str) -> Option<(char, usize)> {
    let body = s.strip_prefix("&#")?;
    let (hex, digits) = match body.strip_prefix(['x', 'X']) { Some(h) => (true, h), None => (false, body) };
    let n = digits.bytes().take_while(|b| if hex { b.is_ascii_hexdigit() } else { b.is_ascii_digit() }).count();
    if n == 0 || n > if hex { 6 } else { 7 } || digits.as_bytes().get(n) != Some(&b';') { return None; }
    let ch = char::from_u32(u32::from_str_radix(&digits[..n], if hex { 16 } else { 10 }).ok()?).filter(|&c| c != '\0')?;
    Some((ch, s.len() - digits.len() + n + 1))
}

pub fn md_inline(s: &str) -> RichText {
    let mut out = RichText::default();
    let mut plain = String::new();
    let flush = |plain: &mut String, out: &mut RichText| {
        if !plain.is_empty() {
            out.push(plain, Marks::default());
            plain.clear();
        }
    };
    let mut i = 0;
    while i < s.len() {
        let rest = &s[i..];
        let c = rest.chars().next().unwrap();
        let prev = s[..i].chars().next_back();
        // `\*`, `\_`, `\<` …: the character itself (CommonMark), which is how
        // Markdown export writes them.
        if c == '\\' && let Some(next) = rest[1..].chars().next().filter(char::is_ascii_punctuation) {
            plain.push(next);
            i += 1 + next.len_utf8();
            continue;
        }
        // `<br>`, a line break inside the block, and `&#32;`, a character
        // (a space a line would lose), as Markdown files are written.
        if c == '<' && let Some(t) = ["<br>", "<br/>", "<br />"].into_iter().find(|t| rest.get(..t.len()).is_some_and(|r| r.eq_ignore_ascii_case(t))) {
            plain.push('\n');
            i += t.len();
            continue;
        }
        if c == '&' && let Some((ch, n)) = char_ref(rest) {
            plain.push(ch);
            i += n;
            continue;
        }
        // Code span.
        if c == '`' {
            let n = rest.bytes().take_while(|&b| b == b'`').count();
            let delim = &rest[..n];
            if let Some(end) = find_run(&rest[n..], delim, b'`') {
                let inner = &rest[n..n + end];
                let inner = if inner.len() > 2 && inner.starts_with(' ') && inner.ends_with(' ') { &inner[1..inner.len() - 1] } else { inner };
                if !inner.is_empty() {
                    flush(&mut plain, &mut out);
                    out.push(inner, Marks { code: true, ..Marks::default() });
                    i += n + end + n;
                    continue;
                }
            }
            plain.push_str(delim);
            i += n;
            continue;
        }
        // Equations: `$$x$$` and `$x$` with whitespace/line boundaries.
        if c == '$' && let Some((n, end)) = math_at(prev, rest) {
            flush(&mut plain, &mut out);
            out.push(crate::editor::core::EQUATION, Marks { inline: Some(crate::docxml::to_inline(InlineKind::Equation(markdown_equation_source(&rest[n..n + end])))), ..Marks::default() });
            i += n * 2 + end;
            continue;
        }
        if let Some(body) = rest.strip_prefix("![[") && let Some((inner, _)) = body.split_once("]]")
            && !inner.contains(['[', ']', '\n']) {
            let end = inner.len() + 5;
            plain.push_str(&rest[..end]);
            i += end;
            continue;
        }
        // `[^id]`: a footnote reference; `[^id]:` opening the block is its definition, text.
        if c == '[' && prev != Some('!') && let Some((id, n)) = footnote_ref(rest) && !(i == 0 && rest[n..].starts_with(':')) && !rest[n..].starts_with('(') {
            flush(&mut plain, &mut out);
            out.push(crate::editor::core::EQUATION, Marks { inline: Some(crate::docxml::to_inline(InlineKind::Footnote(id.to_string()))), ..Marks::default() });
            i += n;
            continue;
        }
        if c == '[' && prev != Some('!') && let Some((inside, _)) = rest.strip_prefix("[[").and_then(|s| s.split_once("]]"))
            && !inside.contains(['[', ']', '\n']) {
            let (target, label) = inside.split_once('|').unwrap_or((inside, inside));
            if !target.trim().is_empty() && !label.is_empty() {
                flush(&mut plain, &mut out);
                out.push(label, Marks { link: Some(format!("quiet-wiki:{inside}")), ..Default::default() });
                i += inside.len() + 4;
                continue;
            }
        }
        // Links `[text](url)`.
        if c == '!' && rest.starts_with("![") && let Some((_, _, used)) = link_at(&rest[1..]) {
            plain.push_str(&rest[..used + 1]);
            i += used + 1;
            continue;
        }
        if c == '[' {
            let open = 0;
            if let Some((label, url, used)) = link_at(&rest[open..]) {
                flush(&mut plain, &mut out);
                let mut t = md_inline(label);
                if t.is_empty() {
                    t = RichText::plain(url);
                }
                let len = t.len();
                t.update_marks(0..len, |m| m.link = Some(url.to_string()));
                out.append(&t);
                i += open + used;
                continue;
            }
        }
        if c == '\u{3010}' && let Some((label, url, used)) = cjk_link_at(rest) {
            flush(&mut plain, &mut out);
            let mut t = md_inline(label);
            if t.is_empty() {
                t = RichText::plain(url);
            }
            let len = t.len();
            t.update_marks(0..len, |m| m.link = Some(url.to_string()));
            out.append(&t);
            i += used;
            continue;
        }
        // Bare URLs (they get links when drawn).
        if (c == 'h' || c == 'w') && !prev.is_some_and(|p| p.is_alphanumeric())
            && let Some(n) = bare_url(rest) {
            let url = &rest[..n];
            flush(&mut plain, &mut out);
            let href = if url.starts_with("www.") { format!("https://{url}") } else { url.to_string() };
            out.push(url, Marks { link: Some(href), ..Marks::default() });
            i += n;
            continue;
        }
        if let Some(body) = rest.strip_prefix("<u>") && let Some(end) = find_u_close(body).filter(|&e| e > 0) {
            flush(&mut plain, &mut out);
            let mut t = md_inline(&body[..end]);
            let len = t.len();
            t.update_marks(0..len, |m| m.underline = true);
            out.append(&t);
            i += 3 + end + 4;
            continue;
        }
        // `＊强调＊` / `＊＊加粗＊＊`: only a closed pair is emphasis; a lone `＊` stays itself.
        if c == '＊' {
            let n = rest.chars().take_while(|&x| x == '＊').count();
            let run = &rest[..n * 3];
            if n <= 3 && let Some(end) = find_wide_run(&rest[run.len()..], run) {
                let inner = &rest[run.len()..run.len() + end];
                if !inner.starts_with(char::is_whitespace) && !inner.ends_with(char::is_whitespace) {
                    flush(&mut plain, &mut out);
                    let mut t = md_inline(inner);
                    let len = t.len();
                    t.update_marks(0..len, |m| { m.bold |= n != 1; m.italic |= n != 2; });
                    out.append(&t);
                    i += run.len() * 2 + end;
                    continue;
                }
            }
            plain.push_str(run);
            i += run.len();
            continue;
        }
        // Emphasis.
        if matches!(c, '*' | '_' | '~') {
            let n = rest.bytes().take_while(|&b| b == c as u8).count();
            let run = &rest[..n];
            let rule: Option<fn(&mut Marks)> = match (c, n) {
                ('*' | '_', 3) => Some(|m| {
                    m.bold = true;
                    m.italic = true
                }),
                ('*' | '_', 2) => Some(|m| m.bold = true),
                ('*' | '_', 1) => Some(|m| m.italic = true),
                ('~', 2) => Some(|m| m.strike = true),
                ('~', 1) if !FILE.with(|f| f.get()) => Some(|m| m.underline = true),
                _ => None,
            };
            let bounded = c == '_' || (c == '~' && n == 1);
            if let Some(set) = rule
                && (!bounded || is_boundary(prev))
                && let Some(end) = if bounded { find_run(&rest[n..], run, c as u8) } else { find_closer(&rest[n..], run, c as u8) }
            {
                let inner = &rest[n..n + end];
                let after = rest[n + end + n..].chars().next();
                if !inner.starts_with(char::is_whitespace) && !inner.ends_with(char::is_whitespace) && (!bounded || is_boundary(after)) {
                    flush(&mut plain, &mut out);
                    let mut t = md_inline(inner);
                    let len = t.len();
                    t.update_marks(0..len, set);
                    out.append(&t);
                    i += n + end + n;
                    continue;
                }
            }
            plain.push_str(run);
            i += n;
            continue;
        }
        plain.push(c);
        i += c.len_utf8();
    }
    flush(&mut plain, &mut out);
    out
}

/// `[^id]` at the start of `s`: the id and the bytes used. An id is what
/// Obsidian and GFM take: no spaces or brackets.
pub fn footnote_ref(s: &str) -> Option<(&str, usize)> {
    let body = s.strip_prefix("[^")?;
    let end = body.find(']')?;
    let id = &body[..end];
    (!id.is_empty() && !id.contains(|c: char| c.is_whitespace() || matches!(c, '[' | '^' | '\\'))).then_some((id, end + 3))
}

/// A footnote's definition line `[^id]: text`: its id.
pub fn footnote_def(s: &str) -> Option<&str> {
    footnote_ref(s).filter(|(_, n)| s[*n..].starts_with(':')).map(|(id, _)| id)
}

/// Offset of the `</u>` closing an opened `<u>`: nested pairs count, escapes
/// and code spans are skipped (a tag inside code is text).
fn find_u_close(s: &str) -> Option<usize> {
    let mut depth = 0;
    let mut i = 0;
    while i < s.len() {
        let rest = &s[i..];
        if rest.starts_with('\\') && rest[1..].starts_with(|c: char| c.is_ascii_punctuation()) { i += 2; continue; }
        if rest.starts_with('`') {
            let n = rest.bytes().take_while(|&b| b == b'`').count();
            i += find_run(&rest[n..], &rest[..n], b'`').map_or(n, |end| n + end + n);
            continue;
        }
        if rest.starts_with("<u>") { depth += 1; i += 3; continue; }
        if rest.starts_with("</u>") {
            if depth == 0 { return Some(i); }
            depth -= 1;
            i += 4;
            continue;
        }
        i += rest.chars().next().unwrap().len_utf8();
    }
    None
}

/// `find_run` for a run of `＊` (not part of a longer one), non-empty match only.
fn find_wide_run(s: &str, delim: &str) -> Option<usize> {
    let mut from = 0;
    while let Some(k) = s[from..].find(delim) {
        let at = from + k;
        if at > 0 && !s[..at].ends_with('＊') && !s[at + delim.len()..].starts_with('＊') { return Some(at); }
        from = at + delim.len();
    }
    None
}

/// Offset in `s` of a delimiter run exactly equal to `delim` (not part of a
/// longer run of `ch`), skipping a non-empty match only.
fn find_run(s: &str, delim: &str, ch: u8) -> Option<usize> {
    let b = s.as_bytes();
    let mut from = 0;
    while let Some(at) = next_delim(s, from, delim) {
        // (`\_` is the character, not a delimiter; in code a backslash is itself)
        let literal = |i: usize| ch != b'`' && escaped(b, i);
        if literal(at) { from = at + 1; continue }
        let before_ok = at == 0 || b[at - 1] != ch || literal(at - 1);
        let after_ok = b.get(at + delim.len()) != Some(&ch);
        if at > 0 && before_ok && after_ok {
            return Some(at);
        }
        from = at + delim.len().max(1);
        // Skip the rest of a longer run.
        while b.get(from) == Some(&ch) {
            from += 1;
        }
    }
    None
}

/// Where `delim` next is in `s` from `from`, past code spans (a code span's characters are its
/// words, CommonMark) unless it is a code span's.
fn next_delim(s: &str, mut from: usize, delim: &str) -> Option<usize> {
    let b = s.as_bytes();
    loop {
        let at = from + s.get(from..)?.find(delim)?;
        let tick = if delim.starts_with('`') { None } else { s[from..at].match_indices('`').map(|(k, _)| from + k).find(|&k| !escaped(b, k)) };
        let Some(k) = tick else { return Some(at) };
        from = code_span_end(b, k);
    }
}

/// The end of the code span whose backticks start at `at` (just past them where none close it).
fn code_span_end(b: &[u8], at: usize) -> usize {
    let run = |at: usize| b[at..].iter().take_while(|&&x| x == b'`').count();
    let n = run(at);
    let mut j = at + n;
    while j < b.len() {
        if b[j] != b'`' { j += 1; continue }
        let m = run(j);
        if m == n { return j + m }
        j += m;
    }
    at + n
}

/// Whether the byte at `at` follows an odd number of backslashes.
pub(crate) fn escaped(b: &[u8], at: usize) -> bool {
    b[..at].iter().rev().take_while(|&&c| c == b'\\').count() % 2 == 1
}

/// `find_run` for `*` and `~`: the first run that closes `delim`, which may also be a longer
/// run starting with it whose rest opens what follows (`**a***b*`, bold then italic, as
/// CommonMark reads it); CommonMark's rule of 3 keeps `*a**b**c*` an italic around a bold.
fn find_closer(s: &str, delim: &str, ch: u8) -> Option<usize> {
    let b = s.as_bytes();
    let n = delim.len();
    let mut from = 0;
    while let Some(at) = next_delim(s, from, delim) {
        if escaped(b, at) { from = at + 1; continue }
        let len = b[at..].iter().take_while(|&&x| x == ch).count();
        if at > 0 && (b[at - 1] != ch || escaped(b, at - 1)) {
            if len == n { return Some(at); }
            let opens = s[at + len..].chars().next().is_some_and(|c| !c.is_whitespace());
            if (1..=3).contains(&(len - n)) && opens && (!(n + len).is_multiple_of(3) || n.is_multiple_of(3) && len.is_multiple_of(3)) { return Some(at); }
        }
        from = at + len.max(1);
    }
    None
}

/// `[label](url "title")` at the start of `s`: (label, url, bytes used).
fn link_at(s: &str) -> Option<(&str, &str, usize)> {
    let b = s.as_bytes();
    if b.first() != Some(&b'[') {
        return None;
    }
    let mut depth = 0;
    let mut close = None;
    let mut k = 0;
    while k < b.len() {
        let c = b[k];
        k += 1;
        match c {
            // (`\[`, `\]` are the brackets themselves, as the writer escapes them)
            b'[' | b']' if escaped(b, k - 1) => {}
            // A code span's brackets are its words (CommonMark): past it.
            b'`' if !escaped(b, k - 1) => k = code_span_end(b, k - 1),
            b'[' => depth += 1,
            b']' => {
                depth -= 1;
                if depth == 0 {
                    close = Some(k - 1);
                    break;
                }
            }
            _ => {}
        }
    }
    let close = close?;
    let rest = &s[close + 1..];
    let inner = rest.strip_prefix('(')?;
    let end = inner.find(')')?;
    let target = inner[..end].trim();
    let url = if let Some(inner) = target.strip_prefix('<').and_then(|s| s.split_once('>')) { inner.0 } else { target.split_whitespace().next().unwrap_or("").trim_matches(['<', '>']) };
    if url.is_empty() || !(link_ok(url) || relative_link(url) || url.starts_with("www.")) {
        return None;
    }
    Some((&s[1..close], url, close + 1 + 1 + end + 1))
}

/// The length of the bare address `s` starts with, as read in a line's words (`https://…`, `www.…`).
pub(crate) fn bare_url(s: &str) -> Option<usize> {
    let l = s.get(..8).unwrap_or(s).to_ascii_lowercase();
    if !(l.starts_with("https://") || l.starts_with("http://") || l.starts_with("www.")) { return None }
    // (an escape ends it: `\~` after an address is the text's `~`, as the writer escapes it)
    let escape = |k: usize| s[k..].starts_with('\\') && s[k + 1..].starts_with(|c: char| c.is_ascii_punctuation());
    let end = s.char_indices().find(|&(k, c)| c.is_whitespace() || "<>\"'`".contains(c) || !c.is_ascii() || escape(k)).map_or(s.len(), |(k, _)| k);
    let url = s[..end].trim_end_matches(|c: char| ".,;:!?)]}*_~".contains(c));
    let host = url.splitn(2, "://").last().unwrap_or("");
    (host.len() > 3 && host.contains('.')).then_some(url.len())
}

/// `【label】(url)` or `【label】（url）` at the start of `s`.
fn cjk_link_at(s: &str) -> Option<(&str, &str, usize)> {
    let (label, tail) = s.strip_prefix('\u{3010}')?.split_once('\u{3011}')?;
    let (inner, close_ch) = tail
        .strip_prefix('(')
        .map(|inner| (inner, ')'))
        .or_else(|| tail.strip_prefix('\u{ff08}').map(|inner| (inner, '\u{ff09}')))?;
    let end = inner.find(close_ch)?;
    let url = inner[..end].trim();
    let used = s.len() - inner.len() + end + close_ch.len_utf8();
    (!url.is_empty() && (link_ok(url) || url.starts_with("www."))).then_some((label, url, used))
}

#[cfg(test)]
mod tests {
    use super::html_to_blocks;

    #[test]
    fn divider_as_before() {
        // The rule `divider` had when it built a string per line.
        let old = |line: &str| {
            let t: String = line.trim().chars().filter(|c| *c != ' ').collect();
            matches!(t.as_str(), "---" | "***" | "___") || (t.len() > 3 && t.len() < 6 && t.chars().all(|c| c == '-'))
        };
        for line in ["---", "***", "___", "----", "-----", "------", "- - -", " * * * ", "__", "--", "-", "", "  ", "****", "____",
                     "-*-", "--- x", "—", "-\t--", "\t---\t", "- -- --", "──", "***_", "_ _ _ _"] {
            assert_eq!(super::divider(line), old(line), "{line:?}");
        }
        assert!(crate::emoji::is_emoji("💡") && !crate::emoji::is_emoji("x") && !crate::emoji::is_emoji(""));
    }
    use crate::docxml;
    use crate::model::{BlockKind, Document, RichText};

    #[test]
    fn divider_and_callout_optimization_preserves_parsing() {
        for line in ["---", "***", "___", "----", "-----", " - - - ", " * * * "] {
            assert!(super::divider(line), "{line:?}");
        }
        for line in ["", "------", "-*-", "****", "—", "--- x", "-\t--", "__"] {
            assert!(!super::divider(line), "{line:?}");
        }
        assert!(crate::emoji::is_emoji("💡"));
        assert!(!crate::emoji::is_emoji("x"));
    }

    #[test]
    fn round_lark_lists() {
        use super::BlockKind::*;
        let input = r#"<div class="lark-doc"><ol><li><p style="font-size:24px">正文</p></li><li><h3>标题</h3></li><li data-list="todo">任务</li></ol></div>"#;
        let blocks = html_to_blocks(input);
        assert_eq!(blocks.len(), 3);
        assert!(matches!(blocks[0].kind, Ordered { .. }) && blocks[0].text.text == "正文");
        assert!(matches!(blocks[1].kind, Heading { level: 3, seq_auto: true }) && blocks[1].text.text == "标题");
        assert!(matches!(blocks[2].kind, Todo { .. }));
        let other = html_to_blocks("<p style='font-size:24px'>title</p>");
        assert!(matches!(other[0].kind, Heading { .. }));
    }

    #[test]
    fn round_prose_is_not_terminal_code() {
        for s in ["trying something\nreturning home.", "if you like\nfor this example\nuse our app."] {
            let blocks = html_to_blocks(&format!("<p>{s}</p>"));
            assert!(blocks.iter().all(|b| matches!(b.kind, super::BlockKind::Text)));
        }
    }

    #[test]
    fn round_answer_blocks() {
        let raw = r#"<div data-message-author-role="assistant"><p>正文</p><p><br></p><span class="katex"><math><annotation encoding="application/x-tex">x+1</annotation></math><span>duplicate</span></span><pre><code class="language-rust">let x = 2;</code></pre></div>"#;
        let blocks = html_to_blocks(raw);
        assert_eq!(blocks.len(), 3);
        assert_eq!(blocks[1].text.text, crate::editor::core::EQUATION.to_string());
        assert!(matches!(blocks[2].kind, super::BlockKind::Code { .. }));
        assert!(!xml(raw).contains("duplicate"));
        assert!(xml(&raw.replace("assistant", "user")).contains("duplicate"));
    }

    fn xml(html: &str) -> String {
        docxml::serialize(&Document { blocks: html_to_blocks(html), ..Default::default() })
    }

    #[test]
    fn blocks_and_marks() {
        let x = xml(
            "<meta charset='utf-8'><h2>Title</h2><p>a <b>bold</b> and <a href=\"https://x.y/\">link</a></p>\
             <ul><li>one<ul><li>sub</li></ul></li><li><input type=checkbox checked> done</li></ul>\
             <ol start=3><li>three</li></ol><blockquote><p>q</p></blockquote><hr><pre><code class=\"language-rust\">fn x() {}\n</code></pre>",
        );
        assert!(x.contains("<h2>Title</h2>"), "{x}");
        assert!(x.contains("<p>a <b>bold</b> and <a href=\"https://x.y/\">link</a></p>"), "{x}");
        assert!(x.contains("<li>one"), "{x}");
        assert!(x.contains("sub"), "{x}");
        assert!(x.contains("<checkbox done=\"true\">done</checkbox>"), "{x}");
        assert!(x.contains("<li seq=\"3\">three</li>"), "{x}");
        assert!(x.contains("<blockquote>"), "{x}");
        assert!(x.contains("<hr/>"), "{x}");
        assert!(x.contains("lang=\"rust\""), "{x}");
        assert!(x.contains("<code>fn x() {}</code></pre>"), "{x}");
    }

    #[test]
    fn feishu_todo_and_callout() {
        let x = xml("<ul class=\"list-done1\"><li data-list=\"done\"><div>t</div></li></ul>\
             <div class=\"zoneType-calloutBlock\"><div class=\"callout-container\" data-emoji-id=\"chestnut\">\
             <div class=\"callout-block\" style=\"background-color:rgb(255,245,235);border-color:rgb(254,212,164);\"><div>c</div></div></div></div>");
        assert!(x.contains("<checkbox done=\"true\">t</checkbox>"), "{x}");
        assert!(x.contains("<callout emoji=\"🌰\" background-color=\"light-orange\" border-color=\"orange\">"), "{x}");
    }

    #[test]
    fn google_docs_wrapper_is_not_bold() {
        let x = xml("<b style=\"font-weight:normal;\" id=\"docs-internal-guid-1\"><p dir=\"ltr\"><span style=\"font-weight:700\">B</span><span> plain</span></p></b>");
        assert!(x.contains("<p><b>B</b> plain</p>"), "{x}");
    }

    #[test]
    fn whitespace_and_breaks() {
        let x = xml("<div>\n  line one <br>\n  line   two\n</div><p></p><div>x</div>");
        assert!(x.contains("<p>line one<br/>line two</p>\n<p></p>\n<p>x</p>"), "{x}");
    }

    #[test]
    fn native_export_styles_and_custom_colours_survive_import() {
        let x = xml(r##"<html><head><style>p.p1 { font: 13px Helvetica; color: #000000; } span.s1 { font: bold italic 13px Helvetica; text-decoration: underline line-through; color: #cb0424; background-color: #f6dcfb; }</style></head><body data-fei-rich-text="rtf"><p class="p1">Plain <span class="s1">Styled 中文</span><br>Next</p></body></html>"##);
        assert!(x.contains("<p>Plain "), "{x}");
        assert!(!x.contains("#000000"), "{x}");
        for token in ["<b>", "<em>", "<u>", "<del>", "#cb0424", "#f6dcfb", "Styled 中文", "<br/>Next"] { assert!(x.contains(token), "{token}: {x}"); }
        let doc = docxml::parse(&x).unwrap();
        assert_eq!(docxml::serialize(&doc), x);
        assert_eq!(crate::palette::literal("#f6dcfb").unwrap(), crate::palette::hex(0xf6dcfb));
        assert!(crate::palette::literal("#彩色").is_none());
        assert!(super::parse_color("#彩彩").is_none());
        assert!(super::parse_color("rgba(1,2,3,NaN)").is_none());
        let a = xml("<p style='color:rgba(20,30,40,.5);background-color:#abcdefff'>alpha</p>");
        assert!(a.contains("#141e2880") && a.contains("#abcdef"), "{a}");
    }

    #[test]
    fn native_list_markers_and_monospace_blocks_survive_import() {
        let x = xml("<ul><li>Dot<ul style='list-style-type:dash'><li>Nested dash</li></ul></li></ul><ul style='list-style-type:dash'><li>Dash</li><li style='list-style-type:disc'>Dot again</li></ul><pre>let x = 1;\n\tprintln(x)</pre>");
        let doc = docxml::parse(&x).unwrap();
        assert!(matches!(doc.blocks[0].kind, BlockKind::Bullet { dash: false }), "{x}");
        assert!(matches!(doc.blocks[0].children[0].kind, BlockKind::Bullet { dash: true }), "{x}");
        assert!(matches!(doc.blocks[1].kind, BlockKind::Bullet { dash: true }), "{x}");
        assert!(matches!(doc.blocks[2].kind, BlockKind::Bullet { dash: false }), "{x}");
        assert!(matches!(doc.blocks[3].kind, BlockKind::Code { .. }), "{x}");
        assert!(doc.blocks[3].text.text.contains("\n\tprintln"), "{x}");
        assert_eq!(docxml::serialize(&doc), x);
    }

    #[test]
    fn clipped_paragraph_keeps_its_editable_sublist() {
        let blocks = html_to_blocks(
            r#"<div data-feinotes-nested="text"><div>38. Introduction</div>
            <ul><li><span style="color: rgb(20, 70, 213)">A</span></li><li>B</li></ul></div>
            <p>39. Next paragraph</p>"#,
        );
        assert_eq!(blocks.len(), 2);
        assert!(matches!(blocks[0].kind, BlockKind::Text));
        assert_eq!(blocks[0].text.text, "38. Introduction");
        let children = &blocks[0].children;
        assert_eq!(children.len(), 2);
        assert!(children.iter().all(|child| matches!(child.kind, BlockKind::Bullet { .. })));
        assert_eq!(children[0].text.text, "A");
        assert_eq!(children[0].text.runs[0].marks.text_color.as_ref().unwrap().0, "#1446d5");
        assert_eq!(blocks[1].text.text, "39. Next paragraph");
    }

    #[test]
    fn markdown_callouts() {
        let md = |s: &str| docxml::serialize(&Document { blocks: super::markdown_to_blocks(s, Default::default()), ..Default::default() });
        let x = md("> [!WARNING]\n> Pass a pointer.\n");
        assert!(x.contains("<callout emoji=\"⚠️\" background-color=\"light-yellow\" border-color=\"yellow\" md-type=\"WARNING\">\n  <p>Pass a pointer.</p>\n</callout>"), "{x}");
        let x = md("> [!tip]- Folded title\n> body\n");
        assert!(x.contains("emoji=\"💡\"") && x.contains("<p><b>Folded title</b></p>\n  <p>body</p>"), "{x}");
        // What our own export writes comes back a callout.
        let x = md("> 🌰 nut\n");
        assert!(x.contains("<callout emoji=\"🌰\"") && x.contains("<p>nut</p>"), "{x}");
        // Plain quotes, and `[!x]` that is not a marker, stay quotes.
        for q in ["> just a quote\n", "> [!] x\n", "> [!a b] x\n", "> [!x-] x\n", "> :) hi\n"] { assert!(md(q).contains("<blockquote>"), "{q}: {}", md(q)); }
        // A Markdown file edited as itself too, its type kept to be written back.
        let off = super::Off { file: true, alt: true, ..Default::default() };
        let x = docxml::serialize(&Document { blocks: super::markdown_to_blocks("> [!NOTE]+\n> x\n", off), ..Default::default() });
        assert!(x.contains("md-type=\"NOTE+\""), "{x}");
    }

    #[test]
    fn markdown() {
        let x = docxml::serialize(&Document {
            title: RichText::default(),
            blocks: super::markdown_to_blocks(
                "# H1\n\nSome **bold** and *it* and ~u~ and `c` [l](https://a.b/c)\n- a\n  - b\n- [x] t\n3. three\n4. four\n> q\n\n---\n```rust\nfn main() {}\n```\n| A | B |\n|---|:-:|\n| 1 | 2 |\n",
                Default::default(),
            ),
            ..Default::default()
        });
        assert!(x.contains("<h1>H1</h1>"), "{x}");
        assert!(x.contains("<b>bold</b>"), "{x}");
        assert!(x.contains("<em>it</em>"), "{x}");
        assert!(x.contains("<u>u</u>"), "{x}");
        assert!(x.contains("<code>c</code>"), "{x}");
        assert!(x.contains("<a href=\"https://a.b/c\">l</a>"), "{x}");
        assert!(x.contains("<li list-style-type=\"dash\">a"), "{x}");
        assert!(x.contains("<checkbox done=\"true\">t</checkbox>"), "{x}");
        assert!(x.contains("<li seq=\"3\">three</li>"), "{x}");
        assert!(x.contains("<li>four</li>"), "{x}");
        assert!(x.contains("<blockquote>"), "{x}");
        assert!(x.contains("<hr/>"), "{x}");
        assert!(x.contains("fn main() {}"), "{x}");
        assert!(x.contains("<table"), "{x}");
    }

    #[test]
    fn markdown_underline_tags() {
        let under = |s: &str| { let t = super::md_inline(s); t.spans().filter(|(_, m)| m.underline).map(|(r, _)| t.text[r].to_string()).collect::<Vec<_>>().join("|") };
        assert_eq!(under("a <u>b</u> c"), "b");
        // Found by the format fuzzer: emphasis right after emphasis, as the Markdown writer puts it
        // (closing and opening delimiters run together), reads as written.
        let marks = |s: &str| super::md_inline(s).spans().map(|(_, m)| (m.bold, m.italic, m.strike)).collect::<Vec<_>>();
        let (b, i, bi, st) = ((true, false, false), (false, true, false), (true, true, false), (false, false, true));
        assert_eq!(marks("**a***b*"), [b, i]);
        assert_eq!(marks("*a***b**"), [i, b]);
        assert_eq!(marks("***😀*****e**"), [bi, b]);
        assert_eq!(marks("~~a~~~~b~~"), [st]);
        assert_eq!(marks("*a**b**c*"), [i, bi, i]);
        assert_eq!(super::md_inline("**a***").text, "**a***");
        // An escaped delimiter is the character, even where it could close.
        assert_eq!(marks("**\\***|"), [b, (false, false, false)]);
        assert_eq!(super::md_inline("**\\***|").text, "*|");
        assert_eq!(super::md_inline("*a\\*b*").text, "a*b");
        assert_eq!(super::md_inline("_a\\_b_").text, "a_b");
        assert_eq!(under("<u>a <u>b</u> c</u>"), "a b c");
        assert_eq!(under("<u>a `</u>` b</u>"), "a |</u>| b");
        // Unpaired, empty, escaped or other tags stay text.
        for s in ["a <u>b", "b</u> c", "<u></u>", "\\<u>b\\</u>", "<U>b</U>", "<b>x</b>", "`<u>b</u>`"] {
            assert_eq!(under(s), "", "{s}");
        }
        assert_eq!(super::md_inline("a <u>b").text, "a <u>b");
        assert_eq!(super::md_inline("\\<u>b\\</u>").text, "<u>b</u>");
        // Opening a Markdown file and pasting read it the same.
        for off in [super::Off::default(), super::Off { file: true, ..Default::default() }] {
            let b = super::markdown_to_blocks("# <u>t</u>\n\n- <u>x</u>\n", off);
            assert!(b.iter().all(|b| b.text.spans().all(|(_, m)| m.underline)), "{b:?}");
        }
    }

    #[test]
    fn markdown_display_math() {
        for (src, equation) in [
            ("$$V = I R$$", "V = I R"),
            ("$$\nV &= I R \\\\\nQ_c &= 2I\n$$", "V &= I R \\\\\nQ_c &= 2I"),
        ] {
            let blocks = super::markdown_to_blocks(src, Default::default());
            assert_eq!(blocks.len(), 1, "{src}: {blocks:?}");
            assert_eq!(blocks[0].text.text, crate::editor::core::EQUATION);
            let inline = blocks[0].text.spans().next().unwrap().1.inline.clone().unwrap();
            assert_eq!(inline.equation().unwrap(), equation);
        }
    }

    #[test]
    fn detects_math() {
        assert!(super::has_math("$$\nx\n$$"));
        assert!(super::has_math("$$x$$"));
        assert!(super::has_math("存储。$1{,}000 / 30 = 33{,}000{,}000$。"));
        assert!(!super::has_math("$$\nx"));
        assert!(!super::has_math("costs $5"));
        assert!(!super::has_math("```\n$1 / 2 = 3$\n```"));
    }

    #[test]
    fn math_detection_ignores_unclosed_fences() {
        assert!(super::has_math("```rust\n$1 / 2 = 3$\n```\n$1 / 2 = 3$"));
        assert!(!super::has_math("```math\n$1 / 2 = 3$\n```math"));
    }

    #[test]
    fn markdown_math_from_chat_latex() {
        let t = super::md_inline("存储。$10 亿页 \\\\times 500k = 500 TB$。");
        let equations: Vec<_> = t.spans().filter_map(|(_, m)| m.inline.as_ref().and_then(|i| i.equation().map(str::to_string))).collect();
        assert_eq!(equations, vec!["10 亿页 \\times 500k = 500 TB"]);
    }

    #[test]
    fn emphasis_after_chinese_punctuation() {
        let t = super::md_inline("中文，_强调_，后续");
        assert_eq!(t.text, "中文，强调，后续");
        assert!(t.spans().any(|(_, m)| m.italic), "{t:?}");
    }

    #[test]
    fn math_delimiters_and_latex_line_breaks() {
        let t = super::md_inline("Total: $x / 2$; costs $5 and $10 not math, matrix $a \\\\ b$ is.");
        let equations: Vec<_> = t.spans().filter_map(|(_, m)| m.inline.as_ref().and_then(|i| i.equation().map(str::to_string))).collect();
        assert_eq!(equations, vec!["x / 2", "a \\\\ b"]);
    }

    /// Reported from a chat answer pasted in: a number alone, or one starting an inequality, is
    /// math between `$`s (as Pandoc reads it); only words running on to a later `$` are money.
    #[test]
    fn numbers_between_dollars_are_math() {
        let eqs = |s: &str| super::md_inline(s).spans().filter_map(|(_, m)| m.inline.as_ref().and_then(|i| i.equation().map(str::to_string))).collect::<Vec<_>>();
        assert_eq!(eqs("收敛半径为 $2$。在 $x = 2$ 处"), vec!["2", "x = 2"]);
        assert_eq!(eqs("取交集得 $0 < p < 2$。当 $p = 0$ 时"), vec!["0 < p < 2", "p = 0"]);
        assert_eq!(eqs("tax($7$)"), vec!["7"]);
        assert!(eqs("costs $5 and $10").is_empty());
        assert!(eqs("from $5 to $10, or $20/$30").is_empty());
    }


    #[test]
    fn markdown_html_images() {
        use crate::model::BlockKind;
        let off = super::Off { file: true, alt: true, ..Default::default() };
        let img = |line: &str| match super::markdown_to_blocks(line, off).as_slice() {
            [b] => match &b.kind { BlockKind::Image { src, width, caption, .. } => Some((src.clone(), *width, caption.clone())), _ => None },
            _ => None,
        };
        assert_eq!(img(r#"<img src="https://file.oss/image.png" alt="" width="auto" height="auto" >"#), Some(("https://file.oss/image.png".into(), None, None)));
        assert_eq!(img(r#"<IMG SRC='img/a b.png' alt="Cat" width="300" />"#), Some(("img/a b.png".into(), Some(300.), Some("Cat".into()))));
        assert_eq!(img(r#"<img src="a.png" style="width: 120px" height="50%">"#), Some(("a.png".into(), Some(120.), None)));
        assert_eq!(img(r#"<img src="https://x.y/a.png?a=1&amp;b=2">"#).map(|i| i.0), Some("https://x.y/a.png?a=1&b=2".into()));
        // Anything else on the line, or no src: not a picture.
        for line in [r#"<img src="a.png"> and text"#, r#"<img alt="x">"#, r#"<img src="">"#, "<imgx src=\"a.png\">", r#"<img src="a.png"><img src="b.png">"#] {
            assert_eq!(img(line), None, "{line}");
        }
        // Pasting keeps it as text, as with `![](…)`.
        assert!(matches!(super::markdown_to_blocks(r#"<img src="a.png">"#, super::Off::default())[0].kind, BlockKind::Text));
    }

    #[test]
    fn markdown_literals() {
        let t = super::md_inline("a_b_c snake_case_name ** x** costs $5 and $6");
        assert!(t.runs.iter().all(|r| !r.marks.bold && !r.marks.italic), "{:?}", t);
    }

    fn markdown_table(text: &str) -> crate::model::Table {
        let mut blocks = super::markdown_to_blocks(text, super::Off::default());
        let crate::model::BlockKind::Table(t) = blocks.remove(0).kind else { panic!("expected table") };
        t
    }

    #[test]
    fn markdown_table_widths_follow_content() {
        let t = markdown_table("| ID | Status | Description |\n| --: | :--: | --- |\n| 1 | OK | A longer description should get more room than a short identifier or status. |\n| 2 | Done | Short |\n");
        assert!(t.col_widths[0] < t.col_widths[1], "{:?}", t.col_widths);
        assert!(t.col_widths[1] < 200. && t.col_widths[2] > 200., "{:?}", t.col_widths);
        assert!(t.col_widths.iter().sum::<f32>() <= 720.);
        assert_eq!(t.header_rows, 1);
        assert_eq!(t.rows[1][0].blocks[0].align, crate::model::Align::Right);
        assert_eq!(t.rows[1][1].blocks[0].align, crate::model::Align::Center);
        assert_eq!(t.rows[1][2].blocks[0].text.text, "A longer description should get more room than a short identifier or status.");
        let doc = Document { blocks: vec![crate::model::Block::new(crate::model::BlockKind::Table(t), RichText::default())], ..Default::default() };
        let saved = docxml::serialize(&doc);
        assert_eq!(docxml::serialize(&docxml::parse(&saved).unwrap()), saved);
    }

    #[test]
    fn markdown_table_widths_use_visible_unicode_text() {
        let t = markdown_table("| aaaaaa | 中文内容测试 |\n| --- | --- |\n| aaaaaa | 中文内容测试 |\n");
        assert!(t.col_widths[1] > t.col_widths[0], "{:?}", t.col_widths);
        let plain = markdown_table("| Label | Label |\n| --- | --- |\n| Resume | Resume |\n");
        let styled = markdown_table(&format!("| Label | Label |\n| --- | --- |\n| **Resume** | [Resume](https://example.com/{}) |\n", "long-path/".repeat(100)));
        assert_eq!(styled.col_widths, plain.col_widths);
        let accents = markdown_table("| éééééé | e\u{301}e\u{301}e\u{301}e\u{301}e\u{301}e\u{301} |\n| --- | --- |\n");
        assert_eq!(accents.col_widths[0], accents.col_widths[1]);
        let emoji = markdown_table("| 😀😀😀😀 | 👨‍👩‍👧‍👦👨‍👩‍👧‍👦👨‍👩‍👧‍👦👨‍👩‍👧‍👦 |\n| --- | --- |\n");
        assert_eq!(emoji.col_widths[0], emoji.col_widths[1]);
    }

    #[test]
    fn markdown_table_widths_are_bounded() {
        use crate::model::Table;
        let empty = markdown_table("| | |\n| --- | --- |\n| |\n");
        assert_eq!(empty.col_widths, vec![Table::MIN_WIDTH; 2]);
        assert_eq!(empty.rows[1].len(), 2);
        let long = "description ".repeat(1000);
        let t = markdown_table(&format!("| x |\n| --- |\n| {long} |\n"));
        assert!(t.col_widths[0] > 200. && t.col_widths[0] <= 480.);
        for n in [3, 20] {
            let head = vec!["x"; n].join("|");
            let sep = vec!["---"; n].join("|");
            let body = vec![long.as_str(); n].join("|");
            let t = markdown_table(&format!("|{head}|\n|{sep}|\n|{body}|\n"));
            assert!(t.col_widths.iter().all(|w| w.is_finite() && *w >= Table::MIN_WIDTH && *w <= 480.));
            assert!(t.col_widths.iter().sum::<f32>() <= 720f32.max(n as f32 * Table::DEFAULT_WIDTH));
        }
    }

    #[test]
    fn pasted_html_table_combines_fixed_and_content_widths() {
        let html = format!("<table><colgroup><col width='91'><col><col></colgroup>\
            <tr><td>A</td><td width='122'>B</td><td>C</td></tr>\
            <tr><td colspan='2'>Fixed columns</td><td>{}</td></tr></table>", "wide ".repeat(160));
        let blocks = super::html_to_blocks(&html);
        let crate::model::BlockKind::Table(t) = &blocks[0].kind else { panic!("missing editable table") };
        assert_eq!(t.col_widths, vec![91., 122., 480.]);
        assert_eq!(t.rows[1][0].colspan, 2);
    }

    #[test]
    fn markdown_chinese_punctuation() {
        let src = "＃ 一级标题\n－ 无序列表\n1．有序列表\n＞ 引用\n｜列一｜列二｜\n｜：－：｜：－：｜\n\
                   中文，＊强调＊，后续\n＊＊加粗＊＊\n【链接】（https://example.com）\n＊ 项目";
        let blocks = super::markdown_to_blocks(src, Default::default());
        let kind = |i: usize| &blocks[i].kind;
        assert!(matches!(kind(0), crate::model::BlockKind::Heading { level: 1, .. }), "{blocks:?}");
        assert!(matches!(kind(1), crate::model::BlockKind::Bullet { .. }), "{blocks:?}");
        assert!(matches!(kind(2), crate::model::BlockKind::Ordered { .. }), "{blocks:?}");
        assert!(matches!(kind(3), crate::model::BlockKind::Quote), "{blocks:?}");
        assert!(matches!(kind(4), crate::model::BlockKind::Table(_)), "{blocks:?}");
        assert!(matches!(kind(5), crate::model::BlockKind::Text), "{blocks:?}");
        let text = |i: usize| blocks[i].text.text.as_str();
        assert_eq!(text(5), "中文，强调，后续");
        assert_eq!(text(6), "加粗");
        assert!(blocks[7].text.runs.iter().any(|r| r.marks.link.is_some()), "{:?}", blocks[7].text);
        assert!(matches!(kind(8), crate::model::BlockKind::Bullet { .. }), "{blocks:?}");
    }

    #[test]
    fn markdown_chinese_punctuation_literals() {
        let blocks = super::markdown_to_blocks("——破折号\n——\n《书名》【正文】（注释）", Default::default());
        assert_eq!(blocks[0].text.text, "——破折号");
        assert!(matches!(blocks[1].kind, crate::model::BlockKind::Text), "{blocks:?}");
        assert_eq!(blocks[2].text.text, "《书名》【正文】（注释）");

        let code = super::markdown_to_blocks("```\n＃ ＊x＊ ｜【a】（b）｜\n```\n`＃ ＊x＊ 【a】（b）`", Default::default());
        assert!(matches!(code[0].kind, crate::model::BlockKind::Code { .. }), "{code:?}");
        assert_eq!(code[0].text.text, "＃ ＊x＊ ｜【a】（b）｜");
        assert_eq!(code[1].text.text, "＃ ＊x＊ 【a】（b）");
        assert!(code[1].text.runs[0].marks.code, "{:?}", code[1].text.runs[0]);

        // Full-width characters that aren't syntax are kept as typed.
        let prose = super::markdown_to_blocks("价格＊2\n选项一｜选项二\n2024。今天\n3．14 是圆周率\n—— 鲁迅\n＃标题没有空格", Default::default());
        let texts: Vec<&str> = prose.iter().map(|b| b.text.text.as_str()).collect();
        assert_eq!(texts, ["价格＊2", "选项一｜选项二", "2024。今天", "3．14 是圆周率", "—— 鲁迅", "＃标题没有空格"], "{prose:?}");
        assert!(prose.iter().all(|b| matches!(b.kind, crate::model::BlockKind::Text)), "{prose:?}");

        let escaped = super::md_inline("\\＊不是");
        assert_eq!(escaped.text, "\\＊不是", "{escaped:?}");
    }

    #[test]
    fn word_fragment() {
        // Word for Windows' CF_HTML fragment: lists are paragraphs with
        // `mso-list`, the marker in a `mso-list:Ignore` span.
        let x = xml("<h1><span lang=EN-US>Heading one<o:p></o:p></span></h1>\
            <p class=MsoNormal><b><span lang=EN-US>bold</span></b><span lang=EN-US> and <i>italic</i> <u>under</u><o:p></o:p></span></p>\
            <p class=MsoListParagraphCxSpFirst style='margin-left:18.0pt;text-indent:-18.0pt;mso-list:l0 level1 lfo1'><![if !supportLists]><span lang=EN-US style='font-family:Symbol'><span style='mso-list:Ignore'>·<span style='font:7.0pt \"Times New Roman\"'>&nbsp;&nbsp;&nbsp;&nbsp; </span></span></span><![endif]><span lang=EN-US>One<o:p></o:p></span></p>\
            <p class=MsoListParagraphCxSpLast style='margin-left:54.0pt;text-indent:-18.0pt;mso-list:l0 level2 lfo1'><![if !supportLists]><span style='font-family:\"Courier New\"'><span style='mso-list:Ignore'>o<span style='font:7.0pt \"Times New Roman\"'>&nbsp;&nbsp; </span></span></span><![endif]><span lang=EN-US>Sub<o:p></o:p></span></p>\
            <p class=MsoListParagraph style='text-indent:-18.0pt;mso-list:l1 level1 lfo2'><!--[if !supportLists]--><span lang=EN-US><span style='mso-list:Ignore'>1.<span>&nbsp;&nbsp; </span></span></span><!--[endif]--><span>第一项<o:p></o:p></span></p>\
            <p class=MsoListParagraph style='text-indent:-18.0pt;mso-list:l1 level1 lfo2'><![if !supportLists]><span><span style='mso-list:Ignore'>2.<span>&nbsp;&nbsp; </span></span></span><![endif]><span>Second<o:p></o:p></span></p>\
            <table class=MsoTableGrid border=1><tr><td><p class=MsoNormal><span lang=EN-US>a<o:p></o:p></span></p></td><td><p class=MsoNormal><b>b</b></p></td></tr></table>");
        assert!(x.contains("<h1>Heading one</h1>"), "{x}");
        assert!(x.contains("<p><b>bold</b> and <em>italic</em> <u>under</u></p>"), "{x}");
        assert!(x.contains("<ul>\n  <li>One\n    <ul>\n      <li>Sub</li>\n    </ul>\n  </li>\n</ul>"), "{x}");
        assert!(x.contains("<ol>\n  <li>第一项</li>\n  <li>Second</li>\n</ol>"), "{x}");
        assert!(x.contains("<td><p><b>b</b></p></td>"), "{x}");
        assert!(!x.contains('·'), "{x}");
    }

    #[test]
    fn browser_fragment() {
        // Chrome's fragment of a web page: inline styles, no semantic marks.
        let x = xml("<h2 style=\"color: rgb(31, 35, 40); font-family: -apple-system;\">安装</h2>\
            <p style=\"margin: 0px;\"><span style=\"font-weight: 700;\">粗</span>和<span style=\"font-style: italic;\">斜</span>，\
            <a href=\"https://example.com/a\" style=\"color: blue;\">链接</a>与<code style=\"font-size: 85%;\">npm i</code></p>\
            <ul style=\"padding-left: 2em;\"><li style=\"margin-top: 0.25em;\">甲</li><li>乙<ul><li>丙</li></ul></li></ul>\
            <div class=\"highlight\"><pre><span class=\"pl-k\">let</span> x = 1;</pre></div>");
        assert!(x.contains("<h2><span text-color=\"#1f2328\">安装</span></h2>"), "{x}");
        assert!(x.contains("<b>粗</b>和<em>斜</em>，<span text-color=\"#0000ff\"><a href=\"https://example.com/a\">链接</a></span>与<code>npm i</code>"), "{x}");
        assert!(x.contains("<li>乙\n    <ul>\n      <li>丙</li>"), "{x}");
        assert!(x.contains("let x = 1;"), "{x}");
    }

    #[test]
    fn tables() {
        let x = xml("<table><tr><th>a</th><th>b</th></tr><tr><td colspan=2>c</td></tr></table>");
        assert!(x.contains("<table"), "{x}");
        assert!(x.contains("colspan=\"2\""), "{x}");
    }
}
