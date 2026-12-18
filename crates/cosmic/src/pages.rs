//! Settings pages and inbox rendered in the right-hand context drawer.
use crate::{
    Message,
    activity::Settings,
    contrast::Contrast,
    grid,
    look::{
        BoldItalic, Blink, CursorStyle, CursorThickness, Fill, FontStyle, Headers, IconColor, LINE_HEIGHT, LastTab, PaneLook, SelectionColor,
        SpacingUnit, TabLook, TermLook, ToolbarBehavior, UndoClose, Weight,
    },
    themes::{self, Themes},
    ui::{self, Toolbar, ViewCommand},
};
use cosmic::{
    Element,
    iced::{Alignment, Background, Border, Color, Length},
    theme,
    widget::{self, settings},
};
use rex_backend::{BoxConfig, Colors, Compatibility, Snapshot, Swatch, Theme, ThemeSource};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Inbox,
    Notifications,
    Server,
    Hosts,
    Interface,
    Themes,
    Terminal,
    Shortcuts,
}

impl Page {
    pub const SETTINGS: [Self; 7] =
        [Self::Notifications, Self::Server, Self::Interface, Self::Themes, Self::Terminal, Self::Hosts, Self::Shortcuts];

    pub fn title(self) -> &'static str {
        match self {
            Self::Inbox => "Inbox",
            Self::Notifications => "Notifications",
            Self::Server => "Server",
            Self::Hosts => "Remote Hosts",
            Self::Interface => "Interface",
            Self::Themes => "Themes",
            Self::Terminal => "Terminal",
            Self::Shortcuts => "Keyboard shortcuts",
        }
    }

    pub fn menu_label(self) -> &'static str {
        match self {
            Self::Inbox => "Inbox…",
            Self::Notifications => "Notifications…",
            Self::Server => "Server…",
            Self::Hosts => "Remote Hosts…",
            Self::Interface => "Interface…",
            Self::Themes => "Themes…",
            Self::Terminal => "Terminal…",
            Self::Shortcuts => "Keyboard shortcuts…",
        }
    }
}

fn page<'a>(sections: Vec<Element<'a, Message>>) -> Element<'a, Message> {
    settings::view_column(sections).into()
}

fn words<'a>(text: impl Into<std::borrow::Cow<'a, str>> + 'a) -> Element<'a, Message> {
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

fn percent<'a>(value: f32, least: u8, on: impl Fn(f32) -> Message + 'static) -> Element<'a, Message> {
    stepped(value, least, 1, on)
}

/// Percent slider with a custom step size.
fn stepped<'a>(value: f32, least: u8, step: u8, on: impl Fn(f32) -> Message + 'static) -> Element<'a, Message> {
    let now = (value * 100.0).round().clamp(f32::from(least), 100.0) as u8;
    widget::row::with_capacity(2)
        .spacing(12)
        .align_y(Alignment::Center)
        .push(widget::slider(least..=100, now, move |v| on(f32::from(v) / 100.0)).step(step).width(Length::Fixed(160.0)))
        .push(widget::text::body(format!("{now}%")).width(Length::Fixed(40.0)))
        .into()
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
}

/// Formats a number and its unit without trailing zeros (e.g. "11 pt", "10.5 pt", "1 px").
fn trimmed(value: f32, unit: &str) -> String {
    let number = format!("{value:.2}");
    format!("{} {unit}", number.trim_end_matches('0').trim_end_matches('.'))
}

