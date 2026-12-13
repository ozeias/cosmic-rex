//! Paired light/dark color themes that follow COSMIC's appearance and apply to both app chrome and terminals.
use crate::grid::Marks;
use cosmic::cosmic_theme::{
    self, ThemeBuilder,
    palette::{Srgb, Srgba},
};
use rex_backend::{Chrome, Colors, Library, Theme};
use std::sync::Arc;

pub const COSMIC: &str = "cosmic";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pair {
    pub light: String,
    pub dark: String,
}

impl Default for Pair {
    fn default() -> Self {
        Self { light: COSMIC.to_owned(), dark: COSMIC.to_owned() }
    }
}

impl Pair {
    pub fn get(&self, dark: bool) -> &str {
        if dark { &self.dark } else { &self.light }
    }

    pub fn set(&mut self, dark: bool, id: String) {
        *(if dark { &mut self.dark } else { &mut self.light }) = id;
    }
}

/// COSMIC Terminal's dark/light ANSI palettes paired with the desktop theme's container background.
pub fn cosmic_colors(t: &cosmic_theme::Theme) -> Colors {
    #[rustfmt::skip]
    const DARK: [u32; 16] = [
        0x1b1b1b, 0xf16161, 0x7cb987, 0xddc74c, 0x6296be, 0xbe6dee, 0x49bac8, 0xbebebe,
        0x808080, 0xff8985, 0x97d5a0, 0xfae365, 0x7db1da, 0xd68eff, 0x49bac8, 0xc4c4c4,
    ];
    #[rustfmt::skip]
    const LIGHT: [u32; 16] = [
        0x1b1b1b, 0xa24f50, 0x437e4f, 0x7d6e1e, 0x516d94, 0x9a30ca, 0x227a85, 0xd7d7d7,
        0x000000, 0x890418, 0x185529, 0x534800, 0x2e496d, 0x6b0091, 0x00525a, 0xe8e8e8,
    ];
    let (palette, ink) = if t.is_dark { (DARK, 0xc4c4c4) } else { (LIGHT, 0x1b1b1b) };
    Colors {
        background: Some(hex(t.primary_container_color())),
        foreground: Some(ink),
        cursor: Some(ink),
        palette: (0..).zip(palette).collect(),
        dark: Some(t.is_dark),
        ..Colors::default()
    }
}

/// Build a libcosmic theme from a Rex chrome palette, preserving system corner radii and spacing.
pub fn app_theme(c: &Chrome, system: &cosmic_theme::Theme) -> cosmic::Theme {
    let builder = if c.dark { ThemeBuilder::dark() } else { ThemeBuilder::light() };
    let theme = builder
        .corner_radii(system.corner_radii)
        .spacing(system.spacing)
        .bg_color(rgba(c.ground))
        .primary_container_bg(rgba(c.raised))
        .accent(rgb(c.accent))
        .success(rgb(c.live))
        .warning(rgb(c.warning))
        .destructive(rgb(c.danger))
        .text_tint(rgb(c.ink))
        .neutral_tint(rgb(c.muted))
        .build();
    cosmic::Theme::custom(Arc::new(theme))
}

/// Active theme (`None` for COSMIC default) paired with its resolved terminal colors.
pub struct Look {
    pub theme: Option<Theme>,
    pub colors: Colors,
}

impl Look {
    pub fn of(theme: Option<Theme>, system: &cosmic_theme::Theme) -> Self {
        let colors = theme.as_ref().map_or_else(|| cosmic_colors(system), |t| t.colors.clone());
        Self { theme, colors }
    }

    pub fn app_theme(&self, system: &cosmic_theme::Theme) -> cosmic::Theme {
        match &self.theme {
            Some(t) => app_theme(&t.chrome, system),
            None => cosmic::Theme::system(Arc::new(system.clone())),
        }
    }

    pub fn marks(&self) -> Marks {
        let c = &self.colors;
        Marks { selection: c.selection_background, selection_text: c.selection_foreground, cursor_text: c.cursor_text }
    }
}

