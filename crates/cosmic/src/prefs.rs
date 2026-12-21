//! Standalone Settings window with a page sidebar, Back/Forward history, and Search Settings.
//! Sizing, history, and search ranking are adapted from rex-rune (`settings_shell.rs`, `settings_nav.rs`, MIT).
use crate::{
    Message, grid,
    pages::{self, Page},
};
use cosmic::{
    Element,
    cosmic_theme::Theme as CosmicTheme,
    iced::{Alignment, Background, Border, Length, Size, window},
    theme, widget,
};

const WIDTH: f32 = 816.0;
const HEIGHT: f32 = 680.0;
const MIN: Size = Size::new(600.0, 420.0);
const SIDEBAR: f32 = 204.0;
const HEADER: f32 = 56.0;
/// How many pages Back can reach.
const STOPS: usize = 64;
const HITS: usize = 40;
/// Longest search ranked letter by letter as initials.
const INITIALS_MAX: usize = 24;

pub fn search_id() -> widget::Id {
    widget::Id::new("settings-search")
}
pub fn list_id() -> widget::Id {
    widget::Id::new("settings-list")
}
pub fn page_id() -> widget::Id {
    widget::Id::new("settings-page")
}

/// Where Settings can be: a page, or one host's settings with the page that lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stop {
    Page(Page),
    Host(String, Page),
}

impl From<Page> for Stop {
    fn from(page: Page) -> Self {
        Self::Page(page)
    }
}

impl Default for Stop {
    fn default() -> Self {
        Self::Page(Page::General)
    }
}

impl Stop {
    /// Host `config`'s settings: This Computer is under Server, the others under Remote Hosts.
    pub fn host(config: &rex_backend::BoxConfig) -> Self {
        Self::Host(config.id.clone(), if config.is_this_computer() { Page::Server } else { Page::Hosts })
    }

    /// The sidebar page it is under.
    pub fn section(&self) -> Page {
        match self {
            Self::Page(page) => page.parent().unwrap_or(*page),
            Self::Host(_, under) => *under,
        }
    }
}

#[derive(Clone, Debug)]
pub enum Act {
    /// Open Settings (or bring it forward if already open), optionally navigating to a specific stop.
    Open(Option<Stop>),
    Go(Stop),
    Back,
    Forward,
    Search(String),
    /// Move the highlighted search result down (1) or up (-1).
    Move(isize),
    Enter,
    Hit(usize),
    Filter(String),
    Typing(bool),
    /// Escape pressed in Settings (`true` when no widget in the window handled it).
    Escape(bool),
    /// Start dragging the Settings window from its header.
    Drag,
    Close,
}

/// One search result: a page, or a setting on one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hit {
    pub page: Page,
    pub label: &'static str,
    /// A setting on `page`, not the page itself.
    pub setting: bool,
}

/// Where Settings is, where it has been, and its search.
#[derive(Debug)]
pub struct Nav {
    stops: Vec<Stop>,
    at: usize,
    search: String,
    hits: Vec<Hit>,
    lit: usize,
    filter: String,
    /// The search field has the keyboard, as it does on opening.
    typing: bool,
}

impl Nav {
    /// Settings opening on `stop`. A sub-page has its parent behind it, for Back.
    pub fn new(stop: Stop) -> Self {
        let parent = Stop::Page(stop.section());
        let stops = if parent == stop { vec![stop] } else { vec![parent, stop] };
        Self { at: stops.len() - 1, stops, search: String::new(), hits: Vec::new(), lit: 0, filter: String::new(), typing: true }
    }

    pub fn at(&self) -> &Stop {
        &self.stops[self.at]
    }

    /// Visit `stop`, forgetting what Forward could reach. False when already there.
    pub fn go(&mut self, stop: Stop) -> bool {
        if *self.at() == stop {
            return false;
        }
        self.stops.truncate(self.at + 1);
        self.stops.push(stop);
        if self.stops.len() > STOPS {
            self.stops.remove(0);
        }
        self.at = self.stops.len() - 1;
        true
    }

    /// Whether Back (-1) or Forward (1) has somewhere to go.
    pub fn can(&self, direction: isize) -> bool {
        self.next(direction).is_some()
    }

