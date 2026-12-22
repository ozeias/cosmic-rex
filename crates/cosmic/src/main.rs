//! Rex for COSMIC: a libcosmic frontend over `rex-backend`.
#![forbid(unsafe_code)]
mod activity;
mod activity_list;
mod autostart;
mod sidebar;
use pages::Field;
mod claim;
mod contrast;
mod copy;
mod find;
mod grid;
mod icons;
mod keys;
mod look;
mod nav;
mod notify;
mod pages;
mod palette;
mod pasted;
mod prefs;
mod reorder;
mod sleep;
mod sprite;
mod switcher;
mod themes;
mod toolbar;
mod ui;
mod uris;

use cosmic::cosmic_config::{ConfigGet as _, ConfigSet as _};
use cosmic::{
    Application, ApplicationExt as _, Core, Element,
    app::{Settings, Task},
    iced::{Alignment, Length, Size, Subscription, clipboard, clipboard::dnd::DndAction, widget::scrollable},
    widget::{self, nav_bar},
};
use futures_util::StreamExt as _;
use grid::{Action, Cache, Grid, Identity, Metrics, Shortcut, Tab};
use rex_backend::{
    Answer as PromptAnswer, PromptItem, PromptKind, Queued,
    Agent, AgentState, AnswerKey, BoxConfig, Boxes, CopyOp, Host, Outcome, PaneGrid, PaneView, Question, Arrival, Reply, Snapshot, Split, KeyCheck, KeyState, Problem, HostKey, Started, TailnetMachine, Wake, Yank,
    demo::Demo,
};
use std::{
    hash::{Hash, Hasher},
    sync::Arc,
    time::{Duration, Instant},
};

/// Allowed terminal font size range (in points) and the View menu zoom step.
const FONT_MIN: f32 = 6.0;
const FONT_MAX: f32 = 72.0;
const FONT_STEP: f32 = 1.0;
/// Default font size in points (matching Rex on Linux).
const FONT_DEFAULT: f32 = 11.0;
/// Conversion from points to logical pixels at 96 DPI (matching Ghostty and Rex on Linux).
const PT_TO_PX: f32 = 4.0 / 3.0;
/// How long a confirmed tab close hides the tab while the server drops it. If it is still there
/// after this, it shows again as it is.
const CLOSE_WAIT: Duration = Duration::from_secs(5);
/// How long a floating toast (such as "Copied session link.") stays visible.
const NOTE_TIME: Duration = Duration::from_secs(3);
const LINK_FAILED: &str = "That link didn't open";
/// Delay before Enter submits a newly opened prompt so a stray Enter doesn't accidentally answer it.
const ENTER_GUARD: Duration = Duration::from_millis(300);
/// Duration of libcosmic's `quick` panel slide animation (200 ms) plus one frame of margin.
const SLIDE: Duration = Duration::from_millis(220);
/// Lines scrolled per Shift+PageUp or Shift+PageDown.
const PAGE: isize = 20;
/// cosmic-config schema version and keys for persisted settings.
const SETTINGS_VERSION: u64 = 1;
const CONTRAST_KEY: &str = "minimum_contrast";
const LAST_SESSION_KEY: &str = "last_session";
const TOOLBAR_KEY: &str = "toolbar_layout";
/// Saved font family (empty means COSMIC's default monospace font).
const FONT_KEY: &str = "terminal_font";
/// Saved font size in points (migrates legacy pixel values from `font_size` on first load).
const FONT_POINTS_KEY: &str = "font_points";
const FONT_PIXELS_KEY: &str = "font_size";
const ALL_FONTS_KEY: &str = "all_fonts";
const VIM_KEY: &str = "vim_motions";
const COPY_ON_SELECT_KEY: &str = "copy_on_selection";
const COPY_SHINE_KEY: &str = "copy_animation";
const THEME_LIGHT_KEY: &str = "theme_light";
const THEME_DARK_KEY: &str = "theme_dark";
/// Persisted once terminal colors have been declared to a Rex server.
const THEME_DECLARED_KEY: &str = "theme_declared";
const EXTENDED_LIGHT_KEY: &str = "extended_palette_light";
const EXTENDED_DARK_KEY: &str = "extended_palette_dark";
/// Minimum window dimensions (matching the official client).
const MIN_WIDTH: f32 = 640.0;
const MIN_HEIGHT: f32 = 480.0;
/// Window width threshold where the drawer sits beside panes instead of overlaying them.
const DRAWER_BESIDE: f32 = 1100.0;
const PANES_KEY: &str = "pane_look";
const TERM_KEY: &str = "terminal_look";
const TABS_KEY: &str = "tab_look";
const FOLDED_KEY: &str = "sidebar_folded";
const ACTIVITY_KEY: &str = "activity_list";
const AGENT_NAMING_KEY: &str = "agent_session_naming";
const NOT_LIVE: &str = "Files can be uploaded only to a live terminal.";
/// Fixed drag ID for the pane drop zone so libcosmic does not regenerate it on each view
/// (above libcosmic's sequential target IDs and below its internal drag IDs past `u64::MAX`).
const DROP_ZONE: u64 = 0x5245_5844_524f_5053;
/// Sanity bound for persisted font family names.
const FAMILY_MAX: usize = 200;
/// Sanity bound for persisted theme IDs.
const THEME_ID_MAX: usize = 600;
fn switcher_filter() -> widget::Id {
    widget::Id::new("session-filter")
}
fn switcher_list() -> widget::Id {
    widget::Id::new("session-list")
}
fn palette_filter() -> widget::Id {
    widget::Id::new("palette-filter")
}
fn activity_filter() -> widget::Id {
    widget::Id::new("activity-filter")
}
fn activity_list() -> widget::Id {
    widget::Id::new("activity-list")
}
fn palette_list() -> widget::Id {
    widget::Id::new("palette-list")
}
fn find_input(key: &FindKey) -> widget::Id {
    widget::Id::new(format!("find:{}:{}", key.0, key.1))
}

/// `(box_id, block_id)` key for per-pane find state.
type FindKey = (String, String);

#[derive(clap::Parser, Clone)]
#[command(version, about = "Rex for COSMIC (unofficial)")]
struct Args {
    /// Open this server for this run only, without saving it: ssh://user@host, https://host,
    /// or unix:///path
    #[arg(long)]
    endpoint: Option<String>,
    /// Session to open there, by ID or exact label
    #[arg(long, requires = "endpoint")]
    session: Option<String>,
    /// Terminal font size in points for this run (overrides saved setting)
    #[arg(long)]
    font_size: Option<f32>,
    /// Draw local synthetic terminals; connects to nothing
    #[arg(long)]
    demo: bool,
    /// With --demo: flood a pane with changing colours at 60 updates a second, to time drawing
    #[arg(long, requires = "demo")]
    stress: bool,
    /// With --demo: show one pane in each link and size state
    #[arg(long, requires = "demo")]
    links: bool,
    /// With --demo: show lazygit- and btop-like screens (box lines, git graph, icons, Braille)
    #[arg(long, requires = "demo")]
    glyphs: bool,
    /// With --demo: show links with Ctrl held over one
    #[arg(long, requires = "demo")]
    url: bool,
    /// Exit after this many seconds (with --stress, print draw statistics)
    #[arg(long)]
    bench: Option<u64>,
    /// Wait for the server to echo typing instead of showing it at once
    #[arg(long)]
    no_local_echo: bool,
    /// With --demo: open an answer sheet
    #[arg(long, requires = "demo")]
    ask: bool,
    /// With --demo: open the command palette
    #[arg(long, requires = "demo")]
    palette: bool,
    /// With --demo: open the session menu
    #[arg(long, requires = "demo")]
    switcher: bool,
    /// With --demo: open the Activity list
    #[arg(long, requires = "demo")]
    activity: bool,
    /// With --demo: open the Activity list on its filter menu
    #[arg(long, requires = "demo")]
    activity_menu: bool,
    /// With --demo: open the palette on a sample action prompt
    #[arg(long, requires = "demo")]
    question: bool,
    /// With --demo: open a pane with an active search
    #[arg(long, requires = "demo")]
    find: bool,
    /// With --demo: show a pane in copy mode with a selection and copy animation
    #[arg(long, requires = "demo")]
    copy: bool,
    /// With --demo: apply a theme by ID (for example rex/rose-pine)
    #[arg(long, requires = "demo")]
    theme: Option<String>,
    /// With --demo: open Settings on a page (`host` is the first remote host's)
    #[arg(long, requires = "demo", value_parser = clap::builder::PossibleValuesParser::new(pages::Page::all().map(pages::Page::key).chain(["host"])))]
    page: Option<String>,
    /// With --demo: Compact panes, edge to edge
    #[arg(long, requires = "demo")]
    compact: bool,
    /// With --demo: zoom the first pane to fill the window
    #[arg(long, requires = "demo")]
    zoom: bool,
    /// With --demo: pane headers auto, always, hover or hidden
    #[arg(long, requires = "demo", value_parser = ["auto", "always", "hover", "hidden"])]
    headers: Option<String>,
    /// With --demo: toolbar behavior (always, hover, or hidden)
    #[arg(long, requires = "demo", value_parser = ["always", "hover", "hidden"])]
    toolbar: Option<String>,
    /// With --demo: start with Reveal toolbar active
    #[arg(long, requires = "demo")]
    reveal: bool,
    /// With --demo: the Left layout, with the sidebar
    #[arg(long, requires = "demo")]
    left: bool,
    /// With --demo: the Hybrid layout, sessions in the sidebar and tabs above
    #[arg(long, requires = "demo", conflicts_with = "left")]
    hybrid: bool,
    /// Start with the inbox open
    #[arg(long)]
    inbox: bool,
    /// Start with the sidebar closed
    #[arg(long)]
    quiet: bool,
    /// With --bench: save this window (only) as a PPM image before exiting
    #[arg(long, requires = "bench")]
    screenshot: Option<std::path::PathBuf>,
    /// With --demo: initial window size in layout pixels (e.g. 640x480)
    #[arg(long, requires = "demo", value_parser = window_size)]
    size: Option<(f32, f32)>,
    /// A rex://session link to open, as the desktop passes it
    #[arg(value_name = "LINK", conflicts_with_all = ["endpoint", "demo"])]
    link: Option<String>,
}

/// D-Bus activation action name for forwarding a `rex://` link to the running window.
const OPEN_LINK: &str = "open-link";

impl Args {
    /// Plain launches and link launches reuse the running window instead of opening a second client
    /// on every box. Launches with other flags run standalone.
    fn single(&self) -> bool {
        self.endpoint.is_none()
            && self.font_size.is_none()
            && !self.demo
            && self.bench.is_none()
            && !self.no_local_echo
            && !self.inbox
            && !self.quiet
    }
}

impl cosmic::app::CosmicFlags for Args {
    type SubCommand = &'static str;
    type Args = Vec<String>;
    fn action(&self) -> Option<&Self::SubCommand> {
        self.link.as_ref().map(|_| &OPEN_LINK)
    }
    fn args(&self) -> Vec<&str> {
        self.link.iter().map(String::as_str).collect()
    }
}

fn window_size(text: &str) -> Result<(f32, f32), String> {
    let (w, h) = text.split_once('x').ok_or("expected WIDTHxHEIGHT, such as 640x480")?;
    let side = |v: &str, least: u16| match v.trim().parse::<u16>() {
        Ok(n) if (least..=8192).contains(&n) => Ok(f32::from(n)),
        _ => Err(format!("{v} is not between {least} and 8192")),
    };
    Ok((side(w, MIN_WIDTH as u16)?, side(h, MIN_HEIGHT as u16)?))
}

/// Open the desktop file chooser for a Ghostty theme file (returns `None` if cancelled).
async fn theme_file() -> Result<Option<std::path::PathBuf>, String> {
    use cosmic::dialog::file_chooser::{Error, open::Dialog};
    match Dialog::new().title("Import a Ghostty theme").open_file().await {
        Ok(file) => file.url().to_file_path().map(Some).map_err(|()| "Only a file on this computer can be imported".to_owned()),
        Err(Error::Cancelled) => Ok(None),
        Err(error) => Err(format!("The file chooser couldn't open: {error}")),
    }
}

fn size_allowed(size: f32) -> bool {
    size.is_finite() && (FONT_MIN..=FONT_MAX).contains(&size)
}

/// A saved setting, if there are settings and it still reads.
fn load<T: serde::de::DeserializeOwned>(settings: Option<&cosmic::cosmic_config::Config>, key: &str) -> Option<T> {
    settings?.get(key).ok()
}

/// Returns the saved font size in points, converting a legacy pixel value if needed.
fn saved_points(points: Option<f32>, pixels: Option<f32>) -> Option<f32> {
    points.or(pixels.map(|px| px / PT_TO_PX)).filter(|s| size_allowed(*s))
}

/// Cell metrics for a font size in points.
fn measure(points: f32, scale: f32, term: look::TermLook) -> Metrics {
    Metrics::measure(points * PT_TO_PX, scale, term)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    use clap::Parser as _;
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn"))
        // Cap websocket crates at warn so RUST_LOG=debug/trace doesn't log tokens, keystrokes, or screens.
        .parse_filters("tungstenite=warn,tokio_tungstenite=warn")
        .init();
    let args = Args::parse();
    if args.font_size.is_some_and(|size| !size_allowed(size)) {
        return Err("--font-size must be between 6 and 72 points".into());
    }
    rex_backend::init();
    rex_backend::set_local_echo(!args.no_local_echo);
    let limits = cosmic::iced::Limits::NONE.min_width(MIN_WIDTH).min_height(MIN_HEIGHT);
    let (width, height) = args.size.unwrap_or((1280.0, 800.0));
    let settings = Settings::default().size(Size::new(width, height)).size_limits(limits);
    // COSMIC_SINGLE_INSTANCE=0 runs a plain launch on its own too.
    if args.single() {
        cosmic::app::run_single_instance::<App>(settings, args)?;
    } else {
        cosmic::app::run::<App>(settings, args)?;
    }
    // Let host workers close their control connections, so the server drops this client at once.
    rex_backend::shutdown(Duration::from_secs(2));
    Ok(())
}

#[derive(Clone, Debug)]
enum Message {
    /// Something changed on this box: take a new snapshot of it.
    Wake(String),
    Grid(Action),
    SelectBox(String),
    OpenSession(String, String),
    Tab(String),
    TabCommand(ui::TabCommand),
    HoverOn(sidebar::Hover),
    /// Clears only the matching hover target, since entering the next row may arrive first.
    HoverOff(sidebar::Hover),
    FoldHost(String),
    FoldSession(String, String),
    OpenTab(sidebar::TabRef),
    NewTabIn(String, String),
    TabMenu(sidebar::TabRef),
    AskRenameTab(sidebar::TabRef),
    HostMenu(String),
    HostAct(sidebar::HostAct),
    PaneCommand(ui::PaneCommand),
    View(ui::ViewCommand),
    Contrast(contrast::Contrast),
    Toolbar(ui::Toolbar),
    AskCloseTab(sidebar::TabRef),
    CloseTab { id: String, session: String, window: String },
    ClosePane { id: String, session: String, block: String },
    RenameDraft(String),
    RenameTab,
    /// The close question has been readable for a moment.
    DialogArmed(u64),
    Surface(cosmic::surface::Action<Message>),
    /// A session's menu opened, on this box: its commands act on this session.
    SessionMenu(String, String),
    SessionCommand(ui::SessionCommand),
    /// Put the session at this slot in its box's list: 0 is the top.
    MoveSession { id: String, session: String, slot: usize },
    CloseSession { id: String, session: String },
    RenameSession,
    Pasted(String, String, Option<String>),
    /// Next step in Ctrl+Shift+V clipboard read chain for `(box_id, block_id)`.
    Paste(String, String, Clip),
    LinkOpened(String, Result<(), String>),
    ToggleInbox,
    CloseInbox,
    Settings(prefs::Act),
    /// Escape press (`true` when nothing in the window captured it).
    Escape(bool),
    SlideDone,
    /// Font dropdown index (0 selects the default font).
    Font(usize),
    AllFonts(bool),
    FontSize(f32),
    Vim(bool),
    OpenAtLogin(bool),
    /// Dismiss the toast if its sequence ID still matches.
    Untell(u64),
    CopyOnSelect(bool),
    CopyShine(bool),
    Panes(look::PaneLook),
    TermLook(look::TermLook),
    TabLook(look::TabLook),
    Pointer(Option<f32>),
    /// A mouse button went down (true) or came up.
    Pressed(bool),
    RevealTick,
    Window(cosmic::app::Action),
    Theme(bool, String),
    ThemesRead(Arc<[rex_backend::Theme]>),
    ThemeQuery(String),
    ImportTheme,
    ThemeFile(Result<Option<std::path::PathBuf>, String>),
    ImportGhostty(String),
    ExtendedPalette(bool, bool),
    AskRemoveTheme(String),
    RemoveTheme(String),
    /// Finish leaving copy mode after the copy animation completes.
    CopyEnd(FindKey, u64),
    Notifications(activity::Settings),
    TestNotification,
    ReadAgents,
    AgentsRead(u64, Result<Vec<rex_backend::AgentSkill>, String>),
    /// Preview and confirm a `rex skill` change with the given session-naming choice.
    AskAgents(rex_backend::SkillChange, bool),
    AgentsPreviewed(u64, Result<Vec<rex_backend::SkillStep>, String>),
    ChangeAgents,
    /// Result of a confirmed `rex skill` change, with the applied naming choice for setups.
    AgentsChanged(u64, Option<bool>, Result<Vec<rex_backend::SkillStep>, String>),
    AgentNaming(bool),
    Notified(notify::Event),
    WindowFocus(cosmic::iced::window::Id, bool),
    WindowOpened(cosmic::iced::window::Id),
    /// Window maximized, fullscreen, or tiled state (controls square corners).
    WindowSharp(cosmic::iced::window::Id, bool),
    WindowClosed(cosmic::iced::window::Id),
    /// Input or scale change tagged with its window id so Settings stays isolated from the main window.
    Heard(cosmic::iced::window::Id, Box<Message>),
    MoveBox(String, usize),
    Copy(String),
    AddBox,
    /// Result of checking/starting the local Rex server on launch (`Ok(true)` if newly started).
    LocalServer(Result<bool, String>),
    NewSession(String),
    ToggleSwitcher,
    CloseMenu,
    FocusSwitcher,
    SwitcherFilter(String),
    /// Move menu selection (-1 up, 1 down).
    MenuMove(isize),
    /// Move menu selection via Ctrl+K (-1) or Ctrl+J (1) when Vim motions are enabled.
    MenuVim(isize),
    SwitcherEnter,
    Pick(switcher::Pick),
    ToggleActivity,
    FocusActivity,
    ActivityFilter(String),
    ActivityEnter,
    ActivityMenu,
    ActivityChoose(activity_list::Choice),
    /// Dropped `text/uri-list` payload for the pane recorded by `Action::Drop`.
    Dropped(Vec<u8>),
    TogglePalette,
    FocusPalette,
    PaletteFilter(String),
    PaletteEnter,
    Run(palette::Command),
    PickRow(palette::Pick),
    FindText(FindKey, String),
    FindFocus(FindKey, bool),
    /// Step search matches (`true` = older, `false` = newer) on this pane or the focused one.
    FindStep(Option<FindKey>, bool),
    /// Enter (`false`) or Shift+Enter (`true`) in the focused find input.
    FindEnter(bool),
    FindEscape,
    CloseFind(FindKey),
    FocusFind(FindKey),
    /// App shortcut pressed while no terminal has keyboard focus.
    Key(Shortcut),
    Draft(Field, String),
    /// What the local Tailscale listed, for the add-box form.
    Tailnet(Result<Vec<TailnetMachine>, String>),
    /// Fill the add-box form with this tailnet machine's address.
    PickMachine(String),
    /// Key steps for Edit Host's SSH Key. Those that may ask something run in a terminal here.
    MakeKey,
    InstallKey,
    CheckKey,
    /// What checking this box's key found.
    /// A key check's result for box id, at the address it was checked at.
    Checked(String, String, KeyCheck),
    AskKeysOnly,
    KeysOnly,
    /// How this computer's key stands, for Edit Host's SSH Key.
    KeyStateIs(Option<KeyState>),
    AddToAgent,
    /// Scan this box's host key, to compare before trusting it.
    ScanHostKey(String),
    Scanned(u64, Result<HostKey, String>),
    TrustHostKey,
    Trusted(u64, Result<(), String>),
    /// Ask before starting this box's personal Rex server.
    AskStart(String),
    StartServer,
    StartedServer(u64, Result<Started, String>),
    /// Check that installing Rex applies to this box, then run it in a terminal here.
    InstallRex(String),
    InstallReady(String, Result<Vec<String>, String>),
    /// Readdress this box to where its server was found.
    UseEndpoint(String, String),
    SaveBox,
    CancelDialog,
    AskRemove(String),
    /// Open a host's settings page.
    HostSettings(String),
    HostField(Field, String),
    SaveHost,
    /// Drop the host's unsaved edits and go back.
    CancelHost,
    SetHostIcon(rex_backend::HostIcon),
    Remove(String),
    Ask(String, Box<Agent>),
    Asked(u64, Result<Question, String>),
    AnswerArmed(u64),
    AnswerDraft(String),
    AnswerKey(AnswerKey),
    AnswerLine,
    Answered(u64, Outcome),
    OpenAsked,
    Connect(String),
    Disconnect(String),
    /// Waiting times on screen have moved on.
    Minute,
    /// System resumed from sleep.
    Resumed,
    /// The window's screen pixels per layout pixel, from the compositor.
    Scale(f32),
    DemoTick,
    BenchDone,
    Captured(cosmic::iced::window::Screenshot),
}

/// What has the keyboard instead of the terminals.
enum Dialog {
    /// Adding a box.
    Add {
        label: String,
        address: String,
        shell: String,
        folder: String,
        error: Option<String>,
        /// The tailnet's machines, once Tailscale answers.
        tailnet: Option<Result<Vec<TailnetMachine>, String>>,
    },
    Remove(BoxConfig),
    RemoveTheme(String, String),
    Answer(Box<Answer>),
    /// Ends programs, so it asks, and Close stays inert until `armed`.
    CloseTab { config: BoxConfig, session: String, window: String, label: String, number: u64, armed: bool },
    Rename { config: BoxConfig, session: String, window: String, label: String },
    /// Ends the pane's program, so it asks, and Close stays inert until `armed`.
    ClosePane { config: BoxConfig, session: String, block: String, label: String, number: u64, armed: bool },
    /// Ends every tab in the session, so it asks, and Close stays inert until `armed`.
    CloseSession { config: BoxConfig, session: String, label: String, tabs: Option<usize>, number: u64, armed: bool },
    RenameSession { config: BoxConfig, session: String, label: String },
    /// A box's scanned host key, to compare before trusting. Trust stays inert until `armed`.
    HostKey { config: BoxConfig, number: u64, key: Option<Result<HostKey, String>>, armed: bool, trusting: bool },
    /// Starting this box's personal server, once, after the command is shown.
    Start { config: BoxConfig, number: u64, preview: Result<String, String>, running: bool, result: Option<Result<Started, String>> },
    /// Words about a step that couldn't run.
    Said { title: String, body: String },
    /// Preview and confirmation dialog for `rex skill` setup or removal.
    Agents { change: rex_backend::SkillChange, naming: bool, number: u64, steps: Option<Result<Vec<rex_backend::SkillStep>, String>>, running: bool },
    /// Turns off password login on the box, so it asks, and stays inert until `armed`.
    KeysOnly { config: BoxConfig, number: u64, armed: bool },
}

/// An open answer sheet. Results carry its number, so a late one can't land in another sheet.
struct Answer {
    number: u64,
    config: BoxConfig,
    agent: Agent,
    question: Option<Result<Question, String>>,
    /// The question has been readable for a moment.
    armed: bool,
    reply: String,
    sending: bool,
    outcome: Option<String>,
}

#[derive(Default)]
struct Switcher {
    filter: String,
    cursor: Option<switcher::Pick>,
}

/// Open Activity popover state (cursor tracks `(box_id, window_id)` across live updates).
#[derive(Default)]
struct Activity {
    filter: String,
    cursor: Option<(String, String)>,
    /// True while the filter options menu overlays the list.
    menu: bool,
}

#[derive(Default)]
struct Palette {
    filter: String,
    cursor: Option<palette::Command>,
    ask: Option<Ask>,
}

struct Ask {
    id: String,
    call_id: String,
    cursor: Option<palette::Pick>,
    ticked: Vec<String>,
    opened: Instant,
}

struct App {
    core: Core,
    args: Args,
    /// Only tells libcosmic that there is a sidebar; `nav_bar` draws it.
    nav: nav_bar::Model,
    boxes: Boxes,
    now: Vec<(String, Snapshot)>,
    /// The box on screen. Only this one draws terminals.
    current: Option<String>,
    dialog: Option<Dialog>,
    /// The box list could not be read or written.
    problem: Option<String>,
    demo: Option<Demo>,
    cache: Cache,
    metrics: Metrics,
    /// Last measured grid size for a lone pane in the main window.
    lone: Option<PaneGrid>,
    /// Active terminal font size (may differ from `base_size` during a run).
    font_size: f32,
    /// Saved (or `--font-size`) font size that Default text size resets to.
    base_size: f32,
    /// Selected font family (empty for default).
    font: String,
    font_missing: bool,
    /// COSMIC's monospace font if installed, otherwise the engine default.
    default_font: String,
    fonts: Vec<String>,
    all_fonts: bool,
    /// Active Settings window and its navigation state.
    settings_window: Option<(cosmic::iced::window::Id, prefs::Nav)>,
    /// Where Settings was when it closed, to open there again.
    settings_last: prefs::Stop,
    vim: bool,
    /// Autostart file path and current enabled state, or `None` if no home directory is available.
    login: Option<(std::path::PathBuf, bool)>,
    /// A link waiting for its box to connect and list its sessions.
    link: Option<rex_backend::SessionLink>,
    notifications: activity::Settings,
    tracker: activity::Tracker,
    activity_options: activity_list::Options,
    notifier: (flume::Sender<notify::Command>, flume::Receiver<notify::Command>),
    notified: std::collections::HashSet<notify::Target>,
    tested: Option<Result<(), String>>,
    /// Latest `rex skill status` result, or `None` while loading.
    agents: Option<Result<Vec<rex_backend::AgentSkill>, String>>,
    /// Sequence number for `rex skill status` requests to ignore stale replies.
    agents_asked: u64,
    /// Saved "Let agents name sessions" setting passed to `rex skill setup`.
    agent_naming: bool,
    focus: Vec<cosmic::iced::window::Id>,
    contrast: contrast::Contrast,
    /// Persisted settings handle (None in demo mode so screenshots stay deterministic).
    settings: Option<cosmic::cosmic_config::Config>,
    title: String,
    /// Answer sheets and close questions opened so far.
    sheets: u64,
    /// The tab whose right-click menu opened last.
    menu_tab: Option<sidebar::TabRef>,
    /// The host whose right-click menu opened last.
    menu_host: Option<String>,
    /// The sidebar row under the pointer.
    hover: Option<sidebar::Hover>,
    /// Hosts and sessions folded in the sidebar.
    folded: sidebar::Folded,
    /// What the Host settings page is editing.
    host_panel: Option<pages::HostDraft>,
    /// Main window width in layout pixels, used for responsive title bar and drawer layout.
    width: f32,
    /// Main window height in layout pixels, used to bound Activity popover height.
    height: f32,
    /// The box and session whose right-click menu opened last.
    menu_session: Option<(String, String)>,
    /// Tabs whose close was confirmed and sent, by box, until the server drops them: their
    /// programs have ended, so they are not drawn as tabs or as paused screens meanwhile.
    closing: Vec<(String, String, Instant)>,
    /// Panes whose close was confirmed and sent, by box, until the server drops them.
    closing_panes: Vec<(String, String, Instant)>,
    /// The pane whose right-click menu opened last, on the box on screen.
    menu_pane: Option<String>,
    switcher: Option<Switcher>,
    activity: Option<Activity>,
    /// Target `(box_id, block_id)` recorded on `Action::Drop` until the dropped URI list arrives.
    drop_target: Option<(String, String)>,
    palette: Option<Palette>,
    /// Last prompt call_id opened per box so each prompt opens once.
    prompted: std::collections::HashMap<String, String>,
    finds: find::Finds<FindKey>,
    toolbar: ui::Toolbar,
    /// Last active (endpoint, session_id), persisted to cosmic-config.
    last: Option<(String, String)>,
    /// A selection just made, by box, pane and revision: its text goes to the primary
    /// selection once a frame carries it.
    primary: Option<(String, String, u64)>,
    /// Error from the last copy or link open attempt, shown above the panes.
    pane_problem: Option<String>,
    /// Floating top-right toast (does not resize panes), tagged with a sequence ID so older timers
    /// never dismiss a newer toast.
    toast: Option<(u64, String)>,
    told: u64,
    copy: Option<copy::Session>,
    copy_epoch: u64,
    /// Suppresses the rest of the click gesture that exited copy mode.
    copy_click: bool,
    shine: Option<(String, grid::Shine)>,
    copy_on_select: bool,
    copy_shine: bool,
    /// Interface -> Panes settings (Terminal settings live in `metrics.term`).
    panes: look::PaneLook,
    /// Interface -> Toolbar and closing tabs settings.
    tabs: look::TabLook,
    reveal: toolbar::Reveal,
    themes: themes::Themes,
    started: Instant,
    /// Hold pane resizes until this deadline while a sidebar or drawer slide finishes.
    slide_until: Option<Instant>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Ending {
    Now,
    /// Wait for the copy animation before scrolling back.
    AfterShine,
    Ended,
}

impl App {
    /// Estimated title-bar width occupied by controls outside the tab strip.
    fn title_bar_taken(&self) -> f32 {
        let menu = if self.toolbar.sidebar() { 80.0 } else { 260.0 };
        // Inbox, Activity and command palette buttons, plus the inbox count when nonzero.
        let buttons = 3.0 * 36.0 + if self.waiting() > 0 { 24.0 } else { 0.0 };
        150.0 + menu + buttons
    }

