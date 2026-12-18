//! Shared visual language: box identity, status, cards. See docs/design/ux-spec.md.
use crate::Message;
use cosmic::{
    Element, Theme,
    iced::{Alignment, Background, Border, Color, Length},
    theme, widget,
};
use crate::activity::Tone;
use rex_backend::{Agent, AgentState, BoxConfig, Session, Snapshot, TailnetMachine, WaitingFor};

/// Box identity only, never status. Dark enough for white text, far apart in hue and lightness.
const TINTS: [Color; rex_backend::TINTS as usize] = [
    Color::from_rgb8(0x4f, 0x5b, 0xd5),
    Color::from_rgb8(0xb8, 0x3a, 0x8e),
    Color::from_rgb8(0x9a, 0x56, 0x2b),
    Color::from_rgb8(0x1f, 0x7a, 0x6d),
    Color::from_rgb8(0x5d, 0x6b, 0x78),
    Color::from_rgb8(0x7a, 0x4f, 0xb8),
];

pub fn tint(config: &BoxConfig) -> Color {
    TINTS[usize::from(config.tint) % TINTS.len()]
}

/// The two-letter chip: which machine this is.
pub fn monogram<'a>(config: &BoxConfig) -> Element<'a, Message> {
    let color = tint(config);
    widget::container(widget::text::caption(config.monogram.clone()).size(11))
        .center_x(Length::Fixed(24.0))
        .center_y(Length::Fixed(20.0))
        .class(theme::Container::custom(move |t: &Theme| widget::container::Style {
            text_color: Some(Color::WHITE),
            background: Some(Background::Color(color)),
            border: Border { radius: t.cosmic().radius_xs().into(), ..Default::default() },
            ..Default::default()
        }))
        .into()
}

/// Shapes differ in outline, so status survives greyscale and colour blindness.
pub fn shape(state: AgentState) -> &'static str {
    match state {
        AgentState::Blocked => "◆",
        AgentState::Error => "✕",
        AgentState::Done => "✓",
        AgentState::Working => "◔",
        AgentState::Idle => "○",
    }
}

pub fn color(state: AgentState, t: &Theme) -> Color {
    let c = t.cosmic();
    let muted = |a| Color { a, ..Color::from(c.on_bg_color()) };
    match state {
        AgentState::Blocked => c.warning_color().into(),
        AgentState::Error => c.destructive_color().into(),
        AgentState::Done => c.success_color().into(),
        AgentState::Working => muted(0.75),
        AgentState::Idle => muted(0.45),
    }
}

pub fn status<'a>(state: AgentState) -> Element<'a, Message> {
    widget::container(
        widget::text(shape(state))
            .size(12)
            .class(theme::Text::Color(color(state, &theme::active()))),
    )
    .center_x(Length::Fixed(16.0))
    .into()
}

pub fn word(a: &Agent) -> &'static str {
    match (a.state, a.waiting_for) {
        (AgentState::Blocked, Some(WaitingFor::Permission)) => "Approval",
        (AgentState::Blocked, Some(WaitingFor::Question)) => "Question",
        (AgentState::Blocked, Some(WaitingFor::Auth)) => "Sign-in",
        (AgentState::Blocked, None) => "Needs input",
        (AgentState::Error, _) => "Error",
        (AgentState::Done, _) => "Done",
        (AgentState::Working, _) => "Working",
        (AgentState::Idle, _) => "Idle",
    }
}

fn muted<'a>(text: impl Into<std::borrow::Cow<'a, str>> + 'a) -> Element<'a, Message> {
    let c = Color { a: 0.7, ..Color::from(theme::active().cosmic().on_bg_color()) };
    widget::text::caption(text).class(theme::Text::Color(c)).into()
}

/// A quiet row: neutral text, a soft fill on hover, a stronger one when it is open. The accent is
/// left for the one thing that has the keyboard.
fn row_class(selected: bool) -> theme::Button {
    let style = move |t: &Theme, fill: f32, text: f32| {
        let c = t.cosmic();
        let on: Color = c.on_primary_container_color().into();
        let mut s = widget::button::Style::new();
        s.background = Some(Background::Color(Color { a: fill, ..on }));
        s.border_radius = c.radius_s().into();
        s.text_color = Some(Color { a: text, ..on });
        s.icon_color = s.text_color;
        s
    };
    let rest = if selected { 0.14 } else { 0.0 };
    theme::Button::Custom {
        active: Box::new(move |focused, t| {
            let mut s = style(t, rest, 1.0);
            if focused {
                s.outline_width = 2.0;
                s.outline_color = t.cosmic().accent_color().into();
            }
            s
        }),
        disabled: Box::new(move |t| style(t, 0.0, 0.5)),
        hovered: Box::new(move |_, t| style(t, rest + 0.06, 1.0)),
        pressed: Box::new(move |_, t| style(t, rest + 0.12, 1.0)),
    }
}

/// An inbox card: the same quiet row with a resting fill.
fn card_class() -> theme::Button {
    let style = |t: &Theme, lift: f32, text: f32| {
        let c = t.cosmic();
        let on: Color = c.on_primary_container_color().into();
        let mut s = widget::button::Style::new();
        s.background = Some(Background::Color(Color { a: lift, ..on }));
        s.border_radius = c.radius_s().into();
        s.text_color = Some(Color { a: text, ..on });
        s
    };
    theme::Button::Custom {
        active: Box::new(move |focused, t| {
            let mut s = style(t, 0.06, 1.0);
            if focused {
                s.outline_width = 2.0;
                s.outline_color = t.cosmic().accent_color().into();
            }
            s
        }),
        disabled: Box::new(move |t| style(t, 0.03, 0.6)),
        hovered: Box::new(move |_, t| style(t, 0.1, 1.0)),
        pressed: Box::new(move |_, t| style(t, 0.14, 1.0)),
    }
}

/// Where you are, in the title bar: the session, and under it the box.
pub fn place<'a>(session: Option<&'a str>, host: &'a str) -> Element<'a, Message> {
    let mut lines = widget::column::with_capacity(2);
    if let Some(s) = session {
        lines = lines.push(one_line(widget::text::heading(s)));
    }
    lines.push(one_line(faint(host))).into()
}

/// Active session metadata for the title-bar button and its right-click menu.
pub struct Shown<'a> {
    pub session: &'a Session,
    pub index: usize,
    pub count: usize,
}

pub fn switcher_button<'a>(config: &'a BoxConfig, shown: Option<Shown<'a>>, open: bool) -> Element<'a, Message> {
    let chevron = widget::icon::from_name(if open { "pan-up-symbolic" } else { "pan-down-symbolic" }).size(16);
    let face = widget::row::with_capacity(3)
        .spacing(6)
        .align_y(Alignment::Center)
        .push(monogram(config))
        .push(place(shown.as_ref().map(|s| s.session.label.as_str()), &config.label))
        .push(chevron);
    let button = widget::button::custom(face.padding([2, 6])).class(row_class(open)).on_press(Message::ToggleSwitcher);
    let Some(shown) = shown else { return button.into() };
    widget::context_menu(button, Some(session_menu(shown.index, shown.count, false)))
        .on_open(Message::SessionMenu(config.id.clone(), shown.session.id.clone()))
        .on_surface_action(Message::Surface)
        .into()
}