pub fn terminal(p: TerminalPage<'_>) -> Element<'_, Message> {
    let t = p.look;
    let mut font = settings::item::builder("Font");
    if let Some(name) = p.missing {
        font = font.description(format!("{name} isn't installed, so the default font is used."));
    }
    let size = trimmed(p.size, "pt");
    let typography = settings::section()
        .title("Typography")
        .add(font.control(widget::dropdown(p.fonts, Some(p.font), Message::Font)))
        .add(
            settings::item::builder("Show all installed fonts")
                .description("Fonts that aren't monospaced may not line up in a terminal.")
                .toggler(p.all_fonts, Message::AllFonts),
        )
        .add(
            settings::item::builder("Font size")
                .description("In points (matching Ghostty). Larger and Smaller text in the View menu zoom for this run only.")
                .control(widget::spin_button(size, p.size, 0.5, p.sizes.0, p.sizes.1, Message::FontSize)),
        )
        .add(match p.weights {
            Some((least, most)) => {
                let weight = t.weight.0.clamp(least, most);
                settings::item::builder("Font weight")
                    .description("Stroke weight for this variable font.")
                    .control(widget::spin_button(weight.to_string(), weight, Weight::RANGE.2, least, most, move |w| {
                        Message::TermLook(TermLook { weight: Weight(w), ..t })
                    }))
            }
            None => settings::item::builder("Font weight")
                .description("Only available for variable fonts. This font uses fixed weights.")
                .control(widget::text::body(t.weight.0.to_string())),
        })
        .add(settings::item::builder("Font style").control(choice(&FontStyle::LABELS, &FontStyle::ALL, t.style, move |style| {
            Message::TermLook(TermLook { style, ..t })
        })))
        .add(
            settings::item::builder("Line height")
                .description("Added to the height of each row.")
                .control(widget::spin_button(signed(t.line_height, "%"), t.line_height, LINE_HEIGHT.2, LINE_HEIGHT.0, LINE_HEIGHT.1, move |line_height| {
                    Message::TermLook(TermLook { line_height, ..t })
                })),
        );
    let (least, most, step) = t.spacing_unit.range();
    let unit = if t.spacing_unit == SpacingUnit::Points { " pt" } else { "%" };
    let advanced = settings::section()
        .title("Advanced font settings")
        .add(
            settings::item::builder("Character spacing")
                .description("Added to the width of each character.")
                .control(widget::spin_button(signed(t.spacing, unit), t.spacing, step, least, most, move |spacing| {
                    Message::TermLook(TermLook { spacing, ..t })
                })),
        )
        .add(settings::item::builder("Spacing unit").control(choice(&SpacingUnit::LABELS, &SpacingUnit::ALL, t.spacing_unit, move |spacing_unit| {
            Message::TermLook(TermLook { spacing_unit, ..t }.normalize())
        })))
        .add(
            settings::item::builder("Ligatures")
                .description(if t.spacing == 0 {
                    "Joins sequences such as -> into one symbol, where the font has them."
                } else {
                    "Only without character spacing."
                })
                .toggler(t.ligatures_on(), move |ligatures| Message::TermLook(TermLook { ligatures, ..t })),
        )
        .add(
            settings::item::builder("Render bold and italic")
                .description("Which of the styles programs ask for are drawn.")
                .control(choice(&BoldItalic::LABELS, &BoldItalic::ALL, t.bold_italic, move |bold_italic| {
                    Message::TermLook(TermLook { bold_italic, ..t })
                })),
        );
    let cursor = settings::section()
        .title("Cursor")
        .add(
            settings::item::builder("Cursor style")
                .description("Until a program asks for a shape of its own.")
                .control(choice(&CursorStyle::LABELS, &CursorStyle::ALL, t.cursor, move |cursor| Message::TermLook(TermLook { cursor, ..t }))),
        )
        .add(
            settings::item::builder("Force style")
                .description("Draw this style whatever shape a program asks for.")
                .toggler(t.cursor_force, move |cursor_force| Message::TermLook(TermLook { cursor_force, ..t })),
        )
        .add(
            settings::item::builder("Thickness")
                .description("Bar and underline cursor thickness.")
                .control(widget::spin_button(
                    trimmed(t.cursor_thickness.px(), "px"),
                    t.cursor_thickness.0,
                    1,
                    CursorThickness::RANGE.0,
                    CursorThickness::RANGE.1,
                    move |thick| Message::TermLook(TermLook { cursor_thickness: CursorThickness(thick), ..t }),
                )),
        )
        .add(
            settings::item::builder("Rounded cursor")
                .toggler(t.cursor_rounded, move |cursor_rounded| Message::TermLook(TermLook { cursor_rounded, ..t })),
        )
        .add(settings::item::builder("Blink").control(choice(&Blink::LABELS, &Blink::ALL, t.blink, move |blink| {
            Message::TermLook(TermLook { blink, ..t })
        })));
    let contrast = Contrast::ALL.iter().position(|c| *c == p.contrast);
    let colors = settings::section()
        .title("Colors")
        .add(
            settings::item::builder("Improve text contrast")
                .description("Text too close to its background's color moves toward black or white until it reaches this ratio.")
                .control(widget::dropdown(&Contrast::LABELS[..], contrast, |i| {
                    Message::View(ViewCommand::Contrast(Contrast::ALL[i]))
                })),
        )
        .add(
            settings::item::builder("Keep program backgrounds")
                .description("Draw a background color set by a program (OSC 11) instead of blending it into the theme surface.")
                .toggler(t.keep_program_background, move |keep_program_background| {
                    Message::TermLook(TermLook { keep_program_background, ..t })
                }),
        );
    let selection = settings::section()
        .title("Selection")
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
            settings::item::builder("Selection foreground")
                .description("Theme uses the theme's selection text color, or keeps the cell's own color when omitted.")
                .control(choice(&SelectionColor::LABELS, &SelectionColor::ALL, t.selection_text, move |selection_text| {
                    Message::TermLook(TermLook { selection_text, ..t })
                })),
        )
        .add(
            settings::item::builder("Selection background")
                .description("Theme uses the theme's selection color, or the accent color when omitted.")
                .control(choice(&SelectionColor::LABELS, &SelectionColor::ALL, t.selection_fill, move |selection_fill| {
                    Message::TermLook(TermLook { selection_fill, ..t })
                })),
        )
        .add(
            settings::item::builder("Rounded corners")
                .toggler(t.selection_rounded, move |selection_rounded| Message::TermLook(TermLook { selection_rounded, ..t })),
        );
    page(vec![typography.into(), advanced.into(), colors.into(), cursor.into(), selection.into()])
}

