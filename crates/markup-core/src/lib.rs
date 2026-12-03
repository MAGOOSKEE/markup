//! The Markup engine. It has no GUI dependencies.

pub mod api;
pub mod doc;
pub mod editor;
pub mod parse;
pub mod rich;
pub mod write;

pub use doc::{AlertKind, Align, Block, Chunk, Document, Kind, ListAttr, Marker, web_address, web_host};
pub use editor::{Command, Editor, Pos};
pub use parse::parse;
pub use rich::{Link, Mark, RichText, Run, Style};
pub use write::to_markdown;

/// Standalone HTML for export. Raw HTML in the source is not passed through, except for what
/// the editor understands: alignment becomes `text-align`, and pictures keep their width.
pub fn to_html(markdown: &str, title: &str) -> String {
    let (markdown, sides, pictures) = mark_alignment(markdown);
    let mut body = comrak::markdown_to_html(&markdown, &parse::options());
    for (token, html) in pictures {
        body = body.replace(&format!("<p>{token}</p>"), &html);
    }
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

fn attribute(text: &str) -> String {
    text.replace('&', "&amp;").replace('"', "&quot;").replace('<', "&lt;").replace('>', "&gt;")
}

/// Swaps what rendering would drop for plain paragraphs that survive it: the lines of each
/// alignment wrapper, and pictures that were written as an HTML tag. Returns the sides that
/// were used, and the HTML to put in place of each picture's paragraph.
fn mark_alignment(markdown: &str) -> (String, Vec<&'static str>, Vec<(String, String)>) {
    let doc = parse(markdown);
    let mut used = Vec::new();
    let mut pictures = Vec::new();
    let mut out = doc.lead.clone();
    for chunk in doc.chunks.iter() {
        let wide = |b: &Block| matches!(b.kind, Kind::Image { width: Some(_), .. });
        let one_line = !chunk.source.starts_with("<div") && chunk.blocks.iter().any(|b| b.align != Align::None);
        let rewritten;
        let source = if chunk.blocks.iter().any(wide) || one_line {
            let blocks: Vec<Block> = chunk
                .blocks
                .iter()
                .map(|b| match &b.kind {
                    Kind::Image { url, title, width: Some(width) } => {
                        let token = format!("MARKUP-PICTURE-{}-9F2C", pictures.len());
                        let title =
                            if title.is_empty() { String::new() } else { format!(" title=\"{}\"", attribute(title)) };
                        let alt = attribute(&b.cells[0].text());
                        let html = format!("<img src=\"{}\" width=\"{width}\" alt=\"{alt}\"{title}>", attribute(url));
                        pictures.push((token.clone(), html));
                        Block { kind: Kind::Paragraph, cells: vec![RichText::plain(token)], ..b.clone() }
                    }
                    _ => b.clone(),
                })
                .collect();
            rewritten = write::fragment(&blocks);
            rewritten.as_str()
        } else {
            chunk.source.as_str()
        };
        let side = SIDES.iter().find(|s| source.starts_with(&format!("<div align=\"{s}\">")));
        let wrapped = chunk.blocks.iter().any(|b| b.align != Align::None);
        match side {
            Some(side) if wrapped => {
                // Drop the opening and closing lines. The blank lines around the content stay.
                let lines = source.lines().collect::<Vec<_>>();
                let inner = lines[1..lines.len() - 1].join("\n");
                out.push_str(&format!("{}\n{inner}\n{}", token(side, true), token(side, false)));
                if !used.contains(side) {
                    used.push(*side);
                }
            }
            _ => out.push_str(source),
        }
        out.push_str(&chunk.gap);
    }
    (out, used, pictures)
}
