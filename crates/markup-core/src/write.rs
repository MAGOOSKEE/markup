//! Document to Markdown.

use crate::doc::*;
use crate::parse;
use crate::rich::*;
use std::sync::Arc;

pub fn to_markdown(doc: &Document) -> String {
    let mut out = String::new();
    let mut last: Option<(usize, bool)> = None;
    let mut previous: Option<&Block> = None;
    let mut i = 0;
    while i < doc.blocks.len() {
        let origin = doc.blocks[i].origin;
        let mut end = i + 1;
        while end < doc.blocks.len() && doc.blocks[end].origin == origin {
            end += 1;
        }
        let group = &doc.blocks[i..end];
        let chunk = origin.and_then(|o| doc.chunks.get(o));
        let verbatim =
            chunk.filter(|c| c.blocks.len() == group.len() && c.blocks.iter().zip(group).all(|(a, b)| a.same(b)));
        let refs: Vec<&Block> = group.iter().map(Arc::as_ref).filter(|b| !is_blank(b)).collect();
        i = end;
        if verbatim.is_none() && refs.is_empty() {
            continue;
        }
        // Reuse the original spacing only between two untouched neighbours.
        match (last, verbatim, origin) {
            (None, Some(_), Some(0)) => out.push_str(&doc.lead),
            (Some((p, true)), Some(_), Some(o)) if p + 1 == o => out.push_str(&doc.chunks[p].gap),
            (None, ..) => {}
            _ => match (previous, refs.first()) {
                (Some(a), Some(b)) => out.push_str(&separator(a, b)),
                _ => out.push_str("\n\n"),
            },
        }
        match verbatim {
            Some(c) => out.push_str(&c.source),
            None => out.push_str(&blocks(&refs, chunk.map_or('-', |c| bullet(&c.source)))),
        }
        last = Some((origin.unwrap_or(usize::MAX - 1), verbatim.is_some()));
        previous = group.last().map(Arc::as_ref);
    }
    match last {
        Some((o, true)) if o + 1 == doc.chunks.len() => out.push_str(&doc.chunks[o].gap),
        Some(_) => out.push('\n'),
        None => out.push_str(&doc.lead),
    }
    if doc.crlf {
        out = out.replace('\n', "\r\n");
    }
    if doc.bom {
        out.insert(0, '\u{feff}');
    }
    out
}

pub fn fragment(list: &[Block]) -> String {
    blocks(&list.iter().filter(|b| !is_blank(b)).collect::<Vec<_>>(), '-')
}

/// The bullet a list was written with, so that editing one item leaves the others alone.
fn bullet(source: &str) -> char {
    let text = source.trim_start_matches(|c: char| c == '>' || c.is_whitespace());
    text.chars().next().filter(|c| "*+".contains(*c)).unwrap_or('-')
}

/// Whether writing and reading these blocks again gives the same blocks.
pub(crate) fn round_trips(list: &[Block]) -> bool {
    let mut text = fragment(list) + "\n";
    for run in list.iter().flat_map(|b| &b.cells).flat_map(|c| &c.runs) {
        if run.style.raw && run.text.starts_with("[^") {
            text.push_str(&format!("\n{}: x\n", run.text));
        }
    }
    parse::read_blocks(&text)
        .is_some_and(|back| back.len() == list.len() && back.iter().zip(list).all(|(a, b)| a.same(b)))
}

/// Empty paragraphs have no Markdown form unless they are list items.
fn is_blank(b: &Block) -> bool {
    let item = b.list.is_some_and(|l| l.marker != Marker::Cont);
    matches!(b.kind, Kind::Paragraph) && !item && b.cells[0].text().trim().is_empty()
}

