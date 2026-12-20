//! The sidebar of the Left and Hybrid layouts: each host, its sessions, and in Left each
//! session's tabs under it (Rex's sidebar). Rows show their extra buttons while the pointer is on them.
use crate::{
    Message,
    activity::Tone,
    pages::Page,
    prefs::{Act, Stop},
    ui::{self, BoxRow, TabItem},
};
use cosmic::{
    Element, Theme,
    iced::{Alignment, Length},
    theme, widget,
};
use rex_backend::{BoxConfig, HostIcon, Session};
use serde::{Deserialize, Serialize};
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
};

/// A tab anywhere: its box, session, and window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TabRef {
    pub id: String,
    pub session: String,
    pub window: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Hover {
    Host(String),
    Session(String, String),
    Tab(TabRef),
}

impl Hover {
    pub fn host(hover: Option<&Self>, id: &str) -> bool {
        matches!(hover, Some(Self::Host(h)) if h == id)
    }
    pub fn session(hover: Option<&Self>, id: &str, session: &str) -> bool {
        matches!(hover, Some(Self::Session(h, s)) if h == id && s == session)
    }
    pub fn tab(hover: Option<&Self>, t: &TabRef) -> bool {
        matches!(hover, Some(Self::Tab(x)) if x == t)
    }
}

/// Hosts and sessions folded in the sidebar (persisted).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Folded {
    hosts: BTreeSet<String>,
    sessions: BTreeMap<String, BTreeSet<String>>,
}

impl Folded {
    /// The most folds kept of each kind, so a saved file stays small.
    const MOST: usize = 256;

    pub fn host(&self, id: &str) -> bool {
        self.hosts.contains(id)
    }

    pub fn session(&self, id: &str, session: &str) -> bool {
        self.sessions.get(id).is_some_and(|s| s.contains(session))
    }

    pub fn toggle_host(&mut self, id: &str) {
        if !self.hosts.remove(id) && self.hosts.len() < Self::MOST {
            self.hosts.insert(id.to_owned());
        }
    }

    pub fn toggle_session(&mut self, id: &str, session: &str) {
        let folded = self.sessions.entry(id.to_owned()).or_default();
        if !folded.remove(session) && folded.len() < Self::MOST {
            folded.insert(session.to_owned());
        }
        if folded.is_empty() {
            self.sessions.remove(id);
        }
    }

    /// Forget folded sessions of box `id` that it no longer lists. True if any were forgotten.
    pub fn keep(&mut self, id: &str, listed: &[&str]) -> bool {
        let Some(folded) = self.sessions.get_mut(id) else { return false };
        let before = folded.len();
        folded.retain(|s| listed.contains(&s.as_str()));
        let changed = folded.len() != before;
        if folded.is_empty() {
            self.sessions.remove(id);
        }
        changed
    }

    /// Forget a box that is no longer saved. True if it had folds.
    pub fn forget(&mut self, id: &str) -> bool {
        let host = self.hosts.remove(id);
        self.sessions.remove(id).is_some() || host
    }

    /// Bound what a saved file can hold.
    pub fn normalize(self) -> Self {
        let most = Self::MOST;
        let sessions = self.sessions.into_iter().take(most).map(|(id, s)| (id, s.into_iter().take(most).collect()));
        Self {
            hosts: self.hosts.into_iter().take(most).collect(),
            sessions: sessions.filter(|(_, s): &(String, BTreeSet<String>)| !s.is_empty()).collect(),
        }
    }
}

/// One session and its tabs.
pub struct SessionRow<'a> {
    pub session: &'a Session,
    /// `None` until its tabs have been read, and always in Hybrid, which only counts them.
    pub tabs: Option<Vec<TabItem<'a>>>,
    /// How many tabs it has, once read (0 until then).
    pub count: usize,
    /// The most pressing word one of its tabs would show, said while they are out of sight.
    pub word: Option<(Cow<'static, str>, Tone)>,
    /// Whether its tabs can move to the session before it and the one after it.
    pub moves: (bool, bool),
}

