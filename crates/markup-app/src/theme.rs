//! Fonts and colors.

use eframe::egui::{self, Color32, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle};
use std::sync::Arc;

pub const DEFAULT_FONT: &str = "Lexend";

pub fn family(name: &str) -> FontFamily {
    FontFamily::Name(name.into())
}

#[derive(Clone, Copy)]
pub struct Palette {
    pub canvas: Color32,
    pub page: Color32,
    pub page_edge: Color32,
    pub chrome: Color32,
    pub line: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub accent_soft: Color32,
    pub selection: Color32,
    pub found: Color32,
    pub code_bg: Color32,
    pub hover: Color32,
}

pub fn palette(dark: bool) -> Palette {
    let c = Color32::from_rgb;
    if dark {
        Palette {
            canvas: c(24, 25, 27),
            page: c(34, 35, 38),
            page_edge: c(52, 54, 58),
            chrome: c(42, 43, 47),
            line: c(62, 64, 69),
            text: c(226, 227, 230),
            muted: c(150, 153, 160),
            accent: c(116, 167, 255),
            accent_soft: c(49, 66, 96),
            selection: c(46, 78, 130),
            found: c(110, 88, 20),
            code_bg: c(45, 46, 51),
            hover: c(58, 60, 65),
        }
    } else {
        Palette {
            canvas: c(232, 234, 237),
            page: c(255, 255, 255),
            page_edge: c(208, 211, 216),
            chrome: c(247, 248, 250),
            line: c(218, 221, 226),
            text: c(32, 33, 36),
            muted: c(104, 109, 118),
            accent: c(24, 90, 188),
            accent_soft: c(219, 232, 252),
            selection: c(184, 211, 252),
            found: c(255, 232, 150),
            code_bg: c(244, 245, 247),
            hover: c(230, 233, 238),
        }
    }
}

/// A typeface chosen for the page: regular, bold, italic and bold italic.
#[derive(Default)]
pub struct Faces {
    pub regular: Option<FontData>,
    pub bold: Option<FontData>,
    pub italic: Option<FontData>,
    pub bold_italic: Option<FontData>,
}

pub fn system_families() -> Vec<String> {
    let mut db = fontdb::Database::new();
    db.load_system_fonts();
    let mut names: Vec<String> = db
        .faces()
        .filter_map(|f| f.families.first().map(|n| n.0.clone()))
        .filter(|n| !n.starts_with('.') && n != DEFAULT_FONT)
        .collect();
    names.sort_by_key(|n| n.to_lowercase());
    names.dedup();
    names
}

pub fn load_faces(name: &str) -> Faces {
    let mut faces = Faces::default();
    if name == DEFAULT_FONT {
        return faces;
    }
    let mut db = fontdb::Database::new();
    db.load_system_fonts();
    let get = |weight, style| {
        let query =
            fontdb::Query { families: &[fontdb::Family::Name(name)], weight, style, stretch: fontdb::Stretch::Normal };
        let id = db.query(&query)?;
        let face = db.face(id)?;
        let exact =
            face.style == style && (face.weight >= fontdb::Weight::SEMIBOLD) == (weight >= fontdb::Weight::SEMIBOLD);
        if !exact {
            return None;
        }
        db.with_face_data(id, |data, index| {
            let mut font = FontData::from_owned(data.to_vec());
            font.index = index;
            font
        })
    };
    use fontdb::{Style, Weight};
    faces.regular = get(Weight::NORMAL, Style::Normal);
    faces.bold = get(Weight::BOLD, Style::Normal);
    faces.italic = get(Weight::NORMAL, Style::Italic);
    faces.bold_italic = get(Weight::BOLD, Style::Italic);
    faces
}

