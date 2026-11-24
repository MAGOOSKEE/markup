//! Styled text. Offsets are counted in Unicode scalar values, matching the GUI cursor.

use serde::{Deserialize, Serialize};
use std::ops::Range;

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Link {
    pub url: String,
    pub title: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
    /// Literal Markdown that is written back exactly as it was read.
    pub raw: bool,
    pub link: Option<Link>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mark {
    Bold,
    Italic,
    Strike,
    Code,
}

impl Style {
    pub fn has(&self, mark: Mark) -> bool {
        match mark {
            Mark::Bold => self.bold,
            Mark::Italic => self.italic,
            Mark::Strike => self.strike,
            Mark::Code => self.code,
        }
    }

    pub fn set(&mut self, mark: Mark, on: bool) {
        match mark {
            Mark::Bold => self.bold = on,
            Mark::Italic => self.italic = on,
            Mark::Strike => self.strike = on,
            Mark::Code => self.code = on,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Run {
    pub text: String,
    pub style: Style,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct RichText {
    pub runs: Vec<Run>,
}

fn byte_at(text: &str, chars: usize) -> usize {
    text.char_indices().nth(chars).map_or(text.len(), |(i, _)| i)
}

impl RichText {
    pub fn plain(text: impl Into<String>) -> Self {
        let mut out = Self::default();
        out.push(&text.into(), Style::default());
        out
    }

    pub fn len(&self) -> usize {
        self.runs.iter().map(|r| r.text.chars().count()).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.runs.iter().all(|r| r.text.is_empty())
    }

    pub fn text(&self) -> String {
        self.runs.iter().map(|r| r.text.as_str()).collect()
    }

    pub fn push(&mut self, text: &str, style: Style) {
        if text.is_empty() {
            return;
        }
        match self.runs.last_mut() {
            Some(last) if last.style == style => last.text.push_str(text),
            _ => self.runs.push(Run { text: text.to_owned(), style }),
        }
    }

    pub fn append(&mut self, other: &RichText) {
        for run in &other.runs {
            self.push(&run.text, run.style.clone());
        }
    }

    pub fn slice(&self, range: Range<usize>) -> RichText {
        let mut out = RichText::default();
        let mut pos = 0;
        for run in &self.runs {
            let n = run.text.chars().count();
            let from = range.start.max(pos);
            let to = range.end.min(pos + n);
            if from < to {
                let a = byte_at(&run.text, from - pos);
                let b = byte_at(&run.text, to - pos);
                out.push(&run.text[a..b], run.style.clone());
            }
            pos += n;
        }
        out
    }

    pub fn insert_rich(&mut self, at: usize, other: &RichText) {
        let len = self.len();
        let mut out = self.slice(0..at);
        out.append(other);
        out.append(&self.slice(at..len));
        *self = out;
    }

    pub fn insert(&mut self, at: usize, text: &str, style: Style) {
        let mut piece = RichText::default();
        piece.push(text, style);
        self.insert_rich(at, &piece);
    }

    pub fn remove(&mut self, range: Range<usize>) {
        let len = self.len();
        let mut out = self.slice(0..range.start);
        out.append(&self.slice(range.end..len));
        *self = out;
    }

    pub fn apply(&mut self, range: Range<usize>, f: impl Fn(&mut Style)) {
        let len = self.len();
        let mut out = self.slice(0..range.start);
        for mut run in self.slice(range.clone()).runs {
            f(&mut run.style);
            out.push(&run.text, run.style);
        }
        out.append(&self.slice(range.end..len));
        *self = out;
    }

    /// Style that newly typed text should take on at this offset.
    pub fn style_before(&self, at: usize) -> Style {
        let piece = if at > 0 { self.slice(at - 1..at) } else { self.slice(0..1) };
        let mut style = piece.runs.first().map(|r| r.style.clone()).unwrap_or_default();
        style.raw = false;
        // Typing at either edge of a link should not extend it.
        if style.link.is_some() {
            let next = self.slice(at..at + 1);
            let same = next.runs.first().is_some_and(|r| r.style.link == style.link);
            if at == 0 || !same {
                style.link = None;
            }
        }
        style
    }

    pub fn all(&self, range: Range<usize>, f: impl Fn(&Style) -> bool) -> bool {
        self.slice(range).runs.iter().all(|r| f(&r.style))
    }

    /// The link under an offset together with the range it covers.
    pub fn link_at(&self, at: usize) -> Option<(Range<usize>, Link)> {
        let mut pos = 0;
        let mut found: Option<(Range<usize>, Link)> = None;
        for run in &self.runs {
            let end = pos + run.text.chars().count();
            match (&mut found, &run.style.link) {
                (Some((range, link)), Some(l)) if link == l && range.end == pos => range.end = end,
                (Some((range, _)), _) if range.contains(&at) || range.end == at => return found,
                (_, Some(l)) => found = Some((pos..end, l.clone())),
                _ => {}
            }
            pos = end;
        }
        found.filter(|(r, _)| r.contains(&at) || r.end == at)
    }
}