pub struct HostRow<'a> {
    pub row: BoxRow<'a>,
    pub sessions: Vec<SessionRow<'a>>,
    /// The most pressing word on any of its tabs, said while it is folded.
    pub word: Option<(Cow<'static, str>, Tone)>,
}

pub struct View<'a> {
    pub hosts: Vec<HostRow<'a>>,
    /// Each session's tabs listed under its label (Left), or each session one row (Hybrid).
    pub tabs_listed: bool,
    pub current: Option<&'a str>,
    pub hover: Option<&'a Hover>,
    pub folded: &'a Folded,
}

/// What a host's right-click menu can do. It acts on the host whose menu opened last.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HostAct {
    Settings,
    NewSession,
    Connect,
    Disconnect,
    Remove,
}

impl widget::menu::Action for HostAct {
    type Message = Message;
    fn message(&self) -> Message {
        Message::HostAct(*self)
    }
}

/// COSMIC's symbolic icon for a host icon.
pub fn icon_name(icon: HostIcon) -> &'static str {
    match icon {
        HostIcon::Desktop | HostIcon::Auto => "computer-symbolic",
        HostIcon::Laptop => "laptop-symbolic",
        HostIcon::Server => "network-server-symbolic",
        HostIcon::Display => "video-display-symbolic",
        HostIcon::Tablet => "tablet-symbolic",
    }
}

/// Where each row's icon or text starts inside its fill, so hosts, sessions and tabs line up.
const INSET: u16 = 8;

/// A host's icon, in the text color as in Rex.
fn host_icon<'a>(icon: HostIcon, size: u16) -> Element<'a, Message> {
    widget::icon::from_name(icon_name(icon))
        .size(size)
        .icon()
        .class(theme::Svg::custom(|t: &Theme| widget::svg::Style { color: Some(t.cosmic().on_bg_color().into()) }))
        .into()
}