/// Stroke-drawn title-bar icons: inbox tray, eye (Activity), and ⌘ (command palette).
const INBOX: &str = "M3.5 13.5 6.3 6.6A1.5 1.5 0 0 1 7.7 5.5h8.6a1.5 1.5 0 0 1 1.4 1.1l2.8 6.9V18a1.5 1.5 0 0 1-1.5 1.5h-14A1.5 1.5 0 0 1 3.5 18zM3.5 13.5H8l1.5 2.5h5l1.5-2.5h4.5";
const EYE: &str = "M2.5 12S6 5.5 12 5.5 21.5 12 21.5 12 18 18.5 12 18.5 2.5 12 2.5 12zM15 12a3 3 0 1 1-6 0 3 3 0 0 1 6 0z";
const COMMAND: &str = "M9 9V6a3 3 0 1 0-3 3h12a3 3 0 1 0-3-3v12a3 3 0 1 0 3-3H6a3 3 0 1 0 3 3V9z";
/// Stroke-drawn icons for the Activity filter button and menu.
const FILTER: &str = "M21.5 12a9.5 9.5 0 1 1-19 0 9.5 9.5 0 0 1 19 0zM7.5 9h9M9 12h6M10.5 15h3";
const LAYERS: &str = "M12 4 3 8.5l9 4.5 9-4.5zM3 12.5l9 4.5 9-4.5M3 16.5l9 4.5 9-4.5";
const WAVE: &str = "M2.5 15.5c2-4.5 4-6 6-3s3.5 4.5 6 1 4-5.5 7-3";
const SLEEP: &str = "M3.5 12h6l-6 7.5h6M12 6h4.5L12 11.5h4.5M18 3h3l-3 3.5h3";
const SESSIONS: &str = "M5 10.5h14v9H5zM7 7.5h10M9 4.5h6";
const FLAG: &str = "M5.5 21V4.5h12l-2.5 4 2.5 4h-12";

fn line_icon(path: &str) -> widget::icon::Handle {
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="{path}" fill="none" stroke="black" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></svg>"#
    );
    let mut handle = widget::icon::from_svg_bytes(svg.into_bytes());
    handle.symbolic = true;
    handle
}

static INBOX_ICON: std::sync::LazyLock<widget::icon::Handle> = std::sync::LazyLock::new(|| line_icon(INBOX));
static EYE_ICON: std::sync::LazyLock<widget::icon::Handle> = std::sync::LazyLock::new(|| line_icon(EYE));
static COMMAND_ICON: std::sync::LazyLock<widget::icon::Handle> = std::sync::LazyLock::new(|| line_icon(COMMAND));
static FILTER_ICON: std::sync::LazyLock<widget::icon::Handle> = std::sync::LazyLock::new(|| line_icon(FILTER));
static LAYERS_ICON: std::sync::LazyLock<widget::icon::Handle> = std::sync::LazyLock::new(|| line_icon(LAYERS));
static WAVE_ICON: std::sync::LazyLock<widget::icon::Handle> = std::sync::LazyLock::new(|| line_icon(WAVE));
static SLEEP_ICON: std::sync::LazyLock<widget::icon::Handle> = std::sync::LazyLock::new(|| line_icon(SLEEP));
static SESSIONS_ICON: std::sync::LazyLock<widget::icon::Handle> = std::sync::LazyLock::new(|| line_icon(SESSIONS));
static FLAG_ICON: std::sync::LazyLock<widget::icon::Handle> = std::sync::LazyLock::new(|| line_icon(FLAG));

pub fn inbox_button<'a>(waiting: usize, open: bool, keys: Option<String>) -> Element<'a, Message> {
    let tip = match waiting {
        0 => "Inbox".to_owned(),
        1 => "Inbox: 1 needs you".to_owned(),
        n => format!("Inbox: {n} need you"),
    };
    let count = (waiting > 0).then(|| {
        widget::container(widget::text::caption(waiting.to_string()).size(11)).padding([0, 5]).class(theme::Container::custom(
            |t: &Theme| {
                let c = t.cosmic();
                widget::container::Style {
                    text_color: Some(c.warning.on.into()),
                    background: Some(Background::Color(c.warning_color().into())),
                    border: Border { radius: c.radius_xl().into(), ..Default::default() },
                    ..Default::default()
                }
            },
        ))
    });
    bar_button(&INBOX_ICON, count.map(Element::from), tip, keys, open, Message::ToggleInbox)
}

pub fn activity_button<'a>(open: bool) -> Element<'a, Message> {
    bar_button(&EYE_ICON, None, "Activity".to_owned(), None, open, Message::ToggleActivity)
}

pub fn palette_button<'a>(open: bool, keys: Option<String>) -> Element<'a, Message> {
    bar_button(&COMMAND_ICON, None, "Command palette".to_owned(), keys, open, Message::TogglePalette)
}

fn bar_button<'a>(
    icon: &widget::icon::Handle,
    extra: Option<Element<'a, Message>>,
    tip: String,
    keys: Option<String>,
    open: bool,
    on_press: Message,
) -> Element<'a, Message> {
    let face = widget::row::with_capacity(2)
        .spacing(4)
        .align_y(Alignment::Center)
        .push(widget::icon(icon.clone()).size(16))
        .push_maybe(extra);
    let button = widget::button::custom(face).padding([7, 10]).class(bar_class(open)).on_press(on_press);
    let tip = match keys {
        Some(keys) => format!("{tip} ({keys})"),
        None => tip,
    };
    widget::tooltip(button, widget::text::body(tip), widget::tooltip::Position::Bottom).into()
}

/// Pill-shaped title-bar icon button that highlights while its target is open.
fn bar_class(open: bool) -> theme::Button {
    let style = move |t: &Theme, fill: f32, ink: f32| {
        let c = t.cosmic();
        let on: Color = c.on_bg_color().into();
        let mut s = widget::button::Style::new();
        s.background = Some(Background::Color(Color { a: fill, ..on }));
        s.border_radius = c.radius_xl().into();
        s.text_color = Some(Color { a: ink, ..on });
        s.icon_color = s.text_color;
        s
    };
    let (rest, ink) = if open { (0.12, 1.0) } else { (0.0, 0.72) };
    theme::Button::Custom {
        active: Box::new(move |focused, t| {
            let mut s = style(t, rest, ink);
            if focused {
                s.outline_width = 2.0;
                s.outline_color = t.cosmic().accent_color().into();
            }
            s
        }),
        disabled: Box::new(move |t| style(t, 0.0, 0.4)),
        hovered: Box::new(move |_, t| style(t, rest + 0.06, 1.0)),
        pressed: Box::new(move |_, t| style(t, rest + 0.1, 1.0)),
    }
}

