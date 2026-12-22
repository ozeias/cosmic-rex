//! One widget that draws every visible pane of a Rex window.
//!
//! Text goes through iced's glyph atlas as one shaped `cosmic_text::Buffer` per row, cached by a
//! hash of the row's content: an idle pane shapes nothing, and typing reshapes one row.
use cosmic::{
    Renderer, Theme,
    iced::{
        Background, Border, Color, Event, Length, Point, Rectangle, Size, Vector,
        advanced::{
            Clipboard, Layout, Shell, Widget,
            graphics::text::{Raw, Renderer as _, cosmic_text as ct, font_system},
            layout, renderer, svg,
            renderer::Renderer as _,
            widget::{Tree, tree},
        },
        clipboard::dnd::{DndEvent, DndSurface, OfferEvent},
        keyboard, mouse,
    },
};
use rex_backend::{
    Button, CellRef, CursorShape, Frame, Key, KeyAction, Link, Mouse, PaneGrid, PaneLink, PaneView, Pointer, Select, Size as Owner,
    Underline,
};
use std::{
    cell::RefCell,
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
    sync::Arc,
    time::{Duration, Instant},
};

use crate::{
    contrast, copy, find, keys,
    look::{Fill, Headers, PaneLook, SelectionColor, TermLook},
    sprite::{Seg, Shape, Sprite},
};

const HEADER: f32 = 34.0;
/// Narrowest copy-mode badge: room for a letter inside its padding. Narrower, none is drawn.
const BADGE_MIN: f32 = 24.0;
const GAP: f32 = 12.0;
const COMPACT_GAP: f32 = 1.0;
/// Top band height and show/hide delays for On hover headers (matching rex-rune `pane_header.rs`).
const REVEAL: f32 = 36.0;
const REVEAL_AFTER: Duration = Duration::from_millis(90);
const HIDE_AFTER: Duration = Duration::from_millis(220);
/// One header button, and the order they sit in.
const BUTTON: f32 = 26.0;
/// Header title font size.
const TITLE: f32 = 14.0;
const BUTTONS: [Shortcut; 4] = [Shortcut::SplitRight, Shortcut::SplitDown, Shortcut::Zoom, Shortcut::ClosePane];
/// Floating Restore and Close pill shown on a zoomed pane without a header.
const PILL: [Shortcut; 2] = [Shortcut::Zoom, Shortcut::ClosePane];
const PILL_PAD: f32 = 3.0;
const PILL_MARGIN: f32 = 8.0;
const ZOOMED: &str = "Zoomed";
pub const SHINE: Duration = Duration::from_millis(450);
/// How long a pane may be down before it is drawn as paused. Panes coming into view, as when a
/// tab closes and the next one shows, connect within this, and so never flash as paused.
const PAUSE_GRACE: Duration = Duration::from_millis(1200);
/// Presses closer together than this, on the same cell, count as a double or triple click.
const MULTI_CLICK: Duration = Duration::from_millis(400);
/// Hover delay before showing a link's "Ctrl+click to open" tooltip.
const LINK_TIP_AFTER: Duration = Duration::from_millis(500);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Metrics {
    pub size: f32,
    pub cell: Size,
    /// Screen pixels per layout pixel: 1.5 on a 1440p 24-inch screen.
    pub scale: f32,
    /// Line thickness for drawn sprites in whole screen pixels (from font underline thickness).
    pub line: f32,
    /// Target height for fitted single-cell Nerd Font icons.
    pub icon: f32,
    /// Letter spacing in em to match configured character spacing.
    pub letter: f32,
    pub term: TermLook,
    /// Variable font `wght` axis range, if available.
    pub weights: Option<(u16, u16)>,
}

impl Metrics {
    /// Cell size in whole pixels, matching how pane sizes are sent to the server.
    pub fn cell_px(&self) -> (u16, u16) {
        (self.cell.width.round() as u16, self.cell.height.round() as u16)
    }

    /// The nearest size to `wanted` whose advance is a whole number of screen pixels at
    /// `scale`, so glyphs, backgrounds and underlines stay on the screen's own pixel grid
    /// however long the row is. A half-pixel advance would blur every other glyph. With a
    /// character spacing the size stays and letter spacing takes up what rounding leaves.
    pub fn measure(wanted: f32, scale: f32, term: TermLook) -> Self {
        let scale = if scale.is_finite() && scale > 0.0 { scale } else { 1.0 };
        let mut fonts = font_system().write().expect("font system");
        let face = face(fonts.raw(), wanted);
        let extra = term.spacing_px(face.advance);
        let width = ((face.advance + extra) * scale).round().max(1.0) / scale;
        let (size, letter) = if extra == 0.0 { (wanted * width / face.advance, 0.0) } else { (wanted, (width - face.advance) / wanted) };
        let grow = size / wanted;
        // Start from the font's natural line height (matching Ghostty and Rex on macOS), then apply the setting.
        let row = face.height * (1.0 + f32::from(term.line_height) / 100.0);
        Self {
            size,
            cell: Size::new(width, (row * scale).round().max(1.0) / scale),
            scale,
            // Round up underline thickness (matching Ghostty, with epsilon to avoid float noise).
            line: (face.underline * grow * scale - 1e-3).ceil().max(1.0),
            icon: face.icon * grow,
            letter,
            term,
            weights: face.weights,
        }
    }

    /// These metrics, or smaller ones that show all of a `cols` × `rows` grid in a pane of
    /// `space`: a pane another device sized is drawn whole rather than cut off, and nothing is
    /// resized. Never below 70% of the usual size, which stays readable; past that the grid is
    /// cut off as before, keeping the rows around the cursor.
    pub fn fit(&self, cols: u16, rows: u16, space: Size) -> Self {
        let (w, h) = (space.width, space.height);
        let fits = |m: &Self| f32::from(cols) * m.cell.width <= w && f32::from(rows) * m.cell.height <= h;
        if fits(self) || cols == 0 || rows == 0 {
            return *self;
        }
        let ratio = (w / (f32::from(cols) * self.cell.width)).min(h / (f32::from(rows) * self.cell.height));
        let floor = (self.size * 0.7).max(6.0);
        let mut wanted = (self.size * ratio).max(floor);
        loop {
            let m = Self::measure(wanted, self.scale, self.term);
            if fits(&m) || wanted <= floor {
                return m;
            }
            wanted = (wanted - 0.25).max(floor);
        }
    }

    /// The nearest edge between screen pixels.
    pub fn snap(&self, v: f32) -> f32 {
        (v * self.scale).round() / self.scale
    }

    /// Columns and rows of a pane this size, inside `inset`.
    fn grid(&self, pane: Size, inset: Inset) -> (u16, u16) {
        let n = |space: f32, cell: f32| (space / cell).floor().clamp(1.0, 2000.0) as u16;
        (n(pane.width - 2.0 * inset.x, self.cell.width), n(pane.height - inset.top - inset.bottom, self.cell.height))
    }
}

struct Face {
    advance: f32,
    /// Natural line height from font metrics (ascent, descent, and line gap).
    height: f32,
    underline: f32,
    /// Ghostty single-cell icon height: `(2 * cap_height + line_height) / 3`.
    icon: f32,
    weights: Option<(u16, u16)>,
}

fn face(fonts: &mut ct::FontSystem, size: f32) -> Face {
    use ct::skrifa::{
        FontRef, MetadataProvider,
        instance::{LocationRef, Size},
    };
    let mut buffer = ct::Buffer::new(fonts, ct::Metrics::new(size, size * 1.3));
    buffer.set_text("M", &attrs(), ct::Shaping::Basic, None);
    buffer.shape_until_scroll(fonts, false);
    let glyph = buffer.layout_runs().next().and_then(|run| run.glyphs.first().cloned());
    let advance = glyph.as_ref().map(|g| g.w).filter(|w| *w > 0.0).unwrap_or(size * 0.6);
    let font = glyph.and_then(|g| {
        let index = fonts.db().face(g.font_id)?.index;
        Some((fonts.get_font(g.font_id, ct::Weight::NORMAL)?, index))
    });
    let font = font.as_ref().and_then(|(font, index)| FontRef::from_index(font.data(), *index).ok());
    let weights = font.as_ref().and_then(|f| {
        let axis = f.axes().iter().find(|a| a.tag() == ct::skrifa::Tag::new(b"wght"))?;
        let (least, most) = (axis.min_value().round().max(1.0) as u16, axis.max_value().round().min(1000.0) as u16);
        (least < most).then_some((least, most))
    });
    let metrics = font.map(|f| f.metrics(Size::unscaled(), LocationRef::default()));
    let Some(m) = metrics.filter(|m| m.units_per_em > 0 && m.ascent > 0.0) else {
        return Face { advance, height: size * 1.2, underline: size * 0.08, icon: size * 0.85, weights };
    };
    let px = size / f32::from(m.units_per_em);
    // Match Ghostty fallback: 75% of ascent when cap height is missing.
    let cap = m.cap_height.filter(|c| *c > 0.0).unwrap_or(0.75 * m.ascent);
    let height = m.ascent - m.descent + m.leading;
    // Fallback underline: 15% of x-height (or 75% of cap height).
    let fallback = 0.15 * m.x_height.filter(|x| *x > 0.0).unwrap_or(0.75 * cap);
    let underline = m.underline.map(|u| u.thickness).filter(|t| *t > 0.0).unwrap_or(fallback);
    Face { advance, height: height * px, underline: underline * px, icon: (2.0 * cap + height) / 3.0 * px, weights }
}

/// Nerd Fonts' icons, which prompts and status lines use and few installed fonts have. Each is
/// shaped as its own piece at its own column (see `on_grid`), so its width never moves the text
/// after it, and fitted to its cell (see `fit_icon`).
static SYMBOLS: &[u8] = include_bytes!("../fonts/SymbolsNerdFontMono-Regular.ttf");

const SYMBOLS_FAMILY: &str = "Symbols Nerd Font Mono";

/// Nerd Fonts' icons all sit in Unicode's private use areas. Other installed fonts put their
/// own glyphs there too (OpenSymbol has a few), so icons ask for the bundled font by name
/// rather than taking whichever font fallback finds first.
fn is_icon(text: &str) -> bool {
    text.chars().next().is_some_and(|c| matches!(c, '\u{e000}'..='\u{f8ff}' | '\u{f0000}'..='\u{ffffd}'))
}

/// Glyph bounding box in font units (y-up origin), plus units per em.
#[derive(Clone, Copy, Debug, PartialEq)]
struct GlyphBox {
    left: f32,
    top: f32,
    width: f32,
    height: f32,
    em: f32,
}

/// Shapes `text` alone with `a` scaled so `b` fits inside `limit`, returning the buffer and
/// offset that centers it in `area`.
fn fit(fonts: &mut ct::FontSystem, text: &str, a: &ct::Attrs, b: GlyphBox, limit: Size, area: Size) -> Option<(ct::Buffer, Vector)> {
    if b.width <= 0.0 || b.height <= 0.0 || b.em <= 0.0 {
        return None;
    }
    let size = (limit.width / b.width).min(limit.height / b.height) * b.em;
    let mut buffer = ct::Buffer::new(fonts, ct::Metrics::new(size, area.height));
    buffer.set_wrap(ct::Wrap::None);
    buffer.set_text(text, a, ct::Shaping::Advanced, None);
    buffer.shape_until_scroll(fonts, false);
    let run = buffer.layout_runs().next()?;
    let g = run.glyphs.first()?;
    let k = size / b.em;
    let left = g.x + size * g.x_offset + b.left * k;
    let top = run.line_y + g.y - size * g.y_offset - b.top * k;
    let nudge = Vector::new((area.width - b.width * k) / 2.0 - left, (area.height - b.height * k) / 2.0 - top);
    Some((buffer, nudge))
}

/// A bundled Nerd Font icon, fitted inside one cell.
fn fit_icon(fonts: &mut ct::FontSystem, text: &str, m: Metrics, color: ct::Color) -> Option<(ct::Buffer, Vector)> {
    use ct::skrifa::{
        FontRef, MetadataProvider,
        instance::{LocationRef, Size as Scale},
    };
    let font = FontRef::new(SYMBOLS).ok()?;
    let glyph = font.charmap().map(text.chars().next()?)?;
    let b = font.glyph_metrics(Scale::unscaled(), LocationRef::default()).bounds(glyph)?;
    let em = f32::from(font.metrics(Scale::unscaled(), LocationRef::default()).units_per_em);
    let b = GlyphBox { left: b.x_min, top: b.y_max, width: b.x_max - b.x_min, height: b.y_max - b.y_min, em };
    let a = attrs().family(ct::Family::Name(SYMBOLS_FAMILY)).color(color);
    fit(fonts, text, &a, b, Size::new(m.cell.width, m.icon), m.cell)
}

/// Shapes an emoji using the detected color emoji font, fitted inside `cells` (2 for wide emoji),
/// matching Ghostty. Returns `None` if no color emoji font is installed so font fallback handles it.
fn fit_emoji(fonts: &mut ct::FontSystem, text: &str, m: Metrics, color: ct::Color, cells: f32) -> Option<(ct::Buffer, Vector)> {
    let (family, b) = EMOJI.get()?.as_ref()?;
    let area = Size::new(m.cell.width * cells, m.cell.height);
    fit(fonts, text, &attrs().family(ct::Family::Name(family)).color(color), *b, area, area)
}

/// Cached color emoji font family and glyph box, discovered once by [`load_fonts`].
static EMOJI: std::sync::OnceLock<Option<(String, GlyphBox)>> = std::sync::OnceLock::new();

/// Whether a cell should render as emoji (matching Ghostty): U+FE0F forces emoji, U+FE0E forces
/// text, and otherwise the first character's default presentation decides.
fn is_emoji(text: &str) -> bool {
    use unicode_properties::{EmojiStatus as S, UnicodeEmoji};
    let Some(first) = text.chars().next().filter(|c| c.is_emoji_char()) else { return false };
    let presents = matches!(
        first.emoji_status(),
        S::EmojiPresentation
            | S::EmojiPresentationAndModifierBase
            | S::EmojiPresentationAndEmojiComponent
            | S::EmojiPresentationAndModifierAndEmojiComponent
    );
    !text.contains('\u{fe0e}') && (presents || text.contains('\u{fe0f}'))
}

/// Finds an installed color emoji font (preferring Noto Color Emoji) and measures its 😀 glyph box.
/// Without this, monospace fallbacks like Adwaita Mono draw monochrome emoji first.
fn emoji_font(db: &ct::fontdb::Database) -> Option<(String, GlyphBox)> {
    use ct::skrifa::{
        FontRef, MetadataProvider, Tag,
        instance::{LocationRef, Size as Scale},
    };
    let measure = |data: &[u8], index: u32| {
        let font = FontRef::from_index(data, index).ok()?;
        let color = [b"CBDT", b"COLR", b"sbix"].iter().any(|t| font.table_data(Tag::new(t)).is_some());
        let glyph = font.charmap().map('\u{1f600}').filter(|_| color)?;
        let m = font.metrics(Scale::unscaled(), LocationRef::default());
        let width = font.glyph_metrics(Scale::unscaled(), LocationRef::default()).advance_width(glyph)?;
        Some(GlyphBox { left: 0.0, top: m.ascent, width, height: m.ascent - m.descent, em: f32::from(m.units_per_em) })
    };
    let mut found: Vec<(String, GlyphBox)> = db
        .faces()
        .filter_map(|f| {
            let name = f.families.first()?.0.clone();
            // Skip non-emoji families so startup does not parse every installed font.
            if !name.to_lowercase().contains("emoji") {
                return None;
            }
            let b = db.with_face_data(f.id, measure).flatten()?;
            Some((name, b))
        })
        .collect();
    found.sort_by(|a, b| (a.0 != "Noto Color Emoji", &a.0).cmp(&(b.0 != "Noto Color Emoji", &b.0)));
    found.into_iter().next()
}

/// Loads bundled fonts and locates the color emoji font. Call once before measuring text.
pub fn load_fonts() {
    let mut fonts = font_system().write().expect("font system");
    fonts.load_font(std::borrow::Cow::Borrowed(SYMBOLS));
    EMOJI.get_or_init(|| emoji_font(fonts.raw().db()));
}

/// Default monospace font family reported by the text engine.
pub fn engine_font() -> String {
    let mut fonts = font_system().write().expect("font system");
    fonts.raw().db().family_name(&ct::Family::Monospace).to_owned()
}

pub fn installed(family: &str) -> bool {
    let mut fonts = font_system().write().expect("font system");
    fonts.raw().db().faces().any(|f| f.families.iter().any(|(name, _)| name == family))
}

/// Set the active monospace font family for terminal rendering. Call `Cache::reset()` afterwards.
pub fn use_font(family: &str) {
    font_system().write().expect("font system").raw().db_mut().set_monospace_family(family);
}

/// Installed font family names, optionally including non-monospace fonts.
pub fn families(all: bool) -> Vec<String> {
    let mut fonts = font_system().write().expect("font system");
    let faces = fonts.raw().db().faces().map(|f| (f.families.first().map_or("", |(name, _)| name.as_str()), f.monospaced));
    family_names(faces, all)
}

/// Deduplicated, sorted family names, excluding the bundled icon font.
fn family_names<'a>(faces: impl Iterator<Item = (&'a str, bool)>, all: bool) -> Vec<String> {
    let mut names: Vec<String> = faces
        .filter(|(name, monospaced)| (all || *monospaced) && !name.trim().is_empty() && *name != SYMBOLS_FAMILY)
        .map(|(name, _)| name.to_owned())
        .collect();
    names.sort_by_cached_key(|name| (name.to_lowercase(), name.clone()));
    names.dedup();
    names
}

fn attrs() -> ct::Attrs<'static> {
    ct::Attrs::new().family(ct::Family::Monospace)
}

/// Terminal text as Settings → Terminal sets it: its face, spacing and ligatures.
fn text_attrs(m: &Metrics) -> ct::Attrs<'static> {
    let mut a = attrs();
    if m.letter != 0.0 {
        a = a.letter_spacing(m.letter);
    }
    if !m.term.ligatures_on() {
        let mut off = ct::FontFeatures::new();
        off.disable(ct::FeatureTag::STANDARD_LIGATURES)
            .disable(ct::FeatureTag::CONTEXTUAL_ALTERNATES)
            .disable(ct::FeatureTag::DISCRETIONARY_LIGATURES);
        a = a.font_features(off);
    }
    styled(a, m, false, false)
}

/// Apply configured font style, cell bold/italic, and variable font weight.
/// Fixed-weight fonts stay at normal weight so setting e.g. 600 does not jump to bold.
fn styled(mut a: ct::Attrs<'static>, m: &Metrics, bold: bool, italic: bool) -> ct::Attrs<'static> {
    use crate::look::{BoldItalic as B, FontStyle as F};
    let term = m.term;
    let draws = |b| matches!((term.bold_italic, b), (B::Both, _) | (B::BoldOnly, true) | (B::ItalicOnly, false));
    if matches!(term.style, F::Bold | F::BoldItalic) || (bold && draws(true)) {
        a = a.weight(ct::Weight::BOLD);
    } else if let Some((least, most)) = m.weights {
        a = a.weight(ct::Weight(term.weight.0.clamp(least, most)));
    }
    if matches!(term.style, F::Italic | F::BoldItalic) || (italic && draws(false)) {
        a = a.style(ct::Style::Italic);
    }
    a
}

struct Row {
    hash: u64,
    shaped: Shaped,
}

struct Piece {
    x: usize,
    nudge: Vector,
    buffer: Arc<ct::Buffer>,
}

#[derive(Clone)]
struct Shaped {
    pieces: Arc<[Piece]>,
    sprites: Arc<[(usize, char, u32, bool)]>,
}

type SpriteKey = (char, u32, u32, u32);

/// Base size and scale, grid columns and rows, pane width and height.
type FitKey = (u32, u16, u16, u32, u32);

/// Shaped rows per pane, owned by the app so they outlive a view.
#[derive(Default)]
pub struct Cache {
    panes: RefCell<HashMap<String, Vec<Row>>>,
    /// Guessed text being drawn; the renderer only keeps weak references.
    guesses: RefCell<HashMap<String, (String, Arc<ct::Buffer>)>>,
    pub shaped: std::cell::Cell<u64>,
    /// Fitted metrics by base size, grid and pane size: measuring shapes text.
    fits: RefCell<HashMap<FitKey, Metrics>>,
    /// The minimum contrast ratio text is drawn at; 1 draws colours as sent.
    contrast: std::cell::Cell<f32>,
    sprites: RefCell<HashMap<SpriteKey, Arc<[Shape]>>>,
    marks: std::cell::Cell<Marks>,
    look: std::cell::Cell<PaneLook>,
    /// Tab icon count and color mode (pane headers show an icon unless count is 0).
    icons: std::cell::Cell<(u8, crate::look::IconColor)>,
}

/// Optional theme overrides for selection and solid block cursor text (`0xRRGGBB`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Marks {
    pub selection: Option<u32>,
    pub selection_text: Option<u32>,
    /// Enables a solid block cursor using this foreground color.
    pub cursor_text: Option<u32>,
    /// App surface color that matching-polarity pane backgrounds blend into.
    pub surface: Option<u32>,
}

impl Cache {
    /// Rows reshape at their next draw, since their hash takes the ratio in.
    pub fn set_contrast(&self, ratio: f32) {
        self.contrast.set(ratio);
    }

    pub fn set_marks(&self, marks: Marks) {
        self.marks.set(marks);
    }

    pub fn set_look(&self, look: PaneLook) {
        self.look.set(look);
    }

    pub fn set_icons(&self, count: u8, color: crate::look::IconColor) {
        self.icons.set((count, color));
    }

    /// Clear cached shaped text and metrics (call after changing the font).
    pub fn reset(&self) {
        self.panes.borrow_mut().clear();
        self.guesses.borrow_mut().clear();
        self.fits.borrow_mut().clear();
        self.sprites.borrow_mut().clear();
    }

    fn sprite(&self, c: char, w: f32, h: f32, line: f32) -> Arc<[Shape]> {
        let mut sprites = self.sprites.borrow_mut();
        if sprites.len() > 4096 {
            sprites.clear();
        }
        let key = (c, w as u32, h as u32, line as u32);
        let make = || Sprite::of(c).map_or_else(Vec::new, |s| s.shapes(w, h, line)).into();
        sprites.entry(key).or_insert_with(make).clone()
    }

    pub fn retain(&self, keep: impl Fn(&str) -> bool) {
        self.panes.borrow_mut().retain(|block, _| keep(block));
        self.guesses.borrow_mut().retain(|block, _| keep(block));
    }

    fn fit(&self, m: Metrics, cols: u16, rows: u16, space: Size) -> Metrics {
        let key = (m.size.to_bits() ^ m.scale.to_bits().rotate_left(16), cols, rows, space.width as u32, space.height as u32);
        let mut fits = self.fits.borrow_mut();
        if fits.len() > 256 {
            fits.clear();
        }
        *fits.entry(key).or_insert_with(|| m.fit(cols, rows, space))
    }

