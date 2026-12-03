//! Markdown to document. The reader is strict: anything it cannot model exactly becomes raw.

use crate::doc::*;
use crate::rich::*;
use crate::write;
use comrak::nodes::{AlertType, AstNode, ListType, NodeValue, TableAlignment};
use comrak::{Arena, Options, parse_document};
use std::sync::Arc;

pub fn options() -> Options<'static> {
    let mut o = Options::default();
    o.extension.table = true;
    o.extension.strikethrough = true;
    o.extension.tasklist = true;
    o.extension.autolink = true;
    o.extension.footnotes = true;
    o.extension.alerts = true;
    o.extension.front_matter_delimiter = Some("---".to_owned());
    o
}

type Node<'a> = &'a AstNode<'a>;
struct Unsupported;
type Res<T> = Result<T, Unsupported>;

pub fn parse(source: &str) -> Document {
    let bom = source.starts_with('\u{feff}');
    let body = source.strip_prefix('\u{feff}').unwrap_or(source);
    let crlf = body.contains("\r\n") && body.matches('\n').count() == body.matches("\r\n").count();
    let text = if crlf { body.replace("\r\n", "\n") } else { body.to_owned() };
    let lines: Vec<&str> = text.split_inclusive('\n').collect();

    let arena = Arena::new();
    let root = parse_document(&arena, &text, &options());
    // A span covers one top level node, or the nodes of one alignment wrapper.
    // No nodes means the lines are kept as raw text.
    let mut spans: Vec<(usize, usize, Vec<Node>)> = Vec::new();
    for unit in units(root.children().collect()) {
        let first = unit[0].data.borrow().sourcepos;
        let last = unit[unit.len() - 1].data.borrow().sourcepos;
        let start = first.start.line.saturating_sub(1).min(lines.len());
        let end = last.end.line.clamp(start, lines.len());
        spans.push((start, end, unit));
    }
    spans.sort_by_key(|s| (s.0, s.1));

    // Nodes that share lines are kept together as one raw chunk.
    let mut merged: Vec<(usize, usize, Vec<Node>)> = Vec::new();
    for span in spans {
        match merged.last_mut() {
            Some(last) if span.0 < last.1 => {
                last.1 = last.1.max(span.1);
                last.2.clear();
            }
            _ => merged.push(span),
        }
    }
    // Non blank lines that no node covers, such as link definitions, are raw as well.
    let mut full = Vec::new();
    let mut at = 0;
    for span in merged.into_iter().chain([(lines.len(), lines.len(), Vec::new())]) {
        let blank = |i: &usize| lines[*i].trim().is_empty();
        let first = (at..span.0).find(|i| !blank(i));
        if let Some(first) = first {
            let last = (first..span.0).rev().find(|i| !blank(i)).unwrap_or(first);
            full.push((first, last + 1, Vec::new()));
        }
        at = span.1;
        if span.0 < span.1 {
            full.push(span);
        }
    }

    let mut chunks = Vec::new();
    let lead = lines[..full.first().map_or(lines.len(), |s| s.0)].concat();
    for (i, (start, end, nodes)) in full.iter().enumerate() {
        let mut end = *end;
        while end > *start + 1 && lines[end - 1].trim().is_empty() {
            end -= 1;
        }
        let mut chunk = lines[*start..end].concat();
        let mut gap = String::new();
        if chunk.ends_with('\n') {
            chunk.pop();
            gap.push('\n');
        }
        let next = full.get(i + 1).map_or(lines.len(), |s| s.0);
        gap.push_str(&lines[end..next].concat());
        let mut blocks = Some(nodes)
            .filter(|n| !n.is_empty() && !has_definition(&chunk))
            .and_then(|n| convert_unit(n).ok())
            .filter(|b| !b.is_empty() && write::round_trips(b))
            .unwrap_or_else(|| vec![Block::new(Kind::Raw, RichText::plain(chunk.clone()))]);
        for b in &mut blocks {
            b.origin = Some(i);
        }
        chunks.push(Chunk { source: chunk, gap, blocks });
    }
    let mut blocks: Vec<Arc<Block>> = chunks.iter().flat_map(|c| c.blocks.iter().cloned().map(Arc::new)).collect();
    if blocks.is_empty() {
        blocks.push(Arc::new(Block::paragraph()));
    }
    Document { blocks, chunks: Arc::new(chunks), lead, crlf, bom }
}