    /// Back (-1) or Forward (1). The stop now shown, if it moved.
    pub fn step(&mut self, direction: isize) -> Option<&Stop> {
        self.at = self.next(direction)?;
        Some(self.at())
    }

    fn next(&self, direction: isize) -> Option<usize> {
        self.at.checked_add_signed(direction).filter(|&next| next < self.stops.len())
    }

    /// A removed host's page becomes the host list wherever history holds it.
    pub fn forget_host(&mut self, id: &str) {
        let mut kept: Vec<Stop> = Vec::with_capacity(self.stops.len());
        let mut at = 0;
        for (i, stop) in self.stops.drain(..).enumerate() {
            let stop = match stop {
                Stop::Host(host, under) if host == id => Stop::Page(under),
                stop => stop,
            };
            if kept.last() != Some(&stop) {
                kept.push(stop);
            }
            if i == self.at {
                at = kept.len() - 1;
            }
        }
        (self.stops, self.at) = (kept, at);
    }

    pub fn search(&self) -> &str {
        &self.search
    }

    pub fn searching(&self) -> bool {
        !self.search.trim().is_empty()
    }

    /// Up and Down walk the results: there are some and the search field has the keyboard.
    pub fn walks(&self) -> bool {
        self.typing && self.searching()
    }

    pub fn set_typing(&mut self, typing: bool) {
        self.typing = typing;
    }

    pub fn set_search(&mut self, text: String) {
        self.hits = search(&text);
        self.search = text;
        self.lit = 0;
    }

    pub fn hits(&self) -> &[Hit] {
        &self.hits
    }

    pub fn lit(&self) -> usize {
        self.lit
    }

    /// Move the lit result, around the ends. The result now lit.
    pub fn light(&mut self, step: isize) -> Option<usize> {
        let count = self.hits.len() as isize;
        if count == 0 {
            return None;
        }
        self.lit = (self.lit as isize + step).rem_euclid(count) as usize;
        Some(self.lit)
    }

    /// What Filter Shortcuts holds.
    pub fn filter(&self) -> &str {
        &self.filter
    }

    pub fn set_filter(&mut self, text: String) {
        self.filter = text;
    }

    /// Light result `index` and return it.
    pub fn hit(&mut self, index: usize) -> Option<Hit> {
        let hit = *self.hits.get(index)?;
        self.lit = index;
        Some(hit)
    }
}

/// A setting as Search Settings knows it: its page, the section it is under, its label, and words
/// describing it.
struct Row {
    page: Page,
    section: &'static str,
    label: &'static str,
    helper: &'static str,
}

const fn row(page: Page, section: &'static str, label: &'static str, helper: &'static str) -> Row {
    Row { page, section, label, helper }
}