    fn sheet(&mut self) -> Option<&mut Answer> {
        match &mut self.dialog {
            Some(Dialog::Answer(a)) => Some(a),
            _ => None,
        }
    }

    fn send_answer(&mut self, reply: Reply) -> Task<Message> {
        let Some(a) = self.sheet().filter(|a| a.armed && !a.sending && a.outcome.is_none()) else {
            return Task::none();
        };
        let Some(Ok(question)) = &a.question else { return Task::none() };
        let (number, ticket, id) = (a.number, question.ticket.clone(), a.config.id.clone());
        a.sending = true;
        let Some(asker) = self.boxes.host(&id).and_then(Host::asker) else {
            return self.update(Message::Answered(number, Outcome::NotSent("The box is disconnected".into())));
        };
        Task::perform(asker.answer(ticket, reply), move |o| {
            cosmic::Action::App(Message::Answered(number, o))
        })
    }

    fn snapshot(&self, id: &str) -> Option<&Snapshot> {
        self.now.iter().find(|(b, _)| b == id).map(|(_, s)| s)
    }
    fn here(&self) -> Option<(&BoxConfig, &Snapshot)> {
        let id = self.current.as_deref()?;
        Some((self.boxes.config(id)?, self.snapshot(id)?))
    }
    /// A tab of the box on screen whose close is on its way.
    fn closing(&self, window: &str) -> bool {
        self.current.as_deref().is_some_and(|id| self.closing_in(id, window))
    }
    /// A tab of box `id` whose close is on its way.
    fn closing_in(&self, id: &str, window: &str) -> bool {
        self.closing.iter().any(|(b, w, sent)| b == id && w == window && sent.elapsed() < CLOSE_WAIT)
    }
    fn host(&self) -> Option<&Host> {
        self.boxes.host(self.current.as_deref()?)
    }
    /// Focus state and lone-pane grid for a switch. Omits the grid when panes are hidden or
    /// sliding so switches do not send a stale size (they still claim and resize afterward).
    fn arrival(&self) -> Arrival {
        let shown = self.here().is_some_and(|(_, now)| !now.panes.is_empty() && !(now.connected && now.no_tabs));
        let grid = self.lone.filter(|_| shown && self.slide_until.is_none());
        Arrival { front: self.main_focused(), grid }
    }
    fn pane(&self, block: &str) -> Option<&PaneView> {
        self.here()?.1.panes.iter().find(|p| p.block == block)
    }

    /// Copy the pane's current selection (or copy-mode selection) to the clipboard.
    fn copy(&mut self, block: &str) -> Task<Message> {
        if self.copy.is_some() {
            // Enter copies only a selection and never starts `yy`.
            return self.copy_key(None, copy::Key::Enter);
        }
        let (Some(id), Some(frame)) = (self.current.clone(), self.pane(block).and_then(|p| p.frame.clone())) else {
            return Task::none();
        };
        self.pane_problem = frame.selection_error().map(|e| format!("Not copied: {e}"));
        let Some(text) = frame.selected_text() else { return Task::none() };
        self.shine_on(&id, grid::Shine::selection(block, &frame));
        clipboard::write(text.to_owned())
    }

    fn shine_on(&mut self, id: &str, shine: grid::Shine) -> bool {
        let shines = self.copy_shine && !shine.spans.is_empty();
        if shines {
            self.shine = Some((id.to_owned(), shine));
        }
        shines
    }

    fn pane_key(&self, pane: Option<&str>) -> Option<FindKey> {
        match pane {
            Some(block) => self.current.clone().map(|id| (id, block.to_owned())),
            None => self.focused_pane(),
        }
    }

    /// Enter copy mode on a live pane, or reclaim keyboard focus from its find bar.
    fn begin_copy(&mut self, key: FindKey) -> Task<Message> {
        if self.copy.as_ref().is_some_and(|c| c.key == key) {
            if let Some(find) = self.finds.get_mut(&key) {
                find.focused = false;
            }
            return self.unfocus();
        }
        if !self.panes().iter().any(|p| p.block == key.1 && p.live() && p.frame.is_some()) {
            self.pane_problem = Some("Copy mode needs a connected terminal with something in it.".to_owned());
            return Task::none();
        }
        let ended = self.end_copy(Ending::Now);
        self.pane_problem = None;
        self.copy_epoch += 1;
        let session = copy::Session::new(key, self.copy_epoch);
        let begun = self.send_copy(&session.key, session.epoch, CopyOp::Begin, None);
        if let Some(find) = self.finds.get_mut(&session.key) {
            find.focused = false;
        }
        self.copy = Some(session);
        Task::batch([ended, begun, self.unfocus()])
    }

    fn send_copy(&mut self, key: &FindKey, epoch: u64, op: CopyOp, rows: Option<u16>) -> Task<Message> {
        if let Some(demo) = &mut self.demo {
            let yank = demo.copy_mode(&key.1, epoch, op);
            return yank.map_or_else(Task::none, |yank| self.yanked(&key.0, yank));
        }
        if let Some(host) = self.boxes.host(&key.0) {
            host.copy_mode(&key.1, epoch, op, rows);
        }
        Task::none()
    }

    /// Write yanked copy-mode text to the clipboard and primary selection while its box is shown.
    fn yanked(&self, id: &str, yank: Yank) -> Task<Message> {
        if self.current.as_deref() != Some(id) || yank.text.is_empty() {
            return Task::none();
        }
        Task::batch([clipboard::write_primary(yank.text.clone()), clipboard::write(yank.text)])
    }

    fn end_copy(&mut self, ending: Ending) -> Task<Message> {
        let Some(c) = self.copy.take() else { return Task::none() };
        // A bar open before copy mode stays, its matches with it.
        let act = if c.opened_search { self.finds.close(&c.key) } else { None };
        let closed = act.map_or_else(Task::none, |act| self.find_act(&c.key, act));
        let end = match ending {
            Ending::Now => self.send_copy(&c.key, c.epoch, CopyOp::End, None),
            Ending::AfterShine => {
                let (key, epoch) = (c.key, c.epoch);
                Task::perform(rex_backend::pause(grid::SHINE), move |()| {
                    cosmic::Action::App(Message::CopyEnd(key.clone(), epoch))
                })
            }
            Ending::Ended => Task::none(),
        };
        Task::batch([closed, end])
    }

    /// Exit copy mode if its pane disappears, loses focus/link, or ended it in the backend.
    fn reconcile_copy(&mut self) -> Task<Message> {
        let Some(c) = &self.copy else { return Task::none() };
        let pane = (self.current.as_ref() == Some(&c.key.0))
            .then(|| self.panes().into_iter().find(|p| p.block == c.key.1))
            .flatten();
        match pane {
            Some(p) if p.copy_ended >= c.epoch => self.end_copy(Ending::Ended),
            Some(p) if p.focused && p.live() && p.frame.is_some() => Task::none(),
            _ => self.end_copy(Ending::Now),
        }
    }

    fn copy_key(&mut self, block: Option<&str>, key: copy::Key) -> Task<Message> {
        self.copy_key_rows(block, key, None)
    }

    fn copy_key_rows(&mut self, block: Option<&str>, key: copy::Key, rows: Option<u16>) -> Task<Message> {
        let Some(c) = self.copy.as_mut().filter(|c| block.is_none_or(|b| b == c.key.1)) else { return Task::none() };
        let effects = c.press(key);
        let (key, epoch) = (c.key.clone(), c.epoch);
        let mut tasks = Vec::new();
        let mut shone = false;
        for effect in effects {
            match effect {
                copy::Effect::Op(op) => {
                    if matches!(op, CopyOp::Yank | CopyOp::YankLine(_)) {
                        shone = self.shine_yank(&key, op);
                    }
                    tasks.push(self.send_copy(&key, epoch, op, rows));
                }
                copy::Effect::Exit => tasks.push(self.end_copy(if shone { Ending::AfterShine } else { Ending::Now })),
                copy::Effect::Search(_) => {
                    if self.finds.bar(&key).is_none()
                        && let Some(c) = &mut self.copy
                    {
                        c.opened_search = true;
                    }
                    let act = self.finds.fresh(key.clone());
                    tasks.push(self.find_act(&key, find::Act::Search(String::new())));
                    tasks.push(self.find_act(&key, act));
                }
                copy::Effect::Again { older, count } => tasks.push(self.copy_again(&key, epoch, older, count)),
            }
        }
        Task::batch(tasks)
    }

    /// Start the copy animation over the current selection or yanked lines.
    fn shine_yank(&mut self, key: &FindKey, op: CopyOp) -> bool {
        let Some(frame) = self.panes().into_iter().find(|p| p.block == key.1).and_then(|p| p.frame) else { return false };
        let shine = match (op, frame.copy()) {
            (CopyOp::YankLine(count), Some(view)) => {
                grid::Shine::lines(&key.1, &frame, usize::from(view.cursor.1), count as usize)
            }
            _ => grid::Shine::selection(&key.1, &frame),
        };
        self.shine_on(&key.0, shine)
    }

    /// Handle `n`/`N` in copy mode, reopening the last search if needed.
    fn copy_again(&mut self, key: &FindKey, epoch: u64, older: bool, count: u32) -> Task<Message> {
        if self.finds.query(key).is_some() {
            let steps: Vec<_> = (0..count).map(|_| self.find_act(key, find::Act::Step(older))).collect();
            return Task::batch(steps);
        }
        let Some(act) = self.finds.again(key) else { return Task::none() };
        if let Some(c) = &mut self.copy {
            c.opened_search = true;
        }
        let mut tasks = vec![self.find_act(key, act), self.send_copy(key, epoch, CopyOp::ToMatch, None)];
        // Search starts on the newest match, so stepping upward already covers the first match.
        let extra = if older { count.saturating_sub(1) } else { count };
        tasks.extend((0..extra).map(|_| self.find_act(key, find::Act::Step(older))));
        Task::batch(tasks)
    }

    fn copy_on(&self, id: &str, block: &str) -> bool {
        self.copy.as_ref().is_some_and(|c| c.key.0 == id && c.key.1 == block)
    }

    fn copy_here(&self, block: &str) -> bool {
        self.current.as_deref().is_some_and(|id| self.copy_on(id, block))
    }

    /// Confirm a copy-mode search on Enter, moving the cursor to the match or closing if empty.
    fn confirm_copy_search(&mut self, key: FindKey) -> Task<Message> {
        let Some(text) = self.finds.query(&key).map(str::to_owned) else {
            self.search_closed(&key);
            let act = self.finds.close(&key);
            return act.map_or_else(Task::none, |act| self.find_act(&key, act));
        };
        if let Some(find) = self.finds.get_mut(&key) {
            find.last = text;
            find.focused = false;
        }
        Task::batch([self.unfocus(), self.copy_op(CopyOp::ToMatch)])
    }

    fn search_closed(&mut self, key: &FindKey) {
        if let Some(c) = self.copy.as_mut().filter(|c| c.key == *key) {
            c.opened_search = false;
        }
    }

    fn copy_op(&mut self, op: CopyOp) -> Task<Message> {
        let Some((key, epoch)) = self.copy.as_ref().map(|c| (c.key.clone(), c.epoch)) else { return Task::none() };
        self.send_copy(&key, epoch, op, None)
    }

    /// Sync a completed pointer selection to primary selection and (when enabled) the clipboard.
    fn offer_primary(&mut self) -> Task<Message> {
        let Some((id, block, revision)) = self.primary.clone() else { return Task::none() };
        let Some(frame) = self
            .snapshot(&id)
            .and_then(|s| s.panes.iter().find(|p| p.block == block))
            .and_then(|p| p.frame.clone())
        else {
            self.primary = None;
            return Task::none();
        };
        if frame.selection_revision() < revision {
            return Task::none();
        }
        self.primary = None;
        let Some(text) = frame.selected_text() else { return Task::none() };
        let primary = clipboard::write_primary(text.to_owned());
        // Only write the clipboard while this window is focused, matching the core.
        if !self.copy_on_select || !self.main_focused() {
            return primary;
        }
        self.shine_on(&id, grid::Shine::selection(&block, &frame));
        Task::batch([primary, clipboard::write(text.to_owned())])
    }

    /// Take new snapshots of every box.
    fn refresh(&mut self) -> Task<Message> {
        if self.demo.is_some() {
            return Task::none();
        }
        self.boxes.pause_stuck();
        self.sync_listing();
        self.now = self.boxes.snapshots();
        self.track_all();
        let mut forgot = false;
        for (id, now) in &self.now {
            if now.connected && !now.sessions.is_empty() {
                let listed: Vec<&str> = now.sessions.iter().map(|s| s.id.as_str()).collect();
                forgot |= self.folded.keep(id, &listed);
            }
        }
        if forgot {
            self.save_folds();
        }
        // Here too: with no box left, no `requests` runs to see its prompt go.
        self.drop_stale_ask();
        let ids: Vec<String> = self.now.iter().map(|(id, _)| id.clone()).collect();
        let requests: Vec<Task<Message>> = ids.iter().map(|id| self.requests(id)).collect();
        let keep: Vec<String> =
            self.here().map_or_else(Vec::new, |(_, s)| s.panes.iter().map(|p| p.block.clone()).collect());
        self.cache.retain(|block| keep.iter().any(|b| b == block));
        self.forget_closes();
        Task::batch(requests.into_iter().chain([self.retitle()]))
    }

    /// Forget a close once the server has dropped the tab or pane, or has had long enough to, so
    /// one brought back by Undo close shows at once.
    fn forget_closes(&mut self) {
        let now = &self.now;
        self.closing.retain(|(id, window, sent)| {
            sent.elapsed() < CLOSE_WAIT
                && now.iter().any(|(b, s)| {
                    let listed = s.sessions.iter().filter_map(|x| x.tabs.as_deref()).flatten();
                    b == id && s.tabs.iter().chain(listed).any(|t| &t.id == window)
                })
        });
        self.closing_panes.retain(|(id, block, sent)| {
            sent.elapsed() < CLOSE_WAIT
                && now.iter().any(|(b, s)| b == id && s.panes.iter().any(|p| &p.block == block))
        });
    }

    /// Session, then box: what Alt-Tab and the workspace overview show.
    fn retitle(&mut self) -> Task<Message> {
        let title = self.here().map_or_else(
            || "cosmic-rex".to_owned(),
            |(c, s)| match s.sessions.iter().find(|x| Some(&x.id) == s.session.as_ref()) {
                Some(session) => format!("{} · {} · cosmic-rex", session.label, c.label),
                None => format!("{} · cosmic-rex", c.label),
            },
        );
        if title == self.title {
            return Task::none();
        }
        let Some(window) = self.core.main_window_id() else { return Task::none() };
        self.title.clone_from(&title);
        self.set_window_title(title, window)
    }

    /// Run an interactive command in an in-app terminal pane, creating the local shell box if needed.
    fn run_here(&mut self, label: &str, program: Vec<String>) -> Task<Message> {
        let here = self.boxes.iter().find(|c| c.is_local()).map(|c| c.id.clone());
        let id = match here {
            Some(id) => id,
            None => {
                let added = BoxConfig::new("", rex_backend::LOCAL, &self.boxes.configs())
                    .and_then(|new| {
                        let id = new.id.clone();
                        self.boxes.add(new).map(|()| id)
                    });
                match added {
                    Ok(id) => id,
                    Err(e) => return self.key_said(KeyCheck::Fails(e)),
                }
            }
        };
        self.connect(&id, None);
        let Some(host) = self.boxes.host(&id) else { return Task::none() };
        host.run(label, program);
        self.dialog = None;
        // Show the terminal in the main window while leaving Settings open.
        let raised = self.core.main_window_id().map_or_else(Task::none, |main| self.raise(main));
        let shown = self.show_box(&id);
        Task::batch([raised, shown, self.refresh()])
    }

    /// Connect this box again now, after a step that may have fixed it.
    fn reconnect(&mut self, id: &str) {
        match self.boxes.host(id) {
            Some(host) => host.reconnect(),
            None => self.connect(id, None),
        }
    }

    /// Put words on the Host settings page's SSH key section.
    fn key_said(&mut self, said: KeyCheck) -> Task<Message> {
        match &mut self.host_panel {
            Some(panel) => (panel.checking, panel.check) = (false, Some(said)),
            None => {
                if let KeyCheck::Fails(body) = said {
                    self.dialog = Some(Dialog::Said { title: "That didn't start".into(), body });
                }
            }
        }
        Task::none()
    }

    /// The host the Host settings page is open on.
    fn panel_host(&self) -> Option<BoxConfig> {
        self.boxes.config(&self.host_panel.as_ref()?.id).cloned()
    }

    /// Open host `id`'s settings, its address drafted as `address` if given.
    fn host_settings(&mut self, id: &str, address: Option<String>) -> Task<Message> {
        let Some(stop) = self.boxes.config(id).map(prefs::Stop::host) else { return Task::none() };
        let drafted = self.draft_host(id, address);
        Task::batch([drafted, self.prefs(prefs::Act::Open(Some(stop)))])
    }

    /// Start editing host `id` on its settings page, unless that is what is being edited and no
    /// new `address` is given, and read whether the SSH key is ready.
    fn draft_host(&mut self, id: &str, address: Option<String>) -> Task<Message> {
        let Some(config) = self.boxes.config(id) else { return Task::none() };
        if address.is_none() && self.host_panel.as_ref().is_some_and(|p| p.id == id) {
            return Task::none();
        }
        let mut draft = pages::HostDraft::of(config);
        if let Some(address) = address {
            draft.address = address;
        }
        let ssh = config.is_ssh();
        self.host_panel = Some(draft);
        if !ssh {
            return Task::none();
        }
        Task::perform(rex_backend::key_state(), |state| cosmic::Action::App(Message::KeyStateIs(state)))
    }

    /// Connect box `id` if it has no connection. One off screen sends no frames until shown.
    fn connect(&mut self, id: &str, session: Option<String>) {
        self.boxes.connect(id, session);
        if let Some(host) = self.boxes.host(id) {
            host.set_visible(self.current.as_deref() == Some(id));
        }
    }

    fn show_box(&mut self, id: &str) -> Task<Message> {
        if self.current.as_deref() != Some(id) {
            if let Some(host) = self.host() {
                host.set_visible(false);
            }
            self.current = Some(id.to_owned());
            if let Some(host) = self.host() {
                host.set_visible(true);
            }
            self.track_all();
        }
        Task::batch([self.reconcile_copy(), self.retitle()])
    }

    fn panes(&self) -> Vec<PaneView> {
        match &self.demo {
            Some(demo) => demo.panes(),
            None => self.here().map_or_else(Vec::new, |(_, s)| s.panes.clone()),
        }
    }

    fn waiting(&self) -> usize {
        self.now
            .iter()
            .flat_map(|(_, s)| &s.agents)
            .filter(|a| matches!(a.state, AgentState::Blocked | AgentState::Error))
            .count()
    }

    /// Diff box `id`'s tab activity, dismiss seen notifications, and send new ones.
    fn track(&mut self, id: &str) {
        if self.demo.is_some() {
            return;
        }
        let Some(at) = self.now.iter().position(|(b, _)| b == id) else { return };
        // Drain one-shot bells and program notices so snapshots don't replay them.
        let bells = std::mem::take(&mut self.now[at].1.bells);
        let notices = std::mem::take(&mut self.now[at].1.notices);
        let now = &self.now[at].1;
        let in_front = self.main_focused() && self.current.as_deref() == Some(id);
        let seen = |session: &str, window: &str| {
            in_front && now.session.as_deref() == Some(session) && now.tab.as_deref() == Some(window)
        };
        let (news, in_sight) = self.tracker.track(id, now, &bells, |t| seen(&t.session, &t.window));
        let machine = self.tracker.machine(id, now.connected, now.problem.as_ref(), in_front);
        let session = now.session.clone().unwrap_or_default();
        let label = self.boxes.config(id).map_or("", |c| c.label.as_str());
        let mut notes: Vec<_> = news.iter().filter_map(|n| activity::note(n, id, label, self.notifications)).collect();
        for notice in notices.iter().filter(|n| !n.window.as_deref().is_some_and(|w| seen(&n.session, w))) {
            if let Some(note) = activity::program_note(notice, id, label, self.notifications)
                && self.tracker.allow_program(Instant::now())
            {
                notes.push(note);
            }
        }
        let mut closed: Vec<_> = in_sight.into_iter().map(|window| notify::Target::tab(id, &session, &window)).collect();
        match machine {
            activity::Machine::NeedsYou(problem) => notes.extend(activity::machine_note(&problem, id, label, self.notifications)),
            activity::Machine::Fixed => closed.push(notify::Target::machine(id)),
            activity::Machine::Same if in_front => closed.push(notify::Target::machine(id)),
            activity::Machine::Same => {}
        }
        for target in closed {
            if self.notified.remove(&target) {
                let _ = self.notifier.0.send(notify::Command::Seen(target));
            }
        }
        for note in notes {
            self.notified.extend(note.target.clone());
            let _ = self.notifier.0.send(notify::Command::Send(note));
        }
    }

    fn track_all(&mut self) {
        // Only the active box in a focused window claims pane sizes.
        for c in self.boxes.iter() {
            if let Some(host) = self.boxes.host(&c.id) {
                host.set_in_front(self.main_focused() && self.current.as_ref() == Some(&c.id));
            }
        }
        let now = &self.now;
        self.tracker.retain(|b| now.iter().any(|(id, _)| id == b));
        let ids: Vec<String> = self.now.iter().map(|(id, _)| id.clone()).collect();
        for id in ids {
            self.track(&id);
        }
    }

    /// Every box's agents as one queue.
    fn inbox(&self) -> Vec<(&BoxConfig, &Snapshot, &Agent)> {
        let mut all: Vec<_> = self
            .now
            .iter()
            .filter_map(|(id, s)| Some((self.boxes.config(id)?, s)))
            .flat_map(|(c, s)| s.agents.iter().map(move |a| (c, s, a)))
            .collect();
        all.sort_by(|a, b| Agent::by_urgency(a.2, b.2));
        all
    }

    fn activity_boxes(&self) -> Vec<(&str, &str, &Snapshot)> {
        self.now.iter().filter_map(|(id, s)| Some((id.as_str(), self.boxes.config(id)?.label.as_str(), s))).collect()
    }

    fn activity_sections<'a>(
        &self,
        boxes: &[(&'a str, &'a str, &'a Snapshot)],
        filter: &str,
    ) -> Vec<activity_list::Section<'a>> {
        let unseen = |id: &str, window: &str| self.tracker.unseen(id, window);
        activity_list::sections(boxes, unseen, &self.activity_options, filter, Instant::now())
    }

    fn shortcut(&mut self, shortcut: Shortcut) -> Task<Message> {
        self.shortcut_on(shortcut, None)
    }

    /// Handle one step of Ctrl+Shift+V in Rex's priority order: copied files, then text, then image.
    /// File and image uploads only run while nothing covers the panes.
    fn paste(&mut self, id: String, block: String, clip: Clip) -> Task<Message> {
        let Some(host) = self.boxes.host(&id) else { return Task::none() };
        match clip {
            Clip::Files(Some(list)) => match uris::paths(&list) {
                Ok(paths) if paths.is_empty() => return read_clip(id, block, Clip::Text(None)),
                found if self.takes_drops() => self.send_files(&id, &block, found),
                _ => {}
            },
            Clip::Files(None) => return read_clip(id, block, Clip::Text(None)),
            Clip::Text(Some(text)) if !text.is_empty() => host.paste(&block, text),
            Clip::Text(_) => return read_clip(id, block, Clip::Image(None)),
            Clip::Image(Some(offered)) if self.takes_drops() => {
                let refused = match Arc::unwrap_or_clone(offered).image() {
                    Ok((name, bytes)) => (!host.upload_bytes(&block, name, bytes)).then(|| {
                        let why = if host.is_local() { "Pasting an image needs a Rex server." } else { NOT_LIVE };
                        why.to_owned()
                    }),
                    Err(why) => Some(why),
                };
                if refused.is_some() {
                    self.pane_problem = refused;
                }
            }
            Clip::Image(_) => {}
        }
        Task::none()
    }

    /// Whether file drops and file/image pastes are accepted (no dialog, popup, or copy mode active).
    fn takes_drops(&self) -> bool {
        !self.covered() && self.copy.is_none()
    }

    /// Show a temporary floating toast at the top of the window.
    fn tell(&mut self, note: &str) -> Task<Message> {
        self.told += 1;
        let n = self.told;
        self.toast = Some((n, note.to_owned()));
        Task::perform(rex_backend::pause(NOTE_TIME), move |()| cosmic::Action::App(Message::Untell(n)))
    }

    /// Open a `rex://session` link on the saved box it names, connecting that box first if needed.
    fn open_link(&mut self, text: &str) -> Task<Message> {
        let link = match self.boxes.read_link(text) {
            Ok(link) => link,
            Err(body) => {
                self.dialog = Some(Dialog::Said { title: LINK_FAILED.into(), body });
                return Task::none();
            }
        };
        let id = link.box_id.clone();
        let fresh = self.boxes.host(&id).is_none();
        self.connect(&id, Some(link.session.clone()));
        self.link = Some(link);
        if fresh {
            let shown = self.show_box(&id);
            return Task::batch([shown, self.refresh()]);
        }
        self.follow_link(&id)
    }

