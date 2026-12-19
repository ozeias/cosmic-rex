//! Color themes from Rex's built-in catalog, Ghostty theme directories, and imported files.
//!
//! Terminal colors are sent to Rex servers via `terminal.set_theme` (applied to panes owned by
//! this client or unclaimed, new tabs/splits, and reconnects). Panes owned by another client keep
//! that client's theme. Cursor-text and selection colors are drawn locally.
use rex_rune::{
    chrome_theme::{BUILTINS, PaletteSpec, derive},
    terminal_theme::{BUILTIN_PREFIX, TerminalTheme, ThemeDirs},
};
use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
};

/// Terminal colors as `0xRRGGBB` (omitted fields fall back to server defaults).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Colors {
    pub background: Option<u32>,
    pub foreground: Option<u32>,
    pub cursor: Option<u32>,
    pub cursor_text: Option<u32>,
    pub selection_background: Option<u32>,
    pub selection_foreground: Option<u32>,
    pub palette: Vec<(u8, u32)>,
    /// Explicit light/dark override (otherwise inferred from background).
    pub dark: Option<bool>,
}

/// Resolved `0xRRGGBB` colors for a theme preview card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Swatch {
    pub background: u32,
    pub foreground: u32,
    pub cursor: u32,
    pub cursor_text: u32,
    pub selection_background: Option<u32>,
    pub selection_foreground: u32,
    pub ansi: [u32; 8],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chrome {
    pub dark: bool,
    pub ground: u32,
    pub raised: u32,
    pub ink: u32,
    pub muted: u32,
    pub accent: u32,
    pub live: u32,
    pub warning: u32,
    pub danger: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Rex,
    Imported,
    Ghostty,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    /// Theme ID: `rex/<id>`, `imported:<file>`, or `ghostty:<file>`.
    pub id: String,
    pub name: String,
    pub source: Source,
    pub chrome: Chrome,
    pub colors: Colors,
}

const IMPORTED: &str = "imported:";
const GHOSTTY: &str = "ghostty:";
const MAX_BYTES: u64 = 256 * 1024;

impl Colors {
    fn from_core(t: &TerminalTheme) -> Self {
        Self {
            background: t.background,
            foreground: t.foreground,
            cursor: t.cursor,
            cursor_text: t.cursor_text,
            selection_background: t.selection_background,
            selection_foreground: t.selection_foreground,
            palette: t.palette.clone(),
            dark: t.scheme.map(|s| s == "dark"),
        }
    }

    pub(crate) fn core(&self) -> TerminalTheme {
        TerminalTheme {
            background: self.background,
            foreground: self.foreground,
            cursor: self.cursor,
            cursor_text: self.cursor_text,
            selection_background: self.selection_background,
            selection_foreground: self.selection_foreground,
            palette: self.palette.clone(),
            scheme: self.dark.map(|dark| if dark { "dark" } else { "light" }),
        }
    }

    pub fn ansi(&self, index: u8) -> Option<u32> {
        self.palette.iter().find(|(i, _)| *i == index).map(|&(_, c)| c)
    }

    pub fn swatch(&self) -> Swatch {
        let own = Self::ghostty();
        let foreground = self.foreground.or(own.foreground).unwrap_or(0xffffff);
        let background = self.background.or(own.background).unwrap_or(0x000000);
        Swatch {
            background,
            foreground,
            cursor: self.cursor.unwrap_or(foreground),
            cursor_text: self.cursor_text.unwrap_or(background),
            selection_background: self.selection_background,
            selection_foreground: self.selection_foreground.unwrap_or(foreground),
            ansi: std::array::from_fn(|i| self.ansi(i as u8).or(own.ansi(i as u8)).unwrap_or(0x808080)),
        }
    }

