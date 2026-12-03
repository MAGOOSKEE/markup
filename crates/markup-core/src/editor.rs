//! Editing state: selection, undo history and every editing command.

use crate::doc::*;
use crate::parse::parse;
use crate::rich::*;
use crate::write;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Pos {
    pub block: usize,
    pub cell: usize,
    pub off: usize,
}

impl Pos {
    pub fn new(block: usize, cell: usize, off: usize) -> Self {
        Self { block, cell, off }
    }
}

/// Every formatting action, shared by menus, toolbar and shortcuts.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Toggle(Mark),
    ClearFormatting,
    Paragraph,
    Heading(u8),
    Code,
    Bullets,
    Numbers,
    Tasks,
    Quote,
    Indent,
    Outdent,
    Rule,
    Table {
        rows: usize,
        cols: usize,
    },
    Image {
        url: String,
        alt: String,
    },
    Link(Option<String>),
    RowAbove,
    RowBelow,
    DeleteRow,
    ColumnLeft,
    ColumnRight,
    DeleteColumn,
    AlignColumn(Align),
    DeleteTable,
    /// Moves paragraphs, headings and pictures to a side. `Align::Left` is the default side.
    AlignBlock(Align),
}

#[derive(Clone)]
struct Snapshot {
    doc: Document,
    anchor: Pos,
    head: Pos,
}

pub struct Editor {
    pub doc: Document,
    pub anchor: Pos,
    pub head: Pos,
    /// Style set with no selection, applied to the next typed text.
    pub pending: Option<Style>,
    /// Increases with every change, including undo and redo.
    pub revision: u64,
    /// Whether typing Markdown, such as `## ` or `**bold**`, turns into formatting.
    pub autoformat: bool,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    saved: Document,
    typing_at: Option<Pos>,
    clip: Option<(String, Vec<Block>)>,
}

const UNDO_LIMIT: usize = 500;

impl Default for Editor {
    fn default() -> Self {
        Self::new(Document::empty())
    }
}

impl Editor {
    pub fn new(doc: Document) -> Self {
        let saved = doc.clone();
        Self {
            doc,
            anchor: Pos::default(),
            head: Pos::default(),
            pending: None,
            revision: 0,
            autoformat: true,
            undo: Vec::new(),
            redo: Vec::new(),
            saved,
            typing_at: None,
            clip: None,
        }
    }

    pub fn from_markdown(text: &str) -> Self {
        Self::new(parse(text))
    }

    pub fn markdown(&self) -> String {
        write::to_markdown(&self.doc)
    }

    pub fn is_dirty(&self) -> bool {
        if !Arc::ptr_eq(&self.doc.chunks, &self.saved.chunks) {
            return self.markdown() != write::to_markdown(&self.saved);
        }
        self.doc.blocks.len() != self.saved.blocks.len()
            || self.doc.blocks.iter().zip(&self.saved.blocks).any(|(a, b)| !Arc::ptr_eq(a, b) && !a.same(b))
    }

    pub fn mark_saved(&mut self) {
        self.saved = self.doc.clone();
    }

    /// Replaces everything, as one undoable step.
    pub fn set_markdown(&mut self, text: &str) {
        self.begin();
        self.doc = parse(text);
        self.collapse(Pos::default());
        self.touch();
    }

    // Selection

    pub fn range(&self) -> (Pos, Pos) {
        if self.anchor <= self.head { (self.anchor, self.head) } else { (self.head, self.anchor) }
    }

    pub fn has_selection(&self) -> bool {
        self.anchor != self.head
    }

    pub fn collapse(&mut self, pos: Pos) {
        self.select(pos, pos);
    }

    pub fn select(&mut self, anchor: Pos, head: Pos) {
        self.anchor = self.clamp(anchor);
        self.head = self.clamp(head);
        self.pending = None;
    }

    pub fn move_head(&mut self, pos: Pos, extend: bool) {
        self.typing_at = None;
        let anchor = if extend { self.anchor } else { pos };
        self.select(anchor, pos);
    }

    pub fn select_all(&mut self) {
        self.select(Pos::default(), self.end_pos());
    }

    pub fn end_pos(&self) -> Pos {
        let block = self.doc.blocks.len() - 1;
        let cell = self.doc.blocks[block].cells.len() - 1;
        Pos::new(block, cell, self.cell_len(block, cell))
    }

    pub fn cell_len(&self, block: usize, cell: usize) -> usize {
        let b = &self.doc.blocks[block];
        if b.is_void() { 0 } else { b.cells[cell].len() }
    }

    pub fn clamp(&self, p: Pos) -> Pos {
        if p.block >= self.doc.blocks.len() {
            return self.end_pos();
        }
        let cell = p.cell.min(self.doc.blocks[p.block].cells.len() - 1);
        Pos::new(p.block, cell, p.off.min(self.cell_len(p.block, cell)))
    }

    pub fn next_pos(&self, p: Pos) -> Pos {
        if p.off < self.cell_len(p.block, p.cell) {
            return Pos { off: p.off + 1, ..p };
        }
        if p.cell + 1 < self.doc.blocks[p.block].cells.len() {
            return Pos::new(p.block, p.cell + 1, 0);
        }
        if p.block + 1 < self.doc.blocks.len() { Pos::new(p.block + 1, 0, 0) } else { p }
    }

    pub fn prev_pos(&self, p: Pos) -> Pos {
        if p.off > 0 {
            return Pos { off: p.off - 1, ..p };
        }
        if p.cell > 0 {
            return Pos::new(p.block, p.cell - 1, self.cell_len(p.block, p.cell - 1));
        }
        if p.block == 0 {
            return p;
        }
        let cell = self.doc.blocks[p.block - 1].cells.len() - 1;
        Pos::new(p.block - 1, cell, self.cell_len(p.block - 1, cell))
    }

    fn char_at(&self, p: Pos) -> Option<char> {
        self.doc.blocks[p.block].cells[p.cell].text().chars().nth(p.off)
    }