    /// Open the pending link's session (and tab) once box `id` connects.
    fn follow_link(&mut self, id: &str) -> Task<Message> {
        if !self.link.as_ref().is_some_and(|l| l.box_id == id) {
            return Task::none();
        }
        let Some(now) = self.snapshot(id).filter(|s| s.connected) else { return Task::none() };
        let open = self.link.as_ref().is_some_and(|l| now.sessions.iter().any(|s| s.id == l.session));
        let Some(link) = self.link.take() else { return Task::none() };
        if !open {
            let body = "That session is no longer open.".to_owned();
            self.dialog = Some(Dialog::Said { title: LINK_FAILED.into(), body });
            return Task::none();
        }
        match (link.tab, self.boxes.host(id)) {
            (Some(tab), Some(host)) => {
                host.open(link.session, Some(tab), self.arrival());
                self.show_box(id)
            }
            _ => self.update(Message::OpenSession(id.to_owned(), link.session)),
        }
    }

    /// Copy a link to `session`, or its tab `window`, on box `id`.
    fn copy_link(&mut self, id: &str, session: &str, window: Option<&str>) -> Task<Message> {
        match self.boxes.config(id).and_then(|c| c.session_link(session, window)) {
            Some(link) => {
                let told = self.tell(if window.is_some() { "Copied tab link." } else { "Copied session link." });
                Task::batch([clipboard::write(link), told])
            }
            None => self.tell("This session can't be named in a link."),
        }
    }

    /// True when a dialog or popup covers the panes.
    fn covered(&self) -> bool {
        self.modal() || self.switcher.is_some() || self.palette_shown() || self.activity.is_some()
    }

    /// Whether a modal dialog is open (shown in both windows).
    fn modal(&self) -> bool {
        self.dialog.is_some()
    }

    fn settings_id(&self) -> Option<cosmic::iced::window::Id> {
        self.settings_window.as_ref().map(|(id, _)| *id)
    }

    /// True when a non-Settings window (main window or its popup) has keyboard focus.
    fn main_focused(&self) -> bool {
        self.focus.iter().any(|w| Some(*w) != self.settings_id())
    }

    /// Bring window `id` forward, requesting a Wayland activation token from the focused window.
    fn raise(&self, id: cosmic::iced::window::Id) -> Task<Message> {
        use cosmic::iced::platform_specific::shell::commands::activation;
        let token = activation::request_token(Some(Self::APP_ID.into()), self.focus.last().copied());
        let activate = token.then(move |token| token.map_or_else(Task::none, |token| activation::activate(id, token)));
        Task::batch([cosmic::iced::window::gain_focus(id), activate])
    }

    /// Focus Settings search and clear main-window find focus (widget focus operations reach all windows).
    fn focus_search(&mut self) -> Task<Message> {
        self.finds.blur();
        widget::text_input::focus(prefs::search_id())
    }

    /// Focus a main-window text field and clear Settings search typing state.
    fn focus_field(&mut self, id: widget::Id) -> Task<Message> {
        self.search_lost();
        widget::text_input::focus(id)
    }

    /// Clear text-input focus across all windows so keystrokes return to terminals.
    fn unfocus(&mut self) -> Task<Message> {
        use cosmic::iced::{core::widget::operation::focusable, runtime};
        self.search_lost();
        runtime::task::effect(runtime::Action::widget(focusable::unfocus()))
    }

    fn search_lost(&mut self) {
        if let Some((_, nav)) = &mut self.settings_window {
            nav.set_typing(false);
        }
    }

    /// Clear Settings state and drop its window from the focus list when closing or closed.
    fn settings_closed(&mut self) {
        if let Some((id, nav)) = self.settings_window.take() {
            self.settings_last = nav.at().clone();
            self.host_panel = None;
            self.focus.retain(|w| *w != id);
            self.track_all();
        }
    }

    fn send_files(&mut self, id: &str, block: &str, paths: Result<Vec<std::path::PathBuf>, String>) {
        match paths {
            Ok(paths) if paths.is_empty() => {}
            Ok(paths) => {
                if !self.boxes.host(id).is_some_and(|host| host.upload(block, paths)) {
                    self.pane_problem = Some(NOT_LIVE.to_owned());
                }
            }
            Err(why) => self.pane_problem = Some(why),
        }
    }

    /// On `pane` if given, else on the pane with the keyboard.
    fn shortcut_on(&mut self, shortcut: Shortcut, pane: Option<&str>) -> Task<Message> {
        match shortcut {
            Shortcut::Sessions => return self.update(Message::ToggleSwitcher),
            Shortcut::Palette => return self.update(Message::TogglePalette),
            Shortcut::NewSession => {
                let pick = self.menu("").new_session();
                return self.pick(pick);
            }
            // Open session n when the switcher is open, otherwise switch to tab n.
            Shortcut::Number(n) if self.switcher.is_some() => {
                let pick = switcher::numbered(&self.rows(), n);
                return self.pick(pick);
            }
            Shortcut::Number(n) => {
                let tab = self.here().and_then(|(_, now)| {
                    let mut open = now.tabs.iter().filter(|t| !self.closing(&t.id));
                    open.nth(usize::from(n).checked_sub(1)?).map(|t| t.id.clone())
                });
                return tab.map_or_else(Task::none, |window| self.update(Message::Tab(window)));
            }
            Shortcut::Agents => return self.update(Message::ToggleInbox),
            Shortcut::RevealToolbar => {
                self.reveal.toggle(self.tabs.toolbar);
                return Task::none();
            }
            Shortcut::FontBigger => return self.update(Message::View(ui::ViewCommand::Bigger)),
            Shortcut::FontSmaller => return self.update(Message::View(ui::ViewCommand::Smaller)),
            Shortcut::FontReset => return self.update(Message::View(ui::ViewCommand::Reset)),
            Shortcut::Find => {
                let Some(key) = self.pane_key(pane) else { return Task::none() };
                // Reuse copy-mode `/` search.
                if self.copy_on(&key.0, &key.1) {
                    return self.copy_key(Some(&key.1), copy::Key::Char('/'));
                }
                let act = self.finds.open(key.clone());
                return self.find_act(&key, act);
            }
            Shortcut::CopyMode => {
                return self.pane_key(pane).map_or_else(Task::none, |key| self.begin_copy(key));
            }
            Shortcut::Copy if self.copy.is_some() => return self.copy(""),
            // Ignore paste while in copy mode.
            Shortcut::Paste if self.copy.is_some() => return Task::none(),
            Shortcut::TabAcross(next) => return self.tab_across(next),
            // Open palette for pane actions since libcosmic context menus require a click.
            Shortcut::PaneMenu => return self.update(Message::TogglePalette),
            Shortcut::Settings => return self.prefs(prefs::Act::Open(None)),
            // Above layout has no sidebar.
            Shortcut::Sidebar => {
                if self.toolbar.sidebar() {
                    return self.slide(Core::nav_bar_toggle);
                }
                return Task::none();
            }
            _ => {}
        }
        let Some((config, now)) = self.here() else { return Task::none() };
        let (Some(host), Some(session)) = (self.host(), now.session.as_deref()) else { return Task::none() };
        let block = pane.or(now.focused());
        // New tabs inherit the focused pane's folder, or use the server's default if the session has no tabs.
        if shortcut == Shortcut::NewTab {
            host.new_tab(session, block);
            return Task::none();
        }
        let Some(block) = block else { return Task::none() };
        match shortcut {
            Shortcut::Copy => {
                let block = block.to_owned();
                return self.copy(&block);
            }
            // Bound to the box and pane focused now, not whichever is when the read returns.
            Shortcut::Paste => return read_clip(config.id.clone(), block.to_owned(), Clip::Files(None)),
            Shortcut::Zoom => host.zoom(session, block),
            Shortcut::ClosePane => {
                // The session's only pane is closed with its tab or the session, never here.
                if now.tab_panes > 1 || now.tabs.len() > 1 {
                    let label = now.panes.iter().find(|p| p.block == block).map_or_else(String::new, |p| p.title.clone());
                    let (config, session, block) = (config.clone(), session.to_owned(), block.to_owned());
                    if !self.tabs.confirm_close {
                        return self.update(Message::ClosePane { id: config.id, session, block });
                    }
                    self.sheets += 1;
                    let number = self.sheets;
                    self.dialog = Some(Dialog::ClosePane { config, session, block, label, number, armed: false });
                    // Long enough that a click meant for the button can't land on Close.
                    return Task::perform(rex_backend::pause(Duration::from_millis(300)), move |()| {
                        cosmic::Action::App(Message::DialogArmed(number))
                    });
                }
            }
            Shortcut::SplitRight => host.split(session, block, Split::Right),
            Shortcut::SplitDown => host.split(session, block, Split::Down),
            Shortcut::Tab(next) => {
                let open: Vec<&str> = (now.tabs.iter()).filter(|t| !self.closing(&t.id)).map(|t| t.id.as_str()).collect();
                let window = now.tab.as_deref().and_then(|tab| nav::beside(&open, tab, next)).map(str::to_owned);
                return window.map_or_else(Task::none, |window| self.update(Message::Tab(window)));
            }
            Shortcut::MoveTab(right) => {
                let order: Vec<&str> = now.tabs.iter().map(|t| t.id.as_str()).collect();
                if let Some(window) = now.tab.as_deref()
                    && let Some(before) = nav::moved(&order, window, right)
                {
                    host.move_tab(session, window, before.as_deref());
                }
            }
            Shortcut::FocusPane(side) => host.focus_side(session, block, side),
            Shortcut::Page(down) => host.scroll(block, if down { PAGE } else { -PAGE }),
            // Exit copy mode before jumping prompts.
            Shortcut::Prompt(older) => {
                let block = block.to_owned();
                let ended = self.end_copy(Ending::Now);
                if let Some(host) = self.host() {
                    host.prompt_step(&block, older);
                }
                return ended;
            }
            Shortcut::Reconnect => host.reconnect_pane(block),
            Shortcut::Agents
            | Shortcut::FontBigger
            | Shortcut::FontSmaller
            | Shortcut::FontReset
            | Shortcut::Sessions
            | Shortcut::Palette
            | Shortcut::NewSession
            | Shortcut::Find
            | Shortcut::Number(_)
            | Shortcut::CopyMode
            | Shortcut::TabAcross(_)
            | Shortcut::PaneMenu
            | Shortcut::Settings
            | Shortcut::Sidebar
            | Shortcut::RevealToolbar
            | Shortcut::NewTab => {}
        }
        Task::none()
    }

    fn focused_pane(&self) -> Option<FindKey> {
        let id = self.current.clone()?;
        let block = self.panes().into_iter().find(|p| p.focused)?.block;
        Some((id, block))
    }

    /// The find bar with the keyboard, while its pane is on screen with nothing over it.
    fn find_focused(&self) -> Option<&FindKey> {
        let key = self.finds.holding()?;
        (!self.covered() && self.current.as_ref() == Some(&key.0) && self.shows_pane(&key.1)).then_some(key)
    }

    fn shows_pane(&self, block: &str) -> bool {
        match &self.demo {
            Some(demo) => demo.shows(block),
            None => self.here().is_some_and(|(_, s)| s.panes.iter().any(|p| p.block == block)),
        }
    }

    fn find_act(&mut self, key: &FindKey, act: find::Act) -> Task<Message> {
        match (act, &mut self.demo) {
            (find::Act::Focus, _) => return self.focus_field(find_input(key)),
            (find::Act::Search(text), Some(demo)) => demo.search(&key.1, &text),
            (find::Act::Step(older), Some(demo)) => demo.search_step(&key.1, older),
            (find::Act::Search(text), None) => {
                if let Some(host) = self.boxes.host(&key.0) {
                    host.search(&key.1, &text);
                }
            }
            (find::Act::Step(older), None) => {
                if let Some(host) = self.boxes.host(&key.0) {
                    host.search_step(&key.1, older);
                }
            }
        }
        Task::none()
    }

    fn find_step(&mut self, key: Option<FindKey>, older: bool) -> Task<Message> {
        let Some(key) = key.or_else(|| self.focused_pane()) else { return Task::none() };
        let act = self.finds.step(key.clone(), older);
        self.find_act(&key, act)
    }

    /// Cycle tabs across all connected boxes (unfocused sessions count as a single stop).
    fn tab_across(&mut self, next: bool) -> Task<Message> {
        let mut stops = Vec::new();
        for config in self.configs() {
            let Some(now) = self.snapshot(&config.id).filter(|s| s.connected) else { continue };
            let here = self.current.as_ref() == Some(&config.id);
            for session in &now.sessions {
                let stop = |window| nav::Stop { id: config.id.clone(), session: session.id.clone(), window };
                if now.session.as_ref() == Some(&session.id) && !now.tabs.is_empty() {
                    let open = now.tabs.iter().filter(|t| !(here && self.closing(&t.id)));
                    stops.extend(open.map(|t| stop(Some(t.id.clone()))));
                } else {
                    stops.push(stop(None));
                }
            }
        }
        let current = self.here().and_then(|(config, now)| {
            Some(nav::Stop { id: config.id.clone(), session: now.session.clone()?, window: now.tab.clone() })
        });
        let Some(to) = nav::across(&stops, current.as_ref(), next).cloned() else { return Task::none() };
        match to.window {
            Some(window) if current.is_some_and(|c| c.id == to.id && c.session == to.session) => {
                self.update(Message::Tab(window))
            }
            Some(window) => self.update(Message::OpenTab(sidebar::TabRef { id: to.id, session: to.session, window })),
            None => self.update(Message::OpenSession(to.id, to.session)),
        }
    }

    fn rows(&self) -> Vec<ui::BoxRow<'_>> {
        self.configs().map(|config| ui::BoxRow { now: self.snapshot(&config.id), config }).collect()
    }

