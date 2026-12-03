//! The page: lays out blocks, paints them, and turns input into editing commands.

use crate::icons;
use crate::theme::{Palette, family};
use eframe::egui::text::{CCursor, LayoutJob, TextFormat};
use eframe::egui::{
    self, Align, Color32, CornerRadius, Event, EventFilter, FontFamily, FontId, Galley, ImeEvent, Key, Modifiers, Pos2,
    Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};
use markup_core::{Block, Command, Editor, Kind, Mark, Marker, Pos, RichText, Style};
use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub struct View<'a> {
    pub palette: Palette,
    pub size: f32,
    pub zoom: f32,
    pub real_italic: bool,
    pub font_version: u64,
    pub hover_reveal: bool,
    pub matches: &'a [(Pos, Pos)],
    pub folder: Option<&'a Path>,
    /// Keeps the keyboard with the page unless a dialog is open.
    pub active: bool,
    /// Which pictures from the web may be loaded.
    pub web: WebRule<'a>,
}

/// Which pictures from the web the person has agreed to load. By default none.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub struct WebRule<'a> {
    /// Every picture, for this document.
    pub all: bool,
    /// Pictures on these computers, always.
    pub hosts: &'a [String],
}

impl WebRule<'_> {
    pub fn allows(&self, url: &str) -> bool {
        self.all || markup_core::web_host(url).is_some_and(|host| self.hosts.contains(&host))
    }
}

#[derive(Default)]
pub struct Output {
    pub open_url: Option<String>,
    pub edit_link: bool,
    pub focused: bool,
    /// Where the right mouse button was pressed, in the document.
    pub secondary: Option<Pos>,
    /// The page itself, so that the window can attach a context menu to it.
    pub response: Option<egui::Response>,
    /// A picture that was pasted from the clipboard.
    pub pasted_picture: Option<Arc<egui::ColorImage>>,
    /// Where the selection starts and ends on the screen, while the small toolbar is wanted for it.
    pub mini: Option<(Rect, Rect)>,
}

#[derive(Clone, PartialEq)]
struct CacheKey {
    width: u32,
    scale: u32,
    font: u64,
    color: Color32,
    reveal: bool,
    /// Changes when a picture arrives or the rules for the web change, since text that holds
    /// pictures is laid out differently once they are known.
    pictures: u64,
}

/// Displayed ranges drawn as code (true) or as a link (false).
type Decor = Vec<(Range<usize>, bool)>;

struct Cell {
    rect: Rect,
    galley: Arc<Galley>,
    /// Model offset for each displayed character, when markers are revealed.
    map: Option<Vec<usize>>,
    decor: Decor,
}

struct Laid {
    block: Arc<Block>,
    key: CacheKey,
    size: Vec2,
    cells: Vec<Cell>,
    /// Inner column borders of a table.
    edges: Vec<f32>,
    /// The pictures drawn among the text of this block, by address, and the size each is drawn at.
    pictures: HashMap<String, (egui::TextureId, Vec2)>,
}

enum Picture {
    Ready { texture: egui::TextureHandle, natural: Vec2 },
    Missing,
}

/// What there is to show for a picture at this moment.
enum Shown {
    Ready {
        id: egui::TextureId,
        natural: Vec2,
    },
    Loading,
    /// On the web, and not allowed to load yet.
    Blocked,
    Failed(String),
    Missing,
}

#[derive(Default)]
pub struct Surface {
    cache: HashMap<usize, Laid>,
    /// Laid out every frame. It changes when egui rebuilds its font texture, at which point
    /// every cached layout points at glyphs that have moved.
    sentinel: Option<Arc<Galley>>,
    pictures: HashMap<PathBuf, Picture>,
    web: crate::web::Fetcher,
    /// The rules for the web that the layouts were made under.
    web_rule: Option<(bool, Vec<String>)>,
    pictures_version: u64,
    /// Horizontal position kept while moving up and down.
    goal_x: Option<f32>,
    preedit: String,
    hovered: Option<usize>,
    /// The next paste leaves out the formatting, because it was asked for from a menu.
    pub plain_paste: bool,
    /// The selection was made with the mouse and has not been typed over, so the small toolbar fits it.
    mini_ok: bool,
    pub scroll_to_caret: bool,
    pub scroll_to_block: Option<usize>,
    want_focus: bool,
    last_head: Pos,
    last_revision: u64,
    #[cfg(test)]
    carets: HashMap<(usize, usize), Rect>,
}

struct Placed {
    top: f32,
    left: f32,
    height: f32,
}

const PAGE: f32 = 820.0;
const MARGIN: f32 = 76.0;
/// The address of the icon built into the program, used by the welcome page.
const BUILTIN_ICON: &str = "markup:icon";

impl Surface {
    pub fn focus(&mut self) {
        self.want_focus = true;
    }

    pub fn forget_pictures(&mut self) {
        self.pictures.clear();
        self.web.clear();
        self.pictures_version += 1;
    }

    #[cfg(test)]
    pub fn use_web_policy(&mut self, policy: crate::web::Policy) {
        self.web.set_policy(policy);
    }

    /// Why a picture from the web failed, for tests.
    #[cfg(test)]
    pub fn web_failure(&self, url: &str) -> Option<String> {
        match self.web.state(url) {
            Some(crate::web::State::Failed(reason)) => Some(reason.clone()),
            _ => None,
        }
    }