    /// Return a copy with palette indices 16-255 generated via Ghostty's CIELAB cube and gray ramp
    /// from this theme's colors (preserving any explicitly set indices and falling back to Ghostty defaults).
    pub fn extended(&self) -> Self {
        use ghostty_vt::style::{Palette, RgbColor};
        let own = Self::ghostty();
        let rgb = |c: u32| {
            let [_, r, g, b] = c.to_be_bytes();
            RgbColor { r, g, b }
        };
        let mut base = Palette::default();
        for i in 0..16u8 {
            if let Some(c) = self.ansi(i).or(own.ansi(i)) {
                base.0[usize::from(i)] = rgb(c);
            }
        }
        let background = rgb(self.background.or(own.background).unwrap_or(0x000000));
        let foreground = rgb(self.foreground.or(own.foreground).unwrap_or(0xffffff));
        let generated = Palette::generate(Some(&base), None, background, foreground, true);
        let mut out = self.clone();
        for i in 16..=255u8 {
            if self.ansi(i).is_none() {
                let c = generated.0[usize::from(i)];
                out.palette.push((i, u32::from_be_bytes([0, c.r, c.g, c.b])));
            }
        }
        out
    }

    /// Ghostty's default foreground, background, and 16 ANSI colors read from the linked `ghostty-vt` library.
    pub fn ghostty() -> &'static Colors {
        static OWN: std::sync::OnceLock<Colors> = std::sync::OnceLock::new();
        OWN.get_or_init(|| {
            use ghostty_vt::{Terminal, terminal::Options};
            let terminal = Terminal::new(Options { cols: 1, rows: 1, max_scrollback: 0 }).ok();
            let frame = terminal.as_ref().and_then(|t| rex_rune::terminal::Renderer::new().ok()?.frame(t).ok());
            let palette = terminal.as_ref().and_then(|t| t.default_color_palette().ok());
            let rgb = |c: ghostty_vt::style::RgbColor| u32::from_be_bytes([0, c.r, c.g, c.b]);
            Colors {
                background: frame.as_ref().map(|f| f.bg),
                foreground: frame.as_ref().map(|f| f.fg),
                palette: palette.map_or_else(Vec::new, |p| (0..16).map(|i| (i, rgb(p.0[usize::from(i)]))).collect()),
                ..Colors::default()
            }
        })
    }
}

/// Return the drawn pane background (matching the official client): uses `surface` when `frame_bg`
/// and `surface` share the same light/dark polarity, otherwise keeps `frame_bg` so default text stays readable.
pub fn ground(frame_bg: u32, surface: u32) -> u32 {
    use rex_rune::color::is_light;
    if is_light(frame_bg) == is_light(surface) { surface } else { frame_bg }
}

impl Chrome {
    fn from_core(p: &PaletteSpec) -> Self {
        Self {
            dark: p.dark,
            ground: p.ground,
            raised: p.surface_raised.unwrap_or(p.popover),
            ink: p.ink,
            muted: p.muted,
            accent: p.accent,
            live: p.live,
            warning: p.warning,
            danger: p.danger,
        }
    }
}

pub struct Library {
    imported: Option<PathBuf>,
    ghostty: ThemeDirs,
}

impl Library {
    /// Load imported themes from `$XDG_CONFIG_HOME/cosmic-rex/themes` and Ghostty themes from its standard directories.
    pub fn from_env() -> Self {
        Self { imported: crate::config_home().map(|c| c.join("cosmic-rex/themes")), ghostty: ThemeDirs::from_env() }
    }

    #[cfg(test)]
    fn at(imported: &Path, ghostty: &Path) -> Self {
        Self {
            imported: Some(imported.to_owned()),
            ghostty: ThemeDirs { user: None, system: vec![ghostty.to_owned()] },
        }
    }

    fn imported_dirs(&self) -> ThemeDirs {
        ThemeDirs { user: self.imported.clone(), system: Vec::new() }
    }

    /// Load all themes (Rex built-ins, imported, then Ghostty), reading each file once. Reads theme
    /// files, so run off the UI thread.
    fn all(&self) -> Vec<Theme> {
        let mut themes: Vec<Theme> = BUILTINS.iter().map(builtin).collect();
        let read = |dirs: &ThemeDirs, prefix, source| {
            dirs.read_all().into_iter().map(move |(info, terminal)| theme(prefix, source, &info.name, &terminal))
        };
        themes.extend(read(&self.imported_dirs(), IMPORTED, Source::Imported));
        themes.extend(read(&self.ghostty, GHOSTTY, Source::Ghostty));
        themes
    }

