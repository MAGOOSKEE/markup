//! The settings window: a list of pages on the left and cards of choices on the right.

use super::*;
use crate::settings::ThemeMode;
use crate::widgets;
use eframe::egui::{Align2, Rect, Response, Sense, StrokeKind, pos2};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Page {
    #[default]
    Appearance,
    Editing,
    Startup,
    Updates,
    Web,
    Ai,
}

impl Page {
    const ALL: [Page; 6] = [Page::Appearance, Page::Editing, Page::Startup, Page::Updates, Page::Web, Page::Ai];

    fn label(self) -> &'static str {
        match self {
            Page::Appearance => "Appearance",
            Page::Editing => "Editing",
            Page::Startup => "Start up",
            Page::Updates => "Updates",
            Page::Web => "Web pictures",
            Page::Ai => "AI access",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Page::Appearance => icons::PALETTE,
            Page::Editing => icons::EDIT,
            Page::Startup => icons::HOME,
            Page::Updates => icons::UPDATE,
            Page::Web => icons::IMAGE,
            Page::Ai => icons::AI,
        }
    }
}

/// A small picture of a window in light or dark colors.
fn mock(painter: &egui::Painter, area: Rect, dark: bool) {
    let pal = theme::palette(dark);
    painter.rect_filled(area, 6.0, pal.canvas);
    let page = area.shrink2(vec2(area.width() * 0.2, 7.0));
    painter.rect(page, 3.0, pal.page, Stroke::new(1.0, pal.page_edge), StrokeKind::Inside);
    let bar = |y: f32, w: f32, color: Color32| {
        let min = page.left_top() + vec2(8.0, y);
        painter.rect_filled(Rect::from_min_size(min, vec2((page.width() - 16.0) * w, 4.0)), 2.0, color);
    };
    bar(8.0, 0.55, pal.accent);
    bar(19.0, 0.9, pal.line);
    bar(28.0, 0.75, pal.line);
    bar(37.0, 0.85, pal.line);
}

/// A choice of theme, drawn as a preview with its name under it.
fn theme_tile(ui: &mut Ui, pal: &theme::Palette, mode: ThemeMode, selected: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 100.0), Sense::click());
    let painter = ui.painter();
    let area = Rect::from_min_size(rect.min + vec2(6.0, 6.0), vec2(rect.width() - 12.0, 62.0));
    match mode {
        ThemeMode::Light => mock(painter, area, false),
        ThemeMode::Dark => mock(painter, area, true),
        ThemeMode::System => {
            // Dark on the right half and light on the left, as one picture.
            mock(painter, area, true);
            let half = Rect::from_min_max(area.min, pos2(area.center().x, area.max.y));
            mock(&painter.with_clip_rect(half), area, false);
        }
    }
    let line = if selected { Stroke::new(2.0, pal.accent) } else { Stroke::new(1.0, pal.line) };
    painter.rect_stroke(rect, 10.0, line, StrokeKind::Inside);
    let color = if selected { pal.accent } else { pal.text };
    painter.text(
        pos2(rect.center().x, rect.bottom() - 16.0),
        Align2::CENTER_CENTER,
        mode.label(),
        FontId::new(13.0, theme::family("semibold")),
        color,
    );
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, selected, mode.label()));
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// One page name in the list on the left.
fn page_item(ui: &mut Ui, pal: &theme::Palette, page: Page, selected: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::click());
    let painter = ui.painter();
    if selected {
        painter.rect_filled(rect, 8.0, pal.accent_soft);
    } else if response.hovered() {
        painter.rect_filled(rect, 8.0, pal.hover);
    }
    let icon_color = if selected { pal.accent } else { pal.muted };
    painter.text(
        rect.left_center() + vec2(12.0, 0.0),
        Align2::LEFT_CENTER,
        page.icon(),
        FontId::new(20.0, theme::family("icons")),
        icon_color,
    );
    let font = if selected { theme::family("semibold") } else { theme::family("page") };
    painter.text(
        rect.left_center() + vec2(42.0, 0.0),
        Align2::LEFT_CENTER,
        page.label(),
        FontId::new(14.0, font),
        pal.text,
    );
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, selected, page.label()));
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

