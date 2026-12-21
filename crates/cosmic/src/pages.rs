//! The pages of the Settings window.
use crate::{
    Message,
    activity::Settings,
    contrast::Contrast,
    grid,
    icons,
    look::{
        BoldItalic, Blink, CursorStyle, CursorThickness, Fill, FontStyle, Headers, IconColor, LINE_HEIGHT, LastTab, PaneLook, SelectionColor,
        SpacingUnit, TabLook, TermLook, ToolbarBehavior, UndoClose, Weight,
    },
    themes::{self, Themes},
    prefs::{Act, Stop},
    ui::{self, Toolbar},
};
use std::borrow::Cow;

use cosmic::{
    Element,
    cosmic_theme::Theme as CosmicTheme,
    iced::{Alignment, Background, Border, Color, Length},
    theme,
    widget::{self, settings},
};
use rex_backend::{
    AgentSkill, AgentState, BoxConfig, Colors, Compatibility, HostIcon, KeyCheck, KeyState, SkillChange, SkillState, Snapshot, Swatch, Theme,
    ThemeSource,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    General,
    Server,
    Hosts,
    Interface,
    Appearance,
    Tabs,
    Panes,
    Themes,
    Terminal,
    Font,
    Shortcuts,
    Integrations,
    Notifications,
    Working,
    Blocked,
    Error,
    Done,
}

impl Page {
    /// The Settings sidebar, top to bottom.
    pub const SIDEBAR: [Self; 9] = [
        Self::Server,
        Self::General,
        Self::Hosts,
        Self::Interface,
        Self::Themes,
        Self::Terminal,
        Self::Shortcuts,
        Self::Integrations,
        Self::Notifications,
    ];
    /// Pages a row on another page opens.
    pub const SUB: [Self; 8] = [Self::Appearance, Self::Tabs, Self::Panes, Self::Font, Self::Working, Self::Blocked, Self::Error, Self::Done];

    pub fn all() -> impl Iterator<Item = Self> {
        Self::SIDEBAR.into_iter().chain(Self::SUB)
    }

    /// The page a sub-page opens from.
    pub fn parent(self) -> Option<Self> {
        match self {
            Self::Appearance | Self::Tabs | Self::Panes => Some(Self::Interface),
            Self::Font => Some(Self::Terminal),
            Self::Working | Self::Blocked | Self::Error | Self::Done => Some(Self::Notifications),
            _ => None,
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Server => "Server",
            Self::Hosts => "Remote Hosts",
            Self::Interface => "Interface",
            Self::Appearance => "Appearance",
            Self::Tabs => "Tabs",
            Self::Panes => "Panes",
            Self::Themes => "Themes",
            Self::Terminal => "Terminal",
            Self::Font => "Advanced Font Settings",
            Self::Shortcuts => "Shortcuts",
            Self::Integrations => "Integrations",
            Self::Notifications => "Notifications",
            Self::Working => "Working",
            Self::Blocked => "Blocked",
            Self::Error => "Error",
            Self::Done => "Done",
        }
    }

    /// The program state a Notifications sub-page is about.
    pub const fn state(self) -> Option<AgentState> {
        match self {
            Self::Working => Some(AgentState::Working),
            Self::Blocked => Some(AgentState::Blocked),
            Self::Error => Some(AgentState::Error),
            Self::Done => Some(AgentState::Done),
            _ => None,
        }
    }

    /// Its badge: an icon and the palette color behind it.
    pub fn look(self) -> (&'static str, fn(&cosmic::Theme) -> Color) {
        match self {
            Self::Server => ("network-server-symbolic", |t| t.cosmic().palette.accent_green.into()),
            Self::Hosts => ("network-workgroup-symbolic", |t| t.cosmic().palette.accent_blue.into()),
            Self::Interface | Self::Appearance | Self::Tabs | Self::Panes => ("display-symbolic", |t| t.cosmic().palette.accent_indigo.into()),
            Self::Themes => ("applications-graphics-symbolic", |t| t.cosmic().palette.accent_pink.into()),
            Self::Terminal | Self::Font => ("utilities-terminal-symbolic", |t| t.cosmic().palette.accent_purple.into()),
            Self::Shortcuts => ("input-keyboard-symbolic", |t| t.cosmic().palette.accent_orange.into()),
            Self::Integrations => ("application-x-addon-symbolic", |t| t.cosmic().palette.accent_pink.into()),
            Self::Notifications => ("notification-symbolic", |t| t.cosmic().palette.accent_red.into()),
            Self::Working => ("view-more-horizontal-symbolic", |t| t.cosmic().palette.accent_blue.into()),
            Self::Blocked => ("media-playback-pause-symbolic", |t| t.cosmic().palette.accent_orange.into()),
            Self::Error => ("dialog-warning-symbolic", |t| t.cosmic().palette.accent_red.into()),
            Self::Done => ("object-select-symbolic", |t| t.cosmic().palette.accent_green.into()),
            Self::General => ("preferences-system-symbolic", |t| t.cosmic().palette.accent_warm_grey.into()),
        }
    }

    /// Its name for `--page`.
    pub fn key(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::Server => "server",
            Self::Hosts => "hosts",
            Self::Interface => "interface",
            Self::Appearance => "appearance",
            Self::Tabs => "tabs",
            Self::Panes => "panes",
            Self::Themes => "themes",
            Self::Terminal => "terminal",
            Self::Font => "font",
            Self::Shortcuts => "shortcuts",
            Self::Integrations => "integrations",
            Self::Notifications => "notifications",
            Self::Working => "working",
            Self::Blocked => "blocked",
            Self::Error => "error",
            Self::Done => "done",
        }
    }
}

fn page<'a>(sections: Vec<Element<'a, Message>>) -> Element<'a, Message> {
    settings::view_column(sections).into()
}

/// Horizontal inset for card rows, aligned with headings, dividers, and footnotes.
fn inset() -> u16 {
    theme::spacing().space_m
}

/// A card of rows under a heading in line with them, as on the Mac.
fn section<'a>(title: &'a str) -> settings::Section<'a, Message> {
    headed(widget::text::heading(title))
}

/// A card of rows with no heading, its dividers inset as far as its rows.
fn card<'a>() -> settings::Section<'a, Message> {
    settings::section::with_column(widget::ListColumn::default().divider_padding(inset()))
}

/// A card under `head`, set in line with its rows.
fn headed<'a>(head: impl Into<Element<'a, Message>>) -> settings::Section<'a, Message> {
    card().header(indented(head))
}

/// `content` in line with a card's rows.
fn indented<'a>(content: impl Into<Element<'a, Message>>) -> widget::Container<'a, Message, cosmic::Theme> {
    widget::container(content).padding([0, inset()])
}

/// Text in the muted ink of helpers and small print.
pub fn faint(t: &cosmic::Theme) -> cosmic::iced::widget::text::Style {
    cosmic::iced::widget::text::Style { color: Some(ui::tone(crate::activity::Tone::Muted, t)), ..Default::default() }
}

/// Small print under a card: what the group above does.
fn footnote<'a>(words: impl Into<Cow<'a, str>> + 'a) -> Element<'a, Message> {
    indented(widget::text::caption(words).class(theme::Text::Custom(faint))).into()
}

/// A card and the small print under it.
fn noted<'a>(card: settings::Section<'a, Message>, words: impl Into<Cow<'a, str>> + 'a) -> Element<'a, Message> {
    widget::column::with_capacity(2).spacing(6).push(card).push(footnote(words)).into()
}

fn words<'a>(text: impl Into<Cow<'a, str>> + 'a) -> Element<'a, Message> {
    widget::text::body(text).into()
}

fn choice<'a, T: PartialEq + Copy + Send + Sync + 'static>(
    labels: &'static [&'static str],
    all: &'static [T],
    now: T,
    on: impl Fn(T) -> Message + Send + Sync + 'static,
) -> Element<'a, Message> {
    widget::dropdown(labels, all.iter().position(|t| *t == now), move |i| on(all[i])).into()
}

/// Button tinted by `fill` (stronger on hover or press) using the theme's `radius`.
pub fn tinted(radius: ui::Corners, fill: f32) -> theme::Button {
    let style = move |more: f32| {
        move |_: bool, t: &cosmic::Theme| {
            let ink: Color = t.cosmic().on_bg_color().into();
            let mut s = widget::button::Style::new();
            s.border_radius = radius(t.cosmic()).into();
            let fill = fill + more;
            s.background = (fill > 0.0).then_some(Background::Color(Color { a: fill, ..ink }));
            (s.text_color, s.icon_color) = (Some(ink), Some(ink));
            s
        }
    };
    theme::Button::Custom {
        active: Box::new(style(0.0)),
        disabled: Box::new(move |t| style(0.0)(false, t)),
        hovered: Box::new(style(0.05)),
        pressed: Box::new(style(0.08)),
    }
}

