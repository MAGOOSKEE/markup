//! The application window: menus, toolbar, panels and dialogs.

use crate::control::Control;
use crate::session::{Session, write_file};
use crate::settings::{Settings, ThemeMode};
use crate::surface::{Surface, View};
use crate::update::{self, Note, State, Updater};
use crate::{icons, theme};
use eframe::egui::{
    self, Align, Button, Color32, FontId, Frame, Key, KeyboardShortcut, Layout, Margin, Modifiers, RichText,
    ScrollArea, Sense, Stroke, Ui, ViewportCommand, vec2,
};
use markup_core::{self as core, Command, Kind, Mark, Pos};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

mod context_menu;
mod home;
mod mini_toolbar;
mod settings_view;
mod web_bar;

#[derive(Clone, PartialEq)]
enum Next {
    New,
    Welcome,
    Open(Option<PathBuf>),
    Quit,
    /// Close the program and let the downloaded update replace it.
    Update,
}

enum Dialog {
    Unsaved(Next),
    Overwrite,
    Link { url: String, existing: bool },
    Ai,
    About,
    Settings,
    Shortcuts,
    Message(String),
}

#[derive(Default)]
struct Find {
    open: bool,
    needle: String,
    with: String,
    match_case: bool,
    focus: bool,
    at: usize,
    key: (u64, String, bool),
    hits: Vec<(Pos, Pos)>,
}

#[derive(Default)]
struct Source {
    open: bool,
    text: String,
    revision: u64,
}

/// What a dialog does once it has closed.
type After = Box<dyn FnOnce(&mut App)>;

pub struct App {
    session: Arc<Mutex<Session>>,
    settings: Settings,
    stored: Settings,
    /// Whether dark colors are in use right now, after asking the system if needed.
    dark: bool,
    about_mark: Option<egui::TextureHandle>,
    updater: Updater,
    /// Whether the home page is showing instead of the document.
    home: bool,
    greeting: String,
    tip: String,
    recent: Vec<home::Recent>,
    /// Where the right mouse button was last pressed on the page.
    menu_at: Option<Pos>,
    /// Pictures from the web may be loaded for this document, since it was said so.
    web_all: bool,
    /// The bar about pictures from the web was put away for this document.
    web_hidden: bool,
    /// The pictures from the web in the document, as of one revision of it.
    web_scan: ((u64, usize, usize), Vec<String>),
    settings_page: settings_view::Page,
    surface: Surface,
    find: Find,
    source: Source,
    dialog: Option<Dialog>,
    control: Option<Control>,
    families: Option<Vec<String>>,
    font_filter: String,
    real_italic: bool,
    font_version: u64,
    title: String,
    quitting: bool,
    words: (u64, usize, usize),
    grid: (usize, usize),
}

const NEW: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::N);
const OPEN: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::O);
const SAVE: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::S);
const SAVE_AS: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::S);
const FIND: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::F);
const HOME: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::H);
const SETTINGS: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Comma);
const SOURCE: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Slash);
const OUTLINE: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::O);

fn lock(session: &Arc<Mutex<Session>>) -> MutexGuard<'_, Session> {
    session.lock().unwrap_or_else(|e| e.into_inner())
}

impl App {
    pub fn new(ctx: &egui::Context, file: Option<PathBuf>) -> Self {
        let settings = Settings::load();
        // Without a file to open, Markup starts on the home page unless that was turned off.
        let to_home = file.is_none() && settings.start_home;
        let mut app = Self::with_settings(ctx, file, settings);
        if to_home {
            app.go_home();
        }
        app
    }

    pub fn with_settings(ctx: &egui::Context, file: Option<PathBuf>, settings: Settings) -> Self {
        let dark = settings.theme.is_dark(ctx.system_theme());
        theme::apply(ctx, dark);
        let real_italic = theme::install_fonts(ctx, theme::load_faces(&settings.font));
        let mut app = Self {
            session: Arc::default(),
            stored: settings.clone(),
            settings,
            dark,
            about_mark: None,
            updater: Updater::new(),
            home: false,
            greeting: String::new(),
            tip: String::new(),
            recent: Vec::new(),
            menu_at: None,
            web_all: false,
            web_hidden: false,
            web_scan: ((u64::MAX, 0, 0), Vec::new()),
            settings_page: settings_view::Page::default(),
            surface: Surface::default(),
            find: Find::default(),
            source: Source::default(),
            dialog: None,
            control: None,
            families: None,
            font_filter: String::new(),
            real_italic,
            font_version: 0,
            title: String::new(),
            quitting: false,
            words: (u64::MAX, 0, 0),
            grid: (0, 0),
        };
        if let Some(path) = file {
            app.load(&path);
        }
        if app.settings.ai_access {
            app.start_ai(ctx);
        }
        app.surface.focus();
        app
    }

    fn load(&mut self, path: &Path) {
        match Session::open(path) {
            Ok(s) => {
                let path = s.path.clone();
                self.replace(s);
                if let Some(p) = path {
                    self.settings.recent.retain(|r| *r != p);
                    self.settings.recent.insert(0, p);
                    self.settings.recent.truncate(8);
                }
            }
            Err(m) => self.dialog = Some(Dialog::Message(m)),
        }
    }

    fn replace(&mut self, mut s: Session) {
        // Whatever the document is, it is what the window shows from now on. What was agreed for the
        // last one, about pictures from the web, does not carry over to it.
        self.home = false;
        self.web_all = false;
        self.web_hidden = false;
        self.web_scan.0 = (u64::MAX, 0, 0);
        let mut current = lock(&self.session);
        // Keeps revisions distinct, so an AI client cannot edit a file it never read.
        s.editor.revision = current.editor.revision + 1;
        *current = s;
        drop(current);
        self.surface.forget_pictures();
        self.source.revision = u64::MAX;
        self.words.0 = u64::MAX;
        self.surface.focus();
        self.surface.scroll_to_block = Some(0);
    }