pub fn switcher<'a>(
    menu: crate::switcher::Menu<'a>,
    filter: &'a str,
    highlight: Option<crate::switcher::Pick>,
) -> Element<'a, Message> {
    use crate::switcher::Pick;
    let lit = |pick: &Pick| highlight.as_ref() == Some(pick);
    let small = |icon: &'static str, tip: String, on: Message| {
        widget::button::icon(widget::icon::from_name(icon).symbolic(true)).extra_small().tooltip(tip).on_press(on)
    };
    let (here, create) = (menu.here, menu.create.clone());
    let mut list = widget::column::with_capacity(menu.groups.len() * 6 + 4).spacing(2);
    for group in menu.groups {
        let config = group.config;
        let name = widget::row::with_capacity(3)
            .spacing(8)
            .align_y(Alignment::Center)
            .push(monogram(config))
            .push(one_line(widget::text::heading(config.label.as_str())).width(Length::Fill))
            .push_maybe(group.badge.map(muted));
        let show = widget::button::custom(name.padding([2, 4]))
            .width(Length::Fill)
            .class(row_class(false))
            .on_press(Message::Pick(Pick::Show { id: config.id.clone() }));
        let new = group.online.then(|| {
            let on = Message::Pick(Pick::Create { id: config.id.clone(), label: None });
            small("list-add-symbolic", format!("New session on {}", config.label), on)
        });
        let head = widget::row::with_capacity(2).spacing(2).align_y(Alignment::Center).push(show).push_maybe(new);
        list = list.push(widget::container(head).padding([6, 4, 2, 4]));
        if group.online && group.sessions.is_empty() {
            list = list.push(widget::container(muted("No sessions")).padding([2, 8, 4, 32]));
        }
        for entry in group.sessions {
            let session = entry.session;
            let pick = Pick::Open { id: config.id.clone(), session: session.id.clone() };
            let line = widget::row::with_capacity(3)
                .spacing(8)
                .align_y(Alignment::Center)
                .push(widget::text::body(if entry.current { "✓" } else { "" }).width(Length::Fixed(16.0)))
                .push(crate::icons::of(&session.program).tile(18.0))
                .push(one_line(widget::text::body(session.label.as_str())).width(Length::Fill))
                .push_maybe(entry.number.map(|n| faint(format!("Ctrl+Shift+{n}"))));
            let class = row_class(group.online && lit(&pick));
            let open = group.online.then(|| Message::Pick(pick));
            list = list.push(widget::button::custom(line.padding([4, 8])).width(Length::Fill).class(class).on_press_maybe(open));
        }
    }
    list = list.push(widget::container(widget::divider::horizontal::default()).padding([6, 0]));
    let action = |icon: &'static str, words: String, keys: Option<&'static str>, pick: Pick| {
        let line = widget::row::with_capacity(3)
            .spacing(8)
            .align_y(Alignment::Center)
            .push(widget::icon::from_name(icon).size(16))
            .push(one_line(widget::text::body(words)).width(Length::Fill))
            .push_maybe(keys.map(faint));
        let class = row_class(lit(&pick));
        widget::button::custom(line.padding([4, 8])).width(Length::Fill).class(class).on_press(Message::Pick(pick))
    };
    if let (Some(here), Some(name)) = (here, create) {
        let words = format!("Create \u{201c}{name}\u{201d} on {}", here.label);
        list = list.push(action("list-add-symbolic", words, None, Pick::Create { id: here.id.clone(), label: Some(name) }));
    }
    if let Some(here) = here {
        let pick = Pick::Create { id: here.id.clone(), label: None };
        list = list.push(action("tab-new-symbolic", "New Session".into(), Some("Ctrl+Shift+N"), pick));
    }
    list = list.push(action("network-server-symbolic", "Add Remote Host…".into(), None, Pick::AddHost));
    let filter = widget::search_input("Filter or create…", filter)
        .id(crate::switcher_filter())
        .on_input(Message::SwitcherFilter)
        .on_submit(|_| Message::SwitcherEnter);
    let body = widget::column::with_capacity(2)
        .spacing(8)
        .push(filter)
        .push(widget::scrollable(list).id(crate::switcher_list()).height(Length::Shrink));
    // Capture clicks on empty space inside the dropdown so the popover stays open.
    widget::mouse_area(
        widget::container(body)
            .padding(8)
            .width(Length::Fixed(380.0))
            .max_height(560.0)
            .class(theme::Container::Dropdown),
    )
    .on_press(Message::FocusSwitcher)
    .into()
}

/// Data for the Activity list popover.
pub struct ActivityView<'a> {
    pub sections: Vec<crate::activity_list::Section<'a>>,
    pub filter: &'a str,
    /// Currently highlighted `(box_id, window_id)` row.
    pub lit: Option<(String, String)>,
    pub coverage: Option<String>,
    /// Maximum list height before scrolling.
    pub room: f32,
    pub options: &'a crate::activity_list::Options,
    /// All boxes paired with connection status when the filter menu is open.
    pub hosts: Option<Vec<(&'a BoxConfig, bool)>>,
}

pub fn activity(view: ActivityView<'_>) -> Element<'_, Message> {
    let menu = view.hosts.is_some();
    let top = match view.hosts {
        Some(hosts) => activity_menu(view.options, hosts),
        None => activity_list(view.sections, view.lit, view.filter, view.options),
    };
    // Layer the filter menu button over a blank leading icon since libcosmic only handles clicks on trailing icons.
    let field = widget::text_input("Filter", view.filter)
        .id(crate::activity_filter())
        .style(theme::TextInput::Search)
        .padding([0, 4])
        .leading_icon(widget::space::horizontal().width(32).height(32).into())
        .on_input(Message::ActivityFilter)
        .on_submit(|_| Message::ActivityEnter);
    let button = widget::button::custom(widget::icon(FILTER_ICON.clone()).size(16))
        .padding(8)
        .class(bar_class(menu))
        .on_press(Message::ActivityMenu);
    let button = widget::tooltip(button, widget::text::body("Filter options"), widget::tooltip::Position::Top);
    let layer = widget::container(button).padding([0, 4]).height(Length::Fill).align_y(Alignment::Center);
    let field = cosmic::iced::widget::Stack::with_children(vec![field.into(), layer.into()]);
    let body = widget::column::with_capacity(3)
        .spacing(8)
        .push(widget::container(top).max_height(view.room))
        .push_maybe(view.coverage.filter(|_| !menu).map(|c| widget::container(muted(c)).padding([0, 8])))
        .push(field);
    // Capture clicks on empty space inside the dropdown so the popover stays open.
    widget::mouse_area(
        widget::container(body).padding(8).width(Length::Fixed(340.0)).class(theme::Container::Dropdown),
    )
    .on_press(Message::FocusActivity)
    .into()
}

fn activity_list<'a>(
    sections: Vec<crate::activity_list::Section<'a>>,
    lit: Option<(String, String)>,
    filter: &str,
    options: &crate::activity_list::Options,
) -> Element<'a, Message> {
    use crate::activity_list::{Group, Grouping};
    let by_session = options.grouping == Grouping::Session;
    let mut list = widget::column::with_capacity(sections.iter().map(|s| s.rows.len() + 1).sum::<usize>() + 1).spacing(2);
    let empty = sections.is_empty();
    for section in sections {
        let color = tone(section.tone, &theme::active());
        let title = widget::text::caption_heading(section.title).class(theme::Text::Color(color));
        list = list.push(widget::container(title).padding([8, 8, 2, 8]));
        for row in section.rows {
            // Match macOS layout: elapsed time beside the session line, with "•••" above it for Working rows.
            let top = widget::row::with_capacity(2)
                .spacing(8)
                .push(one_line(widget::text::body(row.title)).width(Length::Fill))
                .push_maybe((row.group == Group::Working).then(|| faint("•••")));
            // Under session grouping the section heading shows the place, so show the state word here instead.
            let detail = if by_session {
                let color = tone(row.group.tone(), &theme::active());
                one_line(widget::text::caption(row.word).class(theme::Text::Color(color)))
            } else {
                one_line(faint(row.place))
            };
            let bottom =
                widget::row::with_capacity(2).spacing(8).push(detail.width(Length::Fill)).push_maybe(row.age.map(faint));
            let mut text = widget::column::with_capacity(3).spacing(2).push(top).push(bottom);
            // Frame program messages separately from app chrome (Done and Idle rows omit the chip).
            let said = row.message.or((row.group == Group::NeedsYou).then_some(row.word));
            if let Some(said) = said.filter(|_| row.group < Group::Done) {
                let chip = widget::container(one_line(widget::text::caption(said))).padding([2, 6]).class(
                    theme::Container::custom(|t: &Theme| {
                        let c = t.cosmic();
                        widget::container::Style {
                            background: Some(Background::Color(Color { a: 0.08, ..Color::from(c.on_bg_color()) })),
                            border: Border { radius: c.radius_xs().into(), ..Default::default() },
                            ..Default::default()
                        }
                    }),
                );
                text = text.push(widget::container(chip).padding([2, 0, 0, 0]));
            }
            let line = widget::row::with_capacity(2)
                .spacing(10)
                .push(crate::icons::of(row.program).tile(22.0))
                .push(text.width(Length::Fill));
            let lit = lit.as_ref().is_some_and(|(id, window)| row.id == id && row.window == window);
            let open = Message::OpenAgent(row.id.to_owned(), row.session.to_owned(), row.window.to_owned());
            list = list.push(widget::button::custom(line.padding([6, 8])).width(Length::Fill).class(row_class(lit)).on_press(open));
        }
    }
    if empty {
        let empty = if filter.trim().is_empty() { "Nothing needs you." } else { "No matching activity." };
        list = list.push(widget::container(muted(empty)).padding([12, 8]));
    }
    // Cap list height so the filter input at the bottom always stays visible.
    widget::scrollable(list).id(crate::activity_list()).height(Length::Shrink).into()
}