/// Every setting on the pages, in page order (Shortcuts come from [`grid::KEY_ROWS`]). A test checks
/// these against `pages.rs`.
const ROWS: &[Row] = {
    use Page::*;
    &[
        row(General, "About", "Cosmic Rex", "version build app"),
        row(General, "About", "Rex server", "version"),
        row(General, "About", "License", "licence"),
        row(General, "Startup", "Open Cosmic Rex at login", "Opens Cosmic Rex when you log in to this computer. autostart"),
        row(Server, "Rex Server", "Rex Server", "status running connect uptime"),
        row(Server, "Rex Server", "Sessions", ""),
        row(Server, "Server Version", "Installed", "version compatible"),
        row(Server, "Server Version", "API revision", "version"),
        row(Server, "Local API", "Address", "socket url"),
        row(Server, "Tailscale", "Built-in Tailscale", "tailnet"),
        row(Server, "This Computer", "Host settings", "name icon shell folder"),
        row(Hosts, "Remote Hosts", "Add Remote Host", "ssh tailscale tailnet machine new"),
        row(Hosts, "Host Details", "URL", "address endpoint ssh https unix"),
        row(Hosts, "Host Details", "Name", "label host"),
        row(Hosts, "Host Details", "Icon", "host desktop laptop server display tablet"),
        row(Hosts, "New Sessions", "Default shell", "For new sessions, tabs and splits on this machine."),
        row(Hosts, "New Sessions", "Default folder", "Where new sessions start on this machine. directory"),
        row(Hosts, "SSH Key", "SSH Key", "make install check agent passphrase password login"),
        row(Hosts, "Connection", "Status", "connected disconnect connect try again"),
        row(Hosts, "Edit Host", "Remove Host", "forget delete"),
        row(Interface, "Appearance", "Advanced customization", "transparency opacity"),
        row(Interface, "Toolbar", "Toolbar layout", "Above Left Hybrid sidebar sessions tabs title bar"),
        row(Interface, "Toolbar", "Toolbar behavior", "Always show on hover hidden reveal"),
        row(Interface, "Toolbar", "Customize tabs", "tab icons closing"),
        row(Interface, "Panes", "Pane style", "Comfortable Compact density cards"),
        row(Interface, "Panes", "Pane header behavior", "headers Automatic Always On hover Hidden"),
        row(Interface, "Panes", "Customize panes", "padding highlight inactive focus"),
        row(Interface, "Undo Close", "Time limit", "undo close restore"),
        row(Interface, "Keyboard", "Vim motions", "Ctrl+J Ctrl+K"),
        row(Appearance, "Window Appearance", "Background opacity", "The desktop shows through when COSMIC's frosted glass is on for windows. transparency"),
        row(Appearance, "Window Appearance", "Background opacity for colored cells", "program-colored backgrounds inverse"),
        row(Tabs, "Tab icons", "Show tab icons", "programs"),
        row(Tabs, "Tab icons", "Use color for tab icons", "colour"),
        row(Tabs, "Closing tabs", "Closing last tab", "Close session Keep session"),
        row(Tabs, "Closing tabs", "Ask before closing", "confirm"),
        row(Panes, "Padding", "Minimum size", "padding margin room"),
        row(Panes, "Padding", "Fill with program colors", "Extends background colors into the padding area. colours"),
        row(Panes, "Active Pane", "Highlight active pane edges", "outline focused"),
        row(Panes, "Active Pane", "Highlight opacity", "outline"),
        row(Panes, "Inactive Panes", "Content opacity", "fade unfocused text"),
        row(Panes, "Inactive Panes", "Surface opacity", "fade unfocused background"),
        row(Panes, "Splits & Focus", "Focus follows mouse", "pointer"),
        row(Themes, "Light Mode", "Light Mode", "theme appearance"),
        row(Themes, "Dark Mode", "Dark Mode", "theme appearance"),
        row(Themes, "Light Mode", "Use extended theme palette", "Colors 16 to 255 follow the theme's own colors. 256"),
        row(Themes, "Import Theme", "Import a Ghostty theme file", "file"),
        row(Themes, "Ghostty Themes", "Ghostty Themes", "search"),
        row(Terminal, "Typography", "Terminal font", "family monospace"),
        row(Terminal, "Typography", "Show all installed fonts", "monospaced"),
        row(Terminal, "Typography", "Font style", ""),
        row(Terminal, "Typography", "Font size", "points text larger smaller zoom"),
        row(Terminal, "Typography", "Weight", "variable bold stroke font"),
        row(Terminal, "Typography", "Line height", "row leading"),
        row(Terminal, "Typography", "Advanced font settings", "spacing ligatures bold italic"),
        row(Terminal, "Colors", "Improve text contrast", "minimum contrast ratio"),
        row(Terminal, "Colors", "Keep program backgrounds", "OSC 11"),
        row(Terminal, "Cursor", "Cursor style", "block bar underline shape"),
        row(Terminal, "Cursor", "Blink speed", "cursor"),
        row(Terminal, "Cursor", "Adjust thickness", "Bar and underline cursors. cursor"),
        row(Terminal, "Cursor", "Rounded corners", "cursor"),
        row(Terminal, "Cursor", "Force style", "shape"),
        row(Terminal, "Selection", "Copy on selection", "clipboard"),
        row(Terminal, "Selection", "Play animation on copy", "shine"),
        row(Terminal, "Selection", "Foreground", "selection text color"),
        row(Terminal, "Selection", "Background", "selection color"),
        row(Terminal, "Selection", "Rounded corners", "selection"),
        row(Font, "Advanced Font Settings", "Character spacing", "spacing unit points percent tracking"),
        row(Font, "Advanced Font Settings", "Ligatures", "Joins sequences such as -> into one symbol."),
        row(Font, "Advanced Font Settings", "Render bold and italic", "styles"),
        row(Integrations, "Coding Agents", "Integrate with available agents", "Installs a Rex skill and session hooks for supported agents."),
        row(Integrations, "Agent Behavior", "Let agents name sessions", "Agents label the session after the task they're working on."),
        row(Notifications, "Program Activity", "Show activity in tabs", "progress"),
        row(Notifications, "Program Activity", "Show system notifications", "desktop"),
        row(Notifications, "System Notifications", "Terminal notifications", "OSC 9 OSC 777 programs"),
        row(Notifications, "System Notifications", "A machine needs you", "sign-in host key"),
        row(Notifications, "System Notifications", "Test notification", "send"),
        row(Working, "Working", "System notification", "A program starts working."),
        row(Working, "Working", "Show Working in tabs", "progress"),
        row(Blocked, "Blocked", "System notification", "A program waits on you."),
        row(Error, "Error", "System notification", "A program reports an error."),
        row(Done, "Done", "System notification", "A program finishes."),
    ]
};

