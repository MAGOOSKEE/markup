## Markup 0.1.1a

The second release of Markup. Markup 0.1.0a offers it as an update. Downloads are named with the program version, 0.1.1.

### Highlights

* Copy, cut and paste now work with other programs, using the usual shortcuts or the new right-click menu
* The right-click menu has copy and paste, formatting, headings and lists, alignment, inserting, table editing, text size, find and the Markdown source, and link actions over a link
* Pictures on the clipboard can be pasted into a saved document, and are saved beside it
* Text that is pasted keeps the spaces around it
* Pages written for GitHub now show as pages: pictures written as HTML with a width, centered blocks written as `<p align>`, alert boxes such as `> [!NOTE]`, tables with pictures in them, and pictures written among text as readable labels
* Exported HTML keeps those pictures, alignment and alert boxes
* Pictures from the web, such as badges, can be loaded after you agree. A bar on the page asks, like a mail program does, and you can load them for that document or always from a site. Settings has the choice of asking, never or always, and the list of sites you trust
* Drawings (SVG) are shown, both on this computer and from the web, including the text in them
* Pictures that sit among text, such as a row of badges, are drawn there instead of shown as labels
* Pictures in a table cell are sized to their column, so a table of screenshots fits the page
* Selecting text with the mouse brings up a small toolbar over it, as in Word, with the text style, bold, italic, strikethrough, code, link, lists, quote and alignment. The right-click menu still has everything

### Downloads

| Platform | File |
| :-- | :-- |
| macOS 11 or later, Intel and Apple silicon | `Markup-0.1.1-macos-universal.dmg` |
| Windows 10 or later, 64-bit, installer | `Markup-0.1.1-windows-x86_64-setup.exe` |
| Windows 10 or later, 64-bit, no install | `Markup-0.1.1-windows-x86_64.zip` |
| Linux, 64-bit | `Markup-0.1.1-linux-x86_64.AppImage` |

`SHA256SUMS.txt` lists a checksum for each file.

### Known limits

* Releases are not signed by Apple or Microsoft, so the first launch shows a warning
* Pictures from the web load only after you agree, only over a secure address, and never from this computer or its network. Until then they are shown as labels
* HTML other than pictures and aligned paragraphs, such as `<details>`, is still shown and edited as raw text

## Markup 0.1.0a

The first release of Markup, a graphical Markdown editor. Downloads are named with the program version, 0.1.0.

### Highlights

* Edit a formatted page while the file stays plain Markdown
* Headings, inline styles, links, lists, tasks, quotes, tables, code blocks and pictures
* Align paragraphs, headings and pictures left, center or right
* A home page with recent documents, a greeting that suits the time of day, and tips
* A welcome tour, which you can open from the home page or the Help menu
* Light, dark or follow the system theme, which changes while Markup is open
* A settings window with the theme, font, size, zoom, typing behavior, outline and startup choices
* An About window with the logo
* Update notices that show what is new, with optional automatic downloads and installs
* Linux downloads are an AppImage, which can update itself
* Formatting as you type, a Markdown source view, and optional hover reveal
* Unedited parts of a file are saved byte for byte
* Outline, find and replace, font choice and HTML export
* Optional AI access through an MCP server, off by default

### Downloads

| Platform | File |
| :-- | :-- |
| macOS 11 or later, Intel and Apple silicon | `Markup-0.1.0-macos-universal.dmg` |
| Windows 10 or later, 64-bit, installer | `Markup-0.1.0-windows-x86_64-setup.exe` |
| Windows 10 or later, 64-bit, no install | `Markup-0.1.0-windows-x86_64.zip` |
| Linux, 64-bit | `Markup-0.1.0-linux-x86_64.AppImage` |

`SHA256SUMS.txt` lists a checksum for each file.

### Known limits

* Releases are not signed by Apple or Microsoft, so the first launch shows a warning
* Pictures are shown from disk only, never from the web
* Raw HTML blocks and footnote definitions are edited as raw text
* Windows and Linux builds pass the automated tests but have had little hands-on testing
* Updates are checked against the checksum list on the same release. They are not signed by a separate key
* Only the Windows setup install, `Markup.app` and the AppImage can replace themselves
