//! Paired light/dark color themes that follow COSMIC's appearance and apply to both app chrome and terminals.
use crate::grid::Marks;
use cosmic::cosmic_theme::{
    self, ThemeBuilder,
    palette::{Srgb, Srgba},
};
use rex_backend::{Chrome, Colors, Library, Theme};
use std::sync::Arc;

/// Default choice matching the official client: declares nothing until colors have been declared
/// once, then resets panes to Rex's defaults.
pub const SERVER: &str = "server";
/// Resets this app's panes to Rex's default colors.
pub const REX: &str = "rex-default";
/// Desktop card background with Ghostty's colors (dark) or Rex's Merino Light (light).
pub const COSMIC: &str = "cosmic";
/// Built-in light theme used by COSMIC in light mode.
const LIGHT: &str = "rex/merino-light";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pair {
    pub light: String,
    pub dark: String,
}

impl Default for Pair {
    fn default() -> Self {
        Self { light: SERVER.to_owned(), dark: SERVER.to_owned() }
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

/// Desktop card background color used with the COSMIC theme.
fn card(t: &cosmic_theme::Theme) -> u32 {
    hex(t.primary_container_color())
}

/// Desktop card background paired with Ghostty's colors (dark) or Merino Light (light).
pub fn cosmic_colors(t: &cosmic_theme::Theme) -> Colors {
    let own = if t.is_dark { Colors::ghostty().clone() } else { Library::from_env().load(LIGHT).map(|l| l.colors).unwrap_or_default() };
    Colors {
        background: Some(card(t)),
        cursor: own.cursor.or(own.foreground),
        foreground: own.foreground,
        palette: own.palette,
        dark: Some(t.is_dark),
        ..Colors::default()
    }
}

/// Preview colors for Follow server and Rex default colors on the desktop card surface.
pub fn server_colors(t: &cosmic_theme::Theme) -> Colors {
    let own = Colors::ghostty();
    Colors { background: own.background.map(|bg| rex_backend::ground(bg, card(t))), ..own.clone() }
}

#[derive(Clone, Debug)]
pub struct Defaults {
    pub server: Colors,
    pub cosmic: Colors,
}

impl Defaults {
    pub fn of(t: &cosmic_theme::Theme) -> Self {
        Self { server: server_colors(t), cosmic: cosmic_colors(t) }
    }
}

/// Build a libcosmic theme from a Rex chrome palette while preserving the system's corner radii,
/// spacing, and frosted glass settings so translucent panes can show the desktop behind them.
pub fn app_theme(c: &Chrome, system: &cosmic_theme::Theme) -> cosmic::Theme {
    let base = if c.dark { ThemeBuilder::dark() } else { ThemeBuilder::light() };
    let builder = ThemeBuilder {
        frosted: system.frosted,
        frosted_windows: system.frosted_windows,
        frosted_system_interface: system.frosted_system_interface,
        frosted_panel: system.frosted_panel,
        frosted_applets: system.frosted_applets,
        frosted_maximized_apps: system.frosted_maximized_apps,
        alpha_map: system.alpha_map,
        ..base
    };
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

pub enum Choice {
    Server,
    Rex,
    Cosmic,
    Named(Theme),
}

/// Resolved active theme: optional app chrome override, local pane colors, server declaration, and pane surface.
pub struct Look {
    /// Named theme overriding app chrome (`None` keeps the COSMIC desktop theme).
    pub theme: Option<Theme>,
    /// Terminal colors used for local shells and demo panes.
    pub colors: Colors,
    /// Theme sent to Rex servers (`None` sends nothing, empty `Colors` resets to Rex defaults).
    pub declared: Option<Colors>,
    /// Surface color blended with matching-polarity pane backgrounds via [`rex_backend::ground`].
    pub surface: u32,
}

impl Look {
    /// Resolve a theme choice (`declared_before` controls whether `Choice::Server` sends a reset,
    /// `extended` generates palette indices 16-255 for COSMIC and named themes).
    pub fn of(choice: Choice, system: &cosmic_theme::Theme, declared_before: bool, extended: bool) -> Self {
        let full = |colors: Colors| if extended { colors.extended() } else { colors };
        let rex = || Colors::default();
        let (theme, colors, declared) = match choice {
            Choice::Server => (None, rex(), declared_before.then(rex)),
            Choice::Rex => (None, rex(), Some(rex())),
            Choice::Cosmic => {
                let colors = full(cosmic_colors(system));
                (None, colors.clone(), Some(colors))
            }
            Choice::Named(theme) => {
                let colors = full(theme.colors.clone());
                (Some(theme), colors.clone(), Some(colors))
            }
        };
        let surface = colors.background.unwrap_or_else(|| card(system));
        Self { theme, colors, declared, surface }
    }

    pub fn app_theme(&self, system: &cosmic_theme::Theme) -> cosmic::Theme {
        match &self.theme {
            Some(t) => app_theme(&t.chrome, system),
            None => cosmic::Theme::system(Arc::new(system.clone())),
        }
    }

    pub fn marks(&self) -> Marks {
        let c = &self.colors;
        Marks {
            selection: c.selection_background,
            selection_text: c.selection_foreground,
            cursor_text: c.cursor_text,
            surface: Some(self.surface),
        }
    }
}

pub struct Themes {
    pub pair: Pair,
    pub look: Look,
    /// Latest system theme from COSMIC for light/dark tracking.
    pub system: Arc<cosmic_theme::Theme>,
    pub problem: Option<String>,
    pub all: Option<Arc<[Theme]>>,
    /// Cached preview colors for the Default group (`[light, dark]`).
    pub defaults: Option<[Defaults; 2]>,
    /// Whether this app has ever declared terminal colors to a Rex server.
    pub declared: bool,
    /// "Use extended theme palette" per appearance (`[light, dark]`).
    pub extended: [bool; 2],
    pub query: String,
    pub notice: Option<String>,
    pub ghostty: Vec<String>,
}

impl Themes {
    pub fn new(pair: Pair, system: Arc<cosmic_theme::Theme>, declared: bool, extended: [bool; 2]) -> Self {
        let look = Look::of(Choice::Server, &system, declared, false);
        let mut themes = Self {
            pair,
            look,
            system,
            problem: None,
            all: None,
            defaults: None,
            declared,
            extended,
            query: String::new(),
            notice: None,
            ghostty: Vec::new(),
        };
        themes.resolve();
        themes
    }

    pub fn dark(&self) -> bool {
        self.system.is_dark
    }

    /// Resolve the active theme for the current appearance, falling back to Follow server on error.
    pub fn resolve(&mut self) {
        let choice = match self.pair.get(self.dark()) {
            SERVER => Ok(Choice::Server),
            REX => Ok(Choice::Rex),
            COSMIC => Ok(Choice::Cosmic),
            id => self.find(id).map_or_else(|| Library::from_env().load(id), Ok).map(Choice::Named),
        };
        self.problem = choice.as_ref().err().cloned();
        let extended = self.extended[usize::from(self.dark())];
        self.look = Look::of(choice.unwrap_or(Choice::Server), &self.system, self.declared, extended);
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
    fn follow_server_declares_nothing_until_colours_were_declared_then_resets() {
        let dark = cosmic_theme::Theme::dark_default();
        let fresh = Look::of(Choice::Server, &dark, false, false);
        assert!(fresh.theme.is_none() && fresh.declared.is_none(), "nothing, as the official client");
        assert_eq!(Look::of(Choice::Server, &dark, true, false).declared, Some(Colors::default()), "Rex's own colours");
        assert_eq!(Look::of(Choice::Rex, &dark, false, false).declared, Some(Colors::default()), "always reset");
        assert_eq!(fresh.surface, card(&dark), "panes sit on the desktop's card");
        assert_eq!(fresh.marks(), Marks { surface: Some(card(&dark)), ..Marks::default() }, "the app's own selection and cursor");
        assert_eq!(Pair::default().get(true), SERVER);
    }

    #[test]
    fn cosmic_is_ghosttys_colours_in_dark_and_merino_lights_in_light_on_the_desktops_card() {
        let dark = cosmic_theme::Theme::dark_default();
        let colors = cosmic_colors(&dark);
        let ghostty = Colors::ghostty();
        assert_eq!(colors.background, Some(card(&dark)));
        assert_eq!((&colors.foreground, &colors.palette, colors.dark), (&ghostty.foreground, &ghostty.palette, Some(true)));
        let light_theme = cosmic_theme::Theme::light_default();
        let light = cosmic_colors(&light_theme);
        let merino = Library::from_env().load(LIGHT).unwrap().colors;
        assert_eq!((light.background, light.dark), (Some(card(&light_theme)), Some(false)));
        assert_eq!((&light.foreground, &light.palette), (&merino.foreground, &merino.palette));
        assert_eq!(light.palette.len(), 16, "every terminal colour, not the server's");
        let look = Look::of(Choice::Cosmic, &dark, false, false);
        assert_eq!(look.declared.as_ref(), Some(&look.colors));
    }

    #[test]
    fn the_server_card_shows_its_own_colours_on_the_card_only_on_the_same_side() {
        let (dark, light) = (cosmic_theme::Theme::dark_default(), cosmic_theme::Theme::light_default());
        let own = Colors::ghostty().background.unwrap();
        assert_eq!(server_colors(&dark).background, Some(rex_backend::ground(own, card(&dark))));
        assert_eq!(server_colors(&light).background, Some(rex_backend::ground(own, card(&light))));
        assert_eq!(server_colors(&dark).palette, Colors::ghostty().palette);
    }

    #[test]
    fn a_theme_recolours_the_app_with_its_own_palette() {
        let system = cosmic_theme::Theme::dark_default();
        let rose = rex_backend::Library::from_env().load("rex/rose-pine").unwrap();
        let look = Look::of(Choice::Named(rose.clone()), &system, false, false);
        assert_eq!((&look.colors, look.declared.as_ref()), (&rose.colors, Some(&rose.colors)));
        let full = Look::of(Choice::Named(rose.clone()), &system, false, true);
        assert_eq!((&full.colors, full.declared.as_ref()), (&rose.colors.extended(), Some(&rose.colors.extended())));
        assert_eq!(full.colors.palette.len(), rose.colors.palette.len() + 240, "16-255 sent and painted too");
        for choice in [Choice::Server, Choice::Rex] {
            assert_eq!(Look::of(choice, &system, true, true).declared, Some(Colors::default()), "the server's own palette");
        }
        assert_eq!(Some(look.surface), rose.colors.background);
        let app = look.app_theme(&system);
        let t = app.cosmic();
        assert_eq!(hex(t.bg_color()), rose.chrome.ground);
        assert_eq!(hex(t.accent_color()), rose.chrome.accent);
        assert!(t.is_dark);
        assert_eq!(t.corner_radii, system.corner_radii, "preserves system corner radii");
        assert!(!t.frosted_windows, "preserves opaque window setting");
        let mut frosted = system.clone();
        frosted.frosted_windows = true;
        let glass = look.app_theme(&frosted);
        assert!(glass.cosmic().frosted_windows, "preserves frosted windows setting");
        assert!(glass.cosmic().background(true).base.alpha < 1.0, "frosted window background should be translucent");
        let marks = look.marks();
        assert_eq!((marks.selection, marks.cursor_text), (rose.colors.selection_background, rose.colors.cursor_text));
        let light = rex_backend::Library::from_env().load("rex/merino-light").unwrap();
        assert!(!Look::of(Choice::Named(light), &system, false, false).app_theme(&system).cosmic().is_dark);
    }

    #[test]
    fn each_appearance_keeps_its_own_theme() {
        let mut pair = Pair::default();
        assert_eq!((pair.get(true), pair.get(false)), (SERVER, SERVER));
        pair.set(true, "rex/rose-pine".to_owned());
        assert_eq!((pair.get(true), pair.get(false)), ("rex/rose-pine", SERVER));
    }
}