/// Choices side by side, the chosen one raised: the Mac's segmented control.
fn segmented<'a, T: PartialEq + Copy>(labels: &[&'static str], all: &[T], now: T, on: impl Fn(T) -> Message) -> Element<'a, Message> {
    let mut row = widget::row::with_capacity(all.len()).spacing(2);
    for (label, value) in labels.iter().zip(all) {
        let chosen = *value == now;
        let button = widget::button::custom(widget::text::body(*label)).padding([4, 12]).class(tinted(CosmicTheme::radius_s, if chosen { 0.14 } else { 0.0 }));
        row = row.push(if chosen { button } else { button.on_press(on(*value)) });
    }
    widget::container(row).padding(2).class(ui::well(0.05, CosmicTheme::radius_s)).into()
}

/// A container in `ground`, or in the accent at 35% without one, rounded by `radius`.
fn fill(ground: Option<Color>, radius: f32) -> theme::Container<'static> {
    theme::Container::custom(move |t: &cosmic::Theme| widget::container::Style {
        background: Some(Background::Color(ground.unwrap_or(Color { a: 0.35, ..t.cosmic().accent_color().into() }))),
        border: Border { radius: radius.into(), ..Default::default() },
        ..Default::default()
    })
}

/// A slider over `range` in `step`s with what it says beside it.
fn notched<'a>(range: (u8, u8), step: u8, now: u8, said: String, on: impl Fn(u8) -> Message + 'static) -> Element<'a, Message> {
    widget::row::with_capacity(2)
        .spacing(12)
        .align_y(Alignment::Center)
        .push(widget::slider(range.0..=range.1, now.clamp(range.0, range.1), on).step(step).width(Length::Fixed(160.0)))
        .push(widget::text::body(said).width(Length::Fixed(64.0)))
        .into()
}

/// A percent slider from `least` in `step`s.
fn percent<'a>(value: f32, least: u8, step: u8, on: impl Fn(f32) -> Message + 'static) -> Element<'a, Message> {
    let now = (value * 100.0).round().clamp(f32::from(least), 100.0) as u8;
    notched((least, 100), step, now, format!("{now}%"), move |v| on(f32::from(v) / 100.0))
}

/// A row that opens another page, lit under the pointer and reached by the keyboard like the rows
/// beside it.
fn disclosure<'a>(item: settings::item::Item<'a, Message>, to: impl Into<Stop>) -> widget::list::ListButton<'a, Message> {
    let more = widget::icon::from_name("go-next-symbolic").size(16).icon();
    widget::list::button(item.control(more)).on_press(Message::Settings(Act::Go(to.into())))
}

fn signed(value: i16, suffix: &str) -> String {
    if value > 0 { format!("+{value}{suffix}") } else { format!("{value}{suffix}") }
}

pub struct TerminalPage<'a> {
    /// `"Default (<family>)"` at index 0, followed by installed families.
    pub fonts: &'a [String],
    pub font: usize,
    pub missing: Option<&'a str>,
    pub all_fonts: bool,
    pub size: f32,
    pub sizes: (f32, f32),
    pub contrast: Contrast,
    pub copy_on_select: bool,
    pub copy_shine: bool,
    pub look: TermLook,
    /// Variable font `wght` axis range, if available.
    pub weights: Option<(u16, u16)>,
    /// The family terminals draw with and the theme's colors, for the samples.
    pub family: &'a str,
    pub swatch: Swatch,
}

/// Formats a number and its unit without trailing zeros (e.g. "11 pt", "10.5 pt", "1 px").
fn trimmed(value: f32, unit: &str) -> String {
    let number = format!("{value:.2}");
    format!("{} {unit}", number.trim_end_matches('0').trim_end_matches('.'))
}

/// A family name as the interface's fonts need it: each family is kept once for the run.
fn family(name: &str) -> &'static str {
    use std::sync::{Mutex, PoisonError};
    static NAMES: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
    let mut names = NAMES.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(kept) = names.iter().find(|kept| **kept == name) {
        return kept;
    }
    let kept: &'static str = Box::leak(Box::from(name));
    names.push(kept);
    kept
}

/// Steady terminal samples in the terminal's font, size and colors.
#[derive(Clone, Copy)]
struct Sample {
    font: cosmic::iced::Font,
    size: f32,
    height: f32,
    s: Swatch,
}

impl Sample {
    fn of(p: &TerminalPage<'_>) -> Self {
        use cosmic::iced::font::{Style, Weight as W};
        let t = p.look;
        let bold = matches!(t.style, FontStyle::Bold | FontStyle::BoldItalic);
        let weight = match (bold, p.weights) {
            (true, _) => W::Bold,
            (false, None) => W::Normal,
            (false, Some(_)) => [W::Thin, W::ExtraLight, W::Light, W::Normal, W::Medium, W::Semibold, W::Bold, W::ExtraBold, W::Black]
                [usize::from(t.weight.0.clamp(100, 900) / 100 - 1)],
        };
        let style = if matches!(t.style, FontStyle::Italic | FontStyle::BoldItalic) { Style::Italic } else { Style::Normal };
        let font = cosmic::iced::Font { family: cosmic::iced::font::Family::Name(family(p.family)), weight, style, ..cosmic::iced::Font::MONOSPACE };
        Self { font, size: p.size * crate::PT_TO_PX, height: 1.25 * (1.0 + f32::from(t.line_height) / 100.0), s: p.swatch }
    }

    fn text<'a>(self, words: &'a str, color: u32) -> widget::Text<'a, cosmic::Theme> {
        use cosmic::iced::widget::text::{LineHeight, Wrapping};
        widget::text(words)
            .font(self.font)
            .size(self.size)
            .line_height(LineHeight::Relative(self.height))
            .wrapping(Wrapping::None)
            .class(theme::Text::Color(grid::color(color)))
    }

    fn line<'a>(self, parts: Vec<Element<'a, Message>>) -> Element<'a, Message> {
        widget::row::with_children(parts).align_y(Alignment::Center).into()
    }

    /// The sample on the terminal's background, in a well.
    fn well<'a>(self, lines: Vec<Element<'a, Message>>) -> Element<'a, Message> {
        let ground = grid::color(self.s.background);
        widget::container(widget::column::with_children(lines))
            .padding([8, 12])
            .width(Length::Fill)
            .clip(true)
            .class(theme::Container::custom(move |t: &cosmic::Theme| widget::container::Style {
                background: Some(Background::Color(ground)),
                border: Border { color: Color { a: 0.12, ..t.cosmic().on_bg_color().into() }, width: 1.0, radius: t.cosmic().radius_s().into() },
                ..Default::default()
            }))
            .into()
    }

    /// A prompt, a warning and a finished build.
    fn code<'a>(self) -> Element<'a, Message> {
        let s = self.s;
        self.well(vec![
            self.line(vec![
                self.text("~/rex", s.ansi[4]).into(),
                self.text(" main", s.ansi[5]).into(),
                self.text(" $ cargo build && cargo test", s.foreground).into(),
            ]),
            self.line(vec![
                self.text("src/main.rs:4: ", s.foreground).into(),
                self.text("warning:", s.ansi[3]).into(),
                self.text(" unused variable `x`", s.foreground).into(),
            ]),
            self.line(vec![
                self.text("Finished", s.ansi[2]).font(cosmic::iced::Font { weight: cosmic::iced::font::Weight::Bold, ..self.font }).into(),
                self.text(" dev profile in 1.24s", s.ansi[7]).into(),
            ]),
        ])
    }

    /// A prompt and the cursor as it is set.
    fn cursor<'a>(self, t: TermLook) -> Element<'a, Message> {
        let (cell, tall) = (self.size * 0.6, self.size * self.height);
        let thick = t.cursor_thickness.px();
        let (width, height) = match t.cursor {
            CursorStyle::Block => (cell, tall),
            CursorStyle::Bar => (thick, tall),
            CursorStyle::Underline => (cell, thick),
        };
        let color = grid::color(self.s.cursor);
        let radius = if t.cursor_rounded { width.min(height).min(4.0) / 2.0 } else { 0.0 };
        let mark = widget::container(widget::space::horizontal().width(width).height(height)).class(fill(Some(color), radius));
        let at = widget::container(mark).width(cell).height(tall).align_y(if t.cursor == CursorStyle::Underline { Alignment::End } else { Alignment::Center });
        self.well(vec![self.line(vec![self.text("~/rex", self.s.ansi[4]).into(), self.text(" $ ", self.s.foreground).into(), at.into()])])
    }

    /// A line with a word selected, in the selection's colors.
    fn selection<'a>(self, t: TermLook) -> Element<'a, Message> {
        let s = self.s;
        let radius = if t.selection_rounded { 4.0 } else { 0.0 };
        // Its colors from where Selection's Foreground and Background say, as the terminal paints them.
        let theme = (s.selection_background, Some(s.selection_foreground));
        let (ground, ink) = crate::look::selected(t.selection_fill, t.selection_text, theme, s.foreground, s.background);
        let picked = widget::container(self.text("feature/tabs", ink.unwrap_or(s.foreground))).class(fill(ground.map(grid::color), radius));
        self.well(vec![self.line(vec![self.text("On branch ", s.foreground).into(), picked.into()])])
    }
}