pub fn sidebar(view: View<'_>) -> Element<'_, Message> {
    let View { hosts, tabs_listed, current, hover, folded } = view;
    let total: usize = hosts.iter().filter_map(|h| h.row.now).map(|n| n.sessions.len()).sum();
    let mut list = widget::column::with_capacity(hosts.len() * 4);
    for host in hosts {
        let id = host.row.config.id.as_str();
        let folded_host = folded.host(id);
        list = list.push(header(&host, folded_host, Hover::host(hover, id)));
        let Some(now) = host.row.now else { continue };
        let online = now.connected;
        if !online && !now.status.is_empty() {
            list = list.push(widget::container(ui::muted(now.status.as_str())).padding([0, INSET, 4, INSET]));
        }
        if !folded_host {
            let shown = (current == Some(id)).then_some(now.session.as_deref()).flatten();
            let rows = sessions(host.row.config, now, host.sessions, tabs_listed, shown, hover, folded);
            list = list.push(rows);
            if online && now.sessions.is_empty() {
                list = list.push(widget::container(ui::muted("No sessions")).padding([2, INSET, 6, INSET]));
            }
        }
        // More room between hosts than between sessions.
        list = list.push(widget::space::vertical().height(8));
    }
    let big_tool = |icon: &'static str, tip: &'static str, on: Message| {
        widget::button::icon(widget::icon::from_name(icon).symbolic(true)).tooltip(tip).on_press(on)
    };
    let count = match total {
        1 => "1 session".to_owned(),
        n => format!("{n} sessions"),
    };
    let footer = widget::row::with_capacity(3)
        .spacing(2)
        .align_y(Alignment::Center)
        .push(widget::container(ui::muted(count)).width(Length::Fill).padding([0, 0, 0, 6]))
        .push(big_tool("list-add-symbolic", "Add Remote Host…", Message::AddBox))
        .push(big_tool("network-server-symbolic", "Hosts", Message::Settings(Act::Open(Some(Stop::Page(Page::Hosts))))));
    let panel = widget::column::with_capacity(3)
        .push(widget::scrollable(list).height(Length::Fill))
        .push(rule(Length::Fill, Length::Fixed(1.0)))
        .push(widget::container(footer).padding([6, 0, 0, 0]));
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

/// A subtle 1 px line: `width` by `height`.
pub(crate) fn rule<'a>(width: Length, height: Length) -> Element<'a, Message> {
    widget::container(widget::space::horizontal()).width(width).height(height).class(ui::well(0.1, cosmic::cosmic_theme::Theme::radius_0)).into()
}

/// A small icon button for a row's tools.
fn tool<'a>(icon: &'static str, tip: &'static str, on: Message) -> Element<'a, Message> {
    // 24 px, to fit a session label's row: COSMIC's smallest icon button is 32.
    widget::button::icon(widget::icon::from_name(icon).symbolic(true)).extra_small().padding(4).tooltip(tip).on_press(on).into()
}

/// Fold or unfold a host's row (`host`) or a session's.
fn fold_tool<'a>(folded: bool, host: bool, on: Message) -> Element<'a, Message> {
    let (icon, tip) = match (folded, host) {
        (true, true) => ("pan-end-symbolic", "Expand host"),
        (true, false) => ("pan-end-symbolic", "Expand session"),
        (false, true) => ("pan-down-symbolic", "Collapse host"),
        (false, false) => ("pan-down-symbolic", "Collapse session"),
    };
    tool(icon, tip, on)
}

/// A host or session label: the pointer brings out its tools rather than a fill, and only the
/// keyboard outlines it.
fn label_class() -> theme::Button {
    let style = |focused: bool, t: &Theme| {
        let c = t.cosmic();
        let mut s = widget::button::Style::new();
        s.border_radius = c.radius_xl().into();
        if focused {
            s.outline_width = 2.0;
            s.outline_color = c.accent_color().into();
        }
        s
    };
    theme::Button::Custom {
        active: Box::new(style),
        disabled: Box::new(move |t| style(false, t)),
        hovered: Box::new(style),
        pressed: Box::new(style),
    }
}

fn said<'a>((word, tone): (Cow<'static, str>, Tone)) -> Element<'a, Message> {
    widget::text::caption(word).class(theme::Text::Color(ui::tone(tone, &theme::active()))).into()
}

/// Host icon and name row, revealing New session, Host settings, and Collapse on hover.
fn header<'a>(host: &HostRow<'a>, folded: bool, hovered: bool) -> Element<'a, Message> {
    let row = &host.row;
    let config = row.config;
    let id = config.id.clone();
    let online = row.now.is_some_and(|s| s.connected);
    let name = widget::text::body(config.label.as_str()).font(cosmic::font::semibold());
    let mut head = widget::row::with_capacity(5)
        .spacing(8)
        .align_y(Alignment::Center)
        .push(host_icon(config.shown_icon(), 16))
        .push(ui::one_line(name).width(Length::Fill));
    if let Some(badge) = row.badge() {
        head = head.push(ui::muted(badge));
    } else if folded {
        head = head.push_maybe(host.word.clone().map(said)).push_maybe(
            row.now.map(|n| n.sessions.len()).filter(|n| *n > 0).map(|n| ui::muted(n.to_string())),
        );
    }
    let name = widget::button::custom(head.padding([0, 2, 0, INSET]))
        .padding(0)
        .width(Length::Fill)
        .class(label_class())
        .on_press(Message::SelectBox(id.clone()));
    // Tools beside the name, never in its button (see `sessions`).
    let mut line = widget::row::with_capacity(4).spacing(2).align_y(Alignment::Center).height(28).push(name);
    if hovered {
        line = line
            .push_maybe(online.then(|| tool("list-add-symbolic", "New session", Message::NewSession(id.clone()))))
            .push(tool("emblem-system-symbolic", "Host settings", Message::HostSettings(id.clone())));
    }
    if hovered || folded {
        line = line.push(fold_tool(folded, true, Message::FoldHost(id.clone())));
    }
    let watched = widget::mouse_area(line)
        .on_enter(Message::HoverOn(Hover::Host(id.clone())))
        .on_exit(Message::HoverOff(Hover::Host(id.clone())));
    widget::context_menu(watched, Some(host_menu(row.now.is_some(), online, !config.is_this_computer())))
        .on_open(Message::HostMenu(id))
        .on_surface_action(Message::Surface)
        .into()
}