/// Installs all fonts. Returns whether the page font has its own italic.
pub fn install_fonts(ctx: &egui::Context, faces: Faces) -> bool {
    let mut fonts = FontDefinitions::default();
    let mut add = |name: &str, data: FontData| {
        fonts.font_data.insert(name.to_owned(), Arc::new(data));
    };
    add("lexend", FontData::from_static(include_bytes!("../../../assets/fonts/Lexend-Regular.ttf")));
    add("lexend-semibold", FontData::from_static(include_bytes!("../../../assets/fonts/Lexend-SemiBold.ttf")));
    add("lexend-bold", FontData::from_static(include_bytes!("../../../assets/fonts/Lexend-Bold.ttf")));
    add("icons", FontData::from_static(include_bytes!("../../../assets/icons/MaterialIconsOutlined-Regular.otf")));

    let has_regular = faces.regular.is_some();
    let has_italic = faces.italic.is_some();
    let mut names = ["lexend", "lexend-bold", "lexend", "lexend-bold"];
    if let Some(f) = faces.regular {
        add("page", f);
        names = ["page"; 4];
    }
    if let Some(f) = faces.bold {
        add("page-bold", f);
        names[1] = "page-bold";
        names[3] = "page-bold";
    } else if has_regular {
        names[1] = "lexend-bold";
        names[3] = "lexend-bold";
    }
    if let Some(f) = faces.italic {
        add("page-italic", f);
        names[2] = "page-italic";
    }
    if let Some(f) = faces.bold_italic {
        add("page-bold-italic", f);
        names[3] = "page-bold-italic";
    }

    let fallback = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let mut set = |key: FontFamily, first: &str| {
        let mut list = vec![first.to_owned()];
        if first != "lexend" && first != "icons" {
            list.push("lexend".to_owned());
        }
        list.extend(fallback.iter().cloned());
        fonts.families.insert(key, list);
    };
    set(FontFamily::Proportional, "lexend");
    set(family("semibold"), "lexend-semibold");
    set(family("icons"), "icons");
    for (key, name) in ["page", "page-bold", "page-italic", "page-bold-italic"].iter().zip(names) {
        set(family(key), name);
    }
    ctx.set_fonts(fonts);
    has_italic
}

pub fn apply(ctx: &egui::Context, dark: bool) {
    ctx.set_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light });
    let p = palette(dark);
    ctx.all_styles_mut(|style| {
        style.text_styles = [
            (TextStyle::Heading, FontId::new(17.0, family("semibold"))),
            (TextStyle::Body, FontId::proportional(13.0)),
            (TextStyle::Button, FontId::proportional(13.0)),
            (TextStyle::Small, FontId::proportional(11.5)),
            (TextStyle::Monospace, FontId::monospace(13.0)),
        ]
        .into();
        style.spacing.button_padding = egui::vec2(8.0, 4.0);
        style.spacing.item_spacing = egui::vec2(6.0, 5.0);
        let v = &mut style.visuals;
        v.panel_fill = p.chrome;
        v.window_fill = p.chrome;
        v.extreme_bg_color = p.page;
        v.window_stroke = Stroke::new(1.0, p.line);
        v.selection.bg_fill = p.selection;
        v.selection.stroke = Stroke::new(1.0, p.text);
        v.hyperlink_color = p.accent;
        v.override_text_color = Some(p.text);
        let w = &mut v.widgets;
        w.noninteractive.bg_stroke = Stroke::new(1.0, p.line);
        w.inactive.weak_bg_fill = p.page;
        w.inactive.bg_fill = p.line;
        w.inactive.bg_stroke = Stroke::new(1.0, p.line);
        w.hovered.weak_bg_fill = p.hover;
        w.hovered.bg_fill = p.hover;
        w.hovered.bg_stroke = Stroke::new(1.0, p.line);
        w.active.weak_bg_fill = p.accent_soft;
        w.active.bg_fill = p.accent_soft;
        w.active.bg_stroke = Stroke::new(1.0, p.accent);
        w.open.weak_bg_fill = p.hover;
        w.open.bg_fill = p.hover;
        for s in [&mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
            s.expansion = 0.0;
        }
    });
}