/// Reads a fragment without the round trip check. Used for verification.
pub(crate) fn read_blocks(source: &str) -> Option<Vec<Block>> {
    let arena = Arena::new();
    let root = parse_document(&arena, source, &options());
    let mut out = Vec::new();
    let nodes = root.children().filter(|n| !matches!(n.data.borrow().value, NodeValue::FootnoteDefinition(_)));
    for unit in units(nodes.collect()) {
        out.extend(convert_unit(&unit).ok()?);
    }
    Some(out)
}

/// The side named by the opening line of an alignment wrapper.
fn wrapper_open(node: Node) -> Option<Align> {
    let NodeValue::HtmlBlock(h) = &node.data.borrow().value else { return None };
    match h.literal.trim() {
        r#"<div align="left">"# => Some(Align::Left),
        r#"<div align="center">"# => Some(Align::Center),
        r#"<div align="right">"# => Some(Align::Right),
        _ => None,
    }
}

fn wrapper_close(node: Node) -> bool {
    matches!(&node.data.borrow().value, NodeValue::HtmlBlock(h) if h.literal.trim() == "</div>")
}

/// Splits the top level nodes into units. An alignment wrapper and what it holds is one unit,
/// but only when everything inside can be aligned. Any other wrapper stays raw HTML.
fn units<'a>(nodes: Vec<Node<'a>>) -> Vec<Vec<Node<'a>>> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < nodes.len() {
        let close = wrapper_open(nodes[i]).and_then(|_| (i + 1..nodes.len()).find(|&j| wrapper_close(nodes[j])));
        match close {
            Some(j) if convert_unit(&nodes[i..=j]).is_ok() => {
                out.push(nodes[i..=j].to_vec());
                i = j + 1;
            }
            _ => {
                out.push(vec![nodes[i]]);
                i += 1;
            }
        }
    }
    out
}

fn convert_unit(unit: &[Node]) -> Res<Vec<Block>> {
    if let [only] = unit {
        return convert(only);
    }
    let [open, inner @ .., close] = unit else { return Err(Unsupported) };
    let align = wrapper_open(open).filter(|_| wrapper_close(close) && !inner.is_empty()).ok_or(Unsupported)?;
    let mut out = Vec::new();
    for node in inner {
        let mut got = convert(node)?;
        match &mut got[..] {
            [b] if b.can_align() => b.align = align,
            _ => return Err(Unsupported),
        }
        out.append(&mut got);
    }
    Ok(out)
}

fn has_definition(chunk: &str) -> bool {
    chunk.lines().any(|line| {
        let t = line.trim_start_matches(|c: char| c.is_whitespace() || ">-*+.)".contains(c) || c.is_ascii_digit());
        t.starts_with('[') && t.contains("]:")
    })
}

fn convert(node: Node) -> Res<Vec<Block>> {
    let mut out = Vec::new();
    block(node, 0, &mut out)?;
    Ok(out)
}

