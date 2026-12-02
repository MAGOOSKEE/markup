//! The document model: a flat list of blocks with list and quote attributes.

use crate::rich::RichText;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Align {
    None,
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Paragraph,
    Heading(u8),
    Code {
        lang: String,
    },
    Rule,
    /// The alternative text lives in the first cell.
    Image {
        url: String,
        title: String,
    },
    /// Cells are stored row by row; the first row is the header.
    Table {
        aligns: Vec<Align>,
    },
    /// Markdown the editor does not model, kept verbatim.
    Raw,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Marker {
    Bullet,
    Ordered(u64),
    Task(bool),
    /// A further block inside the preceding list item.
    Cont,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ListAttr {
    pub depth: u8,
    pub marker: Marker,
    pub tight: bool,
}

#[derive(Clone, Debug)]
pub struct Block {
    pub kind: Kind,
    pub quote: u8,
    pub list: Option<ListAttr>,
    pub cells: Vec<RichText>,
    /// Which side the block sits on. Only paragraphs, headings and pictures outside lists
    /// and quotes can be aligned, so read it through `aligned`.
    pub align: Align,
    /// Index of the source chunk this block was read from.
    pub origin: Option<usize>,
}

impl Block {
    pub fn new(kind: Kind, text: RichText) -> Self {
        Self { kind, quote: 0, list: None, cells: vec![text], align: Align::None, origin: None }
    }

    pub fn paragraph() -> Self {
        Self::new(Kind::Paragraph, RichText::default())
    }

    pub fn same(&self, other: &Block) -> bool {
        self.kind == other.kind
            && self.quote == other.quote
            && self.list == other.list
            && self.cells == other.cells
            && self.aligned() == other.aligned()
    }

    /// Whether the block can be moved to one side of the page.
    pub fn can_align(&self) -> bool {
        self.quote == 0
            && self.list.is_none()
            && matches!(self.kind, Kind::Paragraph | Kind::Heading(_) | Kind::Image { .. })
    }

    /// The alignment that is in effect. Blocks that cannot be aligned are always `Align::None`.
    pub fn aligned(&self) -> Align {
        if self.can_align() { self.align } else { Align::None }
    }

    /// Blocks whose text cannot be typed into directly.
    pub fn is_void(&self) -> bool {
        matches!(self.kind, Kind::Rule | Kind::Image { .. })
    }

    /// Blocks that hold literal text without inline styles.
    pub fn is_literal(&self) -> bool {
        matches!(self.kind, Kind::Code { .. } | Kind::Raw)
    }

    pub fn columns(&self) -> usize {
        match &self.kind {
            Kind::Table { aligns } => aligns.len().max(1),
            _ => 1,
        }
    }
}

/// A slice of the original file. Unchanged chunks are written back verbatim.
#[derive(Clone, Debug)]
pub struct Chunk {
    pub source: String,
    /// Blank text between this chunk and the next one.
    pub gap: String,
    pub blocks: Vec<Block>,
}

#[derive(Clone, Debug, Default)]
pub struct Document {
    pub blocks: Vec<Arc<Block>>,
    pub chunks: Arc<Vec<Chunk>>,
    /// Blank text before the first chunk.
    pub lead: String,
    pub crlf: bool,
    pub bom: bool,
}

impl Document {
    pub fn empty() -> Self {
        Self { blocks: vec![Arc::new(Block::paragraph())], ..Self::default() }
    }

    /// Number shown for an ordered item, counted from the start of its list.
    pub fn ordinal(&self, index: usize) -> u64 {
        let b = &self.blocks[index];
        let Some(ListAttr { depth, marker: Marker::Ordered(_), .. }) = b.list else { return 0 };
        let mut first = index;
        let mut count = 0;
        for i in (0..index).rev() {
            let p = &self.blocks[i];
            match p.list {
                Some(l) if p.quote == b.quote && l.depth > depth => {}
                Some(l) if p.quote == b.quote && l.depth == depth => match l.marker {
                    Marker::Ordered(_) => {
                        first = i;
                        count += 1;
                    }
                    Marker::Cont => {}
                    _ => break,
                },
                _ => break,
            }
        }
        match self.blocks[first].list {
            Some(ListAttr { marker: Marker::Ordered(start), .. }) => start + count,
            _ => 1 + count,
        }
    }

    pub fn outline(&self) -> Vec<(usize, u8, String)> {
        let heads = self.blocks.iter().enumerate();
        heads
            .filter_map(|(i, b)| match b.kind {
                Kind::Heading(n) => Some((i, n, b.cells[0].text())),
                _ => None,
            })
            .collect()
    }

    pub fn word_count(&self) -> usize {
        let cells = self.blocks.iter().filter(|b| b.kind != Kind::Raw).flat_map(|b| &b.cells);
        cells.map(|c| c.text().split_whitespace().count()).sum()
    }

    pub fn char_count(&self) -> usize {
        self.blocks.iter().flat_map(|b| &b.cells).map(RichText::len).sum()
    }
}