/// Words that find a page without being its name.
fn keywords(page: Page) -> &'static str {
    match page {
        Page::General => "about version build license licence startup login autostart",
        Page::Server => "active host connection version build process tailscale tailnet api address",
        Page::Hosts => "servers ssh tailscale tailnet endpoint remote machines boxes",
        Page::Interface => "appearance layout window icon sidebar tabs panes toolbar opacity",
        Page::Appearance => "advanced customization transparency opacity frosted glass",
        Page::Tabs => "tab icons closing last tab",
        Page::Panes => "padding highlight active inactive focus splits",
        Page::Themes => "colors colours palette dark light ghostty import",
        Page::Terminal => "font text cursor selection contrast colors colours",
        Page::Font => "font leading tracking spacing ligatures bold italic",
        Page::Working => "progress status activity",
        Page::Blocked => "waiting needs you status activity",
        Page::Error => "failed status activity",
        Page::Done => "finished status activity",
        Page::Shortcuts => "keys keyboard bindings keymap hotkeys",
        Page::Integrations => "coding agents ai skill hooks claude code codex opencode pi antigravity agy",
        Page::Notifications => "alerts bell desktop activity status working",
    }
}

/// Pages by title and keywords, settings by label, then helper and section words. Best match
/// comes first, keeping sidebar and page order on ties.
pub fn search(query: &str) -> Vec<Hit> {
    let query = query.trim().to_lowercase();
    let words: Vec<&str> = query.split_whitespace().collect();
    if words.is_empty() {
        return Vec::new();
    }
    let query = words.join(" ");
    let mut hits: Vec<(u8, Hit)> = Vec::new();
    for page in Page::all() {
        if let Some(tier) = rank(&query, &words, page.title(), keywords(page)) {
            hits.push((tier, Hit { page, label: page.title(), setting: false }));
        }
    }
    let keys = grid::KEY_ROWS.iter().map(|k| (Page::Shortcuts, k.group, k.label, k.keys()));
    let rows = ROWS.iter().map(|r| (r.page, r.section, r.label, r.helper.to_owned())).chain(keys);
    for (page, section, label, helper) in rows {
        let more = format!("{helper} {section} {}", page.title());
        if let Some(tier) = rank(&query, &words, label, &more) {
            hits.push((tier, Hit { page, label, setting: true }));
        }
    }
    hits.sort_by_key(|(tier, _)| *tier);
    hits.into_iter().map(|(_, hit)| hit).take(HITS).collect()
}

/// How well `query` (lower case, `words` its parts) finds `label`, which also carries the words in
/// `more`: lower is better, `None` is no match.
fn rank(query: &str, words: &[&str], label: &str, more: &str) -> Option<u8> {
    let label = label.to_lowercase();
    let named: Vec<&str> = label.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    // The label begins with the query, or holds its words whole and in order.
    if label.starts_with(query) || named.windows(words.len()).any(|run| run == words) {
        return Some(0);
    }
    if named.iter().any(|word| word.starts_with(query)) {
        return Some(1);
    }
    if label.contains(query) {
        return Some(2);
    }
    if words.iter().all(|word| label.contains(word)) {
        return Some(3);
    }
    // The label's letters in order as an abbreviation: `fsize` finds Font size.
    if initials(query, &label) || words.iter().all(|word| initials(word, &label)) {
        return Some(4);
    }
    // Words only the helper, section or page hold are not on screen, so they are found as typed.
    let more = more.to_lowercase();
    words.iter().all(|word| initials(word, &label) || more.contains(word)).then_some(5)
}