fn block<'a>(node: Node<'a>, quote: u8, out: &mut Vec<Block>) -> Res<()> {
    let value = node.data.borrow().value.clone();
    let mut push =
        |kind, cells| out.push(Block { kind, quote, list: None, cells, align: Align::None, alert: None, origin: None });
    match value {
        NodeValue::Paragraph => {
            let kids: Vec<Node> = node.children().collect();
            if let [only] = kids[..]
                && let NodeValue::Image(link) = &only.data.borrow().value
            {
                let alt = RichText::plain(alt_text(only)?);
                push(Kind::Image { url: link.url.clone(), title: link.title.clone(), width: None }, vec![alt]);
                return Ok(());
            }
            push(Kind::Paragraph, vec![inlines(node)?]);
        }
        NodeValue::Heading(h) => push(Kind::Heading(h.level), vec![inlines(node)?]),
        NodeValue::ThematicBreak(_) => push(Kind::Rule, vec![RichText::default()]),
        NodeValue::CodeBlock(c) => {
            let text = c.literal.strip_suffix('\n').unwrap_or(&c.literal);
            push(Kind::Code { lang: c.info.clone() }, vec![RichText::plain(text)]);
        }
        NodeValue::Table(t) => {
            let aligns: Vec<Align> = t
                .alignments
                .iter()
                .map(|a| match a {
                    TableAlignment::None => Align::None,
                    TableAlignment::Left => Align::Left,
                    TableAlignment::Center => Align::Center,
                    TableAlignment::Right => Align::Right,
                })
                .collect();
            let mut cells = Vec::new();
            for row in node.children() {
                let before = cells.len();
                for cell in row.children() {
                    cells.push(inlines(cell)?);
                }
                if cells.len() - before != aligns.len() {
                    return Err(Unsupported);
                }
            }
            push(Kind::Table { aligns }, cells);
        }
        NodeValue::BlockQuote => {
            for child in node.children() {
                block(child, quote + 1, out)?;
            }
        }
        NodeValue::Alert(alert) => {
            // Only the plain form is modelled. A custom title or the fenced form stays raw.
            if alert.title.is_some() || alert.multiline {
                return Err(Unsupported);
            }
            let kind = match alert.alert_type {
                AlertType::Note => AlertKind::Note,
                AlertType::Tip => AlertKind::Tip,
                AlertType::Important => AlertKind::Important,
                AlertType::Warning => AlertKind::Warning,
                AlertType::Caution => AlertKind::Caution,
                _ => return Err(Unsupported),
            };
            let from = out.len();
            for child in node.children() {
                block(child, quote + 1, out)?;
            }
            match out.get_mut(from) {
                Some(first) if first.quote == quote + 1 => first.alert = Some(kind),
                _ => return Err(Unsupported),
            }
        }
        NodeValue::HtmlBlock(html) => html_block(&html.literal, quote, out)?,
        NodeValue::List(_) => list(node, quote, 0, out)?,
        _ => return Err(Unsupported),
    }
    Ok(())
}

/// A picture written as an HTML tag, such as `<img src="a.png" width="400" alt="A picture">`.
pub(crate) struct HtmlPicture {
    pub url: String,
    pub alt: String,
    pub title: String,
    pub width: Option<u32>,
}

fn unescape_attribute(text: &str) -> String {
    text.replace("&quot;", "\"").replace("&#39;", "'").replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&")
}

/// Reads one `<img>` tag and nothing else. Anything the editor could not write back, such as a
/// percentage width or an attribute it does not know, is refused so that the tag stays as it is.
pub(crate) fn html_picture(text: &str) -> Option<HtmlPicture> {
    let text = text.trim();
    let rest = text.strip_prefix("<img")?;
    let rest = rest.strip_suffix("/>").or_else(|| rest.strip_suffix('>'))?;
    if !rest.starts_with(char::is_whitespace) {
        return None;
    }
    let mut picture = HtmlPicture { url: String::new(), alt: String::new(), title: String::new(), width: None };
    let mut seen = Vec::new();
    let mut chars = rest.trim().chars().peekable();
    loop {
        while chars.next_if(|c| c.is_whitespace()).is_some() {}
        let mut name = String::new();
        while let Some(c) = chars.next_if(|c| c.is_ascii_alphabetic() || *c == '-') {
            name.push(c.to_ascii_lowercase());
        }
        if name.is_empty() {
            return chars.peek().is_none().then_some(()).and_then(|()| (!picture.url.is_empty()).then_some(picture));
        }
        while chars.next_if(|c| c.is_whitespace()).is_some() {}
        chars.next_if_eq(&'=')?;
        while chars.next_if(|c| c.is_whitespace()).is_some() {}
        let quote = chars.next_if(|c| *c == '"' || *c == '\'')?;
        let mut value = String::new();
        loop {
            match chars.next()? {
                c if c == quote => break,
                c => value.push(c),
            }
        }
        if seen.contains(&name) {
            return None;
        }
        seen.push(name.clone());
        let value = unescape_attribute(&value);
        match name.as_str() {
            "src" => picture.url = value,
            "alt" => picture.alt = value,
            "title" => picture.title = value,
            "width" => picture.width = Some(value.parse().ok().filter(|w| (1..=10_000).contains(w))?),
            _ => return None,
        }
    }
}