    fn menu(&self, filter: &str) -> switcher::Menu<'_> {
        switcher::Menu::new(&self.rows(), self.current.as_deref(), filter)
    }

    fn commands(&self, filter: &str) -> Vec<palette::Entry> {
        let now = self.here().map(|(_, now)| now);
        let cx = palette::Context {
            shown: now.is_some(),
            session: now.is_some_and(|now| now.connected && now.session.is_some()),
            pane: self.can_open_tab(),
            toolbar: self.toolbar,
            undo: now.is_some_and(Snapshot::can_undo_close),
            reveal: self.tabs.toolbar != look::ToolbarBehavior::Always,
            earlier: self.here_beside(false),
            later: self.here_beside(true),
        };
        let actions = now.map(|now| now.actions.as_slice()).unwrap_or_default();
        palette::matching(palette::entries(cx, actions), filter)
    }

    /// True when the palette is visible (a stale prompt renders nothing and must not capture keys).
    fn palette_shown(&self) -> bool {
        self.palette.as_ref().is_some_and(|open| open.ask.is_none() || self.asked().is_some())
    }

    fn asked(&self) -> Option<(&Ask, &rex_backend::Asked)> {
        let ask = self.palette.as_ref()?.ask.as_ref()?;
        let asked = self.snapshot(&ask.id)?.prompt.as_ref().filter(|a| a.prompt.call_id == ask.call_id)?;
        Some((ask, asked))
    }

    fn pick_rows(&self) -> Vec<palette::Pick> {
        let (Some(open), Some((_, asked))) = (self.palette.as_ref(), self.asked()) else { return Vec::new() };
        match &asked.prompt.kind {
            PromptKind::Input => vec![palette::Pick::Typed],
            PromptKind::Pick { multiple, allow_other, items } => {
                palette::pick_rows(items, &open.filter, *multiple, *allow_other)
            }
        }
    }

    fn answer(&mut self, answer: PromptAnswer) {
        let Some(ask) = self.palette.take().and_then(|open| open.ask) else { return };
        if let Some(host) = self.boxes.host(&ask.id) {
            host.answer(&ask.call_id, answer);
        }
    }

    fn close_palette(&mut self) {
        self.answer(PromptAnswer::Cancelled);
        self.palette = None;
    }

    fn choose(&mut self, pick: palette::Pick) {
        let Some((_, asked)) = self.asked() else { return };
        let several = matches!(asked.prompt.kind, PromptKind::Pick { multiple: true, .. });
        let Some(open) = self.palette.as_mut() else { return };
        let Some(ask) = open.ask.as_mut() else { return };
        let answer = match pick {
            palette::Pick::Typed => PromptAnswer::Text(open.filter.clone()),
            palette::Pick::Done => PromptAnswer::Ids(ask.ticked.clone()),
            palette::Pick::Item(id) if several => {
                if let Some(at) = ask.ticked.iter().position(|t| *t == id) {
                    ask.ticked.remove(at);
                } else {
                    ask.ticked.push(id);
                }
                return;
            }
            palette::Pick::Item(id) => PromptAnswer::Ids(vec![id]),
        };
        self.answer(answer);
    }

    /// Process queued client actions for the active box and open any new prompt in the palette.
    fn requests(&mut self, id: &str) -> Task<Message> {
        let Some(at) = self.now.iter().position(|(b, _)| b == id) else { return Task::none() };
        let queued = std::mem::take(&mut self.now[at].1.queued);
        let yanks = std::mem::take(&mut self.now[at].1.yanks);
        let copied = self.now[at].1.copied.take();
        let prompt = self.now[at].1.prompt.as_ref().map(|a| a.prompt.clone());
        let mut tasks: Vec<_> = yanks.into_iter().map(|yank| self.yanked(id, yank)).collect();
        tasks.push(self.follow_link(id));
        // Only honor program clipboard writes while this window is focused, showing this box, and uncovered.
        if let Some(text) = copied
            && self.main_focused()
            && self.current.as_deref() == Some(id)
            && !self.covered()
        {
            tasks.push(clipboard::write(text));
        }
        tasks.push(self.reconcile_copy());
        // Ignore queued client actions from background boxes.
        if self.current.as_deref() == Some(id) {
            for request in queued {
                match request {
                    Queued::Select(session) => tasks.push(self.update(Message::OpenSession(id.to_owned(), session))),
                    Queued::Zoom { session, block } => {
                        if let (Some(host), Some((_, now))) = (self.host(), self.here())
                            && let (Some(session), Some(block)) =
                                (session.or_else(|| now.session.clone()), block.or_else(|| now.focused().map(str::to_owned)))
                        {
                            host.zoom(&session, &block);
                        }
                    }
                    Queued::Palette => tasks.push(self.update(Message::TogglePalette)),
                }
            }
        }
        self.drop_stale_ask();
        let asking = self.palette.as_ref().is_some_and(|open| open.ask.is_some());
        if let Some(prompt) = prompt
            && !self.modal()
            && !asking
            && self.prompted.get(id) != Some(&prompt.call_id)
        {
            self.prompted.insert(id.to_owned(), prompt.call_id.clone());
            let ticked = match &prompt.kind {
                PromptKind::Pick { items, .. } => items.iter().filter(|i| i.selected).map(|i| i.id.clone()).collect(),
                PromptKind::Input => Vec::new(),
            };
            let ask = Ask { id: id.to_owned(), call_id: prompt.call_id.clone(), cursor: None, ticked, opened: Instant::now() };
            self.switcher = None;
            self.activity = None;
            self.palette = Some(Palette { filter: prompt.value.clone().unwrap_or_default(), cursor: None, ask: Some(ask) });
            tasks.push(self.focus_field(palette_filter()));
        }
        Task::batch(tasks)
    }

    /// Close the prompt if it was answered elsewhere, cancelled or expired, or its box went away.
    fn drop_stale_ask(&mut self) {
        if self.palette.as_ref().is_some_and(|open| open.ask.is_some()) && self.asked().is_none() {
            self.palette = None;
        }
    }

    fn run(&mut self, command: palette::Command) -> Task<Message> {
        use palette::Command as C;
        self.palette = None;
        let here = self.here().map(|(config, now)| {
            (config.id.clone(), now.session.clone(), now.tab.clone(), now.focused().map(str::to_owned))
        });
        let (id, session, tab, focused) = here.unwrap_or_default();
        // Target the keyboard-focused pane rather than the last right-clicked one.
        let pane = |app: &mut Self, command| {
            app.menu_pane = None;
            app.update(Message::PaneCommand(command))
        };
        match command {
            C::NewSession => self.shortcut(Shortcut::NewSession),
            C::ChangeSession => self.update(Message::ToggleSwitcher),
            C::RenameSession | C::CloseSession => {
                let Some(session) = session else { return Task::none() };
                self.menu_session = Some((id, session));
                let command = if command == C::RenameSession { ui::SessionCommand::Rename } else { ui::SessionCommand::Close };
                self.update(Message::SessionCommand(command))
            }
            C::NewTab => self.shortcut(Shortcut::NewTab),
            C::RenameTab => {
                self.menu_tab = tab.and_then(|window| self.here_tab(window));
                self.update(Message::TabCommand(ui::TabCommand::Rename))
            }
            C::CloseTab => tab.and_then(|window| self.here_tab(window)).map_or_else(Task::none, |t| self.ask_close_tab(t)),
            C::MoveTabToSession(later) => {
                tab.and_then(|window| self.here_tab(window)).map_or_else(Task::none, |t| self.transfer_tab(t, later))
            }
            C::SplitRight => pane(self, ui::PaneCommand::SplitRight),
            C::SplitDown => pane(self, ui::PaneCommand::SplitDown),
            C::Zoom => pane(self, ui::PaneCommand::Zoom),
            C::ClosePane => pane(self, ui::PaneCommand::ClosePane),
            C::Copy => pane(self, ui::PaneCommand::Copy),
            C::Paste => pane(self, ui::PaneCommand::Paste),
            C::SelectAll => pane(self, ui::PaneCommand::SelectAll),
            C::Clear => pane(self, ui::PaneCommand::Clear),
            C::Find => self.shortcut(Shortcut::Find),
            C::FindNext => self.find_step(None, true),
            C::FindPrevious => self.find_step(None, false),
            C::Bigger => self.update(Message::View(ui::ViewCommand::Bigger)),
            C::Smaller => self.update(Message::View(ui::ViewCommand::Smaller)),
            C::ResetSize => self.update(Message::View(ui::ViewCommand::Reset)),
            C::Inbox => self.update(Message::ToggleInbox),
            C::Activity => self.update(Message::ToggleActivity),
            C::Toolbar(toolbar) => self.update(Message::Toolbar(toolbar)),
            C::Page(page) => self.prefs(prefs::Act::Open(Some(prefs::Stop::Page(page)))),
            C::AddHost => self.update(Message::AddBox),
            C::TestNotification => self.update(Message::TestNotification),
            C::UndoClose => {
                if let Some(host) = self.host() {
                    host.undo_close();
                }
                // What comes back shows as soon as the server lists it.
                let current = self.current.clone();
                self.closing.retain(|(b, ..)| Some(b) != current.as_ref());
                self.closing_panes.retain(|(b, ..)| Some(b) != current.as_ref());
                Task::none()
            }
            C::Key(shortcut) => self.shortcut(shortcut),
            C::Server(name) => {
                if let Some(host) = self.host() {
                    host.run_action(&name, session.as_deref(), focused.as_deref());
                }
                Task::none()
            }
        }
    }

    fn pick(&mut self, pick: Option<switcher::Pick>) -> Task<Message> {
        let Some(pick) = pick else { return Task::none() };
        self.switcher = None;
        match pick {
            switcher::Pick::Open { id, session } => self.update(Message::OpenSession(id, session)),
            switcher::Pick::Create { id, label } => {
                if let Some(host) = self.boxes.host(&id) {
                    host.new_session(label.as_deref());
                }
                let shown = self.show_box(&id);
                Task::batch([shown, self.refresh()])
            }
            switcher::Pick::Show { id } => self.show_box(&id),
            switcher::Pick::AddHost => self.update(Message::AddBox),
        }
    }

    fn apply_font(&mut self) {
        let chosen = !self.font.is_empty() && grid::installed(&self.font);
        self.font_missing = !self.font.is_empty() && !chosen;
        grid::use_font(if chosen { &self.font } else { &self.default_font });
        self.cache.reset();
        self.metrics = measure(self.font_size, self.metrics.scale, self.metrics.term);
    }

    /// Refresh available font families (re-read when opening the Terminal page).
    fn list_fonts(&mut self) {
        self.fonts = std::iter::once(format!("Default ({})", self.default_font)).chain(grid::families(self.all_fonts)).collect();
    }

    fn prefs(&mut self, act: prefs::Act) -> Task<Message> {
        use cosmic::iced::window;
        use prefs::{Act, Stop};
        let Some((id, nav)) = &mut self.settings_window else {
            let Act::Open(stop) = act else { return Task::none() };
            let stop = stop.unwrap_or_else(|| self.settings_last.clone());
            self.switcher = None;
            self.activity = None;
            self.close_palette();
            // Open via libcosmic so the window tracks theme corners with blur disabled.
            let (id, open) = cosmic::surface::action::app_window::<Self>(
                |_| cosmic::surface::action::LiveSettings { blur: Some(false), ..Default::default() },
                |_| prefs::window(Self::APP_ID),
                None,
            );
            self.settings_window = Some((id, prefs::Nav::new(stop.clone())));
            let title = self.set_window_title("Settings".into(), id);
            return Task::batch([cosmic::task::message(cosmic::Action::Surface(open)), title, self.visit(&stop)]);
        };
        let id = *id;
        let moved = match act {
            Act::Open(stop) => {
                if !stop.is_some_and(|stop| nav.go(stop)) {
                    return self.raise(id);
                }
                let stop = nav.at().clone();
                return Task::batch([self.raise(id), self.visit(&stop)]);
            }
            Act::Close => {
                self.settings_closed();
                return window::close(id);
            }
            Act::Drag => return window::drag(id),
            Act::Escape(free) => {
                // Already consumed by a dropdown or text input in this window.
                if !free {
                    return Task::none();
                }
                if self.dialog.is_some() {
                    self.dismiss();
                    return Task::none();
                }
                if !nav.searching() {
                    return self.prefs(Act::Close);
                }
                nav.set_search(String::new());
                nav.set_typing(true);
                return self.focus_search();
            }
            Act::Go(stop) => nav.go(stop),
            Act::Back => nav.step(-1).is_some(),
            Act::Forward => nav.step(1).is_some(),
            Act::Search(text) => {
                // Typed by the user, capped to avoid excessive search work.
                nav.set_search(text.chars().take(200).collect());
                return Task::none();
            }
            Act::Move(step) => {
                let at = nav.light(step);
                let rows = nav.hits().len();
                return at.map_or_else(Task::none, |at| snap_to(prefs::list_id(), Some(at), rows));
            }
            Act::Enter => {
                let lit = nav.lit();
                return self.prefs(Act::Hit(lit));
            }
            Act::Hit(i) => nav.hit(i).is_some_and(|hit| nav.go(Stop::Page(hit.page))),
            Act::Filter(text) => {
                nav.set_filter(text.chars().take(200).collect());
                return Task::none();
            }
            Act::Typing(typing) => {
                nav.set_typing(typing);
                return Task::none();
            }
        };
        if !moved {
            return Task::none();
        }
        let stop = nav.at().clone();
        self.visit(&stop)
    }

    /// Show Settings' `stop` from its top, reading what it lists.
    fn visit(&mut self, stop: &prefs::Stop) -> Task<Message> {
        use prefs::Stop;
        let top = scrollable::snap_to(prefs::page_id(), scrollable::RelativeOffset { x: None, y: Some(0.0) });
        let read = match stop {
            Stop::Page(pages::Page::Terminal) => {
                self.list_fonts();
                Task::none()
            }
            Stop::Page(pages::Page::Themes) => {
                let of = |t: cosmic::Theme| themes::Defaults::of(t.cosmic());
                self.themes.defaults = Some([of(cosmic::theme::system_light()), of(cosmic::theme::system_dark())]);
                self.themes.ghostty = rex_backend::ghostty_choice();
                self.read_themes()
            }
            Stop::Page(pages::Page::Integrations) => {
                self.agents = None;
                self.read_agents()
            }
            Stop::Host(id, _) => self.draft_host(id, None),
            Stop::Page(_) => Task::none(),
        };
        Task::batch([top, read])
    }

    /// Query local agent integration status (or load demo data in demo mode).
    fn read_agents(&mut self) -> Task<Message> {
        if self.demo.is_some() {
            self.agents = Some(Ok(rex_backend::demo::agent_skills()));
            return Task::none();
        }
        self.agents_asked += 1;
        let n = self.agents_asked;
        Task::perform(rex_backend::skill_status(), move |r| cosmic::Action::App(Message::AgentsRead(n, r)))
    }

    /// Close the open dialog unless a `rex skill` change is currently running.
    fn dismiss(&mut self) {
        if !matches!(self.dialog, Some(Dialog::Agents { running: true, .. })) {
            self.dialog = None;
        }
    }

    fn set_agent_naming(&mut self, on: bool) {
        if self.agent_naming != on {
            self.agent_naming = on;
            self.save("the agent naming choice", |s| s.set(AGENT_NAMING_KEY, on));
        }
    }

    /// The page Settings shows for `stop`, and its title.
    fn settings_page(&self, stop: &prefs::Stop) -> (&'static str, Element<'_, Message>) {
        use pages::Page;
        let here = || self.configs().find(|c| c.is_this_computer());
        let page = match stop {
            prefs::Stop::Host(id, _) => {
                let draft = self.host_panel.as_ref().filter(|p| p.id == *id);
                return match self.boxes.config(id).zip(draft) {
                    Some((config, draft)) => ("Edit Host", pages::host(config, self.snapshot(&config.id), draft)),
                    None => ("Edit Host", widget::text::body("This host is no longer in the list.").into()),
                };
            }
            prefs::Stop::Page(page) => *page,
        };
        let body = match page {
            Page::General => pages::general(pages::GeneralPage {
                server: here().and_then(|c| self.snapshot(&c.id)?.server.as_ref()?.version.as_deref()),
                login: self.login.as_ref().map(|(_, on)| *on),
            }),
            Page::Server => {
                let here = here();
                pages::server(here, here.and_then(|c| self.snapshot(&c.id)), unix_now())
            }
            Page::Hosts => pages::hosts(self.rows()),
            Page::Interface => pages::interface(pages::InterfacePage {
                toolbar: self.toolbar,
                vim: self.vim,
                panes: self.panes,
                tabs: self.tabs,
            }),
            Page::Appearance => pages::appearance(self.panes),
            Page::Tabs => pages::tabs(self.tabs),
            Page::Panes => pages::panes(self.panes),
            Page::Themes => pages::themes(&self.themes),
            Page::Integrations => pages::integrations(self.agents.as_ref(), self.agent_naming),
            Page::Notifications => pages::notifications(self.notifications, self.tested.as_ref()),
            Page::Working | Page::Blocked | Page::Error | Page::Done => pages::state(self.notifications, page.state().unwrap_or_default()),
            Page::Terminal => pages::terminal(self.terminal_page()),
            Page::Font => pages::font(self.terminal_page()),
            Page::Shortcuts => pages::shortcuts(self.settings_window.as_ref().map_or("", |(_, nav)| nav.filter())),
        };
        (page.title(), body)
    }

    /// What Terminal and its Advanced Font Settings show.
    fn terminal_page(&self) -> pages::TerminalPage<'_> {
        pages::TerminalPage {
            fonts: &self.fonts,
            font: self.fonts.iter().skip(1).position(|f| *f == self.font).map_or(0, |i| i + 1),
            missing: self.font_missing.then_some(self.font.as_str()),
            all_fonts: self.all_fonts,
            size: self.base_size,
            sizes: (FONT_MIN, FONT_MAX),
            contrast: self.contrast,
            copy_on_select: self.copy_on_select,
            copy_shine: self.copy_shine,
            look: self.metrics.term,
            weights: self.metrics.weights,
            family: if self.font.is_empty() || self.font_missing { &self.default_font } else { &self.font },
            swatch: self.themes.look.colors.swatch(),
        }
    }

    /// The Server entry's state in the Settings sidebar.
    fn server_word(&self) -> &'static str {
        let here = self.configs().find(|c| c.is_this_computer());
        match here.and_then(|c| self.snapshot(&c.id)) {
            Some(now) if now.connected => "Running",
            Some(_) => "Not running",
            None => "Disconnected",
        }
    }

    /// Toggles the sidebar or drawer and holds pane resizes until libcosmic's slide animation finishes.
    fn slide(&mut self, change: impl FnOnce(&mut Core)) -> Task<Message> {
        let shown = |core: &Core| (core.show_context(), core.nav_bar_active());
        let before = shown(&self.core);
        change(&mut self.core);
        self.sync_listing();
        if shown(&self.core) == before {
            return Task::none();
        }
        // A row under the pointer as the sidebar went away never sees the pointer leave.
        self.hover = None;
        self.slide_until = Some(Instant::now() + SLIDE);
        Task::perform(rex_backend::pause(SLIDE), |()| cosmic::Action::App(Message::SlideDone))
    }

    /// The session after `session` on box `id` (`later`), or before it, if the server can move tabs.
    fn session_beside(&self, id: &str, session: &str, later: bool) -> Option<String> {
        let now = self.snapshot(id).filter(|now| now.can_transfer_tab())?;
        let ids: Vec<&str> = now.sessions.iter().map(|s| s.id.as_str()).collect();
        nav::beside(&ids, session, later).map(str::to_owned)
    }

    /// Whether the session on screen has one after it (`later`), or before it, to move a tab to.
    fn here_beside(&self, later: bool) -> bool {
        self.here()
            .and_then(|(c, now)| self.session_beside(&c.id, now.session.as_deref()?, later))
            .is_some()
    }

    /// Tab `window` of the session on screen.
    fn here_tab(&self, window: String) -> Option<sidebar::TabRef> {
        let (config, now) = self.here()?;
        Some(sidebar::TabRef { id: config.id.clone(), session: now.session.clone()?, window })
    }

    /// The tabs of `session` on box `id`, as far as they are known.
    fn tabs_of(&self, id: &str, session: &str) -> Option<&[rex_backend::Tab]> {
        let now = self.snapshot(id)?;
        if now.session.as_deref() == Some(session) {
            return Some(&now.tabs);
        }
        now.sessions.iter().find(|s| s.id == session)?.tabs.as_deref()
    }

    /// Close tab `t`, asking first if Ask before closing is on.
    fn ask_close_tab(&mut self, t: sidebar::TabRef) -> Task<Message> {
        let Some(config) = self.boxes.config(&t.id).cloned() else { return Task::none() };
        let label = self.tabs_of(&t.id, &t.session).and_then(|tabs| tabs.iter().find(|x| x.id == t.window));
        let Some(label) = label.map(|x| x.label.clone()) else { return Task::none() };
        let sidebar::TabRef { id, session, window } = t;
        if !self.tabs.confirm_close {
            return self.update(Message::CloseTab { id, session, window });
        }
        self.sheets += 1;
        let number = self.sheets;
        self.dialog = Some(Dialog::CloseTab { config, session, window, label, number, armed: false });
        // Long enough that a click meant for the menu can't land on Close.
        Task::perform(rex_backend::pause(Duration::from_millis(300)), move |()| {
            cosmic::Action::App(Message::DialogArmed(number))
        })
    }

    fn rename_tab(&mut self, t: sidebar::TabRef) {
        let label = self.tabs_of(&t.id, &t.session).and_then(|tabs| tabs.iter().find(|x| x.id == t.window));
        if let (Some(config), Some(label)) = (self.boxes.config(&t.id).cloned(), label.map(|x| x.label.clone())) {
            self.dialog = Some(Dialog::Rename { config, session: t.session, window: t.window, label });
        }
    }

    /// Move tab `t` to the session beside its own, keeping the session on screen, matching Rex.
    /// When moving the session on screen's only tab, follow it to the destination. A session whose
    /// only tab moved is closed if Closing last tab is set to Close session.
    fn transfer_tab(&mut self, t: sidebar::TabRef, later: bool) -> Task<Message> {
        let Some(to) = self.session_beside(&t.id, &t.session, later) else { return Task::none() };
        let only = self.tabs_of(&t.id, &t.session).is_some_and(|tabs| tabs.iter().all(|x| x.id == t.window));
        let shown = self.here().is_some_and(|(c, now)| c.id == t.id && now.session.as_deref() == Some(t.session.as_str()));
        let Some(host) = self.boxes.host(&t.id) else { return Task::none() };
        host.transfer_tab(&t.session, &t.window, &to);
        if !only {
            return Task::none();
        }
        // Switch to the destination before ending the emptied session so it never flashes empty.
        let open = if shown { self.update(Message::OpenSession(t.id.clone(), to)) } else { Task::none() };
        if self.tabs.last_tab == look::LastTab::CloseSession
            && let Some(host) = self.boxes.host(&t.id)
        {
            host.end_empty_session(&t.session);
        }
        open
    }

    /// Whether the sidebar lists each session's tabs: the Left layout with the sidebar open.
    fn tabs_in_sidebar(&self) -> bool {
        self.toolbar.tabs_in_sidebar() && self.core.nav_bar_active()
    }

    fn sidebar_open(&self) -> bool {
        self.toolbar.sidebar() && self.core.nav_bar_active()
    }

    fn strip_shown(&self) -> bool {
        toolbar::strip(self.tabs.toolbar, self.tabs_in_sidebar())
    }

    /// Whether the open session menu hangs from the tab strip rather than a title bar.
    fn menu_in_strip(&self) -> bool {
        self.strip_shown() && !self.toolbar_floats()
    }

    /// Ask each connected box to list every session's tabs while the sidebar is open: Left shows
    /// them, Hybrid counts them.
    fn sync_listing(&self) {
        let on = self.sidebar_open();
        for config in self.configs() {
            if let Some(host) = self.boxes.host(&config.id) {
                host.list_tabs(on && !self.folded.host(&config.id));
            }
        }
    }

    fn save_folds(&self) {
        let folded = self.folded.clone();
        self.save("the sidebar folds", |s| s.set(FOLDED_KEY, folded));
    }

    /// A tab pill's contents: tab `t` of `session` on box `id`.
    fn tab_item<'a>(&self, id: &str, now: &'a Snapshot, session: &str, t: &'a rex_backend::Tab, active: bool) -> ui::TabItem<'a> {
        let a = (self.notifications.in_tabs)
            .then(|| now.activity.iter().find(|a| a.session == session && a.window == t.id))
            .flatten();
        let (unseen, bell) = (self.tracker.unseen(id, &t.id), self.tracker.bell(id, &t.id));
        let icons = icons::of_tab(&t.programs, self.tabs.icons).into_iter().enumerate();
        ui::TabItem {
            id: &t.id,
            label: &t.label,
            active,
            icons: icons.map(|(i, (icon, _))| (icon, self.tabs.icon_color.colors(active, i == 0))).collect(),
            word: a.and_then(|a| activity::word(a, unseen, bell, self.notifications.working_in_tabs)),
            bar: a.and_then(activity::bar),
        }
    }

    /// The most pressing word any tab on box `id` would show, or any tab of `session` alone.
    fn pressing(&self, id: &str, now: &Snapshot, session: Option<&str>) -> Option<(std::borrow::Cow<'static, str>, activity::Tone)> {
        if !self.notifications.in_tabs {
            return None;
        }
        now.activity
            .iter()
            .filter(|a| session.is_none_or(|s| s == a.session))
            .filter_map(|a| {
                let (unseen, bell) = (self.tracker.unseen(id, &a.window), self.tracker.bell(id, &a.window));
                let word = activity::word(a, unseen, bell, self.notifications.working_in_tabs)?;
                Some((activity::rank(a, word.1), word))
            })
            .min_by_key(|(rank, _)| *rank)
            .map(|(_, word)| word)
    }

    fn sidebar_host<'a>(&'a self, row: ui::BoxRow<'a>) -> sidebar::HostRow<'a> {
        let id = row.config.id.as_str();
        let folded = self.folded.host(id);
        let word = row.now.filter(|_| folded).and_then(|now| self.pressing(id, now, None));
        let sessions = match row.now.filter(|_| !folded) {
            Some(now) => (0..now.sessions.len()).map(|at| self.sidebar_session(id, now, at)).collect(),
            None => Vec::new(),
        };
        sidebar::HostRow { row, sessions, word }
    }

    /// Session `at` of box `id`.
    fn sidebar_session<'a>(&'a self, id: &str, now: &'a Snapshot, at: usize) -> sidebar::SessionRow<'a> {
        let s = &now.sessions[at];
        let shown = self.current.as_deref() == Some(id) && now.session.as_deref() == Some(s.id.as_str());
        let listed = s.tabs.as_deref().or(shown.then_some(now.tabs.as_slice()));
        let open = |tabs: &'a [rex_backend::Tab]| tabs.iter().filter(|t| !self.closing_in(id, &t.id));
        let count = listed.map_or(0, |tabs| open(tabs).count());
        // Left lists tabs, while Hybrid only counts them since the title bar shows the open session's tabs.
        let in_sidebar = self.toolbar.tabs_in_sidebar();
        let tabs = listed.filter(|_| in_sidebar).map(|tabs| {
            open(tabs).map(|t| self.tab_item(id, now, &s.id, t, shown && now.tab.as_ref() == Some(&t.id))).collect()
        });
        // A word for tabs out of sight: a folded session's in Left, any but the open session's in Hybrid.
        let hidden = if in_sidebar { self.folded.session(id, &s.id) } else { !shown };
        let word = hidden.then(|| self.pressing(id, now, Some(&s.id))).flatten();
        // A session before it and one after it to move its tabs to.
        let moves = if now.can_transfer_tab() { (at > 0, at + 1 < now.sessions.len()) } else { (false, false) };
        sidebar::SessionRow { session: s, tabs, count, word, moves }
    }

    fn read_themes(&self) -> Task<Message> {
        let read = rex_backend::Library::from_env().read_all();
        Task::perform(read, |all| cosmic::Action::App(Message::ThemesRead(all.into())))
    }

    /// Resolve and apply the active theme across the app, terminals, and grid marks.
    fn show_theme(&mut self) -> Task<Message> {
        let custom = self.themes.look.theme.is_some();
        self.themes.resolve();
        let look = &self.themes.look;
        self.cache.set_marks(look.marks());
        if let Some(demo) = &mut self.demo {
            demo.set_theme(Some(&look.colors));
        }
        self.boxes.set_theme(look.declared.clone());
        // Skip resetting theme if COSMIC's system theme is already active.
        if look.theme.is_none() && !custom {
            return Task::none();
        }
        cosmic::command::set_theme(look.app_theme(&self.themes.system))
    }

    /// Persist that terminal colors were declared so Follow server resets panes going forward.
    fn note_declared(&mut self) {
        self.themes.declared = true;
        self.save("the theme", |s| s.set(THEME_DECLARED_KEY, true));
        self.themes.resolve();
        self.boxes.set_theme(self.themes.look.declared.clone());
    }

    fn imported(&mut self, id: Result<String, String>) -> Task<Message> {
        match id.and_then(|id| rex_backend::Library::from_env().load(&id)) {
            Err(error) => {
                self.themes.notice = Some(error);
                Task::none()
            }
            Ok(theme) => {
                let mode = if theme.chrome.dark { "Dark" } else { "Light" };
                self.themes.notice = Some(format!("“{}” is in {mode} Mode now.", theme.name));
                let read = self.read_themes();
                Task::batch([self.update(Message::Theme(theme.chrome.dark, theme.id)), read])
            }
        }
    }

    fn save(&self, what: &str, set: impl FnOnce(&cosmic::cosmic_config::Config) -> Result<(), cosmic::cosmic_config::Error>) {
        if let Some(settings) = &self.settings
            && let Err(error) = set(settings)
        {
            eprintln!("could not save {what}: {error}");
        }
    }

    fn remember(&mut self) {
        let Some(now) = self.here().and_then(|(c, s)| Some((c.endpoint.clone(), s.session.clone()?))) else {
            return;
        };
        if self.last.as_ref() == Some(&now) {
            return;
        }
        self.save("the last session", |s| s.set(LAST_SESSION_KEY, &now));
        self.last = Some(now);
    }
}

/// The backend coalesces wakes, so a slow UI never queues up stale frames.
struct Wakes(String, Wake);
impl Hash for Wakes {
    fn hash<H: Hasher>(&self, h: &mut H) {
        (&self.0, &self.1.id).hash(h);
    }
}
fn wakes(w: &Wakes) -> cosmic::iced::futures::stream::BoxStream<'static, Message> {
    let id = w.0.clone();
    w.1.signal.clone().into_stream().map(move |()| Message::Wake(id.clone())).boxed()
}

impl Application for App {
    type Executor = cosmic::executor::Default;
    type Flags = Args;
    type Message = Message;
    const APP_ID: &'static str = "io.github.ShaneBreazeale.cosmic_rex";

    fn core(&self) -> &Core {
        &self.core
    }
    fn core_mut(&mut self) -> &mut Core {
        &mut self.core
    }

    fn system_theme_update(&mut self, _keys: &[&'static str], new: &cosmic::cosmic_theme::Theme) -> Task<Message> {
        self.themes.system = Arc::new(new.clone());
        if let Some(cards) = &mut self.themes.defaults {
            cards[usize::from(new.is_dark)] = themes::Defaults::of(new);
        }
        self.show_theme()
    }

    fn init(core: Core, args: Args) -> (Self, Task<Message>) {
        let mut problem = None;
        let (mut boxes, now) = if args.demo {
            let (configs, now) = rex_backend::demo::sample();
            (Boxes::temporary(configs), now)
        } else if let Some(endpoint) = &args.endpoint {
            let configs = match BoxConfig::new("", endpoint, &[]) {
                Ok(config) => vec![config],
                Err(error) => {
                    problem = Some(error);
                    Vec::new()
                }
            };
            (Boxes::temporary(configs), Vec::new())
        } else {
            let loaded = Boxes::default_path()
                .ok_or_else(|| "No home folder to keep the box list in".to_owned())
                .and_then(|path| Boxes::load(&path));
            let boxes = loaded.unwrap_or_else(|error| {
                problem = Some(error);
                Boxes::unsaved()
            });
            (boxes, Vec::new())
        };
        let settings = (!args.demo)
            .then(|| cosmic::cosmic_config::Config::new(Self::APP_ID, SETTINGS_VERSION).ok())
            .flatten();
        let config = settings.as_ref();
        let last: Option<(String, String)> = load(config, LAST_SESSION_KEY);
        let theme = |key: &str| {
            let saved: Option<String> = load(config, key);
            saved.filter(|id| id.len() <= THEME_ID_MAX).unwrap_or_else(|| themes::SERVER.to_owned())
        };
        let pair = match &args.theme {
            Some(id) => themes::Pair { light: id.clone(), dark: id.clone() },
            None => themes::Pair { light: theme(THEME_LIGHT_KEY), dark: theme(THEME_DARK_KEY) },
        };
        // Prior versions always declared colors, so treat existing installs as already declared.
        let declared = config.map(|s| s.get::<bool>(THEME_DECLARED_KEY).unwrap_or(last.is_some()));
        // libcosmic has already loaded the active desktop theme, while Core updates on changes.
        let extended = [EXTENDED_LIGHT_KEY, EXTENDED_DARK_KEY].map(|key| load(config, key).unwrap_or(true));
        let themes = themes::Themes::new(pair, Arc::new(cosmic::theme::active().cosmic().clone()), declared.unwrap_or(false), extended);
        // Set initial theme before connecting so hosts declare it on their first pane.
        boxes.set_theme(themes.look.declared.clone());
        let term = load::<look::TermLook>(config, TERM_KEY).unwrap_or_default().normalize();
        boxes.set_cursor_style(term.cursor.shape());
        let mut panes = load::<look::PaneLook>(config, PANES_KEY).unwrap_or_default().normalize();
        panes.compact |= args.compact;
        if let Some(i) = ["auto", "always", "hover", "hidden"].iter().position(|h| Some(*h) == args.headers.as_deref()) {
            panes.headers = look::Headers::ALL[i];
        }
        let mut tabs = load::<look::TabLook>(config, TABS_KEY).unwrap_or_default().normalize();
        let folded = load::<sidebar::Folded>(config, FOLDED_KEY).unwrap_or_default().normalize();
        if let Some(i) = ["always", "hover", "hidden"].iter().position(|t| Some(*t) == args.toolbar.as_deref()) {
            tabs.toolbar = look::ToolbarBehavior::ALL[i];
        }
        boxes.set_undo_close(tabs.undo_close.secs());
        let first = boxes.configs().first().map(|c| c.id.clone());
        let left_off = last.as_ref().and_then(|(endpoint, session)| {
            Some((boxes.iter().find(|c| &c.endpoint == endpoint)?.id.clone(), session.clone()))
        });
        let (current, session) = match (args.session.clone(), left_off) {
            (Some(asked), _) => (first, Some(asked)),
            (None, Some((id, session))) => (Some(id), Some(session)),
            (None, None) => (first, None),
        };
        if !args.demo {
            if let (Some(id), Some(session)) = (current.as_deref(), session) {
                boxes.connect(id, Some(session));
            }
            boxes.connect_on_start();
            for c in boxes.configs().iter().filter(|c| Some(&c.id) != current.as_ref()) {
                if let Some(host) = boxes.host(&c.id) {
                    host.set_visible(false);
                }
            }
        }
        grid::load_fonts();
        let contrast = load(config, CONTRAST_KEY).map(contrast::Contrast::from_ratio).unwrap_or_default();
        let toolbar = load::<String>(config, TOOLBAR_KEY).and_then(|key| ui::Toolbar::from_key(&key)).unwrap_or_default();
        let toolbar = if args.left { ui::Toolbar::Left } else if args.hybrid { ui::Toolbar::Hybrid } else { toolbar };
        let vim = load(config, VIM_KEY).unwrap_or(true);
        let copy_on_select = load(config, COPY_ON_SELECT_KEY).unwrap_or(true);
        let copy_shine = load(config, COPY_SHINE_KEY).unwrap_or(true);
        let notifications = activity::Settings::load(|key| load(config, key));
        let configs = boxes.configs();
        let known: Vec<&str> = configs.iter().map(|c| c.id.as_str()).collect();
        let activity_options = load::<activity_list::Options>(config, ACTIVITY_KEY).unwrap_or_default().normalize(&known);
        let all_fonts = load(config, ALL_FONTS_KEY).unwrap_or(false);
        let agent_naming = load(config, AGENT_NAMING_KEY).unwrap_or(false);
        let font = load::<String>(config, FONT_KEY).filter(|f| f.len() <= FAMILY_MAX).unwrap_or_default();
        let saved = |key| load::<f32>(config, key);
        let saved_size = saved_points(saved(FONT_POINTS_KEY), saved(FONT_PIXELS_KEY));
        let base_size = args.font_size.or(saved_size).unwrap_or(FONT_DEFAULT);
        // Use the engine default font in demo mode so screenshots don't depend on desktop config.
        let engine = grid::engine_font();
        let default_font =
            if args.demo { engine } else { cosmic_monospace().filter(|f| grid::installed(f)).unwrap_or(engine) };
        let cache = Cache::default();
        cache.set_contrast(contrast.ratio());
        cache.set_look(panes);
        cache.set_icons(tabs.icons, tabs.icon_color);
        let mut app = Self {
            contrast,
            settings,
            metrics: measure(base_size, 1.0, term),
            lone: None,
            panes,
            tabs,
            reveal: toolbar::Reveal::default(),
            font_size: base_size,
            base_size,
            font,
            font_missing: false,
            default_font,
            fonts: Vec::new(),
            all_fonts,
            settings_window: None,
            settings_last: prefs::Stop::default(),
            vim,
            login: autostart::path().map(|path| {
                let on = autostart::enabled(&path);
                (path, on)
            }),
            link: None,
            notifications,
            tracker: activity::Tracker::default(),
            activity_options,
            notifier: flume::unbounded(),
            notified: std::collections::HashSet::new(),
            tested: None,
            agents: None,
            agents_asked: 0,
            agent_naming,
            focus: core.main_window_id().into_iter().collect(),
            demo: args.demo.then(|| {
                let demo = match () {
                    _ if args.links => Demo::links(),
                    _ if args.glyphs => Demo::glyphs(),
                    _ if args.url => Demo::urls(),
                    _ => Demo::new(),
                };
                if args.zoom { demo.zoomed() } else { demo }
            }),
            nav: nav_bar::Model::default(),
            boxes,
            now,
            current,
            dialog: None,
            problem,
            cache,
            title: String::new(),
            sheets: 0,
            menu_tab: None,
            menu_host: None,
            hover: None,
            folded,
            host_panel: None,
            width: args.size.map_or(1280.0, |s| s.0),
            height: args.size.map_or(800.0, |s| s.1),
            menu_session: None,
            closing: Vec::new(),
            closing_panes: Vec::new(),
            menu_pane: None,
            switcher: None,
            activity: None,
            drop_target: None,
            palette: None,
            prompted: std::collections::HashMap::new(),
            finds: find::Finds::default(),
            toolbar,
            last,
            primary: None,
            pane_problem: None,
            toast: None,
            told: 0,
            copy: None,
            copy_epoch: 0,
            copy_click: false,
            shine: None,
            copy_on_select,
            copy_shine,
            themes,
            started: Instant::now(),
            slide_until: None,
            core,
            args,
        };
        app.apply_font();
        app.cache.set_marks(app.themes.look.marks());
        if let Some(demo) = &mut app.demo {
            demo.set_theme(Some(&app.themes.look.colors));
            demo.set_cursor_style(term.cursor.shape());
        }
        app.core.window.context_is_overlay = app.width < DRAWER_BESIDE;
        app.core.set_show_context(app.args.inbox);
        app.core.window.show_headerbar = tabs.toolbar == look::ToolbarBehavior::Always;
        if app.args.reveal {
            app.reveal.toggle(tabs.toolbar);
        }
        if !app.toolbar.sidebar() || (app.args.quiet && !app.args.demo) {
            app.core.nav_bar_set_toggled(false);
        }
        let mut task = app.refresh();
        if app.themes.look.theme.is_some() {
            task = Task::batch([task, cosmic::command::set_theme(app.themes.look.app_theme(&app.themes.system))]);
        }
        let page = pages::Page::all().find(|p| app.args.page.as_deref() == Some(p.key())).map(prefs::Stop::Page);
        // `host` is the first remote host's settings.
        let host = (app.args.page.as_deref() == Some("host")).then(|| app.configs().find(|c| c.is_ssh()).map(prefs::Stop::host)).flatten();
        if let Some(stop) = page.or(host) {
            task = Task::batch([task, app.prefs(prefs::Act::Open(Some(stop)))]);
        }
        if let Some(id) = app.core.main_window_id() {
            task = Task::batch([task, cosmic::iced::window::scale_factor(id).map(|f| cosmic::Action::App(Message::Scale(f)))]);
        }
        if app.args.ask && app.args.page.as_deref() == Some(pages::Page::Integrations.key()) {
            let setup = rex_backend::SkillChange::Setup { agents: Vec::new(), force: false };
            task = Task::batch([task, app.update(Message::AskAgents(setup, app.agent_naming))]);
        } else if app.args.ask
            && let Some((id, agent)) = app.inbox().first().map(|(c, _, a)| (c.id.clone(), (*a).clone()))
        {
            task = Task::batch([task, app.update(Message::Ask(id, Box::new(agent)))]);
        }
        if app.args.palette {
            task = Task::batch([task, app.update(Message::TogglePalette)]);
        }
        if app.args.switcher {
            task = Task::batch([task, app.update(Message::ToggleSwitcher)]);
        }
        if app.args.activity || app.args.activity_menu {
            task = Task::batch([task, app.update(Message::ToggleActivity)]);
        }
        if app.args.activity_menu {
            task = Task::batch([task, app.update(Message::ActivityMenu)]);
        }
        if app.args.question
            && let Some(id) = app.current.clone()
        {
            if let Some((_, now)) = app.now.iter_mut().find(|(b, _)| *b == id) {
                now.prompt = Some(rex_backend::demo::asked());
            }
            task = Task::batch([task, app.requests(&id)]);
        }
        if app.args.find
            && let Some(id) = app.current.clone()
        {
            let key = (id, "demo:busy".to_owned());
            // Searched and closed earlier, so Find next brings it back as the palette would.
            let _ = app.finds.open(key.clone());
            let _ = app.finds.typed(&key, "test".to_owned());
            let _ = app.finds.close(&key);
            let act = app.finds.step(key.clone(), true);
            let _ = app.find_act(&key, act);
            let _ = app.find_act(&key, find::Act::Step(true));
        }
        if app.args.copy
            && let Some(id) = app.current.clone()
        {
            // Two lines picked in copy mode, and the shine of a copy crossing them.
            let block = "demo:busy";
            let _ = app.begin_copy((id.clone(), block.to_owned()));
            for key in ['k', 'k', 'V', 'j'] {
                let _ = app.copy_key(Some(block), copy::Key::Char(key));
            }
            if let Some(frame) = app.panes().into_iter().find(|p| p.block == block).and_then(|p| p.frame) {
                let mut shine = grid::Shine::selection(block, &frame);
                // Halfway across when --bench takes its screenshot.
                let wait = Duration::from_secs(app.args.bench.unwrap_or(0));
                shine.started = Instant::now() + wait.saturating_sub(grid::SHINE / 2);
                app.shine_on(&id, shine);
            }
        }
        if !app.args.demo && app.args.endpoint.is_none() {
            let started = Task::perform(rex_backend::start_local_server(), |r| {
                cosmic::Action::App(Message::LocalServer(r))
            });
            task = Task::batch([task, started]);
        }
        if let Some(link) = app.args.link.clone() {
            task = Task::batch([task, app.open_link(&link)]);
        }
        (app, task)
    }

    /// Handle a link forwarded from another launch or desktop URL handler over D-Bus.
    fn dbus_activation(&mut self, msg: cosmic::dbus_activation::Message) -> Task<Message> {
        use cosmic::dbus_activation::Details;
        match msg.msg {
            Details::ActivateAction { action, args } if action == OPEN_LINK => {
                args.first().map_or_else(Task::none, |link| self.open_link(link))
            }
            Details::Open { url } => url.first().map_or_else(Task::none, |link| self.open_link(link.as_str())),
            _ => Task::none(),
        }
    }

    fn nav_model(&self) -> Option<&nav_bar::Model> {
        self.toolbar.sidebar().then_some(&self.nav)
    }

    // libcosmic reopens a previously open sidebar when a narrowed window widens, so keep it closed in Above mode.
    fn on_window_resize(&mut self, id: cosmic::iced::window::Id, width: f32, height: f32) {
        if !self.toolbar.sidebar() && self.core.nav_bar_active() {
            self.core.nav_bar_set_toggled(false);
        }
        if self.core.main_window_is(id) {
            (self.width, self.height) = (width, height);
            // Switch the context drawer to an overlay below the width threshold so panes are not squeezed.
            let overlay = width < DRAWER_BESIDE;
            if overlay != self.core.window.context_is_overlay {
                self.core.window.context_is_overlay = overlay;
                self.core.set_show_context(self.core.show_context());
            }
        }
    }

    fn nav_bar(&self) -> Element<'_, cosmic::Action<Message>> {
        let hosts = self.rows().into_iter().map(|row| self.sidebar_host(row)).collect();
        let current = self.current.as_deref();
        let tabs_listed = self.toolbar.tabs_in_sidebar();
        let view = sidebar::View { hosts, tabs_listed, current, hover: self.hover.as_ref(), folded: &self.folded };
        sidebar::sidebar(view).map(cosmic::Action::App)
    }