    fn proceed(&mut self, next: Next, ctx: &egui::Context) {
        match next {
            Next::New => self.replace(Session::default()),
            Next::Welcome => self.replace(Session::welcome()),
            Next::Open(Some(path)) => self.load(&path),
            Next::Open(None) => {
                let picked = rfd::FileDialog::new()
                    .add_filter("Markdown", &["md", "markdown", "mdown", "txt"])
                    .add_filter("All files", &["*"])
                    .pick_file();
                if let Some(path) = picked {
                    self.load(&path);
                }
            }
            Next::Quit => {
                self.quitting = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            Next::Update => {
                self.updater.install_on_exit = Some(true);
                self.quitting = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
    }

    fn guard(&mut self, next: Next, ctx: &egui::Context) {
        let dirty = lock(&self.session).is_dirty();
        if dirty {
            self.dialog = Some(Dialog::Unsaved(next));
        } else {
            self.proceed(next, ctx);
        }
    }

    fn save(&mut self, force: bool) -> bool {
        let mut s = lock(&self.session);
        if s.path.is_none() {
            drop(s);
            return self.save_as();
        }
        if !force && s.changed_on_disk() {
            drop(s);
            self.dialog = Some(Dialog::Overwrite);
            return false;
        }
        let result = s.save();
        drop(s);
        self.report(result)
    }

    fn save_as(&mut self) -> bool {
        let name = lock(&self.session).name();
        let name = if name == "Untitled" { "Untitled.md".to_owned() } else { name };
        let picked = rfd::FileDialog::new().add_filter("Markdown", &["md"]).set_file_name(name).save_file();
        let Some(path) = picked else { return false };
        let result = lock(&self.session).save_as(path.clone());
        self.settings.recent.retain(|r| *r != path);
        self.settings.recent.insert(0, path);
        self.settings.recent.truncate(8);
        self.report(result)
    }

    fn report(&mut self, result: Result<(), String>) -> bool {
        let ok = result.is_ok();
        if let Err(m) = result {
            self.dialog = Some(Dialog::Message(m));
        }
        ok
    }

    fn export_html(&mut self) {
        let (name, html) = {
            let s = lock(&self.session);
            let stem = Path::new(&s.name()).file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let html = core::to_html(&s.editor.markdown(), &stem);
            (format!("{stem}.html"), html)
        };
        let picked = rfd::FileDialog::new().add_filter("HTML", &["html"]).set_file_name(name).save_file();
        if let Some(path) = picked {
            let result = write_file(&path, html.as_bytes()).map_err(|e| format!("Could not export: {e}"));
            self.report(result);
        }
    }

    fn insert_image(&mut self) {
        let picked = rfd::FileDialog::new().add_filter("Images", &["png", "jpg", "jpeg", "gif", "webp"]).pick_file();
        let Some(path) = picked else { return };
        self.add_image(&path);
    }

    fn add_image(&mut self, path: &Path) {
        let mut s = lock(&self.session);
        let folder = s.path.as_ref().and_then(|p| p.parent().map(Path::to_owned));
        // A path beside the document stays valid when both are moved together.
        let relative = folder.and_then(|f| path.strip_prefix(f).ok().map(Path::to_owned));
        let url = relative.unwrap_or_else(|| path.to_owned()).to_string_lossy().replace('\\', "/");
        let alt = path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        s.editor.run(Command::Image { url, alt });
    }

    fn start_ai(&mut self, ctx: &egui::Context) {
        match Control::start(self.session.clone(), ctx.clone()) {
            Ok(c) => self.control = Some(c),
            Err(m) => {
                self.settings.ai_access = false;
                self.dialog = Some(Dialog::Message(m));
            }
        }
    }

    fn set_font(&mut self, ctx: &egui::Context, name: &str) {
        self.settings.font = name.to_owned();
        self.real_italic = theme::install_fonts(ctx, theme::load_faces(name));
        self.font_version += 1;
    }

    fn run(&mut self, command: Command) {
        lock(&self.session).editor.run(command);
        self.surface.focus();
        self.surface.scroll_to_caret = true;
    }

    fn open_link(&mut self) {
        let link = lock(&self.session).editor.link_here();
        let existing = link.is_some();
        self.dialog = Some(Dialog::Link { url: link.map(|l| l.url).unwrap_or_default(), existing });
    }

    fn toggle_source(&mut self) {
        self.source.open = !self.source.open;
        if self.source.open {
            self.source.revision = u64::MAX;
        } else {
            self.surface.focus();
        }
    }

    fn go_to_hit(&mut self, step: isize) {
        let n = self.find.hits.len() as isize;
        if n == 0 {
            return;
        }
        self.find.at = (self.find.at as isize + step).rem_euclid(n) as usize;
        let (a, b) = self.find.hits[self.find.at];
        lock(&self.session).editor.select(a, b);
        self.surface.scroll_to_block = Some(a.block);
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        if self.dialog.is_some() {
            return;
        }
        let hit = |k: &KeyboardShortcut| ctx.input_mut(|i| i.consume_shortcut(k));
        // Longer combinations first, since they contain the shorter ones.
        let page = !self.home;
        if hit(&HOME) {
            self.go_home();
        } else if hit(&SAVE_AS) && page {
            self.save_as();
        } else if hit(&OUTLINE) && page {
            self.settings.outline = !self.settings.outline;
        } else if hit(&NEW) {
            self.guard(Next::New, ctx);
        } else if hit(&OPEN) {
            self.guard(Next::Open(None), ctx);
        } else if hit(&SAVE) && page {
            self.save(false);
        } else if hit(&FIND) && page {
            self.open_find();
        } else if hit(&SOURCE) && page {
            self.toggle_source();
        } else if hit(&SETTINGS) {
            self.dialog = Some(Dialog::Settings);
        }
        let zoom = |k| KeyboardShortcut::new(Modifiers::COMMAND, k);
        if hit(&zoom(Key::Plus)) || hit(&zoom(Key::Equals)) {
            self.settings.zoom = (self.settings.zoom + 0.1).min(2.5);
        }
        if hit(&zoom(Key::Minus)) {
            self.settings.zoom = (self.settings.zoom - 0.1).max(0.5);
        }
    }

    fn open_find(&mut self) {
        let s = lock(&self.session);
        let (a, b) = s.editor.range();
        if a.block == b.block && a.cell == b.cell && a.off < b.off {
            self.find.needle = s.editor.doc.blocks[a.block].cells[a.cell].slice(a.off..b.off).text();
        }
        drop(s);
        self.find.open = true;
        self.find.focus = true;
    }

    fn menu(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        egui::MenuBar::new().ui(ui, |ui| {
            let item = |ui: &mut Ui, name: &str, key: Option<&KeyboardShortcut>| {
                let mut b = Button::new(name);
                if let Some(k) = key {
                    b = b.shortcut_text(ui.ctx().format_shortcut(k));
                }
                let hit = ui.add(b).clicked();
                if hit {
                    ui.close();
                }
                hit
            };
            ui.menu_button("File", |ui| {
                ui.set_min_width(210.0);
                if item(ui, "Home", Some(&HOME)) {
                    self.go_home();
                }
                ui.separator();
                if item(ui, "New", Some(&NEW)) {
                    self.guard(Next::New, &ctx);
                }
                if item(ui, "Open…", Some(&OPEN)) {
                    self.guard(Next::Open(None), &ctx);
                }
                let recent = self.settings.recent.clone();
                ui.add_enabled_ui(!recent.is_empty(), |ui| {
                    ui.menu_button("Open recent", |ui| {
                        for path in recent {
                            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                            if item(ui, &name, None) {
                                self.guard(Next::Open(Some(path)), &ctx);
                            }
                        }
                    });
                });
                ui.separator();
                if item(ui, "Save", Some(&SAVE)) {
                    self.save(false);
                }
                if item(ui, "Save as…", Some(&SAVE_AS)) {
                    self.save_as();
                }
                if item(ui, "Export HTML…", None) {
                    self.export_html();
                }
                ui.separator();
                if item(ui, "Settings…", Some(&SETTINGS)) {
                    self.dialog = Some(Dialog::Settings);
                }
                if item(ui, "Quit", None) {
                    self.guard(Next::Quit, &ctx);
                }
            });
            ui.menu_button("Edit", |ui| {
                ui.set_min_width(180.0);
                if item(ui, "Undo", None) {
                    lock(&self.session).editor.undo();
                }
                if item(ui, "Redo", None) {
                    lock(&self.session).editor.redo();
                }
                ui.separator();
                if item(ui, "Select all", None) {
                    lock(&self.session).editor.select_all();
                    self.surface.focus();
                }
                if item(ui, "Find and replace", Some(&FIND)) {
                    self.open_find();
                }
            });
            ui.menu_button("Insert", |ui| {
                ui.set_min_width(180.0);
                if item(ui, "Link…", None) {
                    self.open_link();
                }
                if item(ui, "Image…", None) {
                    self.insert_image();
                }
                if item(ui, "Table", None) {
                    self.run(Command::Table { rows: 3, cols: 3 });
                }
                if item(ui, "Code block", None) {
                    self.run(Command::Code);
                }
                if item(ui, "Horizontal line", None) {
                    self.run(Command::Rule);
                }
            });
            ui.menu_button("Format", |ui| {
                ui.set_min_width(180.0);
                let entries = [
                    ("Bold", Command::Toggle(Mark::Bold)),
                    ("Italic", Command::Toggle(Mark::Italic)),
                    ("Strikethrough", Command::Toggle(Mark::Strike)),
                    ("Inline code", Command::Toggle(Mark::Code)),
                    ("Clear formatting", Command::ClearFormatting),
                ];
                for (name, command) in entries {
                    if item(ui, name, None) {
                        self.run(command);
                    }
                }
                ui.separator();
                let entries = [
                    ("Bulleted list", Command::Bullets),
                    ("Numbered list", Command::Numbers),
                    ("Task list", Command::Tasks),
                    ("Quote", Command::Quote),
                ];
                for (name, command) in entries {
                    if item(ui, name, None) {
                        self.run(command);
                    }
                }
                ui.separator();
                let entries = [
                    ("Align left", Command::AlignBlock(core::Align::Left)),
                    ("Center", Command::AlignBlock(core::Align::Center)),
                    ("Align right", Command::AlignBlock(core::Align::Right)),
                ];
                for (name, command) in entries {
                    if item(ui, name, None) {
                        self.run(command);
                    }
                }
            });
            ui.menu_button("View", |ui| {
                ui.set_min_width(230.0);
                let mut source = self.source.open;
                if ui.checkbox(&mut source, "Markdown source").clicked() {
                    self.toggle_source();
                }
                ui.checkbox(&mut self.settings.hover_reveal, "Reveal Markdown on hover");
                ui.checkbox(&mut self.settings.outline, "Outline");
                ui.menu_button("Pictures from the web", |ui| {
                    for choice in crate::settings::WebPictures::ALL {
                        if ui.radio_value(&mut self.settings.web_pictures, choice, choice.label()).clicked() {
                            ui.close();
                        }
                    }
                });
                ui.menu_button("Theme", |ui| {
                    for mode in ThemeMode::ALL {
                        if ui.radio_value(&mut self.settings.theme, mode, mode.label()).clicked() {
                            ui.close();
                        }
                    }
                });
            });
            ui.menu_button("AI", |ui| {
                if item(ui, "AI access…", None) {
                    self.dialog = Some(Dialog::Ai);
                }
            });
            ui.menu_button("Help", |ui| {
                ui.set_min_width(170.0);
                if item(ui, "Welcome", None) {
                    self.guard(Next::Welcome, &ctx);
                }
                if item(ui, "Check for updates…", None) {
                    self.updater.check(&ctx, true);
                }
                if item(ui, "Keyboard shortcuts", None) {
                    self.dialog = Some(Dialog::Shortcuts);
                }
                if item(ui, "About Markup", None) {
                    self.dialog = Some(Dialog::About);
                }
            });
        });
    }

    fn toolbar(&mut self, ui: &mut Ui) {
        let (style, block, undo, redo, in_table, link, side) = {
            let s = lock(&self.session);
            let e = &s.editor;
            let b = e.doc.blocks[e.head.block].clone();
            let table = matches!(b.kind, Kind::Table { .. });
            (e.current_style(), b, e.can_undo(), e.can_redo(), table, e.link_here().is_some(), e.block_align())
        };
        let page = !self.source.open;
        ui.spacing_mut().item_spacing.x = 1.0;
        ui.spacing_mut().button_padding.x = 4.0;
        ui.horizontal_wrapped(|ui| {
            if tool(ui, icons::NEW, "New", true, None) {
                self.guard(Next::New, &ui.ctx().clone());
            }
            if tool(ui, icons::OPEN, "Open", true, None) {
                self.guard(Next::Open(None), &ui.ctx().clone());
            }
            if tool(ui, icons::SAVE, "Save", true, None) {
                self.save(false);
            }
            divider(ui);
            if tool(ui, icons::UNDO, "Undo", undo, None) {
                lock(&self.session).editor.undo();
                self.surface.focus();
            }
            if tool(ui, icons::REDO, "Redo", redo, None) {
                lock(&self.session).editor.redo();
                self.surface.focus();
            }
            divider(ui);

            let name = match &block.kind {
                Kind::Heading(n) => format!("Heading {n}"),
                Kind::Code { .. } => "Code".to_owned(),
                Kind::Raw => "Raw Markdown".to_owned(),
                Kind::Table { .. } => "Table".to_owned(),
                Kind::Image { .. } => "Image".to_owned(),
                _ => "Paragraph".to_owned(),
            };
            let mut chosen = None;
            ui.add_enabled_ui(page, |ui| {
                egui::ComboBox::from_id_salt("style")
                    .width(122.0)
                    .height(320.0)
                    .selected_text(name)
                    .show_ui(ui, |ui| {
                        if ui.selectable_label(block.kind == Kind::Paragraph, "Paragraph").clicked() {
                            chosen = Some(Command::Paragraph);
                        }
                        for n in 1..=6u8 {
                            let size = [22.0, 19.0, 17.0, 15.0, 14.0, 13.0][n as usize - 1];
                            let on = block.kind == Kind::Heading(n);
                            let text = RichText::new(format!("Heading {n}"))
                                .font(FontId::new(size, theme::family("semibold")));
                            if ui.selectable_label(on, text).clicked() && !on {
                                chosen = Some(Command::Heading(n));
                            }
                        }
                        let on = matches!(block.kind, Kind::Code { .. });
                        if ui.selectable_label(on, RichText::new("Code").monospace()).clicked() && !on {
                            chosen = Some(Command::Code);
                        }
                    })
                    .response
                    .on_hover_text("Text style");
            });
            if let Some(c) = chosen {
                self.run(c);
            }
            self.font_picker(ui);
            let mut size = self.settings.size;
            let drag = egui::DragValue::new(&mut size).range(10.0..=32.0).speed(0.1).fixed_decimals(0);
            if ui.add(drag).on_hover_text("Page text size").changed() {
                self.settings.size = size;
            }
            divider(ui);

            let literal = block.is_literal() || block.is_void();
            let text = page && !literal;
            for (icon, tip, mark) in [
                (icons::BOLD, "Bold", Mark::Bold),
                (icons::ITALIC, "Italic", Mark::Italic),
                (icons::STRIKE, "Strikethrough", Mark::Strike),
                (icons::CODE, "Inline code", Mark::Code),
            ] {
                if tool(ui, icon, tip, text, style.has(mark)) {
                    self.run(Command::Toggle(mark));
                }
            }
            if tool(ui, icons::LINK, "Link", text, link) {
                self.open_link();
            }
            if tool(ui, icons::CLEAR, "Clear formatting", text, None) {
                self.run(Command::ClearFormatting);
            }
            divider(ui);

            let marker = block.list.map(|l| l.marker);
            let para = text && !in_table;
            let bullets = matches!(marker, Some(core::Marker::Bullet));
            let numbers = matches!(marker, Some(core::Marker::Ordered(_)));
            let tasks = matches!(marker, Some(core::Marker::Task(_)));
            for (icon, tip, command, on, enabled) in [
                (icons::BULLETS, "Bulleted list", Command::Bullets, Some(bullets), para),
                (icons::NUMBERS, "Numbered list", Command::Numbers, Some(numbers), para),
                (icons::TASKS, "Task list", Command::Tasks, Some(tasks), para),
                (icons::OUTDENT, "Decrease indent", Command::Outdent, None, para && marker.is_some()),
                (icons::INDENT, "Increase indent", Command::Indent, None, para && marker.is_some()),
                (icons::QUOTE, "Quote", Command::Quote, Some(block.quote > 0), page),
            ] {
                if tool(ui, icon, tip, enabled, on) {
                    self.run(command);
                }
            }
            divider(ui);

            // Tables move one column at a time, other blocks as a whole.
            self.align_menu(ui, side, page && (block.can_align() || in_table));
            divider(ui);

            self.table_picker(ui, page && !in_table);
            if tool(ui, icons::IMAGE, "Image", page, None) {
                self.insert_image();
            }
            let is_code = matches!(block.kind, Kind::Code { .. });
            if tool(ui, icons::CODE_BLOCK, "Code block", page && !in_table, is_code) {
                self.run(Command::Code);
            }
            if tool(ui, icons::RULE, "Horizontal line", page, None) {
                self.run(Command::Rule);
            }
            divider(ui);

            if tool(ui, icons::SEARCH, "Find and replace", true, self.find.open) {
                if self.find.open { self.find.open = false } else { self.open_find() }
            }
            if tool(ui, icons::SOURCE, "Markdown source", true, self.source.open) {
                self.toggle_source();
            }
            if tool(ui, icons::OUTLINE, "Outline", true, self.settings.outline) {
                self.settings.outline = !self.settings.outline;
            }
            let (theme_icon, theme_tip) = match self.settings.theme {
                ThemeMode::System => (icons::THEME_AUTO, "Theme: follows the system. Click for light"),
                ThemeMode::Light => (icons::LIGHT, "Theme: light. Click for dark"),
                ThemeMode::Dark => (icons::DARK, "Theme: dark. Click to follow the system"),
            };
            if tool(ui, theme_icon, theme_tip, true, None) {
                self.settings.theme = self.settings.theme.next();
            }
            if tool(ui, icons::AI, "AI access", true, self.control.is_some()) {
                self.dialog = Some(Dialog::Ai);
            }
        });
        if in_table && page {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Table").small().weak());
                ui.add_space(10.0);
                for (name, command) in [
                    ("Row above", Command::RowAbove),
                    ("Row below", Command::RowBelow),
                    ("Delete row", Command::DeleteRow),
                    ("Column left", Command::ColumnLeft),
                    ("Column right", Command::ColumnRight),
                    ("Delete column", Command::DeleteColumn),
                    ("Delete table", Command::DeleteTable),
                ] {
                    if ui.add(Button::new(RichText::new(name).small()).frame(false)).clicked() {
                        self.run(command);
                    }
                    ui.add_space(8.0);
                }
            });
        }
        if let (Kind::Code { lang }, true) = (&block.kind, page) {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Code language").small().weak());
                ui.add_space(6.0);
                let mut value = lang.clone();
                if ui.add(egui::TextEdit::singleline(&mut value).desired_width(120.0)).changed() {
                    let mut s = lock(&self.session);
                    let at = s.editor.head.block;
                    s.editor.set_code_lang(at, &value);
                }
            });
        }
    }

    fn font_picker(&mut self, ui: &mut Ui) {
        let mut chosen = None;
        let current = self.settings.font.clone();
        egui::ComboBox::from_id_salt("font")
            .width(132.0)
            .height(360.0)
            .truncate()
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .selected_text(&current)
            .show_ui(ui, |ui| {
                let families = self.families.get_or_insert_with(theme::system_families);
                ui.add(egui::TextEdit::singleline(&mut self.font_filter).hint_text("Search fonts"));
                let filter = self.font_filter.to_lowercase();
                let names = std::iter::once(theme::DEFAULT_FONT).chain(families.iter().map(String::as_str));
                for name in names.filter(|n| n.to_lowercase().contains(&filter)) {
                    if ui.selectable_label(name == current, name).clicked() {
                        chosen = Some(name.to_owned());
                        ui.close();
                    }
                }
            })
            .response
            .on_hover_text("Page font");
        if let Some(name) = chosen {
            self.set_font(&ui.ctx().clone(), &name);
            self.surface.focus();
        }
    }

    fn table_picker(&mut self, ui: &mut Ui, enabled: bool) {
        let mut chosen = None;
        ui.add_enabled_ui(enabled, |ui| {
            let button = icon_button(icons::TABLE, false, ui);
            let (response, _) = egui::containers::menu::MenuButton::from_button(button).ui(ui, |ui| {
                let (mut rows, mut cols) = self.grid;
                let cell = 18.0;
                let (rect, r) = ui.allocate_exact_size(vec2(8.0 * cell, 8.0 * cell), Sense::click());
                if let Some(p) = r.hover_pos() {
                    cols = ((p.x - rect.left()) / cell) as usize + 1;
                    rows = ((p.y - rect.top()) / cell) as usize + 1;
                    (rows, cols) = (rows.clamp(1, 8), cols.clamp(1, 8));
                    self.grid = (rows, cols);
                }
                let pal = theme::palette(self.dark);
                for row in 0..8 {
                    for col in 0..8 {
                        let min = rect.min + vec2(col as f32 * cell, row as f32 * cell);
                        let r = egui::Rect::from_min_size(min, vec2(cell - 3.0, cell - 3.0));
                        let on = row < rows && col < cols;
                        let fill = if on { pal.accent_soft } else { pal.page };
                        let edge = if on { pal.accent } else { pal.line };
                        ui.painter().rect(r, 1.0, fill, Stroke::new(1.0, edge), egui::StrokeKind::Inside);
                    }
                }
                ui.label(RichText::new(format!("{cols} × {rows}")).small());
                if r.clicked() && rows > 0 {
                    chosen = Some((rows.max(2), cols));
                    ui.close();
                }
            });
            response.on_hover_text("Table");
        });
        if let Some((rows, cols)) = chosen {
            self.grid = (0, 0);
            self.run(Command::Table { rows, cols });
        }
    }

    /// One toolbar button that shows the current side and opens the three choices.
    fn align_menu(&mut self, ui: &mut Ui, side: core::Align, enabled: bool) {
        let mut chosen = None;
        let current = match side {
            core::Align::Center => icons::ALIGN_CENTER,
            core::Align::Right => icons::ALIGN_RIGHT,
            _ => icons::ALIGN_LEFT,
        };
        ui.add_enabled_ui(enabled, |ui| {
            let (response, _) =
                egui::containers::menu::MenuButton::from_button(icon_button(current, false, ui)).ui(ui, |ui| {
                    let keys = Modifiers::COMMAND | Modifiers::SHIFT;
                    let left = matches!(side, core::Align::None | core::Align::Left);
                    for (icon, name, to, key, on) in [
                        (icons::ALIGN_LEFT, "Align left", core::Align::Left, Key::L, left),
                        (icons::ALIGN_CENTER, "Center", core::Align::Center, Key::E, side == core::Align::Center),
                        (icons::ALIGN_RIGHT, "Align right", core::Align::Right, Key::R, side == core::Align::Right),
                    ] {
                        let color = ui.visuals().text_color();
                        let mut label = egui::text::LayoutJob::default();
                        let glyph = egui::TextFormat::simple(FontId::new(18.0, theme::family("icons")), color);
                        label.append(icon, 0.0, glyph);
                        label.append(
                            &format!("  {name}"),
                            0.0,
                            egui::TextFormat::simple(FontId::proportional(14.0), color),
                        );
                        let hint = ui.ctx().format_shortcut(&KeyboardShortcut::new(keys, key));
                        let button = Button::selectable(on, label).shortcut_text(hint);
                        if ui.add(button).clicked() {
                            chosen = Some(to);
                            ui.close();
                        }
                    }
                });
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, "Alignment"));
            response.on_hover_text("Alignment");
        });
        if let Some(to) = chosen {
            self.run(Command::AlignBlock(to));
        }
    }

    fn find_bar(&mut self, ui: &mut Ui) {
        let mut step = None;
        let mut replace = None;
        ui.horizontal(|ui| {
            let field = |text| egui::TextEdit::singleline(text).desired_width(200.0);
            let needle = ui.add(field(&mut self.find.needle).hint_text("Find"));
            if self.find.focus {
                needle.request_focus();
                self.find.focus = false;
            }
            if needle.changed() {
                self.find.at = 0;
            }
            if needle.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                step = Some(if ui.input(|i| i.modifiers.shift) { -1 } else { 1 });
                needle.request_focus();
            }
            let n = self.find.hits.len();
            let count = if n == 0 { "No matches".to_owned() } else { format!("{} of {n}", self.find.at + 1) };
            ui.add_sized([80.0, 18.0], egui::Label::new(RichText::new(count).small().weak()));
            if tool(ui, icons::UP, "Previous match", n > 0, None) {
                step = Some(-1);
            }
            if tool(ui, icons::DOWN, "Next match", n > 0, None) {
                step = Some(1);
            }
            ui.checkbox(&mut self.find.match_case, "Match case");
            ui.add(field(&mut self.find.with).hint_text("Replace with"));
            if ui.add_enabled(n > 0, Button::new("Replace")).clicked() {
                replace = Some(false);
            }
            if ui.add_enabled(n > 0, Button::new("Replace all")).clicked() {
                replace = Some(true);
            }
            let escape = ui.input(|i| i.key_pressed(Key::Escape));
            if tool(ui, icons::CLOSE, "Close", true, None) || escape {
                self.find.open = false;
                self.surface.focus();
            }
        });
        match replace {
            Some(true) => {
                let f = &self.find;
                lock(&self.session).editor.replace_all(&f.needle, &f.with, f.match_case);
            }
            Some(false) => {
                if let Some(hit) = self.find.hits.get(self.find.at) {
                    lock(&self.session).editor.replace_one(*hit, &self.find.with);
                }
            }
            None => {}
        }
        self.refresh_hits();
        if let Some(step) = step {
            self.go_to_hit(step);
        }
    }

    fn refresh_hits(&mut self) {
        let s = lock(&self.session);
        let f = &mut self.find;
        let key = (s.editor.revision, f.needle.clone(), f.match_case);
        if f.key != key {
            f.hits = s.editor.find(&f.needle, f.match_case);
            f.at = f.at.min(f.hits.len().saturating_sub(1));
            f.key = key;
        }
    }

    fn outline(&mut self, ui: &mut Ui) {
        ui.add_space(8.0);
        ui.label(RichText::new("Outline").font(FontId::new(13.0, theme::family("semibold"))));
        ui.add_space(4.0);
        let heads = lock(&self.session).editor.doc.outline();
        if heads.is_empty() {
            ui.label(RichText::new("Headings appear here.").small().weak());
            return;
        }
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            for (block, level, text) in heads {
                ui.horizontal(|ui| {
                    ui.add_space((level as f32 - 1.0) * 12.0);
                    let text = if text.is_empty() { "Untitled heading".to_owned() } else { text };
                    let size = if level == 1 { 13.0 } else { 12.5 };
                    let label = RichText::new(text).size(size);
                    if ui.add(Button::new(label).frame(false).truncate()).clicked() {
                        lock(&self.session).editor.collapse(Pos::new(block, 0, 0));
                        self.surface.scroll_to_block = Some(block);
                        self.surface.focus();
                    }
                });
            }
        });
    }

    fn status(&mut self, ui: &mut Ui) {
        let (words, chars, dirty) = {
            let mut s = lock(&self.session);
            if self.words.0 != s.editor.revision {
                self.words = (s.editor.revision, s.editor.doc.word_count(), s.editor.doc.char_count());
            }
            (self.words.1, self.words.2, s.is_dirty())
        };
        ui.horizontal(|ui| {
            let small = |t: String| RichText::new(t).small();
            ui.label(small(format!("{words} words")));
            ui.separator();
            ui.label(small(format!("{chars} characters")));
            ui.separator();
            ui.label(small(if dirty { "Unsaved changes" } else { "Saved" }.to_owned()));
            if let Some(c) = &self.control {
                ui.separator();
                let calls = c.calls.load(std::sync::atomic::Ordering::Relaxed);
                ui.label(small(format!("AI access on, {calls} requests")));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if tool_small(ui, icons::ZOOM_IN, "Zoom in") {
                    self.settings.zoom = (self.settings.zoom + 0.1).min(2.5);
                }
                let text = format!("{:.0}%", self.settings.zoom * 100.0);
                if ui.add(Button::new(small(text)).frame(false)).on_hover_text("Reset zoom").clicked() {
                    self.settings.zoom = 1.0;
                }
                if tool_small(ui, icons::ZOOM_OUT, "Zoom out") {
                    self.settings.zoom = (self.settings.zoom - 0.1).max(0.5);
                }
            });
        });
    }

    fn source_view(&mut self, ui: &mut Ui) {
        let mut s = lock(&self.session);
        if self.source.revision != s.editor.revision {
            self.source.text = s.editor.markdown();
            self.source.revision = s.editor.revision;
        }
        let size = self.settings.size * 0.9 * self.settings.zoom;
        let width = (820.0 * self.settings.zoom).min(ui.available_width() - 24.0);
        let pal = theme::palette(self.dark);
        ui.add_space(16.0);
        ui.horizontal(|ui| {
            ui.add_space((ui.available_width() - width) / 2.0);
            let stroke = Stroke::new(1.0, pal.page_edge);
            Frame::new().fill(pal.page).stroke(stroke).inner_margin(Margin::same(28)).show(ui, |ui| {
                ui.set_width(width - 56.0);
                let edit = egui::TextEdit::multiline(&mut self.source.text)
                    .font(FontId::monospace(size))
                    .frame(Frame::NONE)
                    .lock_focus(true)
                    .desired_width(width - 56.0)
                    .desired_rows(30);
                if ui.add(edit).changed() {
                    s.editor.set_markdown(&self.source.text);
                    self.source.revision = s.editor.revision;
                }
            });
        });
        ui.add_space(24.0);
    }

    fn page(&mut self, ui: &mut Ui) {
        let mut s = lock(&self.session);
        let folder = s.path.as_ref().and_then(|p| p.parent().map(Path::to_owned));
        let view = View {
            palette: theme::palette(self.dark),
            size: self.settings.size,
            zoom: self.settings.zoom,
            real_italic: self.real_italic,
            font_version: self.font_version,
            hover_reveal: self.settings.hover_reveal,
            matches: if self.find.open { &self.find.hits } else { &[] },
            folder: folder.as_deref(),
            active: self.dialog.is_none(),
            web: Self::web_rule(&self.settings, self.web_all),
        };
        let out = self.surface.show(ui, &mut s.editor, &view);
        drop(s);
        if out.edit_link {
            self.open_link();
        }
        if let Some(url) = out.open_url {
            self.open_address(url);
        }
        if let Some(at) = out.secondary {
            self.menu_at = Some(at);
        }
        if let Some(image) = out.pasted_picture {
            self.paste_picture(&image);
        }
        if let Some(response) = out.response {
            let at = self.menu_at;
            response.context_menu(|ui| self.page_menu(ui, at));
        }
        // The small toolbar fades in over a selection made with the mouse, and out again.
        let wanted = out.mini.filter(|_| self.dialog.is_none());
        let fade = ui.ctx().animate_bool_with_time(egui::Id::unique("mini-fade"), wanted.is_some(), 0.12);
        if let Some(ends) = wanted {
            self.mini_toolbar(ui.ctx(), ui.clip_rect(), ends, fade);
        }
    }

    /// Opens a web or mail address in the system's own program, and nothing else.
    fn open_address(&mut self, url: String) {
        let safe = ["http://", "https://", "mailto:"].iter().any(|p| url.to_lowercase().starts_with(p));
        if safe {
            let _ = open::that_detached(url);
        } else {
            self.dialog = Some(Dialog::Message(format!("Only web and mail links can be opened. This one is: {url}")));
        }
    }

    /// The notification about a new version, with its patch notes.
    fn update_card(&mut self, ctx: &egui::Context) {
        enum Act {
            Install,
            Restart,
            Page(String),
            Later,
            Skip,
            Retry,
            Dismiss,
        }
        if !self.updater.card_open {
            return;
        }
        let state = self.updater.state.clone();
        if state == State::Idle {
            self.updater.card_open = false;
            return;
        }
        let can_install = self.updater.can_install();
        let mut act = None;
        let pal = theme::palette(self.dark);
        let shadow = egui::Shadow { offset: [0, 4], blur: 18, spread: 0, color: Color32::from_black_alpha(70) };
        let frame = Frame::new()
            .fill(pal.chrome)
            .stroke(Stroke::new(1.0, pal.line))
            .corner_radius(8.0)
            .inner_margin(Margin::same(14))
            .shadow(shadow);
        let title = |text: String| RichText::new(text).font(FontId::new(16.0, theme::family("semibold")));
        egui::Window::new("update-card")
            .title_bar(false)
            .resizable(false)
            .collapsible(false)
            .anchor(egui::Align2::RIGHT_BOTTOM, vec2(-16.0, -44.0))
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width(380.0);
                match &state {
                    State::Idle => {}
                    State::Checking => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label("Checking for updates...");
                        });
                        if ui.button("Hide").clicked() {
                            act = Some(Act::Later);
                        }
                    }
                    State::UpToDate => {
                        ui.label(title("Markup is up to date".to_owned()));
                        ui.label(format!("You have version {}.", update::RELEASE));
                        ui.add_space(6.0);
                        if primary(ui, "OK").clicked() {
                            act = Some(Act::Dismiss);
                        }
                    }
                    State::Failed(message) => {
                        ui.label(title("The update did not work".to_owned()));
                        ui.label(message.as_str());
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            if primary(ui, "Try again").clicked() {
                                act = Some(Act::Retry);
                            }
                            if ui.button("Dismiss").clicked() {
                                act = Some(Act::Dismiss);
                            }
                        });
                    }
                    State::Available(release) => {
                        ui.label(title(format!("Markup {} is available", release.version)));
                        ui.label(RichText::new(format!("You have version {}.", update::RELEASE)).weak());
                        ui.add_space(6.0);
                        egui::ScrollArea::vertical().max_height(170.0).auto_shrink([false, true]).show(ui, |ui| {
                            for note in update::notes(&release.notes) {
                                match note {
                                    Note::Heading(text) => {
                                        ui.add_space(4.0);
                                        ui.label(RichText::new(text).strong());
                                    }
                                    Note::Bullet(text) => {
                                        ui.label(format!("•  {text}"));
                                    }
                                    Note::Text(text) => {
                                        ui.label(text);
                                    }
                                }
                            }
                        });
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            if can_install {
                                if primary(ui, "Install update").clicked() {
                                    act = Some(Act::Install);
                                }
                            } else if primary(ui, "Download page").clicked() {
                                act = Some(Act::Page(release.page_url().to_owned()));
                            }
                            if ui.button("Later").clicked() {
                                act = Some(Act::Later);
                            }
                            if ui.button("Skip this version").clicked() {
                                act = Some(Act::Skip);
                            }
                        });
                    }
                    State::Downloading { release, got, total } => {
                        ui.label(title(format!("Downloading Markup {}", release.version)));
                        ui.add_space(6.0);
                        let done = if *total > 0 { *got as f32 / *total as f32 } else { 0.0 };
                        ui.add(egui::ProgressBar::new(done.clamp(0.0, 1.0)).show_percentage());
                        ui.add_space(6.0);
                        if ui.button("Hide").clicked() {
                            act = Some(Act::Later);
                        }
                    }
                    State::Ready { release, .. } => {
                        ui.label(title(format!("Markup {} is ready", release.version)));
                        ui.label("It installs when you close Markup, or you can restart into it now.");
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            if primary(ui, "Restart and update").clicked() {
                                act = Some(Act::Restart);
                            }
                            if ui.button("Later").clicked() {
                                act = Some(Act::Later);
                            }
                        });
                    }
                }
            });
        match act {
            None => {}
            Some(Act::Install) => self.updater.download(ctx),
            Some(Act::Restart) => self.guard(Next::Update, ctx),
            Some(Act::Page(url)) => {
                let _ = open::that_detached(url);
            }
            Some(Act::Later) => self.updater.card_open = false,
            Some(Act::Skip) => self.updater.skip(&mut self.settings),
            Some(Act::Retry) => self.updater.check(ctx, true),
            Some(Act::Dismiss) => {
                self.updater.card_open = false;
                self.updater.state = State::Idle;
            }
        }
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.dialog.take() else { return };
        if matches!(dialog, Dialog::About) && self.about_mark.is_none() {
            self.about_mark = load_mark(ctx);
        }
        let mut keep = true;
        let mut after: Option<After> = None;
        let response = egui::Modal::new(egui::Id::unique("dialog")).show(ctx, |ui| {
            ui.set_width(match dialog {
                Dialog::Ai | Dialog::Shortcuts => 520.0,
                Dialog::Settings => 780.0,
                Dialog::About => 420.0,
                _ => 380.0,
            });
            match &mut dialog {
                Dialog::Unsaved(next) => {
                    ui.heading("Save your changes?");
                    ui.label("This document has changes that are not saved.");
                    buttons(ui, |ui| {
                        let next = next.clone();
                        if primary(ui, "Save").clicked() {
                            keep = false;
                            let (next, ctx) = (next.clone(), ctx.clone());
                            after = Some(Box::new(move |app| {
                                if app.save(false) {
                                    app.proceed(next, &ctx);
                                }
                            }));
                        }
                        if ui.button("Cancel").clicked() {
                            keep = false;
                        }
                        if ui.button("Discard").clicked() {
                            keep = false;
                            let ctx = ctx.clone();
                            after = Some(Box::new(move |app| app.proceed(next, &ctx)));
                        }
                    });
                }
                Dialog::Overwrite => {
                    ui.heading("The file changed on disk");
                    ui.label("Another program changed this file after it was opened. Saving replaces that version.");
                    buttons(ui, |ui| {
                        if ui.button("Save as…").clicked() {
                            keep = false;
                            after = Some(Box::new(|app| {
                                app.save_as();
                            }));
                        }
                        if ui.button("Replace").clicked() {
                            keep = false;
                            after = Some(Box::new(|app| {
                                app.save(true);
                            }));
                        }
                        if ui.button("Cancel").clicked() {
                            keep = false;
                        }
                    });
                }
                Dialog::Link { url, existing } => {
                    ui.heading("Link");
                    let edit =
                        ui.add(egui::TextEdit::singleline(url).desired_width(f32::INFINITY).hint_text("Address"));
                    if !edit.has_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        keep = false;
                        let url = url.clone();
                        after = Some(Box::new(move |app| app.run(Command::Link(Some(url)))));
                    } else {
                        edit.request_focus();
                    }
                    buttons(ui, |ui| {
                        if primary(ui, "Apply").clicked() {
                            keep = false;
                            let url = url.clone();
                            after = Some(Box::new(move |app| app.run(Command::Link(Some(url)))));
                        }
                        if ui.button("Cancel").clicked() {
                            keep = false;
                        }
                        if *existing && ui.button("Remove link").clicked() {
                            keep = false;
                            after = Some(Box::new(|app| app.run(Command::Link(None))));
                        }
                    });
                }
                Dialog::Ai => {
                    ui.heading("AI access");
                    ui.label(
                        "Lets an AI assistant on this computer read and edit the open document through the Model \
                         Context Protocol. Every AI edit is one undo step.",
                    );
                    let mut on = self.control.is_some();
                    if ui.checkbox(&mut on, "Allow AI access").changed() {
                        self.settings.ai_access = on;
                        self.control = None;
                        if on {
                            after = Some(Box::new({
                                let ctx = ctx.clone();
                                move |app| app.start_ai(&ctx)
                            }));
                        }
                    }
                    ui.separator();
                    ui.label("Add Markup to your assistant with this configuration:");
                    let server = std::env::current_exe()
                        .ok()
                        .and_then(|p| p.parent().map(|d| d.join(format!("markup-mcp{}", std::env::consts::EXE_SUFFIX))))
                        .unwrap_or_else(|| "markup-mcp".into());
                    let config = match std::env::var_os("APPIMAGE") {
                        // Inside an AppImage the server is reached through the same file.
                        Some(image) => serde_json::json!({
                            "mcpServers": { "markup": { "command": PathBuf::from(image), "args": ["--mcp"] } }
                        }),
                        None => serde_json::json!({ "mcpServers": { "markup": { "command": server } } }),
                    };
                    let mut text = serde_json::to_string_pretty(&config).unwrap_or_default();
                    ui.add(
                        egui::TextEdit::multiline(&mut text.as_str())
                            .code_editor()
                            .desired_rows(7)
                            .desired_width(f32::INFINITY),
                    );
                    buttons(ui, |ui| {
                        if primary(ui, "Done").clicked() {
                            keep = false;
                        }
                        if ui.button("Copy configuration").clicked() {
                            ctx.copy_text(std::mem::take(&mut text));
                        }
                    });
                }
                Dialog::About => {
                    let accent = theme::palette(self.dark).accent;
                    ui.vertical_centered(|ui| {
                        ui.add_space(10.0);
                        if let Some(mark) = &self.about_mark {
                            // The picture is drawn at twice its size on screen, so it stays sharp.
                            ui.add(egui::Image::new(mark).fit_to_exact_size(mark.size_vec2() / 2.0).tint(accent));
                        }
                        ui.add_space(14.0);
                        ui.label(RichText::new("Markup").font(FontId::new(32.0, theme::family("semibold"))));
                        ui.label(RichText::new(format!("Version {}", update::RELEASE)).weak());
                        ui.add_space(8.0);
                        ui.label("Write Markdown the way you write a document.");
                    });
                    ui.add_space(14.0);
                    ui.separator();
                    ui.add_space(6.0);
                    let system = match std::env::consts::OS {
                        "windows" => "Windows",
                        "macos" => "macOS",
                        "linux" => "Linux",
                        other => other,
                    };
                    let rows = [
                        ("License", "PolyForm Noncommercial 1.0.0".to_owned()),
                        ("Built with", "Rust and egui".to_owned()),
                        ("Page font", "Lexend, SIL Open Font License".to_owned()),
                        ("Icons", "Material Icons, Apache License 2.0".to_owned()),
                        ("System", format!("{system}, {}", std::env::consts::ARCH)),
                    ];
                    egui::Grid::new("about").num_columns(2).spacing([22.0, 6.0]).show(ui, |ui| {
                        for (what, value) in rows {
                            ui.label(RichText::new(what).weak());
                            ui.label(value);
                            ui.end_row();
                        }
                    });
                    buttons(ui, |ui| {
                        if primary(ui, "Close").clicked() {
                            keep = false;
                        }
                        if ui.button("Project page").clicked() {
                            let _ = open::that_detached("https://github.com/MAGOOSKEE/markup");
                        }
                    });
                }
                Dialog::Settings => self.settings_ui(ui, ctx, &mut keep, &mut after),
                Dialog::Shortcuts => {
                    ui.heading("Keyboard shortcuts");
                    let cmd = if cfg!(target_os = "macos") { "⌘" } else { "Ctrl " };
                    let rows = [
                        ("Bold, italic, inline code", "B, I, E"),
                        ("Strikethrough", "Shift X"),
                        ("Link", "K"),
                        ("Clear formatting", "\\"),
                        ("Paragraph, headings 1 to 6", "0, 1 to 6"),
                        ("Numbered, bulleted, task list", "Shift 7, 8, 9"),
                        ("Quote, code block", "Shift Q, Shift K"),
                        ("Settings", ","),
                        ("Home page", "Shift H"),
                        ("Align left, center, right", "Shift L, E, R"),
                        ("Indent, outdent", "], ["),
                        ("Leave a code block or table", "Enter"),
                        ("Find and replace", "F"),
                        ("Markdown source", "/"),
                        ("Outline", "Shift O"),
                        ("Open a link", "Click"),
                        ("Paste as plain text", "Shift V"),
                    ];
                    egui::Grid::new("keys").num_columns(2).spacing([40.0, 6.0]).show(ui, |ui| {
                        for (what, keys) in rows {
                            ui.label(what);
                            ui.label(RichText::new(format!("{cmd} {keys}")).weak());
                            ui.end_row();
                        }
                    });
                    buttons(ui, |ui| {
                        if primary(ui, "Close").clicked() {
                            keep = false;
                        }
                    });
                }
                Dialog::Message(text) => {
                    ui.heading("Markup");
                    ui.label(text.as_str());
                    buttons(ui, |ui| {
                        if primary(ui, "Close").clicked() {
                            keep = false;
                        }
                    });
                }
            }
        });
        if response.should_close() {
            keep = false;
        }
        if keep {
            self.dialog = Some(dialog);
        } else {
            self.surface.focus();
        }
        if let Some(f) = after {
            f(self);
        }
    }
}

