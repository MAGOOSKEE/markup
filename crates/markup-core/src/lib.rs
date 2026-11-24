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

/// Standalone HTML for export. Raw HTML in the source is not passed through.
pub fn to_html(markdown: &str, title: &str) -> String {
    let body = comrak::markdown_to_html(markdown, &parse::options());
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