/// Activity filter menu overlaid on the popover: host filter, idle toggle, and grouping.
fn activity_menu<'a>(options: &crate::activity_list::Options, hosts: Vec<(&'a BoxConfig, bool)>) -> Element<'a, Message> {
    use crate::activity_list::{Choice, Grouping, Hosts};
    let item = |icon: &widget::icon::Handle, label: &'static str, ticked: bool, choice: Choice| {
        let line = widget::row::with_capacity(3)
            .spacing(10)
            .align_y(Alignment::Center)
            .push(widget::icon(icon.clone()).size(16))
            .push(one_line(widget::text::body(label)).width(Length::Fill))
            .push(widget::text::body(if ticked { "✓" } else { "" }));
        widget::button::custom(line.padding([6, 8]))
            .width(Length::Fill)
            .class(row_class(false))
            .on_press(Message::ActivityChoose(choice))
    };
    let divider = || widget::container(widget::divider::horizontal::default()).padding([4, 8]);
    let mut menu = widget::column::with_capacity(hosts.len() + 9)
        .spacing(2)
        .push(item(&LAYERS_ICON, "All Hosts", options.hosts == Hosts::All, Choice::AllHosts))
        .push(item(&WAVE_ICON, "Online Hosts", options.hosts == Hosts::Online, Choice::OnlineHosts))
        .push(divider());
    for (config, connected) in hosts {
        let pick = move || Message::ActivityChoose(Choice::Host(config.id.clone()));
        let ticked = options.hosts.covers(&config.id, connected);
        let line = widget::row::with_capacity(4)
            .spacing(10)
            .align_y(Alignment::Center)
            .push(monogram(config))
            .push(one_line(widget::text::body(config.label.as_str())).width(Length::Fill))
            .push_maybe((!connected).then(|| faint("Offline")))
            .push(widget::checkbox(ticked).on_toggle(move |_| pick()));
        menu = menu.push(widget::button::custom(line.padding([4, 8])).width(Length::Fill).class(row_class(false)).on_press(pick()));
    }
    menu = menu
        .push(divider())
        .push(item(&SLEEP_ICON, "Show Idle Processes", options.idle, Choice::Idle))
        .push(divider())
        .push(item(&SESSIONS_ICON, "Group by Session", options.grouping == Grouping::Session, Choice::Grouping(Grouping::Session)))
        .push(item(&FLAG_ICON, "Group by Priority", options.grouping == Grouping::Priority, Choice::Grouping(Grouping::Priority)));
    widget::scrollable(menu).height(Length::Shrink).into()
}

pub struct PaletteView<'a> {
    pub filter: &'a str,
    pub placeholder: &'a str,
    pub heading: Option<(&'a str, Option<&'a str>)>,
    /// Rejection message from the last answer.
    pub problem: Option<&'a str>,
    pub rows: Vec<PaletteRow>,
    pub empty: &'static str,
}

pub struct PaletteRow {
    pub label: String,
    pub below: Option<String>,
    pub hint: Option<String>,
    pub icon: Option<&'static str>,
    pub ticked: Option<bool>,
    pub lit: bool,
    pub on: Message,
}

fn item_icon(name: &str) -> Option<&'static str> {
    Some(match name {
        "document" => "text-x-generic-symbolic",
        "folder" => "folder-symbolic",
        "terminal" => "utilities-terminal-symbolic",
        "code" => "application-x-executable-symbolic",
        "server" => "network-server-symbolic",
        "database" => "drive-harddisk-symbolic",
        "package" => "package-x-generic-symbolic",
        "globe" => "web-browser-symbolic",
        "link" => "insert-link-symbolic",
        "person" => "avatar-default-symbolic",
        "tag" => "bookmark-new-symbolic",
        "clock" => "preferences-system-time-symbolic",
        "star" => "starred-symbolic",
        "gear" => "emblem-system-symbolic",
        "plus" => "list-add-symbolic",
        _ => return None,
    })
}

pub fn palette(view: PaletteView<'_>) -> Element<'_, Message> {
    let mut list = widget::column::with_capacity(view.rows.len().max(1)).spacing(2);
    if view.rows.is_empty() {
        list = list.push(widget::container(muted(view.empty)).padding([4, 8]));
    }
    let icons = view.rows.iter().any(|r| r.icon.and_then(item_icon).is_some());
    for row in view.rows {
        let mut words = widget::column::with_capacity(2).push(one_line(widget::text::body(row.label)));
        if let Some(below) = row.below {
            words = words.push(one_line(faint(below)));
        }
        let mut line = widget::row::with_capacity(4).spacing(8).align_y(Alignment::Center);
        if let Some(ticked) = row.ticked {
            line = line.push(widget::text::body(if ticked { "☑" } else { "☐" }).width(Length::Fixed(16.0)));
        }
        if icons {
            let icon: Element<'_, Message> = match row.icon.and_then(item_icon) {
                Some(name) => widget::icon::from_name(name).size(16).into(),
                None => widget::space::horizontal().width(16).into(),
            };
            line = line.push(icon);
        }
        let line = line.push(words.width(Length::Fill)).push_maybe(row.hint.map(faint));
        let button = widget::button::custom(line.padding([4, 8])).width(Length::Fill).class(row_class(row.lit));
        list = list.push(button.on_press(row.on));
    }
    let filter = widget::search_input(view.placeholder, view.filter)
        .id(crate::palette_filter())
        .on_input(Message::PaletteFilter)
        .on_submit(|_| Message::PaletteEnter);
    let mut body = widget::column::with_capacity(4).spacing(8);
    if let Some((title, action)) = view.heading {
        let asked = action.map(|a| faint(format!("Asked by {a}")));
        let heading = widget::column::with_capacity(2).push(widget::text::heading(title)).push_maybe(asked);
        body = body.push(widget::container(heading).padding([4, 4, 0, 4]));
    }
    let body = body
        .push(filter)
        .push_maybe(view.problem.map(widget::text::caption))
        .push(widget::scrollable(list).id(crate::palette_list()).height(Length::Shrink));
    // Capture clicks on empty space inside the dropdown so the popover stays open.
    widget::mouse_area(
        widget::container(body)
            .padding(8)
            .width(Length::Fixed(460.0))
            .max_height(480.0)
            .class(theme::Container::Dropdown),
    )
    .on_press(Message::FocusPalette)
    .into()
}

pub struct FindBar {
    pub key: (String, String),
    pub id: widget::Id,
    pub text: String,
    pub count: Option<(String, bool)>,
    pub can_step: bool,
    pub width: f32,
}

/// Floating find bar for a pane (captures clicks so they don't reach the terminal).
pub fn find_bar<'a>(bar: FindBar) -> Element<'a, Message> {
    let FindBar { key, id, text, count, can_step, width } = bar;
    let typed = key.clone();
    let field = widget::text_input("Search terminal", text)
        .id(id)
        .leading_icon(widget::icon::from_name("system-search-symbolic").size(14).into())
        .on_input(move |t| Message::FindText(typed.clone(), t))
        .on_focus(Message::FindFocus(key.clone(), true))
        .on_unfocus(Message::FindFocus(key.clone(), false))
        .width(Length::Fill);
    let count = count.map(|(words, none)| {
        let color = if none {
            Color::from(theme::active().cosmic().destructive_color())
        } else {
            Color { a: 0.7, ..Color::from(theme::active().cosmic().on_bg_color()) }
        };
        one_line(widget::text::caption(words).class(theme::Text::Color(color)))
    });
    let button = |icon: &'static str, tip: &'static str, on: Option<Message>| {
        widget::button::icon(widget::icon::from_name(icon).symbolic(true)).extra_small().tooltip(tip).on_press_maybe(on)
    };
    let line = widget::row::with_capacity(6)
        .spacing(4)
        .align_y(Alignment::Center)
        .push(field)
        .push_maybe(count)
        .push(divider())
        .push(button("go-up-symbolic", "Find next · Enter", can_step.then(|| Message::FindStep(Some(key.clone()), true))))
        .push(button(
            "go-down-symbolic",
            "Find previous · Shift+Enter",
            can_step.then(|| Message::FindStep(Some(key.clone()), false)),
        ))
        .push(button("window-close-symbolic", "Close search · Esc", Some(Message::CloseFind(key.clone()))));
    let bar = widget::container(line)
        .padding([0, 4])
        .width(Length::Fixed(width))
        .height(Length::Fixed(crate::find::HEIGHT))
        .align_y(cosmic::iced::alignment::Vertical::Center)
        .class(theme::Container::Dropdown);
    widget::mouse_area(bar).on_press(Message::FocusFind(key)).into()
}