impl eframe::App for App {
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.updater.finish(&self.settings);
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // The system can change its mind while the program runs, so this is checked every frame.
        let dark = self.settings.theme.is_dark(ctx.system_theme());
        if dark != self.dark {
            self.dark = dark;
            theme::apply(&ctx, dark);
        }
        lock(&self.session).editor.autoformat = self.settings.autoformat;
        self.updater.poll(&ctx, &mut self.settings);
        if self.updater.due(&self.settings) {
            self.updater.check(&ctx, false);
        }
        self.shortcuts(&ctx);
        if ctx.input(|i| i.viewport().close_requested()) && !self.quitting && lock(&self.session).is_dirty() {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.dialog = Some(Dialog::Unsaved(Next::Quit));
        }
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        for path in dropped {
            let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            if ["png", "jpg", "jpeg", "gif", "webp"].contains(&ext.as_str()) {
                self.add_image(&path);
            } else if self.dialog.is_none() {
                self.guard(Next::Open(Some(path)), &ctx);
            }
        }
        if self.find.open {
            self.refresh_hits();
        }

        let pal = theme::palette(self.dark);
        let bar = |m: Margin| Frame::new().fill(pal.chrome).inner_margin(m);
        egui::Panel::top("menu").frame(bar(Margin::symmetric(8, 3))).show(ui, |ui| self.menu(ui));
        if !self.home {
            egui::Panel::top("tools").frame(bar(Margin::symmetric(8, 5))).show(ui, |ui| self.toolbar(ui));
            if self.find.open && !self.source.open {
                egui::Panel::top("find").frame(bar(Margin::symmetric(10, 5))).show(ui, |ui| self.find_bar(ui));
            }
            let blocked = self.web_blocked();
            if !blocked.is_empty() {
                egui::Panel::top("web").frame(bar(Margin::symmetric(10, 6))).show(ui, |ui| self.web_bar(ui, &blocked));
            }
            egui::Panel::bottom("status").frame(bar(Margin::symmetric(12, 3))).show(ui, |ui| self.status(ui));
            if self.settings.outline {
                egui::Panel::left("outline")
                    .frame(bar(Margin::symmetric(12, 6)))
                    .default_size(210.0)
                    .resizable(true)
                    .show(ui, |ui| self.outline(ui));
            }
        }
        egui::CentralPanel::default().frame(Frame::new().fill(pal.canvas)).show(ui, |ui| {
            ScrollArea::vertical().id_salt((self.source.open, self.home)).auto_shrink(false).show(ui, |ui| {
                if self.home {
                    self.home_view(ui)
                } else if self.source.open {
                    self.source_view(ui)
                } else {
                    self.page(ui)
                }
            });
        });
        self.dialogs(&ctx);
        self.update_card(&ctx);