    // In the start slot: text in libcosmic's centre slot, which is laid out twice, isn't drawn.
    fn header_start(&self) -> Vec<Element<'_, Message>> {
        let view = ui::view_menu(ui::ViewMenu {
            bigger: self.font_size < FONT_MAX,
            smaller: self.font_size > FONT_MIN,
            reset: self.font_size != self.base_size,
        });
        let mut out = vec![view];
        if let Some(control) = self.session_control(!self.menu_in_strip()) {
            out.extend([widget::space::horizontal().width(8).into(), control]);
        }
        if let Some(tabs) = self.title_tabs(self.width - self.title_bar_taken()) {
            out.extend([widget::space::horizontal().width(12).into(), tabs]);
        }
        out
    }

    fn header_end(&self) -> Vec<Element<'_, Message>> {
        let inbox_open = self.core.show_context();
        let mut eye = widget::popover(ui::activity_button(self.activity.is_some()))
            .position(widget::popover::Position::Bottom)
            .on_close(Message::CloseMenu);
        if let Some(open) = &self.activity {
            let boxes = self.activity_boxes();
            let sections = self.activity_sections(&boxes, &open.filter);
            let lit = palette::highlight(&activity_list::keys(&sections), open.cursor.as_ref());
            let coverage = activity_list::coverage(&boxes, &self.activity_options.hosts);
            let hosts = open.menu.then(|| {
                boxes.iter().filter_map(|(id, _, s)| Some((self.boxes.config(id)?, s.connected))).collect()
            });
            // Leave room for the title bar, bottom filter input, and popover chrome.
            let room = (self.height - 160.0).max(160.0);
            let options = &self.activity_options;
            eye = eye.popup(ui::activity(ui::ActivityView { sections, filter: &open.filter, lit, coverage, room, options, hosts }));
        }
        vec![
            ui::inbox_button(self.waiting(), inbox_open, grid::keys_for(Shortcut::Agents)),
            eye.into(),
            ui::palette_button(self.palette_shown(), grid::keys_for(Shortcut::Palette)),
        ]
    }

    fn context_drawer(&self) -> widget::ContextDrawer<'_, Message> {
        widget::context_drawer(ui::inbox(self.inbox()), Message::CloseInbox).title("Inbox")
    }

    fn dialog(&self) -> Option<Element<'_, Message>> {
        self.dialog.as_ref().map(|dialog| self.dialog_view(dialog))
    }

    fn subscription(&self) -> Subscription<Message> {
        self.subscriptions()
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        let task = self.step(message);
        // Dialogs replace the Settings page and unfocus its search field without emitting on_unfocus.
        if self.dialog.is_some()
            && let Some((_, nav)) = &mut self.settings_window
        {
            nav.set_typing(false);
        }
        task
    }

    fn view(&self) -> Element<'_, Message> {
        self.main_view()
    }

    fn view_window(&self, id: cosmic::iced::window::Id) -> Element<'_, Message> {
        // A closing window may receive one final view pass.
        let Some((_, nav)) = self.settings_window.as_ref().filter(|(window, _)| *window == id) else {
            return widget::space::horizontal().into();
        };
        // Match libcosmic's window corner state.
        let round = !self.core.window.sharp_corners;
        // Show open dialogs in Settings too so they can be answered from either window.
        if let Some(dialog) = &self.dialog {
            let sheet = widget::scrollable(widget::container(self.dialog_view(dialog)).center_x(Length::Fill).padding(12));
            return prefs::framed(widget::container(sheet).center(Length::Fill), round);
        }
        let (title, page) = self.settings_page(nav.at());
        prefs::view(prefs::View { nav, title, page, server: self.server_word(), round })
    }
}

impl App {
    fn dialog_view<'a>(&'a self, dialog: &'a Dialog) -> Element<'a, Message> {
        let cancel = || widget::button::standard("Cancel").on_press(Message::CancelDialog);
        match dialog {
            Dialog::Add { label, address, shell, folder, error, tailnet } => {
                let local = address.trim().eq_ignore_ascii_case(rex_backend::LOCAL);
                let mut form = widget::column::with_capacity(5)
                    .spacing(12)
                    .push(
                        widget::text_input("user@host, https://… or unix:///…", address.as_str())
                            .label("Address")
                            .on_input(|v| Message::Draft(Field::Address, v))
                            .on_submit(|_| Message::SaveBox),
                    )
                    .push(
                        widget::text_input("Taken from the address", label.as_str())
                            .label("Name")
                            .on_input(|v| Message::Draft(Field::Label, v))
                            .on_submit(|_| Message::SaveBox),
                    );
                if !local {
                    form = form.push(
                        widget::text_input("Server default, e.g. zsh or /bin/zsh", shell.as_str())
                            .label("Default shell")
                            .helper_text("Used for new sessions, tabs and splits on this machine. Running terminals are unchanged.")
                            .on_input(|v| Message::Draft(Field::Shell, v))
                            .on_submit(|_| Message::SaveBox),
                    );
                    form = form.push(
                        widget::text_input("Server default, e.g. /home/me/src", folder.as_str())
                            .label("Default folder")
                            .helper_text("Absolute path where new sessions start on this machine. Tabs and splits inherit their pane's folder.")
                            .on_input(|v| Message::Draft(Field::Folder, v))
                            .on_submit(|_| Message::SaveBox),
                    );
                }
                let taken: Vec<&str> = self.boxes.iter().map(|c| c.endpoint.as_str()).collect();
                form = form.push(ui::tailnet(tailnet.as_ref(), address, &taken));
                if let Some(error) = error {
                    form = form.push(widget::text::body(error.as_str()));
                }
                let (title, action) = ("Add Remote Host", "Add");
                let body = if local {
                    "Shells run in this app, with no Rex server. They end when the app closes."
                } else {
                    "Connecting gives this app everything your account can do on that machine. It starts, stops and resizes nothing by itself."
                };
                widget::dialog()
                    .title(title)
                    .body(body)
                    .control(form)
                    .primary_action(widget::button::suggested(action).on_press(Message::SaveBox))
                    .secondary_action(cancel())
                    .into()
            }
            Dialog::Answer(a) => ui::answer(ui::Sheet {
                config: &a.config,
                agent: &a.agent,
                question: a.question.as_ref().map(|q| q.as_ref().map_err(String::as_str)),
                reply: &a.reply,
                outcome: a.outcome.as_deref().or(a.sending.then_some("Sending…")),
                armed: a.armed && !a.sending && a.outcome.is_none(),
            }),
            Dialog::CloseTab { config, session, window, label, armed, .. } => widget::dialog()
                .title(format!("Close tab \u{2018}{label}\u{2019} on {}?", config.label))
                .body(if config.is_local() {
                    "Ends every program running in this tab.".to_owned()
                } else if self.last_tab_ends_session(&config.id, session, window) {
                    format!(
                        "Ends every program running in this tab on {}, for every device viewing it. This is the session's last tab, so the session will also close.",
                        config.label
                    )
                } else {
                    format!(
                        "Ends every program running in this tab on {}, for every device viewing it. Closing this window instead ends nothing.",
                        config.label
                    )
                })
                .primary_action(widget::button::suggested("Keep running").on_press(Message::CancelDialog))
                .secondary_action(widget::button::destructive("Close tab").on_press_maybe(armed.then(|| {
                    Message::CloseTab { id: config.id.clone(), session: session.clone(), window: window.clone() }
                })))
                .into(),
            Dialog::ClosePane { config, session, block, label, armed, .. } => widget::dialog()
                .title(format!("Close pane \u{2018}{label}\u{2019} on {}?", config.label))
                .body(if config.is_local() {
                    "Ends the program running in this pane. The tab's other panes keep running.".to_owned()
                } else {
                    format!(
                        "Ends the program running in this pane on {}, for every device viewing it. The tab's other panes keep running.",
                        config.label
                    )
                })
                .primary_action(widget::button::suggested("Keep running").on_press(Message::CancelDialog))
                .secondary_action(widget::button::destructive("Close pane").on_press_maybe(armed.then(|| {
                    Message::ClosePane { id: config.id.clone(), session: session.clone(), block: block.clone() }
                })))
                .into(),
            Dialog::Rename { config, label, .. } => widget::dialog()
                .title("Rename tab")
                .body(if config.is_local() {
                    String::new()
                } else {
                    format!("Every device viewing this session on {} sees the new name.", config.label)
                })
                .control(
                    widget::text_input("Leave empty for its default name", label.as_str())
                        .label("Name")
                        .on_input(Message::RenameDraft)
                        .on_submit(|_| Message::RenameTab),
                )
                .primary_action(widget::button::suggested("Rename").on_press(Message::RenameTab))
                .secondary_action(cancel())
                .into(),
            Dialog::CloseSession { config, session, label, tabs, armed, .. } => widget::dialog()
                .title(format!("Close session \u{2018}{label}\u{2019} on {}?", config.label))
                .body({
                    let tabs = match tabs {
                        Some(1) => "its one tab".to_owned(),
                        Some(n) => format!("its {n} tabs"),
                        None => "all its tabs".to_owned(),
                    };
                    if config.is_local() {
                        format!("Ends every program in {tabs}.")
                    } else {
                        format!(
                            "Ends every program in {tabs} on {}, for every device viewing it. Closing this window instead ends nothing.",
                            config.label
                        )
                    }
                })
                .primary_action(widget::button::suggested("Keep running").on_press(Message::CancelDialog))
                .secondary_action(widget::button::destructive("Close session").on_press_maybe(
                    armed.then(|| Message::CloseSession { id: config.id.clone(), session: session.clone() }),
                ))
                .into(),
            Dialog::RenameSession { config, label, .. } => widget::dialog()
                .title("Rename session")
                .body(if config.is_local() {
                    String::new()
                } else {
                    format!("Every device viewing {} sees the new name.", config.label)
                })
                .control(
                    widget::text_input("Session name", label.as_str())
                        .label("Name")
                        .on_input(Message::RenameDraft)
                        .on_submit(|_| Message::RenameSession),
                )
                .primary_action(
                    widget::button::suggested("Rename")
                        .on_press_maybe((!label.trim().is_empty()).then_some(Message::RenameSession)),
                )
                .secondary_action(cancel())
                .into(),
            Dialog::Remove(config) => widget::dialog()
                .title(format!("Remove {}?", config.label))
                .body(if config.is_local() {
                    "Every shell running in it ends now."
                } else {
                    "It is only forgotten here. Everything running on it keeps running."
                })
                .primary_action(
                    widget::button::destructive("Remove")
                        .on_press(Message::Remove(config.id.clone())),
                )
                .secondary_action(cancel())
                .into(),
            Dialog::RemoveTheme(id, name) => widget::dialog()
                .title(format!("Remove “{name}”?"))
                .body("Deletes this theme file from your computer. Any appearance using it will fall back to Follow server.")
                .primary_action(widget::button::destructive("Remove").on_press(Message::RemoveTheme(id.clone())))
                .secondary_action(cancel())
                .into(),
            Dialog::KeysOnly { config, armed, .. } => widget::dialog()
                .title(format!("Turn off password login on {}?", config.label))
                .body("Its sshd will accept keys only, for every account. Anyone without a key, including you on another computer, can no longer log in with a password. It runs with sudo in a terminal here; sshd checks the change before reloading, and it is taken back out if sshd rejects it. To undo it, remove /etc/ssh/sshd_config.d/00-cosmic-rex-keys-only.conf there and reload sshd.")
                .primary_action(
                    widget::button::destructive("Turn off password login")
                        .on_press_maybe(armed.then_some(Message::KeysOnly)),
                )
                .secondary_action(cancel())
                .into(),
            Dialog::HostKey { config, key, armed, trusting, .. } => {
                let (body, can) = match key {
                    None => ("Asking the box for its key…".to_owned(), false),
                    Some(Err(why)) => (why.clone(), false),
                    Some(Ok(k)) => (
                        format!(
                            "{} says its {} key is\n\n{}\n\nCompare it with the box's own: on it, run ssh-keygen -lf on the matching /etc/ssh/ssh_host_*_key.pub. On a tailnet, the admin console lists it too. Trusting adds it to {} for {}.",
                            config.label, k.key_type(), k.fingerprint(), k.file(), k.name()
                        ),
                        true,
                    ),
                };
                widget::dialog()
                    .title(format!("Trust {}'s host key?", config.label))
                    .body(body)
                    .primary_action(
                        widget::button::suggested(if *trusting { "Trusting…" } else { "Trust" })
                            .on_press_maybe((can && *armed && !trusting).then_some(Message::TrustHostKey)),
                    )
                    .secondary_action(cancel())
                    .into()
            }
            Dialog::Start { config, preview, running, result, .. } => {
                let body = match (result, preview) {
                    (Some(Ok(Started::Ready)), _) => "It answered. Connecting again now.".to_owned(),
                    (Some(Ok(Started::Elsewhere { reason, .. })), _) => reason.clone(),
                    (Some(Err(why)), _) => why.clone(),
                    (None, Ok(command)) => format!(
                        "This runs once, on this computer:\n\n{command}\n\nRex is already installed there; this starts its personal server for your login. Nothing is set to start it again."
                    ),
                    (None, Err(why)) => why.clone(),
                };
                let mut dialog = widget::dialog().title(format!("Start Rex on {}?", config.label)).body(body);
                dialog = match result {
                    None => dialog
                        .primary_action(
                            widget::button::suggested(if *running { "Starting…" } else { "Start" })
                                .on_press_maybe((preview.is_ok() && !running).then_some(Message::StartServer)),
                        )
                        .secondary_action(cancel()),
                    Some(Ok(Started::Elsewhere { endpoint: Some(at), .. })) => dialog
                        .primary_action(
                            widget::button::suggested("Use that address")
                                .on_press(Message::UseEndpoint(config.id.clone(), at.clone())),
                        )
                        .secondary_action(cancel()),
                    Some(_) => dialog.primary_action(widget::button::standard("Done").on_press(Message::CancelDialog)),
                };
                dialog.into()
            }
            Dialog::Agents { change, naming, steps, running, .. } => {
                use rex_backend::SkillChange;
                let renaming = *naming != self.agent_naming;
                let title = match change {
                    SkillChange::Remove => "Remove Rex from your agents?",
                    SkillChange::Setup { force: true, .. } => "Replace the other rex skill?",
                    SkillChange::Setup { .. } if renaming && *naming => "Let agents name sessions?",
                    SkillChange::Setup { .. } if renaming => "Stop agents naming sessions?",
                    SkillChange::Setup { .. } => "Set up Rex for your agents?",
                };
                let body = match steps {
                    None => "Checking what would change…".to_owned(),
                    Some(Err(why)) => why.clone(),
                    Some(Ok(steps)) => {
                        let lines: Vec<String> = steps.iter().filter(|s| s.changes()).map(|s| format!("• {}", s.words())).collect();
                        let list = if lines.is_empty() { "Nothing needs to change.".to_owned() } else { lines.join("\n") };
                        let after = match change {
                            SkillChange::Remove => "Only files and hooks that Rex installed are removed.",
                            SkillChange::Setup { .. } => {
                                "Rex leaves the rest of each settings file as it was. Some agents ask you to approve a new hook before they run it."
                            }
                        };
                        format!("{list}\n\n{after}")
                    }
                };
                let (go, going) = match change {
                    SkillChange::Remove => ("Remove", "Removing…"),
                    SkillChange::Setup { force: true, .. } => ("Replace", "Replacing…"),
                    SkillChange::Setup { .. } if renaming => ("Apply", "Applying…"),
                    SkillChange::Setup { .. } => ("Set Up", "Setting up…"),
                };
                let label = if *running { going } else { go };
                let button = match change {
                    SkillChange::Setup { force: false, .. } => widget::button::suggested(label),
                    _ => widget::button::destructive(label),
                };
                let ready = matches!(steps, Some(Ok(_))) && !running;
                // Keep the dialog open while rex runs so a second change cannot start concurrently.
                widget::dialog()
                    .title(title)
                    .body(body)
                    .primary_action(button.on_press_maybe(ready.then_some(Message::ChangeAgents)))
                    .secondary_action(widget::button::standard("Cancel").on_press_maybe((!running).then_some(Message::CancelDialog)))
                    .into()
            }
            Dialog::Said { title, body } => widget::dialog()
                .title(title.as_str())
                .body(body.as_str())
                .primary_action(widget::button::standard("Done").on_press(Message::CancelDialog))
                .into(),
        }
    }

    fn subscriptions(&self) -> Subscription<Message> {
        let mut all: Vec<_> = self
            .boxes
            .wakes()
            .into_iter()
            .map(|(id, w)| Subscription::run_with(Wakes(id, w), wakes))
            .collect();
        // A guess the server never confirms must not stay on screen.
        if let Some(id) = &self.current
            && self.here().is_some_and(|(_, now)| now.panes.iter().any(|p| !p.guess.is_empty()))
        {
            let id = id.clone();
            all.push(
                cosmic::iced::time::every(Duration::from_millis(200))
                    .with(id)
                    .map(|(id, _)| Message::Wake(id)),
            );
        }
        all.push(cosmic::iced::time::every(Duration::from_secs(30)).map(|_| Message::Minute));
        if !self.args.demo {
            all.push(Subscription::run(sleep::resumes).map(|()| Message::Resumed));
            all.push(Subscription::run_with(notify::Worker(self.notifier.1.clone()), notify::run).map(Message::Notified));
        }
        // Tag events with their window id so this listener stays static and never drops events on rebuild.
        all.push(cosmic::iced::event::listen_with(|event, status, window| {
            use cosmic::iced::{Event, event::Status, keyboard};
            let message = match event {
                Event::Window(cosmic::iced::window::Event::Focused) => return Some(Message::WindowFocus(window, true)),
                Event::Window(cosmic::iced::window::Event::Unfocused) => return Some(Message::WindowFocus(window, false)),
                Event::Window(cosmic::iced::window::Event::Opened { .. }) => return Some(Message::WindowOpened(window)),
                Event::Window(cosmic::iced::window::Event::Closed) => return Some(Message::WindowClosed(window)),
                Event::PlatformSpecific(cosmic::iced::event::PlatformSpecific::Wayland(cosmic::iced::event::wayland::Event::Window(
                    cosmic::iced::event::wayland::WindowEvent::WindowState(state),
                ))) => {
                    use cosmic::cctk::sctk::reexports::csd_frame::WindowState as S;
                    let tiled = S::TILED | S::TILED_LEFT | S::TILED_RIGHT | S::TILED_TOP | S::TILED_BOTTOM;
                    return Some(Message::WindowSharp(window, state.intersects(S::MAXIMIZED | S::FULLSCREEN | tiled)));
                }
                Event::Window(cosmic::iced::window::Event::Rescaled(f)) => Message::Scale(f),
                Event::Keyboard(keyboard::Event::KeyPressed { key: keyboard::Key::Named(keyboard::key::Named::Escape), .. }) => {
                    Message::Escape(status == Status::Ignored)
                }
                // Handle app shortcuts when no terminal consumed the key.
                Event::Keyboard(keyboard::Event::KeyPressed { physical_key, modifiers, repeat: false, .. })
                    if status == Status::Ignored =>
                {
                    Message::Key(grid::shortcut(&physical_key, modifiers)?)
                }
                _ => return None,
            };
            Some(heard(window, message))
        }));
        if self.tabs.toolbar != look::ToolbarBehavior::Always
            && let Some(main) = self.core.main_window_id()
        {
            use cosmic::iced::{Event, mouse};
            // Filter to main-window zone changes so ordinary cursor moves do not rebuild the view.
            all.push(
                cosmic::iced::event::listen_with(|event, _, window| match event {
                    Event::Mouse(mouse::Event::CursorMoved { position }) => Some((window, Some(position.y))),
                    Event::Mouse(mouse::Event::CursorLeft) => Some((window, None)),
                    _ => None,
                })
                .with((main, self.reveal.heard()))
                .filter_map(|((main, heard), (window, y))| {
                    (window == main && heard != Some(toolbar::Zone::of(y))).then_some(Message::Pointer(y))
                }),
            );
            all.push(cosmic::iced::event::listen_with(|event, _, _| match event {
                Event::Mouse(mouse::Event::ButtonPressed(_)) => Some(Message::Pressed(true)),
                Event::Mouse(mouse::Event::ButtonReleased(_)) => Some(Message::Pressed(false)),
                _ => None,
            }));
        }
        if self.switcher.is_some() && self.dialog.is_none() {
            all.push(cosmic::iced::event::listen_with(|event, status, window| {
                menu_key(event, status, |s| {
                    matches!(s, Shortcut::Number(_) | Shortcut::Sessions | Shortcut::NewSession | Shortcut::Palette)
                })
                .map(|message| heard(window, message))
            }));
        }
        if (self.palette_shown() || self.activity.is_some()) && self.dialog.is_none() {
            all.push(cosmic::iced::event::listen_with(|event, status, window| {
                menu_key(event, status, |s| matches!(s, Shortcut::Sessions | Shortcut::Palette)).map(|message| heard(window, message))
            }));
        }
        if self.find_focused().is_some() {
            all.push(cosmic::iced::event::listen_with(|event, status, window| find_key(event, status).map(|message| heard(window, message))));
        }
        if let Some((_, nav)) = &self.settings_window
            && self.dialog.is_none()
        {
            all.push(if nav.walks() {
                cosmic::iced::event::listen_with(|event, status, window| prefs::key(event, status, true).map(|m| heard(window, m)))
            } else {
                cosmic::iced::event::listen_with(|event, status, window| prefs::key(event, status, false).map(|m| heard(window, m)))
            });
        }
        if self.args.stress {
            all.push(cosmic::iced::time::every(Duration::from_millis(16)).map(|_| Message::DemoTick));
        }
        if let Some(seconds) = self.args.bench {
            all.push(
                cosmic::iced::time::every(Duration::from_secs(seconds)).map(|_| Message::BenchDone),
            );
        }
        Subscription::batch(all)
    }