pub struct InterfacePage {
    pub toolbar: Toolbar,
    pub vim: bool,
    pub panes: PaneLook,
    pub tabs: TabLook,
    /// Autostart state, or `None` when no home directory is available.
    pub login: Option<bool>,
}

pub fn interface<'a>(i: InterfacePage) -> Element<'a, Message> {
    let InterfacePage { toolbar, vim, panes: p, tabs, login } = i;
    let layout = Toolbar::ALL.iter().position(|t| *t == toolbar);
    let toolbar = settings::section()
        .title("Toolbar")
        .add(
            settings::item::builder("Toolbar layout")
                .description("Above puts the session menu in the title bar. Left shows the sidebar instead.")
                .control(widget::dropdown(&Toolbar::LABELS[..], layout, |i| Message::View(ViewCommand::Toolbar(Toolbar::ALL[i])))),
        )
        .add(
            settings::item::builder("Toolbar behavior")
                .description(match tabs.toolbar {
                    ToolbarBehavior::Always => "Keeps its row above the panes.",
                    ToolbarBehavior::OnHover => "Floats over the panes when resting on the top edge without resizing terminals.",
                    ToolbarBehavior::Hidden => "Hidden until revealed with Ctrl+Alt+Shift+T or the command palette.",
                })
                .control(choice(&ToolbarBehavior::LABELS, &ToolbarBehavior::ALL, tabs.toolbar, move |toolbar| {
                    Message::TabLook(TabLook { toolbar, ..tabs })
                })),
        );
    let icons = settings::section()
        .title("Tab icons")
        .add(
            settings::item::builder("Show tab icons")
                .description("Up to 5 distinct programs, focused pane first.")
                .control(widget::spin_button(tabs.icons.to_string(), tabs.icons, 1, 0, TabLook::MAX_ICONS, move |icons| {
                    Message::TabLook(TabLook { icons, ..tabs })
                })),
        )
        .add(
            settings::item::builder("Use color for tab icons")
                .description(if tabs.icons == 0 {
                    "No icons are shown while Show tab icons is 0."
                } else {
                    "Active pane colors only the first icon in the active tab."
                })
                .control(choice(&IconColor::LABELS, &IconColor::ALL, tabs.icon_color, move |icon_color| {
                    Message::TabLook(TabLook { icon_color, ..tabs })
                })),
        );
    let closing = settings::section()
        .title("Closing tabs")
        .add(
            settings::item::builder("Ask before closing")
                .description("Confirm before closing a pane, tab, or session. When off, closes happen immediately and can be restored with Undo close.")
                .toggler(tabs.confirm_close, move |confirm_close| Message::TabLook(TabLook { confirm_close, ..tabs })),
        )
        .add(
            settings::item::builder("Closing last tab")
                .description("Close session ends the session with its last tab and opens the next one. Keep session leaves it open with no tabs. Applies when closing the last tab or when its last program exits.")
                .control(choice(&LastTab::LABELS, &LastTab::ALL, tabs.last_tab, move |last_tab| {
                    Message::TabLook(TabLook { last_tab, ..tabs })
                })),
        )
        .add(
            settings::item::builder("Undo Close time limit")
                .description("How long Undo close in the command palette can restore a closed pane, tab, or session. Servers before API 33 always hold closes for 1 minute.")
                .control(choice(&UndoClose::LABELS, &UndoClose::ALL, tabs.undo_close, move |undo_close| {
                    Message::TabLook(TabLook { undo_close, ..tabs })
                })),
        );
    let keyboard = settings::section().title("Keyboard").add(
        settings::item::builder("Vim motions in list search fields")
            .description("Ctrl+J and Ctrl+K move the highlight in the session menu.")
            .toggler(vim, Message::Vim),
    );
    let pad = |axis: usize| {
        let value = p.padding[axis];
        widget::spin_button(format!("{value:.0} px"), value, 1.0, PaneLook::PADDING.0, PaneLook::PADDING.1, move |v| {
            let mut padding = p.padding;
            padding[axis] = v;
            Message::Panes(PaneLook { padding, ..p })
        })
    };
    let panes = settings::section()
        .title("Panes")
        .add(
            settings::item::builder("Pane style")
                .description("Comfortable puts each pane on a card. Compact puts panes edge to edge.")
                .control(choice(&["Comfortable", "Compact"], &[false, true], p.compact, move |compact| {
                    Message::Panes(PaneLook { compact, ..p })
                })),
        )
        .add(
            settings::item::builder("Pane headers")
                .description("Automatic shows headers in Comfortable only. On hover reveals them over the pane top when hovered.")
                .control(choice(&Headers::LABELS, &Headers::ALL, p.headers, move |headers| Message::Panes(PaneLook { headers, ..p }))),
        )
        .add(settings::item::builder("Padding X").control(pad(0)))
        .add(settings::item::builder("Padding Y").control(pad(1)))
        .add(
            settings::item::builder("Fill with program colors")
                .description("Extends edge cell colors into the padding. Automatic skips rows where extending looks wrong, matching Ghostty.")
                .control(choice(&Fill::LABELS, &Fill::ALL, p.fill, move |fill| Message::Panes(PaneLook { fill, ..p }))),
        )
        .add(
            settings::item::builder("Background opacity")
                .description("The desktop shows through when COSMIC's frosted glass is on for windows.")
                .control(stepped(p.background_opacity, 0, 5, move |background_opacity| {
                    Message::Panes(PaneLook { background_opacity, ..p })
                })),
        )
        .add(
            settings::item::builder("Background opacity for colored cells")
                .description("Also apply opacity to program-colored backgrounds. Inverse text stays opaque.")
                .toggler(p.opacity_cells, move |opacity_cells| Message::Panes(PaneLook { opacity_cells, ..p })),
        );
    let active = settings::section()
        .title("Active pane")
        .add(
            settings::item::builder("Highlight active pane edges")
                .description("Outlines the focused pane (defaults to on in Comfortable and off in Compact).")
                .toggler(p.outlined(), move |on| Message::Panes(PaneLook { outline: Some(on), ..p })),
        )
        .add(settings::item::builder("Highlight opacity").control(percent(p.outline_opacity, 10, move |outline_opacity| {
            Message::Panes(PaneLook { outline_opacity, ..p })
        })));
    let least = (PaneLook::FAINTEST * 100.0) as u8;
    let inactive = settings::section()
        .title("Inactive panes")
        .add(
            settings::item::builder("Content opacity")
                .description("Text opacity for unfocused panes.")
                .control(percent(p.inactive_text, least, move |inactive_text| Message::Panes(PaneLook { inactive_text, ..p }))),
        )
        .add(
            settings::item::builder("Surface opacity")
                .description("Background opacity for unfocused panes.")
                .control(percent(p.inactive_surface, least, move |inactive_surface| Message::Panes(PaneLook { inactive_surface, ..p }))),
        );
    let focus = settings::section().title("Splits & Focus").add(
        settings::item::builder("Focus follows mouse")
            .description("Focuses a pane when the pointer enters it.")
            .toggler(p.follow_mouse, move |follow_mouse| Message::Panes(PaneLook { follow_mouse, ..p })),
    );
    let mut sections =
        vec![toolbar.into(), icons.into(), closing.into(), panes.into(), active.into(), inactive.into(), focus.into(), keyboard.into()];
    if let Some(on) = login {
        let startup = settings::section().title("Startup").add(
            settings::item::builder("Open at login")
                .description("Opens Cosmic Rex when you log in to this computer.")
                .toggler(on, Message::OpenAtLogin),
        );
        sections.push(startup.into());
    }
    page(sections)
}