/// `connected` is true while connected or retrying, and `online` is true when ready to start sessions.
fn host_menu(connected: bool, online: bool, removable: bool) -> Vec<widget::menu::Tree<Message>> {
    use widget::menu::Item;
    let connection = if connected {
        Item::Button("Disconnect", None, HostAct::Disconnect)
    } else {
        Item::Button("Connect", None, HostAct::Connect)
    };
    let new = if online { Item::Button("New session", None, HostAct::NewSession) } else { Item::ButtonDisabled("New session", None, HostAct::NewSession) };
    let mut items = vec![
        Item::Button("Host settings…", None, HostAct::Settings),
        new,
        Item::Divider,
        connection,
    ];
    if removable {
        items.extend([Item::Divider, Item::Button("Remove…", None, HostAct::Remove)]);
    }
    widget::menu::items(&std::collections::HashMap::new(), items)
}

/// Each session as a small quiet label with its tabs under it, as in Rex, or as one row when the
/// tabs stay in the title bar (`tabs_listed` false). A session drags by its label, or its row.
fn sessions<'a>(
    config: &'a BoxConfig,
    now: &'a rex_backend::Snapshot,
    sessions: Vec<SessionRow<'a>>,
    tabs_listed: bool,
    shown: Option<&str>,
    hover: Option<&Hover>,
    folded: &Folded,
) -> Element<'a, Message> {
    let id = &config.id;
    let online = now.connected;
    let count = sessions.len();
    let quiet = ui::tone(crate::activity::Tone::Muted, &theme::active());
    let mut blocks = Vec::with_capacity(count);
    for (i, row) in sessions.into_iter().enumerate() {
        let s = row.session;
        let hovered = Hover::session(hover, id, &s.id);
        let menu = |watched: Element<'a, Message>| -> Element<'a, Message> {
            if !online {
                return watched;
            }
            widget::context_menu(watched, Some(ui::session_menu(i, count, shown != Some(s.id.as_str()))))
                .on_open(Message::SessionMenu(id.clone(), s.id.clone()))
                .on_surface_action(Message::Surface)
                .into()
        };
        if !tabs_listed {
            blocks.push(menu(session_row(id, &row, shown == Some(s.id.as_str()), hovered, online)));
            continue;
        }
        let folded_session = folded.session(id, &s.id);
        let tabs = row.count;
        let name = widget::text::caption_heading(s.label.as_str()).class(theme::Text::Color(quiet));
        let mut face = widget::row::with_capacity(3).spacing(6).align_y(Alignment::Center).push(ui::one_line(name).width(Length::Fill));
        if folded_session && !hovered {
            face = face.push_maybe(row.word.clone().map(said)).push_maybe((tabs > 1).then(|| ui::muted(tabs.to_string())));
        }
        let label = widget::button::custom(face.padding([0, 2, 0, INSET]))
            .padding(0)
            .width(Length::Fill)
            .class(label_class())
            .on_press_maybe(online.then(|| Message::OpenSession(id.clone(), s.id.clone())));
        // The tools sit beside the label, not in it: libcosmic places a tooltip inside a button
        // as far off as the button is from the top of the list.
        let mut line = widget::row::with_capacity(3).spacing(2).align_y(Alignment::Center).height(24).push(label);
        if hovered && online {
            line = line.push(tool("list-add-symbolic", "New tab", Message::NewTabIn(id.clone(), s.id.clone())));
        }
        if hovered || folded_session {
            line = line.push(fold_tool(folded_session, false, Message::FoldSession(id.clone(), s.id.clone())));
        }
        let watched = widget::mouse_area(line)
            .on_enter(Message::HoverOn(Hover::Session(id.clone(), s.id.clone())))
            .on_exit(Message::HoverOff(Hover::Session(id.clone(), s.id.clone())));
        // The label first: the session drags by it.
        let mut block = widget::column::with_capacity(1 + tabs).spacing(2).padding([0, 0, 4, 0]).push(menu(watched.into()));
        if let Some(items) = row.tabs.filter(|_| !folded_session) {
            for tab in &items {
                let t = TabRef { id: id.clone(), session: s.id.clone(), window: tab.id.to_owned() };
                let hovered = Hover::tab(hover, &t);
                block = block.push(ui::tab(t, tab, ui::TabPlace::Sidebar, hovered, row.moves, online, Length::Fill));
            }
        }
        blocks.push(block.into());
    }
    let on_move = (online && count > 1).then(|| {
        let order = &now.sessions;
        move |row: usize, slot: usize| Some(Message::MoveSession { id: id.clone(), session: order.get(row)?.id.clone(), slot })
    });
    let list = crate::reorder::reorder(blocks, on_move);
    if tabs_listed { list.by_first() } else { list }.into()
}