    /// How a picture from the web stands, as text, for tests.
    #[cfg(test)]
    pub fn web_state(&self, url: &str) -> &'static str {
        match self.web.state(url) {
            None => "unknown",
            Some(crate::web::State::Loading) => "loading",
            Some(crate::web::State::Ready { .. }) => "ready",
            Some(crate::web::State::Failed(_)) => "failed",
        }
    }

    pub fn show(&mut self, ui: &mut Ui, ed: &mut Editor, view: &View) -> Output {
        let mut out = Output::default();
        let z = view.zoom;
        let id = ui.make_persistent_id("page");
        let full = ui.available_width();
        let page_w = (PAGE * z).min(full - 24.0).max(240.0);
        let margin = (MARGIN * z).min(page_w * 0.1);
        let text_w = page_w - 2.0 * margin;
        let base = view.size * z;

        // Pictures arrive in the background, and a change of rules decides what may be asked for.
        if self.web.poll(ui.ctx()) {
            self.pictures_version += 1;
        }
        let rule = (view.web.all, view.web.hosts.to_vec());
        if self.web_rule.as_ref() != Some(&rule) {
            self.web_rule = Some(rule);
            self.pictures_version += 1;
        }
        let probe = ui.fonts_mut(|f| f.layout_no_wrap("sentinel".into(), FontId::proportional(1.0), Color32::BLACK));
        if self.sentinel.as_ref().is_none_or(|old| !Arc::ptr_eq(old, &probe)) {
            self.cache.clear();
        }
        self.sentinel = Some(probe);

        // Layout
        let mut placed = Vec::with_capacity(ed.doc.blocks.len());
        let mut y = margin * 0.9;
        let mut ordered: Vec<Laid> = Vec::with_capacity(ed.doc.blocks.len());
        for i in 0..ed.doc.blocks.len() {
            let b = ed.doc.blocks[i].clone();
            if i > 0 {
                y += gap(&ed.doc.blocks[i - 1], &b, base);
            }
            let left = indent(&b, base);
            let reveal = view.hover_reveal && self.hovered == Some(i);
            let key = CacheKey {
                width: (text_w - left).to_bits(),
                scale: base.to_bits(),
                font: view.font_version,
                color: view.palette.text,
                reveal,
                pictures: self.pictures_version,
            };
            // Keyed by address. The cache holds the block, so an address is never reused.
            let laid = match self.cache.remove(&(Arc::as_ptr(&b) as usize)) {
                Some(l) if l.key == key && Arc::ptr_eq(&l.block, &b) && !matches!(b.kind, Kind::Image { .. }) => l,
                _ => self.lay_out(ui, &b, key, (text_w - left).max(60.0), base, view),
            };
            // Pictures are moved as a whole. Text is aligned line by line inside its own layout.
            let room = (text_w - left).max(60.0);
            let shift = match (&laid.block.kind, laid.block.aligned()) {
                (Kind::Image { .. }, markup_core::Align::Center) => (room - laid.size.x) / 2.0,
                (Kind::Image { .. }, markup_core::Align::Right) => room - laid.size.x,
                _ => 0.0,
            };
            placed.push(Placed { top: y, left: left + shift.max(0.0), height: laid.size.y });
            y += laid.size.y;
            ordered.push(laid);
        }
        let content_h = y + margin;
        let min_h = ui.clip_rect().height() - 40.0;
        let page_h = content_h.max(min_h);
        let (area, response) = ui.allocate_exact_size(vec2(full, page_h + 40.0), Sense::click_and_drag());
        let response = ui.interact(area, id, Sense::click_and_drag()).union(response);
        let page = Rect::from_min_size(pos2(area.center().x - page_w / 2.0, area.top() + 16.0), vec2(page_w, page_h));
        let origin = page.min + vec2(margin, 0.0);
        let layout = Layout { laid: &ordered, placed: &placed, origin };

        #[cfg(test)]
        {
            let spots = (0..ordered.len()).flat_map(|b| (0..=ed.cell_len(b, 0)).map(move |o| (b, o)));
            self.carets = spots.map(|(b, o)| ((b, o), layout.caret(Pos::new(b, 0, o)))).collect();
        }

        // Focus and pointer
        if self.want_focus && view.active {
            ui.memory_mut(|m| m.request_focus(id));
            self.want_focus = false;
        }
        let pointer = response.interact_pointer_pos();
        let hover = response.hover_pos();
        self.hovered = hover.and_then(|p| layout.block_at(p));
        if ui.input(|i| i.pointer.secondary_down()) {
            // The right button keeps the selection when it is pressed inside it, as menus expect.
            ui.memory_mut(|m| m.request_focus(id));
            let pressed = ui.input(|i| i.pointer.button_pressed(egui::PointerButton::Secondary));
            if pressed {
                // The full menu opens instead.
                self.mini_ok = false;
            }
            if let (Some(p), true) = (hover, pressed) {
                let at = layout.hit(p);
                let (a, b) = ed.range();
                if !(ed.has_selection() && a <= at && at <= b) {
                    ed.move_head(at, false);
                }
                out.secondary = Some(at);
            }
        } else if let (Some(p), true) = (pointer, response.is_pointer_button_down_on() || response.clicked()) {
            ui.memory_mut(|m| m.request_focus(id));
            let pressed = ui.input(|i| i.pointer.primary_pressed());
            let shift = ui.input(|i| i.modifiers.shift);
            let check = layout.checkbox_at(ed, p, base);
            if let (Some(block), true) = (check, pressed) {
                ed.toggle_task(block);
            } else if check.is_none() {
                let at = layout.hit(p);
                if response.triple_clicked() {
                    ed.select_cell(at);
                    self.mini_ok = true;
                } else if response.double_clicked() {
                    ed.select_word(at);
                    self.mini_ok = true;
                } else if pressed {
                    let command = ui.input(|i| i.modifiers.command);
                    let link = link_at(ed, at);
                    match link {
                        Some(url) if command => out.open_url = Some(url),
                        _ => ed.move_head(at, shift),
                    }
                    self.mini_ok = shift && ed.has_selection();
                } else if response.dragged() {
                    ed.move_head(at, true);
                    self.mini_ok = true;
                }
                self.goal_x = None;
            }
        }
        if response.hovered() {
            let over_check = hover.is_some_and(|p| layout.checkbox_at(ed, p, base).is_some());
            let over_link =
                ui.input(|i| i.modifiers.command) && hover.is_some_and(|p| link_at(ed, layout.hit(p)).is_some());
            ui.ctx().set_cursor_icon(if over_check || over_link {
                egui::CursorIcon::PointingHand
            } else {
                egui::CursorIcon::Text
            });
        }

        // Keyboard
        let focused = ui.memory(|m| m.has_focus(id));
        out.focused = focused;
        let before = (ed.head, ed.revision);
        if focused && view.active {
            ui.memory_mut(|m| {
                let filter = EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: true };
                m.set_focus_lock_filter(id, filter);
            });
            let page_step = ui.clip_rect().height() * 0.85;
            let moved = self.keyboard(ui, ed, &layout, page_step, &mut out);
            if !moved && before.0 != ed.head {
                self.goal_x = None;
            }
        }
        if focused && (before != (ed.head, ed.revision)) {
            self.scroll_to_caret = true;
        }

        // Paint
        let p = ui.painter().clone();
        let pal = &view.palette;
        let shadow = egui::Shadow { offset: [0, 1], blur: 8, spread: 0, color: Color32::from_black_alpha(26) };
        p.add(shadow.as_shape(page, CornerRadius::same(2)));
        p.rect(page, 2.0, pal.page, Stroke::new(1.0, pal.page_edge), StrokeKind::Inside);
        let clip = ui.clip_rect();
        // Edits made above show after the next layout, so painting skips blocks that changed.
        let valid = before.1 == ed.revision;
        let selected = if valid && ed.has_selection() { ed.selected_cells() } else { Vec::new() };
        for (i, (laid, at)) in ordered.iter().zip(&placed).enumerate() {
            let o = origin + vec2(at.left, at.top);
            let rect = Rect::from_min_size(o, laid.size);
            if rect.bottom() < clip.top() - 40.0 || rect.top() > clip.bottom() + 40.0 {
                continue;
            }
            paint_block(&p, laid, o, text_w - at.left, base, view);
            if valid {
                paint_marker(&p, ed, i, laid, origin + vec2(0.0, at.top), at.left, base, pal);
            }
            paint_quote(&p, &layout, &ordered, i, origin.x, base, pal);
            if let (Some(kind), true) = (laid.block.alert_kind(), has_title(&laid.block)) {
                let color = alert_color(kind, pal);
                let at = o + vec2(base * 0.1, base * 0.25);
                p.text(at, egui::Align2::LEFT_TOP, alert_icon(kind), FontId::new(base * 1.15, family("icons")), color);
                p.text(
                    at + vec2(base * 1.5, base * 0.08),
                    egui::Align2::LEFT_TOP,
                    kind.title(),
                    FontId::new(base * 0.95, family("semibold")),
                    color,
                );
            }
            for (a, b) in view.matches.iter().filter(|m| valid && m.0.block == i) {
                if let Some(cell) = laid.cells.get(a.cell) {
                    paint_range(&p, cell, o, a.off..b.off, pal.found, false);
                }
            }
            for (_, cell, range) in selected.iter().filter(|s| s.0 == i) {
                if laid.block.is_void() {
                    p.rect_filled(rect.expand(3.0), 2.0, pal.selection.gamma_multiply(0.5));
                } else if let Some(c) = laid.cells.get(*cell) {
                    paint_range(&p, c, o, range.clone(), pal.selection, true);
                }
            }
            match &laid.block.kind {
                Kind::Image { url, .. } => self.paint_picture(&p, ui, laid, rect, url, base, view),
                Kind::Rule => {
                    let mid = rect.center().y;
                    p.hline(rect.x_range(), mid, Stroke::new(1.5, pal.line));
                }
                _ => {
                    for c in &laid.cells {
                        for (range, code) in &c.decor {
                            paint_decor(&p, c, o, range, *code, pal);
                        }
                        p.galley(o + c.rect.min.to_vec2(), c.galley.clone(), pal.text);
                    }
                    paint_inline_pictures(&p, laid, o);
                }
            }
        }
        if valid && focused {
            let caret = layout.caret(ed.head);
            let void = ed.doc.blocks[ed.head.block].is_void();
            if void && !ed.has_selection() {
                let at = &placed[ed.head.block];
                let r = Rect::from_min_size(origin + vec2(at.left, at.top), ordered[ed.head.block].size);
                p.rect_stroke(r.expand(4.0), 3.0, Stroke::new(1.5, pal.accent), StrokeKind::Outside);
            } else {
                let mut x = caret;
                if !self.preedit.is_empty() {
                    let g = p.layout_no_wrap(self.preedit.clone(), FontId::new(base, family("page")), pal.text);
                    let r = Rect::from_min_size(caret.min, g.size());
                    p.rect_filled(r, 0.0, pal.accent_soft);
                    p.galley(caret.min, g, pal.text);
                    x = Rect::from_min_size(r.right_top(), caret.size());
                }
                let time = ui.input(|i| i.time);
                if self.last_head != ed.head || self.last_revision != ed.revision {
                    ui.data_mut(|d| d.insert_temp(id, time));
                }
                let since = time - ui.data(|d| d.get_temp::<f64>(id)).unwrap_or(0.0);
                if since % 1.06 < 0.53 {
                    p.rect_filled(Rect::from_min_size(x.min, vec2((1.5 * z).max(1.5), x.height())), 0.0, pal.accent);
                }
                ui.ctx().request_repaint_after_secs(0.53 - (since % 0.53) as f32);
            }
            ui.output_mut(|o| {
                o.ime = Some(egui::output::IMEOutput {
                    purpose: egui::IMEPurpose::Normal,
                    rect: page,
                    cursor_rect: caret,
                    should_interrupt_composition: false,
                });
            });
            if self.scroll_to_caret && self.last_revision == ed.revision {
                ui.scroll_to_rect(caret.expand2(vec2(0.0, 48.0)), None);
                self.scroll_to_caret = false;
            }
        }
        if let Some(block) = self.scroll_to_block.take()
            && let Some(at) = placed.get(block)
        {
            let top = if block == 0 { area.top() } else { origin.y + at.top - 16.0 };
            let r = Rect::from_min_size(pos2(origin.x, top), vec2(10.0, 30.0));
            ui.scroll_to_rect(r, Some(Align::TOP));
        }
        if !valid {
            ui.ctx().request_repaint();
        }
        // The small toolbar waits until the mouse is let go, and until nothing has been typed.
        // Only a press that began on the page counts. A press on the toolbar itself must not take it away.
        let dragging = response.is_pointer_button_down_on() || response.dragged();
        if self.mini_ok && valid && view.active && ed.has_selection() && !dragging {
            let (a, b) = ed.range();
            out.mini = Some((layout.caret(a), layout.caret(b)));
        }
        self.last_head = ed.head;
        self.last_revision = ed.revision;
        self.cache = ordered.into_iter().map(|l| (Arc::as_ptr(&l.block) as usize, l)).collect();
        out.response = Some(response);
        out
    }

    fn lay_out(&mut self, ui: &Ui, b: &Arc<Block>, key: CacheKey, width: f32, base: f32, view: &View) -> Laid {
        let reveal = key.reveal;
        let mut cells = Vec::new();
        let mut edges = Vec::new();
        // Pictures that sit among the text, and are known by now, leave a gap their own size.
        // In a table a picture has the width of its column, not of the page.
        let room = match &b.kind {
            Kind::Table { aligns } => (width / aligns.len().max(1) as f32 - base * 1.4 - 2.0).max(48.0),
            _ => width,
        };
        let mut inline: HashMap<String, (egui::TextureId, Vec2)> = HashMap::new();
        if !b.is_literal() && !b.is_void() {
            for run in b.cells.iter().flat_map(|c| &c.runs).filter(|r| r.style.raw) {
                if let Some(found) = markup_core::parse::inline_picture(&run.text)
                    && !found.url.is_empty()
                    && !inline.contains_key(&found.url)
                    && let Shown::Ready { id, natural } = self.picture_now(ui.ctx(), &found.url, view)
                {
                    inline.insert(found.url, (id, inline_size(natural, view.zoom, room)));
                }
            }
        }
        let sizes: HashMap<String, Vec2> = inline.iter().map(|(url, (_, size))| (url.clone(), *size)).collect();
        let make = |text: &RichText, w: f32, size: f32, bold: bool, align: Align, reveal: bool, prefix: &str| {
            let (mut job, map, decor) = job(text, size, bold, b.is_literal(), reveal, prefix, view, &sizes);
            job.wrap.max_width = w;
            job.halign = align;
            (ui.fonts_mut(|f| f.layout_job(job)), map, decor)
        };
        let size = match &b.kind {
            Kind::Table { aligns } => {
                let cols = aligns.len().max(1);
                let pad = vec2(base * 0.7, base * 0.4);
                // Natural widths, shrunk in proportion when the table is too wide.
                let mut want = vec![base * 3.0; cols];
                for (i, c) in b.cells.iter().enumerate() {
                    let (g, ..) = make(c, f32::INFINITY, base, i < cols, Align::LEFT, false, "");
                    want[i % cols] = want[i % cols].max(g.size().x + 2.0 * pad.x + 2.0);
                }
                let total: f32 = want.iter().sum();
                let scale = (width / total).min(1.0);
                let widths: Vec<f32> = want.iter().map(|w| (w * scale).max(base * 2.0)).collect();
                let mut y = 0.0;
                for (r, row) in b.cells.chunks(cols).enumerate() {
                    let mut x = 0.0;
                    let mut made = Vec::new();
                    let mut h = base * 1.5;
                    for (c, text) in row.iter().enumerate() {
                        let (g, map, decor) =
                            make(text, widths[c] - 2.0 * pad.x, base, r == 0, Align::LEFT, reveal, "");
                        h = h.max(g.size().y);
                        made.push((x, c, g, map, decor));
                        x += widths[c];
                    }
                    for (x, c, g, map, decor) in made {
                        let room = widths[c] - 2.0 * pad.x - g.size().x;
                        let shift = match aligns[c] {
                            markup_core::Align::Center => room / 2.0,
                            markup_core::Align::Right => room,
                            _ => 0.0,
                        };
                        let min = pos2(x + pad.x + shift.max(0.0), y + pad.y);
                        cells.push(Cell { rect: Rect::from_min_size(min, vec2(g.size().x, h)), galley: g, map, decor });
                    }
                    y += h + 2.0 * pad.y;
                }
                let mut x = 0.0;
                for w in &widths[..cols - 1] {
                    x += w;
                    edges.push(x);
                }
                vec2(widths.iter().sum(), y)
            }
            Kind::Rule => {
                let (g, map, decor) = make(&RichText::default(), width, base, false, Align::LEFT, false, "");
                cells.push(Cell { rect: Rect::from_min_size(Pos2::ZERO, vec2(1.0, base)), galley: g, map, decor });
                vec2(width, base * 1.4)
            }
            Kind::Image { url, width: wanted, .. } => {
                let (g, map, decor) = make(&b.cells[0], width, base * 0.9, false, Align::LEFT, false, "");
                let dims = match self.picture_now(ui.ctx(), url, view) {
                    Shown::Ready { natural, .. } => {
                        let s = natural * view.zoom;
                        // A width given in the HTML counts, and nothing is ever wider than the page.
                        let want = wanted.map_or(s.x, |w| w as f32 * view.zoom);
                        s * (want.min(width) / s.x)
                    }
                    _ => vec2(width.min(base * 28.0), base * 4.2),
                };
                cells.push(Cell { rect: Rect::from_min_size(Pos2::ZERO, vec2(1.0, base)), galley: g, map, decor });
                dims
            }
            Kind::Code { lang } => {
                let pad = base * 0.8;
                let label = if lang.is_empty() { 0.0 } else { base * 1.0 };
                let (g, map, decor) = make(&b.cells[0], width - 2.0 * pad, base * 0.9, false, Align::LEFT, false, "");
                let h = g.size().y;
                let rect = Rect::from_min_size(pos2(pad, pad + label), vec2(width - 2.0 * pad, h));
                cells.push(Cell { rect, galley: g, map, decor });
                vec2(width, h + 2.0 * pad + label)
            }
            Kind::Raw => {
                let pad = base * 0.6;
                let (g, map, decor) = make(&b.cells[0], width - 2.0 * pad, base * 0.85, false, Align::LEFT, false, "");
                let h = g.size().y;
                let rect = Rect::from_min_size(pos2(pad, pad), vec2(width - 2.0 * pad, h));
                cells.push(Cell { rect, galley: g, map, decor });
                vec2(width, h + 2.0 * pad)
            }
            Kind::Paragraph | Kind::Heading(_) => {
                let (scale, bold) = match b.kind {
                    Kind::Heading(n) => ([2.0, 1.6, 1.32, 1.15, 1.0, 0.92][(n as usize).clamp(1, 6) - 1], true),
                    _ => (1.0, false),
                };
                let prefix = match b.kind {
                    Kind::Heading(n) if reveal => format!("{} ", "#".repeat(n as usize)),
                    _ => String::new(),
                };
                // With a side chosen the rows are placed around the anchor, which is where the cell starts.
                let (halign, anchor) = match b.aligned() {
                    markup_core::Align::Center => (Align::Center, width / 2.0),
                    markup_core::Align::Right => (Align::RIGHT, width),
                    _ => (Align::LEFT, 0.0),
                };
                let (g, map, decor) = make(&b.cells[0], width, base * scale, bold, halign, reveal, &prefix);
                let h = g.size().y;
                let under = if b.kind == Kind::Heading(1) || b.kind == Kind::Heading(2) { base * 0.35 } else { 0.0 };
                cells.push(Cell {
                    rect: Rect::from_min_size(pos2(anchor, 0.0), vec2(width, h)),
                    galley: g,
                    map,
                    decor,
                });
                vec2(width, h + under)
            }
        };
        // The title of an alert sits above its first block.
        let title = if has_title(b) { base * 1.9 } else { 0.0 };
        for cell in &mut cells {
            cell.rect = cell.rect.translate(vec2(0.0, title));
        }
        let size = vec2(size.x, size.y + title);
        Laid { block: b.clone(), key, size, cells, edges, pictures: inline }
    }

    /// How a picture stands now, whether it is on this computer, built in, or on the web. A picture
    /// from the web is only asked for once the rules allow it.
    fn picture_now(&mut self, ctx: &egui::Context, url: &str, view: &View) -> Shown {
        if let Some(address) = markup_core::web_address(url) {
            if !view.web.allows(&address) {
                return Shown::Blocked;
            }
            return match self.web.request(ctx, &address) {
                crate::web::State::Loading => Shown::Loading,
                crate::web::State::Ready { texture, natural } => Shown::Ready { id: texture.id(), natural: *natural },
                crate::web::State::Failed(reason) => Shown::Failed(reason.clone()),
            };
        }
        match self.local_picture(ctx, url, view.folder) {
            Some(Picture::Ready { texture, natural }) => Shown::Ready { id: texture.id(), natural: *natural },
            _ => Shown::Missing,
        }
    }

    /// A picture on this computer, or the icon that is built in. Files are read with a size limit.
    fn local_picture(&mut self, ctx: &egui::Context, url: &str, folder: Option<&Path>) -> Option<&Picture> {
        let builtin = url == BUILTIN_ICON;
        if !builtin && url.starts_with("data:") {
            return None;
        }
        let path = PathBuf::from(url.replace("%20", " "));
        let path = if builtin || path.is_absolute() { path } else { folder?.join(path) };
        if !self.pictures.contains_key(&path) {
            let load = || {
                let (image, natural) = if builtin {
                    let icon = image::load_from_memory(include_bytes!("../../../assets/icons/app.png"))
                        .ok()?
                        .thumbnail(128, 128)
                        .to_rgba8();
                    let size = [icon.width() as usize, icon.height() as usize];
                    (egui::ColorImage::from_rgba_unmultiplied(size, &icon), vec2(size[0] as f32, size[1] as f32))
                } else {
                    use std::io::Read;
                    let mut bytes = Vec::new();
                    std::fs::File::open(&path)
                        .ok()?
                        .take(crate::pictures::MAX_BYTES + 1)
                        .read_to_end(&mut bytes)
                        .ok()?;
                    let decoded = crate::pictures::decode(&bytes).ok()?;
                    (decoded.image, decoded.natural)
                };
                let texture = ctx.load_texture(path.to_string_lossy(), image, egui::TextureOptions::LINEAR);
                Some(Picture::Ready { texture, natural })
            };
            let picture = load().unwrap_or(Picture::Missing);
            self.pictures.insert(path.clone(), picture);
        }
        self.pictures.get(&path)
    }

    #[expect(clippy::too_many_arguments)]
    fn paint_picture(
        &mut self,
        p: &egui::Painter,
        ui: &Ui,
        laid: &Laid,
        rect: Rect,
        url: &str,
        base: f32,
        view: &View,
    ) {
        let pal = &view.palette;
        let shown = self.picture_now(ui.ctx(), url, view);
        if let Shown::Ready { id, .. } = shown {
            let uv = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
            p.image(id, rect, uv, Color32::WHITE);
            return;
        }
        p.rect(rect, 4.0, pal.code_bg, Stroke::new(1.0, pal.line), StrokeKind::Inside);
        let icon = FontId::new(base * 1.5, family("icons"));
        let left = rect.left_center() + vec2(base, 0.0);
        p.text(left, egui::Align2::LEFT_CENTER, icons::BROKEN_IMAGE, icon, pal.muted);
        let alt = laid.block.cells[0].text();
        let title = if alt.is_empty() { "Image".to_owned() } else { alt };
        let x = vec2(base * 2.2, 0.0);
        let room = rect.width() - base * 4.2;
        let line = |text: String, size: f32, color: Color32| {
            let mut job = LayoutJob::simple_singleline(text, FontId::proportional(size), color);
            job.wrap = egui::text::TextWrapping::truncate_at_width(room);
            p.layout_job(job)
        };
        let a = line(title, base * 0.9, pal.text);
        let note = match &shown {
            Shown::Blocked => format!("From the web. Not loaded yet. {url}"),
            Shown::Loading => format!("Loading... {url}"),
            Shown::Failed(reason) => format!("{reason} {url}"),
            _ => url.to_owned(),
        };
        let b = line(note, base * 0.75, pal.muted);
        p.galley(left + x - vec2(0.0, a.size().y), a, pal.text);
        p.galley(left + x + vec2(0.0, 2.0), b, pal.muted);
    }

    /// Returns whether the caret moved vertically, which keeps the goal column.
    fn keyboard(&mut self, ui: &Ui, ed: &mut Editor, layout: &Layout, page: f32, out: &mut Output) -> bool {
        let events = ui.input(|i| i.events.clone());
        let mac = cfg!(target_os = "macos");
        let mut vertical = false;
        let start_revision = ed.revision;
        for event in events {
            // Typing or any key puts the small toolbar away, as Word does.
            if matches!(event, Event::Text(_) | Event::Key { pressed: true, .. } | Event::Paste(_) | Event::Cut) {
                self.mini_ok = false;
            }
            match event {
                Event::Text(t) if self.preedit.is_empty() => ed.insert_text(&t),
                Event::Paste(t) => {
                    if ui.input(|i| i.modifiers.shift) || std::mem::take(&mut self.plain_paste) {
                        ed.paste_plain(&t)
                    } else {
                        ed.paste(&t)
                    }
                }
                Event::PasteImage(image) => out.pasted_picture = Some(image),
                Event::Copy => {
                    if let Some(t) = ed.copy() {
                        ui.ctx().copy_text(t);
                    }
                }
                Event::Cut => {
                    if let Some(t) = ed.cut() {
                        ui.ctx().copy_text(t);
                    }
                }
                Event::Ime(ImeEvent::Preedit { text, .. }) => self.preedit = text,
                Event::Ime(ImeEvent::Commit(t)) => {
                    self.preedit.clear();
                    ed.insert_text(&t);
                }
                Event::Key { key, pressed: true, modifiers, .. } if self.preedit.is_empty() => {
                    let m = modifiers;
                    let word = if mac { m.alt } else { m.ctrl };
                    let line = mac && m.mac_cmd;
                    let extend = m.shift;
                    match key {
                        Key::Enter if m.command => ed.exit_block(),
                        Key::Enter if m.shift => ed.line_break(),
                        Key::Enter => ed.enter(),
                        Key::Tab => ed.tab(m.shift),
                        Key::Backspace => ed.backspace(word || line),
                        Key::Delete => ed.delete_forward(word),
                        Key::ArrowLeft | Key::ArrowRight => {
                            let right = key == Key::ArrowRight;
                            let (a, b) = ed.range();
                            let to = if line {
                                layout.line_edge(ed.head, right)
                            } else if word {
                                if right { ed.word_right(ed.head) } else { ed.word_left(ed.head) }
                            } else if ed.has_selection() && !extend {
                                if right { b } else { a }
                            } else if right {
                                ed.next_pos(ed.head)
                            } else {
                                ed.prev_pos(ed.head)
                            };
                            ed.move_head(to, extend);
                            self.goal_x = None;
                        }
                        Key::Home | Key::End => {
                            let to = match (key, m.command) {
                                (Key::Home, true) => Pos::default(),
                                (_, true) => ed.end_pos(),
                                (k, _) => layout.line_edge(ed.head, k == Key::End),
                            };
                            ed.move_head(to, extend);
                            self.goal_x = None;
                        }
                        Key::ArrowUp | Key::ArrowDown if line => {
                            let to = if key == Key::ArrowUp { Pos::default() } else { ed.end_pos() };
                            ed.move_head(to, extend);
                        }
                        Key::ArrowUp | Key::ArrowDown | Key::PageUp | Key::PageDown => {
                            // Layout no longer matches once this frame has changed the text.
                            if ed.revision != start_revision {
                                continue;
                            }
                            let caret = layout.caret(ed.head);
                            let x = *self.goal_x.get_or_insert(caret.left());
                            let to = match key {
                                Key::ArrowUp => layout.vertical(ed.head, x, false),
                                Key::ArrowDown => layout.vertical(ed.head, x, true),
                                Key::PageUp => layout.hit(pos2(x, caret.center().y - page)),
                                _ => layout.hit(pos2(x, caret.center().y + page)),
                            };
                            ed.move_head(to, extend);
                            vertical = true;
                        }
                        Key::A if m.command => ed.select_all(),
                        Key::Z if m.command && m.shift => {
                            ed.redo();
                        }
                        Key::Z if m.command => {
                            ed.undo();
                        }
                        Key::Y if m.command => {
                            ed.redo();
                        }
                        Key::K if m.command => out.edit_link = true,
                        Key::Escape => ed.collapse(ed.head),
                        _ => {
                            if let Some(c) = shortcut(key, m) {
                                ed.run(c);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        vertical
    }
}

fn shortcut(key: Key, m: Modifiers) -> Option<Command> {
    if !m.command {
        return None;
    }
    Some(match (key, m.shift) {
        (Key::B, false) => Command::Toggle(Mark::Bold),
        (Key::I, false) => Command::Toggle(Mark::Italic),
        (Key::X, true) => Command::Toggle(Mark::Strike),
        (Key::E, false) => Command::Toggle(Mark::Code),
        (Key::Backslash, false) => Command::ClearFormatting,
        (Key::Num0, false) => Command::Paragraph,
        (Key::Num1, false) => Command::Heading(1),
        (Key::Num2, false) => Command::Heading(2),
        (Key::Num3, false) => Command::Heading(3),
        (Key::Num4, false) => Command::Heading(4),
        (Key::Num5, false) => Command::Heading(5),
        (Key::Num6, false) => Command::Heading(6),
        (Key::Num7, true) => Command::Numbers,
        (Key::Num8, true) => Command::Bullets,
        (Key::Num9, true) => Command::Tasks,
        (Key::Q, true) => Command::Quote,
        (Key::K, true) => Command::Code,
        (Key::L, true) => Command::AlignBlock(markup_core::Align::Left),
        (Key::E, true) => Command::AlignBlock(markup_core::Align::Center),
        (Key::R, true) => Command::AlignBlock(markup_core::Align::Right),
        (Key::CloseBracket, _) => Command::Indent,
        (Key::OpenBracket, _) => Command::Outdent,
        _ => return None,
    })
}

fn link_at(ed: &Editor, at: Pos) -> Option<String> {
    let b = ed.doc.blocks.get(at.block)?;
    b.cells.get(at.cell)?.link_at(at.off).map(|(_, l)| l.url)
}

fn indent(b: &Block, base: f32) -> f32 {
    let list = b.list.map_or(0.0, |l| (l.depth as f32 + 1.0) * base * 1.7);
    b.quote as f32 * base * 1.2 + list
}

fn gap(a: &Block, b: &Block, base: f32) -> f32 {
    if let (Some(x), Some(y)) = (a.list, b.list) {
        let kind = |m: Marker| match m {
            Marker::Task(_) => 0,
            Marker::Ordered(_) => 1,
            Marker::Bullet => 2,
            Marker::Cont => 3,
        };
        let new_list = x.depth == y.depth && kind(x.marker) != kind(y.marker) && y.marker != Marker::Cont;
        return base * if x.tight && y.tight && !new_list { 0.28 } else { 0.7 };
    }
    match b.kind {
        Kind::Heading(1) => base * 1.5,
        Kind::Heading(2) => base * 1.35,
        Kind::Heading(_) => base * 1.15,
        _ => base * 0.8,
    }
}

/// Builds the text to display. With `reveal`, Markdown markers are included.
#[expect(clippy::too_many_arguments)]
fn job(
    text: &RichText,
    size: f32,
    heading: bool,
    literal: bool,
    reveal: bool,
    prefix: &str,
    view: &View,
    pictures: &HashMap<String, Vec2>,
) -> (LayoutJob, Option<Vec<usize>>, Decor) {
    let pal = &view.palette;
    let mut job = LayoutJob { break_on_newline: true, ..LayoutJob::default() };
    let mut map = Vec::new();
    let mut decor = Vec::new();
    let note = |decor: &mut Decor, s: &Style, at: usize, n: usize| {
        if (s.code || s.raw) && !literal {
            decor.push((at..at + n, true));
        }
        if s.link.is_some() {
            decor.push((at..at + n, false));
        }
    };
    let format_at = |s: &Style, scale: f32| {
        let size = size * scale;
        let bold = s.bold || heading;
        let mono = literal || s.code || s.raw;
        let face = match (mono, bold, s.italic) {
            (true, ..) => FontFamily::Monospace,
            (_, true, true) => family("page-bold-italic"),
            (_, true, false) => family("page-bold"),
            (_, false, true) => family("page-italic"),
            _ => family("page"),
        };
        let color = if s.link.is_some() {
            pal.accent
        } else if s.raw {
            pal.muted
        } else {
            pal.text
        };
        let line = Stroke::new((size / 14.0).max(1.0), color);
        TextFormat {
            font_id: FontId::new(if mono && !literal { size * 0.9 } else { size }, face),
            line_height: Some(
                size * if heading {
                    1.3
                } else if literal {
                    1.45
                } else {
                    1.6
                },
            ),
            color,
            italics: s.italic && !view.real_italic && !mono,
            strikethrough: if s.strike { line } else { Stroke::NONE },
            valign: Align::Center,
            ..TextFormat::default()
        }
    };
    let format = |s: &Style| format_at(s, 1.0);
    let marker = || TextFormat { color: pal.muted, ..format(&Style::default()) };
    if reveal && !literal {
        let mut off = 0;
        let put = |job: &mut LayoutJob, map: &mut Vec<usize>, s: &str, off: usize| {
            job.append(s, 0.0, marker());
            map.extend(s.chars().map(|_| off));
        };
        put(&mut job, &mut map, prefix, 0);
        for (i, run) in text.runs.iter().enumerate() {
            let prev = i.checked_sub(1).map(|p| text.runs[p].style.clone()).unwrap_or_default();
            let next = text.runs.get(i + 1).map(|r| r.style.clone()).unwrap_or_default();
            let s = &run.style;
            let table = [(Mark::Strike, "~~"), (Mark::Bold, "**"), (Mark::Italic, "*"), (Mark::Code, "`")];
            if s.link.is_some() && prev.link != s.link {
                put(&mut job, &mut map, "[", off);
            }
            for (mark, d) in table {
                if s.has(mark) && !prev.has(mark) {
                    put(&mut job, &mut map, d, off);
                }
            }
            job.append(&run.text, 0.0, format(s));
            let n = run.text.chars().count();
            note(&mut decor, s, map.len(), n);
            map.extend(off..off + n);
            off += n;
            for (mark, d) in table.iter().rev() {
                if s.has(*mark) && !next.has(*mark) {
                    put(&mut job, &mut map, d, off);
                }
            }
            if let Some(l) = s.link.as_ref().filter(|_| next.link != s.link) {
                put(&mut job, &mut map, &format!("]({})", l.url), off);
            }
        }
        map.push(off);
        if job.text.is_empty() {
            job.append(" ", 0.0, format(&Style::default()));
        }
        return (job, Some(map), decor);
    }
    // Pictures written inline show as a small label, and HTML tags such as <sub> are applied
    // instead of shown. The text underneath is not changed, only what is drawn.
    let mut changed = false;
    let mut open: Vec<Tag> = Vec::new();
    let mut off = 0;
    for run in &text.runs {
        let n = run.text.chars().count();
        let shown = job.text.chars().count();
        if run.style.raw && !literal {
            if let Some(tag) = html_tag(&run.text) {
                changed = true;
                match tag {
                    HtmlTag::Open(t) => open.push(t),
                    HtmlTag::Close(t) => {
                        if let Some(i) = open.iter().rposition(|x| *x == t) {
                            open.remove(i);
                        }
                    }
                    HtmlTag::Other => {}
                }
                off += n;
                continue;
            }
            if let Some(found) = markup_core::parse::inline_picture(&run.text)
                && let Some(size) = pictures.get(&found.url)
            {
                // Two invisible marks with the picture's own width between them. The marks are
                // there so that centering and wrapping count the picture as a part of the line.
                changed = true;
                let mark = TextFormat {
                    font_id: FontId::proportional(1.0),
                    color: Color32::TRANSPARENT,
                    line_height: Some(size.y),
                    valign: Align::Center,
                    ..TextFormat::default()
                };
                job.append(".", 0.0, mark.clone());
                job.append(".", size.x, mark);
                map.extend([off, off]);
                off += n;
                continue;
            }
            if let Some((label, from)) = picture_label(&run.text) {
                changed = true;
                let icon = TextFormat {
                    font_id: FontId::new(size * 1.05, family("icons")),
                    color: pal.muted,
                    ..format(&Style::default())
                };
                job.append(icons::IMAGE, 0.0, icon);
                job.append(" ", 0.0, format(&Style::default()));
                map.extend([off, off]);
                let kept = label.chars().count();
                let colored = Style { link: run.style.link.clone(), raw: true, ..Style::default() };
                let mut look = format(&colored);
                look.font_id = FontId::new(size * 0.95, family("page"));
                job.append(&label, 0.0, look);
                match from {
                    Some(start) => map.extend((0..kept).map(|i| off + start + i)),
                    None => map.extend((0..kept).map(|_| off)),
                }
                decor.push((shown..shown + 2 + kept, true));
                if run.style.link.is_some() {
                    decor.push((shown + 2..shown + 2 + kept, false));
                }
                off += n;
                continue;
            }
        }
        let mut style = run.style.clone();
        let mut scale = 1.0;
        for tag in &open {
            match tag {
                Tag::Bold => style.bold = true,
                Tag::Italic => style.italic = true,
                Tag::Code => style.code = true,
                Tag::Strike => style.strike = true,
                Tag::Small => scale = 0.8,
                Tag::Link => {
                    style.link =
                        style.link.take().or(Some(markup_core::Link { url: String::new(), title: String::new() }))
                }
            }
        }
        job.append(&run.text, 0.0, format_at(&style, scale));
        map.extend(off..off + n);
        note(&mut decor, &style, shown, n);
        off += n;
    }
    map.push(off);
    if text.is_empty() {
        // Keeps the line height of an empty block. The caret stays at offset zero.
        job.append("", 0.0, format(&Style::default()));
        job.first_row_min_height = size * if heading { 1.3 } else { 1.6 };
    }
    (job, changed.then_some(map), decor)
}

/// A look that an HTML tag gives to the text between it and its closing tag.
#[derive(Clone, Copy, PartialEq)]
enum Tag {
    Bold,
    Italic,
    Code,
    Strike,
    Small,
    Link,
}

enum HtmlTag {
    Open(Tag),
    Close(Tag),
    /// A tag that has no look of its own, such as a comment. It is simply not drawn.
    Other,
}

/// What an inline tag is, if the text is exactly one tag. Pictures are not tags in this sense.
fn html_tag(text: &str) -> Option<HtmlTag> {
    let t = text.trim();
    if !t.starts_with('<') || !t.ends_with('>') || t.contains('\n') {
        return None;
    }
    if t.starts_with("<!--") {
        return Some(HtmlTag::Other);
    }
    let inner = &t[1..t.len() - 1];
    let closing = inner.starts_with('/');
    let name =
        inner.trim_start_matches('/').split(|c: char| c.is_whitespace() || c == '/').next()?.to_ascii_lowercase();
    let tag = match name.as_str() {
        "b" | "strong" => Tag::Bold,
        "i" | "em" | "cite" | "var" => Tag::Italic,
        "code" | "kbd" | "samp" | "tt" => Tag::Code,
        "s" | "del" | "strike" => Tag::Strike,
        "sub" | "sup" | "small" => Tag::Small,
        "a" => Tag::Link,
        "img" => return None,
        n if n.chars().all(|c| c.is_ascii_alphanumeric()) && !n.is_empty() => return Some(HtmlTag::Other),
        _ => return None,
    };
    Some(if closing { HtmlTag::Close(tag) } else { HtmlTag::Open(tag) })
}

/// The words to show for a picture that sits among text, and where they start in the
/// original, if they are a part of it. The address and the markup around it are not shown.
fn picture_label(text: &str) -> Option<(String, Option<usize>)> {
    if let Some(rest) = text.strip_prefix("![")
        && let Some(end) = rest.find("](")
    {
        let alt = &rest[..end];
        return Some(if alt.is_empty() { ("picture".to_owned(), None) } else { (alt.to_owned(), Some(2)) });
    }
    if text.to_ascii_lowercase().starts_with("<img") {
        for quote in ['"', '\''] {
            let key = format!("alt={quote}");
            if let Some(at) = text.find(&key) {
                let rest = &text[at + key.len()..];
                if let Some(end) = rest.find(quote) {
                    let alt = rest[..end].trim();
                    return Some((if alt.is_empty() { "picture".to_owned() } else { alt.to_owned() }, None));
                }
            }
        }
        return Some(("picture".to_owned(), None));
    }
    None
}

/// The size a picture is drawn at when it sits among text. It is its own size, never wider than the line.
fn inline_size(natural: Vec2, zoom: f32, room: f32) -> Vec2 {
    let size = natural * zoom;
    size * (room / size.x).min(1.0)
}

/// Draws the pictures of a block into the gaps that were left for them in its text.
fn paint_inline_pictures(p: &egui::Painter, laid: &Laid, o: Pos2) {
    if laid.pictures.is_empty() {
        return;
    }
    let uv = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
    for (cell, text) in laid.cells.iter().zip(&laid.block.cells) {
        let mut off = 0;
        for run in &text.runs {
            let n = run.text.chars().count();
            if run.style.raw
                && let Some(found) = markup_core::parse::inline_picture(&run.text)
                && let Some((id, size)) = laid.pictures.get(&found.url)
            {
                // The second mark sits just after the gap.
                let after = cell.galley.pos_from_cursor(CCursor::new(cell.to_display(off)));
                let min = o + cell.rect.min.to_vec2() + vec2(after.min.x - size.x, after.center().y - size.y / 2.0);
                p.image(*id, Rect::from_min_size(min, *size), uv, Color32::WHITE);
            }
            off += n;
        }
    }
}

/// Whether this block starts an alert whose title can be drawn above it.
fn has_title(b: &Block) -> bool {
    b.alert_kind().is_some() && matches!(b.kind, Kind::Paragraph | Kind::Heading(_))
}

fn alert_color(kind: markup_core::AlertKind, pal: &Palette) -> Color32 {
    use markup_core::AlertKind::*;
    let dark = pal.page.r() < 128;
    let c = Color32::from_rgb;
    match (kind, dark) {
        (Note, false) => c(9, 105, 218),
        (Note, true) => c(88, 166, 255),
        (Tip, false) => c(26, 127, 55),
        (Tip, true) => c(63, 185, 80),
        (Important, false) => c(130, 80, 223),
        (Important, true) => c(171, 125, 248),
        (Warning, false) => c(154, 103, 0),
        (Warning, true) => c(210, 153, 34),
        (Caution, false) => c(207, 34, 46),
        (Caution, true) => c(248, 81, 73),
    }
}

fn alert_icon(kind: markup_core::AlertKind) -> &'static str {
    use markup_core::AlertKind::*;
    match kind {
        Note => icons::TOUR,
        Tip => icons::TIP,
        Important => icons::ALERT_IMPORTANT,
        Warning => icons::ALERT_WARNING,
        Caution => icons::ALERT_CAUTION,
    }
}

/// The alert that a block at one level of quoting belongs to, if any.
fn alert_for(laid: &[Laid], i: usize, level: u8) -> Option<markup_core::AlertKind> {
    for j in (0..=i).rev() {
        let b = &laid[j].block;
        if b.quote < level {
            return None;
        }
        if b.quote == level
            && let Some(kind) = b.alert_kind()
        {
            return Some(kind);
        }
    }
    None
}

impl Cell {
    fn to_display(&self, off: usize) -> usize {
        match &self.map {
            // A model offset that is hidden, such as inside an address, goes to the next shown one.
            Some(m) => {
                m.iter().rposition(|&x| x == off).unwrap_or_else(|| m.partition_point(|&x| x < off).min(m.len() - 1))
            }
            None => off,
        }
    }

    fn to_model(&self, shown: usize) -> usize {
        match &self.map {
            Some(m) => m.get(shown).or(m.last()).copied().unwrap_or(0),
            None => shown,
        }
    }

    fn caret(&self, off: usize) -> Rect {
        self.galley.pos_from_cursor(CCursor::new(self.to_display(off)))
    }

    fn hit(&self, local: Vec2) -> usize {
        self.to_model(self.galley.cursor_from_pos(local).index.0)
    }
}

struct Layout<'a> {
    laid: &'a [Laid],
    placed: &'a [Placed],
    origin: Pos2,
}

impl Layout<'_> {
    fn cell_origin(&self, block: usize, cell: usize) -> Pos2 {
        let at = &self.placed[block];
        self.origin + vec2(at.left, at.top) + self.laid[block].cells[cell].rect.min.to_vec2()
    }

    fn block_at(&self, p: Pos2) -> Option<usize> {
        self.placed.iter().position(|at| {
            let y = p.y - self.origin.y;
            y >= at.top && y <= at.top + at.height
        })
    }

    fn hit(&self, p: Pos2) -> Pos {
        let y = p.y - self.origin.y;
        let distance = |at: &Placed| (at.top - y).max(y - at.top - at.height).max(0.0);
        let mut block = 0;
        let mut best = f32::INFINITY;
        for (i, at) in self.placed.iter().enumerate() {
            let d = distance(at);
            if d < best {
                best = d;
                block = i;
            }
        }
        let o = self.origin + vec2(self.placed[block].left, self.placed[block].top);
        let cells = &self.laid[block].cells;
        let local = (p - o).to_pos2();
        let mut cell = 0;
        let mut near = f32::INFINITY;
        for (i, c) in cells.iter().enumerate() {
            let d = c.rect.distance_sq_to_pos(local);
            if d < near {
                near = d;
                cell = i;
            }
        }
        if self.laid[block].block.is_void() {
            return Pos::new(block, 0, 0);
        }
        Pos::new(block, cell, cells[cell].hit(local - cells[cell].rect.min))
    }

    fn checkbox_at(&self, ed: &Editor, p: Pos2, base: f32) -> Option<usize> {
        let block = self.block_at(p)?;
        let l = ed.doc.blocks.get(block)?.list?;
        let at = &self.placed[block];
        let x = p.x - self.origin.x;
        let y = p.y - self.origin.y - at.top;
        let hit = x >= at.left - base * 1.7 && x < at.left - base * 0.1 && y < base * 1.7;
        (matches!(l.marker, Marker::Task(_)) && hit).then_some(block)
    }

    fn caret(&self, pos: Pos) -> Rect {
        let Some(laid) = self.laid.get(pos.block) else { return Rect::from_min_size(self.origin, vec2(1.0, 16.0)) };
        let cell = pos.cell.min(laid.cells.len() - 1);
        let o = self.cell_origin(pos.block, cell);
        laid.cells[cell].caret(pos.off).translate(o.to_vec2())
    }

    fn line_edge(&self, pos: Pos, end: bool) -> Pos {
        let Some(cell) = self.laid.get(pos.block).and_then(|l| l.cells.get(pos.cell)) else { return pos };
        let c = CCursor::new(cell.to_display(pos.off));
        let c = if end { cell.galley.cursor_end_of_row(&c) } else { cell.galley.cursor_begin_of_row(&c) };
        Pos { off: cell.to_model(c.index.0), ..pos }
    }

    fn vertical(&self, pos: Pos, x: f32, down: bool) -> Pos {
        let Some(laid) = self.laid.get(pos.block) else { return pos };
        let Some(cell) = laid.cells.get(pos.cell) else { return pos };
        let g = &cell.galley;
        let row = g.layout_from_cursor(CCursor::new(cell.to_display(pos.off))).row;
        let local_x = x - self.cell_origin(pos.block, pos.cell).x;
        let at_row = |cell: &Cell, row: usize, lx: f32| {
            let y = cell.galley.rows.get(row).map_or(0.0, |r| r.rect().center().y);
            cell.hit(vec2(lx, y))
        };
        if !laid.block.is_void() {
            let next = if down { Some(row + 1).filter(|r| *r < g.rows.len()) } else { row.checked_sub(1) };
            if let Some(r) = next {
                return Pos { off: at_row(cell, r, local_x), ..pos };
            }
        }
        let cols = laid.block.columns();
        let in_table =
            if down { Some(pos.cell + cols).filter(|c| *c < laid.cells.len()) } else { pos.cell.checked_sub(cols) };
        let (block, target) = match in_table {
            Some(c) => (pos.block, c),
            None => {
                let next = if down { Some(pos.block + 1) } else { pos.block.checked_sub(1) };
                let Some(b) = next.filter(|b| *b < self.laid.len()) else { return pos };
                let n = self.laid[b].cells.len();
                let cols = self.laid[b].block.columns();
                let row_start = if down { 0 } else { n - cols.min(n) };
                let pick = (row_start..(row_start + cols).min(n)).min_by(|a, c| {
                    let d = |i: usize| {
                        let left = self.cell_origin(b, i).x;
                        (left - x).max(x - left - self.laid[b].cells[i].rect.width()).max(0.0)
                    };
                    d(*a).total_cmp(&d(*c))
                });
                (b, pick.unwrap_or(0))
            }
        };
        if self.laid[block].block.is_void() {
            return Pos::new(block, 0, 0);
        }
        let cell = &self.laid[block].cells[target];
        let row = if down { 0 } else { cell.galley.rows.len().saturating_sub(1) };
        Pos::new(block, target, at_row(cell, row, x - self.cell_origin(block, target).x))
    }
}

fn paint_range(p: &egui::Painter, cell: &Cell, o: Pos2, range: Range<usize>, color: Color32, pad: bool) {
    let (from, to) = (cell.to_display(range.start), cell.to_display(range.end));
    let mut at = 0;
    let count = cell.galley.rows.len();
    for (i, row) in cell.galley.rows.iter().enumerate() {
        let n = row.char_count_including_newline().0;
        let shown = row.char_count_excluding_newline().0;
        let a = from.clamp(at, at + n) - at;
        let b = to.clamp(at, at + n) - at;
        let touches = from <= at + shown && to >= at;
        if a < b || (pad && touches && shown == 0 && from <= at && to >= at) {
            let x0 = row.x_offset(a.min(shown).into());
            let mut x1 = row.x_offset(b.min(shown).into());
            if pad && (b > shown || (i + 1 < count && to > at + n) || x1 <= x0) {
                x1 = x1.max(x0) + 5.0;
            }
            let r = row.rect();
            let min = o + cell.rect.min.to_vec2() + vec2(row.pos.x + x0, r.top());
            p.rect_filled(Rect::from_min_size(min, vec2(x1 - x0, r.height())), 0.0, color);
        }
        at += n;
    }
}

/// Backgrounds of inline code and underlines of links, placed against the text itself
/// because the rows are taller than the glyphs.
fn paint_decor(p: &egui::Painter, cell: &Cell, o: Pos2, range: &Range<usize>, code: bool, pal: &Palette) {
    let mut at = 0;
    for row in &cell.galley.rows {
        let n = row.char_count_including_newline().0;
        let shown = row.char_count_excluding_newline().0;
        let a = range.start.clamp(at, at + shown) - at;
        let b = range.end.clamp(at, at + shown) - at;
        at += n;
        if a >= b {
            continue;
        }
        let min = o + cell.rect.min.to_vec2() + row.pos.to_vec2();
        let (x0, x1) = (min.x + row.x_offset(a.into()), min.x + row.x_offset(b.into()));
        let h = row.height();
        let mid = min.y + h / 2.0;
        if code {
            let r = Rect::from_min_max(pos2(x0 - 2.0, mid - h * 0.4), pos2(x1 + 2.0, mid + h * 0.4));
            p.rect_filled(r, 3.0, pal.code_bg);
        } else {
            p.hline(x0..=x1, mid + h * 0.3, Stroke::new((h / 24.0).max(1.0), pal.accent));
        }
    }
}

fn paint_block(p: &egui::Painter, laid: &Laid, o: Pos2, width: f32, base: f32, view: &View) {
    let pal = &view.palette;
    let rect = Rect::from_min_size(o, laid.size);
    match &laid.block.kind {
        Kind::Heading(n @ (1 | 2)) => {
            let y = rect.bottom();
            p.hline(o.x..=o.x + width, y, Stroke::new(if *n == 1 { 1.5 } else { 1.0 }, pal.line));
        }
        Kind::Code { lang } => {
            p.rect(rect, 5.0, pal.code_bg, Stroke::new(1.0, pal.line), StrokeKind::Inside);
            if !lang.is_empty() {
                let at = rect.right_top() + vec2(-base * 0.7, base * 0.45);
                p.text(at, egui::Align2::RIGHT_TOP, lang, FontId::proportional(base * 0.72), pal.muted);
            }
        }
        Kind::Raw => {
            p.rect(rect, 5.0, pal.code_bg.gamma_multiply(0.6), Stroke::new(1.0, pal.line), StrokeKind::Inside);
        }
        Kind::Table { aligns } => {
            let cols = aligns.len().max(1);
            let stroke = Stroke::new(1.0, pal.line);
            let pad = vec2(base * 0.7, base * 0.4);
            let rows = laid.cells.len() / cols;
            let top = |r: usize| laid.cells[r * cols].rect.top() - pad.y;
            let head_h = if rows > 1 { top(1) } else { laid.size.y };
            p.rect_filled(Rect::from_min_size(o, vec2(laid.size.x, head_h)), 0.0, pal.code_bg);
            for r in 1..rows {
                p.hline(rect.x_range(), o.y + top(r), stroke);
            }
            for x in &laid.edges {
                p.vline(o.x + x, rect.y_range(), stroke);
            }
            p.rect_stroke(rect, 0.0, stroke, StrokeKind::Inside);
        }
        _ => {}
    }
}

#[expect(clippy::too_many_arguments)]
fn paint_marker(p: &egui::Painter, ed: &Editor, i: usize, laid: &Laid, o: Pos2, left: f32, base: f32, pal: &Palette) {
    let Some(l) = laid.block.list else { return };
    let row = laid.cells[0].galley.rows.first().map_or(base * 1.6, |r| r.height());
    let mid = o.y + row / 2.0;
    let x = o.x + left - base * 0.85;
    match l.marker {
        Marker::Bullet => {
            let c = pos2(x, mid);
            let r = base * 0.17;
            match l.depth % 3 {
                0 => p.circle_filled(c, r, pal.text),
                1 => p.circle_stroke(c, r, Stroke::new(1.2, pal.text)),
                _ => p.rect_filled(Rect::from_center_size(c, Vec2::splat(r * 1.9)), 0.0, pal.text),
            };
        }
        Marker::Ordered(_) => {
            let at = pos2(o.x + left - base * 0.45, mid);
            let text = format!("{}.", ed.doc.ordinal(i));
            p.text(at, egui::Align2::RIGHT_CENTER, text, FontId::new(base, family("page")), pal.text);
        }
        Marker::Task(done) => {
            let icon = if done { icons::CHECKED } else { icons::UNCHECKED };
            let color = if done { pal.accent } else { pal.muted };
            p.text(pos2(x, mid), egui::Align2::CENTER_CENTER, icon, FontId::new(base * 1.2, family("icons")), color);
        }
        Marker::Cont => {}
    }
}

fn paint_quote(p: &egui::Painter, layout: &Layout, laid: &[Laid], i: usize, x: f32, base: f32, pal: &Palette) {
    let b = &laid[i].block;
    let at = &layout.placed[i];
    for level in 0..b.quote {
        // Bars run on through the gap to the next quoted block.
        let next = laid.get(i + 1).is_some_and(|n| n.block.quote > level);
        let end = if next { layout.placed[i + 1].top } else { at.top + at.height };
        let left = x + level as f32 * base * 1.2;
        let top = layout.origin.y + at.top;
        let r = Rect::from_min_max(pos2(left, top), pos2(left + base * 0.22, layout.origin.y + end));
        let color = alert_for(laid, i, level + 1).map_or(pal.line, |kind| alert_color(kind, pal));
        p.rect_filled(r, 1.0, color);
    }
}

#[cfg(test)]
impl Surface {
    /// Where a caret was last drawn on screen.
    pub fn caret_of(&self, pos: Pos) -> Rect {
        self.carets.get(&(pos.block, pos.off)).copied().unwrap_or(Rect::NOTHING)
    }

    /// The size of the table that was laid out, if there is one.
    pub fn table_size(&self) -> Option<Vec2> {
        self.cache.values().find(|l| matches!(l.block.kind, Kind::Table { .. })).map(|l| l.size)
    }

    /// How many pictures are drawn among text in the layouts that are kept.
    pub fn inline_pictures(&self) -> usize {
        self.cache.values().map(|l| l.pictures.len()).sum()
    }

    pub fn picture_loaded(&self, path: &Path) -> bool {
        matches!(self.pictures.get(path), Some(Picture::Ready { .. }))
    }

    pub fn galleys(&self) -> Vec<Arc<Galley>> {
        self.cache.values().flat_map(|l| &l.cells).map(|c| c.galley.clone()).collect()
    }
}