    pub fn word_right(&self, p: Pos) -> Pos {
        let mut q = self.next_pos(p);
        let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
        if (q.block, q.cell) != (p.block, p.cell) {
            return q;
        }
        let end = self.cell_len(p.block, p.cell);
        q = p;
        while q.off < end && !word(self.char_at(q)) {
            q.off += 1;
        }
        while q.off < end && word(self.char_at(q)) {
            q.off += 1;
        }
        q
    }

    pub fn word_left(&self, p: Pos) -> Pos {
        if p.off == 0 {
            return self.prev_pos(p);
        }
        let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
        let mut q = p;
        let before = |q: Pos| self.char_at(Pos { off: q.off - 1, ..q });
        while q.off > 0 && !word(before(q)) {
            q.off -= 1;
        }
        while q.off > 0 && word(before(q)) {
            q.off -= 1;
        }
        q
    }

    pub fn select_word(&mut self, p: Pos) {
        let chars: Vec<char> = self.doc.blocks[p.block].cells[p.cell].text().chars().collect();
        let word = |c: &char| c.is_alphanumeric() || *c == '_' || *c == '\'';
        let mut a = p.off.min(chars.len());
        let mut b = a;
        while a > 0 && word(&chars[a - 1]) {
            a -= 1;
        }
        while b < chars.len() && word(&chars[b]) {
            b += 1;
        }
        self.select(Pos { off: a, ..p }, Pos { off: b, ..p });
    }

    pub fn select_cell(&mut self, p: Pos) {
        self.select(Pos { off: 0, ..p }, Pos { off: self.cell_len(p.block, p.cell), ..p });
    }

    /// Selected offsets per cell, for painting and for style changes.
    pub fn selected_cells(&self) -> Vec<(usize, usize, std::ops::Range<usize>)> {
        let (a, b) = self.range();
        let mut out = Vec::new();
        for block in a.block..=b.block {
            for cell in 0..self.doc.blocks[block].cells.len() {
                let here = (block, cell);
                if here < (a.block, a.cell) || here > (b.block, b.cell) {
                    continue;
                }
                let from = if here == (a.block, a.cell) { a.off } else { 0 };
                let to = if here == (b.block, b.cell) { b.off } else { self.cell_len(block, cell) };
                out.push((block, cell, from..to));
            }
        }
        out
    }

    // History

    fn snapshot(&self) -> Snapshot {
        Snapshot { doc: self.doc.clone(), anchor: self.anchor, head: self.head }
    }