/// Whether `query`'s letters appear in `label` in order, each run of them starting a word.
fn initials(query: &str, label: &str) -> bool {
    let query: Vec<char> = query.chars().filter(|c| !c.is_whitespace()).collect();
    let label: Vec<char> = label.chars().collect();
    let starts: Vec<bool> =
        (0..label.len()).map(|i| label[i].is_alphanumeric() && (i == 0 || !label[i - 1].is_alphanumeric())).collect();
    fn from(query: &[char], label: &[char], starts: &[bool], at: usize) -> bool {
        let Some((&c, rest)) = query.split_first() else { return true };
        // Go on with the run, else jump to a word that starts with the letter.
        (at > 0 && label.get(at) == Some(&c) && from(rest, label, starts, at + 1))
            || (at..label.len()).any(|i| starts[i] && label[i] == c && from(rest, label, starts, i + 1))
    }
    !query.is_empty() && query.len() <= INITIALS_MAX && from(&query, &label, &starts, 0)
}

/// Window settings for Settings: borderless and grouped under the same application ID.
pub fn window(app_id: &str) -> window::Settings {
    let mut settings = window::Settings {
        size: Size::new(WIDTH, HEIGHT),
        min_size: Some(MIN),
        decorations: false,
        transparent: true,
        ..Default::default()
    };
    settings.platform_specific.application_id = app_id.to_owned();
    settings
}

pub struct View<'a> {
    pub nav: &'a Nav,
    pub title: &'static str,
    pub page: Element<'a, Message>,
    /// Status text shown under the Server sidebar entry.
    pub server: &'static str,
    /// Whether the window frame uses rounded corners.
    pub round: bool,
}

/// Settings window layout: sidebar alongside the header and active page.
pub fn view(v: View<'_>) -> Element<'_, Message> {
    let body = widget::scrollable(widget::container(v.page).padding([4, 20, 24, 20]).width(Length::Fill))
        .id(page_id())
        .height(Length::Fill);
    let content = widget::column::with_capacity(2).width(Length::Fill).push(header(v.nav, v.title)).push(body);
    let frame = widget::row::with_capacity(3)
        .push(sidebar(v.nav, v.server, SIDEBAR))
        .push(widget::divider::vertical::default())
        .push(content);
    framed(frame, v.round)
}

/// Wrap `content` in the Settings window frame with matching corner radii and border.
pub fn framed<'a>(content: impl Into<Element<'a, Message>>, round: bool) -> Element<'a, Message> {
    widget::container(content)
        .padding(1)
        .width(Length::Fill)
        .height(Length::Fill)
        .class(theme::Container::custom(move |t| {
            let cosmic = t.cosmic();
            let primary = cosmic.primary(false);
            let radius = if round { cosmic.radius_s().map(|x| if x < 4.0 { x } else { x + 4.0 }) } else { cosmic.radius_0() };
            widget::container::Style {
                icon_color: Some(primary.on.into()),
                text_color: Some(primary.on.into()),
                background: Some(Background::Color(primary.base.into())),
                border: Border {
                    color: cosmic.bg_divider().into(),
                    width: 1.0,
                    radius: radius.into(),
                },
                ..Default::default()
            }
        }))
        .into()
}

fn sidebar<'a>(nav: &'a Nav, server: &'static str, width: f32) -> Element<'a, Message> {
    let mut search =
        widget::search_input("Search Settings", nav.search()).id(search_id())
            .on_input(|text| Message::Settings(Act::Search(text)))
            .on_submit(|_| Message::Settings(Act::Enter))
            .on_focus(Message::Settings(Act::Typing(true)))
            .on_unfocus(Message::Settings(Act::Typing(false)));
    // The clear button only while there is something to clear, so the placeholder has room.
    if !nav.search().is_empty() {
        search = search.on_clear(Message::Settings(Act::Search(String::new())));
    }
    let list = if nav.searching() { results(nav) } else { pages(nav.at().section(), server) };
    widget::column::with_capacity(2)
        .width(Length::Fixed(width))
        .padding([(HEADER - 32.0) / 2.0, 10.0, 10.0, 10.0])
        .spacing(12)
        .push(search)
        .push(widget::scrollable(list).id(list_id()).height(Length::Fill))
        .into()
}