/// What a tab's right-click menu can do. The tab it acts on is the one whose menu opened last.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TabCommand {
    New,
    Rename,
    /// Move to the next (`true`) or previous (`false`) session.
    MoveToSession(bool),
    CopyLink,
    Close,
}

impl widget::menu::Action for TabCommand {
    type Message = Message;
    fn message(&self) -> Message {
        Message::TabCommand(*self)
    }
}

/// Minimum tab width before the tab strip switches to horizontal scrolling.
pub const NARROWEST_TAB: f32 = 96.0;
const TAB_TILE: f32 = 18.0;

pub struct TabItem<'a> {
    pub id: &'a str,
    pub label: &'a str,
    pub active: bool,
    /// Program icons for this tab paired with whether each is rendered in color.
    pub icons: Vec<(&'static crate::icons::Icon, bool)>,
    pub word: Option<(std::borrow::Cow<'static, str>, Tone)>,
    pub bar: Option<(Option<u8>, Tone)>,
}

pub fn tone(tone: Tone, t: &Theme) -> Color {
    let c = t.cosmic();
    match tone {
        Tone::Warning => c.warning_color().into(),
        Tone::Danger => c.destructive_color().into(),
        Tone::Accent => c.accent_color().into(),
        Tone::Muted => Color { a: 0.6, ..Color::from(c.on_bg_color()) },
    }
}

/// 2 px bottom progress bar (reserves 2 px when absent so tab height stays fixed).
fn progress<'a>(bar: Option<(Option<u8>, Tone)>) -> Element<'a, Message> {
    let piece = |width, alpha: Option<f32>| {
        widget::container(widget::space::horizontal()).width(width).height(2).class(theme::Container::custom(move |t: &Theme| {
            let color = match alpha {
                Some(a) => Color { a, ..bar.map_or(Color::TRANSPARENT, |(_, k)| tone(k, t)) },
                None => Color { a: 0.08, ..Color::from(t.cosmic().on_bg_color()) },
            };
            widget::container::Style {
                background: Some(Background::Color(color)),
                border: Border { radius: 1.0.into(), ..Default::default() },
                ..Default::default()
            }
        }))
    };
    match bar {
        None => widget::space::vertical().height(2).into(),
        Some((None, _)) => piece(Length::Fill, Some(0.35)).into(),
        Some((Some(n), _)) if n >= 100 => piece(Length::Fill, Some(1.0)).into(),
        Some((Some(n), _)) => {
            let done = u16::from(n.max(2));
            widget::row![piece(Length::FillPortion(done), Some(1.0)), piece(Length::FillPortion(100 - done), None)].into()
        }
    }
}

/// The tab strip, matching Rex: one tray across the title bar, the open tab a raised pill, the
/// others plain with a hairline between inactive tabs. Each tab has its own right-click menu and
/// closes via middle click or its × without reaching the window menu behind. The × shows on the
/// open tab and the hovered tab, and `new_tab` follows the last tab. `moves` indicates whether the
/// previous and next sessions can accept a tab. Tabs narrow proportionally to fit `room` down to
/// [`NARROWEST_TAB`], then scroll horizontally.
pub fn tabs<'a>(
    tabs: Vec<TabItem<'a>>,
    hovered: Option<&str>,
    new_tab: Option<Message>,
    moves: (bool, bool),
    room: f32,
) -> Element<'a, Message> {
    use widget::menu;
    let natural = |tab: &TabItem| {
        let behind = (crate::icons::stack_width(tab.icons.len(), TAB_TILE) - TAB_TILE).max(0.0);
        let base = if tab.word.is_some() { 250.0 } else { 180.0 };
        base + behind
    };
    let room = room - if new_tab.is_some() { 48.0 } else { 0.0 } - 8.0;
    let wanted: f32 = tabs.iter().map(natural).sum();
    let squeeze = if wanted > room { (room / wanted).max(0.0) } else { 1.0 };
    let mut strip = widget::row::with_capacity(tabs.len() * 2).align_y(Alignment::Center);
    for (i, tab) in tabs.iter().enumerate() {
        let quiet_pair = i > 0 && !tab.active && !tabs[i - 1].active;
        strip = strip.push(if quiet_pair { divider() } else { widget::space::horizontal().width(1).into() });
        // The same room either way, so the label never moves when the × comes and goes.
        let close: Element<'a, Message> = if tab.active || hovered == Some(tab.id) {
            widget::button::icon(widget::icon::from_name("window-close-symbolic").size(12))
                .padding(2)
                .tooltip("Close tab")
                .on_press(Message::AskCloseTab(tab.id.to_owned()))
                .into()
        } else {
            widget::space::horizontal().into()
        };
        let face = widget::row::with_capacity(4)
            .spacing(8)
            .align_y(Alignment::Center)
            .push_maybe((!tab.icons.is_empty()).then(|| crate::icons::stack(&tab.icons, TAB_TILE, tab.active)))
            .push(
                one_line(widget::text::body(tab.label))
                    .width(Length::Fill)
                    .align_y(cosmic::iced::alignment::Vertical::Center),
            )
            .push_maybe(tab.word.clone().map(|(word, k)| {
                widget::text::caption(word).class(theme::Text::Color(tone(k, &theme::active())))
            }))
            .push(widget::container(close).center_x(Length::Fixed(20.0)));
        let button = widget::button::custom(widget::column![face, progress(tab.bar)].spacing(0))
            .padding([5, 4, 3, 6])
            .width(Length::Fixed((natural(tab) * squeeze).max(NARROWEST_TAB).floor()))
            .class(tab_class(tab.active))
            .on_press(Message::Tab(tab.id.to_owned()));
        let step = |can: bool, label, command| {
            if can { menu::Item::Button(label, None, command) } else { menu::Item::ButtonDisabled(label, None, command) }
        };
        let items = menu::items(
            &std::collections::HashMap::new(),
            vec![
                menu::Item::Button("New tab", None, TabCommand::New),
                menu::Item::Button("Rename…", None, TabCommand::Rename),
                menu::Item::Divider,
                step(moves.0, "Move to previous session", TabCommand::MoveToSession(false)),
                step(moves.1, "Move to next session", TabCommand::MoveToSession(true)),
                menu::Item::Divider,
                menu::Item::Button("Copy tab link", None, TabCommand::CopyLink),
                menu::Item::Divider,
                menu::Item::Button("Close tab", None, TabCommand::Close),
            ],
        );
        let watched = widget::mouse_area(button)
            .on_enter(Message::HoverTab(tab.id.to_owned()))
            .on_exit(Message::LeaveTab(tab.id.to_owned()));
        let claimed = crate::claim::claim(watched, Some(Message::AskCloseTab(tab.id.to_owned())));
        strip = strip.push(
            widget::context_menu(claimed, Some(items))
                .on_open(Message::TabMenu(tab.id.to_owned()))
                .on_surface_action(Message::Surface),
        );
    }
    if let Some(on_press) = new_tab {
        strip = strip.push(widget::space::horizontal().width(4)).push(
            widget::button::icon(widget::icon::from_name("list-add-symbolic"))
                .padding(6)
                .tooltip("New tab")
                .on_press(on_press),
        );
    }
    let overflows = tabs.len() as f32 * NARROWEST_TAB > room;
    let strip: Element<'a, Message> = if overflows {
        use cosmic::iced::widget::scrollable::{Direction, Scrollbar};
        let bar = Scrollbar::new().width(2).scroller_width(2);
        widget::scrollable(strip).direction(Direction::Horizontal(bar)).width(Length::Fixed(room.max(NARROWEST_TAB))).into()
    } else {
        strip.into()
    };
    widget::container(strip)
        .padding(3)
        .class(theme::Container::custom(|t: &Theme| {
            let c = t.cosmic();
            let on: Color = c.on_bg_color().into();
            widget::container::Style {
                background: Some(Background::Color(Color { a: 0.05, ..on })),
                border: Border { radius: c.radius_xl().into(), ..Default::default() },
                ..Default::default()
            }
        }))
        .into()
}

