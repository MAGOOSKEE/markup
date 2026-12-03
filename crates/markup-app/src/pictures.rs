//! Turning the bytes of a picture into pixels, for files on this computer and for the web.
//!
//! Pictures from the web are not trusted, so everything here has limits: how big the file can be,
//! how large the picture can be, and what an SVG is allowed to ask for.

use eframe::egui;
use resvg::{tiny_skia, usvg};
use std::io::Cursor;
use std::sync::{Arc, OnceLock};

/// The most bytes of a picture that are read.
pub const MAX_BYTES: u64 = 12 * 1024 * 1024;
/// The largest SVG file that is read. A drawing of this size is already very large.
const MAX_SVG_BYTES: usize = 2 * 1024 * 1024;
/// The side of the biggest picture that is kept. Larger ones are made smaller.
const MAX_SIDE: u32 = 2048;

/// A picture ready to show.
pub struct Decoded {
    pub image: egui::ColorImage,
    /// The size to draw it at when it is not scaled, which is not always its size in pixels. A
    /// drawing is kept at twice this size, so that it stays sharp.
    pub natural: egui::Vec2,
}

/// Fonts for the text in drawings. Only the font that is built in is used, so that drawings look
/// the same everywhere and nothing is read from the system.
fn fonts() -> Arc<usvg::fontdb::Database> {
    static FONTS: OnceLock<Arc<usvg::fontdb::Database>> = OnceLock::new();
    FONTS
        .get_or_init(|| {
            let mut db = usvg::fontdb::Database::new();
            db.load_font_data(include_bytes!("../../../assets/fonts/Lexend-Regular.ttf").to_vec());
            db.load_font_data(include_bytes!("../../../assets/fonts/Lexend-Bold.ttf").to_vec());
            for set in [
                usvg::fontdb::Database::set_sans_serif_family,
                usvg::fontdb::Database::set_serif_family,
                usvg::fontdb::Database::set_monospace_family,
                usvg::fontdb::Database::set_cursive_family,
                usvg::fontdb::Database::set_fantasy_family,
            ] {
                set(&mut db, "Lexend");
            }
            Arc::new(db)
        })
        .clone()
}

/// Whether the bytes are a drawing rather than a photograph.
fn is_svg(bytes: &[u8]) -> bool {
    let start = &bytes[..bytes.len().min(2048)];
    let text = String::from_utf8_lossy(start);
    let text = text.trim_start_matches('\u{feff}').trim_start();
    text.starts_with("<svg")
        || (text.starts_with("<?xml") || text.starts_with("<!--") || text.starts_with("<!DOCTYPE"))
            && text.contains("<svg")
}

pub fn decode(bytes: &[u8]) -> Result<Decoded, String> {
    if bytes.len() as u64 > MAX_BYTES {
        return Err("The picture is too large.".to_owned());
    }
    if is_svg(bytes) { decode_svg(bytes) } else { decode_raster(bytes) }
}

fn decode_raster(bytes: &[u8]) -> Result<Decoded, String> {
    let mut reader = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|_| "The picture could not be read.".to_owned())?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(12_000);
    limits.max_image_height = Some(12_000);
    limits.max_alloc = Some(256 * 1024 * 1024);
    reader.limits(limits);
    let mut img = reader.decode().map_err(|_| "This is not a picture Markup can show.".to_owned())?;
    if img.width() > MAX_SIDE || img.height() > MAX_SIDE {
        img = img.thumbnail(MAX_SIDE, MAX_SIDE);
    }
    let img = img.to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    let natural = egui::vec2(size[0] as f32, size[1] as f32);
    Ok(Decoded { image: egui::ColorImage::from_rgba_unmultiplied(size, &img), natural })
}