        let title = {
            let mut s = lock(&self.session);
            let mark = if s.is_dirty() { " (edited)" } else { "" };
            if self.home { "Home · Markup".to_owned() } else { format!("{}{mark} · Markup", s.name()) }
        };
        if title != self.title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.title = title;
        }
        if self.settings != self.stored && !ctx.input(|i| i.pointer.any_down()) {
            self.settings.store();
            self.stored = self.settings.clone();
        }
    }
}

fn icon_button(icon: &str, on: bool, ui: &Ui) -> Button<'static> {
    let v = &ui.visuals().widgets;
    let text = RichText::new(icon.to_owned()).font(FontId::new(19.0, theme::family("icons")));
    let fill = if on { v.active.weak_bg_fill } else { Color32::TRANSPARENT };
    Button::new(text).fill(fill).stroke(Stroke::NONE).min_size(vec2(28.0, 28.0))
}

/// A toolbar button. With `on`, it is a toggle and shows its state.
fn tool(ui: &mut Ui, icon: &str, tip: &str, enabled: bool, on: impl Into<Option<bool>>) -> bool {
    let on = on.into();
    let button = icon_button(icon, on == Some(true), ui);
    let r = ui.add_enabled(enabled, button).on_hover_text(tip);
    r.widget_info(|| match on {
        Some(on) => egui::WidgetInfo::selected(egui::Role::Button, enabled, on, tip),
        None => egui::WidgetInfo::labeled(egui::Role::Button, enabled, tip),
    });
    r.clicked()
}