    pub async fn read_all(self) -> Vec<Theme> {
        let (done, wait) = flume::bounded(1);
        std::thread::spawn(move || {
            let _ = done.send(self.all());
        });
        wait.recv_async().await.unwrap_or_default()
    }

    pub fn load(&self, id: &str) -> Result<Theme, String> {
        if let Some(name) = id.strip_prefix(GHOSTTY) {
            return file(&self.ghostty, GHOSTTY, Source::Ghostty, name);
        }
        if let Some(name) = id.strip_prefix(IMPORTED) {
            return file(&self.imported_dirs(), IMPORTED, Source::Imported, name);
        }
        let key = id.strip_prefix(BUILTIN_PREFIX).ok_or_else(|| format!("“{id}” is not a theme"))?;
        BUILTINS.iter().find(|b| b.id == key).map(builtin).ok_or_else(|| format!("Rex has no theme “{key}”"))
    }

    /// Validate and copy a Ghostty theme file into the imported directory without overwriting existing different themes.
    pub fn import(&self, path: &Path) -> Result<String, String> {
        let name = path.file_name().and_then(|n| n.to_str()).ok_or("The file has no usable name")?;
        if !valid_name(name) {
            return Err(format!("“{}” can't be a theme name", crate::plain(name, 80)));
        }
        let text = read_small(path)?;
        TerminalTheme::parse(name, &text).map_err(|e| e.to_string())?;
        let dir = self.imported.as_ref().ok_or("There is no folder to import themes into")?;
        std::fs::create_dir_all(dir).map_err(|e| format!("{} could not be made: {e}", dir.display()))?;
        let target = dir.join(name);
        let id = format!("{IMPORTED}{name}");
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&target) {
            Ok(mut out) => {
                if let Err(e) = out.write_all(text.as_bytes()) {
                    // A part-written file would refuse the next try as a different theme.
                    let _ = std::fs::remove_file(&target);
                    return Err(format!("{} could not be written: {e}", target.display()));
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                if read_small(&target).ok().as_deref() != Some(text.as_str()) {
                    return Err(format!("A different theme named “{name}” is already imported"));
                }
            }
            Err(e) => return Err(format!("{} could not be written: {e}", target.display())),
        }
        Ok(id)
    }

    /// Delete an imported theme file (only `imported:` themes are allowed, missing files succeed).
    pub fn remove(&self, id: &str) -> Result<(), String> {
        let name = id.strip_prefix(IMPORTED).filter(|n| valid_name(n));
        let name = name.ok_or_else(|| format!("“{}” is not an imported theme", crate::plain(id, 80)))?;
        let dir = self.imported.as_ref().ok_or("There is no folder of imported themes")?;
        let target = dir.join(name);
        match std::fs::remove_file(&target) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("{} could not be removed: {e}", target.display())),
            _ => Ok(()),
        }
    }

    /// Import a Ghostty theme by name from the first matching theme directory.
    pub fn import_ghostty(&self, name: &str) -> Result<String, String> {
        if !valid_name(name) {
            return Err(format!("“{}” can't be a theme name", crate::plain(name, 80)));
        }
        let mut dirs = self.ghostty.user.iter().chain(&self.ghostty.system);
        let path = dirs.find_map(|d| Some(d.join(name)).filter(|p| p.is_file())).ok_or(format!("Ghostty has no theme “{name}”"))?;
        self.import(&path)
    }
}

fn builtin(b: &rex_rune::chrome_theme::Builtin) -> Theme {
    Theme {
        id: format!("{BUILTIN_PREFIX}{}", b.id),
        name: b.name.to_owned(),
        source: Source::Rex,
        chrome: Chrome::from_core(&b.palette),
        colors: Colors::from_core(&b.theme()),
    }
}

fn file(dirs: &ThemeDirs, prefix: &str, source: Source, name: &str) -> Result<Theme, String> {
    Ok(theme(prefix, source, name, &dirs.load(name).map_err(|e| e.to_string())?))
}