pub fn terminal(p: TerminalPage<'_>) -> Element<'_, Message> {
    let t = p.look;
    let sample = Sample::of(&p);
    let mut font = settings::item::builder("Terminal font");
    if let Some(name) = p.missing {
        font = font.description(format!("{name} isn't installed, so the default font is used."));
    }
    let labelled = |label: &'static str, control: Element<'static, Message>| -> Element<'static, Message> {
        widget::column::with_capacity(2)
            .spacing(4)
            .width(Length::Fill)
            .push(widget::text::caption(label).class(theme::Text::Custom(faint)))
            .push(control)
            .into()
    };
    let weight: Element<'static, Message> = match p.weights {
        Some((least, most)) => {
            let weight = t.weight.0.clamp(least, most);
            widget::spin_button(weight.to_string(), weight, Weight::RANGE.2, least, most, move |w| Message::TermLook(TermLook { weight: Weight(w), ..t }))
                .into()
        }
        None => widget::container(widget::text::body(t.weight.0.to_string()).class(theme::Text::Custom(faint))).padding([6, 0]).into(),
    };
    let metrics = widget::row::with_capacity(4)
        .spacing(12)
        .push(labelled("Font style", choice(&FontStyle::LABELS, &FontStyle::ALL, t.style, move |style| Message::TermLook(TermLook { style, ..t }))))
        .push(labelled("Font size", widget::spin_button(trimmed(p.size, "pt"), p.size, 0.5, p.sizes.0, p.sizes.1, Message::FontSize).into()))
        .push(labelled("Weight", weight))
        .push(labelled(
            "Line height",
            widget::spin_button(signed(t.line_height, "%"), t.line_height, LINE_HEIGHT.2, LINE_HEIGHT.0, LINE_HEIGHT.1, move |line_height| {
                Message::TermLook(TermLook { line_height, ..t })
            })
            .into(),
        ));
    let typography = section("Typography")
        .add(font.control(widget::dropdown(p.fonts, Some(p.font), Message::Font)))
        .add(
            settings::item::builder("Show all installed fonts")
                .description("Fonts that aren't monospaced may not line up in a terminal.")
                .toggler(p.all_fonts, Message::AllFonts),
        )
        .add(metrics)
        .add(sample.code());
    let typography = noted(
        typography,
        "Font size is in points (matching Ghostty). Larger and Smaller text in the View menu zoom for this run only. Weight applies only to variable fonts.",
    );
    let advanced = card().add(disclosure(settings::item::builder("Advanced font settings"), Page::Font));
    let contrast = Contrast::ALL.iter().position(|c| *c == p.contrast);
    let colors = section("Colors")
        .add(
            settings::item::builder("Improve text contrast")
                .description("Adjust unreadable text against its background, up to this contrast ratio.")
                .control(widget::dropdown(&Contrast::LABELS[..], contrast, |i| Message::Contrast(Contrast::ALL[i]))),
        )
        .add(
            settings::item::builder("Keep program backgrounds")
                .description("Draw a background color set by a program (OSC 11) instead of blending it into the theme surface.")
                .toggler(t.keep_program_background, move |keep_program_background| Message::TermLook(TermLook { keep_program_background, ..t })),
        );
    let cursor = section("Cursor")
        .add(sample.cursor(t))
        .add(settings::item::builder("Cursor style").control(segmented(&CursorStyle::LABELS, &CursorStyle::ALL, t.cursor, |cursor| {
            Message::TermLook(TermLook { cursor, ..t })
        })))
        .add(settings::item::builder("Blink speed").control(choice(&Blink::LABELS, &Blink::ALL, t.blink, move |blink| Message::TermLook(TermLook { blink, ..t }))))
        .add(
            settings::item::builder("Adjust thickness")
                .description("Bar and underline cursors.")
                .control(notched(CursorThickness::RANGE, 1, t.cursor_thickness.0, trimmed(t.cursor_thickness.px(), "px"), move |thick| {
                    Message::TermLook(TermLook { cursor_thickness: CursorThickness(thick), ..t })
                })),
        )
        .add(settings::item::builder("Rounded corners").toggler(t.cursor_rounded, move |cursor_rounded| Message::TermLook(TermLook { cursor_rounded, ..t })))
        .add(
            settings::item::builder("Force style")
                .description("Ignore program requests to change cursor shape.")
                .toggler(t.cursor_force, move |cursor_force| Message::TermLook(TermLook { cursor_force, ..t })),
        );
    let selection = section("Selection")
        .add(sample.selection(t))
        .add(
            settings::item::builder("Copy on selection")
                .description("Copy selected text when you release the pointer.")
                .toggler(p.copy_on_select, Message::CopyOnSelect),
        )
        .add(
            settings::item::builder("Play animation on copy")
                .description("Shine across the selection to confirm each copy.")
                .toggler(p.copy_shine, Message::CopyShine),
        )
        .add(
            settings::item::builder("Foreground")
                .description("Theme uses the theme's selection text color, or keeps the cell's own color when it sets none.")
                .control(choice(&SelectionColor::LABELS, &SelectionColor::ALL, t.selection_text, move |selection_text| {
                    Message::TermLook(TermLook { selection_text, ..t })
                })),
        )
        .add(
            settings::item::builder("Background")
                .description("Theme uses the theme's selection color, or the accent color when it sets none.")
                .control(choice(&SelectionColor::LABELS, &SelectionColor::ALL, t.selection_fill, move |selection_fill| {
                    Message::TermLook(TermLook { selection_fill, ..t })
                })),
        )
        .add(
            settings::item::builder("Rounded corners")
                .toggler(t.selection_rounded, move |selection_rounded| Message::TermLook(TermLook { selection_rounded, ..t })),
        );
    page(vec![typography, advanced.into(), colors.into(), cursor.into(), selection.into()])
}

