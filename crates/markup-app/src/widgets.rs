//! Small building blocks shared by the home page and the settings window.

use crate::theme::{self, Palette};
use eframe::egui::{
    self, Align, Align2, Color32, FontId, Frame, Layout, Margin, Painter, Pos2, Response, RichText, Role, Sense,
    Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2,
};

/// A rounded panel that groups related things.
pub fn card<R>(ui: &mut Ui, pal: &Palette, add: impl FnOnce(&mut Ui) -> R) -> R {
    Frame::new()
        .fill(pal.page)
        .stroke(Stroke::new(1.0, pal.line))
        .corner_radius(10.0)
        .inner_margin(Margin::symmetric(16, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// Text in the heading font.
pub fn title(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).font(FontId::new(size, theme::family("semibold")))
}

/// A small label that names a group of cards.
pub fn caption(ui: &mut Ui, text: &str) {
    ui.add_space(14.0);
    ui.label(RichText::new(text.to_uppercase()).small().weak());
    ui.add_space(4.0);
}

/// A thin line between two rows of a card.
pub fn divider(ui: &mut Ui) {
    ui.add_space(8.0);
    ui.separator();
    ui.add_space(8.0);
}

/// One line of a card: a name and a hint on the left, the control on the right.
pub fn row(ui: &mut Ui, name: &str, hint: &str, add: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        let width = ui.available_width();
        ui.vertical(|ui| {
            ui.set_width((width - 200.0).max(140.0));
            ui.label(title(name, 14.0));
            if !hint.is_empty() {
                ui.label(RichText::new(hint).small().weak());
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), add);
    });
}

/// A switch that is on or off. `label` is what assistive technology reads out.
pub fn toggle(ui: &mut Ui, pal: &Palette, on: &mut bool, label: &str) -> Response {
    let (rect, mut response) = ui.allocate_exact_size(vec2(42.0, 24.0), Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    let enabled = ui.is_enabled();
    response.widget_info(|| WidgetInfo::selected(Role::Switch, enabled, *on, label));
    let t = ui.ctx().animate_bool_responsive(response.id, *on);
    let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
    let (off, lit) = (pal.page_edge, pal.accent);
    let mut track = Color32::from_rgb(mix(off.r(), lit.r()), mix(off.g(), lit.g()), mix(off.b(), lit.b()));
    if !enabled {
        track = track.gamma_multiply(0.45);
    }
    let painter = ui.painter();
    painter.rect_filled(rect, 12.0, track);
    let knob = pos2(rect.left() + 12.0 + (rect.width() - 24.0) * t, rect.center().y);
    painter.circle_filled(knob, 9.0, if enabled { Color32::WHITE } else { Color32::from_gray(225) });
    if response.hovered() && enabled {
        painter.rect_stroke(rect, 12.0, Stroke::new(1.0, pal.accent), StrokeKind::Outside);
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A large button with an icon, a title and a line of explanation.
pub fn tile(ui: &mut Ui, pal: &Palette, icon: &str, name: &str, hint: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 88.0), Sense::click());
    let hovered = response.hovered();
    let painter = ui.painter();
    let fill = if hovered { pal.accent_soft } else { pal.page };
    painter.rect(rect, 10.0, fill, Stroke::new(1.0, if hovered { pal.accent } else { pal.line }), StrokeKind::Inside);
    let at = rect.left_top();
    painter.text(at + vec2(16.0, 12.0), Align2::LEFT_TOP, icon, FontId::new(26.0, theme::family("icons")), pal.accent);
    painter.text(at + vec2(16.0, 46.0), Align2::LEFT_TOP, name, FontId::new(15.0, theme::family("semibold")), pal.text);
    painter.text(at + vec2(16.0, 67.0), Align2::LEFT_TOP, hint, FontId::proportional(11.5), pal.muted);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Draws one line of text, cut short with dots when it does not fit in `max_width`.
pub fn clipped(painter: &Painter, at: Pos2, text: &str, font: FontId, color: Color32, max_width: f32) {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(max_width.max(24.0));
    let galley = painter.layout_job(job);
    painter.galley(at, galley, color);
}