/// Themes settings page with light/dark card rows, file import, and Ghostty theme search.
pub fn themes(t: &Themes) -> Element<'_, Message> {
    let all = t.all.as_deref().unwrap_or_default();
    let owner = words("A pane owned by another device keeps that device's theme.");
    let mut sections = vec![mode(t, all, false), mode(t, all, true), owner];
    let mut import = settings::section().title("Import Theme").add(
        settings::item::builder("Import a Ghostty theme file")
            .description("Themes are matched to an appearance based on their background color.")
            .control(widget::button::standard("Import…").on_press(Message::ImportTheme)),
    );
    if let Some(notice) = &t.notice {
        import = import.add(words(notice.as_str()));
    }
    sections.push(import.into());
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
    let mut body = widget::column::with_capacity(8).spacing(8).padding([8, 0]);
    if active && let Some(problem) = &t.problem {
        body = body.push(widget::text::body(format!("Could not load your selected theme, using Follow server instead: {problem}")));
    }
    let removable = |th: &'a Theme| {
        let remove = widget::button::text("Remove…").on_press(Message::AskRemoveTheme(th.id.clone()));
        widget::column::with_capacity(2).align_x(Alignment::Center).push(card(th)).push(remove).into()
    };
    let custom: Vec<_> = all.iter().filter(|th| th.source == ThemeSource::Imported && th.chrome.dark == dark).map(removable).collect();
    if !custom.is_empty() {
        body = body.push(group("Custom", custom));
    }
    let default = |name, colors: &Colors, id: &str| theme_card(name, colors.swatch(), chosen == id, Message::Theme(dark, id.to_owned()));
    body = body.push(group(
        "Default",
        vec![
            default("Follow server", &defaults.server, themes::SERVER),
            default("Rex default colors", &defaults.server, themes::REX),
            default("COSMIC", &defaults.cosmic, themes::COSMIC),
        ],
    ));
    body = body.push(words(if t.declared {
        "Follow server resets this app's panes to Rex's default colors since colors were sent previously. Panes owned by another device keep their own colors."
    } else {
        "Follow server sends no colors, so panes keep the server's colors."
    }));
    let built_in = mine(ThemeSource::Rex);
    body = body.push(if built_in.is_empty() { words("Reading themes…") } else { group("Built-in", built_in) });
    let extended = settings::item::builder("Use extended theme palette")
        .description("Colors 16 to 255 follow the theme's own colors. Follow server and Rex default colors keep the server's.")
        .toggler(t.extended[usize::from(dark)], move |on| Message::ExtendedPalette(dark, on));
    settings::section().title(if active { format!("{name} (active)") } else { name.to_owned() }).add(body).add(extended).into()
}