    fn begin(&mut self) {
        self.undo.push(self.snapshot());
        if self.undo.len() > UNDO_LIMIT {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.typing_at = None;
    }

    fn touch(&mut self) {
        self.revision += 1;
        if self.doc.blocks.is_empty() {
            self.doc.blocks.push(Arc::new(Block::paragraph()));
        }
        self.anchor = self.clamp(self.anchor);
        self.head = self.clamp(self.head);
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        let Some(s) = self.undo.pop() else { return false };
        self.redo.push(self.snapshot());
        self.restore(s);
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(s) = self.redo.pop() else { return false };
        self.undo.push(self.snapshot());
        self.restore(s);
        true
    }

    fn restore(&mut self, s: Snapshot) {
        self.doc = s.doc;
        self.anchor = s.anchor;
        self.head = s.head;
        self.pending = None;
        self.typing_at = None;
        self.touch();
    }

    fn edit(&mut self, block: usize) -> &mut Block {
        Arc::make_mut(&mut self.doc.blocks[block])
    }

    fn insert_block(&mut self, at: usize, block: Block) {
        self.doc.blocks.insert(at, Arc::new(block));
    }

    // Text input

    pub fn insert_text(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        let selecting = self.has_selection();
        let pending = self.pending.take();
        let joined = !selecting && pending.is_none() && self.typing_at == Some(self.head) && text != " ";
        if !joined {
            self.begin();
        }
        if selecting {
            self.delete_range();
        }
        if self.doc.blocks[self.head.block].is_void() {
            self.paragraph_after(self.head.block);
        }
        let Pos { block, cell, off } = self.head;
        let literal = self.doc.blocks[block].is_literal();
        let text = if literal { text.to_owned() } else { text.replace('\n', " ") };
        let style = if literal {
            Style::default()
        } else {
            pending.clone().unwrap_or_else(|| self.doc.blocks[block].cells[cell].style_before(off))
        };
        self.edit(block).cells[cell].insert(off, &text, style.clone());
        let n = text.chars().count();
        self.collapse(Pos { off: off + n, ..self.head });
        self.touch();
        if self.autoformat && !literal && n == 1 && !style.code {
            self.autoformat(text.chars().next().unwrap_or(' '));
        }
        self.typing_at = Some(self.head);
    }

    /// Converts Markdown typed by hand into formatting. Undo restores the typed text.
    fn autoformat(&mut self, typed: char) {
        let Pos { block, cell, off } = self.head;
        let b = &self.doc.blocks[block];
        let text: Vec<char> = b.cells[cell].text().chars().collect();
        if typed == ' ' && b.kind == Kind::Paragraph {
            let head: String = text[..off - 1].iter().collect();
            if self.autoformat_block(&head) {
                return;
            }
        }
        if !"*_`~)".contains(typed) {
            return;
        }
        let upto = &text[..off];
        let find = |delim: &[char]| -> Option<usize> {
            let n = delim.len();
            let end = off.checked_sub(n)?;
            if upto[end..] != *delim || end == 0 || upto[end - 1].is_whitespace() || upto[end - 1] == delim[0] {
                return None;
            }
            let start = (0..end.checked_sub(n)?).rev().find(|&i| upto[i..i + n] == *delim)?;
            let inner = start + n;
            let clear = start == 0 || !(upto[start - 1] == delim[0] || upto[start - 1].is_alphanumeric());
            (inner < end && !upto[inner].is_whitespace() && clear).then_some(start)
        };
        let table: [(&[char], Mark); 5] = [
            (&['*', '*'], Mark::Bold),
            (&['~', '~'], Mark::Strike),
            (&['`'], Mark::Code),
            (&['*'], Mark::Italic),
            (&['_'], Mark::Italic),
        ];
        for (delim, mark) in table {
            let Some(start) = find(delim) else { continue };
            let n = delim.len();
            let runs = &self.doc.blocks[block].cells[cell];
            if !runs.all(start..off, |s| !s.code && !s.raw) {
                return;
            }
            let after = runs.style_before(start);
            self.begin();
            let target = &mut self.edit(block).cells[cell];
            target.remove(off - n..off);
            target.remove(start..start + n);
            target.apply(start..off - 2 * n, |s| s.set(mark, true));
            self.collapse(Pos::new(block, cell, off - 2 * n));
            self.pending = Some(after);
            self.touch();
            return;
        }
        if typed == ')' {
            let s: String = upto.iter().collect();
            let Some(mid) = s.rfind("](") else { return };
            let Some(open) = s[..mid].rfind('[') else { return };
            let label = s[open + 1..mid].to_owned();
            let url = s[mid + 2..s.len() - 1].to_owned();
            if label.is_empty() || url.is_empty() || url.contains(' ') {
                return;
            }
            let start = s[..open].chars().count();
            let is_image = start > 0 && upto[start - 1] == '!';
            if is_image {
                return;
            }
            self.begin();
            let end = start + label.chars().count();
            let target = &mut self.edit(block).cells[cell];
            target.remove(start..off);
            let style = Style { link: Some(Link { url, title: String::new() }), ..Style::default() };
            target.insert(start, &label, style);
            self.collapse(Pos::new(block, cell, end));
            self.pending = Some(Style::default());
            self.touch();
        }
    }

    fn autoformat_block(&mut self, head: &str) -> bool {
        let Pos { block, .. } = self.head;
        let in_list = self.doc.blocks[block].list;
        let skip = head.chars().count() + 1;
        let hashes = head.chars().take_while(|c| *c == '#').count();
        let digits = head.strip_suffix(['.', ')']).and_then(|d| d.parse::<u64>().ok());
        enum Act {
            Heading(u8),
            List(Marker),
            Quote,
        }
        let act = match head {
            "-" | "*" | "+" if in_list.is_none() => Act::List(Marker::Bullet),
            "[]" | "[ ]" => Act::List(Marker::Task(false)),
            "[x]" | "[X]" => Act::List(Marker::Task(true)),
            ">" if in_list.is_none() => Act::Quote,
            _ if hashes > 0 && hashes <= 6 && hashes == head.len() && in_list.is_none() => Act::Heading(hashes as u8),
            _ if digits.is_some() && in_list.is_none() => Act::List(Marker::Ordered(digits.unwrap_or(1))),
            _ => return false,
        };
        self.begin();
        let b = self.edit(block);
        b.cells[0].remove(0..skip);
        match act {
            Act::Heading(n) => b.kind = Kind::Heading(n),
            Act::Quote => {
                b.quote += 1;
                b.align = Align::None;
            }
            Act::List(marker) => {
                b.align = Align::None;
                let depth = in_list.map_or(0, |l| l.depth);
                b.list = Some(ListAttr { depth, marker, tight: true });
            }
        }
        self.collapse(Pos::new(block, 0, 0));
        self.touch();
        true
    }

    pub fn line_break(&mut self) {
        self.begin();
        self.delete_range();
        let Pos { block, cell, off } = self.head;
        if self.doc.blocks[block].is_void() || matches!(self.doc.blocks[block].kind, Kind::Heading(_)) {
            self.split();
        } else {
            self.edit(block).cells[cell].insert(off, "\n", Style::default());
            self.collapse(Pos::new(block, cell, off + 1));
        }
        self.touch();
    }

    pub fn enter(&mut self) {
        self.begin();
        self.delete_range();
        self.split();
        self.touch();
    }

    /// Leaves the current block, adding a paragraph after it.
    pub fn exit_block(&mut self) {
        self.begin();
        self.paragraph_after(self.head.block);
        self.touch();
    }

    fn paragraph_after(&mut self, block: usize) {
        let mut p = Block::paragraph();
        let here = &self.doc.blocks[block];
        p.quote = here.quote;
        p.origin = here.origin;
        self.insert_block(block + 1, p);
        self.collapse(Pos::new(block + 1, 0, 0));
    }

    fn split(&mut self) {
        let Pos { block, cell, off } = self.head;
        let b = self.doc.blocks[block].clone();
        let text = b.cells[cell].text();
        if b.is_void() {
            return self.paragraph_after(block);
        }
        if let Kind::Table { .. } = b.kind {
            let cols = b.columns();
            if cell + cols < b.cells.len() {
                return self.collapse(Pos::new(block, cell + cols, 0));
            }
            return self.paragraph_after(block);
        }
        if b.is_literal() {
            let n = b.cells[0].len();
            let code = matches!(b.kind, Kind::Code { .. });
            if code && off == n && text.ends_with('\n') {
                self.edit(block).cells[0].remove(n - 1..n);
                return self.paragraph_after(block);
            }
            let line = text.chars().take(off).collect::<String>();
            let line = line.rsplit('\n').next().unwrap_or("");
            let indent: String = line.chars().take_while(|c| *c == ' ' || *c == '\t').collect();
            let piece = format!("\n{indent}");
            self.edit(block).cells[0].insert(off, &piece, Style::default());
            return self.collapse(Pos::new(block, 0, off + piece.chars().count()));
        }
        if b.kind == Kind::Paragraph {
            if let Some(lang) = text.strip_prefix("```").filter(|l| !l.contains('`')) {
                let lang = lang.trim().to_owned();
                let e = self.edit(block);
                e.kind = Kind::Code { lang };
                e.cells = vec![RichText::default()];
                return self.collapse(Pos::new(block, 0, 0));
            }
            if matches!(text.as_str(), "---" | "***" | "___") && b.list.is_none() {
                let e = self.edit(block);
                e.kind = Kind::Rule;
                e.cells = vec![RichText::default()];
                return self.paragraph_after(block);
            }
            if text.is_empty() {
                if let Some(l) = b.list {
                    let e = self.edit(block);
                    e.list = (l.depth > 0).then(|| ListAttr { depth: l.depth - 1, ..l });
                    return;
                }
                if b.quote > 0 {
                    self.edit(block).quote -= 1;
                    return;
                }
            }
        }
        let n = b.cells[0].len();
        let mut tail = (*b).clone();
        // The box of an alert belongs to the block that starts it.
        tail.alert = None;
        tail.cells = vec![b.cells[0].slice(off..n)];
        if off == n && matches!(b.kind, Kind::Heading(_)) {
            tail.kind = Kind::Paragraph;
        }
        if let Some(l) = &mut tail.list
            && let Marker::Task(_) = l.marker
        {
            l.marker = Marker::Task(false);
        }
        self.edit(block).cells[0].remove(off..n);
        self.insert_block(block + 1, tail);
        self.collapse(Pos::new(block + 1, 0, 0));
    }

    // Deleting

    pub fn backspace(&mut self, word: bool) {
        if self.has_selection() {
            self.begin();
            self.delete_range();
            return self.touch();
        }
        let p = self.head;
        let b = self.doc.blocks[p.block].clone();
        self.begin();
        if b.is_void() {
            self.doc.blocks[p.block] = Arc::new(Block { quote: b.quote, origin: b.origin, ..Block::paragraph() });
        } else if p.off > 0 {
            let from = if word { self.word_left(p) } else { self.prev_pos(p) };
            self.edit(p.block).cells[p.cell].remove(from.off..p.off);
            self.collapse(from);
        } else if let Kind::Table { .. } = b.kind {
            if p.cell > 0 {
                self.collapse(self.prev_pos(p));
            }
        } else if let Some(l) = b.list.filter(|_| b.kind == Kind::Paragraph) {
            let e = self.edit(p.block);
            e.list = match l.marker {
                Marker::Cont => None,
                _ if l.depth > 0 => Some(ListAttr { depth: l.depth - 1, ..l }),
                _ => None,
            };
        } else if matches!(b.kind, Kind::Heading(_) | Kind::Code { .. } | Kind::Raw) && (p.block == 0 || b.is_literal())
        {
            if !b.is_literal() || b.cells[0].is_empty() {
                self.edit(p.block).kind = Kind::Paragraph;
            }
        } else if b.quote > 0 && (p.block == 0 || self.doc.blocks[p.block - 1].quote < b.quote) {
            self.edit(p.block).quote -= 1;
        } else if p.block > 0 {
            let prev = self.doc.blocks[p.block - 1].clone();
            if prev.is_void() {
                self.doc.blocks.remove(p.block - 1);
                self.collapse(Pos::new(p.block - 1, 0, 0));
            } else if matches!(prev.kind, Kind::Table { .. }) || prev.is_literal() {
                let end = self.prev_pos(p);
                if b.cells[0].is_empty() {
                    self.doc.blocks.remove(p.block);
                }
                self.collapse(end);
            } else if prev.cells[0].is_empty() && prev.list.is_none() {
                self.doc.blocks.remove(p.block - 1);
                self.collapse(Pos::new(p.block - 1, 0, 0));
            } else {
                let at = self.prev_pos(p);
                self.delete_between(at, p);
            }
        }
        self.touch();
    }

    pub fn delete_forward(&mut self, word: bool) {
        self.begin();
        if self.has_selection() {
            self.delete_range();
            return self.touch();
        }
        let p = self.head;
        let next = if word { self.word_right(p) } else { self.next_pos(p) };
        let b = self.doc.blocks[p.block].clone();
        if b.is_void() {
            self.doc.blocks.remove(p.block);
        } else if next.block == p.block {
            if next.cell == p.cell {
                self.edit(p.block).cells[p.cell].remove(p.off..next.off);
            }
        } else {
            let after = self.doc.blocks[next.block].clone();
            if after.is_void() || (after.cells.len() == 1 && after.cells[0].is_empty()) {
                self.doc.blocks.remove(next.block);
            } else if !after.is_literal() && !matches!(after.kind, Kind::Table { .. }) && !b.is_literal() {
                self.delete_between(p, next);
            }
        }
        self.touch();
    }

    fn delete_range(&mut self) {
        if self.has_selection() {
            let (a, b) = self.range();
            self.delete_between(a, b);
        }
    }

    fn delete_between(&mut self, a: Pos, b: Pos) {
        if a.block == b.block {
            if a.cell == b.cell {
                self.edit(a.block).cells[a.cell].remove(a.off..b.off);
            } else {
                self.select(a, b);
                for (block, cell, r) in self.selected_cells() {
                    self.edit(block).cells[cell].remove(r);
                }
            }
            return self.collapse(a);
        }
        let first = self.doc.blocks[a.block].clone();
        let last = self.doc.blocks[b.block].clone();
        let table = |x: &Block| matches!(x.kind, Kind::Table { .. });
        let whole_first = (a.cell, a.off) == (0, 0);
        let last_cell = last.cells.len() - 1;
        let whole_last = b.cell == last_cell && b.off == self.cell_len(b.block, last_cell);
        let keep_tail = !(table(&last) || last.is_void());
        if !table(&first) && !first.is_void() {
            let n = first.cells[0].len();
            let tail = last.cells[0].slice(b.off.min(last.cells[0].len())..last.cells[0].len());
            let mix = first.is_literal() || !last.is_literal();
            let tail = if keep_tail && !mix || first.is_literal() { RichText::plain(tail.text()) } else { tail };
            let e = self.edit(a.block);
            e.cells[0].remove(a.off..n);
            if keep_tail {
                e.cells[0].append(&tail);
            }
            let end = if table(&last) && !whole_last {
                let l = self.edit(b.block);
                l.cells[..b.cell].fill(RichText::default());
                l.cells[b.cell].remove(0..b.off);
                b.block
            } else {
                b.block + 1
            };
            self.doc.blocks.drain(a.block + 1..end);
            return self.collapse(a);
        }
        // The selection starts in a table or a void block.
        let mut start = a.block;
        if table(&first) && !whole_first {
            let e = self.edit(a.block);
            e.cells[a.cell].remove(a.off..first.cells[a.cell].len());
            e.cells[a.cell + 1..].fill(RichText::default());
            start += 1;
        }
        let mut end = b.block;
        if table(&last) && !whole_last {
            let e = self.edit(b.block);
            e.cells[..b.cell].fill(RichText::default());
            e.cells[b.cell].remove(0..b.off);
        } else if keep_tail {
            self.edit(b.block).cells[0].remove(0..b.off);
        } else {
            end += 1;
        }
        self.doc.blocks.drain(start..end);
        if self.doc.blocks.is_empty() {
            self.insert_block(0, Block::paragraph());
        }
        self.collapse(if start > a.block { a } else { Pos::new(start, 0, 0) });
    }

    // Clipboard

    pub fn selection_blocks(&self) -> Vec<Block> {
        let (a, b) = self.range();
        let mut out = Vec::new();
        for block in a.block..=b.block {
            let mut piece = (*self.doc.blocks[block]).clone();
            piece.origin = None;
            if piece.cells.len() == 1 && !piece.is_void() {
                let n = piece.cells[0].len();
                let from = if block == a.block { a.off } else { 0 };
                let to = if block == b.block { b.off } else { n };
                piece.cells[0] = piece.cells[0].slice(from..to);
            } else if a.block == b.block && a.cell == b.cell && !piece.is_void() {
                piece = Block::new(Kind::Paragraph, piece.cells[a.cell].slice(a.off..b.off));
            }
            if a.block == b.block && piece.cells.len() == 1 && !piece.is_void() {
                let whole = a.off == 0 && b.off == self.cell_len(b.block, b.cell);
                if !whole {
                    piece = Block::new(Kind::Paragraph, piece.cells[0].clone());
                }
            }
            out.push(piece);
        }
        out
    }

    /// Markdown for the clipboard. The exact blocks are kept for pasting back.
    pub fn copy(&mut self) -> Option<String> {
        if !self.has_selection() {
            return None;
        }
        let blocks = self.selection_blocks();
        let literal = blocks.len() == 1 && self.doc.blocks[self.head.block].is_literal();
        let text = if literal { blocks[0].cells[0].text() } else { write::fragment(&blocks) };
        self.clip = Some((text.clone(), blocks));
        Some(text)
    }

    pub fn cut(&mut self) -> Option<String> {
        let text = self.copy()?;
        self.begin();
        self.delete_range();
        self.touch();
        Some(text)
    }

    pub fn paste(&mut self, text: &str) {
        let text = text.replace("\r\n", "\n");
        self.begin();
        self.delete_range();
        if self.doc.blocks[self.head.block].is_literal() {
            let Pos { block, off, .. } = self.head;
            self.edit(block).cells[0].insert(off, &text, Style::default());
            self.collapse(Pos::new(block, 0, off + text.chars().count()));
            return self.touch();
        }
        let mut blocks: Vec<Block> = match &self.clip {
            Some((t, b)) if *t == text => b.clone(),
            _ => parse(&text).blocks.iter().map(|b| Block { origin: None, ..(**b).clone() }).collect(),
        };
        // Reading Markdown drops the spaces at the edges, and a word pasted with the space after
        // it would run into the next one. A single line keeps the spaces it came with.
        if !text.contains('\n')
            && let [only] = &mut blocks[..]
            && only.kind == Kind::Paragraph
            && only.list.is_none()
            && only.quote == 0
        {
            let lead: String = text.chars().take_while(|c| c.is_whitespace()).collect();
            let trail: String = text.chars().rev().take_while(|c| c.is_whitespace()).collect();
            let blank = text.trim().is_empty();
            let cell = &mut only.cells[0];
            if blank {
                *cell = RichText::plain(text.as_str());
            } else {
                cell.insert(0, &lead, Style::default());
                let end = cell.len();
                cell.insert(end, &trail, Style::default());
            }
        }
        self.insert_blocks(blocks);
        self.touch();
    }

    pub fn paste_plain(&mut self, text: &str) {
        self.begin();
        self.delete_range();
        for (i, line) in text.replace("\r\n", "\n").split('\n').enumerate() {
            if i > 0 {
                self.split();
            }
            if self.doc.blocks[self.head.block].is_void() {
                self.paragraph_after(self.head.block);
            }
            let p = self.head;
            self.edit(p.block).cells[p.cell].insert(p.off, line, Style::default());
            self.collapse(Pos { off: p.off + line.chars().count(), ..p });
        }
        self.touch();
    }

    fn insert_blocks(&mut self, mut blocks: Vec<Block>) {
        if blocks.is_empty() {
            return;
        }
        let in_table = matches!(self.doc.blocks[self.head.block].kind, Kind::Table { .. });
        let single = blocks.len() == 1 && blocks[0].kind == Kind::Paragraph;
        if in_table || (single && blocks[0].list.is_none() && blocks[0].quote == 0) {
            let mut text = RichText::default();
            for (i, b) in blocks.iter().flat_map(|b| &b.cells).enumerate() {
                if i > 0 {
                    text.push(" ", Style::default());
                }
                text.append(b);
            }
            if self.doc.blocks[self.head.block].is_void() {
                self.paragraph_after(self.head.block);
            }
            let Pos { block, cell, off } = self.head;
            // An empty paragraph takes the side of the text pasted into it.
            let here = &self.doc.blocks[block];
            let side = (here.kind == Kind::Paragraph && here.can_align() && here.cells[0].is_empty())
                .then(|| blocks[0].aligned())
                .filter(|_| blocks.len() == 1);
            let target = self.edit(block);
            target.cells[cell].insert_rich(off, &text);
            if let Some(side) = side {
                target.align = side;
            }
            return self.collapse(Pos::new(block, cell, off + text.len()));
        }
        let Pos { block, off, .. } = self.head;
        let here = self.doc.blocks[block].clone();
        let mut at = block + 1;
        if !here.is_void() && !here.is_literal() {
            let n = here.cells[0].len();
            if off < n {
                let mut tail = (*here).clone();
                tail.cells[0] = here.cells[0].slice(off..n);
                self.edit(block).cells[0].remove(off..n);
                self.insert_block(at, tail);
            }
            if off == 0 && here.kind == Kind::Paragraph {
                self.doc.blocks.remove(block);
                at = block;
            }
        }
        let count = blocks.len();
        for (i, b) in blocks.drain(..).enumerate() {
            self.insert_block(at + i, b);
        }
        let last = at + count - 1;
        let cell = self.doc.blocks[last].cells.len() - 1;
        self.collapse(Pos::new(last, cell, self.cell_len(last, cell)));
    }

    // Formatting

    /// Style at the caret, or the style shared by the selection.
    pub fn current_style(&self) -> Style {
        if let Some(s) = &self.pending {
            return s.clone();
        }
        if !self.has_selection() {
            return self.doc.blocks[self.head.block].cells[self.head.cell].style_before(self.head.off);
        }
        let mut style = Style::default();
        let cells = self.selected_cells();
        for mark in [Mark::Bold, Mark::Italic, Mark::Strike, Mark::Code] {
            let mut any = false;
            let all = cells.iter().all(|(b, c, r)| {
                any |= !r.is_empty();
                self.doc.blocks[*b].cells[*c].all(r.clone(), |s| s.has(mark))
            });
            style.set(mark, any && all);
        }
        style
    }

    /// The side the block at the caret is on, for showing the current choice.
    pub fn block_align(&self) -> Align {
        let b = &self.doc.blocks[self.head.block];
        match &b.kind {
            Kind::Table { aligns } => aligns.get(self.head.cell % aligns.len().max(1)).copied().unwrap_or(Align::None),
            _ => b.aligned(),
        }
    }

    pub fn link_here(&self) -> Option<Link> {
        let (a, _) = self.range();
        self.doc.blocks[a.block].cells[a.cell].link_at(a.off).map(|(_, l)| l)
    }

    pub fn run(&mut self, command: Command) {
        match command {
            Command::Toggle(mark) => return self.toggle_mark(mark),
            Command::Link(url) => return self.set_link(url),
            _ => {}
        }
        self.begin();
        let (a, b) = self.range();
        let span = a.block..=b.block;
        match command {
            Command::Toggle(_) | Command::Link(_) => {}
            Command::ClearFormatting => {
                for (block, cell, r) in self.selected_cells() {
                    if !self.doc.blocks[block].is_literal() {
                        self.edit(block).cells[cell].apply(r, |s| {
                            if !s.raw {
                                *s = Style::default();
                            }
                        });
                    }
                }
            }
            // In a table the buttons move the column under the caret.
            Command::AlignBlock(a) if matches!(self.doc.blocks[self.head.block].kind, Kind::Table { .. }) => {
                self.edit_table(Command::AlignColumn(a))
            }
            Command::AlignBlock(a) => {
                let align = if a == Align::Left { Align::None } else { a };
                for i in span {
                    if self.doc.blocks[i].can_align() && self.doc.blocks[i].align != align {
                        self.edit(i).align = align;
                    }
                }
            }
            Command::Paragraph => self.each_text(span, |b| b.kind = Kind::Paragraph),
            Command::Heading(n) => self.each_text(span, |b| {
                b.kind = if b.kind == Kind::Heading(n) { Kind::Paragraph } else { Kind::Heading(n) };
                b.list = None;
                if b.cells[0].text().contains('\n') {
                    b.cells[0] = RichText::plain(b.cells[0].text().replace('\n', " "));
                }
            }),
            Command::Code => self.make_code(a.block, b.block),
            Command::Bullets => self.toggle_list(span, Marker::Bullet),
            Command::Numbers => self.toggle_list(span, Marker::Ordered(1)),
            Command::Tasks => self.toggle_list(span, Marker::Task(false)),
            Command::Quote => {
                let on = self.doc.blocks[a.block].quote > 0;
                for i in span {
                    if self.doc.blocks[i].kind != Kind::Raw {
                        let e = self.edit(i);
                        e.quote = if on { 0 } else { 1 };
                        e.align = Align::None;
                        e.alert = None;
                    }
                }
            }
            Command::Indent => {
                for i in span {
                    let Some(l) = self.doc.blocks[i].list else { continue };
                    let above = i.checked_sub(1).and_then(|p| self.doc.blocks[p].list);
                    if above.is_some_and(|p| p.depth >= l.depth) && l.depth < 8 {
                        self.edit(i).list = Some(ListAttr { depth: l.depth + 1, ..l });
                    }
                }
            }
            Command::Outdent => {
                for i in span {
                    let Some(l) = self.doc.blocks[i].list else { continue };
                    self.edit(i).list = (l.depth > 0).then(|| ListAttr { depth: l.depth - 1, ..l });
                }
            }
            Command::Rule => {
                self.insert_blocks_after(Block::new(Kind::Rule, RichText::default()));
                self.paragraph_after(self.head.block);
            }
            Command::Image { url, alt } => {
                let kind = Kind::Image { url, title: String::new(), width: None };
                self.insert_blocks_after(Block::new(kind, RichText::plain(alt)));
            }
            Command::Table { rows, cols } => {
                let cols = cols.clamp(1, 20);
                let mut t = Block::paragraph();
                t.kind = Kind::Table { aligns: vec![Align::None; cols] };
                t.cells = vec![RichText::default(); cols * rows.clamp(2, 200)];
                self.insert_blocks_after(t);
                if self.head.block + 1 == self.doc.blocks.len() {
                    let at = self.head;
                    self.insert_block(at.block + 1, Block::paragraph());
                }
            }
            table => self.edit_table(table),
        }
        self.touch();
    }

    fn insert_blocks_after(&mut self, mut block: Block) {
        let at = self.head.block;
        let here = self.doc.blocks[at].clone();
        block.quote = here.quote;
        block.origin = here.origin;
        if here.kind == Kind::Paragraph && here.cells[0].is_empty() && here.list.is_none() {
            self.doc.blocks[at] = Arc::new(block);
            self.collapse(Pos::new(at, 0, 0));
        } else {
            self.insert_block(at + 1, block);
            self.collapse(Pos::new(at + 1, 0, 0));
        }
    }

    fn each_text(&mut self, span: std::ops::RangeInclusive<usize>, f: impl Fn(&mut Block)) {
        for i in span {
            let b = &self.doc.blocks[i];
            if b.is_void() || matches!(b.kind, Kind::Table { .. } | Kind::Raw) {
                continue;
            }
            f(self.edit(i));
        }
    }

    fn make_code(&mut self, first: usize, last: usize) {
        if let Kind::Code { .. } = self.doc.blocks[first].kind {
            let text = self.doc.blocks[first].cells[0].text();
            let base = (*self.doc.blocks[first]).clone();
            let lines = text
                .split('\n')
                .map(|l| Arc::new(Block { kind: Kind::Paragraph, cells: vec![RichText::plain(l)], ..base.clone() }));
            let lines: Vec<_> = lines.collect();
            self.doc.blocks.splice(first..=first, lines);
            return self.collapse(Pos::new(first, 0, 0));
        }
        if self.doc.blocks[first..=last].iter().any(|b| b.is_void() || b.cells.len() > 1) {
            return;
        }
        let text: Vec<String> = self.doc.blocks[first..=last].iter().map(|b| b.cells[0].text()).collect();
        let base = (*self.doc.blocks[first]).clone();
        let code = Block {
            kind: Kind::Code { lang: String::new() },
            cells: vec![RichText::plain(text.join("\n"))],
            list: None,
            ..base
        };
        self.doc.blocks.splice(first..=last, [Arc::new(code)]);
        let end = self.cell_len(first, 0);
        self.collapse(Pos::new(first, 0, end));
    }

    fn toggle_list(&mut self, span: std::ops::RangeInclusive<usize>, marker: Marker) {
        let kind = std::mem::discriminant(&marker);
        let on =
            span.clone().all(|i| self.doc.blocks[i].list.is_some_and(|l| std::mem::discriminant(&l.marker) == kind));
        self.each_text(span, |b| {
            if b.is_literal() {
                return;
            }
            if on {
                b.list = None;
            } else {
                b.kind = Kind::Paragraph;
                b.align = Align::None;
                let (depth, tight) = b.list.map_or((0, true), |l| (l.depth, l.tight));
                b.list = Some(ListAttr { depth, marker, tight });
            }
        });
    }

    fn toggle_mark(&mut self, mark: Mark) {
        let on = !self.current_style().has(mark);
        if !self.has_selection() {
            let mut style = self.current_style();
            style.set(mark, on);
            self.pending = Some(style);
            return;
        }
        self.begin();
        for (block, cell, r) in self.selected_cells() {
            if !self.doc.blocks[block].is_literal() && !self.doc.blocks[block].is_void() {
                self.edit(block).cells[cell].apply(r, |s| {
                    if !s.raw {
                        s.set(mark, on);
                    }
                });
            }
        }
        self.touch();
    }

    fn set_link(&mut self, url: Option<String>) {
        let (a, b) = self.range();
        if self.doc.blocks[a.block].is_literal() || self.doc.blocks[a.block].is_void() {
            return;
        }
        self.begin();
        let link = url.clone().filter(|u| !u.is_empty()).map(|url| Link { url, title: String::new() });
        if a == b {
            let found = self.doc.blocks[a.block].cells[a.cell].link_at(a.off);
            let cell = &mut self.edit(a.block).cells[a.cell];
            match (found, link) {
                (Some((r, _)), link) => cell.apply(r, |s| s.link = link.clone()),
                (None, Some(link)) => {
                    let text = link.url.clone();
                    cell.insert(a.off, &text, Style { link: Some(link), ..Style::default() });
                    self.collapse(Pos { off: a.off + text.chars().count(), ..a });
                }
                (None, None) => {}
            }
        } else {
            for (block, cell, r) in self.selected_cells() {
                if !self.doc.blocks[block].is_literal() && !self.doc.blocks[block].is_void() {
                    self.edit(block).cells[cell].apply(r, |s| s.link = link.clone());
                }
            }
        }
        self.touch();
    }

    pub fn toggle_task(&mut self, block: usize) {
        if let Some(ListAttr { marker: Marker::Task(done), .. }) = self.doc.blocks[block].list {
            self.begin();
            if let Some(l) = &mut self.edit(block).list {
                l.marker = Marker::Task(!done);
            }
            self.touch();
        }
    }

    pub fn set_code_lang(&mut self, block: usize, lang: &str) {
        if matches!(self.doc.blocks[block].kind, Kind::Code { .. }) {
            self.begin();
            self.edit(block).kind = Kind::Code { lang: lang.replace('\n', " ") };
            self.touch();
        }
    }

    // Tables

    fn edit_table(&mut self, command: Command) {
        let Pos { block, cell, .. } = self.head;
        let Kind::Table { aligns } = self.doc.blocks[block].kind.clone() else { return };
        let cols = aligns.len();
        let (row, col) = (cell / cols, cell % cols);
        let rows = self.doc.blocks[block].cells.len() / cols;
        let mut aligns = aligns;
        let mut cells = self.doc.blocks[block].cells.clone();
        let mut target = cell;
        match command {
            Command::RowAbove | Command::RowBelow => {
                // The first row is always the header, so rows go below it.
                let at = if command == Command::RowBelow { row + 1 } else { row.max(1) };
                let empty = vec![RichText::default(); cols];
                cells.splice(at * cols..at * cols, empty);
                target = at * cols + col;
            }
            Command::DeleteRow => {
                if rows <= 1 || row == 0 {
                    return;
                }
                cells.drain(row * cols..(row + 1) * cols);
                target = (row - 1) * cols + col;
            }
            Command::ColumnLeft | Command::ColumnRight => {
                let at = if command == Command::ColumnRight { col + 1 } else { col };
                aligns.insert(at, Align::None);
                for r in (0..rows).rev() {
                    cells.insert(r * cols + at, RichText::default());
                }
                target = row * (cols + 1) + at;
            }
            Command::DeleteColumn => {
                if cols <= 1 {
                    return;
                }
                aligns.remove(col);
                for r in (0..rows).rev() {
                    cells.remove(r * cols + col);
                }
                target = row * (cols - 1) + col.min(cols - 2);
            }
            Command::AlignColumn(a) => aligns[col] = a,
            Command::DeleteTable => {
                let old = self.doc.blocks[block].clone();
                let p = Block { quote: old.quote, origin: old.origin, ..Block::paragraph() };
                self.doc.blocks[block] = Arc::new(p);
                return self.collapse(Pos::new(block, 0, 0));
            }
            _ => return,
        }
        let e = self.edit(block);
        e.kind = Kind::Table { aligns };
        e.cells = cells;
        self.collapse(Pos::new(block, target, 0));
    }

    /// Tab and Shift+Tab. Moves between cells, or changes list depth.
    pub fn tab(&mut self, back: bool) {
        let Pos { block, cell, .. } = self.head;
        let b = self.doc.blocks[block].clone();
        if let Kind::Table { .. } = b.kind {
            if back {
                if cell > 0 {
                    self.select_cell(Pos::new(block, cell - 1, 0));
                }
            } else if cell + 1 < b.cells.len() {
                self.select_cell(Pos::new(block, cell + 1, 0));
            } else {
                self.run(Command::RowBelow);
                let cols = b.columns();
                self.collapse(Pos::new(block, b.cells.len() / cols * cols, 0));
            }
        } else if b.list.is_some() {
            self.run(if back { Command::Outdent } else { Command::Indent });
        } else if b.is_literal() && !back {
            self.begin();
            self.delete_range();
            let Pos { block, off, .. } = self.head;
            if self.doc.blocks[block].is_literal() {
                self.edit(block).cells[0].insert(off, "    ", Style::default());
                self.collapse(Pos::new(block, 0, off + 4));
            }
            self.touch();
        }
    }

    // Searching

    pub fn find(&self, needle: &str, match_case: bool) -> Vec<(Pos, Pos)> {
        let fold = |c: char| if match_case { c } else { c.to_lowercase().next().unwrap_or(c) };
        let needle: Vec<char> = needle.chars().map(fold).collect();
        let mut out = Vec::new();
        if needle.is_empty() {
            return out;
        }
        for (block, b) in self.doc.blocks.iter().enumerate() {
            if b.is_void() {
                continue;
            }
            for (cell, text) in b.cells.iter().enumerate() {
                let hay: Vec<char> = text.text().chars().map(fold).collect();
                let mut i = 0;
                while i + needle.len() <= hay.len() {
                    if hay[i..i + needle.len()] == needle[..] {
                        out.push((Pos::new(block, cell, i), Pos::new(block, cell, i + needle.len())));
                        i += needle.len();
                    } else {
                        i += 1;
                    }
                }
            }
        }
        out
    }

    /// Replaces every match as one undo step and returns how many were replaced.
    pub fn replace_all(&mut self, needle: &str, with: &str, match_case: bool) -> usize {
        let found = self.find(needle, match_case);
        if found.is_empty() {
            return 0;
        }
        self.begin();
        for (a, b) in found.iter().rev() {
            let literal = self.doc.blocks[a.block].is_literal();
            let with = if literal { with.to_owned() } else { with.replace('\n', " ") };
            let cell = &mut self.edit(a.block).cells[a.cell];
            let style = cell.slice(a.off..a.off + 1).runs.first().map(|r| r.style.clone()).unwrap_or_default();
            cell.remove(a.off..b.off);
            cell.insert(a.off, &with, style);
        }
        self.touch();
        found.len()
    }

    pub fn replace_one(&mut self, at: (Pos, Pos), with: &str) {
        self.begin();
        let (a, b) = at;
        let cell = &mut self.edit(a.block).cells[a.cell];
        let style = cell.slice(a.off..a.off + 1).runs.first().map(|r| r.style.clone()).unwrap_or_default();
        cell.remove(a.off..b.off);
        cell.insert(a.off, with, style);
        self.collapse(Pos { off: a.off + with.chars().count(), ..a });
        self.touch();
    }

    /// Replaces a range of whole blocks with parsed Markdown, as one undo step.
    pub fn splice_markdown(&mut self, range: std::ops::Range<usize>, markdown: &str) -> usize {
        self.begin();
        let new: Vec<Arc<Block>> = if markdown.trim().is_empty() {
            Vec::new()
        } else {
            let parsed = parse(markdown).blocks;
            parsed.iter().map(|b| Arc::new(Block { origin: None, ..(**b).clone() })).collect()
        };
        let count = new.len();
        let start = range.start;
        self.doc.blocks.splice(range, new);
        self.touch();
        self.collapse(Pos::new((start + count).saturating_sub(1), 0, 0));
        count
    }
}