/// Floating toast pill in the top-right corner styled with the theme's popup colors.
pub fn toast(note: &str) -> Element<'_, Message> {
    let pill = widget::container(widget::text::body(note)).padding([6, 14]).class(theme::Container::custom(|t: &Theme| {
        let c = t.cosmic();
        widget::container::Style {
            text_color: Some(c.on_bg_component_color().into()),
            background: Some(Background::Color(c.bg_component_color().into())),
            border: Border { color: c.bg_component_divider().into(), width: 1.0, radius: c.radius_xl().into() },
            ..Default::default()
        }
    }));
    widget::container(pill).align_right(Length::Fill).padding([8, 16, 0, 0]).into()
}

fn divider<'a>() -> Element<'a, Message> {
    widget::container(widget::space::vertical().height(16))
        .width(1)
        .class(theme::Container::custom(|t: &Theme| widget::container::Style {
            background: Some(Background::Color(Color { a: 0.15, ..Color::from(t.cosmic().on_bg_color()) })),
            ..Default::default()
        }))
        .into()
}

fn tab_class(active: bool) -> theme::Button {
    let style = move |t: &Theme, fill: f32, text: f32| {
        let c = t.cosmic();
        let on: Color = c.on_bg_color().into();
        let mut s = widget::button::Style::new();
        s.background = Some(Background::Color(Color { a: fill, ..on }));
        s.border_radius = c.radius_xl().into();
        if active {
            s.border_width = 1.0;
            s.border_color = Color { a: 0.14, ..on };
        }
        s.text_color = Some(Color { a: text, ..on });
        s
    };
    let (rest, text) = if active { (0.12, 1.0) } else { (0.0, 0.65) };
    theme::Button::Custom {
        active: Box::new(move |_, t| style(t, rest, text)),
        disabled: Box::new(move |t| style(t, rest, 0.5)),
        hovered: Box::new(move |_, t| style(t, rest + 0.06, 1.0)),
        pressed: Box::new(move |_, t| style(t, rest + 0.1, 1.0)),
    }
}

type Text<'a> = widget::Text<'a, Theme>;

pub fn one_line(text: Text<'_>) -> Text<'_> {
    use cosmic::iced::advanced::text::{Ellipsize, EllipsizeHeightLimit, Wrapping};
    text.wrapping(Wrapping::None).ellipsize(Ellipsize::End(EllipsizeHeightLimit::Lines(1)))
}

fn faint<'a>(text: impl Into<std::borrow::Cow<'a, str>> + 'a) -> Text<'a> {
    let c = Color { a: 0.7, ..Color::from(theme::active().cosmic().on_bg_color()) };
    widget::text::caption(text).class(theme::Text::Color(c))
}

/// The short fact at a row's edge: progress while working, how long otherwise.
fn edge(a: &Agent) -> String {
    match (a.state, a.progress, a.since) {
        (AgentState::Idle, ..) => String::new(),
        (AgentState::Working, Some(p), _) => format!("{p}%"),
        (_, _, Some(since)) => elapsed(since.elapsed()),
        _ => String::new(),
    }
}

pub fn elapsed(d: std::time::Duration) -> String {
    match d.as_secs() {
        0..60 => "now".into(),
        s @ 60..3600 => format!("{} min", s / 60),
        s @ 3600..86400 => format!("{} h", s / 3600),
        s => format!("{} d", s / 86400),
    }
}

/// What a session's right-click menu can do. It acts on the session whose menu opened last.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SessionCommand {
    Open,
    Rename,
    MoveUp,
    MoveDown,
    CopyLink,
    Close,
}

impl widget::menu::Action for SessionCommand {
    type Message = Message;
    fn message(&self) -> Message {
        Message::SessionCommand(*self)
    }
}

/// Context menu for a session at `index` of `count`. Pass `open = false` for the active session.
fn session_menu(index: usize, count: usize, open: bool) -> Vec<widget::menu::Tree<Message>> {
    use widget::menu::Item;
    let step = |can: bool, label, command| {
        if can { Item::Button(label, None, command) } else { Item::ButtonDisabled(label, None, command) }
    };
    widget::menu::items(
        &std::collections::HashMap::new(),
        open.then_some(Item::Button("Open", None, SessionCommand::Open))
            .into_iter()
            .chain([
                Item::Button("Rename…", None, SessionCommand::Rename),
                Item::Divider,
                step(index > 0, "Move up", SessionCommand::MoveUp),
                step(index + 1 < count, "Move down", SessionCommand::MoveDown),
                Item::Divider,
                Item::Button("Copy session link", None, SessionCommand::CopyLink),
                Item::Divider,
                Item::Button("Close session", None, SessionCommand::Close),
            ])
            .collect(),
    )
}

pub struct BoxRow<'a> {
    pub config: &'a BoxConfig,
    /// None while this box is disconnected by choice.
    pub now: Option<&'a Snapshot>,
}

impl<'a> BoxRow<'a> {
    pub fn badge(&self) -> Option<&'a str> {
        match self.now {
            None => Some("⦸ Disconnected"),
            Some(s) if !s.connected => Some(s.problem.as_ref().map_or("◌ Not connected", |p| p.badge())),
            Some(_) => None,
        }
    }
}