fn decode_svg(bytes: &[u8]) -> Result<Decoded, String> {
    if bytes.len() > MAX_SVG_BYTES {
        return Err("The drawing is too large.".to_owned());
    }
    // A drawing may only describe itself. It cannot read files or ask for other pictures.
    let options = usvg::Options {
        resources_dir: None,
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_data: Box::new(|_, _, _| None),
            resolve_string: Box::new(|_, _| None),
        },
        fontdb: fonts(),
        font_family: "Lexend".to_owned(),
        max_depth: 64,
        ..usvg::Options::default()
    };
    let tree = usvg::Tree::from_data(bytes, &options).map_err(|_| "This drawing could not be read.".to_owned())?;
    let size = tree.size();
    let (w, h) = (size.width(), size.height());
    if !(w.is_finite() && h.is_finite()) || w < 1.0 || h < 1.0 {
        return Err("This drawing has no size.".to_owned());
    }
    // Twice the size, for sharpness on screens that are dense, but never beyond the limit.
    let scale = 2.0_f32.min(MAX_SIDE as f32 / w.max(h));
    let (px, py) = ((w * scale).ceil().max(1.0) as u32, (h * scale).ceil().max(1.0) as u32);
    let mut pixmap = tiny_skia::Pixmap::new(px, py).ok_or_else(|| "This drawing is too large.".to_owned())?;
    resvg::render(&tree, tiny_skia::Transform::from_scale(px as f32 / w, py as f32 / h), &mut pixmap.as_mut());
    let image = egui::ColorImage::from_rgba_premultiplied([px as usize, py as usize], pixmap.data());
    // What is drawn at the natural size of a drawing is its own width and height.
    Ok(Decoded { image, natural: egui::vec2(w, h) })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut out = Vec::new();
        let img = image::RgbaImage::from_pixel(w, h, image::Rgba([10, 120, 200, 255]));
        img.write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png).expect("encodes");
        out
    }

    const BADGE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="120" height="20" role="img">
        <rect width="120" height="20" fill="#555"/><rect x="60" width="60" height="20" fill="#4c1"/>
        <text x="30" y="14" fill="#fff" font-family="Verdana,Geneva,DejaVu Sans,sans-serif" font-size="11" text-anchor="middle">release</text>
        <text x="90" y="14" fill="#fff" font-family="Verdana,sans-serif" font-size="11" text-anchor="middle">v1.0</text></svg>"##;

    #[test]
    fn photographs_keep_their_size_and_large_ones_are_made_smaller() {
        let small = decode(&png(40, 30)).expect("decodes");
        assert_eq!((small.image.size, small.natural), ([40, 30], egui::vec2(40.0, 30.0)));
        let large = decode(&png(4000, 1000)).expect("decodes");
        assert!(large.image.size[0] <= 2048 && large.image.size[1] <= 2048, "{:?}", large.image.size);
        assert!(decode(b"not a picture at all").is_err());
        assert!(decode(&[]).is_err());
        let mut cut = png(40, 30);
        cut.truncate(cut.len() / 2);
        assert!(decode(&cut).is_err(), "a cut off file is refused, not half shown");
    }

    #[test]
    fn a_drawing_is_drawn_with_its_text_at_its_own_size_and_twice_the_pixels() {
        let d = decode(BADGE.as_bytes()).expect("decodes");
        assert_eq!(d.natural, egui::vec2(120.0, 20.0));
        assert_eq!(d.image.size, [240, 40]);
        let lit = d.image.pixels.iter().filter(|c| c.r() > 200 && c.g() > 200 && c.b() > 200).count();
        assert!(lit > 40, "the white text is drawn: {lit} light pixels");
        let green = d.image.pixels.iter().filter(|c| c.g() > 150 && c.r() < 120).count();
        assert!(green > 1000, "and the colors are right");
    }

    #[test]
    fn a_drawing_cannot_read_files_or_ask_for_pictures() {
        let nosy = r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="50" height="50">
            <rect width="50" height="50" fill="#fff"/>
            <image xlink:href="file:///C:/Windows/win.ini" width="50" height="50"/>
            <image xlink:href="https://tracker.example/pixel.png" width="50" height="50"/>
            <image xlink:href="C:/Windows/System32/oobe/info/background.bmp" width="50" height="50"/></svg>"##;
        let d = decode(nosy.as_bytes()).expect("still a drawing");
        assert!(d.image.pixels.iter().all(|c| *c == egui::Color32::WHITE), "nothing was loaded into it");
    }

    #[test]
    fn huge_or_broken_drawings_are_refused_or_kept_small() {
        let huge = r#"<svg xmlns="http://www.w3.org/2000/svg" width="900000" height="900000"><rect width="10" height="10"/></svg>"#;
        let d = decode(huge.as_bytes()).expect("scaled down");
        assert!(d.image.size[0] <= 2048 && d.image.size[1] <= 2048, "{:?}", d.image.size);
        for bad in [
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="0" height="0"/>"#,
            "<svg",
            "<svg></svg",
            "<?xml version=\"1.0\"?><nothing/>",
        ] {
            assert!(decode(bad.as_bytes()).is_err(), "{bad:?}");
        }
        // A size that is not a number is taken as the default size, never as a huge or empty one.
        let odd = decode(
            br#"<svg xmlns="http://www.w3.org/2000/svg" width="NaN" height="10"><rect width="5" height="5"/></svg>"#,
        );
        if let Ok(d) = odd {
            assert!(d.natural.x >= 1.0 && d.natural.x <= 4096.0 && d.natural.y >= 1.0, "{:?}", d.natural);
        }
        let big = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"5\" height=\"5\"><!--{}--></svg>",
            "x".repeat(3 * 1024 * 1024)
        );
        assert!(decode(big.as_bytes()).is_err(), "a drawing of several megabytes");
        let deep = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"5\" height=\"5\">{}{}</svg>",
            "<g>".repeat(5000),
            "</g>".repeat(5000)
        );
        let _ = decode(deep.as_bytes()); // must come back, with either answer, and not run out of stack
    }

    #[test]
    fn only_drawings_are_taken_for_drawings() {
        assert!(
            is_svg(b"  \n<svg width='1'/>")
                && is_svg(b"<?xml version='1.0'?>\n<!DOCTYPE svg>\n<svg/>")
                && is_svg("\u{feff}<svg/>".as_bytes())
        );
        assert!(!is_svg(&png(2, 2)) && !is_svg(b"<html><body>no</body></html>") && !is_svg(b""));
    }
}
