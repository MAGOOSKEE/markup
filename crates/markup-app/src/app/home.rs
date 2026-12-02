//! The home page: a greeting, the ways to begin, recent documents and a few useful notes.

use super::*;
use crate::greeting::{self, Messages, Moment};
use crate::widgets;
use eframe::egui::{Align2, Rect, Sense, StrokeKind, pos2};
use std::time::UNIX_EPOCH;

/// A document in the recent list, with what is known about its file.
pub(super) struct Recent {
    pub path: PathBuf,
    pub name: String,
    pub folder: String,
    /// When the file was last changed, in seconds since 1970.
    pub edited: Option<u64>,
    pub missing: bool,
}

enum Go {
    New,
    Open,
    Tour,
    DismissTour,
    Recent(PathBuf),
    Forget(PathBuf),
    ClearRecent,
    Back,
    Update,
    Settings,
    Shortcuts,
    About,
    Ai,
    Site,
}

impl App {
    /// Shows the home page, with a new greeting and tip.
    pub(super) fn go_home(&mut self) {
        let messages = Messages::builtin();
        let mut roll = greeting::random;
        self.greeting = messages.greeting(Moment::now(), &self.settings.last_greeting, &mut roll);
        self.tip = messages.tip(&self.settings.last_tip, &mut roll);
        self.settings.last_greeting = self.greeting.clone();
        self.settings.last_tip = self.tip.clone();
        self.refresh_recent();
        self.home = true;
    }

    /// Looks at the files behind the recent list. The home page does this once when it opens.
    pub(super) fn refresh_recent(&mut self) {
        self.recent = self
            .settings
            .recent
            .iter()
            .map(|path| {
                let meta = std::fs::metadata(path).ok();
                let edited = meta
                    .as_ref()
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_secs());
                Recent {
                    path: path.clone(),
                    name: path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                    folder: path.parent().map(|p| p.display().to_string()).unwrap_or_default(),
                    edited,
                    missing: meta.is_none(),
                }
            })
            .collect();
    }

    pub(super) fn home_view(&mut self, ui: &mut Ui) {
        let pal = theme::palette(self.dark);
        let ctx = ui.ctx().clone();
        if self.about_mark.is_none() {
            self.about_mark = load_mark(&ctx);
        }
        let (open_name, has_document) = {
            let mut s = lock(&self.session);
            let started = s.path.is_some() || s.is_dirty();
            (s.name(), started)
        };
        let mut go = None;
        let width = ui.available_width().min(780.0);
        let pad = ((ui.available_width() - width) / 2.0).max(16.0);
        ui.horizontal_top(|ui| {
            ui.add_space(pad);
            ui.vertical(|ui| {
                ui.set_width(width - 32.0);
                ui.add_space(34.0);
                // Greeting
                ui.horizontal(|ui| {
                    if let Some(mark) = &self.about_mark {
                        ui.add(egui::Image::new(mark).fit_to_exact_size(mark.size_vec2() / 2.6).tint(pal.accent));
                    }
                    ui.add_space(12.0);
                    ui.vertical(|ui| {
                        ui.label(RichText::new(greeting::date_line()).small().weak());
                        ui.add(egui::Label::new(widgets::title(self.greeting.as_str(), 24.0)).wrap());
                    });
                });
                ui.add_space(22.0);

                // Ways to begin
                let hint = |shortcut: &KeyboardShortcut| ctx.format_shortcut(shortcut);
                ui.columns(3, |cols| {
                    if widgets::tile(&mut cols[0], &pal, icons::NEW, "New document", &hint(&NEW)).clicked() {
                        go = Some(Go::New);
                    }
                    if widgets::tile(&mut cols[1], &pal, icons::OPEN, "Open a file", &hint(&OPEN)).clicked() {
                        go = Some(Go::Open);
                    }
                    if widgets::tile(&mut cols[2], &pal, icons::TOUR, "Take the tour", "A short welcome page").clicked()
                    {
                        go = Some(Go::Tour);
                    }
                });

                // Things worth knowing
                if has_document {
                    ui.add_space(12.0);
                    widgets::card(ui, &pal, |ui| {
                        widgets::row(ui, &format!("Continue with {open_name}"), "Your document is still open.", |ui| {
                            if primary(ui, "Continue").clicked() {
                                go = Some(Go::Back);
                            }
                        });
                    });
                }
                if !self.settings.welcomed {
                    ui.add_space(12.0);
                    widgets::card(ui, &pal, |ui| {
                        widgets::row(ui, "New here?", "The tour is one short page you can edit as you read.", |ui| {
                            if ui.button("Not now").clicked() {
                                go = Some(Go::DismissTour);
                            }
                            if primary(ui, "Start the tour").clicked() {
                                go = Some(Go::Tour);
                            }
                        });
                    });
                }
                let news = match &self.updater.state {
                    State::Available(r) => Some(format!("Markup {} is available", r.version)),
                    State::Downloading { release, .. } => Some(format!("Downloading Markup {}", release.version)),
                    State::Ready { release, .. } => Some(format!("Markup {} is ready to install", release.version)),
                    _ => None,
                };
                if let Some(text) = news {
                    ui.add_space(12.0);
                    widgets::card(ui, &pal, |ui| {
                        widgets::row(ui, &text, "See what changed and choose when to install it.", |ui| {
                            if primary(ui, "See what is new").clicked() {
                                go = Some(Go::Update);
                            }
                        });
                    });
                }

                // Recent documents
                widgets::caption(ui, "Recent documents");
                widgets::card(ui, &pal, |ui| {
                    if self.recent.is_empty() {
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new("Nothing here yet. Documents you open or save will show up here.").weak(),
                        );
                        ui.add_space(6.0);
                    }
                    for entry in &self.recent {
                        if let Some(choice) = recent_row(ui, &pal, entry) {
                            go = Some(choice);
                        }
                    }
                    if !self.recent.is_empty() {
                        ui.add_space(4.0);
                        if ui.add(Button::new(RichText::new("Clear the list").small().weak()).frame(false)).clicked() {
                            go = Some(Go::ClearRecent);
                        }
                    }
                });

                // A tip
                if !self.tip.is_empty() {
                    widgets::caption(ui, "Tip");
                    widgets::card(ui, &pal, |ui| {
                        ui.horizontal(|ui| {
                            let icon = RichText::new(icons::TIP).font(FontId::new(22.0, theme::family("icons")));
                            ui.label(icon.color(pal.accent));
                            ui.add_space(6.0);
                            ui.add(egui::Label::new(self.tip.as_str()).wrap());
                        });
                    });
                }

                // Footer
                ui.add_space(22.0);
                ui.horizontal_wrapped(|ui| {
                    let link = |ui: &mut Ui, text: &str| {
                        ui.add(Button::new(RichText::new(text).small()).frame(false)).clicked()
                    };
                    if link(ui, "Settings") {
                        go = Some(Go::Settings);
                    }
                    if link(ui, "Keyboard shortcuts") {
                        go = Some(Go::Shortcuts);
                    }
                    if link(ui, if self.control.is_some() { "AI access: on" } else { "AI access: off" }) {
                        go = Some(Go::Ai);
                    }
                    if link(ui, "Project page") {
                        go = Some(Go::Site);
                    }
                    if link(ui, "About") {
                        go = Some(Go::About);
                    }
                    ui.label(RichText::new(format!("Markup {}", update::RELEASE)).small().weak());
                });
                ui.add_space(30.0);
            });
        });

        match go {
            None => {}
            Some(Go::New) => self.guard(Next::New, &ctx),
            Some(Go::Open) => self.guard(Next::Open(None), &ctx),
            Some(Go::Tour) => {
                self.settings.welcomed = true;
                self.guard(Next::Welcome, &ctx);
            }
            Some(Go::DismissTour) => self.settings.welcomed = true,
            Some(Go::Recent(path)) => self.guard(Next::Open(Some(path)), &ctx),
            Some(Go::Forget(path)) => {
                self.settings.recent.retain(|p| *p != path);
                self.refresh_recent();
            }
            Some(Go::ClearRecent) => {
                self.settings.recent.clear();
                self.refresh_recent();
            }
            Some(Go::Back) => {
                self.home = false;
                self.surface.focus();
            }
            Some(Go::Update) => self.updater.card_open = true,
            Some(Go::Settings) => self.dialog = Some(Dialog::Settings),
            Some(Go::Shortcuts) => self.dialog = Some(Dialog::Shortcuts),
            Some(Go::About) => self.dialog = Some(Dialog::About),
            Some(Go::Ai) => self.dialog = Some(Dialog::Ai),
            Some(Go::Site) => {
                let _ = open::that_detached("https://github.com/MAGOOSKEE/markup");
            }
        }
    }
}