pub struct Themes {
    pub pair: Pair,
    pub look: Look,
    /// Latest system theme from COSMIC for light/dark tracking.
    pub system: Arc<cosmic_theme::Theme>,
    pub problem: Option<String>,
    pub all: Option<Arc<[Theme]>>,
    /// Cached COSMIC light and dark terminal palettes for preview cards.
    pub cosmic: Option<[Colors; 2]>,
    pub query: String,
    pub notice: Option<String>,
    pub ghostty: Vec<String>,
}

impl Themes {
    pub fn new(pair: Pair, system: Arc<cosmic_theme::Theme>) -> Self {
        let look = Look::of(None, &system);
        let mut themes = Self { pair, look, system, problem: None, all: None, cosmic: None, query: String::new(), notice: None, ghostty: Vec::new() };
        themes.resolve();
        themes
    }

    pub fn dark(&self) -> bool {
        self.system.is_dark
    }

    /// Resolve the active theme for the current appearance, falling back to COSMIC on error.
    pub fn resolve(&mut self) {
        let id = self.pair.get(self.dark());
        let theme = match id {
            COSMIC => Ok(None),
            id => self.find(id).map_or_else(|| Library::from_env().load(id), Ok).map(Some),
        };
        self.problem = theme.as_ref().err().cloned();
        self.look = Look::of(theme.unwrap_or_default(), &self.system);
    }

    pub fn find(&self, id: &str) -> Option<Theme> {
        self.all.as_ref()?.iter().find(|t| t.id == id).cloned()
    }
}

fn rgb(c: u32) -> Srgb {
    let [_, r, g, b] = c.to_be_bytes();
    Srgb::new(r, g, b).into_format()
}

fn rgba(c: u32) -> Srgba {
    let c = rgb(c);
    Srgba::new(c.red, c.green, c.blue, 1.0)
}

fn hex(c: Srgba) -> u32 {
    let c: Srgba<u8> = c.into_format();
    u32::from_be_bytes([0, c.red, c.green, c.blue])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cosmic_is_cosmic_terminals_colours_on_the_desktops_card_colour() {
        let dark = cosmic_theme::Theme::dark_default();
        let colors = cosmic_colors(&dark);
        assert_eq!(colors.background, Some(hex(dark.primary_container_color())));
        assert_eq!((colors.foreground, colors.ansi(1), colors.ansi(15)), (Some(0xc4c4c4), Some(0xf16161), Some(0xc4c4c4)));
        assert_eq!((colors.palette.len(), colors.dark), (16, Some(true)));
        let light = cosmic_colors(&cosmic_theme::Theme::light_default());
        assert_eq!((light.foreground, light.ansi(1), light.dark), (Some(0x1b1b1b), Some(0xa24f50), Some(false)));
        assert_eq!(Look::of(None, &dark).marks(), Marks::default(), "the app's own selection and cursor");
    }

    #[test]
    fn a_theme_recolours_the_app_with_its_own_palette() {
        let system = cosmic_theme::Theme::dark_default();
        let rose = rex_backend::Library::from_env().load("rex/rose-pine").unwrap();
        let look = Look::of(Some(rose.clone()), &system);
        assert_eq!(look.colors, rose.colors);
        let app = look.app_theme(&system);
        let t = app.cosmic();
        assert_eq!(hex(t.bg_color()), rose.chrome.ground);
        assert_eq!(hex(t.accent_color()), rose.chrome.accent);
        assert!(t.is_dark);
        assert_eq!(t.corner_radii, system.corner_radii, "the desktop's shapes stay");
        let marks = look.marks();
        assert_eq!((marks.selection, marks.cursor_text), (rose.colors.selection_background, rose.colors.cursor_text));
        let light = rex_backend::Library::from_env().load("rex/merino-light").unwrap();
        assert!(!Look::of(Some(light), &system).app_theme(&system).cosmic().is_dark);
    }

    #[test]
    fn each_appearance_keeps_its_own_theme() {
        let mut pair = Pair::default();
        assert_eq!((pair.get(true), pair.get(false)), (COSMIC, COSMIC));
        pair.set(true, "rex/rose-pine".to_owned());
        assert_eq!((pair.get(true), pair.get(false)), ("rex/rose-pine", COSMIC));
    }
}