    fn step(&mut self, message: Message) -> Task<Message> {
        // Neither an overlay's field taking the keyboard nor its pane leaving the screen unfocuses a find bar.
        if self.finds.holding().is_some() && self.find_focused().is_none() {
            self.finds.blur();
        }
        match message {
            Message::Wake(id) => {
                // libcosmic may have closed or reopened the sidebar for the window's width.
                self.sync_listing();
                let (Some(new), Some(at)) =
                    (self.boxes.snapshot(&id), self.now.iter().position(|(b, _)| *b == id))
                else {
                    return self.refresh();
                };
                let before = &self.now[at].1;
                // Close the active session once its last program exits, leaving client-initiated
                // closes alone so Undo close still works.
                let emptied = self.tabs.last_tab == look::LastTab::CloseSession
                    && self.main_focused()
                    && self.current.as_ref() == Some(&id)
                    && new.ended
                    && !(before.ended && before.session == new.session);
                let handover = (self.current.as_ref() == Some(&id)).then(|| nav::handover(before, &new)).flatten();
                self.now[at].1 = new;
                if emptied && let (Some(host), Some(session)) = (self.boxes.host(&id), self.now[at].1.session.as_deref()) {
                    host.end_empty_session(session);
                }
                if self.now[at].1.theme_declared && !self.themes.declared {
                    self.note_declared();
                }
                self.forget_closes();
                self.track(&id);
                let requests = self.requests(&id);
                // Only the box on screen has a title and a glyph cache to keep in step.
                if self.current.as_ref() == Some(&id)
                    && let Some(at) = self.now.iter().position(|(b, _)| *b == id)
                {
                    let panes = &self.now[at].1.panes;
                    self.cache.retain(|block| panes.iter().any(|p| p.block == block));
                    self.remember();
                    let primary = self.offer_primary();
                    let open = handover.map_or_else(Task::none, |session| self.update(Message::OpenSession(id.clone(), session)));
                    return Task::batch([open, self.retitle(), primary, requests]);
                }
                return requests;
            }
            Message::Grid(Action::Shortcut(s)) => return self.shortcut(s),
            Message::Grid(Action::Pane(block, s)) => return self.shortcut_on(s, Some(&block)),
            Message::Grid(Action::Resize(block, cols, rows)) => {
                if let Some(demo) = &mut self.demo {
                    demo.resize(&block, cols, rows);
                }
                if let Some(host) = self.host() {
                    host.resize(&block, cols, rows, self.metrics.cell_px());
                }
            }
            Message::Grid(Action::Lone(grid)) => self.lone = Some(grid),
            Message::Grid(Action::CopyKey(block, key, rows)) => return self.copy_key_rows(Some(&block), key, rows),
            // Scroll copy mode's view while keeping its cursor on screen.
            Message::Grid(Action::Scroll(block, lines)) if self.copy_here(&block) => {
                return self.copy_op(CopyOp::Scroll(lines.clamp(-9999, 9999) as i32));
            }
            Message::Grid(Action::Wheel(block, _, _, lines)) if self.copy_here(&block) => {
                return self.copy_op(CopyOp::Scroll(lines));
            }
            // Clicking exits copy mode and swallows the rest of that click gesture.
            Message::Grid(Action::Select(_, step, _)) if self.copy.is_some() || self.copy_click => match step {
                rex_backend::Select::Press(_) => {
                    self.copy_click = true;
                    return self.end_copy(Ending::Now);
                }
                rex_backend::Select::Release => self.copy_click = false,
                _ => {}
            },
            Message::Grid(Action::Mouse(_, report, ..)) if self.copy.is_some() || self.copy_click => match report {
                rex_backend::Mouse::Press(rex_backend::Button::Left) => {
                    self.copy_click = true;
                    return self.end_copy(Ending::Now);
                }
                rex_backend::Mouse::Release(rex_backend::Button::Left) => self.copy_click = false,
                _ => {}
            },
            Message::Grid(Action::PastePrimary(_)) if self.copy.is_some() => {}
            Message::Grid(Action::OpenLink(uri)) => {
                return Task::perform(rex_backend::open_link(uri.clone()), move |r| {
                    cosmic::Action::App(Message::LinkOpened(uri, r))
                });
            }
            Message::LinkOpened(uri, opened) => self.pane_problem = opened.err().map(|e| format!("Couldn't open {uri}: {e}")),
            Message::Grid(Action::FindCorner(block, corner)) => {
                if let Some(id) = self.current.clone()
                    && let Some(find) = self.finds.get_mut(&(id, block))
                {
                    find.corner = corner;
                }
            }
            Message::Grid(Action::Drop(block)) => {
                // Focus the pane that received the drop before its URI list arrives.
                if let Some(id) = self.current.clone().filter(|_| self.takes_drops()) {
                    if let Some(host) = self.boxes.host(&id) {
                        host.focus(&block);
                    }
                    self.drop_target = Some((id, block));
                }
            }
            Message::Dropped(data) => {
                if let Some((id, block)) = self.drop_target.take().filter(|_| self.takes_drops()) {
                    self.send_files(&id, &block, uris::paths(&data));
                }
            }
            Message::Grid(action) => {
                let (Some(host), Some((_, now))) = (self.host(), self.here()) else {
                    return Task::none();
                };
                match action {
                    Action::Focus(block) => host.focus(&block),
                    Action::Key(key) => {
                        if let Some(block) = now.focused() {
                            host.key(block, &key);
                            // Draw what was typed now, not when the server next speaks.
                            if key.action != rex_backend::KeyAction::Release {
                                return self.current.clone().map_or_else(Task::none, |id| {
                                    self.update(Message::Wake(id))
                                });
                            }
                        }
                    }
                    Action::Scroll(block, n) => host.scroll(&block, n),
                    Action::Wheel(block, x, y, lines) => host.wheel(&block, x, y, lines),
                    Action::Select(block, step, at) => {
                        let revision = host.selection(&block, step, at);
                        if let (rex_backend::Select::Release, Some(revision), Some(id)) =
                            (step, revision, self.current.clone())
                        {
                            self.primary = Some((id, block, revision));
                        }
                    }
                    Action::Mouse(block, report, cell, mods) => host.mouse(&block, report, cell, &mods),
                    Action::Menu(block) => self.menu_pane = Some(block),
                    Action::PastePrimary(block) => {
                        let Some(id) = self.current.clone() else { return Task::none() };
                        return clipboard::read_primary()
                            .map(move |t| cosmic::Action::App(Message::Pasted(id.clone(), block.clone(), t)));
                    }
                    Action::Resize(..)
                    | Action::Lone(..)
                    | Action::Shortcut(_)
                    | Action::Pane(..)
                    | Action::FindCorner(..)
                    | Action::CopyKey(..)
                    | Action::OpenLink(_)
                    | Action::Drop(_) => {}
                }
            }
            // Drop clipboard reads that complete after entering copy mode.
            Message::Pasted(..) | Message::Paste(..) if self.copy.is_some() => {}
            Message::Paste(id, block, clip) => return self.paste(id, block, clip),
            Message::Pasted(id, block, text) => {
                if let (Some(host), Some(text)) =
                    (self.boxes.host(&id), text.filter(|t| !t.is_empty()))
                {
                    host.paste(&block, text);
                }
            }
            Message::SelectBox(id) => return self.show_box(&id),
            Message::OpenSession(id, session) => {
                if let Some(host) = self.boxes.host(&id) {
                    host.select(session, self.arrival());
                }
                return self.show_box(&id);
            }
            Message::Tab(window) => {
                if let (Some(host), Some((_, now))) = (self.host(), self.here())
                    && let Some(session) = now.session.clone()
                {
                    host.open(session, Some(window), self.arrival());
                }
            }
            Message::TabMenu(t) => self.menu_tab = Some(t),
            Message::AskRenameTab(t) => self.rename_tab(t),
            Message::HoverOn(row) => self.hover = Some(row),
            Message::HoverOff(row) => {
                if self.hover.as_ref() == Some(&row) {
                    self.hover = None;
                }
            }
            Message::FoldHost(id) => {
                self.folded.toggle_host(&id);
                self.save_folds();
                return self.refresh();
            }
            Message::FoldSession(id, session) => {
                self.folded.toggle_session(&id, &session);
                self.save_folds();
            }
            Message::OpenTab(t) => {
                self.activity = None;
                if let Some(host) = self.boxes.host(&t.id) {
                    host.open(t.session, Some(t.window), self.arrival());
                }
                return self.show_box(&t.id);
            }
            Message::NewTabIn(id, session) => {
                let here = self.here().is_some_and(|(c, now)| c.id == id && now.session.as_deref() == Some(session.as_str()));
                if here {
                    return self.shortcut(Shortcut::NewTab);
                }
                if let Some(host) = self.boxes.host(&id) {
                    host.select(session.clone(), self.arrival());
                    host.new_tab(&session, None);
                }
                return self.show_box(&id);
            }
            Message::HostMenu(id) => self.menu_host = Some(id),
            Message::HostAct(act) => {
                let Some(id) = self.menu_host.clone() else { return Task::none() };
                return self.update(match act {
                    sidebar::HostAct::Settings => Message::HostSettings(id),
                    sidebar::HostAct::NewSession => Message::NewSession(id),
                    sidebar::HostAct::Connect => Message::Connect(id),
                    sidebar::HostAct::Disconnect => Message::Disconnect(id),
                    sidebar::HostAct::Remove => Message::AskRemove(id),
                });
            }
            Message::TabCommand(command) => {
                let Some(t) = self.menu_tab.clone() else { return Task::none() };
                match command {
                    ui::TabCommand::New => return self.update(Message::NewTabIn(t.id, t.session)),
                    ui::TabCommand::Close => return self.ask_close_tab(t),
                    ui::TabCommand::MoveToSession(later) => return self.transfer_tab(t, later),
                    ui::TabCommand::CopyLink => return self.copy_link(&t.id, &t.session, Some(&t.window)),
                    ui::TabCommand::Rename => self.rename_tab(t),
                }
            }
            Message::Contrast(contrast) => {
                self.contrast = contrast;
                self.cache.set_contrast(contrast.ratio());
                self.save("the contrast setting", |s| s.set(CONTRAST_KEY, contrast.ratio()));
            }
            Message::Toolbar(toolbar) => {
                self.toolbar = toolbar;
                self.switcher = None;
                // libcosmic draws the sidebar whenever its nav bar is active, so Above closes it.
                let slide = self.slide(|core| core.nav_bar_set_toggled(toolbar.sidebar()));
                self.save("the toolbar layout", |s| s.set(TOOLBAR_KEY, toolbar.key()));
                return slide;
            }
            Message::View(command) => {
                let size = match command {
                    ui::ViewCommand::Bigger => self.font_size + FONT_STEP,
                    ui::ViewCommand::Smaller => self.font_size - FONT_STEP,
                    ui::ViewCommand::Reset => self.base_size,
                    ui::ViewCommand::Settings => return self.prefs(prefs::Act::Open(None)),
                }
                .clamp(FONT_MIN, FONT_MAX);
                if size != self.font_size {
                    self.font_size = size;
                    self.metrics = measure(size, self.metrics.scale, self.metrics.term);
                }
            }
            Message::PaneCommand(ui::PaneCommand::ShowToolbar) => {
                return self.update(Message::TabLook(look::TabLook { toolbar: look::ToolbarBehavior::Always, ..self.tabs }));
            }
            Message::PaneCommand(command) => {
                let Some(now) = self.here().map(|(_, s)| s) else { return Task::none() };
                let Some(block) = self
                    .menu_pane
                    .clone()
                    .filter(|b| now.panes.iter().any(|p| &p.block == b))
                    .or_else(|| now.focused().map(str::to_owned))
                else {
                    return Task::none();
                };
                let tab = now.tab.clone();
                let on = |app: &mut Self, s| app.shortcut_on(s, Some(&block));
                match command {
                    ui::PaneCommand::Copy => return self.copy(&block),
                    ui::PaneCommand::Paste => return on(self, Shortcut::Paste),
                    // Keep copy mode's selection and screen intact.
                    ui::PaneCommand::SelectAll | ui::PaneCommand::Clear if self.copy.is_some() => {}
                    ui::PaneCommand::SelectAll => {
                        if let Some(host) = self.host() {
                            let nowhere = rex_backend::Pointer { cell: (0, 0), position: (0.0, 0.0), cell_width: 1.0, height: 1.0 };
                            host.selection(&block, rex_backend::Select::All, nowhere);
                        }
                    }
                    ui::PaneCommand::Clear => {
                        if let Some(host) = self.host() {
                            host.clear(&block);
                        }
                    }
                    ui::PaneCommand::SplitRight => return on(self, Shortcut::SplitRight),
                    ui::PaneCommand::SplitDown => return on(self, Shortcut::SplitDown),
                    ui::PaneCommand::Zoom => return on(self, Shortcut::Zoom),
                    ui::PaneCommand::ClosePane => return on(self, Shortcut::ClosePane),
                    ui::PaneCommand::CloseTab => {
                        if let Some(t) = tab.and_then(|window| self.here_tab(window)) {
                            return self.ask_close_tab(t);
                        }
                    }
                    // Handled above: it needs no pane.
                    ui::PaneCommand::ShowToolbar => {}
                }
            }
            Message::AskCloseTab(t) => return self.ask_close_tab(t),
            Message::DialogArmed(n) => {
                if let Some(
                    Dialog::CloseTab { number, armed, .. }
                    | Dialog::CloseSession { number, armed, .. }
                    | Dialog::ClosePane { number, armed, .. }
                    | Dialog::KeysOnly { number, armed, .. }
                    | Dialog::HostKey { number, armed, .. },
                ) = &mut self.dialog
                    && *number == n
                {
                    *armed = true;
                }
            }
            Message::SessionMenu(id, session) => {
                self.switcher = None;
                self.menu_session = Some((id, session));
            }
            Message::SessionCommand(command) => {
                let Some((id, session)) = self.menu_session.clone() else { return Task::none() };
                let (Some(config), Some(now)) = (self.boxes.config(&id), self.snapshot(&id)) else {
                    return Task::none();
                };
                let Some(index) = now.sessions.iter().position(|s| s.id == session) else {
                    return Task::none();
                };
                let label = now.sessions[index].label.clone();
                match command {
                    ui::SessionCommand::Open => return self.update(Message::OpenSession(id, session)),
                    ui::SessionCommand::MoveUp if index > 0 => {
                        return self.update(Message::MoveSession { id, session, slot: index - 1 });
                    }
                    ui::SessionCommand::MoveDown => {
                        return self.update(Message::MoveSession { id, session, slot: index + 2 });
                    }
                    ui::SessionCommand::MoveUp => {}
                    ui::SessionCommand::CopyLink => return self.copy_link(&id, &session, None),
                    ui::SessionCommand::Rename => {
                        self.dialog = Some(Dialog::RenameSession { config: config.clone(), session, label });
                    }
                    ui::SessionCommand::Close if !self.tabs.confirm_close => {
                        return self.update(Message::CloseSession { id, session });
                    }
                    ui::SessionCommand::Close => {
                        // Only the session on screen has its tabs known here.
                        let tabs = (now.session.as_ref() == Some(&session)).then_some(now.tabs.len());
                        let config = config.clone();
                        self.sheets += 1;
                        let number = self.sheets;
                        self.dialog = Some(Dialog::CloseSession { config, session, label, tabs, number, armed: false });
                        return Task::perform(rex_backend::pause(Duration::from_millis(300)), move |()| {
                            cosmic::Action::App(Message::DialogArmed(number))
                        });
                    }
                }
            }
            Message::MoveSession { id, session, slot } => {
                if let Some(host) = self.boxes.host(&id) {
                    host.move_session(&session, slot);
                }
            }
            Message::CloseSession { id, session } => {
                self.dialog = None;
                if let Some(host) = self.boxes.host(&id) {
                    host.close_session(&session);
                }
            }
            Message::RenameSession => {
                if let Some(Dialog::RenameSession { config, session, label }) = &self.dialog
                    && !label.trim().is_empty()
                {
                    if let Some(host) = self.boxes.host(&config.id) {
                        host.rename_session(session, label.trim());
                    }
                    self.dialog = None;
                }
            }
            Message::CloseTab { id, session, window } => {
                self.dialog = None;
                let ends = self.last_tab_ends_session(&id, &session, &window);
                if let Some(host) = self.boxes.host(&id) {
                    if ends {
                        host.close_session(&session);
                    } else {
                        host.close_tab(&session, &window);
                    }
                    self.closing.push((id, window, Instant::now()));
                }
            }
            Message::ClosePane { id, session, block } => {
                self.dialog = None;
                if let Some(host) = self.boxes.host(&id) {
                    host.close_pane(&session, &block);
                    self.finds.retain(|(b, k)| (b, k) != (&id, &block));
                    self.closing_panes.push((id, block, Instant::now()));
                }
            }
            Message::RenameDraft(text) => {
                if let Some(Dialog::Rename { label, .. } | Dialog::RenameSession { label, .. }) = &mut self.dialog {
                    *label = text;
                }
            }
            Message::RenameTab => {
                if let Some(Dialog::Rename { config, session, window, label }) = self.dialog.take()
                    && let Some(host) = self.boxes.host(&config.id)
                {
                    host.rename_tab(&session, &window, label.trim());
                }
            }
            Message::Surface(action) => return cosmic::task::message(cosmic::Action::Surface(action)),
            Message::ToggleInbox => {
                let open = self.core.show_context();
                return self.slide(|core| core.set_show_context(!open));
            }
            Message::CloseInbox => return self.slide(|core| core.set_show_context(false)),
            Message::Settings(act) => return self.prefs(act),
            // Close dialogs first, then menus (Settings handles its own Escape via prefs::Act::Escape).
            Message::Escape(free) => {
                if self.dialog.is_some() {
                    if free {
                        self.dismiss();
                    }
                } else if self.switcher.is_some() || self.activity.is_some() || self.palette.is_some() || (free && self.reveal.held) {
                    return self.update(Message::CloseMenu);
                }
            }
            Message::SlideDone => {
                if self.slide_until.is_some_and(|until| until <= Instant::now()) {
                    self.slide_until = None;
                }
            }
            Message::Font(at) => {
                let family = if at == 0 { Some(String::new()) } else { self.fonts.get(at).cloned() };
                let Some(family) = family else { return Task::none() };
                self.font = family;
                self.save("the terminal font", |s| s.set(FONT_KEY, &self.font));
                self.apply_font();
            }
            Message::AllFonts(all) => {
                self.all_fonts = all;
                self.save("the font list choice", |s| s.set(ALL_FONTS_KEY, all));
                self.list_fonts();
            }
            Message::FontSize(size) => {
                if !size_allowed(size) {
                    return Task::none();
                }
                self.base_size = size;
                self.font_size = size;
                self.metrics = measure(size, self.metrics.scale, self.metrics.term);
                self.save("the font size", |s| s.set(FONT_POINTS_KEY, size));
            }
            Message::Vim(on) => {
                self.vim = on;
                self.save("the Vim motions setting", |s| s.set(VIM_KEY, on));
            }
            Message::Untell(n) => {
                if self.toast.as_ref().is_some_and(|(shown, _)| *shown == n) {
                    self.toast = None;
                }
            }
            Message::OpenAtLogin(on) => {
                let Some((path, _)) = &self.login else { return Task::none() };
                match autostart::set(path, on) {
                    Ok(()) => {
                        if let Some(login) = &mut self.login {
                            login.1 = on;
                        }
                    }
                    Err(error) => {
                        let body = format!("{}: {error}", path.display());
                        self.dialog = Some(Dialog::Said { title: "Open at login didn't change".into(), body });
                    }
                }
            }
            Message::CopyOnSelect(on) => {
                self.copy_on_select = on;
                self.save("the copy on selection setting", |s| s.set(COPY_ON_SELECT_KEY, on));
            }
            Message::CopyShine(on) => {
                self.copy_shine = on;
                if !on {
                    self.shine = None;
                }
                self.save("the copy animation setting", |s| s.set(COPY_SHINE_KEY, on));
            }
            Message::Panes(look) => {
                let look = look.normalize();
                if look != self.panes {
                    self.panes = look;
                    self.cache.set_look(look);
                    self.save("the pane settings", |s| s.set(PANES_KEY, look));
                }
            }
            Message::TermLook(look) => {
                let look = look.normalize();
                let old = self.metrics.term;
                if look != old {
                    if look.cursor != old.cursor {
                        self.boxes.set_cursor_style(look.cursor.shape());
                        if let Some(demo) = &mut self.demo {
                            demo.set_cursor_style(look.cursor.shape());
                        }
                    }
                    self.cache.reset();
                    self.metrics = measure(self.font_size, self.metrics.scale, look);
                    self.save("the terminal settings", |s| s.set(TERM_KEY, look));
                }
            }
            Message::TabLook(tabs) => {
                if tabs != self.tabs {
                    if tabs.undo_close != self.tabs.undo_close {
                        self.boxes.set_undo_close(tabs.undo_close.secs());
                    }
                    if tabs.toolbar != self.tabs.toolbar {
                        // Reset any revealed floating toolbar when changing toolbar behavior.
                        self.reveal = toolbar::Reveal::default();
                        self.core.window.show_headerbar = tabs.toolbar == look::ToolbarBehavior::Always;
                    }
                    self.tabs = tabs;
                    self.cache.set_icons(tabs.icons, tabs.icon_color);
                    self.save("the tab settings", |s| s.set(TABS_KEY, tabs));
                }
            }
            Message::Pointer(y) => {
                if let Some(at) = self.reveal.pointer(y, Instant::now()) {
                    let wait = at.saturating_duration_since(Instant::now());
                    return Task::perform(rex_backend::pause(wait), |()| cosmic::Action::App(Message::RevealTick));
                }
            }
            Message::Pressed(true) => {
                let floating = self.toolbar_floats();
                self.reveal.press(floating);
            }
            Message::Pressed(false) => self.reveal.release(),
            Message::RevealTick => {
                self.reveal.poll(Instant::now());
            }
            Message::Window(cosmic::app::Action::ToggleNavBar) => return self.slide(Core::nav_bar_toggle),
            Message::Window(action) => return Task::done(cosmic::Action::Cosmic(action)),
            Message::Theme(dark, id) => {
                self.themes.pair.set(dark, id);
                let (key, id) = if dark { (THEME_DARK_KEY, &self.themes.pair.dark) } else { (THEME_LIGHT_KEY, &self.themes.pair.light) };
                self.save("the theme", |s| s.set(key, id));
                if dark == self.themes.dark() {
                    return self.show_theme();
                }
            }
            Message::ThemesRead(all) => self.themes.all = Some(all),
            Message::ThemeQuery(query) => self.themes.query = query.chars().take(100).collect(),
            Message::ImportTheme => {
                self.themes.notice = None;
                return Task::perform(theme_file(), |file| cosmic::Action::App(Message::ThemeFile(file)));
            }
            Message::ThemeFile(Ok(None)) => {}
            Message::ThemeFile(Ok(Some(path))) => return self.imported(rex_backend::Library::from_env().import(&path)),
            Message::ThemeFile(Err(error)) => self.themes.notice = Some(error),
            Message::ImportGhostty(name) => return self.imported(rex_backend::Library::from_env().import_ghostty(&name)),
            Message::ExtendedPalette(dark, on) => {
                self.themes.extended[usize::from(dark)] = on;
                self.save("the theme", |s| s.set(if dark { EXTENDED_DARK_KEY } else { EXTENDED_LIGHT_KEY }, on));
                if dark == self.themes.dark() {
                    return self.show_theme();
                }
            }
            Message::AskRemoveTheme(id) => {
                let theme = self.themes.all.as_deref().unwrap_or_default().iter().find(|t| t.id == id);
                self.dialog = theme.map(|t| Dialog::RemoveTheme(t.id.clone(), t.name.clone()));
            }
            Message::RemoveTheme(id) => {
                let Some(Dialog::RemoveTheme(_, name)) = self.dialog.take() else { return Task::none() };
                if let Err(error) = rex_backend::Library::from_env().remove(&id) {
                    self.themes.notice = Some(error);
                    return Task::none();
                }
                self.themes.notice = Some(format!("Removed “{name}”."));
                if let Some(all) = &self.themes.all {
                    self.themes.all = Some(all.iter().filter(|t| t.id != id).cloned().collect());
                }
                let using = [false, true].into_iter().filter(|&dark| self.themes.pair.get(dark) == id);
                let fallback: Vec<_> = using.map(|dark| Message::Theme(dark, themes::SERVER.to_owned())).collect();
                return Task::batch(fallback.into_iter().map(|m| self.update(m)).collect::<Vec<_>>());
            }
            // An End from an earlier copy mode is ignored by a pane in a newer one.
            Message::CopyEnd(key, epoch) => return self.send_copy(&key, epoch, CopyOp::End, None),
            Message::Notifications(new) => {
                for (key, on) in new.changes(self.notifications) {
                    self.save("a notification setting", |s| s.set(key, on));
                }
                self.notifications = new;
            }
            Message::TestNotification => {
                self.tested = None;
                let _ = self.notifier.0.send(notify::Command::Test);
            }
            Message::ReadAgents => {
                self.agents = None;
                return self.read_agents();
            }
            Message::AgentsRead(n, read) => {
                if n == self.agents_asked {
                    self.agents = Some(read);
                }
            }
            Message::AskAgents(change, naming) => {
                self.sheets += 1;
                let n = self.sheets;
                self.dialog = Some(Dialog::Agents { change: change.clone(), naming, number: n, steps: None, running: false });
                if self.demo.is_some() {
                    return self.update(Message::AgentsPreviewed(n, Ok(rex_backend::demo::skill_steps(&change))));
                }
                return Task::perform(rex_backend::skill_change(change, naming, true), move |r| cosmic::Action::App(Message::AgentsPreviewed(n, r)));
            }
            Message::AgentsPreviewed(n, read) => {
                if let Some(Dialog::Agents { number, steps, .. }) = &mut self.dialog
                    && *number == n
                {
                    *steps = Some(read);
                }
            }
            Message::ChangeAgents => {
                let Some(Dialog::Agents { change, naming, number, steps: Some(Ok(_)), running: running @ false }) = &mut self.dialog else {
                    return Task::none();
                };
                *running = true;
                let naming = matches!(change, rex_backend::SkillChange::Setup { .. }).then_some(*naming);
                let (n, change) = (*number, change.clone());
                if self.demo.is_some() {
                    return self.update(Message::AgentsChanged(n, naming, Ok(Vec::new())));
                }
                return Task::perform(rex_backend::skill_change(change, naming.unwrap_or(self.agent_naming), false), move |r| {
                    cosmic::Action::App(Message::AgentsChanged(n, naming, r))
                });
            }
            Message::AgentsChanged(n, naming, done) => {
                let shown = matches!(&self.dialog, Some(Dialog::Agents { number, .. }) if *number == n);
                match done {
                    Ok(_) => {
                        if let Some(naming) = naming {
                            self.set_agent_naming(naming);
                        }
                        if shown {
                            self.dialog = None;
                        }
                    }
                    Err(why) => {
                        if let Some(Dialog::Agents { running, steps, .. }) = self.dialog.as_mut().filter(|_| shown) {
                            (*running, *steps) = (false, Some(Err(why)));
                        }
                    }
                }
                return self.read_agents();
            }
            Message::AgentNaming(on) => {
                // Require a known status so installed agents are not left out of sync with the saved flag.
                let Some(Ok(agents)) = &self.agents else { return Task::none() };
                let set_up: Vec<String> = agents.iter().filter(|a| a.has_rex).map(|a| a.id.clone()).collect();
                if set_up.is_empty() {
                    self.set_agent_naming(on);
                } else {
                    return self.update(Message::AskAgents(rex_backend::SkillChange::Setup { agents: set_up, force: false }, on));
                }
            }
            Message::Notified(notify::Event::Tested(result)) => self.tested = Some(result),
            Message::Notified(notify::Event::Clicked(target, token)) => {
                self.notified.remove(&target);
                let _ = self.notifier.0.send(notify::Command::Seen(target.clone()));
                // Pass Wayland activation token so the compositor raises the window.
                let raise = token.map_or_else(Task::none, |t| Task::done(cosmic::Action::Cosmic(cosmic::app::Action::Activate(t))));
                let open = match (target.session, target.window) {
                    (Some(session), Some(window)) => self.update(Message::OpenTab(sidebar::TabRef { id: target.id, session, window })),
                    (Some(session), None) => self.update(Message::OpenSession(target.id, session)),
                    (None, _) => self.show_box(&target.id),
                };
                return Task::batch([raise, open]);
            }
            Message::WindowFocus(window, on) => {
                self.focus.retain(|w| *w != window);
                if on {
                    self.focus.push(window);
                }
                self.track_all();
            }
            // A popup can close without emitting an Unfocused event first.
            Message::WindowClosed(window) => {
                if self.settings_id() == Some(window) {
                    self.settings_closed();
                }
                return self.update(Message::WindowFocus(window, false));
            }
            // libcosmic only updates corner radius on the window whose state changed, so sync Settings with the main window.
            Message::WindowSharp(window, sharp) => {
                if let Some(id) = self.settings_id().filter(|_| self.core.main_window_is(window)) {
                    let corners = self.core.corners(&cosmic::theme::active(), !sharp);
                    return cosmic::iced::platform_specific::shell::commands::corner_radius::corner_radius(id, corners).discard();
                }
            }
            Message::WindowOpened(window) => {
                if self.settings_id() == Some(window) {
                    return self.focus_search();
                }
            }
            Message::Heard(window, heard) => {
                if self.settings_id() == Some(window) {
                    return match *heard {
                        Message::Escape(free) => self.prefs(prefs::Act::Escape(free)),
                        Message::Settings(act) => self.prefs(act),
                        // Ignore main-window shortcuts, menu keys, and find keys in Settings.
                        _ => Task::none(),
                    };
                }
                // Drop events from popup surfaces and ignore Settings actions on the main window.
                if self.core.main_window_is(window) && !matches!(*heard, Message::Settings(_)) {
                    return self.update(*heard);
                }
            }
            Message::MoveBox(id, slot) => {
                self.problem = self.boxes.move_box(&id, slot).err();
                return self.refresh();
            }
            Message::Copy(text) => return clipboard::write(text),
            Message::AddBox => {
                self.switcher = None;
                self.dialog = Some(Dialog::Add {
                    label: String::new(),
                    address: String::new(),
                    shell: String::new(),
                    folder: String::new(),
                    error: None,
                    tailnet: None,
                });
                return Task::perform(rex_backend::tailnet(), |found| cosmic::Action::App(Message::Tailnet(found)));
            }
            Message::Tailnet(found) => {
                if let Some(Dialog::Add { tailnet, .. }) = &mut self.dialog {
                    *tailnet = Some(found);
                }
            }
            Message::PickMachine(endpoint) => {
                if let Some(Dialog::Add { address, error, .. }) = &mut self.dialog {
                    *address = endpoint;
                    *error = None;
                }
            }
            Message::MakeKey => {
                return match rex_backend::make_key_program() {
                    Ok(program) => self.run_here("Make SSH key", program),
                    Err(e) => self.key_said(KeyCheck::Fails(e)),
                };
            }
            Message::InstallKey => {
                let Some(config) = self.panel_host() else { return Task::none() };
                return match rex_backend::install_key_program(&config.endpoint) {
                    Ok(program) => {
                        let label = format!("Install key on {}", config.label);
                        self.run_here(&label, program)
                    }
                    Err(e) => self.key_said(KeyCheck::Fails(e)),
                };
            }
            Message::CheckKey => {
                let Some(config) = self.panel_host() else { return Task::none() };
                let Some(panel) = &mut self.host_panel else { return Task::none() };
                panel.checking = true;
                let (id, endpoint) = (config.id, config.endpoint);
                return Task::perform(rex_backend::check_key(endpoint.clone()), move |found| {
                    cosmic::Action::App(Message::Checked(id.clone(), endpoint.clone(), found))
                });
            }
            Message::Checked(id, endpoint, found) => {
                // A check of an address the box no longer has says nothing about it.
                let current = self.boxes.config(&id).is_some_and(|c| c.endpoint == endpoint);
                if let Some(panel) = &mut self.host_panel
                    && panel.id == id
                    && current
                {
                    (panel.checking, panel.check) = (false, Some(found));
                    return Task::perform(rex_backend::key_state(), |state| cosmic::Action::App(Message::KeyStateIs(state)));
                }
            }
            Message::AskKeysOnly => {
                // Only from a page whose last check found the key working.
                let works = self.host_panel.as_ref().is_some_and(|p| !p.checking && p.check == Some(KeyCheck::Works));
                let Some(config) = self.panel_host().filter(|_| works) else { return Task::none() };
                self.sheets += 1;
                let number = self.sheets;
                self.dialog = Some(Dialog::KeysOnly { config, number, armed: false });
                return Task::perform(rex_backend::pause(Duration::from_millis(600)), move |()| {
                    cosmic::Action::App(Message::DialogArmed(number))
                });
            }
            Message::KeysOnly => {
                let Some(Dialog::KeysOnly { config, armed: true, .. }) = &self.dialog else { return Task::none() };
                let config = config.clone();
                return match rex_backend::keys_only_program(&config.endpoint) {
                    Ok(program) => self.run_here(&format!("Keys only on {}", config.label), program),
                    Err(e) => {
                        self.dialog = None;
                        self.key_said(KeyCheck::Fails(e))
                    }
                };
            }
            Message::KeyStateIs(found) => {
                // Asked only for SSH hosts, when the page opens and after each check: a key made or
                // removed outside the app since then shows here too.
                if let Some(panel) = &mut self.host_panel {
                    (panel.key, panel.own_key) = (found, rex_backend::own_key());
                }
            }
            Message::AddToAgent => {
                return match rex_backend::add_to_agent_program() {
                    Ok(program) => self.run_here("Add key to SSH agent", program),
                    Err(e) => self.key_said(KeyCheck::Fails(e)),
                };
            }
            Message::ScanHostKey(id) => {
                let Some(config) = self.boxes.config(&id).cloned() else { return Task::none() };
                self.sheets += 1;
                let number = self.sheets;
                let endpoint = config.endpoint.clone();
                self.dialog = Some(Dialog::HostKey { config, number, key: None, armed: false, trusting: false });
                return Task::perform(rex_backend::scan_host_key(endpoint), move |key| {
                    cosmic::Action::App(Message::Scanned(number, key))
                });
            }
            Message::Scanned(n, found) => {
                if let Some(Dialog::HostKey { number, key, .. }) = &mut self.dialog
                    && *number == n
                {
                    let ok = found.is_ok();
                    *key = Some(found);
                    // Readable for a moment before Trust takes a click.
                    if ok {
                        return Task::perform(rex_backend::pause(Duration::from_millis(600)), move |()| {
                            cosmic::Action::App(Message::DialogArmed(n))
                        });
                    }
                }
            }
            Message::TrustHostKey => {
                let Some(Dialog::HostKey { number, key: Some(Ok(key)), armed: true, trusting, .. }) = &mut self.dialog else {
                    return Task::none();
                };
                *trusting = true;
                let (n, key) = (*number, key.clone());
                return Task::perform(rex_backend::trust_host_key(key), move |done| {
                    cosmic::Action::App(Message::Trusted(n, done))
                });
            }
            Message::Trusted(n, done) => {
                let Some(Dialog::HostKey { number, config, key, trusting, .. }) = &mut self.dialog else { return Task::none() };
                if *number != n {
                    return Task::none();
                }
                match done {
                    Ok(()) => {
                        let id = config.id.clone();
                        self.dialog = None;
                        self.reconnect(&id);
                        return self.refresh();
                    }
                    Err(why) => (*trusting, *key) = (false, Some(Err(why))),
                }
            }
            Message::AskStart(id) => {
                let Some(config) = self.boxes.config(&id).cloned() else { return Task::none() };
                self.sheets += 1;
                let preview = rex_backend::start_preview(&config.endpoint);
                self.dialog = Some(Dialog::Start { config, number: self.sheets, preview, running: false, result: None });
            }
            Message::StartServer => {
                let Some(Dialog::Start { config, number, preview: Ok(_), running: running @ false, result: None }) = &mut self.dialog
                else {
                    return Task::none();
                };
                *running = true;
                let (n, endpoint) = (*number, config.endpoint.clone());
                return Task::perform(rex_backend::start_server(endpoint), move |r| {
                    cosmic::Action::App(Message::StartedServer(n, r))
                });
            }
            Message::StartedServer(n, found) => {
                if let Some(Dialog::Start { config, number, running, result, .. }) = &mut self.dialog
                    && *number == n
                {
                    let ready = matches!(found, Ok(Started::Ready));
                    (*running, *result) = (false, Some(found));
                    if ready {
                        let id = config.id.clone();
                        self.reconnect(&id);
                        return self.refresh();
                    }
                }
            }
            Message::InstallRex(id) => {
                let Some(config) = self.boxes.config(&id) else { return Task::none() };
                let endpoint = config.endpoint.clone();
                return Task::perform(rex_backend::install_program(endpoint), move |r| {
                    cosmic::Action::App(Message::InstallReady(id.clone(), r))
                });
            }
            Message::InstallReady(id, found) => {
                let Some(config) = self.boxes.config(&id).cloned() else { return Task::none() };
                match found {
                    Ok(program) => return self.run_here(&format!("Install Rex on {}", config.label), program),
                    Err(why) => {
                        self.dialog = Some(Dialog::Said { title: format!("Rex can't be installed on {} from here", config.label), body: why });
                    }
                }
            }
            Message::UseEndpoint(id, endpoint) => {
                self.dialog = None;
                return self.host_settings(&id, Some(endpoint));
            }
            Message::LocalServer(Ok(started)) => {
                // Connect now rather than at the link's next retry.
                if started
                    && let Some(host) =
                        self.boxes.iter().find(|c| c.is_this_computer()).and_then(|c| self.boxes.host(&c.id))
                {
                    host.reconnect();
                }
            }
            Message::LocalServer(Err(why)) => self.problem = Some(why),
            Message::NewSession(id) => return self.pick(Some(switcher::Pick::Create { id, label: None })),
            Message::ToggleSwitcher => {
                let shown = self.current.as_deref().and_then(|id| self.boxes.config(id)).is_some();
                if self.switcher.take().is_none() && !self.modal() && shown {
                    self.close_palette();
                    self.activity = None;
                    self.switcher = Some(Switcher::default());
                    return self.focus_field(switcher_filter());
                }
            }
            // Close the filter menu first on Escape or outside click without closing the Activity popover.
            Message::CloseMenu if self.activity.as_ref().is_some_and(|open| open.menu) => {
                if let Some(open) = &mut self.activity {
                    open.menu = false;
                }
                return self.focus_field(activity_filter());
            }
            Message::CloseMenu => {
                self.switcher = None;
                self.activity = None;
                self.reveal.held = false;
                self.close_palette();
            }
            Message::FocusSwitcher => return self.focus_field(switcher_filter()),
            Message::SwitcherFilter(text) => {
                if let Some(open) = &mut self.switcher {
                    *open = Switcher { filter: text, cursor: None };
                }
            }
            Message::MenuMove(step) => {
                if let Some(open) = &self.palette {
                    let (at, rows) = if let Some(ask) = &open.ask {
                        let rows = self.pick_rows();
                        let from = palette::pick_highlight(&rows, ask.cursor.as_ref());
                        let cursor = palette::moved(&rows, from.as_ref(), step);
                        let at = cursor.as_ref().and_then(|c| rows.iter().position(|r| r == c));
                        if let Some(ask) = self.palette.as_mut().and_then(|open| open.ask.as_mut()) {
                            ask.cursor = cursor;
                        }
                        (at, rows.len())
                    } else {
                        let rows: Vec<palette::Command> =
                            self.commands(&open.filter).into_iter().map(|r| r.command).collect();
                        let cursor = palette::moved(&rows, open.cursor.as_ref(), step);
                        let at = cursor.as_ref().and_then(|c| rows.iter().position(|r| r == c));
                        if let Some(open) = &mut self.palette {
                            open.cursor = cursor;
                        }
                        (at, rows.len())
                    };
                    return snap_to(palette_list(), at, rows);
                }
                if let Some(open) = &self.activity {
                    if open.menu {
                        return Task::none();
                    }
                    let boxes = self.activity_boxes();
                    let keys = activity_list::keys(&self.activity_sections(&boxes, &open.filter));
                    let cursor = palette::moved(&keys, open.cursor.as_ref(), step);
                    let at = cursor.as_ref().and_then(|c| keys.iter().position(|k| k == c));
                    if let Some(open) = &mut self.activity {
                        open.cursor = cursor;
                    }
                    return snap_to(activity_list(), at, keys.len());
                }
                let Some(open) = &self.switcher else { return Task::none() };
                let menu = self.menu(&open.filter);
                let cursor = menu.moved(open.cursor.as_ref(), step);
                let rows = menu.rows();
                let at = cursor.as_ref().and_then(|c| rows.iter().position(|r| r == c));
                if let Some(open) = &mut self.switcher {
                    open.cursor = cursor;
                }
                return snap_to(switcher_list(), at, rows.len());
            }
            Message::MenuVim(step) => {
                if self.vim {
                    return self.update(Message::MenuMove(step));
                }
            }
            Message::SwitcherEnter => {
                let open = self.switcher.as_ref();
                let pick = open.and_then(|open| self.menu(&open.filter).highlight(open.cursor.as_ref()));
                return self.pick(pick);
            }
            Message::Pick(pick) => return self.pick(Some(pick)),
            Message::ToggleActivity => {
                if self.activity.take().is_none() && !self.modal() {
                    self.switcher = None;
                    self.close_palette();
                    self.activity = Some(Activity::default());
                    return self.focus_field(activity_filter());
                }
            }
            Message::FocusActivity => return self.focus_field(activity_filter()),
            Message::ActivityFilter(text) => {
                if let Some(open) = &mut self.activity {
                    *open = Activity { filter: text, ..Activity::default() };
                    return scrollable::snap_to(activity_list(), scrollable::RelativeOffset { x: None, y: Some(0.0) });
                }
            }
            Message::ActivityEnter => {
                let Some(open) = self.activity.as_ref().filter(|open| !open.menu) else { return Task::none() };
                let boxes = self.activity_boxes();
                let sections = self.activity_sections(&boxes, &open.filter);
                let lit = palette::highlight(&activity_list::keys(&sections), open.cursor.as_ref());
                let row = lit.and_then(|key| sections.iter().flat_map(|s| &s.rows).find(|r| r.key() == key));
                let open = row.map(|r| Message::OpenTab(sidebar::TabRef { id: r.id.to_owned(), session: r.session.to_owned(), window: r.window.to_owned() }));
                if let Some(open) = open {
                    return self.update(open);
                }
            }
            Message::ActivityMenu => {
                if let Some(open) = &mut self.activity {
                    open.menu = !open.menu;
                    open.cursor = None;
                }
            }
            Message::ActivityChoose(choice) => {
                let closes = choice.closes();
                let boxes: Vec<(&str, bool)> = self.now.iter().map(|(id, s)| (id.as_str(), s.connected)).collect();
                let mut options = self.activity_options.clone();
                options.choose(choice, &boxes);
                if options != self.activity_options {
                    self.activity_options = options;
                    self.save("activity list", |s| s.set(ACTIVITY_KEY, &self.activity_options));
                }
                if let Some(open) = &mut self.activity {
                    open.cursor = None;
                    open.menu &= !closes;
                }
            }
            Message::TogglePalette => {
                if self.palette_shown() {
                    self.close_palette();
                } else if !self.modal() {
                    self.switcher = None;
                    self.activity = None;
                    self.palette = Some(Palette::default());
                    return self.focus_field(palette_filter());
                }
            }
            Message::FocusPalette => return self.focus_field(palette_filter()),
            Message::PaletteFilter(text) => {
                if let Some(open) = &mut self.palette {
                    open.filter = text;
                    open.cursor = None;
                    if let Some(ask) = &mut open.ask {
                        ask.cursor = None;
                    }
                    return scrollable::snap_to(palette_list(), scrollable::RelativeOffset { x: None, y: Some(0.0) });
                }
            }
            Message::PaletteEnter => {
                if let Some(ask) = self.palette.as_ref().and_then(|open| open.ask.as_ref()) {
                    if ask.opened.elapsed() >= ENTER_GUARD
                        && let Some(pick) = palette::pick_highlight(&self.pick_rows(), ask.cursor.as_ref())
                    {
                        self.choose(pick);
                    }
                    return Task::none();
                }
                let open = self.palette.as_ref();
                let rows = open.map(|open| self.commands(&open.filter).into_iter().map(|r| r.command).collect::<Vec<_>>());
                let command = open.zip(rows).and_then(|(open, rows)| palette::highlight(&rows, open.cursor.as_ref()));
                return command.map_or_else(Task::none, |command| self.run(command));
            }
            Message::Run(command) => return self.run(command),
            Message::PickRow(pick) => self.choose(pick),
            Message::FindText(key, text) => {
                if let Some(act) = self.finds.typed(&key, text) {
                    return self.find_act(&key, act);
                }
            }
            Message::FindFocus(key, focused) => self.finds.focused(key, focused),
            // Return keyboard focus to the find input after clicking a bar button.
            Message::FindStep(Some(key), older) => {
                let step = self.find_step(Some(key.clone()), older);
                return Task::batch([step, self.update(Message::FocusFind(key))]);
            }
            Message::FindStep(None, older) => return self.find_step(None, older),
            Message::FindEnter(newer) => {
                let Some(key) = self.finds.typing().cloned() else { return Task::none() };
                if self.copy_on(&key.0, &key.1) {
                    return self.confirm_copy_search(key);
                }
                return self.find_step(Some(key), !newer);
            }
            // Escape closes only the find bar while staying in copy mode.
            Message::FindEscape => {
                if let Some((key, act)) = self.finds.escape() {
                    self.search_closed(&key);
                    return self.find_act(&key, act);
                }
            }
            Message::CloseFind(key) => {
                if let Some(act) = self.finds.close(&key) {
                    self.search_closed(&key);
                    return self.find_act(&key, act);
                }
            }
            Message::FocusFind(key) => {
                if self.finds.take_keyboard(key.clone()) {
                    return self.focus_field(find_input(&key));
                }
            }
            // Let active dialogs handle their own keyboard input.
            Message::Key(shortcut) if self.dialog.is_none() => {
                return self.shortcut(shortcut);
            }
            Message::Key(_) => {}
            Message::HostSettings(id) => return self.host_settings(&id, None),
            Message::HostField(field, value) => {
                if let Some(panel) = &mut self.host_panel {
                    panel.error = None;
                    *(match field {
                        Field::Label => &mut panel.label,
                        Field::Address => &mut panel.address,
                        Field::Shell => &mut panel.shell,
                        Field::Folder => &mut panel.folder,
                    }) = value;
                }
            }
            Message::SaveHost => {
                let Some(old) = self.panel_host() else { return Task::none() };
                let Some(panel) = &mut self.host_panel else { return Task::none() };
                let all = self.boxes.configs();
                let saved = (old.edited(&panel.label, &panel.address, &all))
                    .and_then(|new| new.with_shell(&panel.shell)?.with_folder(&panel.folder))
                    .map(|new| BoxConfig { icon: panel.icon, ..new })
                    .and_then(|new| {
                        let moved = new.endpoint != old.endpoint;
                        self.boxes.replace(new).map(|()| moved)
                    });
                match saved {
                    Ok(moved) => {
                        if let Some(config) = self.boxes.config(&old.id) {
                            panel.reset(config);
                        }
                        // What was found of the key was found at the old address.
                        if moved {
                            panel.check = None;
                            self.connect(&old.id, None);
                        }
                        let told = self.tell("Saved.");
                        return Task::batch([told, self.refresh()]);
                    }
                    Err(e) => panel.error = Some(e),
                }
            }
            Message::CancelHost => {
                if let (Some(config), Some(panel)) = (self.panel_host(), &mut self.host_panel) {
                    panel.reset(&config);
                }
                // Back where it was opened from, or else the page that lists it.
                let Some((_, nav)) = &self.settings_window else { return Task::none() };
                let act = if nav.can(-1) { prefs::Act::Back } else { prefs::Act::Go(prefs::Stop::Page(nav.at().section())) };
                return self.prefs(act);
            }
            // Kept with the other fields until Save, and put back by Cancel.
            Message::SetHostIcon(icon) => {
                if let Some(panel) = &mut self.host_panel {
                    panel.icon = icon;
                }
            }
            Message::Draft(field, value) => {
                if let Some(Dialog::Add { label, address, shell, folder, error, .. }) = &mut self.dialog {
                    *error = None;
                    *(match field {
                        Field::Label => label,
                        Field::Address => address,
                        Field::Shell => shell,
                        Field::Folder => folder,
                    }) = value;
                }
            }
            Message::SaveBox => {
                let Some(Dialog::Add { label, address, shell, folder, error, .. }) = &mut self.dialog else {
                    return Task::none();
                };
                let all = self.boxes.configs();
                let saved = (BoxConfig::new(label, address, &all))
                    .and_then(|new| new.with_shell(shell)?.with_folder(folder))
                    .and_then(|new| {
                        let id = new.id.clone();
                        self.boxes.add(new).map(|()| id)
                    });
                match saved {
                    Ok(id) => {
                        self.dialog = None;
                        self.connect(&id, None);
                        let shown = self.show_box(&id);
                        return Task::batch([shown, self.refresh()]);
                    }
                    Err(e) => *error = Some(e),
                }
            }
            Message::CancelDialog => self.dismiss(),
            Message::AskRemove(id) => {
                self.dialog = self.boxes.config(&id).cloned().map(Dialog::Remove);
            }
            Message::Remove(id) => {
                self.dialog = None;
                if self.folded.forget(&id) {
                    self.save_folds();
                }
                if self.host_panel.as_ref().is_some_and(|p| p.id == id) {
                    self.host_panel = None;
                }
                if let Some((_, nav)) = &mut self.settings_window {
                    nav.forget_host(&id);
                }
                if matches!(&self.settings_last, prefs::Stop::Host(host, _) if *host == id) {
                    self.settings_last = prefs::Stop::Page(self.settings_last.section());
                }
                match self.boxes.remove(&id) {
                    Ok(()) => {
                        self.problem = None;
                        self.finds.retain(|(b, _)| *b != id);
                        // An Activity filter on only the hosts that went falls back to all of them.
                        let configs = self.boxes.configs();
                        let known: Vec<&str> = configs.iter().map(|c| c.id.as_str()).collect();
                        let options = self.activity_options.clone().normalize(&known);
                        if options != self.activity_options {
                            self.activity_options = options;
                            self.save("activity list", |s| s.set(ACTIVITY_KEY, &self.activity_options));
                        }
                        if self.current.as_ref() == Some(&id) {
                            self.current = None;
                            if let Some(next) = self.boxes.configs().first().map(|c| c.id.clone()) {
                                let shown = self.show_box(&next);
                                return Task::batch([shown, self.refresh()]);
                            }
                        }
                    }
                    Err(error) => self.problem = Some(error),
                }
                return self.refresh();
            }
            Message::Ask(id, agent) => {
                let Some(config) = self.boxes.config(&id).cloned() else { return Task::none() };
                self.sheets += 1;
                let number = self.sheets;
                let target = (agent.session.clone(), agent.block.clone());
                let demo = self.demo.as_ref().map(|_| rex_backend::demo::question(&agent));
                self.dialog = Some(Dialog::Answer(Box::new(Answer {
                    number,
                    config,
                    agent: *agent,
                    question: None,
                    armed: false,
                    reply: String::new(),
                    sending: false,
                    outcome: None,
                })));
                if let Some(question) = demo {
                    return self.update(Message::Asked(number, Ok(question)));
                }
                let Some(asker) = self.boxes.host(&id).and_then(Host::asker) else {
                    return self.update(Message::Asked(number, Err("The box is disconnected".into())));
                };
                return Task::perform(asker.question(target.0, target.1), move |q| {
                    cosmic::Action::App(Message::Asked(number, q))
                });
            }
            Message::Asked(number, question) => {
                if let Some(a) = self.sheet().filter(|a| a.number == number) {
                    a.question = Some(question);
                    // Long enough that a key or click meant for something else can't land here.
                    return Task::perform(rex_backend::pause(Duration::from_millis(300)), move |()| {
                        cosmic::Action::App(Message::AnswerArmed(number))
                    });
                }
            }
            Message::AnswerArmed(number) => {
                if let Some(a) = self.sheet().filter(|a| a.number == number) {
                    a.armed = true;
                }
            }
            Message::AnswerDraft(text) => {
                if let Some(a) = self.sheet() {
                    a.reply = text;
                }
            }
            Message::AnswerKey(key) => return self.send_answer(Reply::Key(key)),
            Message::AnswerLine => {
                if let Some(line) = self.sheet().map(|a| a.reply.clone()).filter(|r| !r.trim().is_empty()) {
                    return self.send_answer(Reply::Line(line));
                }
            }
            Message::Answered(number, outcome) => {
                if let Some(a) = self.sheet().filter(|a| a.number == number) {
                    a.sending = false;
                    a.outcome = Some(match outcome {
                        Outcome::Reacted => "Sent, and the program moved on.".into(),
                        Outcome::Unconfirmed => {
                            "Sent, but the program has not reacted. Open the terminal to check.".into()
                        }
                        Outcome::Changed => "The question changed. Nothing was sent.".into(),
                        Outcome::NotSent(why) => format!("Nothing was sent: {why}"),
                        Outcome::Unknown => {
                            "The connection failed while sending. Open the terminal to check; nothing is sent again.".into()
                        }
                    });
                }
            }
            Message::OpenAsked => {
                if let Some(Dialog::Answer(a)) = self.dialog.take() {
                    return self.update(Message::OpenTab(sidebar::TabRef { id: a.config.id, session: a.agent.session, window: a.agent.window }));
                }
            }
            Message::Connect(id) => {
                match self.boxes.host(&id) {
                    Some(host) => host.reconnect(),
                    None => self.connect(&id, None),
                }
                return self.refresh();
            }
            Message::Disconnect(id) => {
                self.boxes.disconnect(&id);
                return self.refresh();
            }
            Message::Minute => {}
            Message::Resumed => {
                self.boxes.recheck_all();
                return self.refresh();
            }
            Message::Scale(f) => {
                // COSMIC's own interface scale multiplies the compositor's.
                let scale = f * self.core.scale_factor();
                if (scale - self.metrics.scale).abs() > 1e-3 {
                    self.metrics = measure(self.font_size, scale, self.metrics.term);
                }
            }
            Message::DemoTick => {
                if let Some(demo) = &mut self.demo {
                    demo.tick();
                }
            }
            Message::BenchDone => {
                if let Some(demo) = self.demo.as_ref().filter(|_| self.args.stress) {
                    demo.report(self.started.elapsed(), self.cache.shaped.get());
                }
                // Prefer the Settings window when opened via --page.
                match (self.args.screenshot.is_some(), self.settings_id().or(self.core.main_window_id())) {
                    (true, Some(id)) => {
                        return cosmic::iced::window::screenshot(id)
                            .map(|s| cosmic::Action::App(Message::Captured(s)));
                    }
                    _ => std::process::exit(0),
                }
            }
            Message::Captured(shot) => {
                if let Some(path) = &self.args.screenshot {
                    let mut ppm = format!("P6\n{} {}\n255\n", shot.size.width, shot.size.height)
                        .into_bytes();
                    ppm.extend(shot.rgba.as_chunks::<4>().0.iter().flat_map(|p| [p[0], p[1], p[2]]));
                    if let Err(error) = std::fs::write(path, ppm) {
                        eprintln!("could not save {}: {error}", path.display());
                        std::process::exit(1);
                    }
                }
                std::process::exit(0);
            }
        }
        Task::none()
    }

