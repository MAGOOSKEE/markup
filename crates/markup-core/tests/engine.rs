use markup_core::api::{self, Request};
use markup_core::*;

const SAMPLE: &str = r#"---
title: Sample
---

Setext Title
============

Some *emphasis*, __strong__, ~~gone~~, `code` and [a link](https://example.com "Title").
Soft wrapped line with a hard  
break and <kbd>html</kbd> and a note[^1].

* star bullet
* second
    1. nested
    2. items

- [ ] todo
- [x] done

1) paren
2) list

> quoted *text*
> > deeper

| a | b |
|:--|--:|
| 1 | `x\|y` |

```rust
fn main() {}
```

    indented code

![alt](pic.png)

***

<div>raw html</div>

[ref]: https://example.com/ref
See [ref] here.

[^1]: The note.


Trailing paragraph without newline"#;

#[test]
fn untouched_files_are_byte_identical() {
    let cases = [
        "",
        "\n",
        "\n\n",
        "a",
        "a\n",
        "\n\n# x\n\n\n\ny\n\n",
        "a\r\nb\r\n\r\n- c\r\n",
        "\u{feff}# bom\n",
        "a\r\nmixed\n",
        "- a\n\n\n- b\n",
        "* a\n\n- b\n",
        "[x]: y\n",
        "\t code\n",
        "a\n[x]: y",
        SAMPLE,
    ];
    for case in cases {
        assert_eq!(to_markdown(&parse(case)), case, "{case:?}");
    }
}

#[test]
fn sample_is_modelled() {
    let doc = parse(SAMPLE);
    let has = |f: &dyn Fn(&Kind) -> bool| doc.blocks.iter().any(|b| f(&b.kind));
    assert!(has(&|k| matches!(k, Kind::Heading(1))));
    assert!(has(&|k| matches!(k, Kind::Table { .. })));
    assert!(has(&|k| matches!(k, Kind::Code { .. })));
    assert!(has(&|k| matches!(k, Kind::Image { .. })));
    let items = doc.blocks.iter().filter(|b| b.list.is_some()).count();
    assert_eq!(items, 8);
    let para = doc.blocks.iter().find(|b| b.cells[0].text().starts_with("Some")).expect("paragraph");
    assert_eq!(para.kind, Kind::Paragraph);
    assert!(doc.blocks.iter().any(|b| b.quote == 2));
}

#[test]
fn editing_one_block_leaves_the_rest_alone() {
    let mut e = Editor::from_markdown("Title\n=====\n\n* one\n* two\n\n\nlast __bold__ text\n");
    let end = e.end_pos();
    e.collapse(end);
    e.insert_text("!");
    assert_eq!(e.markdown(), "Title\n=====\n\n* one\n* two\n\nlast **bold** text!\n");
    assert!(e.is_dirty());
    e.undo();
    assert_eq!(e.markdown(), "Title\n=====\n\n* one\n* two\n\n\nlast __bold__ text\n");
    assert!(!e.is_dirty());
}

fn type_in(e: &mut Editor, text: &str) {
    for c in text.chars() {
        if c == '\n' { e.enter() } else { e.insert_text(&c.to_string()) }
    }
}

#[test]
fn typing_markdown_formats_as_you_go() {
    let mut e = Editor::default();
    type_in(
        &mut e,
        "# Hello\nSome **bold** and *it* and `code` ~~no~~.\n- one\ntwo\n\n1. first\nsecond\n\n[ ] task\n\n> quote\n\n```rs\nlet x = 1;",
    );
    assert_eq!(
        e.markdown(),
        "# Hello\n\nSome **bold** and _it_ and `code` ~~no~~.\n\n- one\n- two\n\n1. first\n2. second\n\n- [ ] task\n\n> quote\n\n```rs\nlet x = 1;\n```\n"
    );
}

