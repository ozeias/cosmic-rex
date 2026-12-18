//! Pane and terminal appearance settings (adapted from rex-rune's settings defaults).
//! Saved as one config key per page, clamping loaded values to safe ranges.
use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Headers {
    /// Follow pane style (shown in Comfortable, hidden in Compact).
    #[default]
    Auto,
    Always,
    /// Float over the pane top on pointer hover without resizing the terminal.
    OnHover,
    Hidden,
}

impl Headers {
    pub const ALL: [Self; 4] = [Self::Auto, Self::Always, Self::OnHover, Self::Hidden];
    pub const LABELS: [&'static str; 4] = ["Automatic", "Always", "On hover", "Hidden"];
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Fill {
    #[default]
    Off,
    /// Extend nearest cell backgrounds, skipping rows where Ghostty avoids extending.
    Automatic,
    /// Extend every edge row except rows with Powerline glyphs (stretching them notches status lines).
    Always,
}

impl Fill {
    pub const ALL: [Self; 3] = [Self::Off, Self::Automatic, Self::Always];
    pub const LABELS: [&'static str; 3] = ["Off", "Automatic", "Always"];
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PaneLook {
    /// Edge-to-edge panes with hairlines (`true`) or rounded cards (`false`).
    pub compact: bool,
    pub headers: Headers,
    pub padding: [f32; 2],
    pub fill: Fill,
    /// Override active-pane outline (`None` follows pane style).
    pub outline: Option<bool>,
    pub outline_opacity: f32,
    pub inactive_text: f32,
    pub inactive_surface: f32,
    pub follow_mouse: bool,
    /// Terminal background opacity (0 to 1). Desktop translucency requires COSMIC's frosted windows.
    pub background_opacity: f32,
    /// Also apply `background_opacity` to program-colored backgrounds (Ghostty's
    /// `background-opacity-cells`). Inverse video stays opaque.
    pub opacity_cells: bool,
}

impl Default for PaneLook {
    fn default() -> Self {
        Self {
            compact: false,
            headers: Headers::Auto,
            padding: [8.0, 8.0],
            fill: Fill::Off,
            outline: None,
            outline_opacity: 0.5,
            inactive_text: 1.0,
            inactive_surface: 1.0,
            follow_mouse: false,
            background_opacity: 1.0,
            opacity_cells: false,
        }
    }
}

impl PaneLook {
    pub const PADDING: (f32, f32) = (0.0, 32.0);
    pub const FAINTEST: f32 = 0.2;

    pub fn normalize(mut self) -> Self {
        let d = Self::default();
        let clamp = |v: f32, least: f32, most: f32, or: f32| if v.is_finite() { v.clamp(least, most) } else { or };
        for (v, or) in self.padding.iter_mut().zip(d.padding) {
            *v = clamp(*v, Self::PADDING.0, Self::PADDING.1, or).round();
        }
        self.outline_opacity = clamp(self.outline_opacity, 0.1, 1.0, d.outline_opacity);
        self.inactive_text = clamp(self.inactive_text, Self::FAINTEST, 1.0, d.inactive_text);
        self.inactive_surface = clamp(self.inactive_surface, Self::FAINTEST, 1.0, d.inactive_surface);
        self.background_opacity = clamp(self.background_opacity, 0.0, 1.0, d.background_opacity);
        self
    }

    /// Effective opacity for program-colored cell backgrounds.
    pub fn cell_opacity(&self) -> f32 {
        if self.opacity_cells { self.background_opacity } else { 1.0 }
    }

    /// True when a fixed header row reserves height above each pane.
    pub fn header(&self) -> bool {
        match self.headers {
            Headers::Always => true,
            Headers::Auto => !self.compact,
            Headers::OnHover | Headers::Hidden => false,
        }
    }

    pub fn outlined(&self) -> bool {
        self.outline.unwrap_or(!self.compact)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CursorStyle {
    #[default]
    Block,
    Bar,
    Underline,
}

impl CursorStyle {
    pub const ALL: [Self; 3] = [Self::Block, Self::Bar, Self::Underline];
    pub const LABELS: [&'static str; 3] = ["Block", "Bar", "Underline"];

    pub fn shape(self) -> rex_backend::CursorShape {
        match self {
            Self::Block => rex_backend::CursorShape::Block,
            Self::Bar => rex_backend::CursorShape::Bar,
            Self::Underline => rex_backend::CursorShape::Underline,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Blink {
    #[default]
    Off,
    Slow,
    Normal,
    Fast,
}

impl Blink {
    pub const ALL: [Self; 4] = [Self::Off, Self::Slow, Self::Normal, Self::Fast];
    pub const LABELS: [&'static str; 4] = ["Off", "Slow", "Normal", "Fast"];

    pub fn interval(self) -> Option<Duration> {
        match self {
            Self::Off => None,
            Self::Slow => Some(Duration::from_millis(1000)),
            Self::Normal => Some(Duration::from_millis(600)),
            Self::Fast => Some(Duration::from_millis(300)),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SelectionColor {
    /// Use theme selection colors (falling back to accent fill and cell text).
    #[default]
    Theme,
    CellForeground,
    CellBackground,
}

impl SelectionColor {
    pub const ALL: [Self; 3] = [Self::Theme, Self::CellForeground, Self::CellBackground];
    pub const LABELS: [&'static str; 3] = ["Theme", "Cell foreground", "Cell background"];
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FontStyle {
    #[default]
    Regular,
    Italic,
    Bold,
    BoldItalic,
}

impl FontStyle {
    pub const ALL: [Self; 4] = [Self::Regular, Self::Italic, Self::Bold, Self::BoldItalic];
    pub const LABELS: [&'static str; 4] = ["Regular", "Italic", "Bold", "Bold Italic"];
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SpacingUnit {
    #[default]
    Points,
    Percent,
}

impl SpacingUnit {
    pub const ALL: [Self; 2] = [Self::Points, Self::Percent];
    pub const LABELS: [&'static str; 2] = ["Points", "Percent"];

    pub fn range(self) -> (i16, i16, i16) {
        match self {
            Self::Points => (-3, 12, 1),
            Self::Percent => (-30, 100, 5),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BoldItalic {
    #[default]
    Both,
    BoldOnly,
    ItalicOnly,
    Neither,
}

impl BoldItalic {
    pub const ALL: [Self; 4] = [Self::Both, Self::BoldOnly, Self::ItalicOnly, Self::Neither];
    pub const LABELS: [&'static str; 4] = ["Both", "Bold only", "Italic only", "Neither"];
}

/// Line height range and step in percent (1% steps matching macOS, while rex-rune steps by 5).
pub const LINE_HEIGHT: (i16, i16, i16) = (-20, 100, 1);

/// Behavior when closing a session's last tab (or when its last program exits). Unlike the core,
/// this client defaults to closing the session.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum LastTab {
    #[default]
    CloseSession,
    KeepSession,
}

impl LastTab {
    pub const ALL: [Self; 2] = [Self::CloseSession, Self::KeepSession];
    pub const LABELS: [&'static str; 2] = ["Close session", "Keep session"];
}

/// How long closed panes, tabs, and sessions can be restored.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum UndoClose {
    Off,
    #[default]
    OneMinute,
    FiveMinutes,
    TenMinutes,
}

impl UndoClose {
    pub const ALL: [Self; 4] = [Self::Off, Self::OneMinute, Self::FiveMinutes, Self::TenMinutes];
    pub const LABELS: [&'static str; 4] = ["Off", "1 minute", "5 minutes", "10 minutes"];

    /// Hold duration in seconds (0 when closes are final).
    pub fn secs(self) -> u32 {
        match self {
            Self::Off => 0,
            Self::OneMinute => 60,
            Self::FiveMinutes => 300,
            Self::TenMinutes => 600,
        }
    }
}

/// Whether the toolbar stays fixed, floats on top-edge hover, or stays hidden until revealed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ToolbarBehavior {
    #[default]
    Always,
    OnHover,
    Hidden,
}

impl ToolbarBehavior {
    pub const ALL: [Self; 3] = [Self::Always, Self::OnHover, Self::Hidden];
    pub const LABELS: [&'static str; 3] = ["Always show", "Show on hover", "Hidden"];
}

/// Which program icons are rendered in their brand color (matching rex-rune's `TabIconColor`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum IconColor {
    /// Matches Rex on macOS default.
    #[default]
    Always,
    ActivePane,
    ActiveTab,
    Never,
}

impl IconColor {
    pub const ALL: [Self; 4] = [Self::Always, Self::ActivePane, Self::ActiveTab, Self::Never];
    pub const LABELS: [&'static str; 4] = ["Always", "Active pane", "Active tab", "Never"];

    /// Whether an icon should be colored (`on_screen` is the active tab/pane, `first` is the focused pane's icon).
    pub fn colors(self, on_screen: bool, first: bool) -> bool {
        match self {
            Self::Always => true,
            Self::ActivePane => on_screen && first,
            Self::ActiveTab => on_screen,
            Self::Never => false,
        }
    }
}

/// Interface settings for toolbar behavior, tab icons, closing tabs, and Undo close.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TabLook {
    pub last_tab: LastTab,
    pub undo_close: UndoClose,
    /// Confirm before closing a pane, tab, or session. When off, closes happen immediately and can
    /// be restored with Undo close.
    pub confirm_close: bool,
    pub toolbar: ToolbarBehavior,
    /// Maximum distinct program icons per tab (focused pane first).
    pub icons: u8,
    pub icon_color: IconColor,
}

impl TabLook {
    pub const MAX_ICONS: u8 = 5;

    pub fn normalize(mut self) -> Self {
        self.icons = self.icons.min(Self::MAX_ICONS);
        self
    }
}

impl Default for TabLook {
    fn default() -> Self {
        Self {
            last_tab: LastTab::default(),
            undo_close: UndoClose::default(),
            confirm_close: false,
            toolbar: ToolbarBehavior::default(),
            // Match Rex on macOS default.
            icons: 3,
            icon_color: IconColor::default(),
        }
    }
}

/// Variable font stroke weight (CSS scale: 400 regular, 700 bold).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Weight(pub u16);

impl Default for Weight {
    fn default() -> Self {
        Self(400)
    }
}

impl Weight {
    /// Allowed `(min, max, step)` before clamping to the font's own axis range.
    pub const RANGE: (u16, u16, u16) = (100, 900, 100);
}

/// Bar and underline cursor thickness in half-pixel steps (0.5 to 3 px, default 1 px matching Rex for Windows).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct CursorThickness(pub u8);

impl Default for CursorThickness {
    fn default() -> Self {
        Self(2)
    }
}

impl CursorThickness {
    pub const RANGE: (u8, u8) = (1, 6);

    pub fn px(self) -> f32 {
        f32::from(self.0) / 2.0
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct TermLook {
    /// Default cursor shape when a program doesn't set one.
    pub cursor: CursorStyle,
    /// Always draw `cursor`, ignoring program shape changes.
    pub cursor_force: bool,
    pub cursor_thickness: CursorThickness,
    pub cursor_rounded: bool,
    pub blink: Blink,
    pub selection_text: SelectionColor,
    pub selection_fill: SelectionColor,
    pub selection_rounded: bool,
    pub style: FontStyle,
    pub line_height: i16,
    /// Applied only to variable fonts (bold text still uses bold).
    pub weight: Weight,
    pub spacing: i16,
    pub spacing_unit: SpacingUnit,
    /// Only active when character spacing is 0.
    pub ligatures: bool,
    pub bold_italic: BoldItalic,
    /// Keep OSC 11 backgrounds set by programs instead of blending them into the app surface.
    pub keep_program_background: bool,
}

impl TermLook {
    pub fn normalize(mut self) -> Self {
        self.line_height = self.line_height.clamp(LINE_HEIGHT.0, LINE_HEIGHT.1);
        self.weight = Weight(self.weight.0.clamp(Weight::RANGE.0, Weight::RANGE.1));
        self.cursor_thickness = CursorThickness(self.cursor_thickness.0.clamp(CursorThickness::RANGE.0, CursorThickness::RANGE.1));
        let (least, most, _) = self.spacing_unit.range();
        self.spacing = self.spacing.clamp(least, most);
        self
    }

    pub fn ligatures_on(&self) -> bool {
        self.ligatures && self.spacing == 0
    }

    pub fn spacing_px(&self, advance: f32) -> f32 {
        match self.spacing_unit {
            SpacingUnit::Points => f32::from(self.spacing),
            SpacingUnit::Percent => advance * f32::from(self.spacing) / 100.0,
        }
    }
}

/// Resolve selected cell `(fill, text)` colors (matching rex-rune `selected_colors`).
/// `None` fill uses the app accent, and `None` text keeps the cell's foreground.
pub fn selected(
    fill_from: SelectionColor,
    text_from: SelectionColor,
    theme: (Option<u32>, Option<u32>),
    text: u32,
    ground: u32,
) -> (Option<u32>, Option<u32>) {
    let fill = match fill_from {
        SelectionColor::Theme => theme.0,
        SelectionColor::CellForeground => Some(text),
        SelectionColor::CellBackground => Some(ground),
    };
    let ink = match text_from {
        SelectionColor::Theme => theme.1,
        SelectionColor::CellForeground => Some(text),
        SelectionColor::CellBackground => Some(ground),
    };
    // Swap to the cell's opposite color if a cell-based choice would hide text against its fill.
    let cells = fill_from != SelectionColor::Theme || text_from != SelectionColor::Theme;
    match (fill, ink) {
        (Some(f), Some(i)) if cells && f == i && text != ground => (fill, Some(if f == ground { text } else { ground })),
        (Some(f), None) if cells && f == text && text != ground => (fill, Some(ground)),
        _ => (fill, ink),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_from_a_file_land_in_their_ranges() {
        let wild = PaneLook {
            padding: [-4.0, f32::NAN],
            outline_opacity: 9.0,
            inactive_text: 0.0,
            inactive_surface: f32::INFINITY,
            ..PaneLook::default()
        }
        .normalize();
        assert_eq!(wild.padding, [0.0, 8.0]);
        assert_eq!((wild.outline_opacity, wild.inactive_text, wild.inactive_surface), (1.0, 0.2, 1.0));
        let text = TermLook { line_height: 900, spacing: -40, spacing_unit: SpacingUnit::Percent, ..TermLook::default() };
        assert_eq!((text.normalize().line_height, text.normalize().spacing), (100, -30));
        let points = TermLook { spacing: -40, ..TermLook::default() }.normalize();
        assert_eq!(points.spacing, -3);
        assert_eq!(TermLook { weight: Weight(5000), ..TermLook::default() }.normalize().weight, Weight(900));
        assert_eq!(TermLook::default().weight, Weight(400), "regular until set");
        let thick = |t: u8| TermLook { cursor_thickness: CursorThickness(t), ..TermLook::default() }.normalize().cursor_thickness;
        assert_eq!((thick(0).px(), thick(9).px(), TermLook::default().cursor_thickness.px()), (0.5, 3.0, 1.0));
        let opacity = |background_opacity: f32| PaneLook { background_opacity, ..PaneLook::default() }.normalize();
        assert_eq!((opacity(-1.0).background_opacity, opacity(f32::NAN).background_opacity), (0.0, 1.0));
    }

    #[test]
    fn colored_cells_keep_full_opacity_until_asked() {
        let see_through = PaneLook { background_opacity: 0.7, ..PaneLook::default() };
        assert_eq!(see_through.cell_opacity(), 1.0);
        assert_eq!(PaneLook { opacity_cells: true, ..see_through }.cell_opacity(), 0.7);
        assert_eq!(PaneLook::default().background_opacity, 1.0, "opaque until set");
    }

    #[test]
    fn headers_and_the_outline_follow_the_pane_style_until_set() {
        let comfortable = PaneLook::default();
        let compact = PaneLook { compact: true, ..comfortable };
        assert!(comfortable.header() && comfortable.outlined());
        assert!(!compact.header() && !compact.outlined());
        assert!(PaneLook { headers: Headers::Always, ..compact }.header());
        for headers in [Headers::OnHover, Headers::Hidden] {
            assert!(!PaneLook { headers, ..comfortable }.header(), "{headers:?} takes no room");
        }
        assert!(PaneLook { outline: Some(true), ..compact }.outlined());
        assert!(!PaneLook { outline: Some(false), ..comfortable }.outlined());
    }

    #[test]
    fn ligatures_need_no_spacing_and_spacing_counts_in_its_unit() {
        let on = TermLook { ligatures: true, ..TermLook::default() };
        assert!(on.ligatures_on());
        assert!(!TermLook { spacing: 1, ..on }.ligatures_on());
        assert_eq!(TermLook { spacing: 2, ..on }.spacing_px(8.0), 2.0);
        let percent = TermLook { spacing: 25, spacing_unit: SpacingUnit::Percent, ..on };
        assert_eq!(percent.spacing_px(8.0), 2.0);
    }

    #[test]
    fn a_selection_takes_the_theme_or_the_cells_own_colours() {
        use SelectionColor::{CellBackground as Bg, CellForeground as Fg, Theme};
        let (text, ground) = (0xeeeeee, 0x101010);
        assert_eq!(selected(Theme, Theme, (None, None), text, ground), (None, None), "accent, own text");
        assert_eq!(selected(Theme, Theme, (Some(0x334455), Some(0xffffff)), text, ground), (Some(0x334455), Some(0xffffff)));
        assert_eq!(selected(Fg, Bg, (None, None), text, ground), (Some(text), Some(ground)), "inverse");
        assert_eq!(selected(Fg, Theme, (None, None), text, ground), (Some(text), Some(ground)), "text would vanish");
        assert_eq!(selected(Fg, Fg, (None, None), text, ground), (Some(text), Some(ground)));
        assert_eq!(selected(Bg, Bg, (None, None), text, ground), (Some(ground), Some(text)));
        assert_eq!(selected(Bg, Fg, (None, None), 0x202020, 0x202020), (Some(0x202020), Some(0x202020)), "nothing to swap");
    }

    #[test]
    fn the_last_tab_closes_its_session_without_asking_and_closes_stay_undoable_for_a_minute_until_set() {
        let tabs = TabLook::default();
        assert_eq!((tabs.last_tab, tabs.undo_close.secs(), tabs.toolbar), (LastTab::CloseSession, 60, ToolbarBehavior::Always));
        assert!(!tabs.confirm_close, "closes happen at once");
        assert_eq!((tabs.icons, tabs.icon_color), (3, IconColor::Always), "tab icons start as on macOS");
        assert_eq!(UndoClose::Off.secs(), 0, "closed for good at once");
        assert_eq!(UndoClose::TenMinutes.secs(), 600, "the longest a server holds a close");
        use cosmic::cosmic_config::ConfigGet as _;
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-config");
        let config = cosmic::cosmic_config::Config::with_custom_path("tab-look-test", 1, dir.clone()).unwrap();
        std::fs::create_dir_all(dir.join("cosmic/tab-look-test/v1")).unwrap();
        std::fs::write(dir.join("cosmic/tab-look-test/v1/tab_look"), "(last_tab: KeepSession)").unwrap();
        let older = config.get::<TabLook>("tab_look").unwrap();
        assert_eq!((older.last_tab, older.confirm_close), (LastTab::KeepSession, false), "a saved choice stays");
    }

    #[test]
    fn a_blink_shows_then_hides_for_its_interval() {
        assert_eq!(Blink::Off.interval(), None);
        assert!(Blink::Fast.interval() < Blink::Normal.interval() && Blink::Normal.interval() < Blink::Slow.interval());
    }
}
