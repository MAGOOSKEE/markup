//! The menu that opens when the right mouse button is pressed on the page.

use super::*;
use egui::text::LayoutJob;

/// What the menu is able to offer, read from the document when it opens.
struct Facts {
    selection: bool,
    in_table: bool,
    link: Option<String>,
    style: core::Style,
    kind: Kind,
    quote: bool,
    marker: Option<core::Marker>,
    side: core::Align,
    can_side: bool,
}

/// What was chosen. It is carried out after the menu has closed.
enum Pick {
    Cut,
    Copy,
    Paste,
    PastePlain,
    SelectAll,
    OpenLink(String),
    CopyLink(String),
    EditLink,
    Run(Command),
    Zoom(f32),
    ResetZoom,
    TextSize(f32),
    Picture,
    Find,
    Source,
}

/// One line of the menu: an optional icon, a name, and the shortcut at the right.
fn line(ui: &mut Ui, icon: Option<&str>, name: &str, hint: &str, on: bool, enabled: bool) -> bool {
    let color = if enabled { ui.visuals().text_color() } else { ui.visuals().weak_text_color() };
    let mut job = LayoutJob::default();
    if let Some(icon) = icon {
        let font = FontId::new(17.0, theme::family("icons"));
        // An empty icon keeps the room of one, so that names line up.
        let (icon, color) = if icon.is_empty() { (icons::CUT, Color32::TRANSPARENT) } else { (icon, color) };
        job.append(icon, 0.0, egui::TextFormat::simple(font, color));
        job.append("  ", 0.0, egui::TextFormat::simple(FontId::proportional(13.0), color));
    }
    job.append(name, 0.0, egui::TextFormat::simple(FontId::proportional(13.0), color));
    let mut button = Button::selectable(on, job);
    if !hint.is_empty() {
        button = button.shortcut_text(hint);
    }
    let clicked = ui.add_enabled(enabled, button).clicked();
    if clicked {
        ui.close();
    }
    clicked
}

fn keys(ctx: &egui::Context, modifiers: Modifiers, key: Key) -> String {
    let text = ctx.format_shortcut(&KeyboardShortcut::new(modifiers, key));
    // egui spells out the names of punctuation keys, which is not how they are written on a keyboard.
    [("Backslash", "\\"), ("Slash", "/"), ("Equals", "="), ("Minus", "-")]
        .iter()
        .fold(text, |t, (name, mark)| t.replace(name, mark))
}

impl App {
    fn menu_facts(&self, at: Option<Pos>) -> Facts {
        let s = lock(&self.session);
        let e = &s.editor;
        let block = &e.doc.blocks[e.head.block];
        let link = at
            .and_then(|p| e.doc.blocks.get(p.block)?.cells.get(p.cell)?.link_at(p.off))
            .map(|(_, l)| l.url)
            .filter(|u| !u.is_empty());
        let in_table = matches!(block.kind, Kind::Table { .. });
        Facts {
            selection: e.has_selection(),
            in_table,
            link,
            style: e.current_style(),
            kind: block.kind.clone(),
            quote: block.quote > 0,
            marker: block.list.map(|l| l.marker),
            side: e.block_align(),
            can_side: block.can_align() || in_table,
        }
    }