/// A session as one row, for Hybrid's sidebar, where tabs stay in the title bar (Rex's Top tab
/// position): its program's tile, its name, the most pressing word of its tabs out of sight, and
/// how many tabs it has above one. The session on screen sits in the tabs' capsule.
fn session_row<'a>(id: &str, row: &SessionRow<'a>, shown: bool, hovered: bool, online: bool) -> Element<'a, Message> {
    let s = row.session;
    let face = widget::row::with_capacity(4)
        .spacing(8)
        .align_y(Alignment::Center)
        .push(crate::icons::of(&s.program).tile(18.0))
        .push(ui::one_line(widget::text::body(s.label.as_str())).width(Length::Fill))
        .push_maybe(row.word.clone().map(said))
        .push_maybe((row.count > 1).then(|| ui::muted(row.count.to_string())));
    let fill = widget::container(face).padding([0, INSET]).center_y(Length::Fixed(32.0)).width(Length::Fill);
    // A button, so it opens on release: a press that travels drags the row instead.
    let open = widget::button::custom(fill.class(ui::capsule(shown, hovered, false)))
        .padding(0)
        .width(Length::Fill)
        .class(label_class())
        .on_press_maybe(online.then(|| Message::OpenSession(id.to_owned(), s.id.clone())));
    widget::mouse_area(open)
        .on_enter(Message::HoverOn(Hover::Session(id.to_owned(), s.id.clone())))
        .on_exit(Message::HoverOff(Hover::Session(id.to_owned(), s.id.clone())))
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folds_toggle_forget_what_is_gone_and_stay_bounded() {
        let mut f = Folded::default();
        f.toggle_host("box-1");
        f.toggle_session("box-2", "session:a");
        f.toggle_session("box-2", "session:b");
        assert!(f.host("box-1") && f.session("box-2", "session:a") && !f.session("box-1", "session:a"));
        f.toggle_host("box-1");
        assert!(!f.host("box-1"), "a second toggle unfolds");
        assert!(f.keep("box-2", &["session:b"]) && !f.session("box-2", "session:a") && f.session("box-2", "session:b"));
        assert!(!f.keep("box-2", &["session:b"]), "nothing more to forget");
        assert!(f.forget("box-2") && f == Folded::default());
        let many = Folded { hosts: (0..1000).map(|n| format!("box-{n}")).collect(), ..Folded::default() };
        assert_eq!(many.normalize().hosts.len(), Folded::MOST);
    }
}