fn separator(a: &Block, b: &Block) -> String {
    let tight = match (a.list, b.list) {
        (Some(x), Some(y)) if a.quote == b.quote => {
            let sibling = y.marker != Marker::Cont || matches!(b.kind, Kind::Code { .. });
            let ordered = |m: Marker| matches!(m, Marker::Ordered(_));
            let switched = x.depth == y.depth
                && x.marker != Marker::Cont
                && y.marker != Marker::Cont
                && ordered(x.marker) != ordered(y.marker);
            // These forms cannot follow a line of text directly.
            let fragile = y.depth > x.depth
                && (b.cells[0].text().trim().is_empty() || matches!(y.marker, Marker::Ordered(n) if n != 1));
            x.tight && y.tight && sibling && !switched && !fragile
        }
        _ => false,
    };
    if tight {
        return "\n".to_owned();
    }
    let prefix = "> ".repeat(a.quote.min(b.quote) as usize);
    format!("\n{}\n", prefix.trim_end())
}

fn blocks(list: &[&Block], bullet: char) -> String {
    let mut out = String::new();
    // Width of the marker at each list depth, used to indent nested content.
    let mut widths: Vec<usize> = Vec::new();
    let mut counters: Vec<Option<u64>> = Vec::new();
    // Neighbours on the same side share one wrapper.
    let mut open: Option<&'static str> = None;
    for (i, b) in list.iter().enumerate() {
        let side = side(b);
        if i > 0 {
            if open.is_some() && open != side {
                out.push_str(
                    "

</div>",
                );
                open = None;
            }
            out.push_str(&separator(list[i - 1], b));
            if list[i - 1].quote != b.quote {
                widths.clear();
                counters.clear();
            }
        }
        if let (Some(name), true) = (side, open.is_none()) {
            out.push_str(&format!(
                "<div align=\"{name}\">

"
            ));
            open = side;
        }
        let mut first = String::new();
        let mut rest = String::new();
        if let Some(l) = b.list {
            let depth = l.depth as usize;
            widths.resize(depth + 1, 2);
            counters.resize(depth + 1, None);
            let indent: usize = widths[..depth].iter().sum();
            if l.marker == Marker::Cont {
                first = " ".repeat(indent + widths[depth]);
                rest = first.clone();
            } else {
                let marker = match l.marker {
                    Marker::Ordered(start) => {
                        let n = counters[depth].map_or(start, |c| c + 1);
                        counters[depth] = Some(n);
                        format!("{n}. ")
                    }
                    _ => {
                        counters[depth] = None;
                        format!("{bullet} ")
                    }
                };
                widths[depth] = marker.len();
                first = format!("{}{}", " ".repeat(indent), marker);
                rest = " ".repeat(indent + marker.len());
                if let Marker::Task(done) = l.marker {
                    first.push_str(if done { "[x] " } else { "[ ] " });
                }
            }
        } else {
            widths.clear();
            counters.clear();
        }
        let quote = "> ".repeat(b.quote as usize);
        if let Some(kind) = b.alert_kind() {
            out.push_str(&format!("{quote}[!{}]\n", kind.marker()));
        }
        for (n, line) in body(b).split('\n').enumerate() {
            if n > 0 {
                out.push('\n');
            }
            let lead = if n == 0 { &first } else { &rest };
            let full = format!("{quote}{lead}{line}");
            let keep = matches!(b.kind, Kind::Code { .. } | Kind::Raw) && !line.is_empty();
            out.push_str(if keep { &full } else { full.trim_end() });
        }
    }
    if open.is_some() {
        out.push_str(
            "

</div>",
        );
    }
    out
}

/// The name of the side a block is moved to, if it is moved at all.
fn side(b: &Block) -> Option<&'static str> {
    match b.aligned() {
        Align::None => None,
        Align::Left => Some("left"),
        Align::Center => Some("center"),
        Align::Right => Some("right"),
    }
}