fn tool_small(ui: &mut Ui, icon: &str, tip: &str) -> bool {
    let text = RichText::new(icon).font(FontId::new(16.0, theme::family("icons")));
    let r = ui.add(Button::new(text).frame(false)).on_hover_text(tip);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tip));
    r.clicked()
}

fn divider(ui: &mut Ui) {
    ui.add_space(3.0);
    ui.add(egui::Separator::default().vertical().spacing(7.0));
    ui.add_space(3.0);
}

/// The logo mark as a white shape on a clear background, tinted when it is drawn.
fn load_mark(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let image = image::load_from_memory(include_bytes!("../../../assets/icons/mark.png")).ok()?;
    let image = image.resize(264, 264, image::imageops::FilterType::Lanczos3).to_rgba8();
    let size = [image.width() as usize, image.height() as usize];
    let pixels = egui::ColorImage::from_rgba_unmultiplied(size, &image);
    Some(ctx.load_texture("markup-mark", pixels, egui::TextureOptions::LINEAR))
}

fn buttons(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    ui.add_space(12.0);
    // A fixed height keeps the buttons under the content instead of in the middle of the leftover space.
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 30.0), Layout::right_to_left(Align::Center), add);
}

fn primary(ui: &mut Ui, text: &str) -> egui::Response {
    let accent = ui.visuals().hyperlink_color;
    let on = if ui.visuals().dark_mode { Color32::BLACK } else { Color32::WHITE };
    // The text color is set for the whole button, because a color on the text alone is overridden.
    ui.scope(|ui| {
        ui.visuals_mut().override_text_color = Some(on);
        ui.add(Button::new(RichText::new(text)).fill(accent))
    })
    .inner
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;

    fn window(markdown: &str, settings: Settings) -> Harness<'static, App> {
        let mut harness = Harness::builder()
            .with_size(vec2(1200.0, 800.0))
            .with_step_dt(1.0 / 60.0)
            .build_eframe(|cc| App::with_settings(&cc.egui_ctx, None, settings));
        // Tests may fetch from a server of their own, and from nowhere else.
        harness.state_mut().surface.use_web_policy(crate::web::Policy::local_testing());
        lock(&harness.state().session).editor = core::Editor::from_markdown(markdown);
        harness.run_steps(4);
        harness
    }

    fn text(h: &Harness<'static, App>) -> String {
        lock(&h.state().session).editor.markdown()
    }

    /// Opens the alignment dropdown and picks one of its entries.
    fn choose(h: &mut Harness<'static, App>, name: &str) {
        h.get_by_label("Alignment").click();
        h.run_steps(3);
        h.get_by_label_contains(name).click();
        h.run_steps(3);
    }

    /// Moves the pointer onto a control and waits for a dialog to finish fading in, as a
    /// person would, then clicks it. A click that comes too early is ignored.
    fn click_on(h: &mut Harness<'static, App>, label: &str) {
        h.get_by_label(label).hover();
        h.run_steps(30);
        h.get_by_label(label).click();
        h.run_steps(3);
    }

    fn type_text(h: &mut Harness<'static, App>, s: &str) {
        for c in s.chars() {
            h.event(egui::Event::Text(c.to_string()));
            h.run_steps(1);
        }
    }

    #[test]
    fn typing_and_shortcuts_reach_the_document() {
        let mut h = window("", Settings::default());
        type_text(&mut h, "# Title");
        h.key_press(Key::Enter);
        h.run_steps(2);
        h.key_press_modifiers(Modifiers::COMMAND, Key::B);
        h.run_steps(2);
        type_text(&mut h, "bold");
        assert_eq!(text(&h), "# Title\n\n**bold**\n");
        h.key_press(Key::ArrowUp);
        h.run_steps(2);
        assert_eq!(lock(&h.state().session).editor.head.block, 0);
    }

    #[test]
    fn toolbar_formats_the_selection() {
        let mut h = window("some words\n", Settings::default());
        lock(&h.state().session).editor.select(Pos::new(0, 0, 0), Pos::new(0, 0, 4));
        h.run_steps(2);
        h.get_by_label("Bold").click();
        h.run_steps(3);
        assert_eq!(text(&h), "**some** words\n");
        h.get_by_label("Bulleted list").click();
        h.run_steps(3);
        assert_eq!(text(&h), "- **some** words\n");
    }

    #[test]
    fn alignment_buttons_and_shortcuts_move_text_and_pictures() {
        let settings = Settings { outline: false, ..Settings::default() };
        let mut h = window("some words\n\n![i](none.png)\n", settings);
        let left = |h: &Harness<'static, App>, block| h.state().surface.caret_of(Pos::new(block, 0, 0)).left();
        let (text_start, picture_start) = (left(&h, 0), left(&h, 1));
        lock(&h.state().session).editor.collapse(Pos::new(0, 0, 0));
        h.run_steps(2);

        choose(&mut h, "Center");
        assert_eq!(text(&h), "<div align=\"center\">\n\nsome words\n\n</div>\n\n![i](none.png)\n");
        let centered = left(&h, 0);
        assert!(centered > text_start + 100.0, "{centered} {text_start}");

        choose(&mut h, "Align right");
        assert!(text(&h).starts_with("<div align=\"right\">"));
        assert!(left(&h, 0) > centered + 50.0);
        assert!(lock(&h.state().session).editor.doc.blocks[0].aligned() == core::Align::Right);

        choose(&mut h, "Align left");
        assert_eq!(text(&h), "some words\n\n![i](none.png)\n");
        assert_eq!(left(&h, 0), text_start);

        // The shortcuts do the same, and pictures move as a whole.
        let both = Modifiers::COMMAND | Modifiers::SHIFT;
        h.key_press_modifiers(both, Key::E);
        h.run_steps(3);
        assert!(text(&h).starts_with("<div align=\"center\">"));
        h.key_press_modifiers(both, Key::L);
        h.run_steps(3);
        lock(&h.state().session).editor.collapse(Pos::new(1, 0, 0));
        h.run_steps(2);
        h.key_press_modifiers(both, Key::R);
        h.run_steps(3);
        assert_eq!(text(&h), "some words\n\n<div align=\"right\">\n\n![i](none.png)\n\n</div>\n");
        assert!(left(&h, 1) > picture_start + 100.0);
    }

    #[test]
    fn alignment_buttons_follow_the_caret() {
        let mut h = window("one\n\n- item\n\n| a | b |\n|:--|--:|\n| 1 | 2 |\n", Settings::default());
        let at = |h: &mut Harness<'static, App>, pos: Pos| {
            lock(&h.state().session).editor.collapse(pos);
            h.run_steps(3);
        };
        // A list item cannot be aligned, so the button is off and does nothing.
        at(&mut h, Pos::new(1, 0, 1));
        let before = text(&h);
        h.get_by_label("Alignment").click();
        h.run_steps(3);
        assert!(h.query_by_label_contains("Center").is_none(), "the dropdown is disabled");
        assert_eq!(text(&h), before);
        // In a table the buttons move the column under the caret.
        at(&mut h, Pos::new(2, 0, 0));
        choose(&mut h, "Center");
        assert!(text(&h).contains("| :-: |"), "{}", text(&h));
    }

    #[test]
    fn the_welcome_page_is_fully_modelled_and_replaces_the_document() {
        let page = Session::welcome();
        let doc = &page.editor.doc;
        assert!(doc.blocks.iter().all(|b| b.kind != Kind::Raw), "every part of the page is shown as formatted text");
        assert!(doc.blocks.iter().any(|b| b.aligned() == core::Align::Center));
        assert!(doc.blocks.iter().any(|b| matches!(b.kind, Kind::Table { .. })));
        assert_eq!(page.editor.markdown(), include_str!("../../../assets/welcome.md"));
        assert!(page.path.is_none());

        let mut h = window(
            "# Mine
",
            Settings::default(),
        );
        let ctx = h.ctx.clone();
        h.state_mut().proceed(Next::Welcome, &ctx);
        h.run_steps(6);
        assert!(text(&h).starts_with("<div align=\"center\">"));
        assert!(!lock(&h.state().session).is_dirty());
        // The built in icon loads without any file.
        assert!(h.state().surface.galleys().len() > 5);
    }

    #[test]
    fn the_theme_follows_the_system_unless_chosen() {
        let mut h = window("text\n", Settings::default());
        h.input_mut().system_theme = Some(egui::Theme::Dark);
        h.run_steps(3);
        assert!(h.state().dark, "dark when the system is dark");
        h.input_mut().system_theme = Some(egui::Theme::Light);
        h.run_steps(3);
        assert!(!h.state().dark, "light again when the system changes");
        h.state_mut().settings.theme = ThemeMode::Dark;
        h.run_steps(3);
        assert!(h.state().dark, "a choice wins over the system");
        h.input_mut().system_theme = Some(egui::Theme::Dark);
        h.state_mut().settings.theme = ThemeMode::Light;
        h.run_steps(3);
        assert!(!h.state().dark);
    }

    #[test]
    fn the_settings_window_changes_behavior() {
        let mut h = window("", Settings::default());
        h.state_mut().dialog = Some(Dialog::Settings);
        h.run_steps(4);
        click_on(&mut h, "Dark");
        assert_eq!(h.state().settings.theme, ThemeMode::Dark);
        assert!(h.state().dark);
        click_page(&mut h, "Editing");
        click_switch(&mut h, "Turn typed Markdown into formatting");
        assert!(!h.state().settings.autoformat);
        assert!(!lock(&h.state().session).editor.autoformat);
        click_on(&mut h, "Restore defaults");
        assert_eq!(h.state().settings.theme, ThemeMode::System);
        assert!(h.state().settings.autoformat);
        click_on(&mut h, "Done");
        assert!(h.state().dialog.is_none());
    }

    #[test]
    fn the_about_window_shows_the_logo_and_version() {
        let mut h = window("", Settings::default());
        h.state_mut().dialog = Some(Dialog::About);
        h.run_steps(4);
        assert!(h.state().about_mark.is_some());
        h.get_by_label_contains(env!("CARGO_PKG_VERSION"));
        h.get_by_label("Project page");
    }

    fn release(version: &str) -> update::Release {
        let body = "### What is new

* Faster saving
* A brighter theme

### Downloads

| a | b |";
        let json = serde_json::json!({
            "tag_name": format!("v{version}"),
            "body": body,
            "html_url": format!("https://github.com/MAGOOSKEE/markup/releases/tag/v{version}"),
            "assets": [],
        });
        update::parse_release(&json.to_string()).expect("a release")
    }

    #[test]
    fn a_found_update_shows_its_patch_notes_and_can_be_skipped() {
        let mut h = window(
            "text
",
            Settings::default(),
        );
        h.state_mut().updater.found(release("9.0.0"));
        h.run_steps(3);
        h.get_by_label_contains("Markup 9.0.0 is available");
        h.get_by_label_contains("Faster saving");
        h.get_by_label_contains("A brighter theme");
        // A copy that cannot replace itself points to the download page instead.
        h.get_by_label("Download page");
        assert!(h.query_by_label("Install update").is_none());
        h.get_by_label("Skip this version").click();
        h.run_steps(3);
        assert_eq!(h.state().settings.skipped_update, "9.0.0");
        assert!(h.query_by_label_contains("is available").is_none());
    }

    #[test]
    fn an_update_installs_from_the_notification_when_this_copy_can_replace_itself() {
        let mut h = window(
            "text
",
            Settings::default(),
        );
        h.state_mut().updater.set_kind(update::Kind::Windows);
        h.state_mut().updater.found(release("9.0.0"));
        h.run_steps(3);
        assert!(h.query_by_label("Download page").is_none());
        h.get_by_label("Install update").click();
        h.run_steps(3);
        h.get_by_label_contains("Downloading Markup 9.0.0");

        h.state_mut().updater.state = update::State::Ready { release: release("9.0.0"), file: "update.exe".into() };
        h.run_steps(3);
        h.get_by_label("Later").click();
        h.run_steps(3);
        assert!(h.query_by_label("Restart and update").is_none(), "hidden for now");

        h.state_mut().updater.card_open = true;
        h.run_steps(3);
        h.get_by_label("Restart and update").click();
        h.run_steps(3);
        assert_eq!(h.state().updater.install_on_exit, Some(true), "the program closes into the installer");
    }

    #[test]
    fn the_settings_window_controls_update_checks_and_installs() {
        let mut h = window("", Settings::default());
        h.state_mut().dialog = Some(Dialog::Settings);
        h.run_steps(4);
        click_page(&mut h, "Updates");
        assert!(h.state().settings.check_updates && h.state().settings.install_updates);
        // This copy cannot replace itself, so installing is not offered.
        click_switch(&mut h, "Install updates automatically");
        assert!(h.state().settings.install_updates);
        h.state_mut().updater.set_kind(update::Kind::Windows);
        h.run_steps(3);
        click_switch(&mut h, "Install updates automatically");
        assert!(!h.state().settings.install_updates);
        click_switch(&mut h, "Check for updates automatically");
        assert!(!h.state().settings.check_updates);
        assert!(!h.state().updater.due(&h.state().settings));
    }

    #[test]
    fn the_settings_pages_hold_the_start_up_choices() {
        let mut h = window("", Settings::default());
        h.state_mut().settings.recent = vec![PathBuf::from("a.md")];
        h.state_mut().dialog = Some(Dialog::Settings);
        h.run_steps(4);
        click_page(&mut h, "Start up");
        click_switch(&mut h, "Start on the home page");
        assert!(!h.state().settings.start_home);
        click_switch(&mut h, "Show the welcome tour");
        assert!(h.state().settings.welcomed, "switching the tour card off marks it as taken");
        click_on(&mut h, "Clear the list");
        assert!(h.state().settings.recent.is_empty());
        click_page(&mut h, "AI access");
        h.get_by_label("Show configuration");
        click_page(&mut h, "Appearance");
        h.get_by_label("Light");
    }

    /// Opens one page of the settings window, found by its role among the names that repeat elsewhere.
    fn click_page(h: &mut Harness<'static, App>, name: &str) {
        h.get_by_role_and_label(egui::Role::Tab, name).hover();
        h.run_steps(30);
        h.get_by_role_and_label(egui::Role::Tab, name).click();
        h.run_steps(3);
    }

    /// Switches are found by their role, since their name is also written beside them.
    fn click_switch(h: &mut Harness<'static, App>, label: &str) {
        h.get_by_role_and_label(egui::Role::Switch, label).hover();
        h.run_steps(30);
        h.get_by_role_and_label(egui::Role::Switch, label).click();
        h.run_steps(3);
    }

    fn note_file(name: &str, text: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("markup-home-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("folder");
        let path = dir.join(name);
        std::fs::write(&path, text).expect("file");
        path
    }

    #[test]
    fn the_home_page_greets_and_offers_the_ways_to_begin() {
        let mut h = window("# Mine\n", Settings::default());
        h.state_mut().go_home();
        h.run_steps(4);
        let greeting = h.state().greeting.clone();
        assert!(!greeting.is_empty() && !h.state().tip.is_empty());
        h.get_by_label_contains(&greeting);
        h.get_by_label("New document");
        h.get_by_label("Open a file");
        h.get_by_label("Take the tour");
        assert!(h.query_by_label("Bold").is_none(), "the editing toolbar is not shown");
        assert_eq!(h.state().settings.last_greeting, greeting, "remembered, so it is not repeated at once");
        // A new greeting each time the home page opens, never the same twice in a row.
        for _ in 0..6 {
            let before = h.state().greeting.clone();
            h.state_mut().go_home();
            assert_ne!(h.state().greeting, before);
        }
    }

    #[test]
    fn the_home_page_lists_recent_documents_and_opens_them() {
        let path = note_file("notes.md", "# From disk\n");
        let mut h = window("", Settings::default());
        h.state_mut().settings.recent = vec![path.clone(), PathBuf::from("gone/missing.md")];
        h.state_mut().go_home();
        h.run_steps(4);
        assert!(!h.state().recent[0].missing && h.state().recent[1].missing);
        h.get_by_label("Open missing.md");
        click_on(&mut h, "Open notes.md");
        assert!(!h.state().home, "opening a document leaves the home page");
        assert_eq!(text(&h), "# From disk\n");
        assert_eq!(h.state().settings.recent[0], lock(&h.state().session).path.clone().expect("path"));
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn the_recent_list_can_be_cleared_from_the_home_page() {
        let mut h = window("", Settings::default());
        h.state_mut().settings.recent = vec![PathBuf::from("a.md"), PathBuf::from("b.md")];
        h.state_mut().go_home();
        h.run_steps(4);
        click_on(&mut h, "Clear the list");
        assert!(h.state().settings.recent.is_empty());
        assert!(h.state().recent.is_empty());
    }

    #[test]
    fn the_home_page_starts_a_new_document_or_the_tour() {
        let mut h = window("", Settings::default());
        h.state_mut().go_home();
        h.run_steps(4);
        click_on(&mut h, "New document");
        assert!(!h.state().home);
        assert_eq!(text(&h), "", "a blank document");

        h.state_mut().go_home();
        h.run_steps(4);
        assert!(!h.state().settings.welcomed);
        click_on(&mut h, "Start the tour");
        assert!(!h.state().home && h.state().settings.welcomed);
        assert!(text(&h).starts_with("<div align=\"center\">"), "the welcome page is open");

        h.state_mut().go_home();
        h.run_steps(4);
        assert!(h.query_by_label("Start the tour").is_none(), "the tour card is gone once it was taken");
    }

    #[test]
    fn the_home_page_can_return_to_the_open_document() {
        let mut h = window("# Mine\n", Settings::default());
        lock(&h.state().session).editor.insert_text("x");
        h.state_mut().go_home();
        h.run_steps(4);
        h.get_by_label_contains("Continue with Untitled");
        click_on(&mut h, "Continue");
        assert!(!h.state().home);
        // The shortcut goes back to the home page.
        h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::H);
        h.run_steps(4);
        assert!(h.state().home);
    }

    #[test]
    fn the_home_page_points_to_an_update() {
        let mut h = window("", Settings::default());
        h.state_mut().go_home();
        h.run_steps(3);
        assert!(h.query_by_label("See what is new").is_none());
        h.state_mut().updater.found(release("9.0.0"));
        h.state_mut().updater.card_open = false;
        h.run_steps(4);
        click_on(&mut h, "See what is new");
        assert!(h.state().updater.card_open);
    }

    /// Chooses an entry of an open menu. Entries can have an icon in front of their words, and the
    /// toolbar and the menu bar repeat some names, so the last match is the one in the popup.
    fn click_item(h: &mut Harness<'static, App>, words: &str) {
        let nodes: Vec<_> = h.query_all_by_label_contains(words).collect();
        let node = nodes.last().unwrap_or_else(|| panic!("no menu entry says {words:?}"));
        node.hover();
        h.run_steps(30);
        let nodes: Vec<_> = h.query_all_by_label_contains(words).collect();
        nodes.last().expect("still there").click();
        h.run_steps(3);
    }

    fn right_click(h: &mut Harness<'static, App>, block: usize, off: usize) {
        let pos = at(h, block, off);
        h.event(egui::Event::PointerMoved(pos));
        h.run_steps(2);
        for pressed in [true, false] {
            let (button, modifiers) = (egui::PointerButton::Secondary, Modifiers::default());
            h.event(egui::Event::PointerButton { pos, button, pressed, modifiers });
            h.run_steps(2);
        }
        h.run_steps(30);
    }

    fn at(h: &Harness<'static, App>, block: usize, off: usize) -> egui::Pos2 {
        h.state().surface.caret_of(Pos::new(block, 0, off)).center()
    }

    fn cell_text(h: &Harness<'static, App>, block: usize) -> String {
        lock(&h.state().session).editor.doc.blocks[block].cells[0].text()
    }

    #[test]
    fn cut_and_paste_events_move_text_and_a_plain_paste_drops_the_formatting() {
        let mut h = window("hello world\n", Settings { outline: false, ..Settings::default() });
        h.state_mut().surface.focus();
        h.run_steps(3);
        lock(&h.state().session).editor.select(Pos::new(0, 0, 0), Pos::new(0, 0, 6));
        h.event(egui::Event::Cut);
        h.run_steps(3);
        assert_eq!(cell_text(&h, 0), "world");
        h.event(egui::Event::Paste("hello ".into()));
        h.run_steps(3);
        assert_eq!(cell_text(&h, 0), "hello world");
        // Markdown that is pasted becomes formatting, unless the paste is asked to be plain.
        h.event(egui::Event::Paste("**bold**".into()));
        h.run_steps(3);
        let styled = lock(&h.state().session).editor.doc.blocks[0].cells[0].runs.iter().any(|r| r.style.bold);
        assert!(styled, "a normal paste reads Markdown");
        h.state_mut().surface.plain_paste = true;
        h.event(egui::Event::Paste("**kept**".into()));
        h.run_steps(3);
        assert!(cell_text(&h, 0).contains("**kept**"), "{}", cell_text(&h, 0));
        assert!(!h.state().surface.plain_paste, "asked for once only");
    }

    #[test]
    fn the_right_click_menu_opens_on_the_page_and_keeps_a_selection_it_was_opened_in() {
        let mut h = window("one two three\n", Settings { outline: false, ..Settings::default() });
        lock(&h.state().session).editor.select(Pos::new(0, 0, 0), Pos::new(0, 0, 3));
        h.run_steps(3);
        // Pressed inside the selection: it stays, so Cut and Copy have something to work on.
        right_click(&mut h, 0, 1);
        h.get_by_label_contains("Paste as plain text");
        assert!(lock(&h.state().session).editor.has_selection());
        h.key_press(Key::Escape);
        h.run_steps(5);
        // Pressed outside it: the caret goes there, as in every editor.
        right_click(&mut h, 0, 11);
        let editor_head = lock(&h.state().session).editor.head;
        assert_eq!(editor_head.off, 11);
        assert!(!lock(&h.state().session).editor.has_selection());
        h.get_by_label_contains("Select all");
    }

    #[test]
    fn the_menu_formats_text_changes_size_and_edits_tables() {
        let mut h = window("one two three\n", Settings { outline: false, ..Settings::default() });
        lock(&h.state().session).editor.select(Pos::new(0, 0, 4), Pos::new(0, 0, 7));
        h.run_steps(3);
        right_click(&mut h, 0, 5);
        click_item(&mut h, "Format");
        click_item(&mut h, "Bold");
        assert_eq!(text(&h), "one **two** three\n");

        right_click(&mut h, 0, 5);
        click_item(&mut h, "Text size");
        click_item(&mut h, "Larger");
        assert!((h.state().settings.zoom - 1.1).abs() < 0.001, "{}", h.state().settings.zoom);
        right_click(&mut h, 0, 5);
        click_item(&mut h, "Text size");
        click_item(&mut h, "Actual size");
        assert_eq!(h.state().settings.zoom, 1.0);
        right_click(&mut h, 0, 5);
        click_item(&mut h, "Text size");
        click_item(&mut h, "20 points");
        assert_eq!(h.state().settings.size, 20.0);
    }

    #[test]
    fn the_menu_offers_link_actions_only_over_a_link() {
        let mut h =
            window("[site](https://example.com) and plain text\n", Settings { outline: false, ..Settings::default() });
        right_click(&mut h, 0, 2);
        h.get_by_label_contains("Open link");
        h.get_by_label_contains("Copy link address");
        h.get_by_label_contains("Remove link");
        click_item(&mut h, "Remove link");
        assert_eq!(text(&h), "site and plain text\n");
        right_click(&mut h, 0, 12);
        assert!(h.query_by_label_contains("Open link").is_none());
    }

    #[test]
    fn a_picture_on_the_clipboard_is_saved_beside_the_document() {
        let dir = std::env::temp_dir().join(format!("markup-paste-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("folder");
        let path = dir.join("page.md");
        std::fs::write(&path, "Some text\n").expect("document");
        let mut h = window("", Settings { outline: false, ..Settings::default() });
        h.state_mut().load(&path);
        h.state_mut().surface.focus();
        h.run_steps(3);
        let picture = || egui::ColorImage::filled([4, 3], egui::Color32::from_rgb(200, 30, 30));
        h.event(egui::Event::PasteImage(Arc::new(picture())));
        h.run_steps(4);
        h.event(egui::Event::PasteImage(Arc::new(picture())));
        h.run_steps(4);
        for name in ["pasted-picture-1.png", "pasted-picture-2.png"] {
            let saved = image::open(dir.join(name)).expect(name);
            assert_eq!((saved.width(), saved.height()), (4, 3));
        }
        assert!(
            text(&h).contains("![](pasted-picture-1.png)") && text(&h).contains("![](pasted-picture-2.png)"),
            "{}",
            text(&h)
        );
        let _ = std::fs::remove_dir_all(dir);

        // Without a file there is nowhere to put it, and the person is told.
        let mut loose = window("", Settings::default());
        loose.state_mut().surface.focus();
        loose.run_steps(3);
        loose.event(egui::Event::PasteImage(Arc::new(picture())));
        loose.run_steps(4);
        assert!(matches!(loose.state().dialog, Some(Dialog::Message(_))));
    }

    #[test]
    fn a_project_page_with_html_pictures_alerts_and_badges_draws_and_saves_exactly() {
        let dir = std::env::temp_dir().join(format!("markup-page-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("folder");
        image::RgbaImage::from_pixel(80, 40, image::Rgba([20, 90, 200, 255]))
            .save(dir.join("banner.png"))
            .expect("picture");
        let page = "<div align=\"center\">\n\n<img src=\"banner.png\" width=\"60\" alt=\"Banner\">\n\n[![Release](https://img.shields.io/r.svg)](https://github.com/o/r) <sub>small</sub>\n\n</div>\n\n> [!TIP]\n> A **useful** hint.\n\n| a | b |\n|---|---|\n| ![x](banner.png) | text |\n";
        let path = dir.join("README.md");
        std::fs::write(&path, page).expect("page");
        let mut h = window("", Settings { outline: false, ..Settings::default() });
        h.state_mut().load(&path);
        h.run_steps(30);
        {
            let s = lock(&h.state().session);
            let kinds: Vec<_> = s.editor.doc.blocks.iter().map(|b| b.kind.clone()).collect();
            assert!(kinds.iter().all(|k| *k != Kind::Raw), "{kinds:?}");
            assert!(s.editor.doc.blocks.iter().any(|b| b.alert_kind() == Some(core::AlertKind::Tip)));
        }
        assert!(h.state().surface.picture_loaded(&dir.join("banner.png")), "the picture beside the page is loaded");
        assert_eq!(text(&h), page, "nothing is lost by drawing it");
        // The badge is drawn as its label, not as its address.
        let shown = h.state().surface.galleys().iter().map(|g| g.text().to_owned()).collect::<Vec<_>>().join("|");
        assert!(shown.contains("Release") && !shown.contains("shields.io"), "{shown}");
        assert!(shown.contains("small") && !shown.contains("<sub>"), "{shown}");
        let _ = std::fs::remove_dir_all(dir);
    }

    const BADGE_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="90" height="20"><rect width="90" height="20" fill="#4c1"/><text x="45" y="14" fill="#fff" font-size="11" text-anchor="middle">release</text></svg>"##;

    /// A page that asks for two pictures on a server of its own, and how often that server is asked.
    fn web_page_server() -> (String, String, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
        use crate::web::tests::{OK_PNG, png, serve};
        let hits = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let svg = "HTTP/1.1 200 OK\r\nContent-Type: image/svg+xml; charset=utf-8".to_owned();
        let port = serve(
            hits.clone(),
            vec![("/badge.svg", svg, BADGE_SVG.as_bytes().to_vec()), ("/shot.png", OK_PNG.to_owned(), png())],
        );
        let badge = format!("http://127.0.0.1:{port}/badge.svg");
        let shot = format!("http://127.0.0.1:{port}/shot.png");
        let page = format!("Release: ![Release]({badge}) and text after it.\n\n![Screenshot]({shot})\n");
        (page, badge, hits)
    }

    fn web_window(page: &str, settings: Settings) -> Harness<'static, App> {
        let mut h = window(page, Settings { outline: false, ..settings });
        h.state_mut().surface.use_web_policy(crate::web::Policy::local_testing());
        h.run_steps(10);
        h
    }

    /// Lets the pictures that were asked for arrive.
    fn wait_for_pictures(h: &mut Harness<'static, App>, url: &str) {
        for _ in 0..200 {
            h.run_steps(2);
            if h.state().surface.web_state(url) == "ready" {
                h.run_steps(4);
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let why = h.state().surface.web_failure(url);
        panic!("the picture never arrived: {} {why:?}", h.state().surface.web_state(url));
    }

    fn requests(hits: &std::sync::Arc<std::sync::atomic::AtomicUsize>) -> usize {
        hits.load(std::sync::atomic::Ordering::SeqCst)
    }

    #[test]
    fn pictures_from_the_web_are_blocked_and_asked_about_and_nothing_is_sent_until_allowed() {
        let (page, badge, hits) = web_page_server();
        let mut h = web_window(&page, Settings::default());
        h.get_by_label_contains("2 pictures on 127.0.0.1");
        h.get_by_label("Load pictures");
        h.get_by_label("Always from this site");
        assert_eq!(requests(&hits), 0, "not a single request before the person agrees");
        assert_eq!(h.state().surface.web_state(&badge), "unknown");
        // They are shown as labels meanwhile.
        let shown = h.state().surface.galleys().iter().map(|g| g.text().to_owned()).collect::<Vec<_>>().join("|");
        assert!(shown.contains("Release"), "{shown}");

        click_on(&mut h, "Load pictures");
        wait_for_pictures(&mut h, &badge);
        assert!(requests(&hits) >= 2);
        assert!(h.query_by_label("Load pictures").is_none(), "the bar is gone once they are loaded");
        assert_eq!(h.state().surface.inline_pictures(), 1, "the badge sits among the text");
        let shown = h.state().surface.galleys().iter().map(|g| g.text().to_owned()).collect::<Vec<_>>().join("|");
        assert!(!shown.contains("Release:") || shown.contains(".."), "the gap for the picture is in the line: {shown}");
        assert_eq!(text(&h), page, "nothing in the document changed");
    }

    #[test]
    fn what_was_agreed_for_one_document_does_not_carry_over_to_the_next() {
        let (page, badge, hits) = web_page_server();
        let mut h = web_window(&page, Settings::default());
        click_on(&mut h, "Load pictures");
        wait_for_pictures(&mut h, &badge);
        let before = requests(&hits);
        h.state_mut().replace(Session::welcome());
        lock(&h.state().session).editor.set_markdown(&page);
        h.run_steps(10);
        h.get_by_label("Load pictures");
        assert_eq!(h.state().surface.web_state(&badge), "unknown", "forgotten with the document");
        assert_eq!(requests(&hits), before);
    }

    #[test]
    fn a_page_can_keep_its_pictures_blocked_and_the_bar_stays_away() {
        let (page, badge, hits) = web_page_server();
        let mut h = web_window(&page, Settings::default());
        h.get_by_label(icons::CLOSE).click();
        h.run_steps(6);
        assert!(h.query_by_label("Load pictures").is_none());
        assert_eq!((requests(&hits), h.state().surface.web_state(&badge)), (0, "unknown"));
    }

    #[test]
    fn a_site_that_is_always_loaded_from_is_remembered_and_needs_no_asking() {
        let (page, badge, hits) = web_page_server();
        let mut h = web_window(&page, Settings::default());
        click_on(&mut h, "Always from this site");
        assert_eq!(h.state().settings.trusted_hosts, ["127.0.0.1"]);
        wait_for_pictures(&mut h, &badge);
        assert!(requests(&hits) >= 2);

        // Another time there is nothing to ask.
        let (page, badge, hits) = web_page_server();
        let mut again =
            web_window(&page, Settings { trusted_hosts: vec!["127.0.0.1".to_owned()], ..Settings::default() });
        assert!(again.query_by_label("Load pictures").is_none(), "no bar for a site that is trusted");
        wait_for_pictures(&mut again, &badge);
        assert!(requests(&hits) >= 2, "and the pictures were asked for without anyone clicking");
    }

    #[test]
    fn never_means_never_and_always_means_without_a_bar() {
        let (page, badge, hits) = web_page_server();
        let mut never =
            web_window(&page, Settings { web_pictures: crate::settings::WebPictures::Never, ..Settings::default() });
        never.run_steps(30);
        assert!(never.query_by_label("Load pictures").is_none(), "no bar either, since there is nothing to decide");
        assert_eq!((requests(&hits), never.state().surface.web_state(&badge)), (0, "unknown"));

        let (page, badge, hits) = web_page_server();
        let mut always =
            web_window(&page, Settings { web_pictures: crate::settings::WebPictures::Always, ..Settings::default() });
        assert!(always.query_by_label("Load pictures").is_none());
        wait_for_pictures(&mut always, &badge);
        assert!(requests(&hits) >= 2);
    }

    #[test]
    fn the_settings_choose_what_happens_and_list_the_sites_that_are_trusted() {
        let mut h = window("", Settings::default());
        h.state_mut().settings.trusted_hosts = vec!["img.shields.io".to_owned(), "github.com".to_owned()];
        h.state_mut().dialog = Some(Dialog::Settings);
        h.run_steps(4);
        click_page(&mut h, "Web pictures");
        h.get_by_label("img.shields.io");
        click_radio(&mut h, "Never load them");
        assert_eq!(h.state().settings.web_pictures, crate::settings::WebPictures::Never);
        click_radio(&mut h, "Always load them");
        assert_eq!(h.state().settings.web_pictures, crate::settings::WebPictures::Always);
        click_radio(&mut h, "Ask me first");
        assert_eq!(h.state().settings.web_pictures, crate::settings::WebPictures::Ask);
        let remove = h.query_all_by_label("Remove").next().expect("a Remove button");
        remove.hover();
        h.run_steps(30);
        h.query_all_by_label("Remove").next().expect("still there").click();
        h.run_steps(3);
        assert_eq!(h.state().settings.trusted_hosts, ["github.com"]);
        // Restoring the defaults keeps the list, since it is a record of choices, not a setting.
        click_on(&mut h, "Restore defaults");
        assert_eq!(h.state().settings.trusted_hosts, ["github.com"]);
    }

    fn click_radio(h: &mut Harness<'static, App>, name: &str) {
        h.get_by_role_and_label(egui::Role::RadioButton, name).hover();
        h.run_steps(30);
        h.get_by_role_and_label(egui::Role::RadioButton, name).click();
        h.run_steps(3);
    }

    #[test]
    fn drawings_on_this_computer_are_shown_too() {
        let dir = std::env::temp_dir().join(format!("markup-svg-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("folder");
        std::fs::write(dir.join("badge.svg"), BADGE_SVG).expect("drawing");
        let path = dir.join("page.md");
        std::fs::write(&path, "![A drawing](badge.svg)\n\nInline ![too](badge.svg) here.\n").expect("page");
        let mut h = window("", Settings { outline: false, ..Settings::default() });
        h.state_mut().load(&path);
        h.run_steps(20);
        assert!(h.state().surface.picture_loaded(&dir.join("badge.svg")));
        assert_eq!(h.state().surface.inline_pictures(), 1);
        assert!(h.query_by_label("Load pictures").is_none(), "nothing on the web, so nothing to ask");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Selects with the mouse as a person does: press, move, and let go.
    fn drag_select(h: &mut Harness<'static, App>, block: usize, from: usize, to: usize, release: bool) {
        let (a, b) = (at(h, block, from), at(h, block, to));
        h.event(egui::Event::PointerMoved(a));
        h.run_steps(2);
        let modifiers = Modifiers::default();
        let button = egui::PointerButton::Primary;
        h.event(egui::Event::PointerButton { pos: a, button, pressed: true, modifiers });
        h.run_steps(2);
        h.event(egui::Event::PointerMoved(b));
        h.run_steps(2);
        if release {
            h.event(egui::Event::PointerButton { pos: b, button, pressed: false, modifiers });
        }
        h.run_steps(30);
    }

    /// How many buttons carry this name, the main toolbar's and the small toolbar's.
    fn buttons_named(h: &Harness<'static, App>, name: &str) -> usize {
        h.query_all_by_label(name).count()
    }

    #[test]
    fn a_selection_made_with_the_mouse_brings_up_a_small_toolbar_that_formats_it() {
        let mut h = window("one two three\n", Settings { outline: false, ..Settings::default() });
        assert_eq!(buttons_named(&h, "Bold"), 1, "only the main toolbar");
        // While the button is down the selection is still being made.
        drag_select(&mut h, 0, 4, 7, false);
        assert_eq!(buttons_named(&h, "Bold"), 1, "not yet, the mouse is still down");
        h.event(egui::Event::PointerButton {
            pos: at(&h, 0, 7),
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::default(),
        });
        h.run_steps(30);
        assert_eq!(buttons_named(&h, "Bold"), 2, "once it is let go");
        for name in
            ["Italic", "Strikethrough", "Inline code", "Link", "Bulleted list", "Numbered list", "Quote", "Alignment"]
        {
            assert_eq!(buttons_named(&h, name), 2, "{name} is on both");
        }
        click_item(&mut h, "Bold");
        assert_eq!(text(&h), "one **two** three\n");
        assert_eq!(buttons_named(&h, "Bold"), 2, "it stays while the words stay selected");

        // Typing puts it away.
        h.event(egui::Event::Text("x".into()));
        h.run_steps(30);
        assert_eq!(buttons_named(&h, "Bold"), 1);
    }

    #[test]
    fn the_small_toolbar_changes_the_style_and_the_list_of_the_selected_line() {
        let mut h = window("one two three\n", Settings { outline: false, ..Settings::default() });
        drag_select(&mut h, 0, 0, 3, true);
        assert_eq!(buttons_named(&h, "Text style"), 2);
        click_item(&mut h, "Text style");
        click_item(&mut h, "Heading 2");
        assert_eq!(text(&h), "## one two three\n");
        click_item(&mut h, "Bulleted list");
        assert_eq!(text(&h), "- one two three\n");
    }

    #[test]
    fn the_small_toolbar_comes_only_from_the_mouse_and_gives_way_to_the_full_menu() {
        let mut h = window("one two three\n", Settings { outline: false, ..Settings::default() });
        // A selection made by the program, as find or an assistant does, is not a reason to show it.
        lock(&h.state().session).editor.select(Pos::new(0, 0, 0), Pos::new(0, 0, 3));
        h.run_steps(30);
        assert_eq!(buttons_named(&h, "Bold"), 1);
        // Nor is one made with the keyboard.
        lock(&h.state().session).editor.collapse(Pos::new(0, 0, 0));
        h.event(egui::Event::Key {
            key: Key::ArrowRight,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::SHIFT,
        });
        h.run_steps(30);
        assert!(lock(&h.state().session).editor.has_selection());
        assert_eq!(buttons_named(&h, "Bold"), 1);

        drag_select(&mut h, 0, 4, 7, true);
        assert_eq!(buttons_named(&h, "Bold"), 2);
        // The right button asks for the full menu instead, and the small one is put away.
        right_click(&mut h, 0, 5);
        h.get_by_label_contains("Paste as plain text");
        assert_eq!(buttons_named(&h, "Bold"), 1);
        // Clicking away removes the selection and so the toolbar.
        h.key_press(Key::Escape);
        h.run_steps(5);
        drag_select(&mut h, 0, 0, 3, true);
        assert_eq!(buttons_named(&h, "Bold"), 2);
        h.event(egui::Event::PointerButton {
            pos: at(&h, 0, 12),
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::default(),
        });
        h.run_steps(30);
        assert_eq!(buttons_named(&h, "Bold"), 1);
    }

    #[test]
    fn a_picture_in_a_table_cell_is_sized_to_its_column_and_the_table_fits_the_page() {
        let dir = std::env::temp_dir().join(format!("markup-table-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("folder");
        for name in ["a.png", "b.png"] {
            image::RgbaImage::from_pixel(1100, 720, image::Rgba([30, 40, 90, 255]))
                .save(dir.join(name))
                .expect("picture");
        }
        let page = "| One | Two |\n|---|---|\n| ![a](a.png) | ![b](b.png) |\n";
        let path = dir.join("page.md");
        std::fs::write(&path, page).expect("page");
        let mut h = window("", Settings { outline: false, ..Settings::default() });
        h.state_mut().load(&path);
        h.run_steps(30);
        assert_eq!(h.state().surface.inline_pictures(), 2, "both pictures are drawn in their cells");
        let table = h.state().surface.table_size().expect("a table");
        // The page is about 670 points wide. Two pictures of 1100 by 720 must each get half of it.
        assert!(table.x <= 672.0, "the table fits the page: {table:?}");
        assert!(table.y < 360.0, "and its row is as tall as one scaled picture, not as the original: {table:?}");
        assert!(table.y > 150.0, "and the pictures are not squeezed away: {table:?}");
        assert_eq!(text(&h), page);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn every_view_draws() {
        let sample = "# A\n\n- x\n  1. y\n- [ ] z\n\n> q **b** [l](u)\n\n| a | b |\n|:-:|--:|\n| 1 | |\n\n```rs\nx\n```\n\n---\n\n![i](none.png)\n\n<div>r</div>\n";
        for dark in [false, true] {
            let theme = if dark { ThemeMode::Dark } else { ThemeMode::Light };
            let s = Settings { theme, hover_reveal: true, ..Settings::default() };
            let mut h = window(sample, s);
            for y in (120..780).step_by(30) {
                h.hover_at(egui::pos2(700.0, y as f32));
                h.run_steps(1);
            }
            h.state_mut().toggle_source();
            h.run_steps(3);
            h.state_mut().toggle_source();
            h.state_mut().open_find();
            h.run_steps(3);
            h.state_mut().dialog = Some(Dialog::Ai);
            h.run_steps(3);
            assert_eq!(text(&h), sample);
        }
    }

    #[test]
    fn layouts_are_rebuilt_with_the_font_texture() {
        let mut h = window("# A\n\ntext\n", Settings::default());
        let before = h.state().surface.galleys();
        h.run_steps(2);
        let kept = h.state().surface.galleys();
        assert!(kept.iter().all(|g| before.iter().any(|b| Arc::ptr_eq(b, g))));
        // Rebuilds the texture without changing anything else a layout depends on.
        let data = include_bytes!("../../../assets/fonts/Lexend-Bold.ttf");
        let faces = theme::Faces { regular: Some(egui::FontData::from_static(data)), ..Default::default() };
        theme::install_fonts(&h.ctx, faces);
        h.run_steps(3);
        let after = h.state().surface.galleys();
        assert!(!after.is_empty());
        assert!(after.iter().all(|g| kept.iter().all(|b| !Arc::ptr_eq(b, g))));
    }

    fn press(h: &mut Harness<'static, App>, pos: egui::Pos2, pressed: bool) {
        h.event(egui::Event::PointerMoved(pos));
        h.run_steps(1);
        let button = egui::PointerButton::Primary;
        h.event(egui::Event::PointerButton { pos, button, pressed, modifiers: Modifiers::default() });
        h.run_steps(1);
    }

    #[test]
    fn the_mouse_places_the_caret_selects_and_ticks_tasks() {
        let mut h =
            window("one two three\n\nsecond\n\n- [ ] task\n", Settings { outline: false, ..Settings::default() });
        let caret = |h: &Harness<'static, App>, b, o| h.state().surface.caret_of(Pos::new(b, 0, o)).center();
        let at = |h: &Harness<'static, App>| lock(&h.state().session).editor.range();

        let p = caret(&h, 1, 3);
        press(&mut h, p, true);
        press(&mut h, p, false);
        assert_eq!(at(&h), (Pos::new(1, 0, 3), Pos::new(1, 0, 3)));

        let (a, b) = (caret(&h, 0, 4), caret(&h, 1, 2));
        press(&mut h, a, true);
        h.event(egui::Event::PointerMoved(b));
        h.run_steps(2);
        press(&mut h, b, false);
        assert_eq!(at(&h), (Pos::new(0, 0, 4), Pos::new(1, 0, 2)));

        h.run_steps(40);
        let p = caret(&h, 0, 5);
        for pressed in [true, false, true, false] {
            press(&mut h, p, pressed);
        }
        assert_eq!(at(&h), (Pos::new(0, 0, 4), Pos::new(0, 0, 7)));

        let p = caret(&h, 2, 0) - vec2(16.0 * 0.85, 0.0);
        press(&mut h, p, true);
        press(&mut h, p, false);
        assert_eq!(text(&h), "one two three\n\nsecond\n\n- [x] task\n");
    }
}