impl App {
    pub(super) fn settings_ui(&mut self, ui: &mut Ui, ctx: &egui::Context, keep: &mut bool, after: &mut Option<After>) {
        let pal = theme::palette(self.dark);
        ui.label(widgets::title("Settings", 22.0));
        ui.add_space(12.0);
        let height = (ctx.content_rect().height() - 240.0).clamp(280.0, 480.0);
        ui.horizontal_top(|ui| {
            Frame::new().fill(pal.canvas).corner_radius(10.0).inner_margin(Margin::same(9)).show(ui, |ui| {
                ui.set_width(150.0);
                ui.set_min_height(height - 18.0);
                // The surrounding row lays things out sideways, so the pages need a column of their own.
                ui.vertical(|ui| {
                    for page in Page::ALL {
                        if page_item(ui, &pal, page, self.settings_page == page).clicked() {
                            self.settings_page = page;
                        }
                        ui.add_space(2.0);
                    }
                });
            });
            ui.add_space(8.0);
            ui.vertical(|ui| {
                ui.set_width(576.0);
                egui::ScrollArea::vertical().max_height(height).auto_shrink([false, true]).show(ui, |ui| {
                    ui.set_width(560.0);
                    match self.settings_page {
                        Page::Appearance => self.appearance_page(ui, &pal),
                        Page::Editing => self.editing_page(ui, &pal),
                        Page::Startup => self.startup_page(ui, &pal),
                        Page::Updates => self.updates_page(ui, ctx, &pal),
                        Page::Web => self.web_page(ui, &pal),
                        Page::Ai => self.ai_page(ui, ctx, &pal, keep, after),
                    }
                });
            });
        });
        buttons(ui, |ui| {
            if primary(ui, "Done").clicked() {
                *keep = false;
            }
            if ui.button("Restore defaults").clicked() {
                let kept = self.settings.clone();
                self.settings = Settings {
                    recent: kept.recent,
                    trusted_hosts: kept.trusted_hosts,
                    ai_access: kept.ai_access,
                    welcomed: kept.welcomed,
                    last_check: kept.last_check,
                    skipped_update: kept.skipped_update,
                    last_greeting: kept.last_greeting,
                    last_tip: kept.last_tip,
                    ..Settings::default()
                };
                self.set_font(ctx, theme::DEFAULT_FONT);
            }
        });
    }

    fn appearance_page(&mut self, ui: &mut Ui, pal: &theme::Palette) {
        widgets::caption(ui, "Theme");
        widgets::card(ui, pal, |ui| {
            ui.columns(3, |cols| {
                for (i, mode) in ThemeMode::ALL.into_iter().enumerate() {
                    if theme_tile(&mut cols[i], pal, mode, self.settings.theme == mode).clicked() {
                        self.settings.theme = mode;
                    }
                }
            });
            ui.add_space(8.0);
            ui.label(
                RichText::new("System follows the light or dark choice of your computer and changes with it.")
                    .small()
                    .weak(),
            );
        });
        widgets::caption(ui, "Page");
        widgets::card(ui, pal, |ui| {
            widgets::row(ui, "Page font", "Lexend is built in. Any font on your computer works too.", |ui| {
                self.font_picker(ui);
            });
            widgets::divider(ui);
            widgets::row(ui, "Text size", "The size of text on the page.", |ui| {
                ui.add(egui::DragValue::new(&mut self.settings.size).range(10.0..=32.0).speed(0.1).fixed_decimals(0));
            });
            widgets::divider(ui);
            widgets::row(ui, "Page zoom", "Makes the whole page larger or smaller.", |ui| {
                let mut percent = (self.settings.zoom * 100.0).round();
                if ui.add(egui::Slider::new(&mut percent, 50.0..=250.0).suffix("%").step_by(5.0)).changed() {
                    self.settings.zoom = percent / 100.0;
                }
            });
            widgets::divider(ui);
            widgets::row(ui, "Show the outline", "A list of your headings beside the page.", |ui| {
                widgets::toggle(ui, pal, &mut self.settings.outline, "Show the outline");
            });
        });
    }

    fn editing_page(&mut self, ui: &mut Ui, pal: &theme::Palette) {
        widgets::caption(ui, "Typing");
        widgets::card(ui, pal, |ui| {
            widgets::row(
                ui,
                "Turn typed Markdown into formatting",
                "For example, ## at the start of a line makes a heading and **bold** makes bold text.",
                |ui| {
                    widgets::toggle(ui, pal, &mut self.settings.autoformat, "Turn typed Markdown into formatting");
                },
            );
            widgets::divider(ui);
            widgets::row(
                ui,
                "Show Markdown marks on hover",
                "Reveals the marks of the line under your pointer, such as the # of a heading.",
                |ui| {
                    widgets::toggle(ui, pal, &mut self.settings.hover_reveal, "Show Markdown marks on hover");
                },
            );
        });
    }

