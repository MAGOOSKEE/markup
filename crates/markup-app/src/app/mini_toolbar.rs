//! The small toolbar that appears over text that was selected with the mouse, with the choices
//! that are wanted most. The right-click menu has all of them.

use super::*;
use egui::{Align2, Order, Rect};

impl App {
    /// Draws the toolbar above the selection, or below it when there is no room above.
    /// `ends` are where the selection starts and ends on the screen, and `room` is the part of the
    /// window that shows the page. `fade` is how far it has appeared, from nothing to full.
    pub(super) fn mini_toolbar(&mut self, ctx: &egui::Context, room: Rect, ends: (Rect, Rect), fade: f32) {
        let pal = theme::palette(self.dark);
        let (block, style, side, link) = {
            let s = lock(&self.session);
            let e = &s.editor;
            (e.doc.blocks[e.head.block].clone(), e.current_style(), e.block_align(), e.link_here().is_some())
        };
        let in_table = matches!(block.kind, Kind::Table { .. });
        let text = !(block.is_literal() || block.is_void());
        let lists = text && !in_table;
        let can_side = block.can_align() || in_table;
        let on_marker = |wanted: fn(&core::Marker) -> bool| block.list.is_some_and(|l| wanted(&l.marker));

        let (start, end) = ends;
        let (top, bottom) = (start.top().min(end.top()), start.bottom().max(end.bottom()));
        // Over the middle of the words when they are on one line, and near where they begin otherwise.
        let middle = if (start.top() - end.top()).abs() < 4.0 {
            (start.center().x + end.center().x) / 2.0
        } else {
            start.center().x + 90.0
        };
        let half_width = 250.0;
        let x = middle.clamp(room.left() + half_width, (room.right() - half_width).max(room.left() + half_width));
        let (pos, pivot) = if top - 60.0 > room.top() {
            (egui::pos2(x, top - 8.0), Align2::CENTER_BOTTOM)
        } else {
            (egui::pos2(x, bottom + 8.0), Align2::CENTER_TOP)
        };

        let shadow = egui::Shadow { offset: [0, 3], blur: 14, spread: 0, color: Color32::from_black_alpha(60) };
        egui::Area::new(egui::Id::unique("mini-toolbar")).order(Order::Foreground).fixed_pos(pos).pivot(pivot).show(
            ctx,
            |ui| {
                ui.set_opacity(fade);
                Frame::new()
                    .fill(pal.chrome)
                    .stroke(Stroke::new(1.0, pal.line))
                    .corner_radius(8.0)
                    .inner_margin(Margin::symmetric(6, 3))
                    .shadow(shadow)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.x = 1.0;
                        ui.spacing_mut().button_padding.x = 4.0;
                        ui.horizontal(|ui| {
                            let mut chosen = None;
                            ui.add_enabled_ui(text, |ui| {
                                let button = icon_button(icons::TITLE, false, ui);
                                let (response, _) =
                                    egui::containers::menu::MenuButton::from_button(button).ui(ui, |ui| {
                                        if ui.selectable_label(block.kind == Kind::Paragraph, "Paragraph").clicked() {
                                            chosen = Some(Command::Paragraph);
                                            ui.close();
                                        }
                                        for n in 1..=6u8 {
                                            let on = block.kind == Kind::Heading(n);
                                            if ui.selectable_label(on, format!("Heading {n}")).clicked() {
                                                chosen = Some(Command::Heading(n));
                                                ui.close();
                                            }
                                        }
                                    });
                                response
                                    .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, text, "Text style"));
                                response.on_hover_text("Text style");
                            });
                            if let Some(c) = chosen {
                                self.run(c);
                            }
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
                            let bullets = on_marker(|m| matches!(m, core::Marker::Bullet));
                            let numbers = on_marker(|m| matches!(m, core::Marker::Ordered(_)));
                            for (icon, tip, command, on) in [
                                (icons::BULLETS, "Bulleted list", Command::Bullets, bullets),
                                (icons::NUMBERS, "Numbered list", Command::Numbers, numbers),
                                (icons::QUOTE, "Quote", Command::Quote, block.quote > 0),
                            ] {
                                if tool(ui, icon, tip, lists || (tip == "Quote" && !in_table), Some(on)) {
                                    self.run(command);
                                }
                            }
                            divider(ui);
                            self.align_menu(ui, side, can_side);
                        });
                    });
            },
        );
    }
}