    fn main_view(&self) -> Element<'_, Message> {
        // Permanent anchor keeps the screen tree stable when toggling the palette. It must be at
        // least 1 px tall: a popover on a zero-height anchor never draws its popup.
        let mut strip = widget::popover(widget::space::horizontal().width(Length::Fill).height(Length::Fixed(1.0)))
            .position(widget::popover::Position::Bottom)
            .on_close(Message::CloseMenu);
        if let Some(view) = self.palette_view() {
            strip = strip.popup(ui::palette(view));
        }
        // Rules between the open sidebar and the panes, as in Rex, and under the title bar's row
        // for Compact's edge-to-edge panes. Always in the tree, at no size when not drawn, so the
        // panes keep their state.
        let edge = if self.sidebar_open() { 1.0 } else { 0.0 };
        let tab_strip = self.strip_shown();
        let top = if self.panes.compact && (self.core.window.show_headerbar || tab_strip) { 1.0 } else { 0.0 };
        let tabs = if tab_strip { self.tab_strip() } else { widget::space::vertical().height(0).into() };
        let panes = widget::column::with_capacity(3)
            .push(tabs)
            .push(sidebar::rule(Length::Fill, Length::Fixed(top)))
            .push(self.screen());
        let page = widget::column::with_capacity(2)
            .push(strip)
            .push(widget::row::with_capacity(2).push(sidebar::rule(Length::Fixed(edge), Length::Fill)).push(panes));
        // Keep `page` as the first stack layer whether or not the bar floats or a note shows so panes
        // keep their widget state without resizing terminals. A note sits below a floating bar.
        let toolbar = self.toolbar_floats().then(|| self.floating_toolbar());
        let toast = self.toast.as_ref().map(|(_, note)| ui::toast(note));
        let mut layers = cosmic::iced::widget::Stack::with_capacity(2).push(page);
        if toolbar.is_some() || toast.is_some() {
            layers = layers.push(
                widget::column::with_capacity(3).push_maybe(toolbar).push_maybe(toast).push(widget::space::vertical()),
            );
        }
        layers.into()
    }

    /// Whether closing tab `window` should also close its Rex session: no other tab of it is left,
    /// on screen or not.
    fn last_tab_ends_session(&self, id: &str, session: &str, window: &str) -> bool {
        self.tabs.last_tab == look::LastTab::CloseSession
            && self.boxes.config(id).is_some_and(|c| !c.is_local())
            && self.tabs_of(id, session).is_some_and(|tabs| {
                tabs.iter().filter(|t| !self.closing_in(id, &t.id)).all(|t| t.id == window)
            })
    }

    fn toolbar_floats(&self) -> bool {
        // The session menu brings the toolbar out unless the tab strip holds it, and
        // Activity always hangs from the toolbar.
        let holding = self.activity.is_some() || (self.switcher.is_some() && !self.strip_shown());
        toolbar::floats(self.tabs.toolbar, &self.reveal, holding)
    }

    /// The session button, or with a sidebar a 1 px anchor while the session menu is open
    /// (Ctrl+Shift+K). `menu`: the open menu hangs here. Drawn even when disconnected, so the
    /// person can switch away.
    fn session_control(&self, menu: bool) -> Option<Element<'_, Message>> {
        let config = self.current.as_deref().and_then(|id| self.boxes.config(id))?;
        let now = self.here().map(|(_, s)| s);
        let button = (!self.toolbar.sidebar()).then(|| {
            let shown = now.and_then(|now| {
                let index = now.sessions.iter().position(|s| Some(&s.id) == now.session.as_ref())?;
                Some(ui::Shown { session: &now.sessions[index], index, count: now.sessions.len() })
            });
            ui::switcher_button(config, shown, self.switcher.is_some())
        });
        let open = self.switcher.as_ref().filter(|_| menu);
        if button.is_none() && open.is_none() {
            return None;
        }
        let anchor = button.unwrap_or_else(|| widget::space::horizontal().width(1).into());
        let mut place = widget::popover(anchor).position(widget::popover::Position::Bottom).on_close(Message::CloseMenu);
        if let Some(open) = open {
            let menu = self.menu(&open.filter);
            let highlight = menu.highlight(open.cursor.as_ref());
            place = place.popup(ui::switcher(menu, &open.filter, highlight));
        }
        Some(place.into())
    }

    /// The open session's tabs as pills in `room` px, unless the sidebar lists them.
    fn title_tabs(&self, room: f32) -> Option<Element<'_, Message>> {
        let (config, now) = self.here().filter(|(_, now)| !now.tabs.is_empty() && !self.tabs_in_sidebar())?;
        let session = now.session.as_deref().unwrap_or_default();
        Some(ui::tabs(
            (&config.id, session),
            (now.tabs.iter())
                .filter(|t| !self.closing(&t.id))
                .map(|t| self.tab_item(&config.id, now, session, t, now.tab.as_ref() == Some(&t.id)))
                .collect(),
            self.hover.as_ref(),
            self.can_open_tab().then_some(Message::Grid(Action::Shortcut(Shortcut::NewTab))),
            (self.here_beside(false), self.here_beside(true)),
            now.connected,
            room,
        ))
    }

    /// Hidden's strip above the panes, in place of the title bar's row, as COSMIC Terminal keeps its
    /// tabs with its header off: the title bar's start control, the tabs and New tab. Its empty
    /// space moves the window, as the title bar's does.
    fn tab_strip(&self) -> Element<'_, Message> {
        use cosmic::app::Action as A;
        let toggle = self.toolbar.sidebar().then(|| {
            widget::nav_bar_toggle()
                .active(self.core.nav_bar_active())
                .selected(self.focused())
                .on_toggle(Message::Window(A::ToggleNavBar))
        });
        // The sidebar, the start control, and the strip's padding and gaps.
        let sidebar = if self.sidebar_open() { 288.0 } else { 0.0 };
        let taken = sidebar + if self.toolbar.sidebar() { 48.0 } else { 260.0 } + 32.0;
        let row = widget::row::with_capacity(4)
            .spacing(8)
            .padding([4, 8])
            .align_y(Alignment::Center)
            .push_maybe(toggle)
            .push_maybe(self.session_control(self.menu_in_strip()))
            .push_maybe(self.title_tabs(self.width - taken))
            .push(widget::space::horizontal());
        widget::mouse_area(row)
            .on_drag(Message::Window(A::Drag))
            .on_double_click(Message::Window(A::Maximize))
            .on_right_press(Message::Window(A::ShowWindowMenu))
            .into()
    }

    /// Whether the window has the keyboard, as libcosmic's title bar shows it.
    fn focused(&self) -> bool {
        self.core.focus_chain().iter().any(|w| Some(*w) == self.core.main_window_id())
    }

    /// Floating equivalent of libcosmic's header bar with window controls.
    fn floating_toolbar(&self) -> Element<'_, Message> {
        // Match libcosmic's focused state and corner radius.
        let focused = self.focused();
        let sharp = self.core.window.sharp_corners;
        use cosmic::app::Action as A;
        let mut header = widget::header_bar()
            .focused(focused)
            .maximized(self.core.window.is_maximized)
            .sharp_corners(sharp)
            .on_drag(Message::Window(A::Drag))
            .on_right_click(Message::Window(A::ShowWindowMenu))
            .on_double_click(Message::Window(A::Maximize));
        if self.core.window.show_close {
            header = header.on_close(Message::Window(A::Close));
        }
        if self.core.window.show_maximize && cosmic::config::show_maximize() {
            header = header.on_maximize(Message::Window(A::Maximize));
        }
        if self.core.window.show_minimize && cosmic::config::show_minimize() {
            header = header.on_minimize(Message::Window(A::Minimize));
        }
        if self.toolbar.sidebar() {
            let toggle = widget::nav_bar_toggle()
                .active(self.core.nav_bar_active())
                .selected(focused)
                .on_toggle(Message::Window(A::ToggleNavBar));
            header = header.start(toggle);
        }
        for element in self.header_start() {
            header = header.start(element);
        }
        for element in self.header_end() {
            header = header.end(element);
        }
        widget::container(widget::column::with_capacity(2).push(header).push(widget::divider::horizontal::default()))
            .width(Length::Fill)
            .class(cosmic::theme::Container::custom(move |theme| {
                let c = theme.cosmic();
                let r = c.radius_s().map(|x| if x < 4.0 { x } else { x + 4.0 });
                let radius = if sharp { [0.0; 4] } else { [r[0], r[1], 0.0, 0.0] };
                widget::container::Style {
                    background: Some(cosmic::iced::Background::Color(c.background(false).base.into())),
                    border: cosmic::iced::Border { radius: radius.into(), ..Default::default() },
                    shadow: cosmic::iced::Shadow {
                        color: cosmic::iced::Color { a: 0.4, ..cosmic::iced::Color::BLACK },
                        offset: cosmic::iced::Vector::new(0.0, 8.0),
                        blur_radius: 24.0,
                    },
                    ..Default::default()
                }
            }))
            .into()
    }

    fn palette_view(&self) -> Option<ui::PaletteView<'_>> {
        let open = self.palette.as_ref()?;
        let Some(ask) = &open.ask else {
            let rows = self.commands(&open.filter);
            let keys: Vec<palette::Command> = rows.iter().map(|r| r.command.clone()).collect();
            let lit = palette::highlight(&keys, open.cursor.as_ref());
            let rows = (rows.into_iter())
                .map(|r| ui::PaletteRow {
                    lit: lit.as_ref() == Some(&r.command),
                    label: r.label,
                    below: None,
                    hint: r.hint,
                    icon: None,
                    ticked: None,
                    on: Message::Run(r.command),
                })
                .collect();
            let view = ui::PaletteView { filter: &open.filter, placeholder: "Type a command…", heading: None, problem: None, rows, empty: "No matching commands" };
            return Some(view);
        };
        let (_, asked) = self.asked()?;
        let prompt = &asked.prompt;
        let rows = self.pick_rows();
        let lit = palette::pick_highlight(&rows, ask.cursor.as_ref());
        let typed = open.filter.as_str();
        let (items, several, placeholder) = match &prompt.kind {
            PromptKind::Input => (&[][..], false, "Type your answer…"),
            PromptKind::Pick { items, multiple, .. } => (items.as_slice(), *multiple, "Filter…"),
        };
        let items: std::collections::HashMap<&str, &PromptItem> = items.iter().map(|i| (i.id.as_str(), i)).collect();
        let rows = (rows.into_iter())
            .filter_map(|pick| {
                let mut row = ui::PaletteRow {
                    lit: lit.as_ref() == Some(&pick),
                    label: String::new(),
                    below: None,
                    hint: None,
                    icon: None,
                    ticked: None,
                    on: Message::PickRow(pick.clone()),
                };
                match &pick {
                    // Default submit label for input prompts shows the typed text, matching Rex.
                    palette::Pick::Typed if matches!(prompt.kind, PromptKind::Input) => {
                        row.label = (prompt.confirm.clone())
                            .unwrap_or_else(|| if typed.is_empty() { "Submit".to_owned() } else { typed.to_owned() });
                    }
                    palette::Pick::Typed => row.label = format!("Use \u{201c}{typed}\u{201d}"),
                    palette::Pick::Done => {
                        row.label = prompt.confirm.clone().unwrap_or_else(|| "Done".to_owned());
                        row.hint = Some(format!("{} chosen", ask.ticked.len()));
                    }
                    palette::Pick::Item(id) => {
                        let item = items.get(id.as_str())?;
                        row.label = item.title.clone();
                        row.below = item.subtitle.clone();
                        row.hint = item.detail.clone();
                        row.icon = item.icon;
                        row.ticked = several.then(|| ask.ticked.contains(id));
                    }
                }
                Some(row)
            })
            .collect();
        Some(ui::PaletteView {
            filter: typed,
            placeholder: prompt.placeholder.as_deref().unwrap_or(placeholder),
            heading: Some((prompt.title.as_str(), prompt.action.as_deref())),
            problem: asked.rejected.as_deref(),
            rows,
            empty: "Nothing matches",
        })
    }
}