fn theme(prefix: &str, source: Source, name: &str, terminal: &TerminalTheme) -> Theme {
    let chrome = Chrome::from_core(&derive::derive_from_terminal(terminal, &Default::default()));
    Theme { id: format!("{prefix}{name}"), name: name.to_owned(), source, chrome, colors: Colors::from_core(terminal) }
}

/// Ensure a theme filename stays within its directory.
fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.chars().count() <= 128
        && !name.starts_with('.')
        && !name.contains(['/', '\\', ':'])
        && !name.chars().any(char::is_control)
}

fn read_small(path: &Path) -> Result<String, String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("{} could not be read: {e}", path.display()))?;
    if !meta.is_file() || meta.len() > MAX_BYTES {
        return Err(format!("{} is not a theme file (at most 256 KB)", path.display()));
    }
    let mut text = String::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(MAX_BYTES).read_to_string(&mut text))
        .map_err(|e| format!("{} could not be read: {e}", path.display()))?;
    Ok(text)
}

/// Theme IDs configured in Ghostty's config (`theme = X` or `theme = light:X,dark:Y`).
pub fn ghostty_choice() -> Vec<String> {
    let Some(config) = crate::config_home() else { return Vec::new() };
    let dir = config.join("ghostty");
    let text = ["config.ghostty", "config"].iter().find_map(|name| read_small(&dir.join(name)).ok());
    text.map(|t| theme_names(&t)).unwrap_or_default().into_iter().map(|n| format!("{GHOSTTY}{n}")).collect()
}

fn theme_names(config: &str) -> Vec<String> {
    let value = config.lines().rev().map(str::trim).filter(|l| !l.starts_with('#')).find_map(|line| {
        let (key, value) = line.split_once('=')?;
        (key.trim() == "theme").then(|| value.trim().trim_matches('"').to_owned())
    });
    let Some(value) = value else { return Vec::new() };
    let mut names: Vec<String> = value
        .split(',')
        .map(|part| part.trim().strip_prefix("light:").or_else(|| part.trim().strip_prefix("dark:")).unwrap_or(part.trim()))
        .filter(|n| valid_name(n))
        .map(str::to_owned)
        .collect();
    names.dedup();
    names
}