/// Terminal's Advanced font settings.
pub fn font(p: TerminalPage<'_>) -> Element<'_, Message> {
    let t = p.look;
    let (least, most, step) = t.spacing_unit.range();
    let unit = if t.spacing_unit == SpacingUnit::Points { " pt" } else { "%" };
    let spacing = widget::row::with_capacity(2)
        .spacing(8)
        .align_y(Alignment::Center)
        .push(widget::spin_button(signed(t.spacing, unit), t.spacing, step, least, most, move |spacing| Message::TermLook(TermLook { spacing, ..t })))
        .push(choice(&SpacingUnit::LABELS, &SpacingUnit::ALL, t.spacing_unit, move |spacing_unit| {
            Message::TermLook(TermLook { spacing_unit, ..t }.normalize())
        }));
    let advanced = card()
        .add(Sample::of(&p).code())
        .add(settings::item::builder("Character spacing").description("Added to the width of each character, in points or percent.").control(spacing))
        .add(
            // With spacing they are off whatever is set, so the switch shows that and can't be moved.
            settings::item::builder("Ligatures")
                .description(if t.spacing == 0 {
                    "Joins sequences such as -> into one symbol, where the font has them."
                } else {
                    "Only without character spacing."
                })
                .toggler_maybe(t.ligatures_on(), (t.spacing == 0).then_some(move |ligatures| Message::TermLook(TermLook { ligatures, ..t }))),
        )
        .add(
            settings::item::builder("Render bold and italic")
                .description("Which of the styles programs ask for are drawn.")
                .control(choice(&BoldItalic::LABELS, &BoldItalic::ALL, t.bold_italic, move |bold_italic| {
                    Message::TermLook(TermLook { bold_italic, ..t })
                })),
        );
    page(vec![advanced.into()])
}

pub struct InterfacePage {
    pub toolbar: Toolbar,
    pub vim: bool,
    pub panes: PaneLook,
    pub tabs: TabLook,
}

pub fn interface<'a>(i: InterfacePage) -> Element<'a, Message> {
    let InterfacePage { toolbar, vim, panes: p, tabs } = i;
    let appearance =
        section("Appearance").add(disclosure(
            settings::item::builder("Advanced customization").description("Background opacity, and whether colored cells share it."),
            Page::Appearance,
        ));
    let bar = section("Toolbar")
        .add(
            settings::item::builder("Toolbar layout")
                .description(match toolbar {
                    Toolbar::Above => "Sessions and tabs in the title bar.",
                    Toolbar::Left => "Sessions and tabs in the sidebar.",
                    Toolbar::Hybrid => "Sessions in the sidebar, tabs in the title bar.",
                })
                .control(segmented(&Toolbar::LABELS, &Toolbar::ALL, toolbar, Message::Toolbar)),
        )
        .add(
            settings::item::builder("Toolbar behavior")
                .description(match tabs.toolbar {
                    ToolbarBehavior::Always => "Keeps its row above the panes.",
                    ToolbarBehavior::OnHover => "Floats over the panes when resting on the top edge without resizing terminals.",
                    ToolbarBehavior::Hidden => "Hides the title bar, keeping the tabs in a strip above the panes. Show it again from a pane's right-click menu, or briefly with Ctrl+Alt+Shift+T or the command palette.",
                })
                .control(choice(&ToolbarBehavior::LABELS, &ToolbarBehavior::ALL, tabs.toolbar, move |toolbar| {
                    Message::TabLook(TabLook { toolbar, ..tabs })
                })),
        )
        .add(disclosure(settings::item::builder("Customize tabs"), Page::Tabs));
    let panes = section("Panes")
        .add(
            settings::item::builder("Pane style")
                .description(if p.compact { "Panes sit edge to edge." } else { "Each pane sits on a card." })
                .control(segmented(&["Comfortable", "Compact"], &[false, true], p.compact, |compact| Message::Panes(PaneLook { compact, ..p }))),
        )
        .add(
            settings::item::builder("Pane header behavior")
                .description("Automatic shows headers in Comfortable only. On hover reveals them over the pane top when hovered.")
                .control(choice(&Headers::LABELS, &Headers::ALL, p.headers, move |headers| Message::Panes(PaneLook { headers, ..p }))),
        )
        .add(disclosure(settings::item::builder("Customize panes"), Page::Panes));
    let undo = UndoClose::ALL.iter().position(|u| *u == tabs.undo_close).unwrap_or(0);
    let last = (UndoClose::ALL.len() - 1) as u8;
    let undo_close = noted(
        section("Undo Close").add(
            settings::item::builder("Time limit").description("Servers before API 33 always hold closes for 1 minute.").control(notched(
                (0, last),
                1,
                undo as u8,
                UndoClose::LABELS[undo].to_owned(),
                move |i| Message::TabLook(TabLook { undo_close: UndoClose::ALL[usize::from(i)], ..tabs }),
            )),
        ),
        "How long Undo close in the command palette can bring back a closed pane, tab, or session.",
    );
    let keyboard = section("Keyboard").add(
        settings::item::builder("Vim motions").description("Ctrl+J and Ctrl+K move the highlight in the session menu.").toggler(vim, Message::Vim),
    );
    page(vec![appearance.into(), bar.into(), panes.into(), undo_close, keyboard.into()])
}

/// Interface's Advanced customization: how much of the desktop shows through.
pub fn appearance<'a>(p: PaneLook) -> Element<'a, Message> {
    let window = section("Window Appearance")
        .add(
            settings::item::builder("Background opacity")
                .description("The desktop shows through when COSMIC's frosted glass is on for windows.")
                .control(percent(p.background_opacity, 0, 5, move |background_opacity| Message::Panes(PaneLook { background_opacity, ..p }))),
        )
        .add(
            settings::item::builder("Background opacity for colored cells")
                .description("Also apply opacity to program-colored backgrounds. Inverse text stays opaque.")
                .toggler(p.opacity_cells, move |opacity_cells| Message::Panes(PaneLook { opacity_cells, ..p })),
        );
    page(vec![window.into()])
}

/// Interface's Customize tabs: their program icons and closing the last one.
pub fn tabs<'a>(tabs: TabLook) -> Element<'a, Message> {
    let icons = section("Tab icons")
        .add(
            settings::item::builder("Show tab icons")
                .description("Up to this many programs, focused pane first.")
                .control(notched((0, TabLook::MAX_ICONS), 1, tabs.icons, tabs.icons.to_string(), move |icons| Message::TabLook(TabLook { icons, ..tabs }))),
        )
        .add(
            settings::item::builder("Use color for tab icons")
                .description(if tabs.icons == 0 {
                    "No icons are shown while Show tab icons is 0."
                } else {
                    "Active pane colors only the first icon in the active tab."
                })
                .control(choice(&IconColor::LABELS, &IconColor::ALL, tabs.icon_color, move |icon_color| Message::TabLook(TabLook { icon_color, ..tabs }))),
        );
    let closing = noted(
        section("Closing tabs")
            .add(
                settings::item::builder("Closing last tab")
                    .description("Close session ends the session and opens the next one. Keep session leaves it open with no tabs.")
                    .control(choice(&LastTab::LABELS, &LastTab::ALL, tabs.last_tab, move |last_tab| Message::TabLook(TabLook { last_tab, ..tabs }))),
            )
            .add(
                settings::item::builder("Ask before closing")
                    .description("Confirm before closing a pane, tab, or session. When off, closes happen at once and Undo close brings them back.")
                    .toggler(tabs.confirm_close, move |confirm_close| Message::TabLook(TabLook { confirm_close, ..tabs })),
            ),
        "Applies when you close a session's last tab and when the program in it exits. A kept session stays open with no tabs until you open one.",
    );
    page(vec![icons.into(), closing])
}

/// Interface's Customize panes: padding, the active pane, panes without focus.
pub fn panes<'a>(p: PaneLook) -> Element<'a, Message> {
    let pad = |axis: usize, sign: &'static str| {
        let value = p.padding[axis];
        let spin = widget::spin_button(format!("{value:.0} px"), value, 1.0, PaneLook::PADDING.0, PaneLook::PADDING.1, move |v| {
            let mut padding = p.padding;
            padding[axis] = v;
            Message::Panes(PaneLook { padding, ..p })
        });
        widget::row::with_capacity(2).spacing(4).align_y(Alignment::Center).push(widget::text::body(sign)).push(spin)
    };
    let size = widget::row::with_capacity(2).spacing(12).push(pad(0, "↔")).push(pad(1, "↕"));
    let padding = section("Padding")
        .add(settings::item::builder("Minimum size").description("Room around the text, across and down.").control(size))
        .add(
            settings::item::builder("Fill with program colors")
                .description("Extends background colors into the padding area. Automatic skips rows where that looks wrong, as Ghostty does.")
                .control(choice(&Fill::LABELS, &Fill::ALL, p.fill, move |fill| Message::Panes(PaneLook { fill, ..p }))),
        );
    let active = section("Active Pane")
        .add(
            settings::item::builder("Highlight active pane edges")
                .description("Outlines the focused pane (on in Comfortable and off in Compact until you set it).")
                .toggler(p.outlined(), move |on| Message::Panes(PaneLook { outline: Some(on), ..p })),
        )
        .add(settings::item::builder("Highlight opacity").control(percent(p.outline_opacity, 10, 1, move |outline_opacity| {
            Message::Panes(PaneLook { outline_opacity, ..p })
        })));
    let least = (PaneLook::FAINTEST * 100.0) as u8;
    let inactive = section("Inactive Panes")
        .add(
            settings::item::builder("Content opacity")
                .description("Text in panes without focus.")
                .control(percent(p.inactive_text, least, 1, move |inactive_text| Message::Panes(PaneLook { inactive_text, ..p }))),
        )
        .add(
            settings::item::builder("Surface opacity")
                .description("The background of panes without focus.")
                .control(percent(p.inactive_surface, least, 1, move |inactive_surface| Message::Panes(PaneLook { inactive_surface, ..p }))),
        );
    let focus = section("Splits & Focus").add(
        settings::item::builder("Focus follows mouse")
            .description("Focuses a pane when the pointer enters it.")
            .toggler(p.follow_mouse, move |follow_mouse| Message::Panes(PaneLook { follow_mouse, ..p })),
    );
    page(vec![padding.into(), active.into(), inactive.into(), focus.into()])
}

pub struct GeneralPage<'a> {
    /// This computer's Rex server version, when it has told it.
    pub server: Option<&'a str>,
    /// Autostart state, or `None` when no home directory is available.
    pub login: Option<bool>,
}