/// Sidebar pages in spaced groups (server, app and hosts, appearance, and terminal/alerts).
fn pages(on: Page, server: &'static str) -> Element<'static, Message> {
    let mut list = widget::column::with_capacity(12).spacing(2);
    for page in Page::SIDEBAR {
        if matches!(page, Page::General | Page::Interface | Page::Terminal) {
            list = list.push(widget::space::vertical().height(10));
        }
        let selected = page == on;
        let name = widget::text::body(page.title());
        let name = if selected { name.font(cosmic::font::semibold()) } else { name };
        let (words, height): (Element<_>, _) = if page == Page::Server {
            (widget::column::with_capacity(2).push(name).push(widget::text::caption(server)).into(), 44.0)
        } else {
            (name.into(), 32.0)
        };
        let item = widget::row::with_capacity(2).spacing(9).align_y(Alignment::Center).push(tile(page)).push(words);
        list = list.push(entry(item, height, selected, Act::Go(Stop::Page(page))));
    }
    list.into()
}

/// What the search found, in place of the pages: a page, or a setting with the page it is on.
fn results(nav: &Nav) -> Element<'static, Message> {
    if nav.hits().is_empty() {
        let none = widget::text::body("No settings match.").class(theme::Text::Custom(pages::faint));
        return widget::container(none).padding([6, 6]).into();
    }
    let mut list = widget::column::with_capacity(nav.hits().len()).spacing(2);
    for (i, hit) in nav.hits().iter().enumerate() {
        let lit = i == nav.lit();
        let label = widget::text::body(hit.label);
        let label = if lit { label.font(cosmic::font::semibold()) } else { label };
        let mut words = widget::column::with_capacity(2).width(Length::Fill).push(label);
        let mut item = widget::row::with_capacity(3).spacing(9).align_y(Alignment::Center);
        let height = if hit.setting {
            words = words.push(widget::text::caption(hit.page.title()));
            item = item.push(words);
            42.0
        } else {
            let more = widget::icon::from_name("go-next-symbolic").size(14).icon();
            item = item.push(tile(hit.page)).push(words).push(more);
            32.0
        };
        list = list.push(entry(item, height, lit, Act::Hit(i)));
    }
    list.into()
}

/// A sidebar row: full width, rounded, tinted while it is the one shown or lit.
fn entry<'a>(content: impl Into<Element<'a, Message>>, height: f32, on: bool, act: Act) -> Element<'a, Message> {
    widget::button::custom(widget::container(content).center_y(Length::Fixed(height)).width(Length::Fill))
        .padding([0, 6])
        .width(Length::Fill)
        .class(pages::tinted(CosmicTheme::radius_s, if on { 0.10 } else { 0.0 }))
        .on_press(Message::Settings(act))
        .into()
}

/// A page's tile: its icon in white on its color. Sub-pages wear their parent's.
fn tile(page: Page) -> Element<'static, Message> {
    let (icon, tint) = page.look();
    pages::badge(icon, tint, 24.0, CosmicTheme::radius_s)
}