#[test]
fn lists_indent_split_and_outdent() {
    let mut e = Editor::default();
    type_in(&mut e, "- a\nb");
    e.tab(false);
    type_in(&mut e, "\nc");
    e.tab(true);
    assert_eq!(e.markdown(), "- a\n  - b\n- c\n");
    e.collapse(Pos::new(2, 0, 0));
    e.backspace(false);
    assert_eq!(e.markdown(), "- a\n  - b\n\nc\n");
}

#[test]
fn selection_formatting_and_deletion_across_blocks() {
    let mut e = Editor::from_markdown("first para\n\nsecond para\n\nthird\n");
    e.select(Pos::new(0, 0, 6), Pos::new(1, 0, 6));
    e.run(Command::Toggle(Mark::Bold));
    assert_eq!(e.markdown(), "first **para**\n\n**second** para\n\nthird\n");
    e.backspace(false);
    assert_eq!(e.markdown(), "first  para\n\nthird\n");
    e.undo();
    e.undo();
    assert_eq!(e.markdown(), "first para\n\nsecond para\n\nthird\n");
}

#[test]
fn tables_edit() {
    let mut e = Editor::default();
    e.run(Command::Table { rows: 2, cols: 2 });
    e.insert_text("A");
    e.tab(false);
    e.insert_text("B|C");
    e.tab(false);
    e.insert_text("1");
    e.tab(false);
    e.insert_text("2");
    e.tab(false);
    e.insert_text("3");
    e.run(Command::AlignColumn(Align::Right));
    assert_eq!(
        e.markdown(),
        "|   A | B\\|C |\n| --: | ---- |\n|   1 | 2    |\n|   3 |      |\n"
            .replace("|   A", "| A  ")
            .replace("|   1", "| 1  ")
            .replace("|   3", "| 3  ")
    );
    e.run(Command::DeleteColumn);
    assert_eq!(e.doc.blocks[0].cells.len(), 3);
}

#[test]
fn copy_and_paste_keeps_structure() {
    let mut e = Editor::from_markdown("# Head\n\n- a **b**\n- c\n");
    e.select_all();
    let text = e.copy().expect("selection");
    assert_eq!(text, "# Head\n\n- a **b**\n- c");
    let mut f = Editor::default();
    f.paste(&text);
    assert_eq!(f.markdown(), "# Head\n\n- a **b**\n- c\n");
    e.cut();
    assert_eq!(e.markdown().trim(), "#");
}

#[test]
fn typed_markdown_stays_as_typed_when_autoformat_is_off() {
    let mut e = Editor::default();
    e.autoformat = false;
    type_in(&mut e, "## not a heading and **not bold**");
    assert_eq!(e.doc.blocks[0].kind, Kind::Paragraph);
    assert_eq!(e.doc.blocks[0].cells[0].text(), "## not a heading and **not bold**");
    e.autoformat = true;
    e.select_all();
    e.insert_text("x");
    type_in(&mut e, "\n## head");
    assert_eq!(e.doc.blocks[1].kind, Kind::Heading(2));
}

/// The kinds of thing a project page on GitHub is made of, written the way people write them.
const PROJECT_PAGE: &str = "<div align=\"center\">

<img src=\"docs/banner.png\" width=\"820\" alt=\"The banner\">

**A short line under the banner.**