fn ghostty_themes<'a>(t: &'a Themes, found: &[&'a Theme]) -> Element<'a, Message> {
    let card = |th: &&'a Theme| theme_card(&th.name, th.colors.swatch(), false, Message::ImportGhostty(th.name.clone()));
    let mut body = widget::column::with_capacity(4).spacing(8).padding([8, 0]);
    let yours: Vec<Element<'a, Message>> = found.iter().filter(|th| t.ghostty.contains(&th.id)).map(card).collect();
    if !yours.is_empty() {
        body = body.push(group("From your Ghostty config", yours));
    }
    let search = widget::search_input(format!("Search {} themes", found.len()), t.query.as_str())
        .on_input(Message::ThemeQuery)
        .on_clear(Message::ThemeQuery(String::new()));
    body = body.push(search);
    let query = t.query.trim().to_lowercase();
    if !query.is_empty() {
        let hits: Vec<Element<'a, Message>> = found.iter().filter(|th| th.name.to_lowercase().contains(&query)).take(12).map(card).collect();
        body = body.push(if hits.is_empty() { words("No Ghostty theme has that name.") } else { group("Matches", hits) });
    }
    settings::section()
        .title("Ghostty Themes")
        .add(words("Click a theme to import and apply it to the matching appearance."))
        .add(body)
        .into()
}

fn group<'a>(title: &'a str, cards: Vec<Element<'a, Message>>) -> Element<'a, Message> {
    widget::column::with_capacity(2)
        .spacing(6)
        .push(widget::text::caption_heading(title))
        .push(widget::flex_row(cards).spacing(8))
        .into()
}

fn theme_card<'a>(name: &'a str, s: Swatch, chosen: bool, on: Message) -> Element<'a, Message> {
    let rgb = |c: u32| {
        let [_, r, g, b] = c.to_be_bytes();
        Color::from_rgb8(r, g, b)
    };
    let fill = move |ground: Option<Color>, radius: f32| {
        theme::Container::custom(move |t: &cosmic::Theme| widget::container::Style {
            background: Some(Background::Color(ground.unwrap_or(Color { a: 0.35, ..t.cosmic().accent_color().into() }))),
            border: Border { radius: radius.into(), ..Default::default() },
            ..Default::default()
        })
    };
    let text = |words: &'a str, size: u16, color: u32| widget::text(words).size(size).class(theme::Text::Color(rgb(color)));
    let selection = widget::container(text("~/", 12, s.selection_foreground))
        .padding([1, 4])
        .class(fill(s.selection_background.map(rgb), 3.0));
    let cursor = widget::container(text("_", 11, s.cursor_text))
        .center_x(Length::Fixed(10.0))
        .center_y(Length::Fixed(18.0))
        .class(fill(Some(rgb(s.cursor)), 2.0));
    let top = widget::row::with_capacity(4)
        .spacing(4)
        .align_y(Alignment::Center)
        .push(text("Aa", 18, s.foreground))
        .push(widget::space::horizontal())
        .push(selection)
        .push(cursor);
    let dot = |c: u32| widget::container(widget::space::horizontal()).width(9).height(9).class(fill(Some(rgb(c)), 4.5)).into();
    let dots = widget::row::with_children(s.ansi.map(dot)).spacing(3);
    let ground = rgb(s.background);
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