/// White symbolic icon on a colored tile using the theme's `radius`.
pub fn badge(icon: &'static str, tint: fn(&cosmic::Theme) -> Color, size: f32, radius: ui::Corners) -> Element<'static, Message> {
    let glyph = widget::icon::from_name(icon)
        .size((size * 0.66).round() as u16)
        .icon()
        .class(theme::Svg::custom(|_| widget::svg::Style { color: Some(Color::WHITE) }));
    widget::container(glyph)
        .center(Length::Fixed(size))
        .class(theme::Container::custom(move |t: &cosmic::Theme| widget::container::Style {
            background: Some(Background::Color(tint(t))),
            border: Border { radius: radius(t.cosmic()).into(), ..Default::default() },
            ..Default::default()
        }))
        .into()
}

/// A card's first row: a large icon, a name and a line under it, and an action.
fn masthead<'a>(icon: Element<'a, Message>, name: String, said: String, action: Option<Element<'a, Message>>) -> Element<'a, Message> {
    let words = widget::column::with_capacity(2)
        .spacing(2)
        .width(Length::Fill)
        .push(widget::text::heading(name))
        .push(widget::text::caption(said).class(theme::Text::Custom(faint)));
    widget::row::with_capacity(3).spacing(12).padding([6, 0]).align_y(Alignment::Center).push(icon).push(words).push_maybe(action).into()
}

/// About this app and the server it starts with, and starting at login.
pub fn general(g: GeneralPage<'_>) -> Element<'_, Message> {
    let icon = widget::icon(widget::icon::from_svg_bytes(&include_bytes!("../../../packaging/io.github.ShaneBreazeale.cosmic_rex.svg")[..])).size(40);
    let app = masthead(icon.into(), format!("Cosmic Rex {}", env!("CARGO_PKG_VERSION")), "A COSMIC client for Rex terminal servers.".into(), None);
    let about = card()
        .add(app)
        .add(settings::item("Rex server", words(g.server.map_or_else(|| "Not connected".to_owned(), |v| format!("Version {v}")))))
        .add(settings::item("License", words(env!("CARGO_PKG_LICENSE"))));
    let mut sections = vec![about.into()];
    if let Some(on) = g.login {
        let startup = section("Startup").add(
            settings::item::builder("Open Cosmic Rex at login").description("Opens Cosmic Rex when you log in to this computer.").toggler(on, Message::OpenAtLogin),
        );
        sections.push(startup.into());
    }
    page(sections)
}

/// Themes settings page: each appearance's themes in one scrolling row, file import, and Ghostty theme search.
pub fn themes(t: &Themes) -> Element<'_, Message> {
    let all = t.all.as_deref().unwrap_or_default();
    let mut sections = vec![mode(t, all, false), mode(t, all, true)];
    let mut import = section("Import Theme").add(
        settings::item::builder("Import a Ghostty theme file")
            .description("Themes are matched to an appearance based on their background color.")
            .control(widget::button::standard("Import…").on_press(Message::ImportTheme)),
    );
    if let Some(notice) = &t.notice {
        import = import.add(words(notice.as_str()));
    }
    sections.push(noted(import, "A pane owned by another device keeps that device's theme."));
    let ghostty: Vec<&Theme> = all.iter().filter(|th| th.source == ThemeSource::Ghostty).collect();
    if !ghostty.is_empty() {
        sections.push(ghostty_themes(t, &ghostty));
    }
    page(sections)
}

fn mode<'a>(t: &'a Themes, all: &'a [Theme], dark: bool) -> Element<'a, Message> {
    let name = if dark { "Dark Mode" } else { "Light Mode" };
    let active = t.dark() == dark;
    let chosen = t.pair.get(dark);
    let card = |th: &'a Theme| theme_card(&th.name, th.colors.swatch(), th.id == chosen, Message::Theme(dark, th.id.clone()));
    let mine = |source| all.iter().filter(move |th| th.source == source && th.chrome.dark == dark).map(card).collect::<Vec<_>>();
    let defaults = t.defaults.as_ref().map_or_else(|| themes::Defaults::of(&t.system), |d| d[usize::from(dark)].clone());
    let removable = |th: &'a Theme| {
        let remove = widget::button::text("Remove…").on_press(Message::AskRemoveTheme(th.id.clone()));
        widget::column::with_capacity(2).align_x(Alignment::Center).push(card(th)).push(remove).into()
    };
    let mut groups = Vec::with_capacity(3);
    let custom: Vec<_> = all.iter().filter(|th| th.source == ThemeSource::Imported && th.chrome.dark == dark).map(removable).collect();
    if !custom.is_empty() {
        groups.push(group("Custom", custom, false));
    }
    let default = |name, colors: &Colors, id: &str| theme_card(name, colors.swatch(), chosen == id, Message::Theme(dark, id.to_owned()));
    groups.push(group(
        "Default",
        vec![
            default("Follow server", &defaults.server, themes::SERVER),
            default("Rex default colors", &defaults.server, themes::REX),
            default("COSMIC", &defaults.cosmic, themes::COSMIC),
        ],
        false,
    ));
    let built_in = mine(ThemeSource::Rex);
    groups.push(if built_in.is_empty() { words("Reading themes…") } else { group("Built-in", built_in, false) });
    // One row the width of every group, with a rule between each pair, scrolled sideways.
    let mut strip = widget::row::with_capacity(groups.len() * 2).spacing(16);
    for (i, each) in groups.into_iter().enumerate() {
        if i > 0 {
            strip = strip.push(widget::container(widget::divider::vertical::default()).height(Length::Fixed(96.0)));
        }
        strip = strip.push(each);
    }
    let mut head = widget::row::with_capacity(2).spacing(8).align_y(Alignment::Center).push(widget::text::heading(name));
    if active {
        head = head.push(widget::text::heading("Active").class(theme::Text::Custom(faint)));
    }
    let mut card = headed(head);
    if active && let Some(problem) = &t.problem {
        card = card.add(widget::text::body(format!("Could not load your selected theme, using Follow server instead: {problem}")));
    }
    let extended = settings::item::builder("Use extended theme palette")
        .description("Colors 16 to 255 follow the theme's own colors. Follow server and Rex default colors keep the server's.")
        .toggler(t.extended[usize::from(dark)], move |on| Message::ExtendedPalette(dark, on));
    let card = card.add(widget::scrollable::horizontal(widget::container(strip).padding([8, 0, 14, 0]))).add(extended);
    noted(
        card,
        if t.declared {
            "Follow server resets this app's panes to Rex's default colors since colors were sent previously. Panes owned by another device keep their own colors."
        } else {
            "Follow server sends no colors, so panes keep the server's colors."
        },
    )
}

fn ghostty_themes<'a>(t: &'a Themes, found: &[&'a Theme]) -> Element<'a, Message> {
    let card = |th: &&'a Theme| theme_card(&th.name, th.colors.swatch(), false, Message::ImportGhostty(th.name.clone()));
    let mut body = widget::column::with_capacity(4).spacing(8).padding([8, 0]);
    let yours: Vec<Element<'a, Message>> = found.iter().filter(|th| t.ghostty.contains(&th.id)).map(card).collect();
    if !yours.is_empty() {
        body = body.push(group("From your Ghostty config", yours, true));
    }
    let search = widget::search_input(format!("Search {} themes", found.len()), t.query.as_str())
        .on_input(Message::ThemeQuery)
        .on_clear(Message::ThemeQuery(String::new()));
    body = body.push(search);
    let query = t.query.trim().to_lowercase();
    if !query.is_empty() {
        let hits: Vec<Element<'a, Message>> = found.iter().filter(|th| th.name.to_lowercase().contains(&query)).take(12).map(card).collect();
        body = body.push(if hits.is_empty() { words("No Ghostty theme has that name.") } else { group("Matches", hits, true) });
    }
    section("Ghostty Themes")
        .add(words("Click a theme to import and apply it to the matching appearance."))
        .add(body)
        .into()
}

/// Theme cards under a caption, wrapped to the page's width or (`wrap` false) in one row.
fn group<'a>(title: &'a str, cards: Vec<Element<'a, Message>>, wrap: bool) -> Element<'a, Message> {
    let cards: Element<'a, Message> = if wrap { widget::flex_row(cards).spacing(8).into() } else { widget::row::with_children(cards).spacing(8).into() };
    widget::column::with_capacity(2).spacing(6).push(widget::text::caption_heading(title)).push(cards).into()
}

fn theme_card<'a>(name: &'a str, s: Swatch, chosen: bool, on: Message) -> Element<'a, Message> {
    let text = |words: &'a str, size: u16, color: u32| widget::text(words).size(size).class(theme::Text::Color(grid::color(color)));
    let selection = widget::container(text("~/", 12, s.selection_foreground))
        .padding([1, 4])
        .class(fill(s.selection_background.map(grid::color), 3.0));
    let cursor = widget::container(text("_", 11, s.cursor_text))
        .center_x(Length::Fixed(10.0))
        .center_y(Length::Fixed(18.0))
        .class(fill(Some(grid::color(s.cursor)), 2.0));
    let top = widget::row::with_capacity(4)
        .spacing(4)
        .align_y(Alignment::Center)
        .push(text("Aa", 18, s.foreground))
        .push(widget::space::horizontal())
        .push(selection)
        .push(cursor);
    let dot = |c: u32| widget::container(widget::space::horizontal()).width(9).height(9).class(fill(Some(grid::color(c)), 4.5)).into();
    let dots = widget::row::with_children(s.ansi.map(dot)).spacing(3);
    let ground = grid::color(s.background);
    let face = widget::container(widget::column::with_capacity(2).spacing(10).push(top).push(dots))
        .padding([10, 8])
        .width(Length::Fixed(112.0))
        .class(theme::Container::custom(move |t: &cosmic::Theme| {
            let accent: Color = t.cosmic().accent_color().into();
            let ink: Color = t.cosmic().on_bg_color().into();
            let (color, width) = if chosen { (accent, 2.0) } else { (Color { a: 0.15, ..ink }, 1.0) };
            widget::container::Style {
                background: Some(Background::Color(ground)),
                border: Border { color, width, radius: t.cosmic().radius_s().into() },
                ..Default::default()
            }
        }));
    let label = if chosen { widget::text::caption_heading(name) } else { widget::text::caption(name) };
    // Keep the label outside the transparent button so it stays readable.
    widget::column::with_capacity(2)
        .spacing(4)
        .align_x(Alignment::Center)
        .width(Length::Fixed(112.0))
        .push(widget::button::custom(face).padding(0).class(theme::Button::Transparent).on_press(on))
        .push(ui::one_line(label.width(Length::Fill).align_x(Alignment::Center)))
        .into()
}