/// The side and the inside of `<p align="center">...</p>`, written on one line.
fn aligned_paragraph(text: &str) -> Option<(Align, &str)> {
    let text = text.trim();
    for (name, side) in [("left", Align::Left), ("center", Align::Center), ("right", Align::Right)] {
        let open = format!("<p align=\"{name}\">");
        if let Some(inner) = text.strip_prefix(open.as_str()).and_then(|t| t.strip_suffix("</p>")) {
            return (!inner.contains("</p>") && !inner.contains('\n')).then_some((side, inner.trim()));
        }
    }
    None
}

/// The two kinds of HTML block that mean something to the editor: a lone picture tag, and a
/// paragraph or picture on one line with an alignment. Any other HTML stays raw.
fn html_block(literal: &str, quote: u8, out: &mut Vec<Block>) -> Res<()> {
    let literal = literal.trim();
    let (align, inner) = aligned_paragraph(literal).map_or((Align::None, literal), |(side, inner)| (side, inner));
    let mut block = if let Some(p) = html_picture(inner) {
        Block::new(Kind::Image { url: p.url, title: p.title, width: p.width }, RichText::plain(p.alt))
    } else if align != Align::None && !inner.is_empty() && !inner.starts_with('<') {
        let arena = Arena::new();
        let root = parse_document(&arena, inner, &options());
        let mut kids = root.children();
        let (Some(only), None) = (kids.next(), kids.next()) else { return Err(Unsupported) };
        if !matches!(only.data.borrow().value, NodeValue::Paragraph) {
            return Err(Unsupported);
        }
        Block::new(Kind::Paragraph, inlines(only)?)
    } else {
        return Err(Unsupported);
    };
    block.quote = quote;
    block.align = align;
    if block.can_align() || align == Align::None {
        out.push(block);
        Ok(())
    } else {
        Err(Unsupported)
    }
}

fn list<'a>(node: Node<'a>, quote: u8, depth: u8, out: &mut Vec<Block>) -> Res<()> {
    let NodeValue::List(info) = node.data.borrow().value.clone() else { return Err(Unsupported) };
    for item in node.children() {
        let marker = match &item.data.borrow().value {
            NodeValue::TaskItem(_) if info.list_type != ListType::Bullet => return Err(Unsupported),
            NodeValue::TaskItem(t) => Marker::Task(t.symbol.is_some()),
            NodeValue::Item(_) if info.list_type == ListType::Bullet => Marker::Bullet,
            NodeValue::Item(_) => Marker::Ordered(info.start as u64),
            _ => return Err(Unsupported),
        };
        let mut attr = ListAttr { depth, marker, tight: info.tight };
        let mut first = true;
        for child in item.children() {
            let is_list = matches!(child.data.borrow().value, NodeValue::List(_));
            if first && !matches!(child.data.borrow().value, NodeValue::Paragraph) {
                return Err(Unsupported);
            }
            if is_list {
                list(child, quote, depth + 1, out)?;
                continue;
            }
            let from = out.len();
            block(child, quote, out)?;
            for b in &mut out[from..] {
                if b.quote != quote {
                    return Err(Unsupported);
                }
                b.list = Some(attr);
            }
            attr.marker = Marker::Cont;
            first = false;
        }
        if first {
            let mut b = Block::paragraph();
            b.quote = quote;
            b.list = Some(attr);
            out.push(b);
        }
    }
    Ok(())
}