    fn startup_page(&mut self, ui: &mut Ui, pal: &theme::Palette) {
        widgets::caption(ui, "When Markup starts");
        widgets::card(ui, pal, |ui| {
            widgets::row(ui, "Start on the home page", "Off opens a blank document instead.", |ui| {
                widgets::toggle(ui, pal, &mut self.settings.start_home, "Start on the home page");
            });
            widgets::divider(ui);
            let mut tour = !self.settings.welcomed;
            widgets::row(ui, "Show the welcome tour", "Adds a New here card to the home page.", |ui| {
                if widgets::toggle(ui, pal, &mut tour, "Show the welcome tour").changed() {
                    self.settings.welcomed = !tour;
                }
            });
        });
        widgets::caption(ui, "Recent documents");
        widgets::card(ui, pal, |ui| {
            let count = self.settings.recent.len();
            let hint = match count {
                0 => "Nothing is remembered yet.".to_owned(),
                1 => "One document is remembered.".to_owned(),
                n => format!("{n} documents are remembered."),
            };
            widgets::row(ui, "Recent list", &hint, |ui| {
                if ui.add_enabled(count > 0, Button::new("Clear the list")).clicked() {
                    self.settings.recent.clear();
                    self.refresh_recent();
                }
            });
        });
    }

    fn updates_page(&mut self, ui: &mut Ui, ctx: &egui::Context, pal: &theme::Palette) {
        let can_install = self.updater.can_install();
        widgets::caption(ui, "Updates");
        widgets::card(ui, pal, |ui| {
            widgets::row(
                ui,
                "Check for updates automatically",
                "Looks for a newer version when Markup starts.",
                |ui| {
                    widgets::toggle(ui, pal, &mut self.settings.check_updates, "Check for updates automatically");
                },
            );
            widgets::divider(ui);
            let hint = if can_install {
                "Downloads in the background and installs when you close Markup."
            } else {
                "This copy cannot replace itself, so it shows what is new and opens the download page."
            };
            widgets::row(ui, "Install updates automatically", hint, |ui| {
                ui.add_enabled_ui(self.settings.check_updates && can_install, |ui| {
                    widgets::toggle(ui, pal, &mut self.settings.install_updates, "Install updates automatically");
                });
            });
        });
        widgets::caption(ui, "This version");
        widgets::card(ui, pal, |ui| {
            let status = match &self.updater.state {
                State::Checking => "Checking now...".to_owned(),
                State::Available(r) => format!("Version {} is available.", r.version),
                State::Downloading { .. } => "Downloading the update...".to_owned(),
                State::Ready { .. } => "An update is ready to install.".to_owned(),
                State::Failed(_) => "The last check did not work. Try again later.".to_owned(),
                _ => format!("Last checked {}.", update::ago(self.settings.last_check, update::unix_now())),
            };
            widgets::row(ui, &format!("Markup {}", update::RELEASE), &status, |ui| {
                if ui.button("Check now").clicked() {
                    self.updater.check(ctx, true);
                }
            });
        });
    }

    fn ai_page(
        &mut self,
        ui: &mut Ui,
        ctx: &egui::Context,
        pal: &theme::Palette,
        keep: &mut bool,
        after: &mut Option<After>,
    ) {
        widgets::caption(ui, "AI access");
        widgets::card(ui, pal, |ui| {
            let mut on = self.control.is_some();
            widgets::row(
                ui,
                "Allow AI access",
                "Lets an AI assistant on this computer read and edit the open document. Every edit is one undo step.",
                |ui| {
                    if widgets::toggle(ui, pal, &mut on, "Allow AI access").changed() {
                        self.settings.ai_access = on;
                        self.control = None;
                        if on {
                            self.start_ai(ctx);
                        }
                    }
                },
            );
            widgets::divider(ui);
            widgets::row(ui, "Set up an assistant", "Shows the configuration to paste into your assistant.", |ui| {
                if ui.button("Show configuration").clicked() {
                    *keep = false;
                    *after = Some(Box::new(|app| app.dialog = Some(Dialog::Ai)));
                }
            });
        });
    }
}
