//! Requests an AI client can make. Every edit is a single undo step.

use crate::editor::Editor;
use crate::write;
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Debug, Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
pub enum Request {
    GetDocument,
    GetOutline,
    GetSelection,
    Find {
        text: String,
        #[serde(default)]
        match_case: bool,
    },
    InsertBlocks {
        revision: u64,
        index: usize,
        markdown: String,
    },
    ReplaceBlocks {
        revision: u64,
        start: usize,
        end: usize,
        markdown: String,
    },
    DeleteBlocks {
        revision: u64,
        start: usize,
        end: usize,
    },
    ReplaceText {
        revision: u64,
        find: String,
        replace: String,
        #[serde(default)]
        match_case: bool,
    },
    Undo {
        revision: u64,
    },
    /// Handled by the application, which owns the file path.
    Save {
        revision: u64,
    },
}

pub fn check(editor: &Editor, revision: u64) -> Result<(), String> {
    if editor.revision == revision {
        return Ok(());
    }
    Err(format!(
        "The document changed since it was read (revision {} is now {}). Read it again and retry.",
        revision, editor.revision
    ))
}

fn span(editor: &Editor, start: usize, end: usize) -> Result<std::ops::Range<usize>, String> {
    let n = editor.doc.blocks.len();
    if start < end && end <= n {
        return Ok(start..end);
    }
    Err(format!("Invalid block range {start}..{end}. The document has {n} blocks and end is exclusive."))
}

pub fn handle(editor: &mut Editor, request: Request) -> Result<Value, String> {
    let done = |e: &Editor, extra: Value| {
        let mut out = json!({ "revision": e.revision, "block_count": e.doc.blocks.len() });
        if let (Some(o), Some(x)) = (out.as_object_mut(), extra.as_object()) {
            o.extend(x.clone());
        }
        Ok(out)
    };
    match request {
        Request::GetDocument => {
            let blocks: Vec<Value> = editor
                .doc
                .blocks
                .iter()
                .enumerate()
                .map(|(i, b)| json!({ "index": i, "markdown": write::fragment(&[(**b).clone()]) }))
                .collect();
            done(editor, json!({ "markdown": editor.markdown(), "blocks": blocks }))
        }
        Request::GetOutline => {
            let heads: Vec<Value> = editor
                .doc
                .outline()
                .into_iter()
                .map(|(i, level, text)| json!({ "index": i, "level": level, "text": text }))
                .collect();
            done(editor, json!({ "headings": heads, "words": editor.doc.word_count() }))
        }
        Request::GetSelection => {
            let (a, b) = editor.range();
            let text = if editor.has_selection() { write::fragment(&editor.selection_blocks()) } else { String::new() };
            done(editor, json!({ "start": a, "end": b, "markdown": text }))
        }
        Request::Find { text, match_case } => {
            let hits: Vec<Value> = editor
                .find(&text, match_case)
                .into_iter()
                .take(200)
                .map(|(a, _)| {
                    let line = editor.doc.blocks[a.block].cells[a.cell].text();
                    json!({ "block": a.block, "cell": a.cell, "offset": a.off, "text": line })
                })
                .collect();
            done(editor, json!({ "matches": hits }))
        }
        Request::InsertBlocks { revision, index, markdown } => {
            check(editor, revision)?;
            let n = editor.doc.blocks.len();
            if index > n {
                return Err(format!("Invalid index {index}. The document has {n} blocks."));
            }
            let count = editor.splice_markdown(index..index, &markdown);
            done(editor, json!({ "inserted": count }))
        }
        Request::ReplaceBlocks { revision, start, end, markdown } => {
            check(editor, revision)?;
            let range = span(editor, start, end)?;
            let count = editor.splice_markdown(range, &markdown);
            done(editor, json!({ "inserted": count }))
        }
        Request::DeleteBlocks { revision, start, end } => {
            check(editor, revision)?;
            let range = span(editor, start, end)?;
            editor.splice_markdown(range, "");
            done(editor, json!({}))
        }
        Request::ReplaceText { revision, find, replace, match_case } => {
            check(editor, revision)?;
            let count = editor.replace_all(&find, &replace, match_case);
            done(editor, json!({ "replaced": count }))
        }
        Request::Undo { revision } => {
            check(editor, revision)?;
            let undone = editor.undo();
            done(editor, json!({ "undone": undone }))
        }
        Request::Save { .. } => Err("Saving is handled by the application.".to_owned()),
    }
}