pub fn notifications(s: Settings, tested: Option<&Result<(), String>>) -> Element<'_, Message> {
    let set = Message::Notifications;
    let activity = settings::section()
        .title("Program activity")
        .add(
            settings::item::builder("Show activity in tabs")
                .description("Tabs say when a program needs you, fails or finishes, and show its progress.")
                .toggler(s.in_tabs, move |on| set(Settings { in_tabs: on, ..s })),
        )
        .add(
            settings::item::builder("Show Working in tabs")
                .description("Also says Working while a program works without reporting progress.")
                .toggler(s.working_in_tabs, move |on| set(Settings { working_in_tabs: on, ..s })),
        );
    let test = match tested {
        None => "Posts one notification now.".to_owned(),
        Some(Ok(())) => "Sent. If nothing appeared, check COSMIC's notification settings.".to_owned(),
        Some(Err(why)) => format!("Not sent: {why}."),
    };
    let system = settings::section()
        .title("System notifications")
        .add(
            settings::item::builder("Show system notifications")
                .description("A desktop notification when a program changes state in a tab you can't see. Clicking it opens that tab.")
                .toggler(s.system, move |on| set(Settings { system: on, ..s })),
        )
        .add(settings::item::builder("Working").description("A program starts working.").toggler(s.working, move |on| set(Settings { working: on, ..s })))
        .add(settings::item::builder("Blocked").description("A program waits on you.").toggler(s.blocked, move |on| set(Settings { blocked: on, ..s })))
        .add(settings::item::builder("Error").description("A program reports an error.").toggler(s.error, move |on| set(Settings { error: on, ..s })))
        .add(settings::item::builder("Done").description("A program finishes.").toggler(s.done, move |on| set(Settings { done: on, ..s })))
        .add(
            settings::item::builder("Terminal notifications")
                .description("Allow OSC 9 and OSC 777 notifications from programs (up to five per 30 s).")
                .toggler(s.program_messages, move |on| set(Settings { program_messages: on, ..s })),
        )
        .add(
            settings::item::builder("A machine needs you")
                .description("Notify when a previously connected machine needs sign-in, host-key approval, or Rex started.")
                .toggler(s.machines, move |on| set(Settings { machines: on, ..s })),
        )
        .add(
            settings::item::builder("Test notification")
                .description(test)
                .control(widget::button::standard("Send").on_press(Message::TestNotification)),
        );
    page(vec![activity.into(), system.into()])
}

