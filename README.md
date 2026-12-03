<div align="center">

<img src="assets/icons/app.svg" width="112" alt="Markup icon">

# Markup

**Write Markdown the way you write a document.**

A small, fast, native editor that shows you a finished page while your file stays plain Markdown.

[![Build](https://github.com/MAGOOSKEE/markup/actions/workflows/build.yml/badge.svg)](https://github.com/MAGOOSKEE/markup/actions/workflows/build.yml)
![Platforms](https://img.shields.io/badge/platforms-macOS%20%7C%20Windows%20%7C%20Linux-0e62dd)
![Rust](https://img.shields.io/badge/made%20with-Rust-003959)
[![License](https://img.shields.io/badge/license-PolyForm%20Noncommercial-054a90)](LICENSE.md)

[Download](#download) · [Features](#features) · [AI access](#ai-access) · [Build it yourself](#build-it-yourself)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/markup-dark.jpg">
  <img src="docs/markup-light.jpg" width="900" alt="Markup showing a formatted journal with a task list, a quote and a table">
</picture>

</div>

## Why Markup

| | |
| :-- | :-- |
| **You see the page** | Headings, tables, tasks and pictures look finished while you type. Markers stay out of sight. |
| **Your file is safe** | Anything you do not edit is written back byte for byte, so your diffs stay small. |
| **It stays small** | A native program with no browser engine, no account and nothing running in the background. |
| **It is ready for AI** | An optional MCP server lets your assistant work in the open document, one undo step at a time. |

## Download

Get the latest version from the [releases page](https://github.com/MAGOOSKEE/markup/releases/latest).

| Platform | File | To install |
| :-- | :-- | :-- |
| **macOS** 11 or later, Intel and Apple silicon | `macos-universal.dmg` | Open it and drag Markup to Applications |
| **Windows** 10 or later, 64-bit | `windows-x86_64-setup.exe` | Run it and follow the steps. No administrator rights needed |
| | `windows-x86_64.zip` | Or unzip it anywhere and open `markup.exe` |
| **Linux**, 64-bit | `linux-x86_64.AppImage` | Make it executable with `chmod +x`, then run it. Some systems also need `libfuse2` |

> [!NOTE]
> Releases are not signed by Apple or Microsoft yet, so the first launch shows a warning.
> On macOS, allow it under **System Settings, Privacy & Security, Open Anyway**.
> On Windows, choose **More info**, then **Run anyway**.

## Features

### Writing

* Headings, bold, italic, strikethrough, inline code and links
* Bulleted, numbered and task lists, with nesting
* Tables with row, column and alignment controls
* Quotes, code blocks, pictures and horizontal lines
* Pages written for GitHub: pictures with an HTML width, centered blocks, alert boxes such as `> [!NOTE]`, badges and tables with pictures
* Copy and paste with other programs, including pictures, and a right-click menu with formatting, alignment, text size and more
* A small toolbar over text you select with the mouse, for the formatting you reach for most
* Drawings (SVG) and pictures from the web, including a row of badges, shown in the page. Web pictures wait for your agreement, as in a mail program
* Paragraphs, headings and pictures can sit on the left, in the middle or on the right. The side is saved as a `<div align="center">` wrapper, so other Markdown viewers such as GitHub show it too
* Markdown typed by hand turns into formatting, so `## ` makes a heading and `**bold**` makes **bold**

### Working

* A home page with your recent documents, a greeting that suits the time of day, and a tip. Markup starts there when it is not opening a file
* Outline, find and replace, undo and redo, zoom and word count
* A Markdown source view, and an option to reveal markers on hover
* Light and dark themes, or follow your system and change with it
* A settings window with pages for appearance, editing, start up, updates and AI access
* Lexend by default, or any font on your computer
* HTML export

<details>
<summary><b>Keyboard shortcuts</b></summary>

<br>

Use <kbd>⌘</kbd> on macOS and <kbd>Ctrl</kbd> on Windows and Linux.

| Action | Keys |
| :-- | :-- |
| Bold, italic, inline code | <kbd>B</kbd> <kbd>I</kbd> <kbd>E</kbd> |
| Strikethrough | <kbd>Shift</kbd> <kbd>X</kbd> |
| Link | <kbd>K</kbd> |
| Paragraph, headings 1 to 6 | <kbd>0</kbd>, <kbd>1</kbd> to <kbd>6</kbd> |
| Numbered, bulleted, task list | <kbd>Shift</kbd> <kbd>7</kbd> <kbd>8</kbd> <kbd>9</kbd> |
| Quote, code block | <kbd>Shift</kbd> <kbd>Q</kbd>, <kbd>Shift</kbd> <kbd>K</kbd> |
| Align left, center, right | <kbd>Shift</kbd> <kbd>L</kbd>, <kbd>Shift</kbd> <kbd>E</kbd>, <kbd>Shift</kbd> <kbd>R</kbd> |
| Find and replace | <kbd>F</kbd> |
| Markdown source | <kbd>/</kbd> |
| Outline | <kbd>Shift</kbd> <kbd>O</kbd> |
| Settings | <kbd>,</kbd> |

</details>

## Updates

Markup looks for a newer version on this project's GitHub releases when it starts and every few hours after that. When there is one, a notice shows what is new.

With **Install updates automatically** on, Markup downloads the new version in the background, checks it against the checksum published with that release, and installs it when you close Markup. You can also restart into it from the notice. Both choices, and a **Check now** button, are in **Settings**.

| Copy | What happens |
| :-- | :-- |
| Windows, installed with the setup file | Replaces itself |
| macOS, `Markup.app` | Replaces itself |
| Linux, the AppImage | Replaces itself |
| The Windows zip, a machine wide install, or anything else | Shows what is new and opens the download page |

Markup contacts only github.com for this, and sends nothing but a generic program name. Turn off **Check for updates automatically** to stop it.

## Pictures from the web

A picture on the web tells the site that has it that you opened the page, and shows it your network address. So Markup blocks them, shows their descriptions in their place, and asks with a bar above the page: load them for this document, always load from these sites, or keep them blocked. **Settings > Web pictures** can ask each time, never load them, or always load them, and lists the sites you trust.

When you do load them:

* Only secure addresses (`https`) are used, and nothing is sent but the address of the picture. There are no cookies and no details about you.
* Addresses on this computer or its network are never loaded, even when a public name points there or a redirect leads there.
* Pictures are limited in size and time. Drawings cannot read your files or load other pictures.

## Your files

Markup reads a file into pieces and remembers the original text of each one. Pieces you leave alone are saved exactly as they were. Markdown that Markup does not model, such as footnote definitions and HTML other than pictures and aligned paragraphs, appears as raw text and is kept as it is.

Saving writes a new file and then swaps it in, so a failure never leaves you with half a document. If another program changed the file first, Markup asks before replacing it.

## AI access

AI access is **off until you turn it on** in the AI menu, which also shows the configuration to paste into your assistant.

| Tools | Purpose |
| :-- | :-- |
| `get_document` `get_outline` `get_selection` `find_text` | Read the open document |
| `insert_blocks` `replace_blocks` `delete_blocks` `replace_text` | Edit it |
| `undo` `save_document` | Undo a change, or save to the existing file |

* Every edit is one undo step.
* Every edit names the revision it was based on, so an assistant cannot overwrite changes it has not seen.
* The channel listens on this computer only, and needs a token stored with your settings.
* In an AppImage the server is started with `Markup.AppImage --mcp`, and the AI menu shows that configuration.

## Build it yourself

Install [Rust](https://rustup.rs), then:

```sh
cargo build -r
```

This makes `markup`, the editor, and `markup-mcp`, the MCP server. On macOS, `scripts/bundle-macos.sh` makes `Markup.app`. Linux also needs the development packages for Wayland, xkbcommon and OpenGL. `scripts/package-linux.sh` makes the AppImage. The greetings and tips on the home page are in [`assets/messages.txt`](assets/messages.txt). Maintainers can read how releases are built and published in [`docs/releasing.md`](docs/releasing.md).

| Crate | Purpose |
| :-- | :-- |
| [`markup-core`](crates/markup-core) | Document model, Markdown reader and writer, editing commands. No GUI. |
| [`markup-app`](crates/markup-app) | The editor window, built on [egui](https://github.com/emilk/egui) |
| [`markup-mcp`](crates/markup-mcp) | The MCP server, built on [rmcp](https://github.com/modelcontextprotocol/rust-sdk) |

## License

Markup is free for noncommercial use under the [PolyForm Noncommercial License 1.0.0](LICENSE.md).

[Lexend](https://github.com/googlefonts/lexend) is used under the SIL Open Font License, and [Material Icons](https://github.com/google/material-design-icons) under the Apache License 2.0. Both texts are in [`licenses`](licenses).