/// Settings > Integrations page showing local coding agent status and session naming.
pub fn integrations(agents: Option<&Result<Vec<AgentSkill>, String>>, naming: bool) -> Element<'_, Message> {
    let read = agents.and_then(|a| a.as_ref().ok());
    let on = read.is_some_and(|all| all.iter().any(|a| a.has_rex));
    let change = if on { SkillChange::Remove } else { SkillChange::Setup { agents: Vec::new(), force: false } };
    let ask = read.is_some().then(|| Message::AskAgents(change, naming));
    // Codex and Pi have no licensed mark here, so the footnote names them.
    let marks = ["claude-code", "opencode"].into_iter().filter_map(icons::by_slug).fold(widget::row::with_capacity(2).spacing(10), |row, icon| {
        row.push(icon.glyph(14.0, false, false))
    });
    let label = widget::column::with_capacity(3)
        .spacing(2)
        .width(Length::Fill)
        .push(widget::container(marks).padding([0, 0, 4, 0]))
        .push(widget::text::body("Integrate with available agents"))
        .push(widget::text::caption("Installs a Rex skill and session hooks for supported agents."));
    let switch = widget::toggler(on).width(Length::Shrink).on_toggle_maybe(ask.clone().map(|ask| move |_| ask.clone()));
    let mut coding = section("Coding Agents").add(widget::list::button(settings::item_row(vec![label.into(), switch.into()])).on_press_maybe(ask));
    for row in trouble(agents, naming) {
        coding = coding.add(row);
    }
    let behavior = section("Agent Behavior").add(
        settings::item::builder("Let agents name sessions")
            .description("Agents label the session after the task they're working on.")
            .toggler_maybe(naming, read.is_some().then_some(Message::AgentNaming)),
    );
    page(vec![
        noted(coding, "Teach Claude Code, Codex, OpenCode, Pi and Antigravity how to use Rex."),
        noted(behavior, "Changes apply to new agent sessions."),
    ])
}

/// Actionable status notices (check errors, newly detected agents, outdated, foreign, or unreadable files).
/// Each action passes explicit agent IDs so `rex` updates them even if an agent is no longer detected.
fn trouble(agents: Option<&Result<Vec<AgentSkill>, String>>, naming: bool) -> Vec<Element<'_, Message>> {
    let all = match agents {
        None => return Vec::new(),
        Some(Err(why)) => {
            let again = widget::button::standard("Check Again").on_press(Message::ReadAgents);
            return vec![notice("Your agents couldn't be checked", why.clone(), Some(again.into()))];
        }
        Some(Ok(all)) => all,
    };
    let on = all.iter().any(|a| a.has_rex);
    // Ignore missing agents that are not installed on this machine.
    let with = |state| all.iter().filter(move |a| a.state == state && (a.found || state != SkillState::Missing));
    let names = |state| rex_backend::listed(&with(state).map(|a| a.name.clone()).collect::<Vec<_>>());
    let setup = |state, force| Message::AskAgents(SkillChange::Setup { agents: with(state).map(|a| a.id.clone()).collect(), force }, naming);
    let mut rows = Vec::new();
    if on && with(SkillState::Missing).next().is_some() {
        let set_up = widget::button::standard("Set Up…").on_press(setup(SkillState::Missing, false));
        rows.push(notice("Not set up yet", format!("Rex isn't set up in {}.", names(SkillState::Missing)), Some(set_up.into())));
    }
    if with(SkillState::Outdated).next().is_some() {
        let update = widget::button::standard("Update…").on_press(setup(SkillState::Outdated, false));
        let why = format!("Rex's files for {} are from an older Rex, partly installed, or edited since.", names(SkillState::Outdated));
        rows.push(notice("Update available", why, Some(update.into())));
    }
    if with(SkillState::Foreign).next().is_some() {
        let mut paths: Vec<&str> = Vec::new();
        for path in with(SkillState::Foreign).filter_map(|a| a.skill.as_deref()) {
            if !paths.contains(&path) {
                paths.push(path);
            }
        }
        let whose = names(SkillState::Foreign);
        let why = match paths.is_empty() {
            true => format!("For {whose}. Rex didn't install it, so it is left alone."),
            false => format!("At {}, for {whose}. Rex didn't install it, so it is left alone.", paths.join(", ")),
        };
        let replace = widget::button::destructive("Replace…").on_press(setup(SkillState::Foreign, true));
        rows.push(notice("Another skill named rex", why, Some(replace.into())));
    }
    if with(SkillState::Unreadable).next().is_some() {
        let why = format!("For {}. Check that you can read and write its settings.", names(SkillState::Unreadable));
        rows.push(notice("Rex can't read some agent files", why, None));
    }
    rows
}

/// Status notice row (not a setting, so omitted from Search Settings).
fn notice<'a>(title: &'static str, why: String, action: Option<Element<'a, Message>>) -> Element<'a, Message> {
    let item = settings::item::builder(title).description(why);
    match action {
        Some(action) => item.control(action).into(),
        None => item.control(widget::space::horizontal().width(0)).into(),
    }
}

pub fn notifications(s: Settings, tested: Option<&Result<(), String>>) -> Element<'_, Message> {
    let set = Message::Notifications;
    let head = widget::column::with_capacity(2)
        .push(widget::text::heading("Program Activity"))
        .push(widget::text::caption("How status from programs and agents is handled").class(theme::Text::Custom(faint)));
    let activity = headed(head)
        .add(
            settings::item::builder("Show activity in tabs")
                .description("Tabs say when a program needs you, fails or finishes, and show its progress.")
                .toggler(s.in_tabs, move |on| set(Settings { in_tabs: on, ..s })),
        )
        .add(
            settings::item::builder("Show system notifications")
                .description("A desktop notification when a program changes state in a tab you can't see. Clicking it opens that tab.")
                .toggler(s.system, move |on| set(Settings { system: on, ..s })),
        );
    let mut states = card();
    for (page, state) in Page::SUB.into_iter().filter_map(|p| Some((p, p.state()?))) {
        let (icon, tint) = page.look();
        states = states.add(disclosure(settings::item::builder(page.title()).description(shows(s, state)).icon(badge(icon, tint, 28.0, CosmicTheme::radius_xl)), page));
    }
    let test = match tested {
        None => "Posts one notification now.".to_owned(),
        Some(Ok(())) => "Sent. If nothing appeared, check COSMIC's notification settings.".to_owned(),
        Some(Err(why)) => format!("Not sent: {why}."),
    };
    let system = section("System Notifications")
        .add(
            settings::item::builder("Terminal notifications")
                .description("Programs can send notifications with OSC 9 or OSC 777 (up to five per 30 s).")
                .toggler(s.program_messages, move |on| set(Settings { program_messages: on, ..s })),
        )
        .add(
            settings::item::builder("A machine needs you")
                .description("Notify when a previously connected machine needs sign-in, host-key approval, or Rex started.")
                .toggler(s.machines, move |on| set(Settings { machines: on, ..s })),
        )
        .add(settings::item::builder("Test notification").description(test).control(widget::button::standard("Send").on_press(Message::TestNotification)));
    page(vec![activity.into(), states.into(), system.into()])
}

/// What a state's own system notification says.
fn when(state: AgentState) -> &'static str {
    match state {
        AgentState::Working => "A program starts working.",
        AgentState::Blocked => "A program waits on you.",
        AgentState::Error => "A program reports an error.",
        AgentState::Done | AgentState::Idle => "A program finishes.",
    }
}

/// Where a state shows.
fn shows(s: Settings, state: AgentState) -> &'static str {
    match (s.in_tabs, s.system && s.wants(state)) {
        (true, true) => "Tabs, Notifications",
        (true, false) => "Tabs",
        (false, true) => "Notifications",
        (false, false) => "Off",
    }
}

/// One program state's page: whether it notifies, and for Working, its label in tabs.
pub fn state(s: Settings, state: AgentState) -> Element<'static, Message> {
    let set = Message::Notifications;
    let notify = settings::item::builder("System notification").description(when(state)).toggler(s.wants(state), move |on| set(s.wanting(state, on)));
    let mut card = card().add(notify);
    if state == AgentState::Working {
        card = card.add(
            settings::item::builder("Show Working in tabs")
                .description("Also says Working while a program works without reporting progress.")
                .toggler(s.working_in_tabs, move |on| set(Settings { working_in_tabs: on, ..s })),
        );
    }
    page(vec![noted(card, "Show activity in tabs and Show system notifications under Notifications turn these on and off for every state.")])
}

/// What the Host settings page is editing: one host's unsaved fields and its SSH key's state.
pub struct HostDraft {
    pub id: String,
    pub label: String,
    pub address: String,
    pub shell: String,
    pub folder: String,
    pub icon: HostIcon,
    pub error: Option<String>,
    pub checking: bool,
    pub check: Option<KeyCheck>,
    pub key: Option<KeyState>,
    /// This computer's public key, looked up once on opening rather than on every frame.
    pub own_key: Option<std::path::PathBuf>,
}

impl HostDraft {
    /// Back to what `config` holds, keeping what is known of the SSH key.
    pub fn reset(&mut self, config: &BoxConfig) {
        *self = Self { key: self.key, check: self.check.take(), ..Self::of(config) };
    }