fn body(b: &Block) -> String {
    match &b.kind {
        Kind::Paragraph => inline(&b.cells[0], Place::Paragraph),
        Kind::Heading(n) => {
            format!("{} {}", "#".repeat(*n as usize), inline(&b.cells[0], Place::Heading))
        }
        Kind::Rule => "---".to_owned(),
        Kind::Raw => b.cells[0].text(),
        Kind::Image { url, title, width } => match width {
            Some(w) => html_picture(&b.cells[0].text(), url, title, *w),
            None => image(&b.cells[0].text(), url, title),
        },
        Kind::Code { lang } => {
            let text = b.cells[0].text();
            let longest = longest_run(&text, '`');
            let fence = "`".repeat(longest.max(2) + 1);
            if lang.contains('`') {
                let tildes = "~".repeat(longest_run(&text, '~').max(2) + 1);
                return format!("{tildes}{lang}\n{text}\n{tildes}");
            }
            if text.is_empty() {
                return format!("{fence}{lang}\n{fence}");
            }
            format!("{fence}{lang}\n{text}\n{fence}")
        }
        Kind::Table { aligns } => table(b, aligns),
    }
}

fn table(b: &Block, aligns: &[Align]) -> String {
    let cols = aligns.len().max(1);
    let cells: Vec<String> = b.cells.iter().map(|c| inline(c, Place::Cell).replace('|', "\\|")).collect();
    let mut widths = vec![3; cols];
    for (i, c) in cells.iter().enumerate() {
        widths[i % cols] = widths[i % cols].max(c.chars().count());
    }
    let mut out = String::new();
    for (r, row) in cells.chunks(cols).enumerate() {
        if r > 0 {
            out.push('\n');
        }
        out.push('|');
        for (c, cell) in row.iter().enumerate() {
            let pad = widths[c] - cell.chars().count();
            out.push_str(&format!(" {cell}{} |", " ".repeat(pad)));
        }
        if r == 0 {
            out.push_str("\n|");
            for (c, a) in aligns.iter().enumerate() {
                let w = widths[c];
                let bar = match a {
                    Align::None => "-".repeat(w),
                    Align::Left => format!(":{}", "-".repeat(w - 1)),
                    Align::Right => format!("{}:", "-".repeat(w - 1)),
                    Align::Center => format!(":{}:", "-".repeat(w - 2)),
                };
                out.push_str(&format!(" {bar} |"));
            }
        }
    }
    out
}

fn longest_run(text: &str, c: char) -> usize {
    text.split(|x| x != c).map(str::len).max().unwrap_or(0)
}

fn attribute(text: &str) -> String {
    text.replace('&', "&amp;").replace('"', "&quot;").replace('<', "&lt;").replace('>', "&gt;").replace('\n', " ")
}

/// A picture with a width has to be an HTML tag, since Markdown has no way to give a width.
fn html_picture(alt: &str, url: &str, title: &str, width: u32) -> String {
    let title = if title.is_empty() { String::new() } else { format!(" title=\"{}\"", attribute(title)) };
    format!("<img src=\"{}\" width=\"{width}\" alt=\"{}\"{title}>", attribute(url), attribute(alt))
}

pub(crate) fn image(alt: &str, url: &str, title: &str) -> String {
    format!("![{}]({})", escape(alt, None, None, true, false), target(url, title))
}

fn target(url: &str, title: &str) -> String {
    let plain = !url.is_empty() && !url.contains(|c: char| c.is_whitespace() || "()<>\\".contains(c));
    let mut out = if plain {
        url.to_owned()
    } else {
        let safe = url.replace('\\', "\\\\").replace('<', "\\<").replace('>', "\\>").replace('\n', "%0A");
        format!("<{safe}>")
    };
    if !title.is_empty() {
        out.push_str(&format!(" \"{}\"", title.replace('\\', "\\\\").replace('"', "\\\"")));
    }
    out
}

#[derive(Clone, Copy, PartialEq)]
enum Place {
    Paragraph,
    Heading,
    Cell,
}

#[derive(Clone, PartialEq)]
enum Tag {
    Link(Link),
    Strike,
    Bold,
    Italic,
}