[![Release](https://img.shields.io/release.svg)](https://github.com/o/r/releases) ![Platforms](https://img.shields.io/p.svg)

<img src=\"docs/home.png\" width=\"400\" alt=\"The home page\">

</div>

> [!IMPORTANT]
> **Read this first.** The software is not included.

| Library | Mappings |
|---|---|
| ![Games](docs/games.png) | ![Emulators](docs/emulators.png) |

<p align=\"center\"><img src=\"docs/small.png\" width=\"120\" alt=\"Small\"></p>

<p align=\"right\">Back to <a href=\"#top\">top</a></p>

Plain text after it all.
";

#[test]
fn a_project_page_is_modelled_and_saved_exactly() {
    let doc = parse(PROJECT_PAGE);
    assert!(doc.blocks.iter().all(|b| b.kind != Kind::Raw), "nothing is left as raw text");
    let pictures: Vec<(String, Option<u32>)> = doc
        .blocks
        .iter()
        .filter_map(|b| match &b.kind {
            Kind::Image { url, width, .. } => Some((url.clone(), *width)),
            _ => None,
        })
        .collect();
    assert_eq!(
        pictures,
        [
            ("docs/banner.png".to_owned(), Some(820)),
            ("docs/home.png".to_owned(), Some(400)),
            ("docs/small.png".to_owned(), Some(120)),
        ]
    );
    assert_eq!(
        doc.blocks.iter().filter(|b| b.aligned() == Align::Center).count(),
        5,
        "the wrapper and the one line paragraph"
    );
    assert!(doc.blocks.iter().any(|b| matches!(b.kind, Kind::Table { .. })), "a table with pictures in its cells");
    assert_eq!(to_markdown(&doc), PROJECT_PAGE);
}

#[test]
fn html_pictures_are_read_and_written_with_their_width() {
    let doc = parse("<img src=\"a b.png\" width=\"300\" alt=\"Tom &amp; &quot;Jerry&quot;\" title=\"T\">\n");
    let Kind::Image { url, title, width } = &doc.blocks[0].kind else { panic!("a picture") };
    assert_eq!((url.as_str(), title.as_str(), *width), ("a b.png", "T", Some(300)));
    assert_eq!(doc.blocks[0].cells[0].text(), "Tom & \"Jerry\"");
    // Changing the side rewrites the block, and the width and the awkward text must survive.
    let mut e = Editor::from_markdown("<img src=\"a b.png\" width=\"300\" alt=\"Tom &amp; Jerry\">\n");
    e.run(Command::AlignBlock(Align::Center));
    let text = e.markdown();
    assert!(text.contains("<img src=\"a b.png\" width=\"300\" alt=\"Tom &amp; Jerry\">"), "{text}");
    let back = Editor::from_markdown(&text);
    assert_eq!(back.doc.blocks[0].aligned(), Align::Center);
    assert_eq!(back.markdown(), text);
}

#[test]
fn html_pictures_the_editor_cannot_write_back_stay_raw() {
    for case in [
        "<img src=\"a.png\" width=\"50%\">\n",
        "<img src=\"a.png\" height=\"40\">\n",
        "<img src=\"a.png\" class=\"x\">\n",
        "<img src=\"a.png\" src=\"b.png\">\n",
        "<img alt=\"no source\">\n",
        "<img src=a.png>\n",
        "<img src=\"a.png\" width=\"0\">\n",
        "<imgx src=\"a.png\">\n",
    ] {
        let doc = parse(case);
        assert!(doc.blocks.iter().all(|b| b.kind == Kind::Raw), "{case:?} is read as {:?}", doc.blocks[0].kind);
        assert_eq!(to_markdown(&doc), case);
    }
}

#[test]
fn alerts_are_read_written_and_edited() {
    let source = "> [!WARNING]\n> **Careful.** This is a warning.\n\nAfter.\n";
    let doc = parse(source);
    assert_eq!(doc.blocks[0].alert_kind(), Some(AlertKind::Warning));
    assert_eq!(doc.blocks[0].quote, 1);
    assert_eq!(doc.blocks[1].alert_kind(), None);
    assert_eq!(to_markdown(&doc), source);
    // A change to the text keeps the box.
    let mut e = Editor::from_markdown(source);
    e.collapse(Pos::new(0, 0, 0));
    e.insert_text("Hi ");
    let text = e.markdown();
    assert!(text.starts_with("> [!WARNING]\n> "), "{text}");
    assert!(text.contains("Hi Careful."), "{text}");
    assert_eq!(Editor::from_markdown(&text).doc.blocks[0].alert_kind(), Some(AlertKind::Warning));
    // A new line inside it does not start a second box.
    e.collapse(e.end_pos());
    let end = Pos::new(0, 0, e.cell_len(0, 0));
    e.collapse(end);
    e.enter();
    type_in(&mut e, "More.");
    let text = e.markdown();
    assert_eq!(text.matches("[!WARNING]").count(), 1, "{text}");
    assert_eq!(Editor::from_markdown(&text).doc.blocks[1].quote, 1);
    // Turning the quote off removes the box with it.
    e.collapse(Pos::new(0, 0, 0));
    e.run(Command::Quote);
    assert!(!e.markdown().contains("[!"));
}

#[test]
fn every_kind_of_alert_is_kept() {
    for kind in AlertKind::ALL {
        let source = format!("> [!{}]\n> Text here.\n", kind.marker());
        let doc = parse(&source);
        assert_eq!(doc.blocks[0].alert_kind(), Some(kind), "{source:?}");
        assert_eq!(to_markdown(&doc), source);
    }
    // A custom title is not modelled, so it stays exactly as it was.
    let titled = "> [!NOTE] My own title\n> Text.\n";
    assert_eq!(to_markdown(&parse(titled)), titled);
}

#[test]
fn pictures_alone_in_table_cells_and_headings_keep_their_structure() {
    let table = "| a |\n| --- |\n| ![x](p.png) |\n";
    let doc = parse(table);
    assert!(matches!(doc.blocks[0].kind, Kind::Table { .. }), "{:?}", doc.blocks[0].kind);
    assert_eq!(to_markdown(&doc), table);
    let mut e = Editor::from_markdown(table);
    e.collapse(Pos::new(0, 0, 0));
    e.insert_text("Name");
    assert!(e.markdown().contains("| Name"), "{}", e.markdown());
    assert!(e.markdown().contains("![x](p.png)"));
}

#[test]
fn centered_text_in_html_can_be_edited_and_comes_back_as_a_wrapper() {
    let mut e = Editor::from_markdown("<p align=\"center\">Hello **there**</p>\n");
    assert_eq!(e.doc.blocks[0].aligned(), Align::Center);
    e.collapse(Pos::new(0, 0, 0));
    e.insert_text("Oh, ");
    assert_eq!(e.markdown(), "<div align=\"center\">\n\nOh, Hello **there**\n\n</div>\n");
}

#[test]
fn a_word_pasted_with_its_spaces_keeps_them() {
    let mut e = Editor::from_markdown(
        "one three
",
    );
    e.collapse(Pos::new(0, 0, 4));
    e.paste("two ");
    assert_eq!(e.doc.blocks[0].cells[0].text(), "one two three");
    e.collapse(Pos::new(0, 0, 0));
    e.paste("  lead");
    assert_eq!(e.doc.blocks[0].cells[0].text(), "  leadone two three");
    // Spaces alone are pasted as spaces, and Markdown on one line still becomes formatting.
    let mut f = Editor::from_markdown(
        "ab
",
    );
    f.collapse(Pos::new(0, 0, 1));
    f.paste("   ");
    assert_eq!(f.doc.blocks[0].cells[0].text(), "a   b");
    f.paste(" **x** ");
    assert!(f.doc.blocks[0].cells[0].runs.iter().any(|r| r.style.bold && r.text == "x"));
    assert_eq!(f.doc.blocks[0].cells[0].text(), "a    x b");
}

#[test]
fn exported_pages_keep_html_pictures_alignment_and_alerts() {
    let html = to_html(PROJECT_PAGE, "page");
    assert!(html.contains("<img src=\"docs/banner.png\" width=\"820\" alt=\"The banner\">"), "{html}");
    assert!(html.contains("<img src=\"docs/small.png\" width=\"120\" alt=\"Small\">"), "{html}");
    assert!(html.contains("text-align:center") && html.contains("text-align:right"), "{html}");
    assert!(html.contains("markdown-alert-important"), "the alert box");
    assert!(html.contains("<img src=\"docs/games.png\" alt=\"Games\" />"), "pictures in table cells");
    assert!(html.contains("Back to") && html.contains("Plain text after it all."), "{html}");
    assert!(!html.contains("MARKUP-") && !html.contains("<div align"), "{html}");
}

#[test]
fn pictures_among_text_are_read_for_their_address_and_words() {
    let md = markup_core::parse::inline_picture;
    let p = md("![Latest release](https://img.shields.io/x.svg?a=1&b=2)").expect("markdown picture");
    assert_eq!(
        (p.alt.as_str(), p.url.as_str(), p.alt_start),
        ("Latest release", "https://img.shields.io/x.svg?a=1&b=2", Some(2))
    );
    assert_eq!(md("![](a.png)").expect("no words").alt, "");
    assert_eq!(md("![t](<my pic.png> \"Title\")").expect("angle brackets").url, "my pic.png");
    assert_eq!(md("![t](p.png \"Title\")").expect("a title").url, "p.png");
    let h = md("<IMG SRC='https://a.example/p.png' Alt=\"Tom &amp; Jerry\" width=10>").expect("html picture");
    assert_eq!((h.alt.as_str(), h.url.as_str()), ("Tom & Jerry", "https://a.example/p.png"));
    assert!(
        md("plain text").is_none() && md("![no end").is_none() && md("<imgx src='a'>").is_some_and(|p| p.url == "a")
    );
}

#[test]
fn a_document_lists_each_picture_from_the_web_once_and_ignores_local_ones() {
    let doc = parse(
        "![local](docs/a.png)\n\n![web](https://a.example/p.svg)\n\n[![badge](https://b.example/b.svg)](https://c.example) and ![again](https://a.example/p.svg) \
         and <img src=\"//d.example/x.png\"> and ![plain](http://e.example/y.png)\n\n<img src=\"https://f.example/z.png\" width=\"50\" alt=\"z\">\n",
    );
    assert_eq!(
        doc.web_pictures(),
        [
            "https://a.example/p.svg",
            "https://b.example/b.svg",
            "https://d.example/x.png",
            "http://e.example/y.png",
            "https://f.example/z.png"
        ]
    );
}

#[test]
fn web_addresses_and_their_hosts_are_read_carefully() {
    assert_eq!(web_address("  https://a.example/x  ").as_deref(), Some("https://a.example/x"));
    assert_eq!(web_address("//a.example/x").as_deref(), Some("https://a.example/x"));
    assert_eq!(web_address("HTTP://A.example/x").as_deref(), Some("HTTP://A.example/x"));
    for not_web in ["docs/a.png", "C:\\a.png", "file:///a.png", "data:image/png;base64,AAAA", "ftp://a.example/x", ""] {
        assert!(web_address(not_web).is_none(), "{not_web:?}");
    }
    let host = |u: &str| web_host(u);
    assert_eq!(host("https://Img.Shields.io/badge/a-b").as_deref(), Some("img.shields.io"));
    assert_eq!(host("https://a.example:8443/x").as_deref(), Some("a.example"));
    assert_eq!(host("https://a.example.:443/x").as_deref(), Some("a.example"));
    assert_eq!(host("https://[::1]:80/x").as_deref(), Some("::1"));
    assert_eq!(host("https://a.example?x=1").as_deref(), Some("a.example"));
    assert_eq!(host("https://user:pw@a.example/x"), None, "a name and password in the address");
    assert_eq!(host("https://evil.example@good.example/x"), None);
    assert_eq!(host("https:///x"), None);
    assert_eq!(host("not an address"), None);
}

const CENTERED: &str = "Before

<div align=\"center\">

# Welcome

![logo](logo.png)

Some *text*.

</div>

After
";

#[test]
fn alignment_wrappers_are_read_and_kept_byte_for_byte() {
    for case in [
        CENTERED,
        "<div align=\"right\">

Text

</div>
",
        "<div align=\"left\">

Text

</div>",
    ] {
        assert_eq!(to_markdown(&parse(case)), case, "{case:?}");
    }
    let doc = parse(CENTERED);
    let sides: Vec<Align> = doc.blocks.iter().map(|b| b.aligned()).collect();
    assert_eq!(sides, [Align::None, Align::Center, Align::Center, Align::Center, Align::None]);
    assert!(matches!(doc.blocks[2].kind, Kind::Image { .. }));
}

#[test]
fn other_wrappers_stay_raw() {
    for case in [
        "<div align=\"center\">

- a
- b

</div>
",
        "<div align=\"center\">

> quote

</div>
",
        "<div align=\"center\">
tight
</div>
",
        "<div align=\"justify\">

text

</div>
",
        "<div align=\"center\">

text
",
        "<div align=\"center\">

</div>
",
    ] {
        let doc = parse(case);
        assert!(doc.blocks.iter().all(|b| b.aligned() == Align::None), "{case:?}");
        assert_eq!(to_markdown(&doc), case, "{case:?}");
    }
}

#[test]
fn align_command_moves_paragraphs_headings_and_pictures() {
    let mut e = Editor::from_markdown(
        "# Head

![alt](a.png)

- item

text
",
    );
    e.select_all();
    e.run(Command::AlignBlock(Align::Center));
    // The list item cannot be aligned and is written as before.
    assert_eq!(
        e.markdown(),
        "<div align=\"center\">

# Head

</div>

<div align=\"center\">

![alt](a.png)

</div>

- item

<div align=\"center\">

text

</div>
"
    );
    assert_eq!(e.doc.blocks.iter().filter(|b| b.aligned() == Align::Center).count(), 3);
    e.run(Command::AlignBlock(Align::Right));
    assert!(e.markdown().contains(
        "<div align=\"right\">

# Head"
    ));
    e.run(Command::AlignBlock(Align::Left));
    assert_eq!(
        e.markdown(),
        "# Head

![alt](a.png)

- item

text
"
    );
    e.undo();
    e.undo();
    e.undo();
    assert_eq!(
        e.markdown(),
        "# Head

![alt](a.png)

- item

text
"
    );
    assert!(!e.is_dirty());
}

#[test]
fn aligned_text_survives_editing_and_a_second_read() {
    let mut e = Editor::from_markdown(CENTERED);
    e.collapse(Pos::new(3, 0, 4));
    e.insert_text("!");
    e.enter();
    type_in(&mut e, "next");
    assert!(e.is_dirty());
    let text = e.markdown();
    assert_eq!(e.block_align(), Align::Center);
    let back = Editor::from_markdown(&text);
    let sides: Vec<Align> = back.doc.blocks.iter().map(|b| b.aligned()).collect();
    assert_eq!(sides, [Align::None, Align::Center, Align::Center, Align::Center, Align::Center, Align::None]);
    assert_eq!(back.markdown(), text);
    // One wrapper holds the neighbours that share a side.
    assert_eq!(text.matches("<div").count(), 1);
}

#[test]
fn becoming_a_list_or_quote_drops_the_alignment() {
    let mut e = Editor::from_markdown(
        "<div align=\"center\">

text

</div>
",
    );
    e.run(Command::Bullets);
    assert_eq!(
        e.markdown(),
        "- text
"
    );
    e.run(Command::Bullets);
    assert_eq!(
        e.markdown(),
        "text
"
    );
}

#[test]
fn alignment_copies_and_pastes() {
    let mut e = Editor::from_markdown(CENTERED);
    e.select_all();
    let text = e.copy().expect("selection");
    let mut f = Editor::default();
    f.paste(&text);
    // Pasted blocks are written fresh, which spells emphasis with underscores.
    assert_eq!(f.markdown(), CENTERED.replace("*text*", "_text_"));
    // Text from elsewhere is read the same way.
    let mut g = Editor::default();
    g.paste(
        "<div align=\"right\">

hello

</div>",
    );
    assert_eq!(g.doc.blocks[0].aligned(), Align::Right);
}

#[test]
fn html_export_turns_wrappers_into_text_align() {
    let html = to_html(CENTERED, "t");
    assert!(html.contains("<div style=\"text-align:center\">"), "{html}");
    assert!(html.contains("<h1>Welcome</h1>"));
    assert!(html.contains("<img src=\"logo.png\""));
    assert!(html.contains("</div>"));
    assert!(!html.contains("MARKUP-ALIGN"));
    assert!(!html.contains("<div align"));
    assert!(
        !to_html(
            "# plain
", "t"
        )
        .contains("<div")
    );
}

#[test]
fn api_rejects_stale_edits_and_undoes_in_one_step() {
    let mut e = Editor::from_markdown("one\n\ntwo\n");
    let r = e.revision;
    api::handle(&mut e, Request::InsertBlocks { revision: r, index: 1, markdown: "## mid\n\ntext".into() })
        .expect("insert");
    assert_eq!(e.markdown(), "one\n\n## mid\n\ntext\n\ntwo\n");
    assert!(api::handle(&mut e, Request::DeleteBlocks { revision: r, start: 0, end: 1 }).is_err());
    let r = e.revision;
    assert!(api::handle(&mut e, Request::DeleteBlocks { revision: r, start: 3, end: 9 }).is_err());
    api::handle(&mut e, Request::Undo { revision: r }).expect("undo");
    assert_eq!(e.markdown(), "one\n\ntwo\n");
}

/// Small deterministic generator so failures can be reproduced.
struct Rng(u64);
impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

fn random_text(r: &mut Rng) -> RichText {
    let words = [
        "foo", "bar", "a*b", "x_y", "1. z", "# h", "- d", "end!", "(p)", "<t>", "a & b", "[q]", "c\\d", "é", " ", "`",
        "~", "+", "&amp;", "!", "=", ">",
    ];
    let mut out = RichText::default();
    for _ in 0..1 + r.below(5) {
        let mut s = Style::default();
        match r.below(8) {
            0 => s.bold = true,
            1 => s.italic = true,
            2 => s.strike = true,
            3 => s.code = true,
            4 => {
                s.bold = true;
                s.italic = true;
            }
            5 => s.link = Some(Link { url: "u".into(), title: String::new() }),
            _ => {}
        }
        for _ in 0..1 + r.below(3) {
            let w = words[r.below(words.len())];
            out.push(w, s.clone());
        }
    }
    out
}

/// Visible text must survive a save and reload, whatever the formatting.
#[test]
fn random_text_survives_saving() {
    let mut r = Rng(0x9e3779b97f4a7c15);
    let mut text_fail = 0;
    let mut style_fail = 0;
    let total = 20_000;
    for _ in 0..total {
        let text = random_text(&mut r);
        let b = Block::new(Kind::Paragraph, text.clone());
        let md = write::fragment(&[b]);
        let back = parse(&md);
        let squash = |s: String| s.split_whitespace().collect::<Vec<_>>().join(" ");
        let got: Vec<String> = back.blocks.iter().map(|b| b.cells[0].text()).collect();
        let modelled = back.blocks.len() == 1 && back.blocks[0].kind == Kind::Paragraph;
        if squash(text.text()) != squash(got.join("\n")) {
            if text_fail < 12 {
                println!("TEXT {:?}\n  md {md:?}\n  got {got:?}", text.runs);
            }
            text_fail += 1;
        } else if !text.is_empty() && !modelled && !text.text().trim().is_empty() {
            style_fail += 1;
        }
    }
    println!("text {text_fail} style {style_fail} of {total}");
    assert_eq!((text_fail, style_fail), (0, 0));
}

/// Random editing must never panic, undo must return to the start, and saved text must reload.
#[test]
fn random_editing_is_safe() {
    let mut r = Rng(0x2545f4914f6cdd1d);
    let mut lost = 0;
    for round in 0..3000 {
        let start = if round % 2 == 0 { SAMPLE } else { "a\n" };
        let mut e = Editor::from_markdown(start);
        for _ in 0..80 {
            let n = e.doc.blocks.len() + 1;
            let a = Pos::new(r.below(n), r.below(6), r.below(30));
            let b = if r.below(2) == 0 { a } else { Pos::new(r.below(n), r.below(6), r.below(30)) };
            if r.below(3) > 0 {
                e.select(a, b);
            }
            match r.below(30) {
                0..=5 => e.insert_text(["x", " ", "*", "`", "# ", "~", ")", "word", "é"][r.below(9)]),
                6..=8 => e.enter(),
                9..=11 => e.backspace(r.below(2) == 0),
                12 | 13 => e.delete_forward(r.below(2) == 0),
                14 => e.line_break(),
                15 => e.tab(r.below(2) == 0),
                16 => e.run(Command::Toggle([Mark::Bold, Mark::Italic, Mark::Strike, Mark::Code][r.below(4)])),
                17 => e.run([Command::Bullets, Command::Numbers, Command::Tasks, Command::Quote][r.below(4)].clone()),
                18 => e.run(Command::Heading(1 + r.below(6) as u8)),
                19 => e.run([Command::Code, Command::Rule, Command::Paragraph][r.below(3)].clone()),
                20 => e.run(Command::Table { rows: 2, cols: 3 }),
                21 => e.run(
                    [
                        Command::RowAbove,
                        Command::RowBelow,
                        Command::DeleteRow,
                        Command::ColumnLeft,
                        Command::ColumnRight,
                        Command::DeleteColumn,
                        Command::DeleteTable,
                    ][r.below(7)]
                    .clone(),
                ),
                22 => e.run([Command::Indent, Command::Outdent, Command::ClearFormatting][r.below(3)].clone()),
                23 => e.run(Command::Link(Some("https://example.com".into()))),
                24 => {
                    if let Some(t) = e.copy() {
                        e.paste(&t);
                    }
                }
                25 => {
                    e.cut();
                }
                26 => e.paste("- a\n- b\n\n| x |\n|---|\n| y |"),
                27 => e.paste_plain("one\ntwo"),
                28 => {
                    e.undo();
                }
                _ => {
                    e.redo();
                }
            }
            assert!(!e.doc.blocks.is_empty());
            for b in &e.doc.blocks {
                assert_eq!(b.cells.len() % b.columns(), 0);
            }
            assert_eq!(e.clamp(e.head), e.head);
        }
        let text = e.markdown();
        let back = parse(&text);
        assert_eq!(to_markdown(&back), text);
        if start != SAMPLE {
            let visible = |d: &Document| -> String {
                let cells = d.blocks.iter().flat_map(|b| &b.cells);
                cells.flat_map(|c| c.text().chars().collect::<Vec<_>>()).filter(|c| !c.is_whitespace()).collect()
            };
            if visible(&e.doc) != visible(&back) {
                lost += 1;
                if lost < 8 {
                    println!("LOST\n  had {}\n  got {}\n  md {text:?}", visible(&e.doc), visible(&back));
                }
            }
        }
        while e.undo() {}
        assert_eq!(e.markdown(), start);
    }
    assert_eq!(lost, 0, "documents whose text changed on reload");
}

#[test]
fn editing_an_item_keeps_the_bullet_style() {
    let mut e = Editor::from_markdown("* a\n  * b\n* c\n");
    e.collapse(Pos::new(2, 0, 1));
    e.insert_text("!");
    assert_eq!(e.markdown(), "* a\n  * b\n* c!\n");
}

#[test]
fn source_edits_are_kept_exactly() {
    let mut e = Editor::from_markdown("* a\n");
    e.set_markdown("+ a\n\n\n\nTitle\n---\n");
    assert_eq!(e.markdown(), "+ a\n\n\n\nTitle\n---\n");
    assert!(e.is_dirty());
    e.undo();
    assert!(!e.is_dirty());
}