    pub fn of(config: &BoxConfig) -> Self {
        Self {
            id: config.id.clone(),
            label: config.label.clone(),
            address: config.endpoint.clone(),
            shell: config.shell.clone().unwrap_or_default(),
            folder: config.folder.clone().unwrap_or_default(),
            icon: config.icon,
            error: None,
            checking: false,
            check: None,
            key: None,
            own_key: config.is_ssh().then(rex_backend::own_key).flatten(),
        }
    }
}

/// Which field of a host a typed draft goes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Label,
    Address,
    Shell,
    Folder,
}

/// Edit Host: one host's address, name, icon, defaults, SSH key, and connection.
pub fn host<'a>(config: &'a BoxConfig, now: Option<&'a Snapshot>, draft: &'a HostDraft) -> Element<'a, Message> {
    const NAMES: [&str; 5] = ["Desktop", "Laptop", "Server", "Display", "Tablet"];
    let id = || config.id.clone();
    let field = |placeholder: &'static str, value: &'a str, which: Field| {
        widget::text_input(placeholder, value)
            .on_input(move |v| Message::HostField(which, v))
            .on_submit(|_| Message::SaveHost)
            .width(Length::Fixed(280.0))
    };
    // This Computer always reaches the local server, and the app's own shells have no address.
    let url: Element<'a, Message> = if config.is_this_computer() || config.is_local() {
        widget::text::body(config.endpoint.as_str()).class(theme::Text::Custom(faint)).into()
    } else {
        field("user@host, https://… or unix:///…", &draft.address, Field::Address).into()
    };
    let icon = HostIcon::CHOICES.iter().position(|i| *i == config.icon_shown(draft.icon));
    let details = section("Host Details")
        .add(settings::item::builder("URL").control(url))
        .add(settings::item::builder("Name").control(field("Taken from the address", &draft.label, Field::Label)))
        .add(settings::item::builder("Icon").control(widget::dropdown(&NAMES, icon, |i| Message::SetHostIcon(HostIcon::CHOICES[i]))));
    let mut sections = vec![details.into()];
    if !config.is_local() {
        let defaults = section("New Sessions")
            .add(
                settings::item::builder("Default shell")
                    .description("For new sessions, tabs and splits on this machine. Running terminals are unchanged.")
                    .control(field("Server default, e.g. zsh", &draft.shell, Field::Shell)),
            )
            .add(
                settings::item::builder("Default folder")
                    .description("An absolute path where new sessions start on this machine. Tabs and splits inherit their pane's folder.")
                    .control(field("Server default, e.g. /home/me/src", &draft.folder, Field::Folder)),
            );
        sections.push(defaults.into());
    }
    if config.is_ssh() {
        sections.push(ssh_key(config, draft));
    }
    let (state, button) = match now {
        Some(n) if n.connected => ("Connected", widget::button::standard("Disconnect").on_press(Message::Disconnect(id()))),
        Some(_) => ("Not connected", widget::button::standard("Try again").on_press(Message::Connect(id()))),
        None => ("Disconnected", widget::button::standard("Connect").on_press(Message::Connect(id()))),
    };
    let status = widget::row::with_capacity(2).spacing(8).align_y(Alignment::Center).push(words(state)).push(button);
    sections.push(section("Connection").add(settings::item("Status", status)).into());
    if let Some(error) = &draft.error {
        sections.push(indented(widget::text::body(error.as_str())).into());
    }
    let remove = (!config.is_this_computer()).then(|| widget::button::destructive("Remove Host…").on_press(Message::AskRemove(id())));
    let footer = widget::row::with_capacity(4)
        .spacing(8)
        .align_y(Alignment::Center)
        .push_maybe(remove)
        .push(widget::space::horizontal())
        .push(widget::button::standard("Cancel").on_press(Message::CancelHost))
        .push(widget::button::suggested("Save").on_press(Message::SaveHost));
    sections.push(footer.into());
    sections.push(footnote("Changes are saved on this computer. Removing a host changes nothing on the machine, and its sessions stay there."));
    page(sections)
}

/// Make, install, and check this computer's SSH key for `config`. Steps that ask for a passphrase,
/// password, or sudo run in a terminal in this app.
fn ssh_key<'a>(config: &'a BoxConfig, draft: &'a HostDraft) -> Element<'a, Message> {
    let own = draft.own_key.as_ref();
    let mut steps = widget::column::with_capacity(5).spacing(8);
    steps = steps.push(widget::text::body(match own {
        Some(path) => format!("This computer's key: {}", path.display()),
        None => "This computer has no SSH key yet.".to_owned(),
    }));
    let said = match (draft.checking, &draft.check) {
        (true, _) => Some("Checking…".to_owned()),
        (_, Some(KeyCheck::Works)) => Some(format!("Your key logs in to {} with passwords refused.", config.label)),
        (_, Some(KeyCheck::TailscaleSsh)) => Some(
            "Tailscale SSH answered, not sshd: the tailnet's policy decides who gets in on this address, and sshd's password setting doesn't apply to it. Turn Tailscale SSH off on that machine (tailscale set --ssh=false) to use your key."
                .to_owned(),
        ),
        (_, Some(KeyCheck::Fails(why))) => Some(why.clone()),
        (false, None) => None,
    };
    if let Some(said) = said {
        steps = steps.push(widget::text::body(said));
    }
    let locked = draft.key == Some(KeyState::Locked);
    if locked {
        steps = steps.push(widget::text::body(
            "Your key has a passphrase and the SSH agent doesn't hold it, so connections can't use it. Add it to the agent and ssh-add will ask for the passphrase once.",
        ));
    }
    let buttons = widget::row::with_capacity(3).spacing(8);
    steps = steps.push(match own {
        None => buttons.push(widget::button::suggested("Make a key").on_press(Message::MakeKey)),
        Some(_) => buttons
            .push_maybe(locked.then(|| widget::button::suggested("Add to SSH agent").on_press(Message::AddToAgent)))
            .push(widget::button::standard("Install key").on_press(Message::InstallKey))
            .push(widget::button::standard("Check key").on_press_maybe((!draft.checking).then_some(Message::CheckKey))),
    });
    if matches!(draft.check, Some(KeyCheck::Works)) && !draft.checking {
        steps = steps.push(widget::button::text("Turn off password login…").on_press(Message::AskKeysOnly));
    }
    steps = steps.push(widget::text::caption(
        "Steps that ask for a passphrase, a password or sudo run in a terminal in this app, so you answer them there. This app never sees them.",
    ));
    section("SSH Key").add(steps).into()
}

/// Remote Hosts: every host but This Computer, which is under Server.
pub fn hosts(rows: Vec<ui::BoxRow<'_>>) -> Element<'_, Message> {
    let small = |icon: &'static str, tip: &'static str, on: Option<Message>| {
        widget::button::icon(widget::icon::from_name(icon).symbolic(true)).extra_small().tooltip(tip).on_press_maybe(on)
    };
    // Moves count places in the whole list, where This Computer is pinned at index 0.
    let first = usize::from(rows.first().is_some_and(|r| r.config.is_this_computer()));
    let count = rows.len();
    let mut list = card();
    for (i, row) in rows.into_iter().enumerate().skip(first) {
        let config = row.config;
        let id = || config.id.clone();
        let state = row.badge().unwrap_or("Connected");
        let name = widget::column::with_capacity(2)
            .width(Length::Fill)
            .push(widget::text::body(config.label.as_str()))
            .push(widget::text::caption(format!("{} · {state}", config.endpoint)).class(theme::Text::Custom(faint)));
        let info = widget::button::icon(widget::icon::from_name("dialog-information-symbolic").symbolic(true))
            .tooltip("Edit Host")
            .on_press(Message::HostSettings(id()));
        list = list.add(
            widget::row::with_capacity(5)
                .spacing(8)
                .padding([4, 0])
                .align_y(Alignment::Center)
                .push(ui::monogram(config))
                .push(name)
                .push(small("go-up-symbolic", "Move up", (i > first).then(|| Message::MoveBox(id(), i - 1))))
                .push(small("go-down-symbolic", "Move down", (i + 1 < count).then(|| Message::MoveBox(id(), i + 1))))
                .push(info),
        );
    }
    if count <= first {
        list = list.add(widget::text::body("No remote hosts yet.").class(theme::Text::Custom(faint)));
    }
    let add = widget::row::with_capacity(2).push(widget::space::horizontal()).push(widget::button::standard("Add Remote Host…").on_press(Message::AddBox));
    let note = footnote("Sessions stay on their host. Removing a host only takes it off this list and changes nothing on the machine.");
    page(vec![widget::column::with_capacity(3).spacing(8).push(list).push(add).push(note).into()])
}

/// This computer's Rex server: whether it runs, its version, its addresses.
pub fn server<'a>(config: Option<&'a BoxConfig>, now: Option<&'a Snapshot>, unix_now: u64) -> Element<'a, Message> {
    let Some(config) = config else {
        return page(vec![words("This computer's Rex server isn't in the list in this run.")]);
    };
    let id = || config.id.clone();
    let head = |said: String, action: Option<Element<'a, Message>>| {
        let (icon, tint) = Page::Server.look();
        masthead(badge(icon, tint, 40.0, CosmicTheme::radius_xl), "Rex Server".into(), said, action)
    };
    let host = section("This Computer").add(disclosure(
        settings::item::builder("Host settings").description("Name, icon, default shell and folder for this computer."),
        Stop::host(config),
    ));
    let Some(now) = now.filter(|n| n.connected) else {
        let (said, button) = match now {
            None => ("Disconnected", "Connect"),
            Some(_) => ("Not answering", "Try again"),
        };
        let mut card = card().add(head(said.into(), Some(widget::button::standard(button).on_press(Message::Connect(id())).into())));
        if let Some(said) = now.map(|n| n.status.as_str()).filter(|s| !s.is_empty()) {
            card = card.add(widget::text::caption(said));
        }
        return page(vec![card.into(), host.into()]);
    };
    let Some(server) = &now.server else {
        return page(vec![card().add(head("Running".into(), None)).into(), host.into()]);
    };
    let running = server.started.map_or_else(|| "Running".to_owned(), |at| format!("Running for {}", running_for(unix_now.saturating_sub(at))));
    let mut rex = card().add(head(running, None));
    if let Some(n) = server.sessions {
        rex = rex.add(settings::item("Sessions", words(n.to_string())));
    }
    let mut installed = settings::item::builder("Installed");
    if let Some(fit) = server.compatibility() {
        installed = installed.description(compatibility(fit));
    }
    let mut version = section("Server Version").add(installed.control(words(server.version.as_deref().unwrap_or("Not reported"))));
    if let Some(api) = server.api {
        let said = server.revisions.map_or_else(|| api.to_string(), |(min, max)| format!("{api} (server supports {min}–{max})"));
        version = version.add(settings::item("API revision", words(said)));
    }
    let mut sections = vec![rex.into(), version.into()];
    if let Some(address) = &server.address {
        let copy = widget::button::icon(widget::icon::from_name("edit-copy-symbolic").symbolic(true)).tooltip("Copy").on_press(Message::Copy(address.clone()));
        let item = settings::item::builder("Address").description(address.as_str()).control(copy);
        sections.push(section("Local API").add(item).into());
    }
    if let Some(state) = &server.tailscale {
        let words = tailscale(state, server.tailnet_name.as_deref());
        sections.push(section("Tailscale").add(settings::item("Built-in Tailscale", widget::text::body(words))).into());
    }
    sections.push(host.into());
    page(sections)
}