fn tags(style: &Style) -> Vec<Tag> {
    let mut out = Vec::new();
    if let Some(l) = &style.link {
        out.push(Tag::Link(l.clone()));
    }
    if style.strike {
        out.push(Tag::Strike);
    }
    if style.bold {
        out.push(Tag::Bold);
    }
    if style.italic {
        out.push(Tag::Italic);
    }
    out
}

/// Moves edge whitespace out of emphasis, where Markdown would not accept it.
fn tidy(text: &RichText) -> RichText {
    let chars: Vec<(char, Style)> =
        text.runs.iter().flat_map(|r| r.text.chars().map(|c| (c, r.style.clone()))).collect();
    let mut chars = chars;
    for mark in [Mark::Bold, Mark::Italic, Mark::Strike] {
        for forward in [true, false] {
            let order: Vec<usize> = if forward { (0..chars.len()).collect() } else { (0..chars.len()).rev().collect() };
            let mut inside = false;
            for i in order {
                let on = chars[i].1.has(mark);
                if on && !inside && chars[i].0.is_whitespace() && !chars[i].1.code {
                    chars[i].1.set(mark, false);
                } else {
                    inside = on;
                }
            }
        }
    }
    let mut out = RichText::default();
    for (c, s) in chars {
        out.push(c.encode_utf8(&mut [0; 4]), s);
    }
    out
}

fn punct(c: char) -> bool {
    !c.is_alphanumeric() && !c.is_whitespace()
}

