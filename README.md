# Markup

A lightweight, graphical Markdown editor written in Rust. You edit a formatted page, as in a word processor, and the file on disk stays plain Markdown.

## Features

* Headings, bold, italic, strikethrough, inline code and links
* Bulleted, numbered and task lists, quotes, code blocks, tables, images and horizontal lines
* Markdown shortcuts that format as you type, such as `## ` or `**bold**`
* Markdown source view, and an option to reveal Markdown on hover
* Outline, find and replace, undo and redo, zoom, light and dark themes
* Lexend by default, with any installed font available for the page
* HTML export
* AI access through the Model Context Protocol

## How files are kept safe

The parts of a file you do not edit are written back byte for byte. Markdown the editor does not model, such as raw HTML blocks and footnote definitions, is shown as raw text and kept as it is. Saving writes a new file and then replaces the old one, and warns you if another program changed it first.

## Building

Install Rust, then build with Cargo:

```sh
cargo build -r
```

This produces `markup`, the editor, and `markup-mcp`, the MCP server. On macOS, `scripts/bundle-macos.sh` builds `Markup.app`. Place an icon at `packaging/macos/Markup.icns` to include it.

Linux also needs the development packages for X11 or Wayland and OpenGL.

## AI access

AI access is off until you turn it on in the AI menu, which also shows the configuration for your assistant. While it is on, `markup-mcp` can read and edit the open document:

| Tool | Purpose |
| --- | --- |
| `get_document`, `get_outline`, `get_selection`, `find_text` | Read |
| `insert_blocks`, `replace_blocks`, `delete_blocks`, `replace_text` | Edit |
| `undo`, `save_document` | Undo a change, or save to the existing file |

Each edit must name the revision it was based on, so an assistant cannot overwrite changes it has not seen. Each edit is one undo step. The channel listens on the loopback interface only, and needs a token that only your user account can read.

## Layout

| Crate | Purpose |
| --- | --- |
| `markup-core` | Document model, Markdown reader and writer, editing commands. No GUI. |
| `markup-app` | The editor window, built on egui |
| `markup-mcp` | The MCP server |

## License

[PolyForm Noncommercial License 1.0.0](LICENSE.md). Lexend is used under the SIL Open Font License and Material Icons under the Apache License 2.0. Both texts are in `licenses`.