/// Settings header with Back/Forward pill, title, and Close button (draggable as title bar).
fn header<'a>(nav: &Nav, title: &'static str) -> Element<'a, Message> {
    let history = |icon: &'static str, tip: &'static str, act: Act, can: bool| {
        let button = widget::button::custom(widget::icon::from_name(icon).size(16).icon())
            .padding([6, 10])
            .class(pages::tinted(CosmicTheme::radius_xl, 0.0))
            .on_press_maybe(can.then_some(Message::Settings(act)));
        widget::tooltip(button, widget::text::body(tip), widget::tooltip::Position::Bottom)
    };
    let rule = widget::container(widget::divider::vertical::default()).height(Length::Fixed(16.0));
    let pill = widget::row::with_capacity(3)
        .align_y(Alignment::Center)
        .push(history("go-previous-symbolic", "Back · Alt+Left", Act::Back, nav.can(-1)))
        .push(rule)
        .push(history("go-next-symbolic", "Forward · Alt+Right", Act::Forward, nav.can(1)));
    let pill = widget::container(pill).padding(1).class(crate::ui::well(0.06, CosmicTheme::radius_xl));
    let row = widget::row::with_capacity(4)
        .height(Length::Fixed(HEADER))
        .padding([0, 20])
        .spacing(14)
        .align_y(Alignment::Center)
        .push(pill)
        .push(widget::text::title4(title).width(Length::Fill))
        .push(widget::button::icon(widget::icon::from_name("window-close-symbolic")).tooltip("Close").on_press(Message::Settings(Act::Close)));
    widget::mouse_area(row).on_drag(Message::Settings(Act::Drag)).into()
}