struct Writer {
    out: String,
    stack: Vec<(Tag, &'static str)>,
    /// Set when an emphasis delimiter was just closed.
    closed: bool,
    strict: bool,
    coded: bool,
}

/// Writes inline text, checking that it reads back the same. Adjacent styles can be
/// ambiguous in Markdown, so a stricter spelling is tried before any style is given up.
fn inline(text: &RichText, place: Place) -> String {
    let pretty = spell(text, place, false);
    let simple = text
        .runs
        .iter()
        .all(|r| r.style == Style::default() && r.text.chars().all(|c| c.is_alphanumeric() || " ,".contains(c)));
    if simple {
        return pretty;
    }
    let want = flatten(text);
    let strict = spell(text, place, true);
    let bare = RichText::plain(text.text());
    // Entities also work where a backslash would be taken into a bare web address.
    let coded = |t: &RichText| spell_with(t, place, true, true);
    let tries = [pretty, strict, coded(text), spell(&bare, place, false), spell(&bare, place, true), coded(&bare)];
    let mut fallback = None;
    for t in &tries {
        let got = read_inline(text, t, place);
        if got.as_ref() == Some(&want) {
            return t.clone();
        }
        let same_text = got.is_some_and(|g| g.iter().map(|x| x.0).eq(want.iter().map(|x| x.0)));
        if same_text && fallback.is_none() {
            fallback = Some(t.clone());
        }
    }
    fallback.unwrap_or_else(|| tries[0].clone())
}

/// Characters with their styles, ignoring differences in white space.
fn flatten(text: &RichText) -> Vec<(char, Style)> {
    let mut out: Vec<(char, Style)> = Vec::new();
    for run in &text.runs {
        for c in run.text.chars() {
            if !c.is_whitespace() {
                out.push((c, run.style.clone()));
            } else if out.last().is_some_and(|l| l.0 != ' ') {
                out.push((' ', Style::default()));
            }
        }
    }
    if out.last().is_some_and(|l| l.0 == ' ') {
        out.pop();
    }
    out
}

fn read_inline(text: &RichText, markdown: &str, place: Place) -> Option<Vec<(char, Style)>> {
    let mut source = markdown.to_owned();
    if place == Place::Heading {
        source = format!("# {source}");
    }
    for run in text.runs.iter().filter(|r| r.style.raw && r.text.starts_with("[^")) {
        source.push_str(&format!("\n\n{}: x", run.text));
    }
    let blocks = parse::read_blocks(&source)?;
    match &blocks[..] {
        [] => Some(Vec::new()),
        [b] if matches!(b.kind, Kind::Paragraph | Kind::Heading(_)) && b.list.is_none() && b.quote == 0 => {
            Some(flatten(&b.cells[0]))
        }
        // A picture alone in a table cell or a heading is read as a picture block. Inside the
        // cell it is the same raw run as it would be among other text.
        [b] if place != Place::Paragraph && b.list.is_none() && b.quote == 0 => match &b.kind {
            Kind::Image { url, title, width: None } => {
                let text = image(&b.cells[0].text(), url, title);
                Some(text.chars().map(|c| (c, Style { raw: true, ..Style::default() })).collect())
            }
            _ => None,
        },
        _ => None,
    }
}

/// The strict form replaces letters at style boundaries with entities, which Markdown
/// treats as punctuation, so that every delimiter can open and close.
fn spell(text: &RichText, place: Place, strict: bool) -> String {
    spell_with(text, place, strict, false)
}

fn spell_with(text: &RichText, place: Place, strict: bool, coded: bool) -> String {
    let mut text = tidy(text);
    // Outer whitespace is not significant in any block.
    let plain = text.text();
    let n = text.len();
    let lead = plain.chars().take_while(|c| c.is_whitespace()).count();
    let tail = plain.chars().rev().take_while(|c| c.is_whitespace()).count();
    text = text.slice(lead.min(n)..n.saturating_sub(tail).max(lead.min(n)));

    let runs = &text.runs;
    let mut w = Writer { out: String::new(), stack: Vec::new(), closed: false, strict, coded };
    for (i, run) in runs.iter().enumerate() {
        let want = tags(&run.style);
        let prev = if i > 0 { runs[i - 1].text.chars().last() } else { None };
        let next = run.text.chars().next();
        w.closed = false;
        close_to(&mut w, &want);
        for tag in want {
            if w.stack.iter().any(|(t, _)| *t == tag) {
                continue;
            }
            open(&mut w, tag, prev, next, &runs[i..]);
        }
        let after = runs.get(i + 1).and_then(|r| r.text.chars().next());
        emit(&mut w, run, place, prev, after);
    }
    close_to(&mut w, &[]);
    w.out
}

fn close_to(w: &mut Writer, want: &[Tag]) {
    while let Some(bad) = w.stack.iter().position(|(t, _)| !want.contains(t)) {
        // Everything above the first unwanted tag is closed, then reopened by the caller.
        while w.stack.len() > bad {
            let Some((tag, delim)) = w.stack.pop() else { break };
            match tag {
                Tag::Link(l) => w.out.push_str(&format!("]({})", target(&l.url, &l.title))),
                _ => {
                    w.out.push_str(delim);
                    w.closed = true;
                }
            }
        }
    }
}

fn open(w: &mut Writer, tag: Tag, prev: Option<char>, next: Option<char>, rest: &[Run]) {
    let delim = match &tag {
        Tag::Link(_) => "[",
        Tag::Strike => "~~",
        Tag::Bold => "**",
        Tag::Italic => {
            // Underscores avoid ambiguity next to bold, but only work at word edges.
            let mut end = 0;
            while end < rest.len() && rest[end].style.italic {
                end += 1;
            }
            let after = rest.get(end).and_then(|r| r.text.chars().next());
            let edge = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
            if w.strict || (edge(prev) && edge(after)) { "_" } else { "*" }
        }
    };
    if delim != "[" && (w.strict || next.is_some_and(punct)) && prev.is_some_and(char::is_alphanumeric) {
        encode_last(w);
    }
    w.out.push_str(delim);
    w.stack.push((tag, delim));
}

/// Replaces a trailing letter with an entity.
fn encode_last(w: &mut Writer) {
    if !w.out.ends_with(char::is_alphanumeric) {
        return;
    }
    if let Some(c) = w.out.pop() {
        let slashes = w.out.chars().rev().take_while(|c| *c == '\\').count();
        if slashes % 2 == 1 {
            w.out.push('\\');
        }
        w.out.push_str(&format!("&#{};", c as u32));
    }
}

fn emit(w: &mut Writer, run: &Run, place: Place, prev: Option<char>, next: Option<char>) {
    let closed = std::mem::take(&mut w.closed);
    if run.style.raw {
        w.out.push_str(&run.text);
        return;
    }
    if run.style.code {
        let flat = run.text.replace('\n', " ");
        let fence = "`".repeat(longest_free(&flat));
        let pad = flat.starts_with('`')
            || flat.ends_with('`')
            || (flat.starts_with(' ') && flat.ends_with(' ') && !flat.trim().is_empty());
        let pad = if pad { " " } else { "" };
        w.out.push_str(&format!("{fence}{pad}{flat}{pad}{fence}"));
        return;
    }
    let mut text = run.text.clone();
    let mut start = w.out.is_empty();
    if (closed && prev.is_some_and(punct) || w.strict && prev.is_some())
        && let Some(c) = text.chars().next().filter(|c| c.is_alphanumeric())
    {
        // An entity counts as punctuation, which lets the delimiter before it close.
        w.out.push_str(&format!("&#{};", c as u32));
        text.remove(0);
    }
    let escaped = escape(&text, prev.or(w.strict.then_some(' ')), next, w.strict, w.coded);
    for (i, line) in escaped.split('\n').enumerate() {
        if i > 0 {
            match place {
                Place::Paragraph => w.out.push_str("\\\n"),
                Place::Heading => w.out.push(' '),
                Place::Cell => w.out.push_str("<br>"),
            }
            start = true;
        }
        if start && place == Place::Paragraph {
            w.out.push_str(&guard(line));
        } else {
            w.out.push_str(line);
        }
        start = false;
    }
    if w.strict && next.is_some() {
        encode_last(w);
    }
    if place == Place::Heading && next.is_none() && w.out.ends_with('#') {
        w.out.pop();
        w.out.push_str("\\#");
    }
}

fn longest_free(text: &str) -> usize {
    let runs: Vec<usize> = text.split(|c| c != '`').map(str::len).filter(|n| *n > 0).collect();
    (1..).find(|n| !runs.contains(n)).unwrap_or(1)
}

/// Escapes a line start that would otherwise read as block syntax.
fn guard(line: &str) -> String {
    let t = line.trim_start();
    let digits = t.chars().take_while(char::is_ascii_digit).count();
    if digits > 0 && t[digits..].starts_with(['.', ')']) {
        return format!("{}\\{}", &t[..digits], &t[digits..]);
    }
    if t.starts_with(['#', '>', '-', '+', '=', '|', ':']) {
        return format!("\\{t}");
    }
    t.to_owned()
}

fn escape(text: &str, prev: Option<char>, next: Option<char>, strict: bool, coded: bool) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    for (i, &c) in chars.iter().enumerate() {
        let before = if i > 0 { Some(chars[i - 1]) } else { prev };
        let after = chars.get(i + 1).copied().or(next);
        let need = match c {
            '\\' => after.is_none_or(|a| a.is_ascii_punctuation() || a == '\n'),
            '*' | '`' | '[' | ']' | '~' => true,
            '_' => strict || !(before.is_some_and(char::is_alphanumeric) && after.is_some_and(char::is_alphanumeric)),
            '<' => after.is_some_and(|a| a.is_alphanumeric() || "/!?".contains(a)),
            '&' => after.is_some_and(|a| a.is_alphanumeric() || a == '#'),
            ':' | '@' | '.' => coded,
            '!' => i + 1 == chars.len() && next.is_some(),
            _ => false,
        };
        if need && coded {
            out.push_str(&format!("&#{};", c as u32));
            continue;
        }
        if need {
            out.push('\\');
        }
        out.push(c);
    }
    out
}