    /// Fills the context menu of the page. `at` is where the right button was pressed.
    pub(super) fn page_menu(&mut self, ui: &mut Ui, at: Option<Pos>) {
        let ctx = ui.ctx().clone();
        let f = self.menu_facts(at);
        let command = Modifiers::COMMAND;
        let shifted = Modifiers::COMMAND | Modifiers::SHIFT;
        let mut pick = None;
        ui.set_min_width(270.0);

        if line(ui, Some(icons::CUT), "Cut", &keys(&ctx, command, Key::X), false, f.selection) {
            pick = Some(Pick::Cut);
        }
        if line(ui, Some(icons::COPY), "Copy", &keys(&ctx, command, Key::C), false, f.selection) {
            pick = Some(Pick::Copy);
        }
        if line(ui, Some(icons::PASTE), "Paste", &keys(&ctx, command, Key::V), false, true) {
            pick = Some(Pick::Paste);
        }
        if line(ui, Some(""), "Paste as plain text", &keys(&ctx, shifted, Key::V), false, true) {
            pick = Some(Pick::PastePlain);
        }
        if line(ui, Some(icons::SELECT_ALL), "Select all", &keys(&ctx, command, Key::A), false, true) {
            pick = Some(Pick::SelectAll);
        }

        if let Some(url) = &f.link {
            ui.separator();
            if line(ui, Some(icons::OPEN_LINK), "Open link", "", false, true) {
                pick = Some(Pick::OpenLink(url.clone()));
            }
            if line(ui, Some(icons::COPY), "Copy link address", "", false, true) {
                pick = Some(Pick::CopyLink(url.clone()));
            }
            if line(ui, Some(icons::LINK), "Edit link…", &keys(&ctx, command, Key::K), false, true) {
                pick = Some(Pick::EditLink);
            }
            if line(ui, Some(icons::LINK_OFF), "Remove link", "", false, true) {
                pick = Some(Pick::Run(Command::Link(None)));
            }
        }

        ui.separator();
        let text = !matches!(f.kind, Kind::Code { .. } | Kind::Raw | Kind::Image { .. } | Kind::Rule);
        ui.menu_button("Format", |ui| {
            for (name, mark, key, shift) in [
                ("Bold", Mark::Bold, Key::B, false),
                ("Italic", Mark::Italic, Key::I, false),
                ("Strikethrough", Mark::Strike, Key::X, true),
                ("Inline code", Mark::Code, Key::E, false),
            ] {
                let modifiers = if shift { shifted } else { command };
                if line(ui, None, name, &keys(&ctx, modifiers, key), f.style.has(mark), text) {
                    pick = Some(Pick::Run(Command::Toggle(mark)));
                }
            }
            ui.separator();
            if line(ui, None, "Link…", &keys(&ctx, command, Key::K), f.link.is_some(), text) {
                pick = Some(Pick::EditLink);
            }
            if line(ui, None, "Clear formatting", &keys(&ctx, command, Key::Backslash), false, text) {
                pick = Some(Pick::Run(Command::ClearFormatting));
            }
        });
        ui.menu_button("Paragraph", |ui| {
            let keys_for = [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6];
            if line(ui, None, "Paragraph", &keys(&ctx, command, Key::Num0), f.kind == Kind::Paragraph, text) {
                pick = Some(Pick::Run(Command::Paragraph));
            }
            for (n, key) in (1u8..=6).zip(keys_for) {
                let on = f.kind == Kind::Heading(n);
                if line(ui, None, &format!("Heading {n}"), &keys(&ctx, command, key), on, text) {
                    pick = Some(Pick::Run(Command::Heading(n)));
                }
            }
            ui.separator();
            let items = [
                ("Bulleted list", Command::Bullets, matches!(f.marker, Some(core::Marker::Bullet)), Key::Num8),
                ("Numbered list", Command::Numbers, matches!(f.marker, Some(core::Marker::Ordered(_))), Key::Num7),
                ("Task list", Command::Tasks, matches!(f.marker, Some(core::Marker::Task(_))), Key::Num9),
            ];
            for (name, c, on, key) in items {
                if line(ui, None, name, &keys(&ctx, shifted, key), on, text && !f.in_table) {
                    pick = Some(Pick::Run(c));
                }
            }
            if line(ui, None, "Quote", &keys(&ctx, shifted, Key::Q), f.quote, !f.in_table) {
                pick = Some(Pick::Run(Command::Quote));
            }
            if line(
                ui,
                None,
                "Code block",
                &keys(&ctx, shifted, Key::K),
                matches!(f.kind, Kind::Code { .. }),
                !f.in_table,
            ) {
                pick = Some(Pick::Run(Command::Code));
            }
        });
        ui.add_enabled_ui(f.can_side, |ui| {
            ui.menu_button("Align", |ui| {
                let left = matches!(f.side, core::Align::None | core::Align::Left);
                for (name, to, key, on) in [
                    ("Left", core::Align::Left, Key::L, left),
                    ("Center", core::Align::Center, Key::E, f.side == core::Align::Center),
                    ("Right", core::Align::Right, Key::R, f.side == core::Align::Right),
                ] {
                    if line(ui, None, name, &keys(&ctx, shifted, key), on, true) {
                        pick = Some(Pick::Run(Command::AlignBlock(to)));
                    }
                }
            });
        });
        if !f.in_table {
            ui.menu_button("Insert", |ui| {
                if line(ui, None, "Picture…", "", false, true) {
                    pick = Some(Pick::Picture);
                }
                if line(ui, None, "Table", "", false, true) {
                    pick = Some(Pick::Run(Command::Table { rows: 3, cols: 3 }));
                }
                if line(ui, None, "Horizontal line", "", false, true) {
                    pick = Some(Pick::Run(Command::Rule));
                }
            });
        } else {
            ui.menu_button("Table", |ui| {
                let items = [
                    ("Row above", Command::RowAbove),
                    ("Row below", Command::RowBelow),
                    ("Delete row", Command::DeleteRow),
                    ("Column left", Command::ColumnLeft),
                    ("Column right", Command::ColumnRight),
                    ("Delete column", Command::DeleteColumn),
                    ("Delete table", Command::DeleteTable),
                ];
                for (name, c) in items {
                    if line(ui, None, name, "", false, true) {
                        pick = Some(Pick::Run(c));
                    }
                }
            });
        }

        ui.separator();
        ui.menu_button("Text size", |ui| {
            if line(ui, Some(icons::ZOOM_IN), "Larger", &keys(&ctx, command, Key::Equals), false, true) {
                pick = Some(Pick::Zoom(0.1));
            }
            if line(ui, Some(icons::ZOOM_OUT), "Smaller", &keys(&ctx, command, Key::Minus), false, true) {
                pick = Some(Pick::Zoom(-0.1));
            }
            if line(ui, None, "Actual size", "", false, (self.settings.zoom - 1.0).abs() > 0.001) {
                pick = Some(Pick::ResetZoom);
            }
            ui.separator();
            for size in [12.0, 14.0, 16.0, 18.0, 20.0, 24.0] {
                let on = (self.settings.size - size).abs() < 0.5;
                if line(ui, None, &format!("{size:.0} points"), "", on, true) {
                    pick = Some(Pick::TextSize(size));
                }
            }
        });
        if line(ui, Some(icons::SEARCH), "Find and replace", &keys(&ctx, command, Key::F), false, true) {
            pick = Some(Pick::Find);
        }
        if line(ui, Some(icons::SOURCE), "Markdown source", &keys(&ctx, command, Key::Slash), false, true) {
            pick = Some(Pick::Source);
        }

        if let Some(pick) = pick {
            ui.close();
            self.carry_out(&ctx, pick);
        }
    }