impl App {
    fn screen(&self) -> Element<'_, Message> {
        let mut page = widget::column::with_capacity(4).spacing(8);
        if let Some(problem) = &self.problem {
            page = page.push(widget::text::body(problem.as_str()).width(Length::Fill));
        }
        let Some((config, now)) = self.here() else {
            let (title, body, button) = match self.current.as_deref().and_then(|id| self.boxes.config(id)) {
                Some(c) => (
                    format!("{} is disconnected", c.label),
                    c.endpoint.clone(),
                    widget::button::suggested("Connect").on_press(Message::Connect(c.id.clone())),
                ),
                None => {
                    let buttons =
                        vec![widget::button::suggested("Add Remote Host…").on_press(Message::AddBox).into()];
                    let body = "A box is a machine running a Rex server.";
                    return page.push(notice("Add a box to begin".to_owned(), body.to_owned(), buttons)).into();
                }
            };
            return page.push(notice(title, body, vec![button.into()])).into();
        };
        let said = now.notice.as_ref().or(self.pane_problem.as_ref());
        if let Some(n) = said {
            page = page.push(widget::text::caption(n.as_str()).width(Length::Fill));
        }
        let gap = if self.problem.is_some() || said.is_some() { 8 } else { 0 };
        let panes = self.panes();
        if now.connected && now.no_tabs {
            let new = widget::button::suggested("New tab").on_press(Message::Grid(Action::Shortcut(Shortcut::NewTab)));
            let body = "Its last tab closed and the session was kept open. Open a new tab, or switch sessions with Ctrl+Shift+K.";
            return page.push(notice("This session has no tabs".to_owned(), body.to_owned(), vec![new.into()])).into();
        }
        if panes.is_empty() {
            let (title, buttons): (String, Vec<Element<'_, Message>>) = if config.is_local() && now.sessions.is_empty() {
                let new = widget::button::suggested("New session").on_press(Message::NewSession(config.id.clone()));
                (format!("No shells open on {}", config.label), vec![new.into()])
            } else if now.connected {
                let new = widget::button::standard("New session").on_press(Message::NewSession(config.id.clone()));
                (format!("No session open on {}", config.label), vec![new.into()])
            } else {
                (
                    format!("Not connected to {}", config.label),
                    fix(config, now.problem.as_ref())
                        .into_iter()
                        .chain([
                        if fix(config, now.problem.as_ref()).is_some() {
                            widget::button::standard("Try again")
                        } else {
                            widget::button::suggested("Try again")
                        }
                            .on_press(Message::Connect(config.id.clone()))
                            .into(),
                        widget::button::standard("Disconnect")
                            .on_press(Message::Disconnect(config.id.clone()))
                            .into(),
                        widget::button::standard("Edit…")
                            .on_press(Message::HostSettings(config.id.clone()))
                            .into(),
                    ])
                    .chain((!config.is_this_computer()).then(|| {
                        widget::button::text("Remove…").on_press(Message::AskRemove(config.id.clone())).into()
                    }))
                    .collect(),
                )
            };
            let body = if config.is_local() && now.sessions.is_empty() {
                "Shells run in this app and end when it closes."
            } else if now.connected && now.sessions.is_empty() {
                "It has no sessions yet."
            } else if now.connected {
                "Choose one in the sidebar or the session menu (Ctrl+Shift+K)."
            } else if now.problem == Some(Problem::ChangedHostKey) {
                "Its host key changed since this computer trusted it. That happens when a machine is reinstalled, and also when something is in the way, so it is never accepted from here. Check with whoever runs it; if the change is expected, remove the old key in a terminal with ssh-keygen -R and the box's name, then try again."
            } else if let Some(Problem::NoServer { start: false, install: false }) = now.problem {
                "No Rex server answers there, and it can't be set up from here: in-app setup is for a Linux login that isn't root. Set Rex up on it by hand, or name its socket in the address."
            } else {
                now.status.as_str()
            };
            return page.push(notice(title, body.to_owned(), buttons)).into();
        }
        let identity = Identity { monogram: config.monogram.clone(), tint: ui::tint(config) };
        let closing = now.tab.as_deref().is_some_and(|t| self.closing(t));
        // The menu is for the pane the right button went down on: that press comes first.
        let target = (self.menu_pane.as_deref())
            .and_then(|b| panes.iter().find(|p| p.block == b))
            .or_else(|| panes.iter().find(|p| p.focused));
        let closing_panes: Vec<String> = (self.closing_panes.iter())
            .filter(|(b, _, sent)| self.current.as_ref() == Some(b) && sent.elapsed() < CLOSE_WAIT)
            .map(|(_, block, _)| block.clone())
            .collect();
        let tab = Tab {
            active: self.main_focused(),
            keyboard: !self.modal()
                && self.switcher.is_none()
                && self.activity.is_none()
                && !self.palette_shown()
                && self.find_focused().is_none()
                && !closing,
            closing,
            closing_panes,
            panes: now.tab_panes,
            last: now.tab_panes <= 1 && now.tabs.len() <= 1,
        };
        let menu = ui::pane_menu(ui::PaneMenu {
            selected: target.and_then(|p| p.frame.as_ref()).is_some_and(|f| f.selected_text().is_some()),
            live: target.is_some_and(|p| p.live()),
            zoomed: target.is_some_and(|p| p.zoomed),
            can_zoom: tab.panes > 1 || target.is_some_and(|p| p.zoomed),
            can_close: !tab.last,
            toolbar_hidden: self.tabs.toolbar == look::ToolbarBehavior::Hidden,
        });
        let id = config.id.clone();
        // Looked for only with a bar open somewhere: each key is two new strings.
        let open = self.finds.any_open();
        let bars: Vec<(rex_backend::PaneView, find::Find)> = (panes.iter())
            .filter(|_| open)
            .filter_map(|p| {
                let find = self.finds.bar(&(id.clone(), p.block.clone()))?;
                Some((p.clone(), find.clone()))
            })
            .collect();
        let corners = bars.iter().map(|(p, f)| (p.block.clone(), f.corner)).collect();
        let copy = self.copy.as_ref().filter(|c| c.key.0 == id).map(|c| (c.key.1.clone(), c.label()));
        let shine = self.shine.as_ref().filter(|(b, _)| *b == id).map(|(_, s)| s.clone());
        let grid = Grid::new(panes, identity, tab, &self.cache, self.metrics, Message::Grid)
            .finds(corners)
            .copy(copy)
            .shine(shine)
            .held_link(self.args.url.then(|| (rex_backend::demo::URLS.to_owned(), rex_backend::demo::URL_AT)));
        let zone = self.takes_drops().then_some(u128::from(DROP_ZONE));
        let grid = grid.drops(zone).hold_sizes(self.slide_until.is_some());
        let grid = widget::context_menu(grid, Some(menu)).on_surface_action(Message::Surface);
        // Request Copy rather than Move so file managers never delete originals after a drop.
        let grid = widget::dnd_destination(grid, vec![uris::URI_LIST.into()])
            .drag_id(DROP_ZONE)
            .action(DndAction::Copy)
            .preferred_action(DndAction::Copy)
            .on_finish(|_, data, _, _, _| Message::Dropped(data));
        // Card margin around Comfortable panes (Compact panes run edge to edge).
        // Keep the same top card margin when the toolbar has no dedicated row.
        let top = if self.tabs.toolbar == look::ToolbarBehavior::Always { 0 } else { 12 };
        let margin: [u16; 4] = if self.panes.compact { [0; 4] } else { [top, 12, 12, 0] };
        // The grid keeps its place in the tree whatever shows above or over it, so its state
        // (sizes sent, keys held, blink) lasts through a find bar or a notice coming and going.
        let mut screen = cosmic::iced::widget::Stack::with_capacity(2).push(grid);
        if !bars.is_empty() {
            screen = screen.push(self.find_bars(&id, bars));
        }
        let screen = widget::container(screen).padding(margin);
        widget::column::with_capacity(2).push(page.padding([0, 0, gap, 0])).push(screen).into()
    }

    /// Find bars over the grid, each placed to match its pane's terminal area.
    fn find_bars(&self, id: &str, bars: Vec<(rex_backend::PaneView, find::Find)>) -> Element<'_, Message> {
        let id = id.to_owned();
        let (cache, metrics, open) = (&self.cache, self.metrics, self.dialog.is_none());
        widget::responsive(move |size| {
            let bounds = cosmic::iced::Rectangle::new(cosmic::iced::Point::ORIGIN, size);
            let layers: Vec<Element<'_, Message>> = (bars.iter())
                .map(|(pane, find)| {
                    let at = grid::area(cache, metrics, pane, bounds);
                    let [x, y, width, _] = at.find().bar(find.corner);
                    let key = (id.clone(), pane.block.clone());
                    let text = find.bar.clone().unwrap_or_default();
                    let found = pane.frame.as_ref().and_then(|f| f.search_count());
                    let bar = ui::find_bar(ui::FindBar {
                        id: find_input(&key),
                        count: find::count(&text, found),
                        can_step: found.is_some_and(|(_, total)| total > 0),
                        text,
                        width,
                        key,
                        open,
                    });
                    let at = cosmic::iced::Padding { top: at.rect.y + y, left: at.rect.x + x, right: 0.0, bottom: 0.0 };
                    widget::container(bar).padding(at).into()
                })
                .collect();
            cosmic::iced::widget::stack(layers).into()
        })
        .into()
    }
}

impl App {
    /// A new tab opens beside the pane with the keyboard, as Rex's + does, so it needs one.
    fn can_open_tab(&self) -> bool {
        match &self.demo {
            Some(demo) => demo.panes().iter().any(|p| p.focused),
            None => self.here().is_some_and(|(_, now)| now.connected && now.panes.iter().any(|p| p.focused)),
        }
    }
    fn configs(&self) -> impl Iterator<Item = &BoxConfig> {
        self.boxes.iter()
    }
}

/// Read COSMIC's configured monospace font directly from CosmicTk config.
fn cosmic_monospace() -> Option<String> {
    let config = cosmic::cosmic_config::Config::new("com.system76.CosmicTk", 1).ok()?;
    let font = config.get::<cosmic::cosmic_theme::FontConfig>("monospace_font").ok()?;
    Some(font.family).filter(|f| !f.trim().is_empty() && f.len() <= FAMILY_MAX)
}

fn heard(window: cosmic::iced::window::Id, message: Message) -> Message {
    Message::Heard(window, Box::new(message))
}

/// Handle navigation and reclaimed shortcuts while the session menu or palette is open.
fn menu_key(event: cosmic::iced::Event, status: cosmic::iced::event::Status, reclaim: fn(Shortcut) -> bool) -> Option<Message> {
    use cosmic::iced::{Event, event::Status, keyboard};
    use keyboard::{Key, key::Code, key::Named, key::Physical};
    let Event::Keyboard(keyboard::Event::KeyPressed { key, physical_key, modifiers, repeat, .. }) = event else {
        return None;
    };
    let ctrl = modifiers.control() && !modifiers.shift() && !modifiers.alt() && !modifiers.logo();
    match (key, physical_key) {
        (Key::Named(Named::ArrowUp), _) => Some(Message::MenuMove(-1)),
        (Key::Named(Named::ArrowDown), _) => Some(Message::MenuMove(1)),
        (_, Physical::Code(Code::KeyK)) if ctrl => Some(Message::MenuVim(-1)),
        (_, Physical::Code(Code::KeyJ)) if ctrl => Some(Message::MenuVim(1)),
        (_, physical) if status == Status::Captured && !repeat => {
            grid::shortcut(&physical, modifiers).filter(|s| reclaim(*s)).map(Message::Key)
        }
        _ => None,
    }
}

/// Handle Enter, Escape, and app shortcuts (other than Copy/Paste) while a find input is focused.
fn find_key(event: cosmic::iced::Event, status: cosmic::iced::event::Status) -> Option<Message> {
    use cosmic::iced::{Event, event::Status, keyboard};
    use keyboard::{Key, key::Named};
    let Event::Keyboard(keyboard::Event::KeyPressed { key, physical_key, modifiers, repeat, .. }) = event else {
        return None;
    };
    match key {
        Key::Named(Named::Enter) if !modifiers.control() && !modifiers.alt() && !modifiers.logo() => {
            Some(Message::FindEnter(modifiers.shift()))
        }
        Key::Named(Named::Escape) => Some(Message::FindEscape),
        _ if status == Status::Captured && !repeat => grid::shortcut(&physical_key, modifiers)
            .filter(|s| !matches!(s, Shortcut::Copy | Shortcut::Paste))
            .map(Message::Key),
        _ => None,
    }
}

/// Clipboard probe step and result for Ctrl+Shift+V (files, then text, then image).
#[derive(Clone)]
enum Clip {
    Files(Option<Vec<u8>>),
    Text(Option<String>),
    Image(Option<Arc<pasted::Offered>>),
}

impl std::fmt::Debug for Clip {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Files(_) => "Clip::Files",
            Self::Text(_) => "Clip::Text",
            Self::Image(_) => "Clip::Image",
        })
    }
}

fn read_clip(id: String, block: String, clip: Clip) -> Task<Message> {
    let done = move |clip| cosmic::Action::App(Message::Paste(id.clone(), block.clone(), clip));
    match clip {
        Clip::Files(_) => clipboard::read_data::<uris::Copied>().map(move |c| done(Clip::Files(c.map(|c| c.0)))),
        Clip::Text(_) => clipboard::read().map(move |t| done(Clip::Text(t))),
        Clip::Image(_) => clipboard::read_data::<pasted::Offered>().map(move |i| done(Clip::Image(i.map(Arc::new)))),
    }
}

fn snap_to(list: widget::Id, at: Option<usize>, rows: usize) -> Task<Message> {
    let (at, last) = (at.unwrap_or(0), rows.saturating_sub(1).max(1));
    let y = at as f32 / last as f32;
    scrollable::snap_to(list, scrollable::RelativeOffset { x: None, y: Some(y) })
}

fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn notice<'a>(
    title: String,
    body: String,
    buttons: Vec<Element<'a, Message>>,
) -> Element<'a, Message> {
    widget::container(
        widget::column::with_capacity(3)
            .spacing(12)
            .align_x(Alignment::Center)
            .push(widget::text::title3(title))
            .push(widget::text::body(body))
            .push(widget::row::with_children(buttons).spacing(8)),
    )
    .center(Length::Fill)
    .into()
}

/// The step that fixes why this box didn't connect, when there is one.
fn fix<'a>(config: &BoxConfig, problem: Option<&Problem>) -> Option<Element<'a, Message>> {
    let id = config.id.clone();
    let (label, message) = match problem? {
        Problem::Auth => ("SSH key…", Message::HostSettings(id)),
        Problem::UnknownHostKey => ("Check host key…", Message::ScanHostKey(id)),
        Problem::NoServer { start: true, .. } => ("Start Rex…", Message::AskStart(id)),
        Problem::NoServer { install: true, .. } => ("Install Rex…", Message::InstallRex(id)),
        Problem::ChangedHostKey | Problem::NoServer { .. } => return None,
    };
    Some(widget::button::suggested(label).on_press(message).into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn font_sizes_are_points_and_a_size_saved_in_pixels_keeps_its_look() {
        assert_eq!(saved_points(None, Some(14.0)), Some(10.5), "14 px is 10.5 pt");
        assert_eq!(saved_points(Some(11.5), Some(14.0)), Some(11.5), "points win once saved");
        assert_eq!(saved_points(None, Some(6.0)), None, "4.5 pt is too small");
        assert_eq!(saved_points(Some(f32::NAN), None), None);
        let term = look::TermLook::default();
        assert_eq!(measure(10.5, 1.0, term), Metrics::measure(14.0, 1.0, term), "the same cell as before");
    }

    #[test]
    fn a_plain_launch_or_a_link_goes_to_the_open_window_and_anything_else_runs_alone() {
        use clap::Parser as _;
        use cosmic::app::CosmicFlags as _;
        let parse = |argv: &[&str]| Args::try_parse_from(std::iter::once("cosmic-rex").chain(argv.iter().copied()));
        let link = "rex://session?host=local&session=s1";
        assert!(parse(&[]).unwrap().single());
        let linked = parse(&[link]).unwrap();
        assert!(linked.single());
        assert_eq!((linked.action().copied(), linked.args()), (Some(OPEN_LINK), vec![link]), "the link goes with it");
        assert_eq!(parse(&[]).unwrap().action(), None, "a plain launch only brings the window forward");
        for alone in [&["--demo"][..], &["--endpoint", "unix:///x"], &["--font-size", "12"], &["--inbox"], &["--quiet"]] {
            assert!(!parse(alone).unwrap().single(), "{alone:?}");
        }
        assert!(parse(&["--demo", link]).is_err() && parse(&["--endpoint", "unix:///x", link]).is_err(), "a link opens saved boxes only");
    }
}