pub fn hosts(rows: Vec<ui::BoxRow<'_>>) -> Element<'_, Message> {
    let small = |icon: &'static str, tip: &'static str, on: Option<Message>| {
        widget::button::icon(widget::icon::from_name(icon).symbolic(true)).extra_small().tooltip(tip).on_press_maybe(on)
    };
    // Keep This Computer pinned at index 0.
    let first = usize::from(rows.first().is_some_and(|r| r.config.is_this_computer()));
    let count = rows.len();
    let mut list = settings::section().title("Hosts");
    for (i, row) in rows.into_iter().enumerate() {
        let config = row.config;
        let movable = !config.is_this_computer();
        let id = || config.id.clone();
        let state = row.badge().unwrap_or("Connected");
        let name = widget::column::with_capacity(2)
            .push(widget::text::body(config.label.as_str()))
            .push(widget::text::caption(format!("{} · {state}", config.endpoint)));
        let head = widget::row::with_capacity(4)
            .spacing(8)
            .align_y(Alignment::Center)
            .push(ui::monogram(config))
            .push(widget::container(name).width(Length::Fill))
            .push(small("go-up-symbolic", "Move up", (movable && i > first).then(|| Message::MoveBox(id(), i - 1))))
            .push(small("go-down-symbolic", "Move down", (movable && i + 1 < count).then(|| Message::MoveBox(id(), i + 1))));
        let connect = match row.now {
            Some(now) if now.connected => widget::button::text("Disconnect").on_press(Message::Disconnect(id())),
            Some(_) => widget::button::text("Try again").on_press(Message::Connect(id())),
            None => widget::button::text("Connect").on_press(Message::Connect(id())),
        };
        let actions = widget::row::with_capacity(4)
            .spacing(4)
            .push(widget::button::text("Edit…").on_press(Message::EditBox(id())))
            .push_maybe(config.is_ssh().then(|| widget::button::text("SSH key…").on_press(Message::KeySheet(id()))))
            .push(connect)
            .push_maybe(movable.then(|| widget::button::text("Remove…").on_press(Message::AskRemove(id()))));
        list = list.add(widget::column::with_capacity(2).spacing(4).push(head).push(widget::container(actions).padding([0, 0, 0, 36])));
    }
    let add = widget::button::standard("Add Remote Host…").on_press(Message::AddBox);
    let note = widget::text::caption(
        "Sessions stay on their host. Removing a host only takes it off this list and changes nothing on the machine.",
    );
    page(vec![list.into(), widget::column::with_capacity(2).spacing(8).push(add).push(note).into()])
}

pub fn server<'a>(config: Option<&'a BoxConfig>, now: Option<&'a Snapshot>, unix_now: u64) -> Element<'a, Message> {
    let Some(config) = config else {
        return page(vec![words("This computer's Rex server isn't in the list in this run.")]);
    };
    let id = || config.id.clone();
    let status = |text: String, button: Option<Element<'a, Message>>| {
        let mut row = widget::row::with_capacity(2).spacing(8).align_y(Alignment::Center).push(words(text));
        if let Some(button) = button {
            row = row.push(button);
        }
        settings::item("Status", row)
    };
    let Some(now) = now.filter(|n| n.connected) else {
        let (text, button) = match now {
            None => ("Disconnected", "Connect"),
            Some(_) => ("Not answering", "Try again"),
        };
        let mut section = settings::section()
            .title("Rex Server")
            .add(status(text.into(), Some(widget::button::standard(button).on_press(Message::Connect(id())).into())));
        if let Some(said) = now.map(|n| n.status.as_str()).filter(|s| !s.is_empty()) {
            section = section.add(widget::text::caption(said));
        }
        return page(vec![section.into()]);
    };
    let Some(server) = &now.server else {
        return page(vec![settings::section().title("Rex Server").add(status("Running".into(), None)).into()]);
    };
    let running = server
        .started
        .map_or_else(|| "Running".to_owned(), |at| format!("Running for {}", running_for(unix_now.saturating_sub(at))));
    let mut rex = settings::section().title("Rex Server").add(status(running, None));
    if let Some(n) = server.sessions {
        rex = rex.add(settings::item("Sessions", words(n.to_string())));
    }
    let mut version = settings::section()
        .title("Server Version")
        .add(settings::item("Installed", words(server.version.as_deref().unwrap_or("Not reported"))));
    if let Some(fit) = server.compatibility() {
        version = version.add(settings::item("With this app", words(compatibility(fit))));
    }
    if let Some(api) = server.api {
        let said = server.revisions.map_or_else(|| api.to_string(), |(min, max)| format!("{api} (server supports {min}–{max})"));
        version = version.add(settings::item("API revision", words(said)));
    }
    let mut sections = vec![rex.into(), version.into()];
    if let Some(address) = &server.address {
        let copy = widget::button::icon(widget::icon::from_name("edit-copy-symbolic").symbolic(true))
            .tooltip("Copy")
            .on_press(Message::Copy(address.clone()));
        let item = settings::item::builder("Address").description(address.as_str()).control(copy);
        sections.push(settings::section().title("Local API").add(item).into());
    }
    if let Some(state) = &server.tailscale {
        let words = tailscale(state, server.tailnet_name.as_deref());
        sections.push(settings::section().title("Tailscale").add(settings::item("Built-in Tailscale", widget::text::body(words))).into());
    }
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

pub fn shortcuts<'a>() -> Element<'a, Message> {
    let mut sections: Vec<Element<'a, Message>> = Vec::new();
    let mut rows = grid::KEY_ROWS.iter().peekable();
    while let Some(first) = rows.next() {
        let mut section = settings::section().title(first.group).add(settings::item(first.label, words(first.keys())));
        while let Some(row) = rows.next_if(|r| r.group == first.group) {
            section = section.add(settings::item(row.label, words(row.keys())));
        }
        sections.push(section.into());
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
    fn every_settings_page_has_a_menu_item_naming_it() {
        for p in Page::SETTINGS {
            assert_eq!(p.menu_label(), format!("{}…", p.title()));
        }
        assert!(!Page::SETTINGS.contains(&Page::Inbox), "the inbox has its own button");
    }
}