    fn carry_out(&mut self, ctx: &egui::Context, pick: Pick) {
        match pick {
            Pick::Cut => {
                let text = lock(&self.session).editor.cut();
                if let Some(text) = text {
                    ctx.copy_text(text);
                }
            }
            Pick::Copy => {
                let text = lock(&self.session).editor.copy();
                if let Some(text) = text {
                    ctx.copy_text(text);
                }
            }
            // The system hands the clipboard back as a paste event on the next frame.
            Pick::Paste => ctx.send_viewport_cmd(ViewportCommand::RequestPaste),
            Pick::PastePlain => {
                self.surface.plain_paste = true;
                ctx.send_viewport_cmd(ViewportCommand::RequestPaste);
            }
            Pick::SelectAll => lock(&self.session).editor.select_all(),
            Pick::OpenLink(url) => self.open_address(url),
            Pick::CopyLink(url) => ctx.copy_text(url),
            Pick::EditLink => self.open_link(),
            Pick::Run(command) => self.run(command),
            Pick::Zoom(step) => self.settings.zoom = (self.settings.zoom + step).clamp(0.5, 2.5),
            Pick::ResetZoom => self.settings.zoom = 1.0,
            Pick::TextSize(size) => self.settings.size = size,
            Pick::Picture => self.insert_image(),
            Pick::Find => self.open_find(),
            Pick::Source => self.toggle_source(),
        }
        self.surface.focus();
    }

    /// Saves a picture from the clipboard next to the document and puts it in the page.
    pub(super) fn paste_picture(&mut self, image: &egui::ColorImage) {
        let folder = lock(&self.session).path.as_ref().and_then(|p| p.parent().map(Path::to_owned));
        let Some(folder) = folder else {
            let message = "Save the document first, so that the picture has a folder to go in.";
            self.dialog = Some(Dialog::Message(message.to_owned()));
            return;
        };
        let name = (1..10_000)
            .map(|n| format!("pasted-picture-{n}.png"))
            .find(|name| !folder.join(name).exists())
            .unwrap_or_else(|| "pasted-picture.png".to_owned());
        let [w, h] = image.size;
        let bytes: Vec<u8> = image.pixels.iter().flat_map(|c| c.to_srgba_unmultiplied()).collect();
        let saved = image::RgbaImage::from_raw(w as u32, h as u32, bytes)
            .ok_or_else(|| "The picture could not be read.".to_owned())
            .and_then(|picture| {
                picture
                    .save_with_format(folder.join(&name), image::ImageFormat::Png)
                    .map_err(|e| format!("The picture could not be saved: {e}"))
            });
        match saved {
            Ok(()) => self.run(Command::Image { url: name, alt: String::new() }),
            Err(message) => self.dialog = Some(Dialog::Message(message)),
        }
    }
}