    fn guess(&self, block: &str, text: &str, m: Metrics) -> Arc<ct::Buffer> {
        let mut guesses = self.guesses.borrow_mut();
        if let Some((old, buffer)) = guesses.get(block)
            && old == text
            && buffer.metrics().font_size == m.size
            && buffer.metrics().line_height == m.cell.height
        {
            return buffer.clone();
        }
        let mut fonts = font_system().write().expect("font system");
        let mut buffer = ct::Buffer::new(fonts.raw(), ct::Metrics::new(m.size, m.cell.height));
        buffer.set_wrap(ct::Wrap::None);
        buffer.set_text(text, &text_attrs(&m), ct::Shaping::Advanced, None);
        buffer.shape_until_scroll(fonts.raw(), false);
        let buffer = Arc::new(buffer);
        guesses.insert(block.to_owned(), (text.to_owned(), buffer.clone()));
        buffer
    }

    /// Resolve a pane's drawn background color via [`rex_backend::ground`], preserving OSC 11
    /// program backgrounds when `term.keep_program_background` is enabled.
    fn ground(&self, frame: &Frame, term: TermLook) -> u32 {
        let bg = frame.bg();
        match self.marks.get().surface {
            Some(surface) if !(term.keep_program_background && frame.bg_from_program()) => rex_backend::ground(bg, surface),
            _ => bg,
        }
    }

    fn paint(&self, term: TermLook) -> Paint {
        let marks = self.marks.get();
        Paint { fill: term.selection_fill, text: term.selection_text, theme: (marks.selection, marks.selection_text) }
    }