fn alt_text(node: Node) -> Res<String> {
    let mut out = String::new();
    for child in node.children() {
        match &child.data.borrow().value {
            NodeValue::Text(t) => out.push_str(t),
            NodeValue::SoftBreak => out.push(' '),
            _ => return Err(Unsupported),
        }
    }
    Ok(out)
}

fn inlines(node: Node) -> Res<RichText> {
    let mut out = RichText::default();
    for child in node.children() {
        inline(child, &Style::default(), &mut out)?;
    }
    Ok(out)
}

fn inline<'a>(node: Node<'a>, style: &Style, out: &mut RichText) -> Res<()> {
    let value = node.data.borrow().value.clone();
    let mut style = style.clone();
    match value {
        NodeValue::Text(t) => out.push(&t, style),
        NodeValue::SoftBreak => out.push(" ", style),
        NodeValue::LineBreak => out.push("\n", style),
        NodeValue::Code(c) => {
            style.code = true;
            out.push(&c.literal, style);
        }
        NodeValue::HtmlInline(h) => {
            if matches!(h.to_ascii_lowercase().as_str(), "<br>" | "<br/>" | "<br />") {
                out.push("\n", style);
            } else {
                style.raw = true;
                out.push(&h, style);
            }
        }
        NodeValue::FootnoteReference(f) => {
            style.raw = true;
            out.push(&format!("[^{}]", f.name), style);
        }
        NodeValue::Image(link) => {
            style.raw = true;
            out.push(&write::image(&alt_text(node)?, &link.url, &link.title), style);
        }
        NodeValue::Strong(_) | NodeValue::Emph(_) | NodeValue::Strikethrough(_) | NodeValue::Link(_) => {
            match value {
                NodeValue::Strong(_) => style.bold = true,
                NodeValue::Emph(_) => style.italic = true,
                NodeValue::Strikethrough(_) => style.strike = true,
                NodeValue::Link(l) => style.link = Some(Link { url: l.url.clone(), title: l.title.clone() }),
                _ => unreachable!(),
            }
            if node.first_child().is_none() {
                return Err(Unsupported);
            }
            for child in node.children() {
                inline(child, &style, out)?;
            }
        }
        _ => return Err(Unsupported),
    }
    Ok(())
}

/// A picture written among text, either as Markdown or as an HTML tag.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InlinePicture {
    pub alt: String,
    pub url: String,
    /// Where the alternative text starts in the original text, when it is a part of it.
    pub alt_start: Option<usize>,
}

/// Reads the text of a run that holds a single picture, such as `![alt](address)` or `<img src="address">`.
pub fn inline_picture(text: &str) -> Option<InlinePicture> {
    if let Some(rest) = text.strip_prefix("![") {
        let end = rest.find("](")?;
        let alt = &rest[..end];
        let target = &rest[end + 2..];
        let target = target.strip_suffix(')')?.trim();
        let url = match target.strip_prefix('<') {
            Some(inner) => inner.split('>').next()?.to_owned(),
            None => target.split_whitespace().next().unwrap_or("").to_owned(),
        };
        let alt_start = (!alt.is_empty()).then_some(2);
        return Some(InlinePicture { alt: alt.to_owned(), url, alt_start });
    }
    if text.len() > 4 && text[..4].eq_ignore_ascii_case("<img") {
        let value = |name: &str| {
            ['"', '\''].iter().find_map(|quote| {
                let key = format!("{name}={quote}");
                let at = text.to_ascii_lowercase().find(&key)? + key.len();
                let rest = &text[at..];
                Some(unescape_attribute(&rest[..rest.find(*quote)?]))
            })
        };
        return Some(InlinePicture {
            alt: value("alt").unwrap_or_default(),
            url: value("src").unwrap_or_default(),
            alt_start: None,
        });
    }
    None
}