/// Apply theme colors as defaults on a local Ghostty terminal (`None` resets to built-in defaults).
pub(crate) fn paint(terminal: &mut ghostty_vt::Terminal, colors: Option<&Colors>) {
    use ghostty_vt::style::RgbColor;
    let rgb = |c: u32| RgbColor { r: (c >> 16) as u8, g: (c >> 8) as u8, b: c as u8 };
    let none = Colors::default();
    let colors = colors.unwrap_or(&none);
    let _ = terminal.set_default_fg_color(colors.foreground.map(rgb));
    let _ = terminal.set_default_bg_color(colors.background.map(rgb));
    let _ = terminal.set_default_cursor_color(colors.cursor.map(rgb));
    let _ = terminal.set_default_color_palette(None);
    if !colors.palette.is_empty()
        && let Ok(mut palette) = terminal.default_color_palette()
    {
        for &(i, c) in &colors.palette {
            palette.0[usize::from(i)] = rgb(c);
        }
        let _ = terminal.set_default_color_palette(Some(palette));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MOCHA: &str = "palette = 1=#f38ba8\nbackground = #1e1e2e\nforeground = #cdd6f4\nselection-background = #f5e0dc\n";

    fn library(test: &str) -> (PathBuf, Library) {
        let root = std::env::temp_dir().join(format!("cosmic-rex-themes-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (imported, ghostty) = (root.join("imported"), root.join("ghostty"));
        std::fs::create_dir_all(&ghostty).unwrap();
        std::fs::write(ghostty.join("Catppuccin Mocha"), MOCHA).unwrap();
        std::fs::write(ghostty.join("broken"), "font-size = 13\n").unwrap();
        let library = Library::at(&imported, &ghostty);
        (root, library)
    }

    #[test]
    fn rex_themes_come_first_with_both_their_app_and_terminal_colours() {
        let (root, library) = library("rex");
        let all = library.all();
        assert_eq!(all.iter().filter(|t| t.source == Source::Rex).count(), BUILTINS.len());
        assert!(BUILTINS.len() >= 50, "the Rex app's catalogue");
        let rose = library.load("rex/rose-pine").unwrap();
        assert_eq!((rose.name.as_str(), rose.colors.background, rose.chrome.ground), ("Rosé Pine", Some(0x191724), 0x191724));
        assert_eq!(rose.colors.ansi(1), Some(0xeb6f92));
        assert_eq!(rose.colors.dark, Some(true));
        let midnight = library.load("rex/midnight").unwrap();
        assert_eq!(midnight.colors.foreground, None, "Rex's own colours on the navy");
        assert!(library.load("rex/nothing").is_err() && library.load("midnight").is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn ghostty_themes_are_listed_after_rex_and_get_derived_app_colours() {
        let (root, library) = library("ghostty");
        let all = library.all();
        let ghostty: Vec<&Theme> = all.iter().filter(|t| t.source == Source::Ghostty).collect();
        assert_eq!(ghostty.len(), 1, "the broken file is left out");
        let mocha = ghostty[0];
        assert_eq!(mocha.id, "ghostty:Catppuccin Mocha");
        assert_eq!(mocha.colors.background, Some(0x1e1e2e));
        assert_eq!(mocha.colors.selection_background, Some(0xf5e0dc));
        assert!(mocha.chrome.dark);
        assert_eq!(library.load("ghostty:Catppuccin Mocha").unwrap(), *mocha);
        assert!(library.load("ghostty:../ghostty/Catppuccin Mocha").is_err(), "names never leave the folder");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn importing_copies_a_theme_once_and_never_replaces_another() {
        let (root, library) = library("import");
        let file = root.join("After Hours");
        std::fs::write(&file, MOCHA).unwrap();
        assert_eq!(library.import(&file).unwrap(), "imported:After Hours");
        assert_eq!(library.import(&file).unwrap(), "imported:After Hours", "the same file again is fine");
        let theme = library.load("imported:After Hours").unwrap();
        assert_eq!((theme.source, theme.colors.foreground), (Source::Imported, Some(0xcdd6f4)));
        assert!(library.all().iter().any(|t| t.id == "imported:After Hours"));
        std::fs::write(&file, "background = #000000\n").unwrap();
        assert!(library.import(&file).unwrap_err().contains("already imported"));
        assert_eq!(library.load("imported:After Hours").unwrap().colors.background, Some(0x1e1e2e), "kept");
        let junk = root.join("notes.txt");
        std::fs::write(&junk, "hello\n").unwrap();
        assert!(library.import(&junk).is_err(), "not a theme");
        let hidden = root.join(".hidden");
        std::fs::write(&hidden, MOCHA).unwrap();
        assert!(library.import(&hidden).is_err());
        let big = root.join("big");
        std::fs::write(&big, "#".repeat(MAX_BYTES as usize + 1)).unwrap();
        assert!(library.import(&big).is_err());
        assert_eq!(library.import_ghostty("Catppuccin Mocha").unwrap(), "imported:Catppuccin Mocha");
        assert!(library.import_ghostty("Nothing").is_err() && library.import_ghostty("../imported/After Hours").is_err());
        library.remove("imported:After Hours").unwrap();
        assert!(library.load("imported:After Hours").is_err());
        library.remove("imported:After Hours").expect("already gone is fine");
        for id in ["rex/merino-light", "ghostty:Catppuccin Mocha", "imported:../ghostty/Catppuccin Mocha", "imported:"] {
            assert!(library.remove(id).is_err(), "{id}");
        }
        assert!(library.load("ghostty:Catppuccin Mocha").is_ok() && library.load("imported:Catppuccin Mocha").is_ok());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn an_extended_palette_runs_from_the_themes_own_colors_and_keeps_what_it_sets() {
        let theme = Colors {
            background: Some(0xfdf6e3),
            foreground: Some(0x002b36),
            palette: vec![(1, 0xdc322f), (200, 0x123456)],
            ..Colors::default()
        };
        let full = theme.extended();
        let at = |i| full.ansi(i).unwrap();
        assert_eq!(full.palette.len(), 2 + 239, "16-255 once each, beside the theme's own");
        assert_eq!((at(1), at(200)), (0xdc322f, 0x123456), "kept");
        assert_eq!(full.ansi(2), None, "base colors stay the theme's or the server's");
        assert_eq!(at(16), 0xfdf6e3, "the cube starts at the background on a light theme");
        assert_ne!(at(231), at(16));
        let ramp = |i| rex_rune::color::luminance(at(i));
        assert!(ramp(232) > ramp(255), "the ramp runs from the light background to the dark text");
        assert_eq!(Colors::default().extended().palette.len(), 240, "Ghostty's own colors");
        assert_eq!((full.background, full.foreground), (theme.background, theme.foreground));
    }

    #[test]
    fn ghosttys_own_theme_is_read_from_its_config() {
        assert_eq!(theme_names("theme = \"TokyoNight Night\"\nfont-size = 14\n"), ["TokyoNight Night"]);
        assert_eq!(theme_names("theme = light:Rose Pine Dawn,dark:Rose Pine\n"), ["Rose Pine Dawn", "Rose Pine"]);
        assert_eq!(theme_names("theme = a\n# theme = b\ntheme = c\n"), ["c"], "the last line wins");
        assert!(theme_names("theme = ../../etc/passwd\n").is_empty());
        assert!(theme_names("font-size = 14\n").is_empty());
    }

    #[test]
    fn a_card_fills_in_what_a_theme_leaves_to_the_server() {
        let (root, library) = library("swatch");
        let rose = library.load("rex/rose-pine").unwrap().colors.swatch();
        assert_eq!((rose.background, rose.foreground, rose.cursor_text), (0x191724, 0xe0def4, 0x191724));
        assert_eq!((rose.selection_background, rose.ansi[1]), (Some(0x403d52), 0xeb6f92));
        let midnight = library.load("rex/midnight").unwrap().colors.swatch();
        let own = Colors::ghostty().swatch();
        assert_eq!((midnight.background, midnight.foreground, midnight.ansi), (0x001528, own.foreground, own.ansi), "the terminal's own");
        assert_eq!(midnight.cursor, own.foreground);
        assert_eq!(midnight.selection_background, None, "the app draws its own");
        assert_eq!(Colors::ghostty().palette.len(), 16);
        assert_ne!(own.ansi[1], own.ansi[2], "a real palette");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_panes_own_background_gives_way_to_the_app_only_on_the_same_side() {
        assert_eq!(ground(0x000000, 0x1b1b1b), 0x1b1b1b, "Rex's black under a dark app");
        assert_eq!(ground(0x1a1b26, 0x2e2e2e), 0x2e2e2e, "another device's dark theme too");
        assert_eq!(ground(0x000000, 0xf6f6f6), 0x000000, "kept under a light app, so its text stays readable");
        assert_eq!(ground(0xfdf6e3, 0xf6f6f6), 0xf6f6f6);
    }

    #[test]
    fn a_painted_terminal_draws_in_the_themes_colours_and_unpainted_goes_back() {
        use ghostty_vt::{Terminal, terminal::Options};
        let mut terminal = Terminal::new(Options { cols: 10, rows: 2, max_scrollback: 0 }).unwrap();
        let before = terminal.default_bg_color().unwrap();
        let colors = Colors { background: Some(0x102030), foreground: Some(0xa0b0c0), palette: vec![(1, 0x123456)], ..Colors::default() };
        paint(&mut terminal, Some(&colors));
        let rgb = |c: ghostty_vt::style::RgbColor| (u32::from(c.r) << 16) | (u32::from(c.g) << 8) | u32::from(c.b);
        assert_eq!(terminal.bg_color().unwrap().map(rgb), Some(0x102030));
        assert_eq!(terminal.fg_color().unwrap().map(rgb), Some(0xa0b0c0));
        assert_eq!(rgb(terminal.color_palette().unwrap().0[1]), 0x123456);
        paint(&mut terminal, None);
        assert_eq!(terminal.default_bg_color().unwrap(), before);
    }
}
