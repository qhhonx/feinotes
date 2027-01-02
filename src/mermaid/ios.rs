//! The mobile SVG reader has no usable system font outlines. Convert only Pele's
//! text runs to local paths. The code block itself and its stored source never change.
use gpui::SvgTextFont;
use resvg::usvg::roxmltree::{Document, Node};
use std::ffi::{CStr, CString, c_char, c_void};
use std::fmt::Write;

// Bound glyph expansion independently of the input text and pixel budgets.
const MAX_BYTES: usize = 8 * 1024 * 1024;

unsafe extern "C" {
    fn fei_mermaid_line(text: *const c_char, size: f64, flags: u8, budget: usize, context: *mut c_void,
        receive: extern "C" fn(*mut c_void, *const c_char)) -> f64;
}

fn line(text: &str, size: f64, flags: u8, path: Option<&mut String>, budget: usize) -> Option<f64> {
    extern "C" fn receive(context: *mut c_void, bytes: *const c_char) {
        // The Swift function calls back synchronously, only when given a path.
        let path = unsafe { &mut *context.cast::<String>() };
        let data = unsafe { CStr::from_ptr(bytes) };
        path.push_str(&data.to_string_lossy());
    }
    let text = CString::new(text).ok()?;
    let context = path.map_or(std::ptr::null_mut(), |s| std::ptr::from_mut(s).cast());
    let width = unsafe { fei_mermaid_line(text.as_ptr(), size, flags, budget, context, receive) };
    width.is_finite().then_some(width)
}

fn flags(weight: &str, style: &str, family: &str) -> u8 {
    let bold = matches!(weight, "bold" | "var(--_w)") || weight.parse::<u16>().is_ok_and(|w| w >= 600);
    u8::from(bold) | (u8::from(style == "italic") << 1)
        | (u8::from(family.contains("monospace") || family == "var(--_fm)") << 2)
}

pub(super) fn width(text: &str, font: &SvgTextFont<'_>) -> Option<f64> {
    line(text, f64::from(font.size), flags(font.weight, font.style, font.family), None, 0)
}

fn attr<'a>(node: Node<'a, '_>, key: &str) -> &'a str {
    node.ancestors().find_map(|n| n.attribute(key)).unwrap_or("")
}

fn number(value: &str) -> Option<f64> {
    value.trim_end_matches("px").parse::<f64>().ok().filter(|v| v.is_finite())
}

// Keep the generated class, colour, opacity and transform. Positions and
// anchoring are handled below for each line, including mixed-style spans.
fn group(out: &mut String, node: Node<'_, '_>) {
    out.push_str("<g");
    for key in ["class", "fill", "opacity", "transform", "style", "stroke", "stroke-width", "fill-opacity"] {
        if let Some(value) = node.attribute(key) {
            let safe = value.replace('&', "&amp;").replace('"', "&quot;").replace('<', "&lt;");
            let _ = write!(out, " {key}=\"{safe}\"");
        }
    }
    out.push('>');
}

fn label(out: &mut String, node: Node<'_, '_>) -> Option<()> {
    group(out, node);
    let mut spans = node.descendants().filter(Node::is_text).peekable();
    while let Some(first) = spans.peek().copied() {
        let start = first.parent_element()?;
        let x = number(attr(start, "x")).unwrap_or(0.);
        let y = number(attr(start, "y")).unwrap_or(0.);
        let mut width = 0.;
        let mut paths = String::new();
        while let Some(run) = spans.next() {
            let span = run.parent_element()?;
            let normal = number(attr(node, "font-size")).unwrap_or(super::FONT_SIZE);
            let (size, shift) = match attr(span, "baseline-shift") {
                "super" => (normal * 0.8, -normal * 0.35),
                "sub" => (normal * 0.8, normal * 0.2),
                _ => (number(attr(span, "font-size")).unwrap_or(normal), 0.),
            };
            let font = flags(attr(span, "font-weight"), attr(span, "font-style"), attr(span, "font-family"));
            let mut path = String::new();
            let budget = MAX_BYTES.checked_sub(out.len() + paths.len())?;
            let advance = line(run.text()?, size, font, Some(&mut path), budget)?;
            if span != node { group(&mut paths, span); }
            if !path.is_empty() {
                write!(paths, r#"<path transform="translate({width} {shift})" d="{path}"/>"#).ok()?;
            }
            if attr(span, "text-decoration") == "underline" {
                write!(paths, r#"<rect x="{width}" y="{}" width="{advance}" height="1"/>"#, shift + 1.).ok()?;
            }
            if span != node { paths.push_str("</g>"); }
            width += advance;
            if spans.peek().and_then(|n| n.parent_element()).is_none_or(|n| n.has_attribute("x")) { break; }
        }
        let left = x - match attr(start, "text-anchor") { "middle" => width / 2., "end" => width, _ => 0. };
        write!(out, r#"<g transform="translate({left} {y})">{paths}</g>"#).ok()?;
    }
    out.push_str("</g>");
    Some(())
}

pub(super) fn outline(svg: &str) -> Option<String> {
    let doc = Document::parse(svg).ok()?;
    let mut out = String::with_capacity(svg.len());
    let mut pos = 0;
    for node in doc.descendants().filter(|n| n.has_tag_name("text")) {
        out.push_str(svg.get(pos..node.range().start)?);
        label(&mut out, node)?;
        pos = node.range().end;
    }
    out.push_str(svg.get(pos..)?);
    Some(out)
}