pub fn sidebar<'a>(rows: Vec<BoxRow<'a>>, current: Option<&str>) -> Element<'a, Message> {
    let mut list = widget::column::with_capacity(rows.len() * 4).spacing(2);
    for row in rows {
        let id = &row.config.id;
        let online = row.now.is_some_and(|s| s.connected);
        let mut head = widget::row::with_capacity(4)
            .spacing(8)
            .align_y(Alignment::Center)
            .push(monogram(row.config))
            .push(widget::text::heading(row.config.label.as_str()).width(Length::Fill));
        if let Some(badge) = row.badge() {
            head = head.push(muted(badge));
        }
        let edit = widget::button::icon(widget::icon::from_name("edit-symbolic").symbolic(true))
            .extra_small()
            .tooltip("Edit name or address")
            .on_press(Message::EditBox(id.clone()));
        let key = row.config.is_ssh().then(|| {
            widget::button::icon(widget::icon::from_name("dialog-password-symbolic").symbolic(true))
                .extra_small()
                .tooltip("SSH key")
                .on_press(Message::KeySheet(id.clone()))
        });
        let new = online.then(|| {
            widget::button::icon(widget::icon::from_name("list-add-symbolic").symbolic(true))
                .extra_small()
                .tooltip("New session")
                .on_press(Message::NewSession(id.clone()))
        });
        list = list.push(
            widget::row::with_capacity(4)
                .spacing(2)
                .align_y(Alignment::Center)
                .push(
                    widget::button::custom(head.padding([4, 4]))
                        .width(Length::Fill)
                        .class(row_class(false))
                        .on_press(Message::SelectBox(id.clone())),
                )
                .push_maybe(new)
                .push_maybe(key)
                .push(edit),
        );
        let Some(now) = row.now else { continue };
        if !online && !now.status.is_empty() {
            list = list.push(widget::container(muted(now.status.as_str())).padding([0, 8, 4, 40]));
        }
        let count = now.sessions.len();
        let mut sessions = Vec::with_capacity(count);
        for (i, s) in now.sessions.iter().enumerate() {
            let selected = online
                && current == Some(id.as_str())
                && now.session.as_deref() == Some(s.id.as_str());
            // The agent that most needs a look speaks for its session.
            let top = now.agents.iter().find(|a| a.session == s.id);
            let news = top.map_or_else(String::new, edge);
            let name = widget::row::with_capacity(2)
                .spacing(8)
                .push(one_line(widget::text::body(s.label.as_str())).width(Length::Fill))
                .push(muted(news));
            let says = match top {
                Some(a) => match &a.message {
                    Some(m) if a.state != AgentState::Idle => format!("{}: {m}", word(a)),
                    _ => word(a).to_owned(),
                },
                None => s.about.clone(),
            };
            let lines = widget::column::with_capacity(2)
                .push(name)
                .push(one_line(faint(says)).width(Length::Fill));
            let line = widget::row::with_capacity(3)
                .spacing(8)
                .align_y(Alignment::Center)
                .push(status(s.state))
                .push(crate::icons::of(&s.program).tile(18.0))
                .push(lines.width(Length::Fill));
            // Sessions of an unreachable box are what was last seen, and can't be opened or changed.
            let button = widget::button::custom(line.padding([2, 2, 2, 6]))
                .width(Length::Fill)
                .class(row_class(selected))
                .on_press_maybe(online.then(|| Message::OpenSession(id.clone(), s.id.clone())));
            sessions.push(if online {
                widget::context_menu(button, Some(session_menu(i, count, true)))
                    .on_open(Message::SessionMenu(id.clone(), s.id.clone()))
                    .on_surface_action(Message::Surface)
                    .into()
            } else {
                button.into()
            });
        }
        let on_move = (online && count > 1).then(|| {
            let (id, order): (String, Vec<String>) =
                (id.clone(), now.sessions.iter().map(|s| s.id.clone()).collect());
            move |row: usize, slot: usize| Message::MoveSession { id: id.clone(), session: order[row].clone(), slot }
        });
        list = list.push(crate::reorder::reorder(sessions, on_move));
        if online && now.sessions.is_empty() {
            list = list.push(widget::container(muted("No sessions")).padding([2, 8, 6, 40]));
        }
        list = list.push(widget::space::vertical().height(8));
    }
    let panel = widget::column::with_capacity(2)
        .push(widget::scrollable(list).height(Length::Fill))
        .push(
            widget::button::custom(
                widget::row::with_capacity(2)
                    .spacing(8)
                    .align_y(Alignment::Center)
                    .push(widget::icon::from_name("list-add-symbolic").size(16))
                    .push(widget::text::body("Add Remote Host…"))
                    .padding([4, 4]),
            )
            .width(Length::Fill)
            .class(row_class(false))
            .on_press(Message::AddBox),
        );
    widget::container(panel)
        .padding(12)
        .width(Length::Fixed(280.0))
        .height(Length::Fill)
        .class(theme::Container::custom(|t: &Theme| {
            let c = t.cosmic();
            widget::container::Style {
                // On the window itself, as in Rex: the panes are the raised surfaces.
                text_color: Some(c.on_bg_color().into()),
                ..Default::default()
            }
        }))
        .into()
}

/// One queue across every box. A waiting row opens its answer sheet; others go to the pane.
pub fn inbox<'a>(items: Vec<(&'a BoxConfig, &'a Snapshot, &'a Agent)>) -> Element<'a, Message> {
    let mut list = widget::column::with_capacity(items.len() + 4).spacing(8);
    let mut shown = false;
    for (title, state) in [
        ("Needs you", AgentState::Blocked),
        ("Failed", AgentState::Error),
        ("Finished", AgentState::Done),
        ("Working", AgentState::Working),
    ] {
        let mut group = items.iter().filter(|(_, _, a)| a.state == state).peekable();
        if group.peek().is_none() {
            continue;
        }
        shown = true;
        list = list.push(widget::text::caption_heading(title));
        for (config, now, a) in group {
            let head = widget::row::with_capacity(4)
                .spacing(8)
                .align_y(Alignment::Center)
                .push(status(a.state))
                .push(crate::icons::of(&a.program).glyph(15.0, false, false))
                .push(widget::text::heading(word(a)).width(Length::Fill))
                .push(muted(if now.connected { edge(a) } else { "Last seen".to_owned() }));
            let place = widget::row::with_capacity(2)
                .spacing(8)
                .align_y(Alignment::Center)
                .push(monogram(config))
                .push(widget::text::caption(a.place.as_str()));
            let mut card = widget::column::with_capacity(4).spacing(6).push(head).push(place);
            if let Some(message) = &a.message {
                // The program's words, never on a line with ours.
                card = card.push(
                    widget::container(widget::text::monotext(message.as_str()).size(13))
                        .padding([4, 8])
                        .width(Length::Fill)
                        .class(theme::Container::custom(|t: &Theme| {
                            let c = t.cosmic();
                            widget::container::Style {
                                background: Some(Background::Color(c.bg_color().into())),
                                border: Border { radius: c.radius_xs().into(), ..Default::default() },
                                ..Default::default()
                            }
                        })),
                );
            }
            // Why it shows here: programs report their own state; nothing is read off the screen.
            let heard = if a.live { "reported while connected" } else { "read back on connecting" };
            card = card.push(muted(format!("{} says so itself · {heard}", a.app)));
            list = list.push(
                widget::button::custom(card.padding(12).width(Length::Fill))
                    .width(Length::Fill)
                    .class(card_class())
                    .on_press_maybe(now.connected.then(|| {
                        if a.state == AgentState::Blocked {
                            Message::Ask(config.id.clone(), Box::new((*a).clone()))
                        } else {
                            Message::OpenAgent(config.id.clone(), a.session.clone(), a.window.clone())
                        }
                    })),
            );
        }
    }
    if shown { list.into() } else { widget::text::body("Nothing needs you.").into() }
}

/// A program's words, framed, never on a line with ours.
fn quoted<'a>(lines: impl Iterator<Item = &'a str>, size: f32) -> Element<'a, Message> {
    let column = lines.fold(widget::column::with_capacity(4), |c, line| {
        // An empty line still takes its height.
        let line = if line.is_empty() { " " } else { line };
        c.push(
            widget::text::monotext(line)
                .size(size)
                .wrapping(cosmic::iced::advanced::text::Wrapping::None),
        )
    });
    widget::container(column)
        .padding([8, 12])
        .width(Length::Fill)
        .clip(true)
        .class(theme::Container::custom(|t: &Theme| {
            let c = t.cosmic();
            widget::container::Style {
                background: Some(Background::Color(c.bg_color().into())),
                text_color: Some(c.on_bg_color().into()),
                border: Border { radius: c.radius_s().into(), ..Default::default() },
                ..Default::default()
            }
        }))
        .into()
}

/// What an answer sheet shows about the question, and what can still be done with it.
pub struct Sheet<'a> {
    pub config: &'a BoxConfig,
    pub agent: &'a Agent,
    pub question: Option<Result<&'a rex_backend::Question, &'a str>>,
    pub reply: &'a str,
    pub outcome: Option<&'a str>,
    /// Controls are on: the question is loaded, nothing is in flight, and it has been readable
    /// for long enough that a key meant for something else can't land here.
    pub armed: bool,
}

pub fn answer<'a>(s: Sheet<'a>) -> Element<'a, Message> {
    let title = match s.agent.waiting_for {
        Some(WaitingFor::Permission) => "Approval request",
        Some(WaitingFor::Question) => "Question",
        Some(WaitingFor::Auth) => "Sign-in request",
        None => "Waiting for input",
    };
    let mut body = widget::column::with_capacity(8).spacing(12).push(
        widget::row::with_capacity(2)
            .spacing(8)
            .align_y(Alignment::Center)
            .push(monogram(s.config))
            .push(widget::text::body(format!("{} › {}", s.config.label, s.agent.place))),
    );
    let sign_in = s.agent.waiting_for == Some(WaitingFor::Auth);
    match s.question {
        None => body = body.push(muted("Reading the question…")),
        Some(Err(e)) => body = body.push(widget::text::body(e)),
        Some(Ok(q)) => {
            body = body.push(muted(format!("The program reports itself as {}", q.app)));
            if let Some(m) = &q.message {
                body = body
                    .push(widget::text::caption_heading("The program says"))
                    .push(quoted(std::iter::once(m.as_str()), 13.0));
            }
            body = body
                .push(widget::text::caption_heading("End of its screen"))
                .push(quoted(q.screen.iter().map(String::as_str), 12.0));
            if sign_in {
                body = body.push(widget::text::body("Sign-in is answered in the terminal."));
            } else if s.outcome.is_none() {
                let mut keys = widget::row::with_capacity(8)
                    .spacing(8)
                    .align_y(Alignment::Center)
                    .push(widget::text::caption("Send key"));
                for k in rex_backend::AnswerKey::ALL {
                    keys = keys.push(
                        widget::button::standard(k.label())
                            .on_press_maybe(s.armed.then_some(Message::AnswerKey(k))),
                    );
                }
                let mut line = widget::text_input("Type a reply, then Enter", s.reply);
                if s.armed {
                    line = line.on_input(Message::AnswerDraft).on_submit(|_| Message::AnswerLine);
                }
                body = body.push(keys).push(line).push(muted(format!(
                    "Goes to {}. Sent once, and only if the question is still this one.",
                    s.config.label
                )));
            }
        }
    }
    if let Some(outcome) = s.outcome {
        body = body.push(widget::text::heading(outcome));
    }
    widget::dialog()
        .title(title)
        .control(body)
        .primary_action(widget::button::suggested("Open terminal").on_press(Message::OpenAsked))
        .secondary_action(
            widget::button::standard(if s.outcome.is_some() { "Close" } else { "Cancel" })
                .on_press(Message::CancelDialog),
        )
        .width(620)
        .into()
}