/// Settings keyboard shortcuts: Alt+Left/Right (and mouse Back/Forward) step through history
/// regardless of focus, and Up/Down walk results while `walks` is true (the search field submits
/// Enter directly).
pub fn key(event: cosmic::iced::Event, status: cosmic::iced::event::Status, walks: bool) -> Option<Message> {
    use cosmic::iced::{Event, event::Status, keyboard, mouse};
    use keyboard::{Key, key::Named};
    let act = match event {
        Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) => {
            let alt = modifiers.alt() && !modifiers.control() && !modifiers.shift() && !modifiers.logo();
            let plain = walks && status == Status::Ignored && modifiers.is_empty();
            match key {
                Key::Named(Named::ArrowLeft) if alt => Act::Back,
                Key::Named(Named::ArrowRight) if alt => Act::Forward,
                Key::Named(Named::ArrowUp) if plain => Act::Move(-1),
                Key::Named(Named::ArrowDown) if plain => Act::Move(1),
                _ => return None,
            }
        }
        Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Back)) => Act::Back,
        Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Forward)) => Act::Forward,
        _ => return None,
    };
    Some(Message::Settings(act))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(query: &str) -> Vec<&'static str> {
        search(query).into_iter().map(|h| h.label).collect()
    }

    #[test]
    fn history_steps_back_and_forward_and_a_new_visit_drops_what_was_ahead() {
        let mut nav = Nav::new(Stop::Page(Page::Interface));
        assert!(!nav.can(-1) && !nav.can(1));
        assert!(!nav.go(Stop::Page(Page::Interface)), "already there");
        assert!(nav.go(Stop::Page(Page::Themes)));
        assert!(nav.go(Stop::Page(Page::Terminal)));
        assert_eq!(nav.step(-1), Some(&Stop::Page(Page::Themes)));
        assert_eq!(nav.step(-1), Some(&Stop::Page(Page::Interface)));
        assert_eq!(nav.step(-1), None);
        assert_eq!(nav.step(1), Some(&Stop::Page(Page::Themes)));
        assert!(nav.go(Stop::Page(Page::Shortcuts)));
        assert!(!nav.can(1), "Terminal was ahead and is forgotten");
        assert_eq!(nav.step(-1), Some(&Stop::Page(Page::Themes)));
    }

    #[test]
    fn history_keeps_the_last_64_stops() {
        let mut nav = Nav::new(Stop::Page(Page::General));
        for i in 0..100 {
            nav.go(Stop::Host(i.to_string(), Page::Hosts));
        }
        let mut back = 0;
        while nav.step(-1).is_some() {
            back += 1;
        }
        assert_eq!(back, STOPS - 1);
        assert_eq!(nav.at(), &Stop::Host("36".into(), Page::Hosts));
    }

    #[test]
    fn a_sub_page_opens_with_its_parent_behind_it() {
        let mut nav = Nav::new(Stop::Page(Page::Font));
        assert_eq!(nav.at().section(), Page::Terminal);
        assert_eq!(nav.step(-1), Some(&Stop::Page(Page::Terminal)));
        let mut host = Nav::new(Stop::Host("a".into(), Page::Hosts));
        assert_eq!(host.step(-1), Some(&Stop::Page(Page::Hosts)));
        let mut here = Nav::new(Stop::Host("a".into(), Page::Server));
        assert_eq!(here.at().section(), Page::Server, "This Computer's settings are under Server");
        assert_eq!(here.step(-1), Some(&Stop::Page(Page::Server)));
        let mut tabs = Nav::new(Stop::Page(Page::Tabs));
        assert_eq!(tabs.at().section(), Page::Interface, "the sidebar keeps Interface lit");
        assert_eq!(tabs.step(-1), Some(&Stop::Page(Page::Interface)));
        assert_eq!(Nav::new(Stop::Page(Page::Blocked)).at().section(), Page::Notifications);
    }

    #[test]
    fn a_removed_hosts_page_becomes_the_host_list() {
        let mut nav = Nav::new(Stop::Host("a".into(), Page::Hosts));
        nav.go(Stop::Host("b".into(), Page::Hosts));
        nav.go(Stop::Host("a".into(), Page::Hosts));
        nav.forget_host("a");
        assert_eq!(nav.at(), &Stop::Page(Page::Hosts));
        assert_eq!(nav.step(-1), Some(&Stop::Host("b".into(), Page::Hosts)));
        assert_eq!(nav.step(-1), Some(&Stop::Page(Page::Hosts)));
        assert_eq!(nav.step(-1), None, "two host lists in a row are one");
    }

    #[test]
    fn search_puts_names_first_then_word_starts_then_initials_then_helpers() {
        let font = labels("font");
        assert_eq!(font[..4], ["Advanced Font Settings", "Terminal font", "Font style", "Font size"]);
        assert!(font.contains(&"Show all installed fonts"), "a word that starts with it");
        assert_eq!(labels("fsize").first(), Some(&"Font size"), "initials");
        assert_eq!(labels("frosted"), ["Appearance", "Background opacity"], "found by keywords and by a helper");
        assert!(labels("inactive opacity").starts_with(&["Content opacity", "Surface opacity"]), "found by their section");
        assert_eq!(labels("Shortcuts").first(), Some(&"Shortcuts"), "a page by its name");
        assert!(labels("split right").contains(&"Split right"), "keyboard shortcuts are searched");
        assert!(labels("zzzz").is_empty());
        assert!(labels("   ").is_empty());
        assert!(search("e").len() <= HITS);
    }

    #[test]
    fn initials_start_words_unless_they_follow_on() {
        assert!(initials("fsize", "font size"));
        assert!(initials("fs", "font size"));
        assert!(!initials("ontsize", "font size"), "a run must start a word");
        assert!(!initials("zf", "font size"));
        assert!(!initials(&"a".repeat(INITIALS_MAX + 1), &"a ".repeat(40)));
    }

    #[test]
    fn the_lit_result_wraps_and_opens() {
        let mut nav = Nav::new(Stop::default());
        assert_eq!(nav.light(1), None);
        nav.set_search("font".into());
        let count = nav.hits().len();
        assert_eq!(nav.light(-1), Some(count - 1));
        assert_eq!(nav.light(1), Some(0));
        assert_eq!(nav.hit(1).map(|h| h.label), Some("Terminal font"));
        assert_eq!(nav.lit(), 1);
        assert_eq!(nav.hit(count), None);
        nav.set_search(String::new());
        assert!(!nav.searching() && nav.hits().is_empty());
    }

    /// Search must know every setting the pages draw, and nothing they no longer draw.
    #[test]
    fn the_search_index_matches_the_pages() {
        let source = include_str!("pages.rs");
        for r in ROWS {
            let drawn = ["\"", "…\"", " {"].iter().any(|end| source.contains(&format!("\"{}{end}", r.label)));
            assert!(drawn, "{} is not on any page", r.label);
        }
        let titles: Vec<&str> = Page::all().map(Page::title).collect();
        for opening in ["item::builder(\"", "settings::item(\""] {
            for (at, _) in source.match_indices(opening) {
                let rest = &source[at + opening.len()..];
                let label = &rest[..rest.find('"').unwrap_or(0)];
                let known = ROWS.iter().any(|r| r.label == label) || titles.contains(&label);
                assert!(known, "{label} is missing from Search Settings");
            }
        }
    }
}