    /// Shape visible rows with optional text color overrides (cursor, active search match, selection).
    fn rows(&self, block: &str, frame: &Frame, m: Metrics, on_accent: u32, cursor: Option<(usize, usize, usize, u32)>) -> Vec<Shaped> {
        let mut panes = self.panes.borrow_mut();
        // Looked up first: an entry would copy the block's name on every frame.
        if !panes.contains_key(block) {
            panes.insert(block.to_owned(), Vec::new());
        }
        let Some(rows) = panes.get_mut(block) else { return Vec::new() };
        rows.truncate(frame.row_count());
        let mut fonts = None;
        let contrast = self.contrast.get().max(1.0);
        let paint = self.paint(m.term);
        let ground = self.ground(frame, m.term);
        for i in 0..frame.row_count() {
            let ink = Ink {
                over: [
                    cursor.filter(|c| c.0 == i).map(|(_, a, b, c)| (a, b, c)),
                    frame.search_row(i).iter().find(|piece| piece.2).map(|&(a, b, _)| (a, b, on_accent)),
                ],
                selection: frame.selection(i).map(|span| (span, paint)),
            };
            let hash = row_hash(frame, i, m, contrast, ground, ink);
            if rows.get(i).is_some_and(|row| row.hash == hash) {
                continue;
            }
            let fonts = fonts.get_or_insert_with(|| font_system().write().expect("font system"));
            let row = Row { hash, shaped: shape(fonts.raw(), frame, i, m, contrast, ground, ink) };
            self.shaped.set(self.shaped.get() + 1);
            match rows.get_mut(i) {
                Some(old) => *old = row,
                None => rows.push(row),
            }
        }
        rows.iter().map(|row| row.shaped.clone()).collect()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Paint {
    fill: SelectionColor,
    text: SelectionColor,
    theme: (Option<u32>, Option<u32>),
}

impl Paint {
    fn cell(self, c: CellRef) -> (Option<u32>, Option<u32>) {
        crate::look::selected(self.fill, self.text, self.theme, c.fg(), c.bg())
    }
}

/// Foreground overrides for a row: `[cursor, active_search]` (first match wins), then per-cell selection.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
struct Ink {
    over: [Option<(usize, usize, u32)>; 2],
    selection: Option<((usize, usize), Paint)>,
}

impl Ink {
    fn at(&self, x: usize, c: CellRef) -> Option<u32> {
        let over = self.over.iter().flatten().find(|(a, b, _)| (*a..=*b).contains(&x)).map(|i| i.2);
        over.or_else(|| self.selection.filter(|((a, b), _)| (*a..=*b).contains(&x)).and_then(|(_, p)| p.cell(c).1))
    }
}

fn row_hash(frame: &Frame, y: usize, m: Metrics, contrast: f32, ground: u32, ink: Ink) -> u64 {
    let mut h = DefaultHasher::new();
    (m.size.to_bits(), m.scale.to_bits(), m.cell.width.to_bits(), m.cell.height.to_bits(), m.letter.to_bits()).hash(&mut h);
    // Everything `styled` and shaping read, so a row never keeps glyphs from another look.
    (m.term.ligatures_on(), m.term.style, m.term.bold_italic, m.term.weight.0, m.weights).hash(&mut h);
    contrast.to_bits().hash(&mut h);
    ink.hash(&mut h);
    if contrast > 1.0 {
        ground.hash(&mut h);
    }
    for c in frame.row(y) {
        c.text().hash(&mut h);
        (c.is_spacer(), c.fg(), c.bold(), c.italic(), c.faint()).hash(&mut h);
        // Text colour depends on the ground only while contrast is being kept.
        if contrast > 1.0 {
            c.bg().hash(&mut h);
        }
    }
    h.finish()
}

/// Characters a monospace font is sure to draw one cell wide. Anything else may come from a
/// fallback font with another advance, so it gets its own segment at its own column. Box drawing
/// and blocks never get here: they are sprites, drawn over a space.
fn on_grid(text: &str) -> bool {
    let mut chars = text.chars();
    match (chars.next(), chars.next()) {
        (None, _) => true,
        (Some(c), None) => matches!(c, ' '..='\u{24f}'),
        _ => false,
    }
}

/// Box drawing, block elements, legacy computing symbols, and Powerline glyphs keep their color
/// under minimum contrast (matching Ghostty's `noMinContrast`), since programs intentionally
/// draw borders and split lines close to the background.
fn keeps_colour(text: &str) -> bool {
    text.chars().next().is_some_and(|c| {
        matches!(c, '\u{2500}'..='\u{259f}' | '\u{1fb00}'..='\u{1fbff}' | '\u{1cc00}'..='\u{1cebf}' | '\u{e0b0}'..='\u{e0d7}')
    })
}

/// `ground` is the drawn pane background used when computing minimum contrast.
#[allow(clippy::too_many_arguments)]
fn shape(fonts: &mut ct::FontSystem, frame: &Frame, y: usize, m: Metrics, contrast: f32, ground: u32, ink: Ink) -> Shaped {
    type Style = (u32, bool, bool, bool, bool);
    let end = frame
        .row(y)
        .rposition(|c| !c.text().is_empty() && c.text() != " ")
        .map_or(0, |i| i + 1);
    let mut pieces: Vec<(usize, Vec<(Style, String)>)> = Vec::new();
    let mut sprites = Vec::new();
    let mut open = false;
    // Neighbouring cells mostly share colours, so the last answer is usually the next one.
    let mut last: Option<((u32, u32), u32)> = None;
    for (x, c) in frame.row(y).take(end).enumerate().filter(|(_, c)| !c.is_spacer()) {
        let inked = ink.at(x, c);
        let bg = if c.bg() == frame.bg() { ground } else { c.bg() };
        let fg = match (inked, last) {
            (Some(fg), _) => fg,
            _ if contrast <= 1.0 || keeps_colour(c.text()) => c.fg(),
            (_, Some((pair, fg))) if pair == (c.fg(), bg) => fg,
            _ => {
                let fg = contrast::adjust(c.fg(), bg, contrast);
                last = Some(((c.fg(), bg), fg));
                fg
            }
        };
        let mut text = if c.text().is_empty() { " " } else { c.text() };
        let mut chars = text.chars();
        if let (Some(glyph), None) = (chars.next(), chars.next())
            && Sprite::of(glyph).is_some()
        {
            // Drawn as vector sprites instead of font glyphs, leaving a space placeholder.
            sprites.push((x, glyph, fg, c.faint()));
            text = " ";
        }
        let style = (fg, c.bold(), c.italic(), c.faint(), is_icon(text));
        let joins = on_grid(text);
        if !(open && joins) {
            pieces.push((x, Vec::new()));
        }
        open = joins;
        let spans = &mut pieces.last_mut().expect("piece").1;
        match spans.last_mut() {
            Some((last, run)) if *last == style => run.push_str(text),
            _ => spans.push((style, text.to_owned())),
        }
    }
    let pieces = pieces
        .into_iter()
        .map(|(x, spans)| {
            // A lone icon or emoji is fitted to its cells rather than drawn at the text's size.
            let fitted = match spans.as_slice() {
                [((fg, _, _, faint, icon), text)] => {
                    let (r, g, b) = bytes(*fg);
                    let color = ct::Color::rgba(r, g, b, if *faint { 150 } else { 255 });
                    if *icon {
                        fit_icon(fonts, text, m, color)
                    } else if is_emoji(text) {
                        let wide = frame.row(y).nth(x + 1).is_some_and(|c| c.is_spacer());
                        fit_emoji(fonts, text, m, color, if wide { 2.0 } else { 1.0 })
                    } else {
                        None
                    }
                }
                _ => None,
            };
            if let Some((buffer, nudge)) = fitted {
                return Piece { x, nudge, buffer: Arc::new(buffer) };
            }
            let mut buffer = ct::Buffer::new(fonts, ct::Metrics::new(m.size, m.cell.height));
            buffer.set_wrap(ct::Wrap::None);
            let base = text_attrs(&m);
            let runs = spans.iter().map(|((fg, bold, italic, faint, icon), text)| {
                let (r, g, b) = bytes(*fg);
                let mut a = styled(base.clone(), &m, *bold, *italic).color(ct::Color::rgba(r, g, b, if *faint { 150 } else { 255 }));
                if *icon {
                    a = a.family(ct::Family::Name(SYMBOLS_FAMILY));
                }
                (text.as_str(), a)
            });
            buffer.set_rich_text(runs, &base, ct::Shaping::Advanced, None);
            buffer.shape_until_scroll(fonts, false);
            Piece { x, nudge: Vector::ZERO, buffer: Arc::new(buffer) }
        })
        .collect();
    Shaped { pieces, sprites: sprites.into() }
}

fn bytes(rgb: u32) -> (u8, u8, u8) {
    let [_, r, g, b] = rgb.to_be_bytes();
    (r, g, b)
}
/// `0xRRGGBB` as a color.
pub(crate) fn color(rgb: u32) -> Color {
    let (r, g, b) = bytes(rgb);
    Color::from_rgb8(r, g, b)
}

/// The header buttons' icons, as vectors: drawn at the display's own scale, and the same on
/// every machine, which theme icons are not.
fn icon(s: Shortcut, zoomed: bool) -> &'static svg::Handle {
    use std::sync::LazyLock;
    fn make(body: &str) -> svg::Handle {
        svg::Handle::from_memory(format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round">{body}</svg>"#
        ).into_bytes())
    }
    static RIGHT: LazyLock<svg::Handle> =
        LazyLock::new(|| make(r#"<rect x="1.7" y="2.7" width="12.6" height="10.6" rx="2"/><path d="M8 2.7v10.6"/>"#));
    static DOWN: LazyLock<svg::Handle> =
        LazyLock::new(|| make(r#"<rect x="1.7" y="2.7" width="12.6" height="10.6" rx="2"/><path d="M1.7 8h12.6"/>"#));
    static ZOOM: LazyLock<svg::Handle> =
        LazyLock::new(|| make(r#"<path d="M3 3l10 10M3 7.5V3h4.5M13 8.5V13H8.5"/>"#));
    static RESTORE: LazyLock<svg::Handle> =
        LazyLock::new(|| make(r#"<path d="M2.5 2.5l4.5 4.5M7 3.2V7H3.2M13.5 13.5L9 9M9 12.8V9h3.8"/>"#));
    static CLOSE: LazyLock<svg::Handle> = LazyLock::new(|| make(r#"<path d="M4 4l8 8M12 4l-8 8"/>"#));
    match s {
        Shortcut::SplitRight => &RIGHT,
        Shortcut::SplitDown => &DOWN,
        Shortcut::Zoom if zoomed => &RESTORE,
        Shortcut::Zoom => &ZOOM,
        _ => &CLOSE,
    }
}

fn glyph(r: &mut Renderer, b: Rectangle, s: Shortcut, zoomed: bool, ink: Color, clip: Rectangle) {
    use cosmic::iced::advanced::svg::Renderer as _;
    let at = Rectangle { x: b.center_x() - 8.0, y: b.center_y() - 8.0, width: 16.0, height: 16.0 };
    r.draw_svg(svg::Svg::new(icon(s, zoomed).clone()).color(ink), at, clip);
}

#[derive(Clone, Debug)]
pub enum Action {
    Focus(String),
    Key(Key),
    Shortcut(Shortcut),
    /// Viewport lines, negative is up.
    Scroll(String, isize),
    Wheel(String, u16, u16, i32),
    Resize(String, u16, u16),
    /// Updated grid size for a lone pane, used to size it during a session switch.
    Lone(PaneGrid),
    /// A header button: this pane, not whichever has the keyboard.
    Pane(String, Shortcut),
    /// A step of selecting with the pointer in this pane.
    Select(String, Select, Pointer),
    /// A mouse report for the program in this pane, which asked for them: the cell and the
    /// modifiers held, never Shift.
    Mouse(String, Mouse, (u16, u16), String),
    /// The right button went down here: the pane menu about to open acts on this pane.
    Menu(String),
    /// A middle click: paste the primary selection here.
    PastePrimary(String),
    /// Move the pane's find bar to an unobstructed corner.
    FindCorner(String, find::Corner),
    /// Copy-mode key event with the pane's visible row count.
    CopyKey(String, copy::Key, Option<u16>),
    OpenLink(String),
    /// Files dropped on this pane (URI list arrives from the surrounding `dnd_destination`).
    Drop(String),
}

/// Copy confirmation highlight animation across copied cell spans.
#[derive(Clone, Debug, PartialEq)]
pub struct Shine {
    pub block: String,
    pub spans: Vec<(usize, usize, usize)>,
    pub started: Instant,
}

impl Shine {
    pub fn selection(block: &str, frame: &Frame) -> Self {
        let spans = (0..frame.row_count()).filter_map(|y| frame.selection(y).map(|(a, b)| (y, a, b))).collect();
        Self { block: block.to_owned(), spans, started: Instant::now() }
    }

    pub fn lines(block: &str, frame: &Frame, y: usize, count: usize) -> Self {
        let spans = (y..frame.row_count().min(y.saturating_add(count)))
            .filter_map(|y| {
                let last = frame.row(y).rposition(|c| !c.text().trim().is_empty())?;
                Some((y, 0, last))
            })
            .collect();
        Self { block: block.to_owned(), spans, started: Instant::now() }
    }

    fn running(&self, now: Instant) -> bool {
        !self.spans.is_empty() && now.saturating_duration_since(self.started) < SHINE
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shortcut {
    Copy,
    Paste,
    NewTab,
    SplitRight,
    SplitDown,
    Zoom,
    /// Asks first: it ends the pane's program.
    ClosePane,
    Agents,
    FontBigger,
    FontSmaller,
    FontReset,
    /// Go to tab `n` (1 to 9), or open session `n` while the session menu is open.
    Number(u8),
    NewSession,
    /// Toggle the session menu.
    Sessions,
    /// Toggle the command palette.
    Palette,
    /// Open or focus the pane find bar.
    Find,
    /// Next (`true`) or previous tab in the active session.
    Tab(bool),
    /// Next (`true`) or previous tab across all connected boxes.
    TabAcross(bool),
    /// Move the active tab right (`true`) or left.
    MoveTab(bool),
    FocusPane(rex_backend::Side),
    /// Scroll 20 lines down (`true`) or up.
    Page(bool),
    /// Jump to the previous (`true`) or next shell prompt.
    Prompt(bool),
    PaneMenu,
    Reconnect,
    Settings,
    Sidebar,
    CopyMode,
    /// Toggle the floating toolbar when it has no dedicated row.
    RevealToolbar,
}

/// What holds for the tab on screen as a whole.
#[derive(Clone, Debug)]
pub struct Tab {
    /// False while a dialog has the keyboard: no key may reach a terminal then.
    pub keyboard: bool,
    /// A window of this app has focus: only then does a cursor blink.
    pub active: bool,
    /// Its programs have ended, so it is not "paused".
    pub closing: bool,
    /// Panes whose close was confirmed: their program has ended, so they are not "paused".
    pub closing_panes: Vec<String>,
    /// Panes in it, shown or behind a zoomed one: zooming needs two.
    pub panes: usize,
    /// It holds the session's only pane, which its header does not offer to close.
    pub last: bool,
}

/// Which machine the panes are on, drawn where typing happens.
#[derive(Clone)]
pub struct Identity {
    pub monogram: String,
    pub tint: Color,
}

pub struct Grid<'a, M> {
    panes: Vec<PaneView>,
    identity: Identity,
    tab: Tab,
    cache: &'a Cache,
    metrics: Metrics,
    finds: Vec<(String, find::Corner)>,
    copy: Option<(String, String)>,
    shine: Option<Shine>,
    /// Demo-only pre-hovered link cell for screenshots.
    held_link: Option<(String, (u16, u16))>,
    /// Fixed drop-zone drag ID while file drops are accepted (`None` while overlays or copy mode are open).
    drops: Option<u128>,
    /// Hold pane resizes while the sidebar or drawer animates so the server gets one resize
    /// at the end instead of one per frame.
    hold: bool,
    on: Box<dyn Fn(Action) -> M + 'a>,
}

/// Terminal grid bounds (inside header and padding), cell size, and first visible row.
pub(crate) struct Area {
    pub rect: Rectangle,
    pub cell: Size,
    pub first: usize,
}

impl Area {
    pub fn find(&self) -> find::Area {
        find::Area { size: (self.rect.width, self.rect.height), cell: (self.cell.width, self.cell.height) }
    }

    /// Visible selected-match spans as `(visible_row, first_col, last_col)`.
    fn selected_match(&self, frame: &Frame) -> Vec<(usize, usize, usize)> {
        let shown = (self.rect.height / self.cell.height.max(1.0)).floor().max(1.0) as usize;
        (self.first..frame.row_count().min(self.first + shown))
            .flat_map(|y| {
                (frame.search_row(y).iter())
                    .filter(|piece| piece.2)
                    .map(move |&(first, last, _)| (y - self.first, first, last))
            })
            .collect()
    }
}

/// Whole rows of `cell` height that fit in `height`, at least one.
fn rows_in(height: f32, cell: f32) -> usize {
    ((height / cell).floor().max(1.0) as usize).max(1)
}

pub(crate) fn area(cache: &Cache, metrics: Metrics, pane: &PaneView, bounds: Rectangle) -> Area {
    let look = cache.look.get();
    let rect = pane_rect(metrics, &look, pane.rect, bounds);
    let m = pane_metrics(cache, metrics, pane, rect);
    let inset = inset(&look);
    let origin = Point::new(metrics.snap(rect.x + inset.x), metrics.snap(rect.y + inset.top));
    let size = inset.inner(rect);
    let first = pane.frame.as_ref().map_or(0, |f| f.first_row(rows_in(size.height, m.cell.height)));
    Area { rect: Rectangle::new(origin, size), cell: m.cell, first }
}

/// The room around a pane's grid: its padding, and the header row above when one is shown.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Inset {
    x: f32,
    top: f32,
    bottom: f32,
}

impl Inset {
    fn inner(&self, r: Rectangle) -> Size {
        Size::new((r.width - 2.0 * self.x).max(0.0), (r.height - self.top - self.bottom).max(0.0))
    }
}

fn inset(look: &PaneLook) -> Inset {
    let [x, y] = look.padding;
    Inset { x, top: y + if look.header() { HEADER } else { 0.0 }, bottom: y }
}

/// Computed layout of a pane header from left to right.
struct HeaderRow {
    icon: Option<Rectangle>,
    /// Copy-mode badge bounds and max text width.
    badge: Option<(Rectangle, f32)>,
    title: f32,
    room: f32,
    /// Clickable Zoomed chip that restores the pane.
    chip: Option<Rectangle>,
}

/// Hovered control target, keeping the Zoomed chip separate from the Restore button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hit {
    Chip,
    Button(Shortcut),
}

impl Hit {
    fn shortcut(self) -> Shortcut {
        match self {
            Hit::Chip => Shortcut::Zoom,
            Hit::Button(s) => s,
        }
    }
}

/// Interactive overlay controls for a pane, shared by drawing and pointer hit-testing.
#[derive(Default)]
struct Controls {
    header: Option<HeaderRow>,
    /// Header band or zoomed pill region where pointer presses never reach the terminal.
    cover: Option<Rectangle>,
    buttons: Vec<(Rectangle, Shortcut)>,
}

impl Controls {
    fn covers(&self, p: Point) -> bool {
        self.cover.is_some_and(|c| c.contains(p))
    }

    fn hit(&self, p: Point) -> Option<Hit> {
        let chip = self.header.as_ref().and_then(|h| h.chip).filter(|c| c.contains(p)).map(|_| Hit::Chip);
        chip.or_else(|| self.buttons.iter().find(|(b, _)| b.contains(p)).map(|(_, s)| Hit::Button(*s)))
    }
}

fn pane_rect(metrics: Metrics, look: &PaneLook, at: [f64; 4], b: Rectangle) -> Rectangle {
    let [x, y, w, h] = at.map(|v| v as f32);
    // Half the gap on inner edges only, so outer edges line up with the rest of the window.
    let half = if look.compact { COMPACT_GAP } else { GAP } / 2.0;
    let (l, t) = (if x > 0.001 { half } else { 0.0 }, if y > 0.001 { half } else { 0.0 });
    let r = if x + w < 0.999 { half } else { 0.0 };
    let bottom = if y + h < 0.999 { half } else { 0.0 };
    // Edges on screen pixels, so hairlines and text are sharp at any scale.
    let snap = |v: f32| metrics.snap(v);
    let (left, top) = (snap(b.x + x * b.width + l), snap(b.y + y * b.height + t));
    Rectangle {
        x: left,
        y: top,
        width: (snap(b.x + (x + w) * b.width - r) - left).max(1.0),
        height: (snap(b.y + (y + h) * b.height - bottom) - top).max(1.0),
    }
}

/// Compact's split rules, as Rex's straight 1 pt separators: the gaps to the right of and below
/// the pane at `at` (drawn at `rect`) where another pane starts. The right one runs on through the
/// gap below it, so a crossing is drawn once.
fn split_rules(metrics: Metrics, at: [f64; 4], b: Rectangle, rect: Rectangle) -> impl Iterator<Item = Rectangle> {
    let [x, y, w, h] = at.map(|v| v as f32);
    let half = COMPACT_GAP / 2.0;
    let (right, bottom) = (rect.x + rect.width, rect.y + rect.height);
    let below = (y + h < 0.999).then(|| metrics.snap(b.y + (y + h) * b.height + half));
    let beside = (x + w < 0.999).then(|| Rectangle {
        x: right,
        y: rect.y,
        width: metrics.snap(b.x + (x + w) * b.width + half) - right,
        height: below.unwrap_or(bottom) - rect.y,
    });
    let under = below.map(|end| Rectangle { x: rect.x, y: bottom, width: rect.width, height: end - bottom });
    beside.into_iter().chain(under).filter(|r| r.width > 0.0 && r.height > 0.0)
}

/// Cell metrics for a pane (scaled down when sized by another device so the full grid fits).
fn pane_metrics(cache: &Cache, metrics: Metrics, pane: &PaneView, rect: Rectangle) -> Metrics {
    match (&pane.frame, pane.size) {
        (Some(f), Owner::Elsewhere | Owner::Unclaimed) => {
            cache.fit(metrics, f.cols(), f.rows(), inset(&cache.look.get()).inner(rect))
        }
        _ => metrics,
    }
}

impl<'a, M> Grid<'a, M> {
    pub fn new(
        panes: Vec<PaneView>,
        identity: Identity,
        tab: Tab,
        cache: &'a Cache,
        metrics: Metrics,
        on: impl Fn(Action) -> M + 'a,
    ) -> Self {
        let (finds, drops) = (Vec::new(), None);
        let (copy, shine, held_link) = (None, None, None);
        Self { panes, identity, tab, cache, metrics, finds, copy, shine, held_link, drops, hold: false, on: Box::new(on) }
    }

    pub fn hold_sizes(mut self, hold: bool) -> Self {
        self.hold = hold;
        self
    }

    pub fn drops(mut self, drops: Option<u128>) -> Self {
        self.drops = drops;
        self
    }

    pub fn held_link(mut self, at: Option<(String, (u16, u16))>) -> Self {
        self.held_link = at;
        self
    }

    pub fn finds(mut self, finds: Vec<(String, find::Corner)>) -> Self {
        self.finds = finds;
        self
    }

    pub fn copy(mut self, copy: Option<(String, String)>) -> Self {
        self.copy = copy;
        self
    }

    pub fn shine(mut self, shine: Option<Shine>) -> Self {
        self.shine = shine;
        self
    }

    fn rect(&self, pane: &PaneView, b: Rectangle) -> Rectangle {
        pane_rect(self.metrics, &self.cache.look.get(), pane.rect, b)
    }

    /// A pane's background and text colors, from its screen, or the theme's before it has one.
    fn surface(&self, pane: &PaneView, term: TermLook, c: &cosmic::cosmic_theme::Theme) -> (Color, Color) {
        pane.frame.as_ref().map_or_else(
            || (Color::from(c.primary_container_color()), Color::from(c.on_bg_color())),
            |f| (color(self.cache.ground(f, term)), color(f.fg())),
        )
    }

    fn inset(&self) -> Inset {
        inset(&self.cache.look.get())
    }

    /// The pane shows its header now: always, or floating while the pointer rests on its top.
    fn header_shown(&self, state: &State, block: &str, now: Instant) -> bool {
        let look = self.cache.look.get();
        look.header()
            || (look.headers == Headers::OnHover
                && state.reveal.as_ref().is_some_and(|v| v.block == block && v.shown(now)))
    }

    /// Blink interval when a focused pane has a blinking cursor. Programs that request a steady
    /// cursor stay steady unless Force style is enabled.
    fn blinking(&self) -> Option<Duration> {
        let term = self.metrics.term;
        let blinks = |f: &Frame| f.cursor().is_some() && (term.cursor_force || !f.cursor_steady());
        let cursor = |p: &PaneView| p.focused && p.live() && p.frame.as_ref().is_some_and(blinks);
        term.blink.interval().filter(|_| self.tab.active && self.panes.iter().any(cursor))
    }

    fn pane_metrics(&self, pane: &PaneView, rect: Rectangle) -> Metrics {
        pane_metrics(self.cache, self.metrics, pane, rect)
    }

    /// The top-left corner of a pane's character grid, on a screen pixel.
    fn origin(&self, rect: Rectangle) -> Point {
        let inset = self.inset();
        Point::new(self.metrics.snap(rect.x + inset.x), self.metrics.snap(rect.y + inset.top))
    }

    /// Split right, split down, zoom and close at the header's end, as in Rex. A narrow pane
    /// keeps zoom and close; one narrower still has none.
    fn buttons(&self, rect: Rectangle) -> Vec<(Rectangle, Shortcut)> {
        let shown = match rect.width {
            w if w >= 300.0 => &BUTTONS[..],
            w if w >= 180.0 => &BUTTONS[2..],
            _ => return Vec::new(),
        };
        let end = rect.x + rect.width - 8.0;
        let y = rect.y + (HEADER - BUTTON) / 2.0;
        (shown.iter().enumerate())
            .map(|(i, s)| {
                let x = end - (shown.len() - i) as f32 * BUTTON;
                (Rectangle { x, y, width: BUTTON, height: BUTTON }, *s)
            })
            .collect()
    }

    /// Whether a header button can act on this pane now.
    fn can(&self, pane: &PaneView, s: Shortcut) -> bool {
        match s {
            Shortcut::Zoom => pane.zoomed || self.tab.panes > 1,
            Shortcut::ClosePane => !self.tab.last,
            _ => true,
        }
    }

    /// Where the header's own text and chips must end.
    fn header_end(&self, rect: Rectangle) -> f32 {
        self.buttons(rect).first().map_or(rect.x + rect.width - 8.0, |(b, _)| b.x - 4.0)
    }

    /// Active header or, when hidden on a zoomed pane, the top-right Restore and Close pill.
    fn controls(&self, state: &State, pane: &PaneView, rect: Rectangle, now: Instant) -> Controls {
        if self.header_shown(state, &pane.block, now) {
            return Controls {
                header: Some(self.header_row(pane, rect)),
                cover: Some(Rectangle { height: HEADER.min(rect.height), ..rect }),
                buttons: self.buttons(rect),
            };
        }
        let (width, height) = (PILL.len() as f32 * BUTTON + 2.0 * PILL_PAD, BUTTON + 2.0 * PILL_PAD);
        if !pane.zoomed || rect.width < width + 2.0 * PILL_MARGIN || rect.height < height + 2.0 * PILL_MARGIN {
            return Controls::default();
        }
        let pill = Rectangle { x: rect.x + rect.width - PILL_MARGIN - width, y: rect.y + PILL_MARGIN, width, height };
        let button = |i: usize| Rectangle { x: pill.x + PILL_PAD + i as f32 * BUTTON, y: pill.y + PILL_PAD, width: BUTTON, height: BUTTON };
        Controls { header: None, cover: Some(pill), buttons: PILL.iter().enumerate().map(|(i, s)| (button(i), *s)).collect() }
    }

    /// Controls relevant to a pointer at `p`, skipping header layout when below the header.
    fn controls_at(&self, state: &State, pane: &PaneView, rect: Rectangle, p: Point, now: Instant) -> Controls {
        if p.y >= rect.y + HEADER && self.header_shown(state, &pane.block, now) {
            return Controls::default();
        }
        self.controls(state, pane, rect, now)
    }

    /// Whether `p` reveals or holds an On hover header. Excludes the zoomed pill so aiming at it
    /// does not swap the pill out before a click.
    fn band(&self, state: &State, pane: &PaneView, rect: Rectangle, p: Point, now: Instant) -> bool {
        let controls = || self.controls_at(state, pane, rect, p, now);
        p.y < rect.y + REVEAL && (self.header_shown(state, &pane.block, now) || !controls().covers(p))
    }

    fn header_row(&self, pane: &PaneView, rect: Rectangle) -> HeaderRow {
        let busy = pane.state != rex_backend::AgentState::Idle;
        let end = self.header_end(rect) - if busy { 22.0 } else { 0.0 };
        let mut title = rect.x + 42.0;
        // Show the pane's program icon before its title when there is enough room.
        let icon = (self.cache.icons.get().0 > 0 && end - title > 23.0 + 60.0)
            .then(|| Rectangle { x: title, y: rect.y + HEADER / 2.0 - 7.5, width: 15.0, height: 15.0 });
        title += if icon.is_some() { 23.0 } else { 0.0 };
        let badge = self.copy.as_ref().filter(|(b, _)| *b == pane.block).and_then(|(_, word)| {
            let (room, wanted) = ((end - title - 60.0).max(0.0), text_width(word, 11.0) + 16.0);
            let width = wanted.min(room);
            // Avoid truncating the copy-mode badge unless the header is too narrow.
            let cut = if wanted <= room { word.chars().count() as f32 * 11.0 } else { width - 12.0 };
            // Too narrow for a letter: no badge, and the title keeps its place.
            (width >= BADGE_MIN).then(|| (Rectangle { x: title, y: rect.y + 8.0, width, height: HEADER - 16.0 }, cut.max(0.0)))
        });
        title += badge.map_or(0.0, |(b, _)| b.width + 8.0);
        let room = (end - title - 8.0).max(0.0);
        let (mut row, spill) = (HeaderRow { icon, badge, title, room, chip: None }, 2.0 * TITLE);
        if pane.zoomed {
            let width = text_width(ZOOMED, 11.0) + 14.0;
            // `label` lets wide glyphs run past its width by `spill`, so place the chip after that.
            let left = room - width - 8.0 - spill;
            if left >= 40.0 {
                let name = text_width(&rex_backend::plain(&pane.title, letters(left, TITLE)), TITLE).min(left + spill);
                row.room = left;
                row.chip = Some(Rectangle { x: title + name + 8.0, y: rect.y + 8.0, width, height: HEADER - 16.0 });
            }
        }
        row
    }

    /// Computes new grid sizes for panes this client owns. Unowned panes are dropped from
    /// `state.sizes` so a pane is resized as soon as it becomes ours.
    fn resized(&self, state: &mut State, bounds: Rectangle) -> Vec<(String, (u16, u16))> {
        if self.hold {
            return Vec::new();
        }
        // Runs before every event, so the sizes are only written again when one changed.
        let inset = self.inset();
        let sized = || self.panes.iter().filter(|p| p.live() && p.size == Owner::Here);
        let grid = |pane: &PaneView| self.metrics.grid(self.rect(pane, bounds).size(), inset);
        let changed: Vec<(String, (u16, u16))> =
            sized().map(|p| (p, grid(p))).filter(|(p, g)| state.sizes.get(&p.block) != Some(g)).map(|(p, g)| (p.block.clone(), g)).collect();
        if !changed.is_empty() || state.sizes.len() != sized().count() {
            state.sizes = sized().map(|p| (p.block.clone(), grid(p))).collect();
        }
        changed
    }

    /// Grid size a lone pane would receive here, returned only when it changes.
    fn lone(&self, state: &mut State, bounds: Rectangle) -> Option<PaneGrid> {
        if self.hold {
            return None;
        }
        let at = pane_rect(self.metrics, &self.cache.look.get(), [0.0, 0.0, 1.0, 1.0], bounds);
        let (cols, rows) = self.metrics.grid(at.size(), self.inset());
        let lone = PaneGrid { cols, rows, cell: self.metrics.cell_px() };
        (state.lone.replace(lone) != Some(lone)).then_some(lone)
    }

    /// Highlight the hovered pane during a file drag and return its block ID on drop.
    /// Matches by drop-zone ID rather than MIME types because smithay-clipboard sends a second Enter
    /// with empty types and other widgets (such as text inputs) have their own IDs.
    fn drag(&self, state: &mut State, id: Option<u128>, offer: &OfferEvent<DndSurface>, bounds: Rectangle) -> Option<String> {
        let ours = self.drops.is_some() && id == self.drops;
        match offer {
            OfferEvent::Enter { x, y, .. } | OfferEvent::Motion { x, y } => {
                let p = Point::new(*x as f32, *y as f32);
                state.drop = self.at(p, bounds).filter(|_| ours).map(|pane| pane.block.clone());
                None
            }
            OfferEvent::Drop => state.drop.take().filter(|_| ours),
            OfferEvent::Leave | OfferEvent::LeaveDestination => {
                state.drop = None;
                None
            }
            _ => None,
        }
    }

    /// Topmost pane first: floating layers come after the tiled one.
    fn at(&self, p: Point, b: Rectangle) -> Option<&PaneView> {
        self.panes.iter().rev().find(|pane| self.rect(pane, b).contains(p))
    }

    /// The terminal under a point, which may be outside the pane while a drag goes past its
    /// edge: the cell is clamped to the rows on screen, the position is not.
    fn pointer(&self, pane: &PaneView, rect: Rectangle, p: Point) -> Option<Pointer> {
        let frame = pane.frame.as_ref()?;
        let m = self.pane_metrics(pane, rect);
        let origin = self.origin(rect);
        let (x, y) = (p.x - origin.x, p.y - origin.y);
        let visible = rows_in(self.inset().inner(rect).height, m.cell.height);
        let first = frame.first_row(visible);
        let col = ((x / m.cell.width).floor().max(0.0) as usize).min(usize::from(frame.cols().max(1)) - 1);
        let row = ((y / m.cell.height).floor().max(0.0) as usize).min(visible - 1) + first;
        let row = row.min(usize::from(frame.rows().max(1)) - 1);
        Some(Pointer {
            cell: (col as u16, row as u16),
            position: (x, y),
            cell_width: m.cell.width,
            height: visible as f32 * m.cell.height,
        })
    }

    /// The program asked for the mouse, and Shift is not held to select instead.
    fn reports(pane: &PaneView, m: keyboard::Modifiers) -> bool {
        pane.frame.as_ref().is_some_and(Frame::mouse_tracking) && !m.shift()
    }

    /// Return the cell and link under `p`, ignoring pane padding and headers.
    fn link_cell(&self, state: &State, pane: &PaneView, rect: Rectangle, p: Point, now: Instant) -> Option<((u16, u16), Link)> {
        if self.controls_at(state, pane, rect, p, now).covers(p) {
            return None;
        }
        let at = self.pointer(pane, rect, p)?;
        let frame = pane.frame.as_ref()?;
        let (x, y) = at.position;
        if !(x >= 0.0 && y >= 0.0 && y < at.height && x < f32::from(frame.cols()) * at.cell_width) {
            return None;
        }
        frame.link_at(at.cell.0, at.cell.1).map(|link| (at.cell, link))
    }

    /// Track the link under the pointer while Ctrl is held, resetting the tooltip delay on change.
    fn hover_link(&self, state: &mut State, p: Option<Point>, bounds: Rectangle, now: Instant, shell: &mut Shell<'_, M>) {
        let held = state.modifiers.control() && state.press.is_none() && self.copy.is_none();
        let found = p.filter(|_| held).and_then(|p| {
            let pane = self.at(p, bounds)?;
            let (cell, link) = self.link_cell(state, pane, self.rect(pane, bounds), p, now)?;
            Some(Hovered { block: pane.block.clone(), cell, link, since: now })
        });
        match (&mut state.link, found) {
            (None, None) => {}
            (Some(was), Some(new)) if was.block == new.block && was.link == new.link => was.cell = new.cell,
            (was, found) => {
                if let Some(h) = &found {
                    shell.request_redraw_at(h.since + LINK_TIP_AFTER);
                }
                *was = found;
                shell.request_redraw();
            }
        }
    }

    /// Bring an On hover header out, or let it go, with the pointer in `band`'s top band now.
    fn reveal_to(&self, state: &mut State, band: Option<&str>, now: Instant, shell: &mut Shell<'_, M>) {
        let was = state.reveal.as_ref().filter(|v| v.shown(now)).map(|v| v.block.clone());
        state.reveal = reveal(state.reveal.take(), band, now);
        let shown = state.reveal.as_ref().filter(|v| v.shown(now)).map(|v| v.block.clone());
        if was != shown {
            shell.request_redraw();
        }
        if let Some(at) = state.reveal.as_ref().and_then(|v| v.next(now)) {
            shell.request_redraw_at(at);
        }
    }
}

/// Modifiers as a mouse report carries them. Shift never goes along: it is the selection override.
fn mouse_mods(m: keyboard::Modifiers) -> String {
    [(m.control(), "ctrl"), (m.alt(), "alt"), (m.logo(), "super")]
        .into_iter()
        .filter_map(|(on, name)| on.then_some(name))
        .collect::<Vec<_>>()
        .join("+")
}

/// A left-button gesture under way, in the pane it began in.
struct Press {
    block: String,
    /// Reported to the program rather than selecting.
    reported: bool,
    cell: (u16, u16),
}

#[derive(Default)]
struct State {
    sizes: HashMap<String, (u16, u16)>,
    lone: Option<PaneGrid>,
    modifiers: keyboard::Modifiers,
    scroll: f32,
    /// Presses sent to the program, so a release is sent only for those.
    down: std::collections::HashSet<keyboard::key::Physical>,
    press: Option<Press>,
    /// A middle press reported to the program, so its release is too.
    middle: Option<(String, (u16, u16))>,
    /// The last left press, for counting double and triple clicks.
    click: Option<(Instant, String, (u16, u16), u32)>,
    /// Since when each pane on screen has not been live.
    down_since: HashMap<String, Instant>,
    /// The pane under the pointer and the header button, if any, as last drawn.
    hover: Option<(String, Option<Hit>)>,
    /// Last corner requested per pane's find bar so moves fire once.
    corners: HashMap<String, find::Corner>,
    reveal: Option<Reveal>,
    /// Start time of the current cursor blink cycle (reset on typing).
    blink: Option<Instant>,
    /// Last pane under the pointer for focus-follows-mouse.
    under: Option<String>,
    /// Link currently hovered while Ctrl is held.
    link: Option<Hovered>,
    /// Link pressed with Ctrl+click as `(pane, uri)`, opened if released on the same link.
    pressed_link: Option<(String, String)>,
    /// Pane currently highlighted as the active drop target.
    drop: Option<String>,
}

#[derive(Clone)]
struct Hovered {
    block: String,
    cell: (u16, u16),
    link: Link,
    since: Instant,
}

impl Hovered {
    fn tip(&self, now: Instant) -> bool {
        now >= self.since + LINK_TIP_AFTER
    }
}

/// Visible `(screen_row, start_col, end_col)` spans of `link` within `first..first + visible`.
fn link_spans(link: &Link, cols: u16, first: usize, visible: usize) -> Vec<(usize, u16, u16)> {
    let (start, end) = (usize::from(link.start.1), usize::from(link.end.1));
    (start.max(first)..=end.min((first + visible).saturating_sub(1)))
        .map(|y| {
            let a = if y == start { link.start.0 } else { 0 };
            let b = if y == end { link.end.0 } else { cols.saturating_sub(1) };
            (y - first, a, b)
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq)]
struct Reveal {
    block: String,
    since: Instant,
    left: Option<Instant>,
}

impl Reveal {
    fn shown(&self, now: Instant) -> bool {
        now >= self.since + REVEAL_AFTER && self.left.is_none_or(|l| now < l + HIDE_AFTER)
    }
    fn over(&self, now: Instant) -> bool {
        self.left.is_some_and(|l| now >= l + HIDE_AFTER)
    }
    fn next(&self, now: Instant) -> Option<Instant> {
        match self.left {
            Some(l) => Some(l + HIDE_AFTER),
            None => Some(self.since + REVEAL_AFTER).filter(|at| *at > now),
        }
    }
}

fn reveal(prev: Option<Reveal>, band: Option<&str>, now: Instant) -> Option<Reveal> {
    match (prev, band) {
        (Some(v), Some(b)) if v.block == b && !v.over(now) => Some(Reveal { left: None, ..v }),
        (_, Some(b)) => Some(Reveal { block: b.to_owned(), since: now, left: None }),
        (Some(v), None) if v.shown(now) => Some(Reveal { left: v.left.or(Some(now)), ..v }),
        (_, None) => None,
    }
}

fn blink_on(from: Instant, now: Instant, interval: Duration) -> bool {
    (now.saturating_duration_since(from).as_millis() / interval.as_millis().max(1)).is_multiple_of(2)
}

fn blink_next(from: Instant, now: Instant, interval: Duration) -> Instant {
    let n = now.saturating_duration_since(from).as_millis() / interval.as_millis().max(1) + 1;
    from + interval * u32::try_from(n).unwrap_or(u32::MAX)
}

impl<M> Widget<M, Theme, Renderer> for Grid<'_, M> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }
    fn state(&self) -> tree::State {
        let held = self.held_link.as_ref().and_then(|(block, cell)| {
            let frame = self.panes.iter().find(|p| &p.block == block)?.frame.as_ref()?;
            let since = Instant::now().checked_sub(LINK_TIP_AFTER).unwrap_or_else(Instant::now);
            Some(Hovered { block: block.clone(), cell: *cell, link: frame.link_at(cell.0, cell.1)?, since })
        });
        let modifiers = if held.is_some() { keyboard::Modifiers::CTRL } else { keyboard::Modifiers::empty() };
        tree::State::new(State { link: held, modifiers, ..State::default() })
    }
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }
    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::Node::new(limits.max())
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &Renderer,
        _: &mut dyn Clipboard,
        shell: &mut Shell<'_, M>,
        _: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<State>();
        let bounds = layout.bounds();
        for (block, (cols, rows)) in self.resized(state, bounds) {
            shell.publish((self.on)(Action::Resize(block, cols, rows)));
        }
        if let Some(lone) = self.lone(state, bounds) {
            shell.publish((self.on)(Action::Lone(lone)));
        }
        state.corners.retain(|block, _| self.finds.iter().any(|(b, _)| b == block));
        for (block, corner) in &self.finds {
            let Some(pane) = self.panes.iter().find(|p| &p.block == block) else { continue };
            let Some(frame) = &pane.frame else { continue };
            let at = area(self.cache, self.metrics, pane, bounds);
            let settled = at.find().settle(*corner, &at.selected_match(frame));
            if state.corners.get(block) != Some(&settled) {
                if settled != *corner {
                    shell.publish((self.on)(Action::FindCorner(block.clone(), settled)));
                }
                state.corners.insert(block.clone(), settled);
            }
        }
        let now = Instant::now();
        // Re-check hovered cell in case terminal output replaced or removed the link. Copy mode
        // clears links like `hover_link` does, and a new link shows its tooltip after the usual wait.
        if let Some(h) = &state.link {
            let pane = self.panes.iter().find(|p| p.block == h.block).filter(|_| self.copy.is_none());
            let link = pane.and_then(|p| p.frame.as_ref()?.link_at(h.cell.0, h.cell.1));
            if link.as_ref() != Some(&h.link) {
                state.link = link.map(|link| Hovered { link, since: now, ..h.clone() });
                if state.link.is_some() {
                    shell.request_redraw_at(now + LINK_TIP_AFTER);
                }
                shell.request_redraw();
            }
        }
        if self.shine.as_ref().is_some_and(|s| s.running(now)) {
            shell.request_redraw();
        }
        if let Some(interval) = self.blinking() {
            let from = *state.blink.get_or_insert(now);
            shell.request_redraw_at(blink_next(from, now, interval));
        }
        if self.cache.look.get().headers != Headers::OnHover || state.reveal.as_ref().is_some_and(|v| v.over(now)) {
            state.reveal = None;
        }
        state.down_since.retain(|b, _| self.panes.iter().any(|p| &p.block == b && !p.live()));
        for pane in self.panes.iter().filter(|p| !p.live()) {
            // Looked up first: an entry would copy the block's name on every event.
            let since = match state.down_since.get(&pane.block) {
                Some(since) => *since,
                None => *state.down_since.entry(pane.block.clone()).or_insert(now),
            };
            if now < since + PAUSE_GRACE {
                shell.request_redraw_at(since + PAUSE_GRACE);
            }
        }

        match event {
            Event::Dnd(DndEvent::Offer(id, offer)) => {
                let before = state.drop.clone();
                if let Some(block) = self.drag(state, *id, offer, bounds) {
                    shell.publish((self.on)(Action::Drop(block)));
                }
                if state.drop != before {
                    shell.request_redraw();
                }
            }
            Event::Keyboard(keyboard::Event::ModifiersChanged(m)) => {
                state.modifiers = *m;
                self.hover_link(state, cursor.position_over(bounds), bounds, now, shell);
            }
            Event::Keyboard(keyboard::Event::KeyPressed {
                key, physical_key, modifiers, text, repeat, ..
            }) if self.tab.keyboard && !shell.is_event_captured() => {
                if let Some(shortcut) = shortcut(physical_key, *modifiers) {
                    if !*repeat {
                        shell.publish((self.on)(Action::Shortcut(shortcut)));
                    }
                    shell.capture_event();
                    return;
                }
                // Keep all copy-mode keys away from the program (lone modifiers preserve counts).
                if let Some((block, _)) = &self.copy {
                    shell.capture_event();
                    let Some(key) = copy_key(key, *modifiers) else { return };
                    let rows = self.panes.iter().find(|p| &p.block == block).map(|pane| {
                        let at = area(self.cache, self.metrics, pane, bounds);
                        (at.rect.height / at.cell.height.max(1.0)).floor().clamp(1.0, f32::from(u16::MAX)) as u16
                    });
                    shell.publish((self.on)(Action::CopyKey(block.clone(), key, rows)));
                    return;
                }
                let action = if *repeat { KeyAction::Repeat } else { KeyAction::Press };
                if let Some(v) =
                    keys::describe(key, physical_key, *modifiers, text.as_deref(), action)
                {
                    state.down.insert(*physical_key);
                    state.blink = Some(now);
                    shell.publish((self.on)(Action::Key(v)));
                    shell.capture_event();
                }
            }
            Event::Keyboard(keyboard::Event::KeyReleased { key, physical_key, modifiers, .. }) => {
                if state.down.remove(physical_key)
                    && let Some(v) =
                        keys::describe(key, physical_key, *modifiers, None, KeyAction::Release)
                {
                    shell.publish((self.on)(Action::Key(v)));
                }
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let Some(p) = cursor.position_over(bounds) else { return };
                let Some(pane) = self.at(p, bounds) else { return };
                let rect = self.rect(pane, bounds);
                let controls = self.controls_at(state, pane, rect, p, now);
                if let Some(s) = controls.hit(p).map(Hit::shortcut) {
                    if self.can(pane, s) {
                        shell.publish((self.on)(Action::Pane(pane.block.clone(), s)));
                    }
                    shell.capture_event();
                    return;
                }
                if !pane.focused {
                    shell.publish((self.on)(Action::Focus(pane.block.clone())));
                }
                shell.capture_event();
                let Some(at) = self.pointer(pane, rect, p).filter(|_| !controls.covers(p)) else { return };
                let block = pane.block.clone();
                // Ctrl+click opens links even in mouse-tracking apps (in copy mode, clicking just exits copy mode).
                state.pressed_link = None;
                if state.modifiers.control()
                    && self.copy.is_none()
                    && let Some((_, link)) = self.link_cell(state, pane, rect, p, now)
                {
                    shell.publish((self.on)(Action::Select(block.clone(), Select::Clear, at)));
                    state.pressed_link = Some((block, link.uri));
                    return;
                }
                if Self::reports(pane, state.modifiers) {
                    if self.tab.keyboard {
                        let report = Mouse::Press(Button::Left);
                        shell.publish((self.on)(Action::Mouse(block.clone(), report, at.cell, mouse_mods(state.modifiers))));
                        state.press = Some(Press { block, reported: true, cell: at.cell });
                    }
                    return;
                }
                let clicks = match &state.click {
                    Some((when, b, cell, n)) if when.elapsed() < MULTI_CLICK && *b == block && *cell == at.cell => n % 3 + 1,
                    _ => 1,
                };
                state.click = Some((Instant::now(), block.clone(), at.cell, clicks));
                shell.publish((self.on)(Action::Select(block.clone(), Select::Press(clicks), at)));
                state.press = Some(Press { block, reported: false, cell: at.cell });
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                let look = self.cache.look.get();
                let over = cursor.position_over(bounds).and_then(|p| Some((p, self.at(p, bounds)?)));
                if look.headers == Headers::OnHover {
                    let band = over.filter(|(p, pane)| self.band(state, pane, self.rect(pane, bounds), *p, now)).map(|(_, pane)| pane.block.as_str());
                    self.reveal_to(state, band, now, shell);
                }
                self.hover_link(state, over.map(|(p, _)| p), bounds, now, shell);
                if look.follow_mouse && state.press.is_none() && self.tab.keyboard {
                    let under = over.map(|(_, pane)| pane.block.clone());
                    if under != state.under {
                        if let Some((_, pane)) = over.filter(|(_, pane)| !pane.focused) {
                            shell.publish((self.on)(Action::Focus(pane.block.clone())));
                        }
                        state.under = under;
                    }
                }
                // Nothing else redraws this widget as the pointer goes from button to button.
                let hover = over.map(|(p, pane)| (pane.block.clone(), self.controls_at(state, pane, self.rect(pane, bounds), p, now).hit(p)));
                if hover != state.hover {
                    state.hover = hover;
                    shell.request_redraw();
                }
                let Some(press) = &mut state.press else { return };
                let Some(pane) = self.panes.iter().find(|p| p.block == press.block) else { return };
                let Some(at) = self.pointer(pane, self.rect(pane, bounds), *position) else { return };
                // A report per cell crossed, and a selection step per cell too: the core
                // places a selection by cell and half cell, from the position.
                if press.reported {
                    if at.cell != press.cell {
                        let report = Mouse::Drag(Button::Left);
                        shell.publish((self.on)(Action::Mouse(press.block.clone(), report, at.cell, mouse_mods(state.modifiers))));
                    }
                } else {
                    shell.publish((self.on)(Action::Select(press.block.clone(), Select::Drag, at)));
                }
                press.cell = at.cell;
            }
            Event::Mouse(mouse::Event::CursorLeft) => {
                self.reveal_to(state, None, now, shell);
                state.under = None;
                if state.hover.take().is_some() | state.link.take().is_some() {
                    shell.request_redraw();
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                if let Some((block, uri)) = state.pressed_link.take() {
                    let over = cursor.position_over(bounds).and_then(|p| {
                        let pane = self.at(p, bounds).filter(|pane| pane.block == block)?;
                        self.link_cell(state, pane, self.rect(pane, bounds), p, now)
                    });
                    if over.is_some_and(|(_, link)| link.uri == uri) {
                        shell.publish((self.on)(Action::OpenLink(uri)));
                    }
                    return;
                }
                let Some(press) = state.press.take() else { return };
                let Some(pane) = self.panes.iter().find(|p| p.block == press.block) else { return };
                let at = cursor
                    .position()
                    .and_then(|p| self.pointer(pane, self.rect(pane, bounds), p))
                    .unwrap_or(Pointer { cell: press.cell, position: (0.0, 0.0), cell_width: 1.0, height: 1.0 });
                shell.publish((self.on)(if press.reported {
                    Action::Mouse(press.block, Mouse::Release(Button::Left), at.cell, mouse_mods(state.modifiers))
                } else {
                    Action::Select(press.block, Select::Release, at)
                }));
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)) => {
                // Not captured: the pane menu around this widget opens on the release.
                let Some(p) = cursor.position_over(bounds) else { return };
                if let Some(pane) = self.at(p, bounds) {
                    shell.publish((self.on)(Action::Menu(pane.block.clone())));
                }
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Middle)) => {
                let Some(p) = cursor.position_over(bounds) else { return };
                let Some(pane) = self.at(p, bounds) else { return };
                let rect = self.rect(pane, bounds);
                let controls = self.controls_at(state, pane, rect, p, now);
                let Some(at) = self.pointer(pane, rect, p).filter(|_| !controls.covers(p)) else { return };
                if !self.tab.keyboard {
                    return;
                }
                shell.capture_event();
                let block = pane.block.clone();
                if Self::reports(pane, state.modifiers) {
                    let report = Mouse::Press(Button::Middle);
                    shell.publish((self.on)(Action::Mouse(block.clone(), report, at.cell, mouse_mods(state.modifiers))));
                    state.middle = Some((block, at.cell));
                } else {
                    shell.publish((self.on)(Action::PastePrimary(block)));
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Middle)) => {
                if let Some((block, cell)) = state.middle.take() {
                    let report = Mouse::Release(Button::Middle);
                    shell.publish((self.on)(Action::Mouse(block, report, cell, mouse_mods(state.modifiers))));
                }
            }
            Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
                let Some(p) = cursor.position_over(bounds) else { return };
                let Some(pane) = self.at(p, bounds) else { return };
                state.scroll += match delta {
                    mouse::ScrollDelta::Lines { y, .. } => -y * 3.0,
                    mouse::ScrollDelta::Pixels { y, .. } => -y / self.metrics.cell.height,
                };
                let lines = state.scroll.trunc();
                if lines == 0.0 {
                    return;
                }
                state.scroll -= lines;
                let at = self.pointer(pane, self.rect(pane, bounds), p);
                shell.publish((self.on)(if let Some(at) = at.filter(|_| Self::reports(pane, state.modifiers)) {
                    Action::Wheel(pane.block.clone(), at.cell.0, at.cell.1, lines as i32)
                } else {
                    Action::Scroll(pane.block.clone(), lines as isize)
                }));
                shell.capture_event();
            }
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &Rectangle,
        _: &Renderer,
    ) -> mouse::Interaction {
        let bounds = layout.bounds();
        if let Some(p) = cursor.position_over(bounds) {
            let Some(pane) = self.at(p, bounds) else { return mouse::Interaction::None };
            let rect = self.rect(pane, bounds);
            let state = tree.state.downcast_ref::<State>();
            let controls = self.controls_at(state, pane, rect, p, Instant::now());
            let link = state.link.as_ref().is_some_and(|h| h.block == pane.block);
            if controls.hit(p).is_some() || link {
                mouse::Interaction::Pointer
            } else if controls.covers(p) || Self::reports(pane, state.modifiers) {
                mouse::Interaction::None
            } else {
                mouse::Interaction::Text
            }
        } else {
            mouse::Interaction::None
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        _: &renderer::Style,
        layout: Layout<'_>,
        _: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        // What `update` last found under the pointer, the same state that asked for this frame.
        let state = tree.state.downcast_ref::<State>();
        let over = &state.hover;
        let now = Instant::now();
        let cursor_on = self.blinking().is_none_or(|i| blink_on(state.blink.unwrap_or(now), now, i));
        let look = self.cache.look.get();
        for pane in &self.panes {
            let rect = self.rect(pane, bounds);
            if look.compact {
                // The panes' own hairline, their text faintly over their background, so it shows
                // whatever the window's color behind the gap.
                let (ground, ink) = self.surface(pane, self.metrics.term, theme.cosmic());
                for line in split_rules(self.metrics, pane.rect, bounds, rect) {
                    let quad = renderer::Quad { bounds: line, ..Default::default() };
                    renderer.fill_quad(quad, Background::Color(Color { a: look.background_opacity, ..ground }));
                    renderer.fill_quad(quad, Background::Color(Color { a: 0.12, ..ink }));
                }
            }
            let Some(clip) = rect.intersection(viewport) else { continue };
            let hover = over.as_ref().filter(|(b, _)| *b == pane.block).map(|(_, s)| *s);
            let down = state.down_since.get(&pane.block).map_or(Duration::ZERO, Instant::elapsed);
            let notice = notice(pane.link, down);
            let controls = self.controls(state, pane, rect, now);
            let link = state.link.as_ref().filter(|h| h.block == pane.block).map(|h| &h.link);
            // A layer per pane keeps a wider server-sized grid from spilling into neighbours.
            renderer.with_layer(clip, |r| self.draw_pane(r, pane, rect, clip, theme, hover, notice, &controls, cursor_on, link));
            if state.drop.as_ref() == Some(&pane.block) {
                let c = theme.cosmic();
                let radius = if look.compact { [0.0; 4] } else { c.radius_m() };
                let border = Border { color: c.accent_color().into(), width: 2.0, radius: radius.into() };
                renderer.fill_quad(renderer::Quad { bounds: rect, border, ..Default::default() }, Background::Color(Color::TRANSPARENT));
            }
        }
        if let Some(h) = state.link.as_ref().filter(|h| h.tip(now)) {
            self.draw_link_tip(renderer, theme, h, bounds);
        }
    }
}

/// Map an iced key event to a copy-mode key, returning `None` for lone modifiers.
fn copy_key(key: &keyboard::Key, m: keyboard::Modifiers) -> Option<copy::Key> {
    use copy::NamedKey as N;
    use keyboard::{Key, key::Named};
    let (named, text) = match key {
        Key::Named(
            Named::Shift
            | Named::Control
            | Named::Alt
            | Named::AltGraph
            | Named::Super
            | Named::Meta
            | Named::Hyper
            | Named::CapsLock
            | Named::NumLock
            | Named::Fn,
        ) => return None,
        Key::Named(named) => (
            Some(match named {
                Named::Escape => N::Escape,
                Named::ArrowLeft => N::Left,
                Named::ArrowRight => N::Right,
                Named::ArrowUp => N::Up,
                Named::ArrowDown => N::Down,
                Named::Home => N::Home,
                Named::End => N::End,
                Named::PageUp => N::PageUp,
                Named::PageDown => N::PageDown,
                Named::Enter => N::Enter,
                Named::Backspace => N::Backspace,
                _ => N::Other,
            }),
            None,
        ),
        Key::Character(s) => {
            let mut chars = s.chars();
            (None, chars.next().filter(|_| chars.next().is_none()))
        }
        Key::Unidentified => (Some(N::Other), None),
    };
    Some(copy::key(named, text, m.control(), m.alt(), m.logo()))
}

fn notice(link: PaneLink, down: Duration) -> Option<&'static str> {
    match link {
        PaneLink::Live => None,
        PaneLink::NotTerminal => Some("Not a terminal · this app can't show it"),
        _ if down < PAUSE_GRACE => None,
        PaneLink::Paused => Some("Paused · last screen seen · keys are not sent"),
        PaneLink::Loading => Some("Connecting · no screen yet · keys are not sent"),
    }
}

pub(crate) fn text_width(text: &str, size: f32) -> f32 {
    use cosmic::iced::advanced::text::{self, Paragraph as _};
    let text = text::Text {
        content: text,
        bounds: Size::INFINITE,
        size: size.into(),
        line_height: text::LineHeight::default(),
        font: cosmic::font::default(),
        align_x: text::Alignment::Left,
        align_y: cosmic::iced::alignment::Vertical::Top,
        shaping: text::Shaping::Advanced,
        wrapping: text::Wrapping::None,
        ellipsize: text::Ellipsize::None,
    };
    <Renderer as text::Renderer>::Paragraph::with_text(text).min_width()
}

/// Max width for a link tooltip's text inside a pane of `room` width (accounting for 8 px margins
/// and 8 px padding on each side), or `None` if too narrow.
fn tip_text_width(text: f32, room: f32, size: f32) -> Option<f32> {
    Some(text.min(room - 32.0)).filter(|w| *w >= size)
}

/// Draw the white sweep animation across copied `spans` over [`SHINE`].
fn draw_shine(r: &mut Renderer, spans: &[Rectangle], elapsed: Duration, clip: Rectangle, cell: f32) {
    const STRIPS: usize = 12;
    let (Some(left), Some(right)) = (
        spans.iter().map(|s| s.x).min_by(f32::total_cmp),
        spans.iter().map(|s| s.x + s.width).max_by(f32::total_cmp),
    ) else {
        return;
    };
    let t = (elapsed.as_secs_f32() / SHINE.as_secs_f32()).clamp(0.0, 1.0);
    let t = if t < 0.5 { 4.0 * t * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(3) / 2.0 };
    let band = (cell * 6.0).max(48.0);
    let middle = left - band / 2.0 + (right - left + band) * t;
    let strip = band / STRIPS as f32;
    for span in spans {
        let Some(span) = span.intersection(&clip) else { continue };
        for i in 0..STRIPS {
            let x = middle - band / 2.0 + i as f32 * strip;
            let bounds = Rectangle { x, width: strip, ..span };
            let Some(bounds) = bounds.intersection(&span) else { continue };
            let from_middle = ((i as f32 + 0.5) / STRIPS as f32 - 0.5).abs() * 2.0;
            let light = Color { a: 0.5 * (1.0 - from_middle).powi(2), ..Color::WHITE };
            r.fill_quad(renderer::Quad { bounds, ..Default::default() }, Background::Color(light));
        }
    }
}

impl<M> Grid<'_, M> {
    #[allow(clippy::too_many_arguments)]
    fn draw_pane(
        &self,
        r: &mut Renderer,
        pane: &PaneView,
        rect: Rectangle,
        clip: Rectangle,
        theme: &Theme,
        // Over this pane, and over which of its buttons.
        hover: Option<Option<Hit>>,
        notice: Option<&str>,
        controls: &Controls,
        // A blinking cursor is in its shown half.
        cursor_on: bool,
        link: Option<&Link>,
    ) {
        let look = self.cache.look.get();
        let inset = self.inset();
        let m = self.pane_metrics(pane, rect);
        let c = theme.cosmic();
        let accent: Color = c.accent_color().into();
        let radius = if look.compact { [0.0; 4] } else { c.radius_m() };
        // One surface: the header sits on the terminal's own background.
        let (ground, ink) = self.surface(pane, m.term, c);
        let dim = if pane.focused { 1.0 } else { look.inactive_surface };
        let surface = Color { a: look.background_opacity * dim, ..ground };
        rounded(r, rect, surface, radius);
        let on = Color { a: if pane.focused { 1.0 } else { 0.62 }, ..ink };
        let header = if look.header() { HEADER } else { 0.0 };
        // Draw On hover headers later so they float over the terminal.
        let (fixed, floating) = if look.header() { (controls.header.as_ref(), None) } else { (None, controls.header.as_ref()) };
        if let Some(row) = fixed {
            self.draw_header(r, pane, rect, clip, theme, hover, (ground, ink), (row, &controls.buttons), None);
        }
        let body = Rectangle { y: rect.y + header, height: (rect.height - header).max(0.0), ..rect };
        let outline = |r: &mut Renderer| {
            // Accent border on focused pane when outlined, subtle hairline on unfocused cards.
            let line = match (pane.focused && look.outlined(), look.compact) {
                (true, _) => Some(Color { a: look.outline_opacity, ..accent }),
                (false, false) => Some(Color { a: 0.08, ..ink }),
                (false, true) => None,
            };
            if let Some(color) = line {
                let border = Border { color, width: 1.0, radius: radius.into() };
                r.fill_quad(renderer::Quad { bounds: rect, border, ..Default::default() }, Background::Color(Color::TRANSPARENT));
            }
        };
        let lower = [0.0, 0.0, radius[2], radius[3]];
        let copying = self.copy.as_ref().filter(|(b, _)| *b == pane.block).map(|(_, word)| word.as_str());
        // Veils, notices and floating chrome get a layer of their own: a layer draws its quads before
        // its text, so in the terminal's layer they would land under the words. A pane with no
        // screen yet still shows its notice.
        let overlay = |r: &mut Renderer| {
            r.with_layer(clip, |r| {
                if !pane.focused && look.inactive_text < 1.0 {
                    rounded(r, body, Color { a: 1.0 - look.inactive_text, ..ground }, lower);
                }
                // A pane being closed only dims: its program has ended, and words would flash.
                let closing = self.tab.closing || self.tab.closing_panes.contains(&pane.block);
                if closing {
                    rounded(r, body, Color { a: 0.45, ..Color::from(c.bg_color()) }, lower);
                } else if let Some(notice) = notice {
                    if pane.link == PaneLink::Paused {
                        rounded(r, body, Color { a: 0.45, ..Color::from(c.bg_color()) }, lower);
                        // Pattern and words, not just color: this screen is only the last one seen.
                        let mut y = body.y + 12.0;
                        while y < body.y + body.height {
                            fill(r, Rectangle { y, height: 1.0, ..body }, Color { a: 0.25, ..on });
                            y += 12.0;
                        }
                    }
                    let plate = Rectangle {
                        x: body.x + 12.0,
                        y: body.y + 12.0,
                        width: (body.width - 24.0).clamp(0.0, 300.0),
                        height: HEADER,
                    };
                    rounded(r, plate, c.primary_component_color().into(), c.radius_s());
                    use cosmic::iced::advanced::text::{self, Renderer as _};
                    r.fill_text(
                        text::Text {
                            content: notice.to_owned(),
                            bounds: plate.size(),
                            size: 12.0.into(),
                            line_height: text::LineHeight::default(),
                            font: cosmic::font::default(),
                            align_x: text::Alignment::Left,
                            align_y: cosmic::iced::alignment::Vertical::Center,
                            shaping: text::Shaping::Advanced,
                            wrapping: text::Wrapping::None,
                            ellipsize: text::Ellipsize::End(text::EllipsizeHeightLimit::Lines(1)),
                        },
                        Point::new(plate.x + 10.0, plate.center_y()),
                        on,
                        clip,
                    );
                }
                if let Some(row) = floating {
                    self.draw_header(r, pane, rect, clip, theme, hover, (ground, ink), (row, &controls.buttons), Some(radius));
                } else if let (Some(word), false) = (copying, look.header()) {
                    // Show copy-mode badge at top of pane when headers are hidden.
                    let width = (text_width(word, 11.0) + 16.0).min((body.width - 16.0).max(0.0));
                    if width >= BADGE_MIN {
                        let bounds = Rectangle { x: body.x + 8.0, y: body.y + 6.0, width, height: HEADER - 16.0 };
                        rounded(r, bounds, accent, c.radius_xl());
                        label(r, word, bounds.x + 8.0, bounds.center_y(), width - 12.0, 11.0, c.on_accent_color().into(), clip);
                    }
                }
                if let (None, Some(pill)) = (&controls.header, controls.cover) {
                    let mix = |g: f32, i: f32| g + (i - g) * 0.16;
                    let plate = Color::from_rgb(mix(ground.r, ink.r), mix(ground.g, ink.g), mix(ground.b, ink.b));
                    let border = Border { color: Color { a: 0.2, ..ink }, width: 1.0, radius: (pill.height / 2.0).into() };
                    r.fill_quad(renderer::Quad { bounds: pill, border, ..Default::default() }, Background::Color(plate));
                    self.draw_buttons(r, pane, &controls.buttons, hover, ink, [BUTTON / 2.0; 4], clip);
                }
                outline(r);
            });
        };
        let Some(frame) = &pane.frame else {
            overlay(r);
            return;
        };
        let origin = self.origin(rect);
        let visible = rows_in(inset.inner(rect).height, m.cell.height);
        // A pane someone else sized may be taller than our view: the core says which rows to show.
        let first = frame.first_row(visible);
        let cell = |col: usize, row: usize, cols: usize| Rectangle {
            x: origin.x + col as f32 * m.cell.width,
            y: origin.y + (row - first) as f32 * m.cell.height,
            width: cols as f32 * m.cell.width,
            height: m.cell.height,
        };
        let shown = frame.row_count().saturating_sub(first).min(visible);
        let edges = edges(frame, first, shown, look.fill);
        paint_edges(r, &edges, rect, body.y, origin, m.cell, usize::from(frame.cols()), radius, look.cell_opacity());
        let on_accent = Color::from(c.on_accent_color()).into_rgba8();
        let on_accent = u32::from_be_bytes([0, on_accent[0], on_accent[1], on_accent[2]]);
        let copy_cursor = frame.copy().filter(|_| copying.is_some()).map(|v| {
            let (x, y) = (usize::from(v.cursor.0), usize::from(v.cursor.1));
            (y, x, x + usize::from(v.wide))
        });
        let marks = self.cache.marks.get();
        let term = m.term;
        let paint = self.cache.paint(term);
        let guessed = pane.guess.chars().count();
        // Hide focused cursor during blink-off phase (unfocused cursors never blink).
        let cursor = frame.cursor().filter(|&(_, y)| {
            copying.is_none() && pane.live() && (cursor_on || !pane.focused) && (first..first + visible).contains(&(y as usize))
        });
        let shape = if term.cursor_force { term.cursor.shape() } else { frame.cursor_shape() };
        // Apply theme cursor_text only over the theme's own background so a program's or another
        // owner's background does not obscure it.
        let themed = marks.surface.is_none_or(|s| s == self.cache.ground(frame, term));
        let solid = cursor
            .filter(|_| pane.focused && shape == CursorShape::Block && themed)
            .zip(marks.cursor_text)
            .map(|((x, y), ink)| (y as usize, x as usize + guessed, ink));
        let inked = copy_cursor.map(|(y, a, b)| (y, a, b, on_accent)).or(solid.map(|(y, x, ink)| (y, x, x, ink)));
        let rows = self.cache.rows(&pane.block, frame, m, on_accent, inked);
        let corner = (m.cell.height / 4.0).min(4.0);
        // Drawn after the cursor so sprites layer like text.
        let mut sprites = Vec::new();
        for y in (first..frame.row_count()).take(visible) {
            let row: Vec<CellRef> = frame.row(y).collect();
            let mut x = 0;
            while x < row.len() {
                let key = |c: CellRef| (c.bg(), c.inverse());
                let (bg, inverse) = key(row[x]);
                let start = x;
                while x < row.len() && key(row[x]) == (bg, inverse) {
                    x += 1;
                }
                if bg != frame.bg() {
                    let a = if inverse { 1.0 } else { look.cell_opacity() };
                    fill(r, cell(start, y, x - start), Color { a, ..color(bg) });
                }
            }
            if let Some((a, b)) = frame.selection(y).filter(|_| !row.is_empty()) {
                // Batch contiguous cells sharing the same selection fill color.
                let end = b.min(row.len().saturating_sub(1));
                let mut x = a;
                while x <= end {
                    let tint = paint.cell(row[x]).0;
                    let start = x;
                    while x <= end && paint.cell(row[x]).0 == tint {
                        x += 1;
                    }
                    let tint = tint.map_or(Color { a: 0.35, ..accent }, color);
                    let round = if term.selection_rounded { corner } else { 0.0 };
                    rounded(r, cell(start, y, x - start), tint, [round; 4]);
                }
            }
            // Draw search highlights (tinted outline for all matches, solid accent for selected).
            for &(a, b, selected) in frame.search_row(y) {
                let (ground, width) = if selected { (accent, 0.0) } else { (Color { a: 0.18, ..accent }, 1.0) };
                let border = Border { color: accent, width, radius: 2.5.into() };
                let bounds = cell(a, y, b.saturating_sub(a) + 1);
                r.fill_quad(renderer::Quad { bounds, border, ..Default::default() }, Background::Color(ground));
            }
            if let Some((_, a, b)) = copy_cursor.filter(|c| c.0 == y) {
                let border = Border { radius: 2.5.into(), ..Default::default() };
                let bounds = cell(a, y, b + 1 - a);
                r.fill_quad(renderer::Quad { bounds, border, ..Default::default() }, Background::Color(accent));
            }
            if let Some((_, x, _)) = solid.filter(|c| c.0 == y) {
                let (block, radius) = cursor_mark(cell(x, y, 1), CursorShape::Block, term, m.scale, corner);
                rounded(r, block, color(frame.cursor_color()), [radius; 4]);
            }
            for piece in rows[y].pieces.iter() {
                r.fill_raw(Raw {
                    buffer: Arc::downgrade(&piece.buffer),
                    position: cell(piece.x, y, 1).position() + piece.nudge,
                    color: color(frame.fg()),
                    clip_bounds: clip,
                });
            }
            sprites.extend(rows[y].sprites.iter().map(|&(x, c, fg, faint)| (cell(x, y, 1), c, fg, faint)));
            for (x, c) in row.iter().enumerate() {
                let b = cell(x, y, 1);
                let line = |dy: f32| Rectangle { y: b.y + dy, height: 1.0, ..b };
                let c_line = color(c.underline_color());
                if c.underline() != Underline::None {
                    fill(r, line(m.cell.height - 2.0), c_line);
                    if c.underline() == Underline::Double {
                        fill(r, line(m.cell.height - 4.0), c_line);
                    }
                }
                if c.strikethrough() {
                    fill(r, line((m.cell.height / 2.0).round()), color(c.fg()));
                }
            }
        }
        // Underline the hovered link in its first cell's color.
        if let Some(link) = link {
            // The link was found on an earlier frame, which may have had more rows.
            let start = (usize::from(link.start.1) < frame.row_count())
                .then(|| frame.row(usize::from(link.start.1)).nth(usize::from(link.start.0)))
                .flatten();
            let ink = color(start.map_or(frame.fg(), |c| c.fg()));
            for (y, a, b) in link_spans(link, frame.cols(), first, visible) {
                let span = cell(usize::from(a), y + first, usize::from(b.saturating_sub(a)) + 1);
                fill(r, Rectangle { y: span.y + span.height - 2.0, height: 1.0, ..span }, ink);
            }
        }
        if let Some(shine) = self.shine.as_ref().filter(|s| s.block == pane.block && s.running(Instant::now())) {
            let spans: Vec<Rectangle> = (shine.spans.iter())
                .filter(|(y, ..)| (first..first + visible).contains(y))
                .map(|&(y, a, b)| cell(a, y, b.saturating_sub(a) + 1))
                .collect();
            draw_shine(r, &spans, shine.started.elapsed(), clip, m.cell.width);
        }
        if let Some((x, y)) = cursor {
            if guessed > 0 {
                // Underlined until the server confirms it.
                let span = cell(x as usize, y as usize, guessed);
                fill(r, span, ground);
                r.fill_raw(Raw {
                    buffer: Arc::downgrade(&self.cache.guess(&pane.block, &pane.guess, m)),
                    position: span.position(),
                    color: color(frame.fg()),
                    clip_bounds: clip,
                });
                let line = Rectangle { y: span.y + span.height - 2.0, height: 1.0, ..span };
                fill(r, line, Color { a: 0.5, ..color(frame.fg()) });
            }
            let b = cell(x as usize + guessed, y as usize, 1);
            let c = color(frame.cursor_color());
            if !pane.focused {
                let (_, radius) = cursor_mark(b, CursorShape::Block, term, m.scale, corner);
                r.fill_quad(
                    renderer::Quad {
                        bounds: b,
                        border: Border { color: c, width: 1.0, radius: radius.into() },
                        ..Default::default()
                    },
                    Background::Color(Color::TRANSPARENT),
                );
            } else if solid.is_none() {
                let (mark, radius) = cursor_mark(b, shape, term, m.scale, corner);
                // A block is translucent, so the glyph below stays readable without a second text pass.
                let ink = if matches!(shape, CursorShape::Bar | CursorShape::Underline) { c } else { Color { a: 0.6, ..c } };
                rounded(r, mark, ink, [radius; 4]);
            }
        }
        self.draw_sprites(r, &sprites, body, m);
        overlay(r);
    }

    /// Draw the "Ctrl+click to open" tooltip below the link (or above it on the bottom rows)
    /// showing the actual target URL.
    fn draw_link_tip(&self, r: &mut Renderer, theme: &Theme, h: &Hovered, bounds: Rectangle) {
        let Some(pane) = self.panes.iter().find(|p| p.block == h.block) else { return };
        let Some(frame) = &pane.frame else { return };
        let at = area(self.cache, self.metrics, pane, bounds);
        let (origin, cell) = (at.rect.position(), at.cell);
        let visible = rows_in(at.rect.height, cell.height);
        let spans = link_spans(&h.link, frame.cols(), at.first, visible);
        let (Some(top), Some(bottom)) = (spans.first(), spans.last()) else { return };
        let c = theme.cosmic();
        let (size, height) = (12.0, 24.0);
        let text = format!("Ctrl+click to open {}", h.link.uri);
        let Some(inner) = tip_text_width(text_width(&text, size), bounds.width, size) else { return };
        let width = inner + 16.0;
        let x = (origin.x + f32::from(top.1) * cell.width).min(bounds.x + bounds.width - width - 8.0).max(bounds.x + 8.0);
        let below = origin.y + (bottom.0 + 1) as f32 * cell.height + 4.0;
        let y = if below + height <= bounds.y + bounds.height {
            below
        } else {
            origin.y + top.0 as f32 * cell.height - height - 4.0
        };
        let tip = Rectangle { x, y, width, height };
        r.with_layer(bounds, |r| {
            use cosmic::iced::advanced::text::{self, Renderer as _};
            rounded(r, tip, c.palette.neutral_2.into(), c.radius_s());
            // Measure width so the full target URL is shown whenever it fits.
            let content = text::Text {
                content: text,
                bounds: Size::new(inner, height),
                size: size.into(),
                line_height: text::LineHeight::default(),
                font: cosmic::font::default(),
                align_x: text::Alignment::Left,
                align_y: cosmic::iced::alignment::Vertical::Center,
                shaping: text::Shaping::Advanced,
                wrapping: text::Wrapping::None,
                ellipsize: text::Ellipsize::End(text::EllipsizeHeightLimit::Lines(1)),
            };
            r.fill_text(content, Point::new(x + 8.0, y + height / 2.0), c.on_bg_color().into(), tip);
        });
    }

    /// Draw a pane header (`floating` carries the card corner radius when overlaying the terminal top).
    #[allow(clippy::too_many_arguments)]
    fn draw_header(
        &self,
        r: &mut Renderer,
        pane: &PaneView,
        rect: Rectangle,
        clip: Rectangle,
        theme: &Theme,
        hover: Option<Option<Hit>>,
        (ground, ink): (Color, Color),
        (row, buttons): (&HeaderRow, &[(Rectangle, Shortcut)]),
        floating: Option<[f32; 4]>,
    ) {
        let c = theme.cosmic();
        let accent: Color = c.accent_color().into();
        let middle = rect.y + HEADER / 2.0;
        if let Some(radius) = floating {
            let band = Rectangle { height: HEADER.min(rect.height), ..rect };
            rounded(r, band, ground, [radius[0], radius[1], 0.0, 0.0]);
            fill(r, Rectangle { y: band.y + band.height - 1.0, height: 1.0, ..band }, Color { a: 0.12, ..ink });
        }
        let on = Color { a: if pane.focused { 1.0 } else { 0.62 }, ..ink };
        let chip = Rectangle { x: rect.x + 10.0, y: rect.y + 8.0, width: 22.0, height: 18.0 };
        rounded(r, chip, self.identity.tint, c.radius_xs());
        label(r, &self.identity.monogram, chip.x + 3.0, middle, 20.0, 11.0, Color::WHITE, clip);
        if let Some(at) = row.icon {
            use cosmic::iced::advanced::svg::Renderer as _;
            let icon = crate::icons::of(&pane.program);
            // Every pane here is on screen, with the focused one's icon first, tinted for the
            // header's own ground (which follows terminal colors rather than the desktop theme).
            let tint = if self.cache.icons.get().1.colors(true, pane.focused) { icon.tint(lightness(ground) < lightness(ink)) } else { on };
            r.draw_svg(svg::Svg::new(icon.glyph_handle().clone()).color(tint), at, clip);
        }
        if let (Some((bounds, cut)), Some((_, word))) = (row.badge, &self.copy) {
            rounded(r, bounds, accent, c.radius_xl());
            label(r, word, bounds.x + 8.0, middle, cut, 11.0, c.on_accent_color().into(), clip);
        }
        label(r, &pane.title, row.title, middle, row.room, TITLE, on, clip);
        if let Some(chip) = row.chip {
            let lit = hover == Some(Some(Hit::Chip));
            rounded(r, chip, Color { a: if lit { 0.22 } else { 0.12 }, ..ink }, c.radius_xs());
            label(r, ZOOMED, chip.x + 7.0, middle, chip.width, 11.0, ink, clip);
        }
        if pane.state != rex_backend::AgentState::Idle {
            let color = crate::ui::color(pane.state, theme);
            label(r, crate::ui::shape(pane.state), self.header_end(rect) - 18.0, middle, 18.0, 12.0, color, clip);
        }
        // Quiet until wanted: the buttons show on the pane with the keyboard or under the pointer.
        if hover.is_some() || pane.focused || floating.is_some() {
            self.draw_buttons(r, pane, buttons, hover, ink, c.radius_s(), clip);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_buttons(
        &self,
        r: &mut Renderer,
        pane: &PaneView,
        buttons: &[(Rectangle, Shortcut)],
        hover: Option<Option<Hit>>,
        ink: Color,
        radius: [f32; 4],
        clip: Rectangle,
    ) {
        for &(b, s) in buttons {
            let can = self.can(pane, s);
            if can && hover == Some(Some(Hit::Button(s))) {
                rounded(r, b, Color { a: 0.1, ..ink }, radius);
            }
            glyph(r, b, s, pane.zoomed, Color { a: if can { 0.8 } else { 0.3 }, ..ink }, clip);
        }
    }
}

/// Computes cursor bounds and corner radius inside cell `b`. Bar and underline cursors snap
/// thickness to whole screen pixels (at least 1) and round into a pill, while blocks keep the
/// cell and use `corner`. Radius is 0 unless the cursor's Rounded corners is on.
fn cursor_mark(b: Rectangle, shape: CursorShape, term: TermLook, scale: f32, corner: f32) -> (Rectangle, f32) {
    let thick = (term.cursor_thickness.px() * scale).round().max(1.0) / scale;
    let (mark, radius) = match shape {
        CursorShape::Bar => (Rectangle { width: thick, ..b }, thick / 2.0),
        CursorShape::Underline => (Rectangle { y: b.y + b.height - thick, height: thick, ..b }, thick / 2.0),
        _ => (b, corner),
    };
    (mark, if term.cursor_rounded { radius } else { 0.0 })
}

fn fill(r: &mut Renderer, bounds: Rectangle, c: Color) {
    r.fill_quad(renderer::Quad { bounds, ..Default::default() }, Background::Color(c));
}

fn rounded(r: &mut Renderer, bounds: Rectangle, c: Color, radius: [f32; 4]) {
    let border = Border { radius: radius.into(), ..Default::default() };
    r.fill_quad(renderer::Quad { bounds, border, ..Default::default() }, Background::Color(c));
}

/// Relative luminance of an opaque color.
fn lightness(color: Color) -> f32 {
    let [r, g, b, _] = color.into_rgba8();
    crate::contrast::luminance(u32::from_be_bytes([0, r, g, b]))
}

/// Approximate character count of `size` that fits in `width`.
fn letters(width: f32, size: f32) -> usize {
    (width / (size * 0.56)).max(0.0) as usize
}

/// One line of header text, centred on `middle` and cut to `width`: the renderer wraps rather
/// than ellipsizes, whatever it is asked.
#[allow(clippy::too_many_arguments)]
fn label(r: &mut Renderer, text: &str, x: f32, middle: f32, width: f32, size: f32, color: Color, clip: Rectangle) {
    use cosmic::iced::advanced::text::{self, Renderer as _};
    // Room for no letter draws none: one would spill out of a narrow badge or header.
    let fit = letters(width, size);
    if fit == 0 {
        return;
    }
    r.fill_text(
        text::Text {
            content: rex_backend::plain(text, fit),
            bounds: Size::new(width + size * 2.0, HEADER),
            size: size.into(),
            line_height: text::LineHeight::default(),
            font: cosmic::font::default(),
            align_x: text::Alignment::Left,
            align_y: cosmic::iced::alignment::Vertical::Center,
            shaping: text::Shaping::Advanced,
            wrapping: text::Wrapping::None,
            ellipsize: text::Ellipsize::End(text::EllipsizeHeightLimit::Lines(1)),
        },
        Point::new(x, middle),
        color,
        clip,
    );
}

/// Extend edge cell colors into pane padding (matching Ghostty's `window-padding-color = extend`).
#[derive(Debug, Default, PartialEq)]
struct Edges {
    left: Vec<Option<u32>>,
    right: Vec<Option<u32>>,
    top: Vec<Option<u32>>,
    bottom: Vec<Option<u32>>,
}

/// Ghostty's Powerline glyphs for padding (`neverExtendBg`).
fn is_powerline(c: char) -> bool {
    matches!(c, '\u{e0b0}'..='\u{e0c8}' | '\u{e0ca}' | '\u{e0cc}'..='\u{e0d2}' | '\u{e0d4}')
}

fn edges(frame: &Frame, first: usize, shown: usize, fill: Fill) -> Edges {
    if fill == Fill::Off || shown == 0 {
        return Edges::default();
    }
    let own = |c: CellRef| (c.bg() != frame.bg()).then_some(c.bg());
    let rows = first..first + shown;
    let left = rows.clone().map(|y| frame.row(y).next().and_then(own)).collect();
    let right = rows.map(|y| frame.row(y).next_back().and_then(own)).collect();
    // Automatic skips top/bottom extension when the edge row contains the default background
    // (matching Ghostty's `neverExtendBg` on both screens). Even Always skips rows with Powerline
    // glyphs (matching Rex on macOS), since stretching around them notches status lines.
    let across = |y: usize| -> Vec<Option<u32>> {
        let powerline = frame.row(y).any(|c| c.text().chars().next().is_some_and(is_powerline));
        let plain = frame.row(y).any(|c| c.bg() == frame.bg());
        if powerline || (fill == Fill::Automatic && plain) {
            return Vec::new();
        }
        frame.row(y).map(own).collect()
    };
    Edges { left, right, top: across(first), bottom: across(first + shown - 1) }
}

/// Paint extended edge colors into pane padding starting at `top`, rounding card corners.
#[allow(clippy::too_many_arguments)]
fn paint_edges(r: &mut Renderer, e: &Edges, card: Rectangle, top: f32, origin: Point, cell: Size, cols: usize, radius: [f32; 4], a: f32) {
    let quad = |r: &mut Renderer, x: f32, y: f32, w: f32, h: f32, rgb: Option<u32>, radius: [f32; 4]| {
        if let Some(rgb) = rgb
            && w > 0.0
            && h > 0.0
        {
            rounded(r, Rectangle { x, y, width: w, height: h }, Color { a, ..color(rgb) }, radius);
        }
    };
    let (left, right, bottom) = (card.x, card.x + card.width, card.y + card.height);
    let end = origin.x + cols as f32 * cell.width;
    let below = origin.y + e.left.len() as f32 * cell.height;
    for (i, (l, rt)) in e.left.iter().zip(&e.right).enumerate() {
        let y = origin.y + i as f32 * cell.height;
        quad(r, left, y, origin.x - left, cell.height, *l, [0.0; 4]);
        quad(r, end, y, right - end, cell.height, *rt, [0.0; 4]);
    }
    let at_top = if top <= card.y { 1.0 } else { 0.0 };
    for (band, y, h, corners) in [
        (&e.top, top, origin.y - top, [radius[0] * at_top, radius[1] * at_top, 0.0, 0.0]),
        (&e.bottom, below, bottom - below, [0.0, 0.0, radius[2], radius[3]]),
    ] {
        for (x, rgb) in band.iter().enumerate() {
            quad(r, origin.x + x as f32 * cell.width, y, cell.width, h, *rgb, [0.0; 4]);
        }
        if let (Some(first), Some(last)) = (band.first(), band.last()) {
            quad(r, left, y, origin.x - left, h, *first, [corners[0], 0.0, 0.0, corners[3]]);
            quad(r, end, y, right - end, h, *last, [0.0, corners[1], corners[2], 0.0]);
        }
    }
}

impl<M> Grid<'_, M> {
    /// Draw cached cell sprites (quads for rects/circles, batched canvas geometry for paths).
    fn draw_sprites(&self, r: &mut Renderer, sprites: &[(Rectangle, char, u32, bool)], body: Rectangle, m: Metrics) {
        use cosmic::iced::{advanced::graphics::geometry::Renderer as _, widget::canvas};
        let s = m.scale;
        let (w, h) = ((m.cell.width * s).round(), (m.cell.height * s).round());
        let mut geometry: Option<canvas::Frame> = None;
        for &(b, c, fg, faint) in sprites {
            let ink = Color { a: if faint { 150.0 / 255.0 } else { 1.0 }, ..color(fg) };
            let at = |p: [f32; 2]| Point::new(b.x - body.x + p[0] / s, b.y - body.y + p[1] / s);
            let path = |segs: &[Seg]| {
                canvas::Path::new(|p| {
                    for seg in segs {
                        match *seg {
                            Seg::Move(to) => p.move_to(at(to)),
                            Seg::Line(to) => p.line_to(at(to)),
                            Seg::Cubic(a, c, to) => p.bezier_curve_to(at(a), at(c), at(to)),
                            Seg::Close => p.close(),
                        }
                    }
                })
            };
            for shape in self.cache.sprite(c, w, h, m.line).iter() {
                match shape {
                    Shape::Rect([x0, y0, x1, y1], a) => {
                        let bounds = Rectangle { x: b.x + x0 / s, y: b.y + y0 / s, width: (x1 - x0) / s, height: (y1 - y0) / s };
                        r.fill_quad(renderer::Quad { bounds, ..Default::default() }, Background::Color(Color { a: ink.a * a, ..ink }));
                    }
                    Shape::Circle { center, radius, ring } => {
                        let (x, y, radius) = (b.x + center[0] / s, b.y + center[1] / s, radius / s);
                        let bounds = Rectangle { x: x - radius, y: y - radius, width: 2.0 * radius, height: 2.0 * radius };
                        let (ground, border) = match *ring {
                            0.0 => (ink, Border { radius: radius.into(), ..Default::default() }),
                            ring => (Color::TRANSPARENT, Border { color: ink, width: ring / s, radius: radius.into() }),
                        };
                        r.fill_quad(renderer::Quad { bounds, border, ..Default::default() }, Background::Color(ground));
                    }
                    Shape::Fill(segs) => {
                        let frame = geometry.get_or_insert_with(|| canvas::Frame::new(&*r, body.size()));
                        frame.fill(&path(segs), ink);
                    }
                    Shape::Stroke { path: segs, width, round } => {
                        let cap = if *round { canvas::LineCap::Round } else { canvas::LineCap::Butt };
                        let stroke = canvas::Stroke::default().with_color(ink).with_width(width / s).with_line_cap(cap);
                        let frame = geometry.get_or_insert_with(|| canvas::Frame::new(&*r, body.size()));
                        frame.stroke(&path(segs), stroke);
                    }
                }
            }
        }
        if let Some(frame) = geometry {
            r.with_translation(Vector::new(body.x, body.y), |r| r.draw_geometry(frame.into_geometry()));
        }
    }
}

impl<'a, M: 'a> From<Grid<'a, M>> for cosmic::Element<'a, M> {
    fn from(grid: Grid<'a, M>) -> Self {
        Self::new(grid)
    }
}

/// Match app shortcuts (Ctrl+Shift, Ctrl+Alt, Shift+PageUp/PageDown) while leaving plain Ctrl keys to programs.
pub(crate) fn shortcut(key: &keyboard::key::Physical, m: keyboard::Modifiers) -> Option<Shortcut> {
    use keyboard::key::{Code, Physical};
    use rex_backend::Side;
    let Physical::Code(code) = key else { return None };
    if m.logo() {
        return None;
    }
    match (m.control(), m.shift(), m.alt()) {
        (false, true, false) => match code {
            Code::PageUp => Some(Shortcut::Page(false)),
            Code::PageDown => Some(Shortcut::Page(true)),
            _ => None,
        },
        (true, false, true) => match code {
            Code::ArrowLeft => Some(Shortcut::FocusPane(Side::Left)),
            Code::ArrowRight => Some(Shortcut::FocusPane(Side::Right)),
            Code::ArrowUp => Some(Shortcut::FocusPane(Side::Up)),
            Code::ArrowDown => Some(Shortcut::FocusPane(Side::Down)),
            Code::KeyD => Some(Shortcut::SplitDown),
            _ => None,
        },
        (true, false, false) => match code {
            Code::Equal | Code::NumpadAdd => Some(Shortcut::FontBigger),
            Code::Minus | Code::NumpadSubtract => Some(Shortcut::FontSmaller),
            Code::Digit0 | Code::Numpad0 => Some(Shortcut::FontReset),
            Code::Tab => Some(Shortcut::TabAcross(true)),
            Code::PageUp => Some(Shortcut::Tab(false)),
            Code::PageDown => Some(Shortcut::Tab(true)),
            Code::Comma => Some(Shortcut::Settings),
            _ => None,
        },
        (true, true, true) => match code {
            Code::KeyT => Some(Shortcut::RevealToolbar),
            _ => None,
        },
        (true, true, false) => Some(match code {
            // Ctrl++ on keyboards where + is Shift+=.
            Code::Equal => Shortcut::FontBigger,
            Code::Tab => Shortcut::TabAcross(false),
            Code::PageUp => Shortcut::MoveTab(false),
            Code::PageDown => Shortcut::MoveTab(true),
            Code::ArrowUp => Shortcut::Prompt(true),
            Code::ArrowDown => Shortcut::Prompt(false),
            Code::Space => Shortcut::PaneMenu,
            Code::KeyR => Shortcut::Reconnect,
            Code::KeyB => Shortcut::Sidebar,
            Code::KeyX => Shortcut::CopyMode,
            Code::KeyC => Shortcut::Copy,
            Code::KeyV => Shortcut::Paste,
            Code::KeyT => Shortcut::NewTab,
            Code::KeyD => Shortcut::SplitRight,
            // Kept alongside Ctrl+Alt+D for splitting down.
            Code::KeyE => Shortcut::SplitDown,
            Code::KeyW => Shortcut::ClosePane,
            Code::Enter => Shortcut::Zoom,
            Code::KeyA => Shortcut::Agents,
            Code::KeyN => Shortcut::NewSession,
            Code::KeyK => Shortcut::Sessions,
            Code::KeyP => Shortcut::Palette,
            Code::KeyF => Shortcut::Find,
            Code::Digit1 => Shortcut::Number(1),
            Code::Digit2 => Shortcut::Number(2),
            Code::Digit3 => Shortcut::Number(3),
            Code::Digit4 => Shortcut::Number(4),
            Code::Digit5 => Shortcut::Number(5),
            Code::Digit6 => Shortcut::Number(6),
            Code::Digit7 => Shortcut::Number(7),
            Code::Digit8 => Shortcut::Number(8),
            Code::Digit9 => Shortcut::Number(9),
            _ => return None,
        }),
        _ => None,
    }
}

pub(crate) struct KeyRow {
    pub group: &'static str,
    pub label: &'static str,
    keys: Keys,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mods {
    Ctrl,
    CtrlShift,
    CtrlAlt,
    CtrlAltShift,
    Shift,
}

impl Mods {
    #[cfg(test)]
    fn held(self) -> keyboard::Modifiers {
        use keyboard::Modifiers as M;
        match self {
            Mods::Ctrl => M::CTRL,
            Mods::CtrlShift => M::CTRL | M::SHIFT,
            Mods::CtrlAlt => M::CTRL | M::ALT,
            Mods::CtrlAltShift => M::CTRL | M::ALT | M::SHIFT,
            Mods::Shift => M::SHIFT,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Mods::Ctrl => "Ctrl+",
            Mods::CtrlShift => "Ctrl+Shift+",
            Mods::CtrlAlt => "Ctrl+Alt+",
            Mods::CtrlAltShift => "Ctrl+Alt+Shift+",
            Mods::Shift => "Shift+",
        }
    }
}

enum Keys {
    /// Verified against [`shortcut`] by tests.
    Press(Shortcut, keyboard::key::Code, Mods),
    /// Display-only shortcut labels for the session menu and copy mode.
    Text(&'static str),
}

impl KeyRow {
    pub fn keys(&self) -> String {
        use keyboard::key::Code;
        let (s, code, mods) = match self.keys {
            Keys::Press(s, code, mods) => (s, code, mods),
            Keys::Text(keys) => return keys.to_owned(),
        };
        let key = match (s, code) {
            (Shortcut::Number(_), _) => "1…9",
            (Shortcut::FocusPane(_), _) => "Arrows",
            (_, Code::Equal) => "=",
            (_, Code::Minus) => "-",
            (_, Code::Digit0) => "0",
            (_, Code::Comma) => ",",
            (_, Code::PageUp) => "Page Up",
            (_, Code::PageDown) => "Page Down",
            (_, Code::ArrowUp) => "↑",
            (_, Code::ArrowDown) => "↓",
            (_, other) => return format!("{}{}", mods.name(), format!("{other:?}").trim_start_matches("Key")),
        };
        format!("{}{key}", mods.name())
    }
}

pub(crate) fn keys_for(s: Shortcut) -> Option<String> {
    KEY_ROWS.iter().find(|r| matches!(r.keys, Keys::Press(p, ..) if p == s)).map(KeyRow::keys)
}

/// Shortcut list for the Keyboard shortcuts page (tested against [`shortcut`]).
pub(crate) const KEY_ROWS: &[KeyRow] = {
    use Mods::{Ctrl, CtrlAlt, CtrlAltShift, CtrlShift, Shift};
    use keyboard::key::Code;
    use rex_backend::Side;
    const fn row(group: &'static str, label: &'static str, s: Shortcut, code: Code, mods: Mods) -> KeyRow {
        KeyRow { group, label, keys: Keys::Press(s, code, mods) }
    }
    const fn menu(label: &'static str, keys: &'static str) -> KeyRow {
        KeyRow { group: "In the session menu", label, keys: Keys::Text(keys) }
    }
    const fn copy(label: &'static str, keys: &'static str) -> KeyRow {
        KeyRow { group: "In copy mode", label, keys: Keys::Text(keys) }
    }
    const T: &str = "Terminal";
    const P: &str = "Tabs and panes";
    const S: &str = "Sessions";
    const W: &str = "Window";
    &[
        row(T, "Copy", Shortcut::Copy, Code::KeyC, CtrlShift),
        row(T, "Paste", Shortcut::Paste, Code::KeyV, CtrlShift),
        row(T, "Find", Shortcut::Find, Code::KeyF, CtrlShift),
        row(T, "Copy mode", Shortcut::CopyMode, Code::KeyX, CtrlShift),
        row(T, "Previous prompt", Shortcut::Prompt(true), Code::ArrowUp, CtrlShift),
        row(T, "Next prompt", Shortcut::Prompt(false), Code::ArrowDown, CtrlShift),
        row(T, "Scroll up a page", Shortcut::Page(false), Code::PageUp, Shift),
        row(T, "Scroll down a page", Shortcut::Page(true), Code::PageDown, Shift),
        row(T, "Reconnect terminal", Shortcut::Reconnect, Code::KeyR, CtrlShift),
        row(T, "Larger text", Shortcut::FontBigger, Code::Equal, Ctrl),
        row(T, "Smaller text", Shortcut::FontSmaller, Code::Minus, Ctrl),
        row(T, "Default text size", Shortcut::FontReset, Code::Digit0, Ctrl),
        row(P, "New tab", Shortcut::NewTab, Code::KeyT, CtrlShift),
        row(P, "Next tab", Shortcut::Tab(true), Code::PageDown, Ctrl),
        row(P, "Previous tab", Shortcut::Tab(false), Code::PageUp, Ctrl),
        row(P, "Next tab across hosts", Shortcut::TabAcross(true), Code::Tab, Ctrl),
        row(P, "Previous tab across hosts", Shortcut::TabAcross(false), Code::Tab, CtrlShift),
        row(P, "Move tab right", Shortcut::MoveTab(true), Code::PageDown, CtrlShift),
        row(P, "Move tab left", Shortcut::MoveTab(false), Code::PageUp, CtrlShift),
        row(P, "Go to tab 1 to 9", Shortcut::Number(1), Code::Digit1, CtrlShift),
        row(P, "Split right", Shortcut::SplitRight, Code::KeyD, CtrlShift),
        row(P, "Split down", Shortcut::SplitDown, Code::KeyD, CtrlAlt),
        row(P, "Focus the pane beside", Shortcut::FocusPane(Side::Left), Code::ArrowLeft, CtrlAlt),
        row(P, "Zoom or restore pane", Shortcut::Zoom, Code::Enter, CtrlShift),
        row(P, "Pane commands", Shortcut::PaneMenu, Code::Space, CtrlShift),
        row(P, "Close pane", Shortcut::ClosePane, Code::KeyW, CtrlShift),
        row(S, "Session menu", Shortcut::Sessions, Code::KeyK, CtrlShift),
        row(S, "New session", Shortcut::NewSession, Code::KeyN, CtrlShift),
        row(S, "Inbox", Shortcut::Agents, Code::KeyA, CtrlShift),
        row(S, "Command palette", Shortcut::Palette, Code::KeyP, CtrlShift),
        row(W, "Settings", Shortcut::Settings, Code::Comma, Ctrl),
        row(W, "Show or hide the sidebar", Shortcut::Sidebar, Code::KeyB, CtrlShift),
        row(W, "Reveal toolbar", Shortcut::RevealToolbar, Code::KeyT, CtrlAltShift),
        menu("Open session 1 to 9", "Ctrl+Shift+1…9"),
        menu("Move the highlight", "↑ ↓"),
        menu("Move the highlight (Vim motions)", "Ctrl+K Ctrl+J"),
        menu("Open or create the highlighted row", "Enter"),
        menu("Close the menu", "Esc"),
        copy("Move", "h j k l or arrows"),
        copy("By word", "w b e, W B E"),
        copy("Line start, first character, line end", "0 ^ $"),
        copy("Top, middle, bottom of the screen", "H M L"),
        copy("First line, last line, line n", "gg G ngg"),
        copy("Half page, page", "Ctrl+U Ctrl+D, Ctrl+B Ctrl+F"),
        copy("Repeat", "A count first, as 5j"),
        copy("Select characters, lines, a block", "v V Ctrl+V"),
        copy("Swap the selection's ends", "o"),
        copy("Copy the selection", "y or Enter"),
        copy("Copy lines", "yy Y, 5yy"),
        copy("Search down, up", "/ ?"),
        copy("Next, previous match", "n N"),
        copy("Cancel, leave copy mode", "Esc q"),
    ]
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shortcuts_page_names_every_shortcut_by_the_keys_that_press_it() {
        use keyboard::key::Physical;
        use rex_backend::Side;
        let pressed = |row: &KeyRow| match row.keys {
            Keys::Press(s, ..) => Some(s),
            Keys::Text(_) => None,
        };
        for row in KEY_ROWS {
            if let Keys::Press(wanted, code, mods) = row.keys {
                assert_eq!(shortcut(&Physical::Code(code), mods.held()), Some(wanted), "{}", row.label);
            }
        }
        let named = |label: &str| KEY_ROWS.iter().find(|r| r.label == label).unwrap().keys();
        assert_eq!(named("Copy"), "Ctrl+Shift+C");
        assert_eq!(named("Larger text"), "Ctrl+=");
        assert_eq!(named("Go to tab 1 to 9"), "Ctrl+Shift+1…9");
        assert_eq!(named("Zoom or restore pane"), "Ctrl+Shift+Enter");
        assert_eq!(named("Move the highlight"), "↑ ↓");
        assert_eq!(named("Next tab"), "Ctrl+Page Down");
        assert_eq!(named("Previous tab across hosts"), "Ctrl+Shift+Tab");
        assert_eq!(named("Split down"), "Ctrl+Alt+D");
        assert_eq!(named("Focus the pane beside"), "Ctrl+Alt+Arrows");
        assert_eq!(named("Previous prompt"), "Ctrl+Shift+↑");
        assert_eq!(named("Scroll up a page"), "Shift+Page Up");
        assert_eq!(named("Settings"), "Ctrl+,");
        assert_eq!(named("Pane commands"), "Ctrl+Shift+Space");
        assert_eq!(keys_for(Shortcut::Palette).as_deref(), Some("Ctrl+Shift+P"));
        assert_eq!(keys_for(Shortcut::Number(1)).as_deref(), Some("Ctrl+Shift+1…9"));
        let every = [
            Shortcut::Copy, Shortcut::Paste, Shortcut::NewTab, Shortcut::SplitRight, Shortcut::SplitDown, Shortcut::Zoom,
            Shortcut::ClosePane, Shortcut::Agents, Shortcut::FontBigger, Shortcut::FontSmaller,
            Shortcut::FontReset, Shortcut::Number(1), Shortcut::NewSession, Shortcut::Sessions, Shortcut::Palette,
            Shortcut::Find, Shortcut::Tab(true), Shortcut::Tab(false), Shortcut::TabAcross(true),
            Shortcut::TabAcross(false), Shortcut::MoveTab(true), Shortcut::MoveTab(false), Shortcut::FocusPane(Side::Left),
            Shortcut::Page(true), Shortcut::Page(false), Shortcut::Prompt(true), Shortcut::Prompt(false),
            Shortcut::PaneMenu, Shortcut::Reconnect, Shortcut::Settings, Shortcut::Sidebar, Shortcut::CopyMode,
            Shortcut::RevealToolbar,
        ];
        for s in every {
            // Exhaustive match ensures every Shortcut variant is checked here.
            match s {
                Shortcut::Copy | Shortcut::Paste | Shortcut::NewTab | Shortcut::SplitRight | Shortcut::SplitDown
                | Shortcut::Zoom | Shortcut::ClosePane | Shortcut::Agents | Shortcut::FontBigger
                | Shortcut::FontSmaller | Shortcut::FontReset | Shortcut::Number(_) | Shortcut::NewSession
                | Shortcut::Sessions | Shortcut::Palette | Shortcut::Find | Shortcut::Tab(_) | Shortcut::TabAcross(_)
                | Shortcut::MoveTab(_) | Shortcut::FocusPane(_) | Shortcut::Page(_) | Shortcut::Prompt(_)
                | Shortcut::PaneMenu | Shortcut::Reconnect | Shortcut::Settings | Shortcut::Sidebar
                | Shortcut::CopyMode | Shortcut::RevealToolbar => {}
            }
            assert!(KEY_ROWS.iter().any(|r| pressed(r) == Some(s)), "{s:?} is not on the page");
        }
    }

    #[test]
    fn the_font_list_is_sorted_once_each_and_leaves_out_the_icon_font() {
        let faces = [
            ("Noto Sans Mono", true), ("berkeley Mono", true), ("Berkeley Mono", true), ("Berkeley Mono", false),
            ("Noto Sans", false), (SYMBOLS_FAMILY, true), ("", true), ("Fira Code", true), ("Fira Code", true),
        ];
        assert_eq!(family_names(faces.into_iter(), false), ["Berkeley Mono", "berkeley Mono", "Fira Code", "Noto Sans Mono"]);
        assert_eq!(family_names(faces.into_iter(), true), ["Berkeley Mono", "berkeley Mono", "Fira Code", "Noto Sans", "Noto Sans Mono"]);
    }

    #[test]
    fn only_a_pane_that_showed_a_screen_is_called_paused() {
        let long = PAUSE_GRACE * 2;
        assert_eq!(notice(PaneLink::Live, long), None);
        assert_eq!(notice(PaneLink::Paused, Duration::ZERO), None, "not while a reconnect could hide it");
        assert_eq!(notice(PaneLink::Loading, Duration::ZERO), None);
        assert!(notice(PaneLink::Paused, long).is_some_and(|t| t.starts_with("Paused · last screen seen")));
        assert!(notice(PaneLink::Loading, long).is_some_and(|t| t.starts_with("Connecting") && !t.contains("last screen")));
        assert!(notice(PaneLink::NotTerminal, Duration::ZERO).is_some_and(|t| t.starts_with("Not a terminal")));
    }

    #[test]
    fn font_keys_are_the_cores_and_ctrl_underscore_reaches_the_shell() {
        use keyboard::key::{Code, Physical};
        let (ctrl, shift) = (keyboard::Modifiers::CTRL, keyboard::Modifiers::CTRL | keyboard::Modifiers::SHIFT);
        let at = |c, m| shortcut(&Physical::Code(c), m);
        assert_eq!(at(Code::Equal, ctrl), Some(Shortcut::FontBigger));
        assert_eq!(at(Code::Equal, shift), Some(Shortcut::FontBigger), "Ctrl++");
        assert_eq!(at(Code::Minus, ctrl), Some(Shortcut::FontSmaller));
        assert_eq!(at(Code::Digit0, ctrl), Some(Shortcut::FontReset));
        assert_eq!(at(Code::Minus, shift), None, "Ctrl+_ is undo in fish and bash");
        assert_eq!(at(Code::Digit0, shift), None);
        // The rest stay Ctrl+Shift, so Ctrl+D and friends still reach the program.
        assert_eq!(at(Code::KeyD, ctrl), None);
        assert_eq!(at(Code::Minus, keyboard::Modifiers::empty()), None);
    }

    /// The core's Linux defaults (rex-rune `keymap::defaults_for`), less Ctrl+K: the session menu
    /// keeps Ctrl+Shift+K so Ctrl+K stays the shell's.
    #[test]
    fn the_cores_linux_keys_press_their_actions_and_plain_keys_reach_programs() {
        use keyboard::{
            Modifiers as M,
            key::{Code, Physical},
        };
        use rex_backend::Side;
        let at = |c, m| shortcut(&Physical::Code(c), m);
        let (cs, ca) = (M::CTRL | M::SHIFT, M::CTRL | M::ALT);
        for (code, held, wanted) in [
            (Code::KeyP, cs, Shortcut::Palette),
            (Code::KeyN, cs, Shortcut::NewSession),
            (Code::KeyT, cs, Shortcut::NewTab),
            (Code::KeyW, cs, Shortcut::ClosePane),
            (Code::Tab, M::CTRL, Shortcut::TabAcross(true)),
            (Code::Tab, cs, Shortcut::TabAcross(false)),
            (Code::PageUp, M::CTRL, Shortcut::Tab(false)),
            (Code::PageDown, M::CTRL, Shortcut::Tab(true)),
            (Code::Enter, cs, Shortcut::Zoom),
            (Code::Space, cs, Shortcut::PaneMenu),
            (Code::KeyC, cs, Shortcut::Copy),
            (Code::KeyV, cs, Shortcut::Paste),
            (Code::KeyX, cs, Shortcut::CopyMode),
            (Code::KeyF, cs, Shortcut::Find),
            (Code::ArrowUp, cs, Shortcut::Prompt(true)),
            (Code::ArrowDown, cs, Shortcut::Prompt(false)),
            (Code::KeyR, cs, Shortcut::Reconnect),
            (Code::KeyB, cs, Shortcut::Sidebar),
            (Code::Comma, M::CTRL, Shortcut::Settings),
            (Code::NumpadAdd, M::CTRL, Shortcut::FontBigger),
            (Code::NumpadSubtract, M::CTRL, Shortcut::FontSmaller),
            (Code::Numpad0, M::CTRL, Shortcut::FontReset),
            (Code::KeyD, cs, Shortcut::SplitRight),
            (Code::KeyD, ca, Shortcut::SplitDown),
            (Code::ArrowLeft, ca, Shortcut::FocusPane(Side::Left)),
            (Code::ArrowRight, ca, Shortcut::FocusPane(Side::Right)),
            (Code::ArrowUp, ca, Shortcut::FocusPane(Side::Up)),
            (Code::ArrowDown, ca, Shortcut::FocusPane(Side::Down)),
            (Code::PageUp, cs, Shortcut::MoveTab(false)),
            (Code::PageDown, cs, Shortcut::MoveTab(true)),
            (Code::PageUp, M::SHIFT, Shortcut::Page(false)),
            (Code::PageDown, M::SHIFT, Shortcut::Page(true)),
        ] {
            assert_eq!(at(code, held), Some(wanted), "{code:?} {held:?}");
        }
        for (code, held) in [
            (Code::KeyK, M::CTRL),
            (Code::KeyR, M::CTRL),
            (Code::KeyW, M::CTRL),
            (Code::KeyX, M::CTRL),
            (Code::Space, M::CTRL),
            (Code::ArrowLeft, M::CTRL),
            (Code::ArrowUp, M::SHIFT),
            (Code::Period, M::ALT),
            (Code::PageUp, M::empty()),
            (Code::Tab, M::SHIFT),
            (Code::KeyD, cs | M::ALT),
            (Code::ArrowLeft, ca | M::SHIFT),
            (Code::KeyC, cs | M::LOGO),
        ] {
            assert_eq!(at(code, held), None, "{code:?} {held:?} reaches the program");
        }
    }

    #[test]
    fn session_keys_take_ctrl_shift_and_leave_ctrl_digits_to_programs() {
        use keyboard::key::{Code, Physical};
        let (ctrl, shift) = (keyboard::Modifiers::CTRL, keyboard::Modifiers::CTRL | keyboard::Modifiers::SHIFT);
        let at = |c, m| shortcut(&Physical::Code(c), m);
        assert_eq!(at(Code::Digit1, shift), Some(Shortcut::Number(1)));
        assert_eq!(at(Code::Digit9, shift), Some(Shortcut::Number(9)));
        assert_eq!(at(Code::KeyN, shift), Some(Shortcut::NewSession));
        assert_eq!(at(Code::KeyK, shift), Some(Shortcut::Sessions));
        for code in [Code::Digit1, Code::Digit2, Code::Digit3, Code::Digit9, Code::KeyN, Code::KeyK] {
            assert_eq!(at(code, ctrl), None, "{code:?} with Ctrl alone reaches the program");
            assert_eq!(at(code, shift | keyboard::Modifiers::ALT), None);
        }
        assert_eq!(at(Code::Digit0, shift), None, "Ctrl+) reaches the program");
    }

    #[test]
    fn a_long_run_stays_on_the_cell_grid() {
        use crate::look::SpacingUnit;
        let spaced = |spacing, spacing_unit| TermLook { spacing, spacing_unit, ..TermLook::default() };
        let looks = [TermLook::default(), spaced(2, SpacingUnit::Points), spaced(-1, SpacingUnit::Points), spaced(15, SpacingUnit::Percent)];
        let sizes = [(10.0, 1.0), (12.0, 1.0), (14.0, 1.5), (15.5, 1.25), (20.0, 2.0), (13.0, 1.5)];
        for (wanted, scale, term) in sizes.into_iter().flat_map(|(w, s)| looks.map(|t| (w, s, t))) {
            let m = Metrics::measure(wanted, scale, term);
            for v in [m.cell.width, m.cell.height] {
                assert!(((v * scale) - (v * scale).round()).abs() < 1e-3, "{wanted}@{scale}: {m:?}");
            }
            let mut fonts = font_system().write().unwrap();
            let fonts = fonts.raw();
            let mut buffer = ct::Buffer::new(fonts, ct::Metrics::new(m.size, m.cell.height));
            buffer.set_wrap(ct::Wrap::None);
            buffer.set_text(&"M".repeat(200), &text_attrs(&m), ct::Shaping::Advanced, None);
            buffer.shape_until_scroll(fonts, false);
            let width = buffer.layout_runs().next().unwrap().line_w;
            assert!((width - 200.0 * m.cell.width).abs() < 1.0, "{wanted}: {width} vs {m:?}");
        }
        let plain = Metrics::measure(14.0, 1.0, TermLook::default());
        let wide = Metrics::measure(14.0, 1.0, spaced(2, SpacingUnit::Points));
        assert!(wide.cell.width > plain.cell.width && wide.size == 14.0, "spacing widens the cell, not the text");
        let tall = Metrics::measure(14.0, 1.0, TermLook { line_height: 50, ..TermLook::default() });
        assert!(tall.cell.height > plain.cell.height * 1.4 && tall.cell.width == plain.cell.width);
    }

    #[test]
    fn compact_split_rules_fill_every_gap_once() {
        let look = PaneLook { compact: true, ..PaneLook::default() };
        let layouts: [&[[f64; 4]]; 3] = [
            &[[0.0, 0.0, 0.5, 0.5], [0.5, 0.0, 0.5, 0.5], [0.0, 0.5, 0.5, 0.5], [0.5, 0.5, 0.5, 0.5]],
            &[[0.0, 0.0, 0.4, 1.0], [0.4, 0.0, 0.6, 0.3], [0.4, 0.3, 0.6, 0.7]],
            &[[0.0, 0.0, 1.0 / 3.0, 1.0], [1.0 / 3.0, 0.0, 1.0 / 3.0, 1.0], [2.0 / 3.0, 0.0, 1.0 / 3.0, 1.0]],
        ];
        for scale in [1.0, 1.5, 2.0] {
            let m = Metrics { size: 14.0, cell: Size::new(8.0, 18.0), scale, line: 1.0, icon: 12.0, letter: 0.0, term: TermLook::default(), weights: None };
            let b = Rectangle::new(Point::new(10.0, 20.0), Size::new(301.0, 199.0));
            for layout in layouts {
                let mut drawn = Vec::new();
                for &at in layout {
                    let rect = pane_rect(m, &look, at, b);
                    drawn.extend(split_rules(m, at, b, rect));
                    drawn.push(rect);
                }
                // Every screen pixel of the panes' area is a pane or a rule, and only one.
                let px = |n: f32| (n * scale) as usize;
                for row in px(b.y)..px(b.y + b.height) {
                    for col in px(b.x)..px(b.x + b.width) {
                        let at = Point::new((col as f32 + 0.5) / scale, (row as f32 + 0.5) / scale);
                        let hits = drawn.iter().filter(|r| r.contains(at)).count();
                        assert_eq!(hits, 1, "pixel {col},{row} at scale {scale} in {layout:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn the_pointer_finds_its_cell_and_a_drag_past_the_edge_stays_on_the_grid() {
        let panes = rex_backend::demo::Demo::new().panes();
        let pane = panes[0].clone();
        let frame = pane.frame.clone().unwrap();
        let cache = Cache::default();
        let m = Metrics { size: 14.0, cell: Size::new(8.0, 18.0), scale: 1.0, line: 1.0, icon: 12.0, letter: 0.0, term: TermLook::default(), weights: None };
        let tab = Tab { keyboard: true, closing: false, closing_panes: Vec::new(), panes: 2, last: false, active: true };
        let grid = Grid::new(panes, Identity { monogram: "AB".into(), tint: Color::BLACK }, tab, &cache, m, |a| a);
        let rect = Rectangle { x: 100.0, y: 50.0, width: 800.0, height: 600.0 };
        let inset = inset(&PaneLook::default());
        let origin = Point::new(rect.x + inset.x, rect.y + inset.top);
        let at = |dx: f32, dy: f32| grid.pointer(&pane, rect, Point::new(origin.x + dx, origin.y + dy)).unwrap();
        let visible = (inset.inner(rect).height / 18.0).floor() as usize;
        let first = frame.first_row(visible) as u16;
        assert_eq!(at(0.0, 0.0).cell, (0, first));
        assert_eq!(at(8.0 * 3.0 + 7.9, 18.0 * 2.0 + 1.0).cell, (3, first + 2));
        assert_eq!(at(28.5, 0.0).position, (28.5, 0.0));
        // Past the top-left and the bottom-right, the cell stops at the grid's edge.
        let above = at(-50.0, -40.0);
        assert_eq!((above.cell, above.position), ((0, first), (-50.0, -40.0)));
        let below = at(1e4, 1e4).cell;
        assert_eq!(below.0, frame.cols() - 1);
        assert!(below.1 < frame.rows() && usize::from(below.1 - first) < visible);
    }

    #[test]
    fn a_drag_rings_the_pane_under_it_only_while_the_drop_zone_holds_it() {
        let panes = rex_backend::demo::Demo::new().panes();
        let cache = Cache::default();
        let m = Metrics { size: 14.0, cell: Size::new(8.0, 18.0), scale: 1.0, line: 1.0, icon: 12.0, letter: 0.0, term: TermLook::default(), weights: None };
        let tab = Tab { keyboard: true, closing: false, closing_panes: Vec::new(), panes: 2, last: false, active: true };
        let grid = Grid::new(panes, Identity { monogram: "AB".into(), tint: Color::BLACK }, tab, &cache, m, |a| a).drops(Some(7));
        let bounds = Rectangle { x: 0.0, y: 0.0, width: 1200.0, height: 800.0 };
        let first = grid.panes.first().map(|p| p.block.clone());
        let over = OfferEvent::Motion { x: 20.0, y: 40.0 };
        let mut state = State::default();
        assert_eq!(grid.drag(&mut state, Some(7), &over, bounds), None);
        assert_eq!(state.drop, first, "the zone's offer rings the pane under it");
        assert_eq!(grid.drag(&mut state, Some(7), &OfferEvent::Drop, bounds), first, "and the drop names it");
        assert_eq!(state.drop, None);
        grid.drag(&mut state, Some(3), &over, bounds);
        assert_eq!(state.drop, None, "another target's offer");
        assert_eq!(grid.drag(&mut state, Some(3), &OfferEvent::Drop, bounds), None);
        grid.drag(&mut state, Some(7), &over, bounds);
        grid.drag(&mut state, Some(7), &OfferEvent::LeaveDestination, bounds);
        assert_eq!((state.drop.clone(), grid.drag(&mut state, Some(7), &OfferEvent::Drop, bounds)), (None, None));
        let closed = Grid { drops: None, ..grid };
        closed.drag(&mut state, Some(7), &over, bounds);
        assert_eq!(state.drop, None, "nothing rings while a popup or copy mode covers the panes");
    }

    #[test]
    fn panes_keep_their_size_while_the_sidebar_or_drawer_slides() {
        let mut panes = rex_backend::demo::Demo::new().panes();
        panes.iter_mut().for_each(|p| p.size = Owner::Here);
        let cache = Cache::default();
        let m = Metrics { size: 14.0, cell: Size::new(8.0, 18.0), scale: 1.0, line: 1.0, icon: 12.0, letter: 0.0, term: TermLook::default(), weights: None };
        let tab = Tab { keyboard: true, closing: false, closing_panes: Vec::new(), panes: 2, last: false, active: true };
        let grid = Grid::new(panes, Identity { monogram: "AB".into(), tint: Color::BLACK }, tab, &cache, m, |a| a);
        let live = grid.panes.iter().filter(|p| p.live()).count();
        let (wide, narrow) = (Rectangle::new(Point::ORIGIN, Size::new(1200.0, 800.0)), Rectangle::new(Point::ORIGIN, Size::new(900.0, 800.0)));
        let mut state = State::default();
        assert_eq!(grid.resized(&mut state, wide).len(), live, "every pane this client sizes, once");
        assert!(grid.resized(&mut state, wide).is_empty());
        let sliding = grid.hold_sizes(true);
        let before = state.sizes.clone();
        assert!(sliding.resized(&mut state, narrow).is_empty(), "nothing is sent while the panes slide");
        assert_eq!(state.sizes, before, "and the old sizes are kept");
        let still = sliding.hold_sizes(false);
        let after = still.resized(&mut state, narrow);
        assert_eq!(after.len(), live, "one resize for each pane once it stops");
        assert!(after.iter().all(|(block, (cols, _))| *cols < before[block].0), "to the narrower width");
        assert!(still.resized(&mut state, narrow).is_empty());
    }

    #[test]
    fn the_grid_a_lone_pane_gets_is_reported_once_for_each_change() {
        let mut panes = rex_backend::demo::Demo::new().panes();
        panes.retain(|p| p.live());
        panes.truncate(1);
        panes[0].rect = [0.0, 0.0, 1.0, 1.0];
        panes[0].size = Owner::Here;
        let cache = Cache::default();
        let m = Metrics { size: 14.0, cell: Size::new(8.0, 18.0), scale: 1.0, line: 1.0, icon: 12.0, letter: 0.0, term: TermLook::default(), weights: None };
        let tab = Tab { keyboard: true, closing: false, closing_panes: Vec::new(), panes: 1, last: true, active: true };
        let grid = Grid::new(panes, Identity { monogram: "AB".into(), tint: Color::BLACK }, tab, &cache, m, |a| a);
        let (wide, narrow) = (Rectangle::new(Point::ORIGIN, Size::new(1200.0, 800.0)), Rectangle::new(Point::ORIGIN, Size::new(900.0, 800.0)));
        let mut state = State::default();
        let lone = grid.lone(&mut state, wide);
        assert_eq!(lone.map(|g| (g.cols, g.rows)), grid.resized(&mut State::default(), wide).first().map(|(_, g)| *g), "the size a lone pane here gets");
        assert_eq!(lone.map(|g| g.cell), Some((8, 18)), "in the cell it was measured in");
        assert_eq!(grid.lone(&mut state, wide), None, "reported once");
        let sliding = grid.hold_sizes(true);
        assert_eq!(sliding.lone(&mut state, narrow), None, "not while the panes slide");
        let still = sliding.hold_sizes(false);
        assert!(still.lone(&mut state, narrow).zip(lone).is_some_and(|(now, before)| now.cols < before.cols), "and again once they stop");
    }

    #[test]
    fn a_zoomed_pane_says_so_in_a_pill_or_beside_its_name() {
        let zoomed = rex_backend::demo::Demo::new().zoomed().panes();
        let mut plain = zoomed.clone();
        plain[0].zoomed = false;
        let cache = Cache::default();
        let m = Metrics { size: 14.0, cell: Size::new(8.0, 18.0), scale: 1.0, line: 1.0, icon: 12.0, letter: 0.0, term: TermLook::default(), weights: None };
        let tab = Tab { keyboard: true, closing: false, closing_panes: Vec::new(), panes: 2, last: false, active: true };
        let grid = |panes| Grid::new(panes, Identity { monogram: "AB".into(), tint: Color::BLACK }, tab.clone(), &cache, m, |a| a);
        let (zoomed, plain) = (grid(zoomed), grid(plain));
        let rect = Rectangle { x: 100.0, y: 50.0, width: 800.0, height: 600.0 };
        let (mut state, now) = (State::default(), Instant::now());

        cache.look.set(PaneLook { headers: Headers::OnHover, ..PaneLook::default() });
        let pill = zoomed.controls(&state, &zoomed.panes[0], rect, now);
        let cover = pill.cover.expect("a pill");
        assert!(cover.x > rect.center_x() && cover.x + cover.width < rect.x + rect.width && cover.y > rect.y, "in the top-right corner");
        assert_eq!(pill.buttons.iter().map(|(b, _)| pill.hit(b.center())).collect::<Vec<_>>(), [Some(Hit::Button(Shortcut::Zoom)), Some(Hit::Button(Shortcut::ClosePane))]);
        let edge = Point::new(cover.x + 1.0, cover.center_y());
        assert!(pill.covers(edge) && pill.hit(edge).is_none(), "its rim does nothing, and keeps the press from the terminal");
        assert!(!pill.covers(Point::new(cover.x - 1.0, cover.center_y())));
        assert!(plain.controls(&state, &plain.panes[0], rect, now).cover.is_none(), "a pane that is not zoomed has none");
        let tiny = Rectangle { width: 60.0, ..rect };
        assert!(zoomed.controls(&state, &zoomed.panes[0], tiny, now).cover.is_none(), "nor one with no room");

        let band = |state: &State, p: Point| zoomed.band(state, &zoomed.panes[0], rect, p, now + REVEAL_AFTER);
        let (on_pill, beside) = (pill.buttons[0].0.center(), Point::new(cover.x - 20.0, cover.center_y()));
        assert!(!band(&state, on_pill) && band(&state, beside), "aiming at the pill does not swap it for the header");

        state.reveal = reveal(None, Some(&zoomed.panes[0].block), now);
        let out = zoomed.controls(&state, &zoomed.panes[0], rect, now + REVEAL_AFTER);
        assert!(out.header.is_some() && out.buttons.len() == BUTTONS.len(), "an On hover header takes the pill's place");
        assert!(band(&state, on_pill), "and stays out with the pointer where the pill was");

        cache.look.set(PaneLook::default());
        let header = zoomed.controls(&state, &zoomed.panes[0], rect, now);
        let chip = header.header.as_ref().and_then(|h| h.chip).expect("a chip");
        assert_eq!(header.hit(chip.center()), Some(Hit::Chip), "lit apart from the Restore button");
        assert_eq!(Hit::Chip.shortcut(), Shortcut::Zoom);
        let below = zoomed.controls_at(&state, &zoomed.panes[0], rect, Point::new(rect.center_x(), rect.y + HEADER), now);
        assert!(below.header.is_none() && below.cover.is_none(), "no header is laid out for a pointer over the terminal");
        assert!(chip.x + chip.width < header.buttons[0].0.x, "clear of the buttons");
        assert!(plain.controls(&state, &plain.panes[0], rect, now).header.is_some_and(|h| h.chip.is_none()));
        let narrow = zoomed.controls(&state, &zoomed.panes[0], Rectangle { width: 200.0, ..rect }, now);
        assert!(narrow.header.is_some_and(|h| h.chip.is_none()), "the name comes first in a narrow header");
    }

    #[test]
    fn a_background_a_program_set_is_drawn_only_when_kept() {
        let frame = |text| rex_backend::demo::Demo::text(text).panes()[0].frame.clone().unwrap();
        let (set, plain) = (frame("\x1b]11;#101010\x07$ "), frame("$ "));
        assert!(set.bg_from_program() && !plain.bg_from_program());
        assert_eq!(set.bg(), 0x101010);
        let cache = Cache::default();
        cache.set_marks(Marks { surface: Some(0x202020), ..Marks::default() });
        let keep = TermLook { keep_program_background: true, ..TermLook::default() };
        assert_eq!(cache.ground(&set, TermLook::default()), 0x202020, "blends into the dark surface by default");
        assert_eq!(cache.ground(&set, keep), 0x101010);
        assert_eq!(cache.ground(&plain, keep), 0x202020, "the theme's own background still blends");
    }

    #[test]
    fn ctrl_finds_a_link_on_the_grid_itself_and_its_tip_waits_for_a_rest() {
        let panes = rex_backend::demo::Demo::urls().panes();
        let pane = panes[0].clone();
        let cache = Cache::default();
        let m = Metrics { size: 14.0, cell: Size::new(8.0, 18.0), scale: 1.0, line: 1.0, icon: 12.0, letter: 0.0, term: TermLook::default(), weights: None };
        let tab = Tab { keyboard: true, closing: false, closing_panes: Vec::new(), panes: 1, last: true, active: true };
        let grid = Grid::new(panes, Identity { monogram: "AB".into(), tint: Color::BLACK }, tab, &cache, m, |a| a);
        let rect = Rectangle { x: 100.0, y: 50.0, width: 800.0, height: 600.0 };
        let inset = inset(&PaneLook::default());
        let origin = Point::new(rect.x + inset.x, rect.y + inset.top);
        let at = |col: u16, row: u16| Point::new(origin.x + (f32::from(col) + 0.5) * 8.0, origin.y + (f32::from(row) + 0.5) * 18.0);
        let (state, now) = (State::default(), Instant::now());
        let (cell, link) = grid.link_cell(&state, &pane, rect, at(30, 2), now).unwrap();
        assert_eq!((cell, link.uri.as_str()), ((30, 2), "https://github.com/example/cosmic-rex/pull/new/links"));
        assert_eq!(grid.link_cell(&state, &pane, rect, at(3, 2), now), None, "the text before it");
        let padding = Point::new(origin.x - 3.0, at(30, 2).y);
        assert_eq!(grid.link_cell(&state, &pane, rect, padding, now), None, "the padding beside the grid");
        let header = Point::new(at(30, 0).x, rect.y + 4.0);
        assert_eq!(grid.link_cell(&state, &pane, rect, header, now), None, "the header over it");
        let readme = grid.link_cell(&state, &pane, rect, at(2, 4), now).unwrap().1;
        assert_eq!(readme.uri, "https://docs.example.org/rex/links", "a program's link names its target");
        assert_eq!(grid.link_cell(&state, &pane, rect, at(36, 4), now), None, "file: is never a link");
        let hovered = Hovered { block: pane.block.clone(), cell, link, since: now };
        assert!(!hovered.tip(now + Duration::from_millis(499)) && hovered.tip(now + LINK_TIP_AFTER));
    }

    #[test]
    fn a_links_underline_follows_its_rows_on_screen() {
        let link = Link { uri: "https://a.example/".into(), start: (70, 3), end: (5, 5) };
        assert_eq!(link_spans(&link, 80, 0, 24), [(3, 70, 79), (4, 0, 79), (5, 0, 5)]);
        assert_eq!(link_spans(&link, 80, 4, 24), [(0, 0, 79), (1, 0, 5)], "rows above the screen are left out");
        assert_eq!(link_spans(&link, 80, 0, 4), [(3, 70, 79)], "and rows below it");
        assert!(link_spans(&link, 80, 6, 10).is_empty());
    }

    #[test]
    fn a_link_tip_and_its_text_stay_inside_a_narrow_pane() {
        assert_eq!(tip_text_width(200.0, 800.0, 12.0), Some(200.0), "the whole address when it fits");
        assert_eq!(tip_text_width(200.0, 100.0, 12.0), Some(68.0), "cut to the pane, margins kept");
        assert_eq!(tip_text_width(200.0, 40.0, 12.0), None, "no tip where nothing readable fits");
        assert_eq!(tip_text_width(200.0, 4.0, 12.0), None, "never a negative width");
    }

    #[test]
    fn a_grid_sized_elsewhere_is_drawn_whole_and_never_bigger() {
        let m = Metrics::measure(14.0, 1.5, TermLook::default());
        let room = |m: &Metrics, cols: u16, rows: u16| (f32::from(cols) * m.cell.width, f32::from(rows) * m.cell.height);
        let space = Size::new(700.0, 500.0);
        assert_eq!(m.fit(40, 10, space), m, "a grid that fits keeps the usual size");
        for (cols, rows) in [(100, 20), (70, 28), (110, 30)] {
            let f = m.fit(cols, rows, space);
            let (w, h) = room(&f, cols, rows);
            assert!(w <= space.width && h <= space.height && f.size < m.size, "{cols}x{rows}: {f:?}");
            assert!(((f.cell.width * 1.5) - (f.cell.width * 1.5).round()).abs() < 1e-3);
        }
        let floor = m.fit(2000, 900, space);
        assert!(floor.size >= m.size * 0.69, "never unreadably small: {floor:?}");
    }

    #[test]
    fn mouse_reports_never_carry_shift() {
        use keyboard::Modifiers as M;
        assert_eq!(mouse_mods(M::SHIFT | M::CTRL | M::ALT), "ctrl+alt");
        assert_eq!(mouse_mods(M::SHIFT), "");
    }

    #[test]
    fn nerd_font_icons_come_from_the_bundled_font_and_fit_their_cell() {
        load_fonts();
        let m = Metrics::measure(14.0, 1.0, TermLook::default());
        let mut fonts = font_system().write().unwrap();
        let fonts = fonts.raw();
        // A status line's branch, folder and clock icons.
        for icon in ["\u{e0a0}", "\u{f07c}", "\u{f017}"] {
            let mut buffer = ct::Buffer::new(fonts, ct::Metrics::new(m.size, m.cell.height));
            assert!(is_icon(icon));
            let icon_attrs = attrs().family(ct::Family::Name(SYMBOLS_FAMILY));
            buffer.set_text(icon, &icon_attrs, ct::Shaping::Advanced, None);
            buffer.shape_until_scroll(fonts, false);
            let run = buffer.layout_runs().next().unwrap();
            let glyph = &run.glyphs[0];
            let face = fonts.db().face(glyph.font_id).unwrap();
            assert!(
                face.families.iter().any(|(name, _)| name.contains("Nerd Font")),
                "{icon:?} drawn from {:?}",
                face.families
            );
            assert!(glyph.glyph_id != 0, "{icon:?} has a glyph, not a box");
            // Fitted as Ghostty fits icons: in the middle of one cell, no taller than `m.icon`.
            let c = icon.chars().next().unwrap();
            let (fitted, nudge) = fit_icon(fonts, icon, m, ct::Color::rgb(255, 255, 255)).expect("fits");
            use ct::skrifa::{FontRef, MetadataProvider, instance::{LocationRef, Size}};
            let font = FontRef::new(SYMBOLS).unwrap();
            let bounds = font.glyph_metrics(Size::unscaled(), LocationRef::default()).bounds(font.charmap().map(c).unwrap()).unwrap();
            let k = fitted.metrics().font_size / 2048.0;
            let (w, h) = ((bounds.x_max - bounds.x_min) * k, (bounds.y_max - bounds.y_min) * k);
            assert!(w <= m.cell.width + 0.01 && h <= m.icon + 0.01, "{icon:?}: {w}×{h} in {}×{}", m.cell.width, m.icon);
            assert!((w - m.cell.width).abs() < 0.01 || (h - m.icon).abs() < 0.01, "{icon:?} as large as fits");
            let run = fitted.layout_runs().next().unwrap();
            let g = &run.glyphs[0];
            let left = nudge.x + g.x + bounds.x_min * k;
            let top = nudge.y + run.line_y + g.y - bounds.y_max * k;
            assert!((left - (m.cell.width - w) / 2.0).abs() < 0.01 && (top - (m.cell.height - h) / 2.0).abs() < 0.01);
        }
        use ct::skrifa::{FontRef, MetadataProvider};
        let font = FontRef::new(SYMBOLS).unwrap();
        let missing = ('\u{e000}'..='\u{f8ff}').find(|c| font.charmap().map(*c).is_none()).unwrap();
        assert!(fit_icon(fonts, &missing.to_string(), m, ct::Color::rgb(0, 0, 0)).is_none(), "not in the bundled font: drawn as it comes");
    }

    #[test]
    fn emoji_are_drawn_in_color_and_fit_their_two_cells_unless_text_is_asked_for() {
        for emoji in ["✅", "🚀", "👍🏽", "🇧🇷", "❤\u{fe0f}", "#\u{fe0f}\u{20e3}"] {
            assert!(is_emoji(emoji), "{emoji:?} shows as an emoji");
        }
        for text in ["", "a", "#", "❤", "©", "→", "日", "✅\u{fe0e}", "\u{e0a0}"] {
            assert!(!is_emoji(text), "{text:?} shows as text");
        }
        load_fonts();
        // Skip when no color emoji font is installed (font fallback handles emoji instead).
        let Some((family, _)) = EMOJI.get().expect("looked for").as_ref() else { return };
        let frame = rex_backend::demo::Demo::text("- ✅ done").panes()[0].frame.clone().unwrap();
        let m = Metrics::measure(14.0, 1.0, TermLook::default());
        let mut fonts = font_system().write().unwrap();
        let shaped = shape(fonts.raw(), &frame, 0, m, 1.0, frame.bg(), Ink::default());
        let piece = shaped.pieces.iter().find(|p| p.buffer.lines.iter().any(|l| l.text() == "✅")).expect("its own piece");
        assert_eq!(piece.x, 2);
        let run = piece.buffer.layout_runs().next().unwrap();
        let g = &run.glyphs[0];
        let face = fonts.raw().db().face(g.font_id).unwrap();
        assert!(face.families.iter().any(|(name, _)| name == family), "drawn from {:?}", face.families);
        let (left, right) = (piece.nudge.x + g.x, piece.nudge.x + g.x + g.w);
        assert!(left >= -0.01 && right <= 2.0 * m.cell.width + 0.01, "{left}..{right} inside two cells of {}", m.cell.width);
        assert!((left + right - 2.0 * m.cell.width).abs() < 0.01, "and centered in them");
        assert!(piece.buffer.metrics().font_size < m.size, "smaller than text, so it fits");
    }

    #[test]
    fn rows_are_the_fonts_own_line_as_in_ghostty_with_the_line_height_on_top() {
        use ct::skrifa::{FontRef, MetadataProvider, instance::{LocationRef, Size as Scale}};
        load_fonts();
        let line = {
            let mut fonts = font_system().write().unwrap();
            let fonts = fonts.raw();
            let mut buffer = ct::Buffer::new(fonts, ct::Metrics::new(14.0, 20.0));
            buffer.set_text("M", &attrs(), ct::Shaping::Basic, None);
            buffer.shape_until_scroll(fonts, false);
            let id = buffer.layout_runs().next().unwrap().glyphs[0].font_id;
            let index = fonts.db().face(id).unwrap().index;
            let font = fonts.get_font(id, ct::Weight::NORMAL).unwrap();
            let m = FontRef::from_index(font.data(), index).unwrap().metrics(Scale::unscaled(), LocationRef::default());
            (m.ascent - m.descent + m.leading) / f32::from(m.units_per_em)
        };
        for scale in [1.0, 1.5, 2.0] {
            let m = Metrics::measure(14.0, scale, TermLook::default());
            assert_eq!(m.cell.height, (14.0 * line * scale).round() / scale, "{scale}x: the font's line, in whole pixels");
            let taller = Metrics::measure(14.0, scale, TermLook { line_height: 10, ..TermLook::default() });
            assert_eq!(taller.cell.height, (14.0 * line * 1.1 * scale).round() / scale, "{scale}x: 10% more");
        }
    }

    #[test]
    fn lines_are_whole_pixels_and_icons_shorter_than_a_line() {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let m = Metrics::measure(14.0, scale, TermLook::default());
            assert!(m.line >= 1.0 && m.line.fract() == 0.0, "{scale}: {}", m.line);
            assert!(m.icon > m.size * 0.5 && m.icon < m.cell.height, "{scale}: {}", m.icon);
        }
    }

    #[test]
    fn box_lines_git_graphs_and_braille_are_drawn_as_shapes_not_text() {
        load_fonts();
        let demo = rex_backend::demo::Demo::glyphs();
        let frame = demo.panes()[0].frame.clone().unwrap();
        let m = Metrics::measure(14.0, 1.0, TermLook::default());
        let mut fonts = font_system().write().unwrap();
        let mut drawn = Vec::new();
        for y in 0..frame.row_count() {
            let shaped = shape(fonts.raw(), &frame, y, m, 1.0, frame.bg(), Ink::default());
            for piece in shaped.pieces.iter() {
                let text: String = piece.buffer.lines.iter().map(|l| l.text().to_owned()).collect();
                assert!(!text.chars().any(|c| Sprite::of(c).is_some()), "row {y} shapes {text:?} as text");
            }
            drawn.extend(shaped.sprites.iter().map(|s| s.1));
        }
        for c in ['╭', '─', '│', '╯', '\u{f5fb}', '\u{f604}', '\u{f5d7}', '\u{e0b0}'] {
            assert!(drawn.contains(&c), "{c:?} drawn");
        }
        let frame = demo.panes()[1].frame.clone().unwrap();
        let braille = (0..frame.row_count()).flat_map(|y| shape(fonts.raw(), &frame, y, m, 1.0, frame.bg(), Ink::default()).sprites.to_vec());
        assert!(braille.into_iter().any(|s| ('\u{2800}'..='\u{28ff}').contains(&s.1)));
    }

    #[test]
    fn split_lines_and_blocks_keep_their_colour_under_minimum_contrast_as_in_ghostty() {
        load_fonts();
        // nvim draws its split line in a color close to the background.
        let frame = rex_backend::demo::Demo::text("\x1b[38;2;30;32;48m│x▌\x1b[0m").panes()[0].frame.clone().unwrap();
        let m = Metrics::measure(14.0, 1.0, TermLook::default());
        let mut fonts = font_system().write().unwrap();
        let (dark, ground) = (0x1e2030, 0x222436);
        let shaped = shape(fonts.raw(), &frame, 0, m, 3.0, ground, Ink::default());
        let kept: Vec<(char, u32)> = shaped.sprites.iter().map(|s| (s.1, s.2)).collect();
        assert_eq!(kept, [('│', dark), ('▌', dark)]);
        let x = (shaped.pieces.iter())
            .flat_map(|p| p.buffer.layout_runs().flat_map(|r| r.glyphs.iter().filter(|g| &r.text[g.start..g.end] == "x").map(|g| g.color_opt)))
            .next()
            .flatten()
            .expect("x has a color");
        let x = u32::from_be_bytes([0, x.r(), x.g(), x.b()]);
        assert!(contrast::ratio(x, ground) >= 2.99, "text still reaches the ratio: {x:06x}");
    }

    #[test]
    fn changing_the_contrast_or_the_selected_match_reshapes_rows() {
        let frame = rex_backend::demo::Demo::new().panes()[0].frame.clone().unwrap();
        let m = Metrics { size: 14.0, cell: Size::new(8.0, 18.0), scale: 1.0, line: 1.0, icon: 12.0, letter: 0.0, term: TermLook::default(), weights: None };
        let none = Ink::default();
        assert_ne!(row_hash(&frame, 0, m, 1.0, frame.bg(), none), row_hash(&frame, 0, m, 7.0, frame.bg(), none));
        let on = |ground, contrast| row_hash(&frame, 0, m, contrast, ground, none);
        assert_ne!(on(0x000000, 4.5), on(0xffffff, 4.5), "kept contrast is measured against the ground drawn");
        assert_eq!(on(0x000000, 1.0), on(0xffffff, 1.0), "and only then depends on it");
        assert_eq!(row_hash(&frame, 0, m, 4.5, frame.bg(), none), row_hash(&frame, 0, m, 4.5, frame.bg(), none));
        let found = Ink { over: [None, Some((0, 3, 0xffffff))], selection: None };
        assert_ne!(row_hash(&frame, 0, m, 1.0, frame.bg(), none), row_hash(&frame, 0, m, 1.0, frame.bg(), found));
        let paint = |text| Paint { fill: SelectionColor::Theme, text, theme: (None, None) };
        let selected = |text| Ink { over: [None; 2], selection: Some(((0, 3), paint(text))) };
        let (theme, cell) = (selected(SelectionColor::Theme), selected(SelectionColor::CellBackground));
        assert_ne!(row_hash(&frame, 0, m, 1.0, frame.bg(), theme), row_hash(&frame, 0, m, 1.0, frame.bg(), cell));
        for term in [TermLook { ligatures: true, ..m.term }, TermLook { style: crate::look::FontStyle::Bold, ..m.term }] {
            assert_ne!(row_hash(&frame, 0, m, 1.0, frame.bg(), none), row_hash(&frame, 0, Metrics { term, ..m }, 1.0, frame.bg(), none), "{term:?}");
        }
    }

    #[test]
    fn a_variable_font_draws_at_its_weight_and_a_fixed_one_keeps_its_regular_face() {
        let term = TermLook { weight: crate::look::Weight(300), ..TermLook::default() };
        let m = Metrics { size: 14.0, cell: Size::new(8.0, 18.0), scale: 1.0, line: 1.0, icon: 12.0, letter: 0.0, term, weights: Some((100, 800)) };
        assert_eq!(styled(attrs(), &m, false, false).weight, ct::Weight(300));
        assert_eq!(styled(attrs(), &m, true, false).weight, ct::Weight::BOLD, "bold stays bold");
        let narrow = Metrics { weights: Some((350, 800)), ..m };
        assert_eq!(styled(attrs(), &narrow, false, false).weight, ct::Weight(350), "within the font's own range");
        let fixed = Metrics { weights: None, ..m };
        assert_eq!(styled(attrs(), &fixed, false, false).weight, ct::Weight::NORMAL);
    }

    #[test]
    fn a_themes_cursor_and_selection_text_colours_recolour_the_text_under_them() {
        load_fonts();
        let frame = rex_backend::demo::Demo::new().panes()[0].frame.clone().unwrap();
        let m = Metrics::measure(14.0, 1.0, TermLook::default());
        let mut fonts = font_system().write().unwrap();
        // Row 3 is "|abcdef|ascii|": one cell per glyph.
        let paint = Paint { fill: SelectionColor::Theme, text: SelectionColor::Theme, theme: (None, Some(0x0a0b0c)) };
        let ink = Ink { over: [Some((1, 1, 0x010203)), None], selection: Some(((0, 3), paint)) };
        let shaped = shape(fonts.raw(), &frame, 3, m, 1.0, frame.bg(), ink);
        let run = shaped.pieces[0].buffer.layout_runs().next().unwrap();
        let rgb = |g: &ct::LayoutGlyph| g.color_opt.map(|c| u32::from_be_bytes([0, c.r(), c.g(), c.b()]));
        let colors: Vec<Option<u32>> = run.glyphs.iter().take(5).map(rgb).collect();
        assert_eq!(colors[..4], [Some(0x0a0b0c), Some(0x010203), Some(0x0a0b0c), Some(0x0a0b0c)], "the cursor's over the selection's");
        assert_ne!(colors[4], Some(0x0a0b0c), "past the selection");
    }

    #[test]
    fn padding_takes_a_programs_edge_colours_where_ghostty_would() {
        let blue = |text: &str| format!("\x1b[44m{text}\x1b[0m");
        // A full blue row, a row blue only at its start, a plain row.
        let text = format!("{}\r\n{} cd\r\nplain", blue(&" ".repeat(80)), blue("ab"));
        let demo = rex_backend::demo::Demo::text(&text);
        let frame = demo.panes()[0].frame.clone().unwrap();
        let ground = frame.row(0).next().unwrap().bg();
        assert_ne!(ground, frame.bg());
        assert_eq!(edges(&frame, 0, 3, Fill::Off), Edges::default());
        let auto = edges(&frame, 0, 3, Fill::Automatic);
        assert_eq!(auto.left, [Some(ground), Some(ground), None]);
        assert_eq!(auto.right, [Some(ground), None, None]);
        assert_eq!(auto.top, vec![Some(ground); 80], "a row the program filled stretches up");
        assert!(auto.bottom.is_empty(), "a row with the terminal's own background does not");
        let always = edges(&frame, 1, 2, Fill::Always);
        assert_eq!(always.top.len(), 80);
        assert_eq!((always.top[0], always.top[5]), (Some(ground), None));
        // A full-screen program's rows follow the same rule, as in Ghostty.
        let full = format!("\x1b[?1049h{}\r\n{} cd", blue(&" ".repeat(80)), blue("ab"));
        let frame = rex_backend::demo::Demo::text(&full).panes()[0].frame.clone().unwrap();
        assert!(frame.alt_screen());
        assert_eq!(edges(&frame, 0, 1, Fill::Automatic).top, vec![Some(ground); 80]);
        assert!(edges(&frame, 0, 2, Fill::Automatic).bottom.is_empty());
        // A status line's Powerline arrows are never stretched, even on Always.
        let bar = format!("\x1b[?1049h\x1b[2;1H{}", blue(&format!("NORMAL\u{e0b0}{}", " ".repeat(73))));
        let frame = rex_backend::demo::Demo::text(&bar).panes()[0].frame.clone().unwrap();
        for fill in [Fill::Automatic, Fill::Always] {
            let e = edges(&frame, 1, 1, fill);
            assert!(e.top.is_empty() && e.bottom.is_empty(), "{fill:?}");
            assert_eq!((e.left[0], e.right[0]), (Some(ground), Some(ground)), "{fill:?} still fills the sides");
        }
        assert!(["\u{e0b0}", "\u{e0b6}", "\u{e0c8}", "\u{e0d4}"].iter().all(|t| is_powerline(t.chars().next().unwrap())));
        assert!(!is_powerline('\u{e0c9}') && !is_powerline('\u{e0d5}') && !is_powerline('a'));
    }

    #[test]
    fn padding_and_a_shown_header_set_where_the_grid_starts() {
        let comfortable = PaneLook::default();
        assert_eq!(inset(&comfortable), Inset { x: 8.0, top: 8.0 + HEADER, bottom: 8.0 });
        let compact = PaneLook { compact: true, padding: [2.0, 0.0], ..comfortable };
        assert_eq!(inset(&compact), Inset { x: 2.0, top: 0.0, bottom: 0.0 });
        for headers in [Headers::Hidden, Headers::OnHover] {
            assert_eq!(inset(&PaneLook { headers, ..comfortable }).top, 8.0, "{headers:?} keeps the terminal's size");
        }
        assert_eq!(inset(&PaneLook { headers: Headers::Always, ..compact }).top, HEADER);
        let inner = inset(&comfortable).inner(Rectangle { x: 0.0, y: 0.0, width: 100.0, height: 100.0 });
        assert_eq!(inner, Size::new(84.0, 100.0 - 16.0 - HEADER));
    }

    #[test]
    fn an_on_hover_header_shows_after_a_rest_and_hides_a_moment_after_the_pointer_leaves() {
        let t0 = Instant::now();
        let ms = |n| t0 + Duration::from_millis(n);
        let v = reveal(None, Some("a"), t0).unwrap();
        assert!(!v.shown(ms(89)) && v.shown(ms(90)));
        assert_eq!(v.next(t0), Some(ms(90)));
        let v = reveal(Some(v), Some("a"), ms(120)).unwrap();
        assert_eq!(v.since, t0, "moving along the top keeps the time it came");
        let left = reveal(Some(v), None, ms(200)).unwrap();
        assert!(left.shown(ms(419)) && !left.shown(ms(420)) && left.over(ms(420)));
        assert_eq!(left.next(ms(200)), Some(ms(420)));
        assert_eq!(reveal(Some(left.clone()), None, ms(300)).unwrap().left, Some(ms(200)), "leaving is timed once");
        let back = reveal(Some(left.clone()), Some("a"), ms(300)).unwrap();
        assert!(back.shown(ms(300)) && back.left.is_none(), "coming back in time keeps it");
        assert_eq!(reveal(Some(left.clone()), None, ms(420)), None);
        assert_eq!(reveal(Some(left), Some("a"), ms(500)).unwrap().since, ms(500), "once gone it waits again");
        let early = reveal(None, Some("b"), t0);
        assert_eq!(reveal(early, None, ms(50)), None, "leaving before it showed shows nothing");
        let other = reveal(Some(back), Some("b"), ms(310)).unwrap();
        assert_eq!((other.block.as_str(), other.since), ("b", ms(310)));
    }

    #[test]
    fn bar_and_underline_cursors_take_the_thickness_in_whole_screen_pixels_and_round_when_asked() {
        use crate::look::CursorThickness;
        let b = Rectangle { x: 10.0, y: 20.0, width: 8.0, height: 16.0 };
        let look = |t: u8, cursor_rounded: bool| TermLook { cursor_thickness: CursorThickness(t), cursor_rounded, ..TermLook::default() };
        let mark = |shape, t, rounded, scale| cursor_mark(b, shape, look(t, rounded), scale, 4.0);
        assert_eq!(mark(CursorShape::Bar, 2, false, 1.0), (Rectangle { width: 1.0, ..b }, 0.0), "1 px by default");
        let (bar, _) = mark(CursorShape::Bar, 2, false, 1.5);
        assert!((bar.width * 1.5 - 2.0).abs() < 1e-4, "1.5 screen pixels round to 2");
        assert_eq!(mark(CursorShape::Bar, 1, false, 2.0).0.width, 0.5, "half a pixel on a 2x screen");
        assert_eq!(mark(CursorShape::Bar, 1, false, 1.0).0.width, 1.0, "never thinner than a screen pixel");
        assert_eq!(mark(CursorShape::Underline, 6, true, 1.0), (Rectangle { y: 33.0, height: 3.0, ..b }, 1.5), "a pill on the cell's floor");
        assert_eq!(mark(CursorShape::Block, 6, true, 1.0), (b, 4.0), "a block keeps its cell");
        assert_eq!(mark(CursorShape::Block, 6, false, 1.0).1, 0.0, "square unless asked");
    }

    #[test]
    fn a_program_that_asks_for_a_steady_cursor_keeps_it_unless_our_style_is_forced() {
        use crate::look::Blink;
        let cache = Cache::default();
        let tab = Tab { keyboard: true, closing: false, closing_panes: Vec::new(), panes: 1, last: true, active: true };
        let blinks = |text: &str, cursor_force: bool| {
            let mut panes = rex_backend::demo::Demo::text(text).panes();
            panes[0].focused = true;
            let term = TermLook { blink: Blink::Normal, cursor_force, ..TermLook::default() };
            let m = Metrics { size: 14.0, cell: Size::new(8.0, 18.0), scale: 1.0, line: 1.0, icon: 12.0, letter: 0.0, term, weights: None };
            Grid::new(panes, Identity { monogram: "AB".into(), tint: Color::BLACK }, tab.clone(), &cache, m, |a| a).blinking().is_some()
        };
        assert!(blinks("$ ", false), "no request: our Blink setting");
        assert!(blinks("\x1b[1 q$ ", false), "asked to blink");
        assert!(!blinks("\x1b[2 q$ ", false) && !blinks("\x1b[6 q$ ", false), "asked for a steady block or bar");
        assert!(blinks("\x1b[2 q$ ", true), "Force style puts ours first");
    }

    #[test]
    fn a_blinking_cursor_shows_for_one_interval_then_hides_for_one() {
        let t0 = Instant::now();
        let ms = |n| t0 + Duration::from_millis(n);
        let every = Duration::from_millis(600);
        assert!(blink_on(t0, t0, every) && blink_on(t0, ms(599), every));
        assert!(!blink_on(t0, ms(600), every) && !blink_on(t0, ms(1199), every) && blink_on(t0, ms(1200), every));
        assert_eq!(blink_next(t0, t0, every), ms(600));
        assert_eq!(blink_next(t0, ms(700), every), ms(1200));
    }

    #[test]
    fn only_sure_single_cells_join_a_run() {
        assert!(on_grid("a") && on_grid("é") && on_grid(""));
        assert!((0x2500..=0x259f).filter_map(char::from_u32).all(|c| Sprite::of(c).is_some()), "box drawing is a sprite, never text");
        assert!(is_icon("\u{e0a0}") && is_icon("\u{f0001}") && !is_icon("a") && !is_icon("─") && !is_icon(""));
        assert!(!on_grid("日") && !on_grid("🙂") && !on_grid("e\u{301}") && !on_grid("\u{e0b0}"));
    }

    #[test]
    fn a_copy_shines_on_what_was_selected_or_the_lines_copied_and_then_stops() {
        use rex_backend::{CopyMotion, CopyOp, CopyUnit, demo::Demo};
        let block = "demo:busy";
        let mut demo = Demo::new();
        let frame = |demo: &Demo| demo.panes().into_iter().find(|p| p.block == block).and_then(|p| p.frame).unwrap();
        assert!(Shine::selection(block, &frame(&demo)).spans.is_empty(), "nothing selected, nothing shines");
        for op in [CopyOp::Begin, CopyOp::Select(CopyUnit::Line), CopyOp::Move(CopyMotion::Up, 1)] {
            assert_eq!(demo.copy_mode(block, 1, op), None);
        }
        let f = frame(&demo);
        let cursor = usize::from(f.copy().expect("in copy mode").cursor.1);
        let shine = Shine::selection(block, &f);
        let rows: Vec<usize> = shine.spans.iter().map(|s| s.0).collect();
        assert_eq!(rows, [cursor, cursor + 1], "both lines picked");
        let lines = Shine::lines(block, &f, cursor, 2);
        assert!(!lines.spans.is_empty() && lines.spans.iter().all(|&(y, first, _)| first == 0 && (cursor..cursor + 2).contains(&y)));
        for &(y, _, last) in &lines.spans {
            assert!(!f.row(y).nth(last).unwrap().text().trim().is_empty(), "to the line's last character");
        }
        assert!(shine.running(shine.started) && !shine.running(shine.started + SHINE));
    }

    #[test]
    fn copy_mode_reads_keys_as_the_core_and_leaves_a_lone_modifier_alone() {
        use keyboard::{Key, Modifiers as M, key::Named};
        let ch = |s: &str| Key::Character(s.into());
        assert_eq!(copy_key(&Key::Named(Named::Shift), M::SHIFT), None, "a count survives Shift before G");
        assert_eq!(copy_key(&ch("G"), M::SHIFT), Some(copy::Key::Char('G')));
        assert_eq!(copy_key(&ch("v"), M::CTRL), Some(copy::Key::Ctrl('v')));
        assert_eq!(copy_key(&ch("c"), M::CTRL), Some(copy::Key::Cancel));
        assert_eq!(copy_key(&Key::Named(Named::Escape), M::empty()), Some(copy::Key::Cancel));
        assert_eq!(copy_key(&Key::Named(Named::PageUp), M::empty()), Some(copy::Key::PageUp));
        assert_eq!(copy_key(&ch("$"), M::CTRL | M::ALT), Some(copy::Key::Char('$')), "AltGr's symbols");
        assert_eq!(copy_key(&ch("x"), M::LOGO), Some(copy::Key::Other));
    }
}