/// What a pane's right-click menu can do. It acts on the pane the right button went down on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PaneCommand {
    Copy,
    Paste,
    SelectAll,
    Clear,
    SplitRight,
    SplitDown,
    Zoom,
    ClosePane,
    CloseTab,
}

impl widget::menu::Action for PaneCommand {
    type Message = Message;
    fn message(&self) -> Message {
        Message::PaneCommand(*self)
    }
}

/// What the pane a menu is for allows.
pub struct PaneMenu {
    pub selected: bool,
    pub live: bool,
    pub zoomed: bool,
    pub can_zoom: bool,
    /// It is not the session's only pane.
    pub can_close: bool,
}

/// The pane menu, as most Linux terminals have it. Copy needs a selection; what reaches the
/// program or the server needs a live pane.
pub fn pane_menu(p: PaneMenu) -> Vec<widget::menu::Tree<Message>> {
    let PaneMenu { selected, live, zoomed, can_zoom, can_close } = p;
    use widget::menu::{Item, KeyBind, key_bind::Modifier};
    let when = |can: bool, label, command| {
        if can { Item::Button(label, None, command) } else { Item::ButtonDisabled(label, None, command) }
    };
    let keys = |key: &str| KeyBind {
        modifiers: vec![Modifier::Ctrl, Modifier::Shift],
        key: cosmic::iced::keyboard::Key::Character(key.into()),
    };
    let binds = std::collections::HashMap::from([
        (keys("c"), PaneCommand::Copy),
        (keys("v"), PaneCommand::Paste),
        (keys("d"), PaneCommand::SplitRight),
        (keys("e"), PaneCommand::SplitDown),
        (keys("w"), PaneCommand::ClosePane),
    ]);
    widget::menu::items(
        &binds,
        vec![
            when(selected, "Copy", PaneCommand::Copy),
            when(live, "Paste", PaneCommand::Paste),
            Item::Button("Select all", None, PaneCommand::SelectAll),
            when(live, "Clear", PaneCommand::Clear),
            Item::Divider,
            Item::Button("Split right", None, PaneCommand::SplitRight),
            Item::Button("Split down", None, PaneCommand::SplitDown),
            when(can_zoom, if zoomed { "Restore" } else { "Zoom" }, PaneCommand::Zoom),
            Item::Divider,
            when(can_close, "Close pane", PaneCommand::ClosePane),
            Item::Button("Close tab", None, PaneCommand::CloseTab),
        ],
    )
}

/// The title bar's View menu: the terminal font, as Rex's own clients have it, and how much
/// contrast text is kept at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ViewCommand {
    Bigger,
    Smaller,
    Reset,
    Contrast(crate::contrast::Contrast),
    Toolbar(Toolbar),
    Page(crate::pages::Page),
}

/// Where boxes and sessions appear: title-bar menu (Above) or left sidebar (Left).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Toolbar {
    #[default]
    Above,
    Left,
}

impl Toolbar {
    pub const ALL: [Self; 2] = [Self::Above, Self::Left];
    pub const LABELS: [&'static str; 2] = [Self::Above.label(), Self::Left.label()];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Above => "Above",
            Self::Left => "Left (sidebar)",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Above => "above",
            Self::Left => "left",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.key() == key)
    }
}

impl widget::menu::Action for ViewCommand {
    type Message = Message;
    fn message(&self) -> Message {
        Message::View(*self)
    }
}

/// What the View menu can do from the size shown now.
pub struct ViewMenu {
    pub bigger: bool,
    pub smaller: bool,
    /// True when zoomed away from the saved default size.
    pub reset: bool,
}

pub fn view_menu<'a>(v: ViewMenu) -> Element<'a, Message> {
    use widget::menu::{Item, KeyBind, Tree, key_bind::Modifier};
    let when = |can: bool, label, command| {
        if can { Item::Button(label, None, command) } else { Item::ButtonDisabled(label, None, command) }
    };
    let ctrl = |key: &str| KeyBind {
        modifiers: vec![Modifier::Ctrl],
        key: cosmic::iced::keyboard::Key::Character(key.into()),
    };
    let binds = std::collections::HashMap::from([
        (ctrl("0"), ViewCommand::Reset),
        (ctrl("="), ViewCommand::Bigger),
        (ctrl("-"), ViewCommand::Smaller),
    ]);
    let items = widget::menu::items(
        &binds,
        [
            when(v.bigger, "Larger text", ViewCommand::Bigger),
            when(v.reset, "Default text size", ViewCommand::Reset),
            when(v.smaller, "Smaller text", ViewCommand::Smaller),
            Item::Divider,
        ]
        .into_iter()
        .chain(crate::pages::Page::SETTINGS.map(|p| Item::Button(p.menu_label(), None, ViewCommand::Page(p))))
        .collect(),
    );
    widget::menu::bar(vec![Tree::with_children(
        widget::RcElementWrapper::new(Element::from(widget::menu::root("View"))),
        items,
    )])
    .item_height(widget::menu::ItemHeight::Dynamic(40))
    .item_width(widget::menu::ItemWidth::Uniform(260))
    .spacing(4.0)
    .into()
}

/// The add-box form's list of tailnet machines. Choosing one fills the address with plain SSH to
/// it over the tailnet; one already in the list can't be chosen again.
pub fn tailnet<'a>(
    found: Option<&'a Result<Vec<TailnetMachine>, String>>,
    address: &str,
    taken: &[&str],
) -> Element<'a, Message> {
    let list = widget::column::with_capacity(8)
        .spacing(4)
        .push(widget::text::caption_heading("On your tailnet"));
    let machines = match found {
        None => return list.push(muted("Asking Tailscale…")).into(),
        Some(Err(why)) => return list.push(muted(why.as_str())).into(),
        Some(Ok(machines)) => machines,
    };
    let mut rows = widget::column::with_capacity(machines.len()).spacing(2);
    for m in machines {
        let added = taken.contains(&m.endpoint.as_str());
        let mut about: Vec<&str> = Vec::with_capacity(3);
        if !m.os.is_empty() {
            about.push(&m.os);
        }
        about.push(if added { "added" } else if m.online { "online" } else { "offline" });
        if m.tailscale_ssh {
            about.push("Tailscale SSH answers port 22 here");
        }
        let lines = widget::column::with_capacity(2)
            .push(one_line(widget::text::body(m.name.as_str())))
            .push(one_line(faint(about.join(" · "))));
        rows = rows.push(
            widget::button::custom(lines.padding([2, 6]))
                .width(Length::Fill)
                .class(row_class(address.trim() == m.endpoint))
                .on_press_maybe((!added).then(|| Message::PickMachine(m.endpoint.clone()))),
        );
    }
    list.push(widget::container(widget::scrollable(rows)).max_height(220.0)).into()
}
