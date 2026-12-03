//! Pictures from the web are blocked until the person agrees, as a mail program blocks them.
//! This holds the rules that follow from what was chosen, and the bar that asks.

use super::*;
use crate::settings::WebPictures;
use crate::surface::WebRule;
use crate::widgets;

impl App {
    /// What may be loaded from the web right now.
    pub(super) fn web_rule(settings: &Settings, this_document: bool) -> WebRule<'_> {
        match settings.web_pictures {
            WebPictures::Never => WebRule { all: false, hosts: &[] },
            WebPictures::Always => WebRule { all: true, hosts: &[] },
            WebPictures::Ask => WebRule { all: this_document, hosts: &settings.trusted_hosts },
        }
    }

    /// The pictures from the web on this page that are blocked and that the person could be asked about.
    pub(super) fn web_blocked(&mut self) -> Vec<String> {
        if self.settings.web_pictures != WebPictures::Ask
            || self.web_all
            || self.web_hidden
            || self.home
            || self.source.open
        {
            return Vec::new();
        }
        // The list is kept for as long as the document is the same one and has not changed.
        let key = {
            let s = lock(&self.session);
            let first = s.editor.doc.blocks.first().map_or(0, |b| Arc::as_ptr(b) as usize);
            (s.editor.revision, s.editor.doc.blocks.len(), first)
        };
        if self.web_scan.0 != key {
            let found = lock(&self.session).editor.doc.web_pictures();
            self.web_scan = (key, found);
        }
        let rule = Self::web_rule(&self.settings, false);
        self.web_scan.1.iter().filter(|url| !rule.allows(url)).cloned().collect()
    }

    /// The computers that the blocked pictures are on, each once.
    fn web_hosts(urls: &[String]) -> Vec<String> {
        let mut hosts: Vec<String> = Vec::new();
        for host in urls.iter().filter_map(|u| markup_core::web_host(u)) {
            if !hosts.contains(&host) {
                hosts.push(host);
            }
        }
        hosts
    }

    pub(super) fn web_bar(&mut self, ui: &mut Ui, blocked: &[String]) {
        let pal = theme::palette(self.dark);
        let hosts = Self::web_hosts(blocked);
        let (n, sites) = (blocked.len(), hosts.len());
        let names = match hosts.len() {
            0 => String::new(),
            1..=3 => hosts.join(", "),
            _ => format!("{}, and {} more sites", hosts[..2].join(", "), hosts.len() - 2),
        };
        let what = if n == 1 { "a picture".to_owned() } else { format!("{n} pictures") };
        let them = if n == 1 { "it" } else { "them" };
        let (mut load, mut always, mut hide) = (false, false, false);
        ui.horizontal(|ui| {
            ui.label(RichText::new(icons::IMAGE).font(FontId::new(22.0, theme::family("icons"))).color(pal.accent));
            ui.add_space(4.0);
            // The words take what the buttons leave, and wrap rather than push the buttons away.
            let room = (ui.available_width() - 400.0).max(220.0);
            ui.vertical(|ui| {
                ui.set_max_width(room);
                ui.label(widgets::title("Pictures from the web are blocked", 14.0));
                let detail = format!("{what} on {names}. Loading {them} tells the site that you opened this page.");
                ui.add(egui::Label::new(RichText::new(detail).small().weak()).wrap());
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let close = Button::new(RichText::new(icons::CLOSE).font(FontId::new(16.0, theme::family("icons"))))
                    .frame(false);
                if ui.add(close).on_hover_text("Keep them blocked").clicked() {
                    hide = true;
                }
                let label = if sites == 1 { "Always from this site" } else { "Always from these sites" };
                if ui.button(label).clicked() {
                    always = true;
                }
                if primary(ui, "Load pictures").clicked() {
                    load = true;
                }
            });
        });
        if load {
            self.web_all = true;
        }
        if always {
            for host in hosts {
                if !self.settings.trusted_hosts.contains(&host) && self.settings.trusted_hosts.len() < 200 {
                    self.settings.trusted_hosts.push(host);
                }
            }
        }
        if hide {
            self.web_hidden = true;
        }
    }

    /// The page of the settings window about pictures from the web.
    pub(super) fn web_page(&mut self, ui: &mut Ui, pal: &theme::Palette) {
        widgets::caption(ui, "When a page has pictures from the web");
        widgets::card(ui, pal, |ui| {
            for (i, choice) in WebPictures::ALL.into_iter().enumerate() {
                if i > 0 {
                    widgets::divider(ui);
                }
                widgets::row(ui, choice.label(), choice.hint(), |ui| {
                    let selected = self.settings.web_pictures == choice;
                    let radio = ui.radio(selected, "");
                    radio.widget_info(|| {
                        egui::WidgetInfo::selected(egui::Role::RadioButton, true, selected, choice.label())
                    });
                    if radio.clicked() {
                        self.settings.web_pictures = choice;
                    }
                });
            }
        });
        widgets::caption(ui, "Sites you always load from");
        widgets::card(ui, pal, |ui| {
            if self.settings.trusted_hosts.is_empty() {
                ui.label(RichText::new("None yet. The bar above a page offers to add the sites it needs.").weak());
            }
            let mut remove = None;
            for (i, host) in self.settings.trusted_hosts.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(host);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button("Remove").clicked() {
                            remove = Some(i);
                        }
                    });
                });
            }
            if let Some(i) = remove {
                self.settings.trusted_hosts.remove(i);
            }
        });
        widgets::caption(ui, "How this stays safe");
        widgets::card(ui, pal, |ui| {
            let points = [
                "Loading a picture tells its site that you opened the page, and shows it your network address. That is why it asks first.",
                "Only secure addresses are used. Addresses on this computer or its network are never loaded, even if a site sends you there.",
                "Nothing but the address of the picture is sent. No cookies, and no details about you.",
                "Pictures are limited in size and time. Drawings cannot read your files or load other pictures.",
            ];
            for point in points {
                ui.add(egui::Label::new(RichText::new(format!("•  {point}")).small().weak()).wrap());
                ui.add_space(3.0);
            }
        });
    }
}