fn running_for(seconds: u64) -> String {
    let (days, hours, minutes) = (seconds / 86_400, seconds / 3600 % 24, seconds / 60 % 60);
    match (days, hours, minutes) {
        (0, 0, 0) => "less than a minute".to_owned(),
        (0, 0, m) => format!("{m}m"),
        (0, h, m) => format!("{h}h {m}m"),
        (d, h, _) => format!("{d}d {h}h"),
    }
}

fn compatibility(fit: Compatibility) -> String {
    match fit {
        Compatibility::Full => "Fully compatible".to_owned(),
        Compatibility::Newer(n) => format!("Newer than this app (requires API revision {n}). Update cosmic-rex."),
    }
}

/// Format built-in Tailscale state (unknown future states default to "Starting" per Rex API).
fn tailscale(state: &str, name: Option<&str>) -> String {
    match (state, name) {
        ("disabled", _) => "Off".to_owned(),
        ("running", Some(name)) => format!("On, as {name}"),
        ("running", None) => "On".to_owned(),
        ("needs_login", _) => "Needs you to sign in".to_owned(),
        ("needs_machine_approval", _) => "Waiting for a tailnet admin to approve this device".to_owned(),
        _ => "Starting".to_owned(),
    }
}

/// The shortcuts Filter Shortcuts' `filter` finds by name, group, or keys typed with or without
/// spaces (`ctrl+t`).
fn found(filter: &str) -> Vec<&'static grid::KeyRow> {
    let want = filter.trim().to_lowercase();
    if want.is_empty() {
        return grid::KEY_ROWS.iter().collect();
    }
    let keys = want.replace(' ', "");
    let finds = |row: &grid::KeyRow| {
        row.label.to_lowercase().contains(&want)
            || row.group.to_lowercase().contains(&want)
            || row.keys().to_lowercase().replace(' ', "").contains(&keys)
    };
    grid::KEY_ROWS.iter().filter(|row| finds(row)).collect()
}

/// Shared key-chip width (at least 160 px, expanded if needed so the longest shortcut fits on one line).
fn chip_width() -> f32 {
    static WIDTH: std::sync::OnceLock<f32> = std::sync::OnceLock::new();
    // 14 px body text plus 10 px horizontal padding per side and 4 px slack to prevent wrapping.
    let widest = || found("").iter().map(|r| grid::text_width(&r.keys(), 14.0)).fold(0.0, f32::max);
    *WIDTH.get_or_init(|| (widest() + 24.0).max(160.0).ceil())
}

/// Every keyboard shortcut by group, those `filter` finds.
pub fn shortcuts(filter: &str) -> Element<'_, Message> {
    let mut search = widget::search_input("Filter Shortcuts…", filter).on_input(|f| Message::Settings(Act::Filter(f)));
    if !filter.is_empty() {
        search = search.on_clear(Message::Settings(Act::Filter(String::new())));
    }
    let mut sections: Vec<Element<'_, Message>> =
        vec![widget::column::with_capacity(2).spacing(6).push(search).push(footnote("Search for a name or a key, such as ctrl+t, to see what it does.")).into()];
    let width = chip_width();
    let chip = |keys: String| {
        widget::container(ui::one_line(widget::text::body(keys)))
            .center_x(Length::Fixed(width))
            .padding([3, 10])
            .class(ui::well(0.1, CosmicTheme::radius_s))
    };
    let rows = found(filter);
    if rows.is_empty() {
        sections.push(footnote("No shortcut matches."));
    }
    let mut rows = rows.into_iter().peekable();
    while let Some(first) = rows.next() {
        let mut card = section(first.group).add(settings::item(first.label, chip(first.keys())));
        while let Some(row) = rows.next_if(|r| r.group == first.group) {
            card = card.add(settings::item(row.label, chip(row.keys())));
        }
        sections.push(card.into());
    }
    page(sections)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_read_without_trailing_zeros() {
        let points = |size| trimmed(size, "pt");
        assert_eq!([points(11.0), points(10.5), points(9.75), points(72.0)], ["11 pt", "10.5 pt", "9.75 pt", "72 pt"]);
        assert_eq!([trimmed(0.5, "px"), trimmed(1.0, "px")], ["0.5 px", "1 px"]);
    }

    #[test]
    fn the_server_page_says_how_long_and_in_what_state() {
        assert_eq!(running_for(0), "less than a minute");
        assert_eq!(running_for(59), "less than a minute");
        assert_eq!(running_for(12 * 60 + 5), "12m");
        assert_eq!(running_for(4 * 3600 + 5 * 60), "4h 5m");
        assert_eq!(running_for(3 * 86_400 + 22 * 3600 + 59 * 60), "3d 22h");
        assert_eq!(tailscale("disabled", Some("x")), "Off");
        assert_eq!(tailscale("running", Some("box.tail1.ts.net")), "On, as box.tail1.ts.net");
        assert_eq!(tailscale("something_new", None), "Starting", "unknown states read as starting");
        assert_eq!(compatibility(Compatibility::Full), "Fully compatible");
    }

    #[test]
    fn every_page_has_its_own_name_and_key_and_the_sidebar_lists_each_once() {
        let all: Vec<Page> = Page::all().collect();
        for (i, page) in all.iter().enumerate() {
            assert!(all[i + 1..].iter().all(|other| other.title() != page.title() && other.key() != page.key()));
        }
        assert!(Page::SIDEBAR.iter().all(|p| p.parent().is_none()), "sidebar pages are top level");
        assert!(Page::SUB.iter().all(|p| p.parent().is_some_and(|up| Page::SIDEBAR.contains(&up))), "each sub-page opens from a sidebar page");
        assert_eq!(Page::Font.parent(), Some(Page::Terminal));
        assert_eq!(Page::Tabs.parent(), Some(Page::Interface));
    }

    #[test]
    fn a_program_state_says_where_it_shows() {
        let s = Settings::default();
        assert_eq!(shows(s, AgentState::Blocked), "Tabs, Notifications");
        assert_eq!(shows(Settings { working: false, ..s }, AgentState::Working), "Tabs");
        assert_eq!(shows(Settings { in_tabs: false, ..s }, AgentState::Done), "Notifications");
        assert_eq!(shows(Settings { in_tabs: false, system: false, ..s }, AgentState::Error), "Off", "system notifications off silence every state");
    }

    #[test]
    fn filter_shortcuts_finds_names_groups_and_keys() {
        let found = |filter: &str| found(filter).into_iter().map(|r| r.label).collect::<Vec<_>>();
        assert_eq!(found("").len(), grid::KEY_ROWS.len());
        assert!(found("copy").contains(&"Copy"));
        assert!(found("ctrl+shift+c").contains(&"Copy"), "by its keys");
        assert!(found(" Ctrl + Shift + C ").contains(&"Copy"), "spaces and case don't matter");
        assert!(found("zzzz").is_empty());
    }
}
