//! The Markup engine. It has no GUI dependencies.

pub mod api;
pub mod doc;
pub mod editor;
pub mod parse;
pub mod rich;
pub mod write;

pub use doc::{Align, Block, Chunk, Document, Kind, ListAttr, Marker};
pub use editor::{Command, Editor, Pos};
pub use parse::parse;
pub use rich::{Link, Mark, RichText, Run, Style};
pub use write::to_markdown;

/// Standalone HTML for export. Raw HTML in the source is not passed through,
/// except that alignment wrappers become `text-align` wrappers.
pub fn to_html(markdown: &str, title: &str) -> String {
    let (markdown, sides) = mark_alignment(markdown);
    let mut body = comrak::markdown_to_html(&markdown, &parse::options());
    for side in sides {
        body = body.replace(&format!("<p>{}</p>", token(side, true)), &format!("<div style=\"text-align:{side}\">"));
        body = body.replace(&format!("<p>{}</p>", token(side, false)), "</div>");
    }
    let title = title.replace('&', "&amp;").replace('<', "&lt;");
    format!(
        "<!doctype html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n<title>{title}</title>\n<style>\n\
         body{{max-width:46rem;margin:3rem auto;padding:0 1.5rem;font:16px/1.65 Lexend,system-ui,sans-serif;color:#222}}\n\
         pre{{background:#f5f5f5;padding:1rem;overflow:auto;border-radius:4px}}\n\
         code{{font-family:ui-monospace,Menlo,Consolas,monospace;font-size:.9em}}\n\
         table{{border-collapse:collapse}}th,td{{border:1px solid #ccc;padding:.4rem .8rem}}\n\
         blockquote{{margin:0;padding-left:1rem;border-left:4px solid #ddd;color:#555}}img{{max-width:100%}}\n\
         </style>\n</head>\n<body>\n{body}</body>\n</html>\n"
    )
}

const SIDES: [&str; 3] = ["left", "center", "right"];

fn token(side: &str, open: bool) -> String {
    format!("MARKUP-ALIGN-{}-{}-9F2C", if open { "OPEN" } else { "CLOSE" }, side.to_uppercase())
}

/// Swaps the lines of each alignment wrapper for plain paragraphs that survive rendering.
/// Returns the sides that were used.
fn mark_alignment(markdown: &str) -> (String, Vec<&'static str>) {
    let doc = parse(markdown);
    let mut used = Vec::new();
    let mut out = doc.lead.clone();
    for chunk in doc.chunks.iter() {
        let side = SIDES.iter().find(|s| chunk.source.starts_with(&format!("<div align=\"{s}\">")));
        let wrapped = chunk.blocks.iter().any(|b| b.align != Align::None);
        match side {
            Some(side) if wrapped => {
                // Drop the opening and closing lines. The blank lines around the content stay.
                let lines = chunk.source.lines().collect::<Vec<_>>();
                let inner = lines[1..lines.len() - 1].join("\n");
                out.push_str(&format!("{}\n{inner}\n{}", token(side, true), token(side, false)));
                if !used.contains(side) {
                    used.push(*side);
                }
            }
            _ => out.push_str(&chunk.source),
        }
        out.push_str(&chunk.gap);
    }
    (out, used)
}
