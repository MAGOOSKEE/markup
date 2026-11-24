//! Markdown to document. The reader is strict: anything it cannot model exactly becomes raw.

use crate::doc::*;
use crate::rich::*;
use crate::write;
use comrak::nodes::{AstNode, ListType, NodeValue, TableAlignment};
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
    let mut spans: Vec<(usize, usize, Option<Node>)> = Vec::new();
    for node in root.children() {
        let pos = node.data.borrow().sourcepos;
        let start = pos.start.line.saturating_sub(1).min(lines.len());
        let end = pos.end.line.clamp(start, lines.len());
        spans.push((start, end, Some(node)));
    }
    spans.sort_by_key(|s| (s.0, s.1));

    // Nodes that share lines are kept together as one raw chunk.
    let mut merged: Vec<(usize, usize, Option<Node>)> = Vec::new();
    for span in spans {
        match merged.last_mut() {
            Some(last) if span.0 < last.1 => {
                last.1 = last.1.max(span.1);
                last.2 = None;
            }
            _ => merged.push(span),
        }
    }
    // Non blank lines that no node covers, such as link definitions, are raw as well.
    let mut full = Vec::new();
    let mut at = 0;
    for span in merged.into_iter().chain([(lines.len(), lines.len(), None)]) {
        let blank = |i: &usize| lines[*i].trim().is_empty();
        let first = (at..span.0).find(|i| !blank(i));
        if let Some(first) = first {
            let last = (first..span.0).rev().find(|i| !blank(i)).unwrap_or(first);
            full.push((first, last + 1, None));
        }
        at = span.1;
        if span.0 < span.1 {
            full.push(span);
        }
    }

    let mut chunks = Vec::new();
    let lead = lines[..full.first().map_or(lines.len(), |s| s.0)].concat();
    for (i, (start, end, node)) in full.iter().enumerate() {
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
        let mut blocks = node
            .filter(|_| !has_definition(&chunk))
            .and_then(|n| convert(n).ok())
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
    for node in root.children() {
        if matches!(node.data.borrow().value, NodeValue::FootnoteDefinition(_)) {
            continue;
        }
        out.extend(convert(node).ok()?);
    }
    Some(out)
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
    let mut push = |kind, cells| out.push(Block { kind, quote, list: None, cells, origin: None });
    match value {
        NodeValue::Paragraph => {
            let kids: Vec<Node> = node.children().collect();
            if let [only] = kids[..]
                && let NodeValue::Image(link) = &only.data.borrow().value
            {
                let alt = RichText::plain(alt_text(only)?);
                push(Kind::Image { url: link.url.clone(), title: link.title.clone() }, vec![alt]);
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
        NodeValue::List(_) => list(node, quote, 0, out)?,
        _ => return Err(Unsupported),
    }
    Ok(())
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
            if h == "<br>" {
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