/// One document in the list. Clicking opens it, and the cross at the right forgets it.
fn recent_row(ui: &mut Ui, pal: &theme::Palette, entry: &Recent) -> Option<Go> {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::click());
    let forget = Rect::from_center_size(pos2(rect.right() - 22.0, rect.center().y), vec2(30.0, 30.0));
    let over_forget = response.hovered() && ui.rect_contains_pointer(forget);
    let painter = ui.painter();
    if response.hovered() {
        painter.rect(rect, 8.0, pal.hover, Stroke::NONE, StrokeKind::Inside);
    }
    let muted = if entry.missing { pal.muted.gamma_multiply(0.7) } else { pal.muted };
    let text = if entry.missing { pal.muted } else { pal.text };
    painter.text(
        rect.left_center() + vec2(14.0, 0.0),
        Align2::LEFT_CENTER,
        icons::DOC,
        FontId::new(22.0, theme::family("icons")),
        if entry.missing { muted } else { pal.accent },
    );
    let room = rect.width() - 74.0 - 140.0;
    widgets::clipped(
        painter,
        rect.left_top() + vec2(48.0, 8.0),
        &entry.name,
        FontId::new(14.0, theme::family("semibold")),
        text,
        room,
    );
    widgets::clipped(
        painter,
        rect.left_top() + vec2(48.0, 28.0),
        &entry.folder,
        FontId::proportional(11.5),
        muted,
        room,
    );
    let when = match (entry.missing, entry.edited) {
        (true, _) => "File not found".to_owned(),
        (false, Some(secs)) => format!("Edited {}", update::ago(secs, update::unix_now())),
        (false, None) => String::new(),
    };
    painter.text(
        pos2(rect.right() - 44.0, rect.center().y),
        Align2::RIGHT_CENTER,
        when,
        FontId::proportional(11.5),
        muted,
    );
    if response.hovered() {
        let color = if over_forget { pal.accent } else { pal.muted };
        painter.text(
            forget.center(),
            Align2::CENTER_CENTER,
            icons::REMOVE,
            FontId::new(18.0, theme::family("icons")),
            color,
        );
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Open {}", entry.name)));
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    if over_forget {
        response.clone().on_hover_text("Remove from the list");
    }
    response.clicked().then(
        || {
            if over_forget { Go::Forget(entry.path.clone()) } else { Go::Recent(entry.path.clone()) }
        },
    )
}
