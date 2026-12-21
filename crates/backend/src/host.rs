//! One box: a connected Rex server, or shells on this computer.
use crate::{
    PaneLink, Size, Snapshot,
    actions::{Answer, Prompts, ServerAction},
    input::{Input, UNANSWERED},
    model::size,
    predict::Predictor,
};
use rex_rune::{
    connection::{
        ActionWindow, BringUpClaim, Command, Connection, DEFAULT_TAB_LABEL, DEFAULT_UNDO_CLOSE_SECS, HostCommand, HostConnection,
        HostModel, HumanClose, LayoutDrop, NewSession, OwnMode, TRANSFER_WINDOW_MIN_API_REVISION,
        UNDO_CLOSE_MIN_API_REVISION, clipboard,
        keymap,
        perform::Outcome,
        prompt::PromptAnswer,
    },
    layout,
    terminal::selection,
    transport::DialContext,
};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

/// Further down than any scrollback, so the view returns to the live screen.
const TO_BOTTOM: isize = 1 << 30;
const SESSION_LABEL_MAX: usize = 64;
/// Max time a custom-folder `session.create` waits for the request connection to come up.
const LINK_WAIT: Duration = Duration::from_secs(8);
const UNNAMED_SESSION: &str = "the server did not say which session it made";

/// Default cursor shape and the terminals already notified.
#[derive(Default)]
struct Cursor {
    shape: crate::CursorShape,
    /// The terminal connection (its model's address) told, by block.
    told: HashMap<String, usize>,
}

/// Dimensions for a lone pane in this window, used to size it while switching.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PaneGrid {
    pub cols: u16,
    pub rows: u16,
    /// Cell width and height in pixels.
    pub cell: (u16, u16),
}

/// Focus state and lone-pane size for a session or tab switch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Arrival {
    /// Whether the window is focused, bringing the target box forward on switch.
    pub front: bool,
    /// Grid size for a lone pane in this window, when known.
    pub grid: Option<PaneGrid>,
}

/// Tracks visible-pane ownership claims per window focus (matching Rex's `claim_visible`).
#[derive(Default)]
struct Claims {
    in_front: bool,
    /// Incremented on each `in_front` change (matching Rex's window focus generation) so a
    /// queued switch only claims while the core still sees the same generation.
    generation: u64,
    epoch: u64,
    /// Panes claimed or already owned since the window last came forward.
    seen: HashSet<String>,
    /// In-flight switch ID: holds `due` so the outgoing tab is not claimed before it is replaced.
    switching: Option<u64>,
}

impl Claims {
    fn set_in_front(&mut self, on: bool) -> bool {
        if on == self.in_front {
            return false;
        }
        if on {
            self.seen.clear();
        }
        self.in_front = on;
        self.generation = self.generation.wrapping_add(1);
        true
    }

    fn sync(&mut self, m: &HostModel) {
        if m.connection_epoch != self.epoch {
            self.epoch = m.connection_epoch;
            self.seen.clear();
            self.switching = None;
        }
    }

    /// Focus generation to claim under when switching to `window` (matching Rex's
    /// `navigation_should_claim`): requires focus and no panes from that tab claimed yet in this
    /// focus period.
    fn on_switch(&mut self, m: &HostModel, session: &str, window: Option<&str>) -> Option<u64> {
        self.sync(m);
        if !self.in_front {
            return None;
        }
        let tab = m.window_in(session, window).or_else(|| m.window_in(session, None));
        let mut blocks = tab.into_iter().flat_map(|w| &w.layers).flat_map(|l| &l.blocks);
        (!blocks.any(|b| b.block_id.as_ref().is_some_and(|id| self.seen.contains(id)))).then_some(self.generation)
    }

    /// Record panes claimed during a switch bring-up in the current focus period so `due` does
    /// not claim them again.
    fn opened(&mut self, m: &HostModel, claimed: Vec<BringUpClaim>) {
        self.sync(m);
        if !self.in_front {
            return;
        }
        for claim in claimed {
            if claim.epoch == self.epoch && claim.focus_generation.is_none_or(|g| g == self.generation) {
                self.seen.extend(claim.blocks);
            }
        }
    }

    /// The panes of the tab on screen to take now, with their session.
    fn due(&mut self, m: &HostModel) -> Option<(String, Vec<String>)> {
        self.sync(m);
        if let Some(id) = self.switching {
            // The core answers every switch, including refused or expired ones.
            if m.navigation_result.is_none_or(|(done, _)| done < id) {
                return None;
            }
            self.switching = None;
        }
        if !self.in_front || !m.connected {
            return None;
        }
        let session = m.selected.clone()?;
        let mut due = Vec::new();
        for block in m.window()?.layers.iter().flat_map(|l| &l.blocks) {
            // Looked up first: inserting would copy every pane's id on every snapshot.
            let Some(id) = block.block_id.as_ref().filter(|id| !self.seen.contains(*id)) else { continue };
            self.seen.insert(id.clone());
            if block.owner.as_deref() != Some(m.client_id.as_str()) {
                due.push(id.clone());
            }
        }
        (!due.is_empty()).then_some((session, due))
    }
}

/// A coalescing "something changed" signal, and an identity that changes when it is replaced.
#[derive(Clone)]
pub struct Wake {
    pub id: String,
    pub signal: flume::Receiver<()>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyAction {
    Press,
    Repeat,
    Release,
}

/// A key as the layout produced it. The server encodes it for the program.
#[derive(Clone, Debug, PartialEq)]
pub struct Key {
    /// Ghostty's physical key name, such as `key_a`.
    pub name: String,
    /// `shift+ctrl+alt+super`, in that order.
    pub mods: String,
    pub consumed_mods: &'static str,
    pub text: String,
    pub unshifted: u32,
    pub action: KeyAction,
}

impl Key {
    /// The one character this types, if it is plain typing.
    fn plain(&self) -> Option<char> {
        let mut chars = self.text.chars();
        let c = chars.next().filter(|c| *c == ' ' || c.is_ascii_graphic())?;
        (chars.next().is_none() && matches!(self.mods.as_str(), "" | "shift")).then_some(c)
    }
    fn is_modifier(&self) -> bool {
        ["shift_", "control_", "alt_", "meta_", "super_", "caps_lock", "num_lock", "fn"]
            .iter()
            .any(|name| self.name.starts_with(name))
    }
    pub(crate) fn payload(&self) -> Value {
        json!({
            "key": self.name,
            "mods": self.mods,
            "consumed_mods": self.consumed_mods,
            "text": self.text,
            "unshifted_codepoint": self.unshifted,
            "composing": false,
            "action": match self.action {
                KeyAction::Press => "press",
                KeyAction::Repeat => "repeat",
                KeyAction::Release => "release",
            },
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Split {
    Right,
    Down,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Up,
    Down,
}

impl Side {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Side::Left => "left",
            Side::Right => "right",
            Side::Up => "up",
            Side::Down => "down",
        }
    }
}

/// A step of a pointer selection in one pane. Selections are this client's own: nothing reaches
/// the server or the program.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Select {
    /// Pressed: 1 starts at a cell, 2 takes a word, 3 or more a line.
    Press(u32),
    Drag,
    Release,
    Clear,
    /// The whole screen and scrollback.
    All,
}

/// Where the pointer is over a pane's grid.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pointer {
    /// Column and row of the frame, clamped to it.
    pub cell: (u16, u16),
    /// Pixels from the grid's top-left corner; outside the grid while dragging past its edge.
    pub position: (f32, f32),
    pub cell_width: f32,
    /// Pixels of grid on screen, so a drag past the edge scrolls.
    pub height: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Middle,
    Right,
}

/// A mouse report for a program that asked for them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mouse {
    Press(Button),
    /// Moved with this button held.
    Drag(Button),
    Release(Button),
}

/// A box's sessions and terminals: a Rex server's, or this app's own shells on this computer.
pub struct Host(Kind);

enum Kind {
    Rex(Box<Remote>),
    Local(crate::local::Local),
}

/// Calls the method of the same name on whichever kind of box this is.
macro_rules! both {
    ($($(#[$doc:meta])* fn $name:ident(&self $(, $arg:ident: $ty:ty)*) $(-> $ret:ty)?;)*) => {$(
        $(#[$doc])*
        pub fn $name(&self $(, $arg: $ty)*) $(-> $ret)? {
            match &self.0 {
                Kind::Rex(h) => h.$name($($arg),*),
                Kind::Local(h) => h.$name($($arg),*),
            }
        }
    )*};
}

impl Host {
    /// Connect in the background and keep reconnecting, declaring `theme`'s terminal colors on
    /// connect (or run local shells for [`crate::boxes::LOCAL`]). Never starts or stops a
    /// server, and never creates or destroys a session on one.
    pub fn connect(endpoint: String, session: Option<String>, theme: Option<&crate::Colors>) -> Self {
        if endpoint == crate::boxes::LOCAL {
            let local = crate::local::Local::start(next_serial());
            local.set_theme(theme);
            return Self(Kind::Local(local));
        }
        Self(Kind::Rex(Box::new(Remote::connect(endpoint, session, theme.map(|t| t.core().args())))))
    }
    /// Declare terminal colors to a Rex server via `terminal.set_theme` (applied to owned,
    /// unclaimed, new, and reconnected panes) or set defaults for local shells.
    pub fn set_theme(&self, theme: Option<&crate::Colors>) {
        match &self.0 {
            Kind::Rex(h) => h.set_theme(theme.map(|t| t.core().args())),
            Kind::Local(h) => h.set_theme(theme),
        }
    }
    /// Its shells run in this app and end with it; there is no server.
    pub fn is_local(&self) -> bool {
        matches!(self.0, Kind::Local(_))
    }
    /// For reading and answering a program's question, in any session on this box. Only a Rex
    /// server reads programs' questions.
    pub fn asker(&self) -> Option<crate::Asker> {
        match &self.0 {
            Kind::Rex(h) => Some(h.asker()),
            Kind::Local(_) => None,
        }
    }
    /// Create a new session with a single shell, using `label` if provided or a generated name. Sent once, never retried.
    pub fn new_session(&self, label: Option<&str>) {
        let label = crate::model::text(label, SESSION_LABEL_MAX);
        match &self.0 {
            Kind::Rex(h) => match h.folder() {
                None => h.send(HostCommand::CreateSession { label, shell: h.shell() }),
                Some(cwd) => {
                    let tab_label = Some(DEFAULT_TAB_LABEL.into());
                    h.create(NewSession { label, tab_label, shell: h.shell(), cwd: Some(cwd), ..Default::default() });
                }
            },
            Kind::Local(h) => h.new_session(label.as_deref()),
        }
    }
    /// A new session running `program` (its argv), named `label`. Only on this computer.
    pub fn run(&self, label: &str, program: Vec<String>) {
        if let Kind::Local(h) = &self.0 {
            h.run(label, program);
        }
    }
    /// Set the default shell for new sessions, tabs, and splits on this box (running terminals are unchanged).
    pub fn set_shell(&self, shell: Option<String>) {
        if let Kind::Rex(h) = &self.0 {
            *h.shell.lock().expect("shell") = shell;
        }
    }
    /// Set the default working directory for new sessions (tabs and splits inherit their pane's folder).
    pub fn set_folder(&self, folder: Option<String>) {
        if let Kind::Rex(h) = &self.0 {
            *h.folder.lock().expect("folder") = folder;
        }
    }
    /// Set how long the server holds closed items for Undo close, in seconds (0 disables undo,
    /// while servers before API 33 always hold enabled closes for 1 minute).
    pub fn set_undo_close(&self, secs: u32) {
        if let Kind::Rex(h) = &self.0 {
            *h.undo_for.lock().expect("undo") = secs;
        }
    }
    /// Restore the most recently closed pane, tab, or session while the server still holds it.
    pub fn undo_close(&self) {
        if let Kind::Rex(h) = &self.0 {
            let epoch = h.core.model.lock().expect("host model").connection_epoch;
            h.send(HostCommand::UndoClose { epoch });
        }
    }
    /// Whether this connected Rex host supports Undo close. The UI reads [`Snapshot::can_undo_close`].
    pub fn can_undo_close(&self) -> bool {
        self.supports(UNDO_CLOSE_MIN_API_REVISION)
    }
    /// Whether this connected Rex host supports moving a tab to another session (API 22+).
    pub fn can_transfer_tab(&self) -> bool {
        self.supports(TRANSFER_WINDOW_MIN_API_REVISION)
    }
    fn supports(&self, revision: u32) -> bool {
        let Kind::Rex(h) = &self.0 else { return false };
        let m = h.core.model.lock().expect("host model");
        m.connected && m.protocol.api_revision_at_least(revision)
    }
    /// Move a tab (with its running programs) to the end of another session on this host.
    /// The source session stays open with no tabs if this was its last tab.
    pub fn transfer_tab(&self, session: &str, window: &str, to: &str) {
        if let Kind::Rex(h) = &self.0 {
            let epoch = h.core.model.lock().expect("host model").connection_epoch;
            let request = rexrs::api::session::TransferWindow::new(session, window, to);
            h.send(HostCommand::LayoutDrop { epoch, operation: LayoutDrop::TransferWindow(request) });
        }
    }
    /// Destroy a session left empty, with nothing to undo: its last program exited ([`Snapshot::ended`])
    /// or its last tab moved to another session.
    pub fn end_empty_session(&self, session: &str) {
        if let Kind::Rex(h) = &self.0 {
            h.send(HostCommand::Request { method: HumanClose::Session.method().into(), payload: json!({"session_id": session}) });
        }
    }
    /// Mark whether this box is active in a focused window so visible panes and switches claim size.
    pub fn set_in_front(&self, on: bool) {
        if let Kind::Rex(h) = &self.0 {
            h.set_in_front(on);
        }
    }
    /// Show `session`'s active tab. On a Rex server, a focused switch claims the panes it opens
    /// and sizes a lone pane to `arrival.grid`.
    pub fn select(&self, session: String, arrival: Arrival) {
        match &self.0 {
            Kind::Rex(h) => h.select(session, arrival),
            Kind::Local(h) => h.select(session),
        }
    }
    /// Show `window` in `session` (or its active tab). Uses `arrival` like [`Host::select`].
    pub fn open(&self, session: String, window: Option<String>, arrival: Arrival) {
        match &self.0 {
            Kind::Rex(h) => h.open(session, window, arrival),
            Kind::Local(h) => h.open(session, window),
        }
    }
    /// List every session's tabs ([`Session::tabs`](crate::Session::tabs)) from now on, or stop.
    /// A Rex server's sessions not on screen are read in the background with `session.view`,
    /// which neither opens them nor takes a pane's size. Local shells always list theirs.
    pub fn list_tabs(&self, on: bool) {
        if let Kind::Rex(h) = &self.0 {
            h.list_tabs(on);
        }
    }
    pub fn reconnect(&self) {
        if let Kind::Rex(h) = &self.0 {
            h.reconnect();
        }
    }
    /// Why this Rex host is not connected, read without taking what a snapshot hands over once.
    pub fn problem(&self) -> Option<crate::Problem> {
        let Kind::Rex(h) = &self.0 else { return None };
        h.problem()
    }
    /// Reconnect this pane's terminal stream (no-op for local shells).
    pub fn reconnect_pane(&self, block: &str) {
        if let Kind::Rex(h) = &self.0 {
            h.terminal(block, Command::Reconnect);
        }
    }
    both! {
        fn snapshot(&self) -> Snapshot;
        fn wakes(&self) -> Vec<Wake>;
        /// Typing. Dropped, never queued, if the pane is not live.
        fn key(&self, block: &str, key: &Key);
        fn paste(&self, block: &str, text: String);
        /// Report the pointer to a program that tracks the mouse.
        fn mouse(&self, block: &str, mouse: Mouse, cell: (u16, u16), mods: &str);
        /// One step of a selection in this pane, made by this client on its own copy of the
        /// screen. Its text comes with the first frame whose `selection_revision` is the one
        /// returned.
        fn selection(&self, block: &str, step: Select, at: Pointer) -> Option<u64>;
        /// Empties a live pane's screen and scrollback, keeping the current line. The program
        /// keeps running.
        fn clear(&self, block: &str);
        /// Upload dropped or pasted files to a live pane (remote Rex servers upload and paste stored paths,
        /// while this computer's own Rex server and local shells paste shell-quoted paths directly).
        /// Returns `false` if the pane is not live or paths cannot be typed.
        fn upload(&self, block: &str, paths: Vec<std::path::PathBuf>) -> bool;
        /// Upload a pasted image to a live Rex pane (returns `false` for local shells or non-live panes).
        fn upload_bytes(&self, block: &str, name: &str, bytes: Vec<u8>) -> bool;
        /// Draw this box's terminals, or only keep its sessions and statuses current.
        fn set_visible(&self, visible: bool);
        /// Default local cursor shape when a program doesn't set its own.
        fn set_cursor_style(&self, shape: crate::CursorShape);
        /// Local viewport lines; negative is up.
        fn scroll(&self, block: &str, lines: isize);
        /// Wheel lines for a program that tracks the mouse; negative is up.
        fn wheel(&self, block: &str, x: u16, y: u16, lines: i32);
        /// This window's size for a pane it sizes. Ignored for any other.
        fn resize(&self, block: &str, cols: u16, rows: u16, cell: (u16, u16));
        fn focus(&self, block: &str);
        fn zoom(&self, session: &str, block: &str);
        /// Open a new tab starting in `block`'s directory (or the server's default when `None`).
        fn new_tab(&self, session: &str, block: Option<&str>);
        /// Ends every program in the tab. Only on a confirmed, explicit request; sent once.
        fn close_tab(&self, session: &str, window: &str);
        /// Ends the program in one pane. Only on a confirmed, explicit request; sent once.
        fn close_pane(&self, session: &str, block: &str);
        /// Names a tab; an empty name gives it its default title back.
        fn rename_tab(&self, session: &str, window: &str, label: &str);
        /// Ends every program in every tab of the session. Only on a confirmed, explicit request.
        fn close_session(&self, session: &str);
        /// Names a session. An empty name keeps the old one.
        fn rename_session(&self, session: &str, label: &str);
        /// Moves a session to `slot` in the box's list: 0 is the top, the list's length the end.
        fn move_session(&self, session: &str, slot: usize);
        fn split(&self, session: &str, block: &str, split: Split);
        /// Search a pane's local screen and scrollback for `text` (empty clears search).
        fn search(&self, block: &str, text: &str);
        /// Step to the next older (`older = true`) or newer match, scrolling the pane to it.
        fn search_step(&self, block: &str, older: bool);
        /// Apply a local copy-mode operation (`epoch` is monotonic per session, `rows` is visible height).
        fn copy_mode(&self, block: &str, epoch: u64, op: crate::CopyOp, rows: Option<u16>);
        /// Scroll to the previous (`older = true`) or next shell prompt.
        fn prompt_step(&self, block: &str, older: bool);
        /// Move focus to the adjacent pane on `side`.
        fn focus_side(&self, session: &str, block: &str, side: Side);
        /// Move a tab before `before`, or to the end when `None`.
        fn move_tab(&self, session: &str, window: &str, before: Option<&str>);
        /// Run a listed server action (Rex servers only).
        fn run_action(&self, name: &str, session: Option<&str>, block: Option<&str>);
        /// Answer an open action prompt (see [`Snapshot::prompt`]).
        fn answer(&self, call_id: &str, answer: Answer);
    }
}

/// Strip control characters and bound a search query to 1000 chars.
pub(crate) fn search_text(text: &str) -> String {
    crate::model::typed(text, 1000)
}

/// One step of a pointer selection as the core's selection controller takes it, numbered after
/// the pane's last one. `None` when it continues a gesture that has ended.
pub(crate) fn selection_step(
    selections: &Mutex<HashMap<String, (u64, Option<selection::Input>)>>,
    block: &str,
    step: Select,
    at: Pointer,
    generation: u64,
    cols: u16,
) -> Option<selection::Input> {
    let mut selections = selections.lock().expect("selections");
    let (revision, last) = selections.entry(block.to_owned()).or_default();
    let phase = match step {
        Select::Press(clicks) => selection::Phase::Down(clicks),
        Select::Drag => selection::Phase::Move,
        Select::Release => selection::Phase::Up,
        Select::Clear => selection::Phase::Clear,
        Select::All => selection::Phase::All,
    };
    // A release ends the gesture where it last was; one with no gesture does nothing.
    let input = match (step, *last) {
        (Select::Release | Select::Drag, None) => return None,
        (Select::Release, Some(mut input)) => {
            input.phase = phase;
            input
        }
        _ => {
            // Ghostty picks the half of a cell from a whole-pixel cell width.
            let width = at.cell_width.ceil().max(1.0);
            selection::Input {
                generation,
                revision: 0,
                phase,
                at: at.cell,
                position: (f64::from(at.position.0 * width / at.cell_width.max(1.0)), f64::from(at.position.1)),
                geometry: selection::Geometry {
                    columns: u32::from(cols),
                    cell_width: width as u32,
                    padding_left: 0,
                    screen_height: at.height.ceil().max(1.0) as u32,
                },
            }
        }
    };
    *revision += 1;
    let input = selection::Input { revision: *revision, ..input };
    *last = matches!(step, Select::Press(_) | Select::Drag).then_some(input);
    Some(input)
}

/// Advance the pane's selection revision for a copy-mode step, cancelling any pointer gesture.
pub(crate) fn next_revision(selections: &Mutex<HashMap<String, (u64, Option<selection::Input>)>>, block: &str) -> u64 {
    let mut selections = selections.lock().expect("selections");
    let (revision, last) = selections.entry(block.to_owned()).or_default();
    *revision += 1;
    *last = None;
    *revision
}

/// Panes typing has taken on one connection: a reconnect, however quickly it comes back, starts afresh.
#[derive(Default)]
struct Taken {
    epoch: u64,
    blocks: HashSet<String>,
}

impl Taken {
    fn on(&mut self, epoch: u64) -> &mut HashSet<String> {
        if self.epoch != epoch {
            *self = Self { epoch, blocks: HashSet::new() };
        }
        &mut self.blocks
    }
}

struct Remote {
    /// Distinguishes this connection's wakes from an earlier one to the same box.
    serial: u64,
    /// Where an `ssh://` box points, to tell what its setup problems allow.
    target: Option<Box<rex_rune::ssh::Target>>,
    /// True for this computer's local Rex server, where dropped files already live on disk.
    here: bool,
    core: HostConnection,
    input: Input,
    /// Live panes as of the last snapshot.
    terminals: Mutex<HashMap<String, Connection>>,
    navigation: Mutex<u64>,
    /// Panes typing has taken, once each until they are sized here.
    taken: Mutex<Taken>,
    claims: Mutex<Claims>,
    cursor: Mutex<Cursor>,
    /// What new sessions, tabs and splits start, else the server user's login shell.
    shell: Mutex<Option<String>>,
    /// Default working directory for new sessions, or the server's default if `None`.
    folder: Mutex<Option<String>>,
    /// Undo close hold duration in seconds (0 disables undo).
    undo_for: Mutex<u32>,
    /// Theme colors declared to the server, attached to sessions created directly here.
    theme: Mutex<Option<rexrs::api::terminal::SetTheme>>,
    /// Currently selected session ID and the block IDs it last contained.
    shown: Mutex<(Option<String>, Vec<String>)>,
    predictors: Mutex<HashMap<String, Predictor>>,
    /// Each pane's last selection step and its revision, so a release or clear can follow it.
    selections: Mutex<HashMap<String, (u64, Option<selection::Input>)>>,
    prompts: Mutex<Prompts>,
    actions: Mutex<Listed>,
    /// Whether every session's tabs are listed, and the sessions the core was last asked to read.
    listing: Mutex<(bool, HashSet<String>)>,
}

/// Cached server actions parsed once per keymap reply.
#[derive(Default)]
struct Listed {
    keymap: Option<Arc<keymap::Snapshot>>,
    actions: Arc<Vec<ServerAction>>,
}

fn next_serial() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

impl Remote {
    fn connect(endpoint: String, session: Option<String>, theme: Option<rexrs::api::terminal::SetTheme>) -> Self {
        let label = rex_rune::settings::hostname();
        // Dialed directly: this client never relays through this computer's Tailscale.
        let dial = DialContext::direct();
        let core =
            HostConnection::spawn_with_prompts(endpoint.clone(), session, None, None, true, theme.clone(), label, None, true, dial);
        // Start unfocused to match `Claims` (the core defaults to focused).
        core.set_window_focus(false, 0);
        // Fetch server version and status on connect for the Server page.
        let _ = core.commands.send(HostCommand::Identify);
        // Request server actions for the palette without declaring client actions so the server
        // still queues config actions for other clients and we ignore unsupported ones.
        let request = rexrs::api::client::Keymap::new().server_actions("all");
        let declaration = keymap::Declaration { generation: 0, request, overrides: Default::default() };
        let _ = core.commands.send(HostCommand::Keymap(Box::new(declaration)));
        let target = rex_rune::ssh::Target::parse(&endpoint).ok().flatten().map(Box::new);
        let here = endpoint == crate::local_endpoint();
        let input = Input::spawn(endpoint, core.model.clone());
        Self {
            serial: next_serial(),
            target,
            here,
            core,
            input,
            terminals: Mutex::default(),
            navigation: Mutex::new(0),
            taken: Mutex::default(),
            claims: Mutex::default(),
            cursor: Mutex::default(),
            shell: Mutex::default(),
            folder: Mutex::default(),
            undo_for: Mutex::new(DEFAULT_UNDO_CLOSE_SECS),
            theme: Mutex::new(theme),
            shown: Mutex::default(),
            predictors: Mutex::default(),
            selections: Mutex::default(),
            prompts: Mutex::default(),
            actions: Mutex::default(),
            listing: Mutex::default(),
        }
    }

    fn list_tabs(&self, on: bool) {
        let mut listing = self.listing.lock().expect("listing");
        if listing.0 == on {
            return;
        }
        listing.0 = on;
        if !on && !listing.1.is_empty() {
            listing.1.clear();
            self.send(HostCommand::PrefetchViews(HashSet::new()));
        }
        drop(listing);
        // Asked now rather than at the next snapshot: a quiet box may not wake for a while.
        if on {
            let m = self.core.model.lock().expect("host model");
            self.read_tabs(m.sessions.iter().map(|s| s.session_id.as_str()));
        }
    }

    /// Ask the core to read the views of all of `sessions` while tabs are listed.
    fn read_tabs<'s>(&self, sessions: impl Iterator<Item = &'s str>) {
        let mut listing = self.listing.lock().expect("listing");
        if !listing.0 {
            return;
        }
        // Compared before copying: this runs on every snapshot while tabs are listed.
        let wanted: Vec<&str> = sessions.collect();
        if wanted.len() != listing.1.len() || wanted.iter().any(|s| !listing.1.contains(*s)) {
            listing.1 = wanted.into_iter().map(str::to_owned).collect();
            self.send(HostCommand::PrefetchViews(listing.1.clone()));
        }
    }

    fn set_theme(&self, theme: Option<rexrs::api::terminal::SetTheme>) {
        *self.theme.lock().expect("theme") = theme.clone();
        self.send(HostCommand::Theme(theme));
    }

    /// Create a session with a custom folder via `session.create` (including declared theme colors
    /// unless unsupported) and select its returned ID. Sent once, never retried.
    fn create(&self, new: NewSession) {
        let theme = self.theme.lock().expect("theme").clone();
        let theme = {
            let mut m = self.core.model.lock().expect("host model");
            let theme = theme.filter(|_| !m.themes_unsupported);
            m.theme_declared |= theme.is_some();
            theme
        };
        let payload = new.params(theme.as_ref());
        let (sender, state, commands) = (self.input.sender(), self.input.state.clone(), self.core.commands.clone());
        let failed = |e: String| format!("No session was created: {e}");
        let make = move || {
            // The request connection opens shortly after the core connection.
            let end = Instant::now() + LINK_WAIT;
            while !state.live() && Instant::now() < end {
                std::thread::sleep(Duration::from_millis(20));
            }
            let made = sender.ask("session.create", payload);
            let made = made.and_then(|answer| answer.recv().unwrap_or_else(|_| Err(UNANSWERED.into())));
            match made.and_then(|m| m["session_id"].as_str().map(str::to_owned).ok_or_else(|| UNNAMED_SESSION.into())) {
                Ok(id) => drop(commands.send(HostCommand::Select(id))),
                Err(e) => state.tell(failed(e)),
            }
        };
        if std::thread::Builder::new().name("cosmic-rex-new-session".into()).spawn(make).is_err() {
            self.input.state.tell(failed("this computer could not start it".into()));
        }
    }

    /// Whether the active session lost its last tab because its programs exited rather than being
    /// closed by a client.
    fn ended(&self, m: &HostModel, empty: bool) -> bool {
        let blocks = || {
            let layers = m.view().into_iter().flat_map(|v| &v.windows).flat_map(|w| &w.layers);
            layers.flat_map(|l| &l.blocks).filter_map(|b| b.block_id.as_deref())
        };
        let mut shown = self.shown.lock().expect("shown");
        if shown.0 != m.selected {
            *shown = (m.selected.clone(), Vec::new());
        }
        if blocks().next().is_some() {
            if !blocks().eq(shown.1.iter().map(String::as_str)) {
                shown.1 = blocks().map(str::to_owned).collect();
            }
            return false;
        }
        empty && !shown.1.is_empty() && shown.1.iter().all(|b| self.input.state.exited(b))
    }

    fn problem(&self) -> Option<crate::Problem> {
        self.problem_in(&self.core.model.lock().expect("host model"))
    }

    fn problem_in(&self, live: &HostModel) -> Option<crate::Problem> {
        let problem = live.ssh_problem.as_ref().filter(|_| !live.connected)?;
        Some(crate::Problem::from_core(problem, self.target.as_ref()?))
    }

    pub fn snapshot(&self) -> Snapshot {
        // Built under the core's lock, without copying its model: this runs on every screen
        // update, and a model holds every session, layout and status on the box.
        let (mut snapshot, terminals, performs, due, epoch) = {
            let mut live = self.core.model.lock().expect("host model");
            // Queues the core hands over once. Requests from other clients are refused below.
            let performs = std::mem::take(&mut live.performs);
            let queued = std::mem::take(&mut live.client_actions);
            // Drop claim outcomes meant for rex-rune's UI so they do not pile up between reconnects.
            live.claim_results.clear();
            let mut prompts = self.prompts.lock().expect("prompts");
            prompts.apply(live.prompt_events.drain(..));
            let (notices, bells) = (std::mem::take(&mut live.notices), std::mem::take(&mut live.bells));
            // Re-check focus/visibility in case the active pane or session changed since the core queued it.
            let copy = live.clipboard.take().filter(|c| clipboard::accepts(&live, &c.session, &c.block));
            let mut snapshot = Snapshot::new(&live);
            if self.listing.lock().expect("listing").0 {
                snapshot.list_tabs(&live);
            }
            snapshot.copied = copy.map(|c| c.text);
            snapshot.bells = crate::model::bells(&live, bells);
            snapshot.notices = crate::model::notices(&live, notices);
            snapshot.queued = crate::actions::queued(queued);
            snapshot.prompt = prompts.asked(live.connected.then_some(live.connection_epoch), Instant::now());
            drop(prompts);
            let mut actions = self.actions.lock().expect("actions");
            let keymap = live.keymap.as_ref().filter(|_| live.connected);
            if actions.keymap.as_ref().map(Arc::as_ptr) != keymap.map(Arc::as_ptr) {
                let listed = keymap.map_or_else(Vec::new, |k| crate::actions::server_actions(&k.reply.actions));
                *actions = Listed { keymap: keymap.cloned(), actions: Arc::new(listed) };
            }
            snapshot.actions = actions.actions.clone();
            drop(actions);
            let due = self.claims(&mut live).due(&live);
            snapshot.ended = self.ended(&live, snapshot.no_tabs);
            snapshot.problem = self.problem_in(&live);
            (snapshot, live.terminals.clone(), performs, due, live.connection_epoch)
        };
        self.take(due);
        self.read_tabs(snapshot.sessions.iter().map(|s| s.id.as_str()));
        for p in performs {
            self.send(HostCommand::PerformReply {
                epoch: p.epoch,
                call_id: p.request.call_id,
                outcome: Outcome::error("refused", "Remote control is off in this client"),
            });
        }
        // A pane is live only if typing reaches it too.
        let typing = self.input.state.live();
        let round_trip = self.input.state.round_trip();
        let mut predictors = self.predictors.lock().expect("predictors");
        predictors.retain(|block, _| snapshot.panes.iter().any(|p| &p.block == block));
        for pane in &mut snapshot.panes {
            if !typing && pane.live() {
                pane.link = PaneLink::down(pane.frame.is_some());
            }
            if let (Some(frame), Some(p)) = (&pane.frame, predictors.get_mut(&pane.block)) {
                p.observe(frame, Instant::now(), round_trip);
                if pane.live() {
                    pane.guess = p.show(frame, round_trip);
                } else {
                    p.reset();
                }
            }
        }
        drop(predictors);
        // A pane sized here, gone from the screen, or from before a reconnect is taken again on its next key.
        (self.taken.lock().expect("taken").on(epoch))
            .retain(|block| snapshot.connected && snapshot.panes.iter().any(|p| &p.block == block && p.size != Size::Here));
        if snapshot.connected && snapshot.notice.is_none() {
            snapshot.notice = self.input.take_notice();
        }
        // Drain copy-mode yanks once so a yank immediately followed by End still arrives.
        for (block, c) in &terminals {
            if let Some(yank) = c.model.lock().expect("terminal model").copy_yank.take() {
                snapshot.yanks.push(crate::Yank { block: block.clone(), epoch: yank.epoch, text: yank.text });
            }
        }
        self.tell_cursor(&terminals);
        *self.terminals.lock().expect("terminals") = terminals;
        snapshot
    }

    /// Notify newly attached terminals of a non-default cursor shape.
    fn tell_cursor(&self, terminals: &HashMap<String, Connection>) {
        let mut cursor = self.cursor.lock().expect("cursor");
        let Cursor { shape, told } = &mut *cursor;
        let at = |c: &Connection| Arc::as_ptr(&c.model) as usize;
        told.retain(|block, was| terminals.get(block).is_some_and(|c| at(c) == *was));
        for (block, c) in terminals {
            // Looked up first: inserting would copy every block's name on every snapshot.
            if told.get(block) == Some(&at(c)) {
                continue;
            }
            told.insert(block.clone(), at(c));
            if *shape != crate::CursorShape::Block {
                let _ = c.commands.try_send(Command::CursorStyle(shape.core()));
            }
        }
    }

    pub fn set_cursor_style(&self, shape: crate::CursorShape) {
        let mut cursor = self.cursor.lock().expect("cursor");
        cursor.shape = shape;
        cursor.told.clear();
        for (block, c) in self.terminals.lock().expect("terminals").iter() {
            let _ = c.commands.try_send(Command::CursorStyle(shape.core()));
            cursor.told.insert(block.clone(), Arc::as_ptr(&c.model) as usize);
        }
    }

    pub fn wakes(&self) -> Vec<Wake> {
        let mut all = vec![Wake { id: format!("{}:host", self.serial), signal: self.core.wake.clone() }];
        all.push(Wake { id: format!("{}:input", self.serial), signal: self.input.wake.clone() });
        all.extend(self.terminals.lock().expect("terminals").iter().map(|(block, c)| Wake {
            id: format!("{}:{block}:{:p}", self.serial, Arc::as_ptr(&c.model)),
            signal: c.wake.clone(),
        }));
        all
    }

    fn send(&self, command: HostCommand) {
        // Fails only when the worker has stopped, which the snapshot's status shows.
        let _ = self.core.commands.send(command);
    }

    fn shell(&self) -> Option<String> {
        self.shell.lock().expect("shell").clone()
    }

    fn folder(&self) -> Option<String> {
        self.folder.lock().expect("folder").clone()
    }

    pub(crate) fn terminal(&self, block: &str, command: Command) {
        if let Some(c) = self.terminals.lock().expect("terminals").get(block) {
            let _ = c.commands.try_send(command);
        }
    }

    /// Lock claims after applying any finished bring-up claims so subsequent decisions do not
    /// duplicate them. Caller must hold the model lock first.
    fn claims(&self, live: &mut HostModel) -> std::sync::MutexGuard<'_, Claims> {
        let mut claims = self.claims.lock().expect("claims");
        let opened = std::mem::take(&mut live.bring_up_claimed);
        claims.opened(live, opened);
        claims
    }

    fn take(&self, due: Option<(String, Vec<String>)>) {
        if let Some((session, blocks)) = due {
            self.send(HostCommand::Claim { session, blocks, mode: OwnMode::Take });
        }
    }

    pub fn set_in_front(&self, on: bool) {
        // Lock the model before claims, matching `snapshot`.
        let due = {
            let mut live = self.core.model.lock().expect("host model");
            let mut claims = self.claims(&mut live);
            if claims.set_in_front(on) {
                // Matches `HostConnection::set_window_focus` under the model lock already held.
                live.window_focus.set(on, claims.generation);
            }
            claims.due(&live)
        };
        self.take(due);
    }

    /// Send input to a live pane, claiming ownership on presses (`claims`) and dropping input when offline.
    fn type_into(&self, block: &str, method: &'static str, mut payload: Value, claims: bool) -> bool {
        let (session, size, epoch) = {
            let m = self.core.model.lock().expect("host model");
            let Some(session) = m.selected.clone() else { return false };
            let live = m.connected
                && m.terminals.get(block).is_some_and(|c| {
                    let t = c.model.lock().expect("terminal model");
                    t.connected && t.control_connected
                });
            if !live {
                return false;
            }
            let size = size(&m, &session, block);
            (session, size, m.connection_epoch)
        };
        payload["session_id"] = json!(session);
        payload["block_id"] = json!(block);
        if !self.input.send(method, payload) {
            return false;
        }
        if !claims {
            return true;
        }
        self.scroll(block, TO_BOTTOM);
        // Once until the server says it is sized here, not on every key on the way.
        let mut taken = self.taken.lock().expect("taken");
        let taken = taken.on(epoch);
        if size == Size::Here {
            taken.remove(block);
        } else if taken.insert(block.to_owned()) {
            self.take(Some((session, vec![block.to_owned()])));
        }
        true
    }

    pub fn key(&self, block: &str, key: &Key) {
        let press = key.action != KeyAction::Release;
        if self.type_into(block, "client.key", json!({"key": key.payload()}), press) && press {
            self.predict(block, |p| match key.plain() {
                Some(c) => p.typed(c, Instant::now()),
                None if key.is_modifier() => {}
                None => p.reset(),
            });
        }
    }
    pub fn paste(&self, block: &str, text: String) {
        self.paste_text(block, text);
    }
    /// Paste `text` into a live pane, returning `false` if the pane is not live.
    fn paste_text(&self, block: &str, text: String) -> bool {
        let event = json!({"event": {"type": "paste", "payload": {"text": text}}});
        let typed = self.type_into(block, "block.event", event, true);
        if typed {
            self.predict(block, Predictor::reset);
        }
        typed
    }
    /// Report the pointer to a program that tracks the mouse. Only a press takes the pane's
    /// size, as typing does.
    pub fn mouse(&self, block: &str, mouse: Mouse, cell: (u16, u16), mods: &str) {
        let (action, button, claims) = match mouse {
            Mouse::Press(b) => ("press", b, true),
            Mouse::Drag(b) => ("motion", b, false),
            Mouse::Release(b) => ("release", b, false),
        };
        let button = match button {
            Button::Left => "left",
            Button::Middle => "middle",
            Button::Right => "right",
        };
        let event = json!({"event": {"type": "mouse", "payload": {
            "action": action, "button": button, "x": cell.0, "y": cell.1, "mods": mods}}});
        self.type_into(block, "block.event", event, claims);
    }
    /// One step of a selection in this pane, made by this client on its own copy of the screen.
    /// Its text comes with the first frame whose `selection_revision` is the one returned.
    pub fn selection(&self, block: &str, step: Select, at: Pointer) -> Option<u64> {
        let (generation, cols) = {
            let terminals = self.terminals.lock().expect("terminals");
            let t = terminals.get(block)?.model.lock().expect("terminal model");
            (t.restore_generation, t.frame.as_ref().map_or(1, |f| f.cols))
        };
        let input = selection_step(&self.selections, block, step, at, generation, cols)?;
        let revision = input.revision;
        self.terminal(block, Command::Selection(input));
        Some(revision)
    }
    /// Clears a live pane's screen and scrollback for every device, keeping the current line.
    /// The program keeps running. Not input: it takes no size. Dropped if the pane is not live.
    pub fn clear(&self, block: &str) {
        if self.live(block).is_some() && self.input.state.live() {
            self.terminal(block, Command::Clear);
        }
    }
    /// Upload files to a live pane's machine so the server pastes their stored paths once all arrive.
    /// On this computer's own Rex server, paste shell-quoted paths directly (including folders) unless
    /// a path cannot be typed safely, in which case upload it. Returns `false` if the pane is not live.
    pub fn upload(&self, block: &str, paths: Vec<std::path::PathBuf>) -> bool {
        if self.here
            && let Some(text) = crate::local::shell_words(&paths)
        {
            return self.paste_text(block, text);
        }
        self.upload_files(block, paths.into_iter().map(rex_rune::upload::File::path).collect())
    }
    /// Upload an in-memory image file to a live pane.
    pub fn upload_bytes(&self, block: &str, name: &str, bytes: Vec<u8>) -> bool {
        self.upload_files(block, vec![rex_rune::upload::File::bytes(name, bytes)])
    }
    fn upload_files(&self, block: &str, files: Vec<rex_rune::upload::File>) -> bool {
        let Some(session) = self.live(block).filter(|_| !files.is_empty()) else { return false };
        self.send(HostCommand::Upload { session, block: block.to_owned(), files });
        true
    }
    /// Active session ID if `block` is live on this connected host.
    fn live(&self, block: &str) -> Option<String> {
        let m = self.core.model.lock().expect("host model");
        let live = m.connected
            && m.terminals.get(block).is_some_and(|c| {
                let t = c.model.lock().expect("terminal model");
                t.connected && t.control_connected
            });
        m.selected.clone().filter(|_| live)
    }
    fn predict(&self, block: &str, act: impl FnOnce(&mut Predictor)) {
        act(self.predictors.lock().expect("predictors").entry(block.to_owned()).or_default());
    }
    /// For reading and answering a program's question, in any session on this box.
    pub fn asker(&self) -> crate::Asker {
        crate::Asker(self.input.sender())
    }

    /// Draw this box's terminals, or only keep its sessions and statuses current.
    pub fn set_visible(&self, visible: bool) {
        self.send(HostCommand::Visibility(visible));
    }
    pub fn reconnect(&self) {
        self.send(HostCommand::Reconnect);
    }
    /// Local viewport lines; negative is up.
    pub fn scroll(&self, block: &str, lines: isize) {
        self.terminal(block, Command::Scroll(lines));
    }
    /// Runs locally on the core's terminal copy, so it works on paused screens too.
    pub fn search(&self, block: &str, text: &str) {
        self.terminal(block, Command::Search(search_text(text)));
    }
    pub fn search_step(&self, block: &str, older: bool) {
        self.terminal(block, Command::SearchStep(older));
    }
    pub fn copy_mode(&self, block: &str, epoch: u64, op: crate::CopyOp, rows: Option<u16>) {
        let Some(generation) = self.terminals.lock().expect("terminals").get(block).map(|t| {
            t.model.lock().expect("terminal model").restore_generation
        }) else {
            return;
        };
        let revision = next_revision(&self.selections, block);
        self.terminal(block, Command::CopyMode(crate::copy::input(generation, epoch, revision, rows, op)));
    }
    pub fn prompt_step(&self, block: &str, older: bool) {
        self.terminal(block, Command::PromptStep(older));
    }
    pub fn focus_side(&self, session: &str, _block: &str, side: Side) {
        self.send(HostCommand::Request {
            method: "session.focus_direction".into(),
            payload: json!({"session_id": session, "direction": side.name()}),
        });
    }
    pub fn move_tab(&self, session: &str, window: &str, before: Option<&str>) {
        let mut payload = json!({"session_id": session, "window_id": window});
        if let Some(before) = before {
            payload["before_window_id"] = json!(before);
        }
        self.send(HostCommand::Request { method: "session.move_window".into(), payload });
    }
    /// Wheel lines for a program that tracks the mouse; negative is up. One event per line.
    pub fn wheel(&self, block: &str, x: u16, y: u16, lines: i32) {
        for _ in 0..lines.unsigned_abs().min(8) {
            let event = json!({"event": {"type": "wheel", "payload": {
                "x": x, "y": y, "delta_x": 0, "delta_y": lines.signum()}}});
            self.type_into(block, "block.event", event, false);
        }
    }
    /// Report this client's size for a pane it owns. Ignored for any other: the server applies a
    /// resize at once to a pane nobody owns, so merely looking at one would re-wrap it.
    pub fn resize(&self, block: &str, cols: u16, rows: u16, cell: (u16, u16)) {
        let ours = {
            let m = self.core.model.lock().expect("host model");
            m.selected.as_deref().is_some_and(|s| size(&m, s, block) == Size::Here)
        };
        if ours {
            self.terminal(block, Command::Resize(cols, rows, cell.0, cell.1));
        }
    }
    pub fn focus(&self, block: &str) {
        if let Some(c) = self.terminals.lock().expect("terminals").get(block) {
            let _ = c.commands.focus();
        }
    }
    pub fn run_action(&self, name: &str, session: Option<&str>, block: Option<&str>) {
        if !self.actions.lock().expect("actions").actions.iter().any(|a| a.name == name) {
            return;
        }
        let mut request = rexrs::api::client::Action::new(name).origin("palette");
        if let Some(session) = session {
            request = request.session_id(session);
            if let Some(block) = block {
                request = request.block_id(block);
            }
        }
        self.send(HostCommand::Action { generation: 0, request: Box::new(request), window: ActionWindow::Session });
    }

    /// Answer the active prompt once, dropping replies for closed prompts.
    pub fn answer(&self, call_id: &str, answer: Answer) {
        let Some((epoch, answer)) = self.prompts.lock().expect("prompts").reply(call_id, answer) else { return };
        let answer = match answer {
            Answer::Text(text) => PromptAnswer::Text(text),
            Answer::Ids(ids) => PromptAnswer::Ids(ids),
            Answer::Cancelled => PromptAnswer::Cancelled,
        };
        self.send(HostCommand::PromptReply { epoch, call_id: call_id.to_owned(), answer });
    }

    /// Switch to `session` when connected, or queue it for the next connection when offline.
    pub fn select(&self, session: String, arrival: Arrival) {
        if self.core.model.lock().expect("host model").connected {
            self.open(session, None, arrival);
        } else {
            self.send(HostCommand::Select(session));
        }
    }
    /// Switch to `window` in `session` (or its active tab), claiming opened panes and sizing a lone
    /// pane in the same round trip when focused.
    pub fn open(&self, session: String, window: Option<String>, arrival: Arrival) {
        let id = {
            let mut n = self.navigation.lock().expect("navigation");
            *n += 1;
            *n
        };
        let (epoch, generation) = {
            let mut m = self.core.model.lock().expect("host model");
            let mut claims = self.claims(&mut m);
            // Bring the target box forward without claiming its outgoing tab while this switch runs.
            if arrival.front && claims.set_in_front(true) {
                m.window_focus.set(true, claims.generation);
            }
            claims.switching = Some(id);
            let generation = claims.on_switch(&m, &session, window.as_deref()).filter(|_| arrival.front);
            (m.connection_epoch, generation)
        };
        // Include the current epoch so switches queued across a reconnect are rejected rather than
        // replayed. The core re-checks `focus_generation` right before claiming.
        self.send(HostCommand::Navigate {
            id,
            epoch: Some(epoch),
            deadline: Instant::now() + Duration::from_secs(8),
            session,
            window,
            claim: generation.is_some(),
            focus_generation: generation,
            size: generation.and(arrival.grid).map(|g| (g.cols, g.rows, g.cell.0, g.cell.1)),
        });
    }
    pub fn zoom(&self, session: &str, block: &str) {
        self.send(HostCommand::Request {
            method: "session.zoom_block".into(),
            payload: json!({"session_id": session, "block_id": block}),
        });
    }
    /// Open a new tab starting in `block`'s directory (or the server's default when `None`).
    pub fn new_tab(&self, session: &str, block: Option<&str>) {
        self.send(HostCommand::NewTerminal {
            method: "session.new_window".into(),
            payload: json!({
                "session_id": session,
                "window_label": DEFAULT_TAB_LABEL,
                "layout": layout::shell_layout(self.shell().as_deref(), None),
                "focus": true,
            }),
            cwd_from: block.unwrap_or_default().to_owned(),
        });
    }
    /// Ends every program in the tab. Only on a confirmed, explicit request; sent once.
    pub fn close_tab(&self, session: &str, window: &str) {
        self.close(HumanClose::Tab, json!({"session_id": session, "window_id": window}));
    }
    /// Ends the program in one pane. Only on a confirmed, explicit request; sent once.
    pub fn close_pane(&self, session: &str, block: &str) {
        self.close(HumanClose::Pane, json!({"session_id": session, "block_id": block}));
    }
    /// Send a user-initiated close with the configured Undo close hold duration (0 disables undo).
    fn close(&self, kind: HumanClose, payload: Value) {
        let secs = *self.undo_for.lock().expect("undo");
        self.send(HostCommand::Close { kind, payload, epoch: None, undo_for_secs: Some(secs) });
    }
    /// Names a tab for every device; an empty name gives it its default title back.
    pub fn rename_tab(&self, session: &str, window: &str, label: &str) {
        self.send(HostCommand::Request {
            method: "session.set_window_label".into(),
            payload: json!({"session_id": session, "window_id": window, "label": label}),
        });
    }
    /// Ends every program in every tab of the session. Only on a confirmed, explicit request.
    pub fn close_session(&self, session: &str) {
        self.close(HumanClose::Session, json!({"session_id": session}));
    }
    /// Names a session for every device. The server keeps the old name for an empty one.
    pub fn rename_session(&self, session: &str, label: &str) {
        self.send(HostCommand::Request {
            method: "session.set_label".into(),
            payload: json!({"session_id": session, "label": label}),
        });
    }
    /// Moves a session to `slot` in the box's list, as last seen: 0 is the top, the list's
    /// length the end. The order is the server's, so every device sees it.
    pub fn move_session(&self, session: &str, slot: usize) {
        // Read directly from the core so we don't drain pending snapshot events (like clipboard copies).
        let sessions: Vec<String> =
            self.core.model.lock().expect("host model").sessions.iter().map(|s| s.session_id.clone()).collect();
        let order: Vec<&str> = sessions.iter().map(String::as_str).collect();
        let Some(from) = order.iter().position(|id| *id == session) else { return };
        let Some(before) = move_before(&order, from, slot) else { return };
        let mut payload = json!({"session_id": session});
        if let Some(before) = before {
            payload["before_session_id"] = json!(before);
        }
        self.send(HostCommand::Request { method: "session.move".into(), payload });
    }
    pub fn split(&self, session: &str, block: &str, split: Split) {
        self.send(HostCommand::NewTerminal {
            method: "session.new_split".into(),
            payload: json!({
                "session_id": session,
                "anchor_id": block,
                "direction": match split { Split::Right => "horizontal", Split::Down => "vertical" },
                "side": "after",
                "layout": layout::shell_layout(self.shell().as_deref(), None),
                "focus": true,
            }),
            cwd_from: block.to_owned(),
        });
    }
}

/// Where `session.move` should put the session at `from` so it lands at `slot`: before the
/// session given, or at the end for `Some(None)`. `None` when it would not move.
fn move_before<'a>(order: &[&'a str], from: usize, slot: usize) -> Option<Option<&'a str>> {
    if from >= order.len() || slot > order.len() || slot == from || slot == from + 1 {
        return None;
    }
    Some(order.get(slot).copied())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::Outgoing;
    use tokio::sync::mpsc::UnboundedReceiver;

    #[test]
    fn moving_a_session_names_the_one_it_goes_before() {
        let order = ["a", "b", "c"];
        assert_eq!(move_before(&order, 2, 0), Some(Some("a")));
        assert_eq!(move_before(&order, 0, 2), Some(Some("c")));
        assert_eq!(move_before(&order, 0, 3), Some(None));
        // Its own slot or the one just after it: it stays where it is.
        assert_eq!(move_before(&order, 1, 1), None);
        assert_eq!(move_before(&order, 1, 2), None);
        assert_eq!(move_before(&order, 2, 3), None);
        assert_eq!(move_before(&order, 0, 4), None);
        assert_eq!(move_before(&order, 3, 0), None);
    }

    #[test]
    fn key_payload_matches_the_documented_shape() {
        let key = Key {
            name: "key_a".into(),
            mods: "shift".into(),
            consumed_mods: "shift",
            text: "A".into(),
            unshifted: 97,
            action: KeyAction::Press,
        };
        assert_eq!(
            key.payload(),
            json!({"key": "key_a", "mods": "shift", "consumed_mods": "shift", "text": "A",
                   "unshifted_codepoint": 97, "composing": false, "action": "press"})
        );
    }

    #[test]
    fn an_unreachable_server_reports_disconnected_and_shuts_down() {
        let host = Host::connect("unix:///nonexistent/rex-test.sock".into(), None, None);
        let wake = host.wakes().remove(0).signal;
        let _ = wake.recv_timeout(Duration::from_secs(5));
        let s = host.snapshot();
        assert!(!s.connected && s.panes.is_empty());
        drop(host);
        assert!(crate::shutdown(Duration::from_secs(10)));
    }

    /// A host with no worker, so every command it would act on can be read.
    fn intercepted(
        owner: Option<&str>,
        live: bool,
    ) -> (Remote, flume::Receiver<HostCommand>, UnboundedReceiver<Outgoing>) {
        use rex_rune::connection::{HostModel, TerminalSender};
        let (commands, sent) = flume::unbounded();
        let (_, wake) = flume::bounded(1);
        let mut m = HostModel {
            connected: true,
            client_id: "client:me".into(),
            selected: Some("session:a".into()),
            ..Default::default()
        };
        let view = json!({
            "revision": 1, "session_id": "session:a", "label": "a", "active_window_id": "window:1",
            "windows": [{"window_id": "window:1", "focused_block_id": "block:1", "layers": [{
                "layer_id": "layer:1", "kind": "tiled", "bounds": [0.0, 0.0, 1.0, 1.0],
                "layout": {"rect": [0.0, 0.0, 1.0, 1.0], "block_id": "block:1"},
                "blocks": [{"block_id": "block:1", "owner": owner}]}]}]
        });
        m.views.insert("session:a".into(), serde_json::from_value(view).unwrap());
        let pane = rex_rune::connection::Model {
            connected: live,
            control_connected: live,
            owner: owner == Some("client:me"),
            ..Default::default()
        };
        m.terminals.insert(
            "block:1".into(),
            Connection {
                model: Arc::new(Mutex::new(pane)),
                commands: TerminalSender::new(commands.clone(), "session:a".into(), "block:1".into()),
                wake: wake.clone(),
            },
        );
        let core = HostConnection { model: Arc::new(Mutex::new(m)), commands, wake };
        let (input, typed) = Input::intercepted(true);
        let host = Remote {
            serial: next_serial(),
            target: None,
            here: false,
            core,
            input,
            terminals: Mutex::default(),
            navigation: Mutex::new(0),
            taken: Mutex::default(),
            claims: Mutex::default(),
            cursor: Mutex::default(),
            shell: Mutex::default(),
            folder: Mutex::default(),
            undo_for: Mutex::new(DEFAULT_UNDO_CLOSE_SECS),
            theme: Mutex::default(),
            shown: Mutex::default(),
            predictors: Mutex::default(),
            selections: Mutex::default(),
            prompts: Mutex::default(),
            actions: Mutex::default(),
            listing: Mutex::default(),
        };
        host.snapshot();
        (host, sent, typed)
    }

    fn press() -> Key {
        Key {
            name: "key_a".into(),
            mods: String::new(),
            consumed_mods: "",
            text: "a".into(),
            unshifted: 97,
            action: KeyAction::Press,
        }
    }

    /// Panes claimed by each `HostCommand::Claim` sent to the core, skipping scrolls.
    fn takes(sent: &flume::Receiver<HostCommand>) -> Vec<Vec<String>> {
        sent.try_iter()
            .filter_map(|c| match c {
                HostCommand::Claim { session, blocks, mode: OwnMode::Take } if session == "session:a" => Some(blocks),
                HostCommand::Terminal { command: Command::Scroll(_), .. } => None,
                _ => panic!("unexpected command"),
            })
            .collect()
    }

    #[test]
    fn claim_outcomes_the_core_queues_for_its_own_ui_never_pile_up() {
        use rex_rune::connection::{BringUpClaim, ClaimOutcome, ClaimResult};
        let (host, _sent, _) = intercepted(None, true);
        {
            let mut m = host.core.model.lock().unwrap();
            for _ in 0..3 {
                m.claim_results.push(ClaimResult { epoch: 1, blocks: vec!["block:1".into()], outcome: ClaimOutcome::Answered });
            }
            let claim = BringUpClaim { epoch: 1, focus_generation: None, session: "session:a".into(), window: None, blocks: Vec::new() };
            m.bring_up_claimed.push(claim);
        }
        host.snapshot();
        let m = host.core.model.lock().unwrap();
        assert!(m.claim_results.is_empty() && m.bring_up_claimed.is_empty());
    }

    fn second_session(host: &Remote) {
        let view = json!({
            "revision": 1, "session_id": "session:b", "label": "b", "active_window_id": "window:2",
            "windows": [{"window_id": "window:2", "focused_block_id": "block:2", "layers": [{
                "layer_id": "layer:2", "kind": "tiled", "bounds": [0.0, 0.0, 1.0, 1.0],
                "layout": {"rect": [0.0, 0.0, 1.0, 1.0], "block_id": "block:2"},
                "blocks": [{"block_id": "block:2", "owner": null}]}]}]
        });
        host.core.model.lock().unwrap().views.insert("session:b".into(), serde_json::from_value(view).unwrap());
    }

    type Switch = (String, Option<u64>, Option<(u16, u16, u16, u16)>);

    fn switches(sent: &flume::Receiver<HostCommand>) -> Vec<Switch> {
        sent.try_iter()
            .filter_map(|c| match c {
                HostCommand::Navigate { session, claim, focus_generation, size, .. } => {
                    assert_eq!(claim, focus_generation.is_some(), "a claim goes with its generation");
                    Some((session, focus_generation, size))
                }
                _ => None,
            })
            .collect()
    }

    fn claimed(sent: &flume::Receiver<HostCommand>) -> Vec<String> {
        sent.try_iter().filter_map(|c| if let HostCommand::Claim { blocks, .. } = c { Some(blocks) } else { None }).flatten().collect()
    }

    fn finished(host: &Remote, id: u64, generation: u64, session: &str, blocks: &[&str]) {
        let mut m = host.core.model.lock().unwrap();
        let (epoch, blocks) = (m.connection_epoch, blocks.iter().map(|b| (*b).to_owned()).collect());
        m.bring_up_claimed.push(BringUpClaim { epoch, focus_generation: Some(generation), session: session.into(), window: None, blocks });
        m.selected = Some(session.into());
        m.navigation_result = Some((id, true));
    }

    #[test]
    fn a_switch_in_front_claims_and_sizes_the_panes_it_opens_once() {
        let (host, sent, _) = intercepted(None, true);
        second_session(&host);
        let grid = PaneGrid { cols: 97, rows: 31, cell: (9, 18) };
        let front = Arrival { front: true, grid: Some(grid) };
        host.set_in_front(true);
        assert_eq!(claimed(&sent), ["block:1"], "the tab on screen, as before");
        let generation = host.claims.lock().unwrap().generation;
        assert!(host.core.model.lock().unwrap().window_focus.matches(generation), "the core sees the same focus");
        host.open("session:b".into(), None, front);
        assert_eq!(switches(&sent), [("session:b".into(), Some(generation), Some((97, 31, 9, 18)))]);
        finished(&host, 1, generation, "session:b", &["block:2"]);
        host.set_in_front(true);
        assert!(claimed(&sent).is_empty(), "no second claim for a pane the switch took, before a snapshot too");
        host.snapshot();
        assert!(claimed(&sent).is_empty() && host.core.model.lock().unwrap().bring_up_claimed.is_empty());
        host.select("session:a".into(), front);
        assert_eq!(switches(&sent), [("session:a".into(), None, None)], "back to a tab taken since coming forward");
        host.core.model.lock().unwrap().selected = Some("session:a".into());
        host.core.model.lock().unwrap().navigation_result = Some((2, true));
        host.set_in_front(false);
        host.set_in_front(true);
        assert_ne!(host.claims.lock().unwrap().generation, generation);
        assert_eq!(claimed(&sent), ["block:1"], "coming forward again takes the tab on screen");
        finished(&host, 2, generation, "session:b", &["block:2"]);
        host.snapshot();
        assert_eq!(claimed(&sent), ["block:2"], "a claim from before the window last came forward counts for nothing");
    }

    #[test]
    fn a_switch_to_another_box_takes_what_it_opens_and_not_the_tab_it_leaves() {
        let (host, sent, _) = intercepted(None, true);
        second_session(&host);
        host.open("session:b".into(), None, Arrival { front: false, grid: None });
        assert_eq!(switches(&sent), [("session:b".into(), None, None)], "an unfocused window claims nothing");
        host.core.model.lock().unwrap().navigation_result = Some((1, true));
        host.open("session:b".into(), None, Arrival { front: true, grid: None });
        let generation = host.claims.lock().unwrap().generation;
        assert!(host.core.model.lock().unwrap().window_focus.matches(generation));
        assert_eq!(switches(&sent), [("session:b".into(), Some(generation), None)], "claimed, unsized without a grid");
        host.set_in_front(true);
        host.snapshot();
        assert!(claimed(&sent).is_empty(), "the tab the switch replaces is left alone while it runs");
        finished(&host, 2, generation, "session:b", &["block:2"]);
        host.snapshot();
        assert!(claimed(&sent).is_empty(), "and nothing is claimed twice once it lands");
        host.open("session:a".into(), None, Arrival { front: true, grid: None });
        host.core.model.lock().unwrap().selected = Some("session:a".into());
        host.snapshot();
        assert!(claimed(&sent).is_empty(), "an answer to an earlier switch does not end the wait");
        host.core.model.lock().unwrap().navigation_result = Some((3, false));
        host.snapshot();
        assert_eq!(claimed(&sent), ["block:1"], "a refused switch ends it too");
    }

    #[test]
    fn a_session_is_chosen_with_a_switch_online_and_kept_for_later_offline() {
        let (host, sent, _) = intercepted(None, true);
        second_session(&host);
        host.select("session:b".into(), Arrival::default());
        assert_eq!(switches(&sent), [("session:b".into(), None, None)]);
        host.core.model.lock().unwrap().connected = false;
        host.select("session:b".into(), Arrival::default());
        assert!(matches!(sent.try_recv(), Ok(HostCommand::Select(s)) if s == "session:b"));
    }

    #[test]
    fn every_sessions_tabs_are_read_only_while_listed() {
        let (host, sent, _) = intercepted(None, true);
        {
            let mut m = host.core.model.lock().unwrap();
            for (id, label) in [("session:a", "a"), ("session:b", "b")] {
                m.sessions.push(serde_json::from_value(json!({"session_id": id, "label": label})).unwrap());
            }
        }
        let asked = || -> Vec<HashSet<String>> {
            sent.try_iter().filter_map(|c| if let HostCommand::PrefetchViews(s) = c { Some(s) } else { None }).collect()
        };
        let tabs = |snapshot: Snapshot| -> Vec<Option<Vec<String>>> {
            snapshot.sessions.into_iter().map(|s| s.tabs.map(|t| t.into_iter().map(|t| t.id).collect())).collect()
        };
        assert_eq!(tabs(host.snapshot()), [None, None], "not listed until asked");
        assert!(asked().is_empty());
        host.list_tabs(true);
        let all: HashSet<String> = ["session:a".to_owned(), "session:b".to_owned()].into();
        assert_eq!(asked(), [all], "every session is asked for at once, without waiting for a snapshot");
        assert_eq!(tabs(host.snapshot()), [Some(vec!["window:1".to_owned()]), None], "a read view lists its tabs");
        host.list_tabs(true);
        host.snapshot();
        assert!(asked().is_empty(), "nothing new to ask for");
        host.list_tabs(false);
        host.list_tabs(false);
        assert_eq!(asked(), [HashSet::new()], "reading stops, once");
        assert_eq!(tabs(host.snapshot()), [None, None]);
    }

    #[test]
    fn typing_takes_a_pane_sized_elsewhere_or_by_nobody_once() {
        for owner in [Some("client:mac"), None] {
            let (host, sent, mut typed) = intercepted(owner, true);
            host.wheel("block:1", 1, 1, -3);
            assert!(takes(&sent).is_empty(), "the wheel takes nothing");
            for _ in 0..100 {
                host.key("block:1", &press());
            }
            host.paste("block:1", "text".into());
            assert_eq!(takes(&sent), [["block:1"]], "once, not on every key");
            let mut methods = Vec::new();
            while let Ok(Outgoing { method, payload, .. }) = typed.try_recv() {
                assert_eq!(payload["session_id"], "session:a");
                assert_eq!(payload["block_id"], "block:1");
                methods.push(method);
            }
            assert_eq!(methods.len(), 104, "three wheel lines, 100 keys and a paste");
            assert!(methods[3..103].iter().all(|m| *m == "client.key"));
            assert!(methods[..3].iter().chain(&methods[103..]).all(|m| *m == "block.event"));
            host.core.model.lock().unwrap().connection_epoch += 1;
            host.key("block:1", &press());
            assert_eq!(takes(&sent), [["block:1"]], "again after a reconnect, even one no snapshot saw");
        }
        let (host, sent, _typed) = intercepted(Some("client:me"), true);
        host.key("block:1", &press());
        assert!(takes(&sent).is_empty(), "already sized here");
    }

    /// Who sizes the fixture's pane, as the server would report it.
    fn owned_by(host: &Remote, owner: Option<&str>) {
        let mut m = host.core.model.lock().unwrap();
        let view = m.views.get_mut("session:a").unwrap();
        view.windows[0].layers[0].blocks[0].owner = owner.map(str::to_owned);
    }

    #[test]
    fn the_tab_on_screen_is_taken_once_each_time_the_window_comes_forward() {
        let (host, sent, _typed) = intercepted(Some("client:mac"), true);
        host.snapshot();
        assert!(takes(&sent).is_empty(), "not while the window is in the background");
        host.set_in_front(true);
        assert_eq!(takes(&sent), [["block:1"]]);
        host.snapshot();
        host.set_in_front(true);
        assert!(takes(&sent).is_empty(), "once while the window keeps focus");
        owned_by(&host, Some("client:mac"));
        host.snapshot();
        assert!(takes(&sent).is_empty(), "a device that takes it back keeps it");
        host.set_in_front(false);
        host.set_in_front(true);
        assert_eq!(takes(&sent), [["block:1"]], "again when the window comes forward");

        owned_by(&host, Some("client:me"));
        host.set_in_front(false);
        host.set_in_front(true);
        assert!(takes(&sent).is_empty(), "nothing to take when it is sized here");
        owned_by(&host, Some("client:mac"));
        host.snapshot();
        assert!(takes(&sent).is_empty(), "seen sized here since the window came forward");

        let (host, sent, _typed) = intercepted(None, true);
        host.core.model.lock().unwrap().connected = false;
        host.set_in_front(true);
        assert!(takes(&sent).is_empty(), "nothing while disconnected");
        let mut m = host.core.model.lock().unwrap();
        (m.connected, m.connection_epoch) = (true, 1);
        drop(m);
        host.snapshot();
        assert_eq!(takes(&sent), [["block:1"]], "taken once connected");
        host.core.model.lock().unwrap().connection_epoch = 2;
        host.snapshot();
        assert_eq!(takes(&sent), [["block:1"]], "and again after a reconnect");
    }

    #[test]
    fn each_terminal_is_told_the_cursor_shape_once_and_again_on_a_new_connection() {
        let (host, sent, _typed) = intercepted(None, true);
        let styles = || -> Vec<rex_rune::terminal::CursorShape> {
            sent.try_iter()
                .filter_map(|c| match c {
                    HostCommand::Terminal { command: Command::CursorStyle(shape), block, .. } if block == "block:1" => Some(shape),
                    _ => None,
                })
                .collect()
        };
        host.snapshot();
        assert!(styles().is_empty(), "Block is every terminal's own");
        host.set_cursor_style(crate::CursorShape::Bar);
        assert_eq!(styles(), [rex_rune::terminal::CursorShape::Bar]);
        host.snapshot();
        assert!(styles().is_empty(), "told once");
        let mut m = host.core.model.lock().unwrap();
        let pane = m.terminals.get_mut("block:1").unwrap();
        pane.model = Arc::new(Mutex::new(rex_rune::connection::Model { connected: true, ..Default::default() }));
        drop(m);
        host.snapshot();
        assert_eq!(styles(), [rex_rune::terminal::CursorShape::Bar], "a reconnected terminal is told again");
        host.set_cursor_style(crate::CursorShape::Block);
        assert_eq!(styles(), [rex_rune::terminal::CursorShape::Block], "back to Block is said too");
    }

    #[test]
    fn looking_at_a_pane_never_resizes_it() {
        for owner in [Some("client:mac"), None] {
            let (host, sent, _typed) = intercepted(owner, true);
            host.resize("block:1", 100, 30, (8, 18));
            assert!(sent.try_recv().is_err());
        }
        let (host, sent, _typed) = intercepted(Some("client:me"), true);
        host.resize("block:1", 100, 30, (8, 18));
        assert!(matches!(
            sent.try_recv().unwrap(),
            HostCommand::Terminal { command: Command::Resize(100, 30, 8, 18), .. }
        ));
    }

    #[test]
    fn a_new_session_is_asked_for_once_with_a_clean_name_or_none() {
        let (remote, sent, _typed) = intercepted(None, true);
        let host = Host(Kind::Rex(Box::new(remote)));
        host.new_session(Some("  deploy\u{7}\u{202e} "));
        host.new_session(Some(" \t "));
        host.new_session(None);
        host.new_session(Some(&"x".repeat(100)));
        let asked: Vec<Option<String>> = sent
            .try_iter()
            .map(|c| match c {
                HostCommand::CreateSession { label, shell: None } => label,
                _ => panic!("unexpected command"),
            })
            .collect();
        let long = format!("{}…", "x".repeat(SESSION_LABEL_MAX));
        assert_eq!(asked, [Some("deploy".to_owned()), None, None, Some(long)]);
    }

    #[test]
    fn new_sessions_tabs_and_splits_start_the_boxs_default_shell() {
        let (remote, sent, _typed) = intercepted(None, true);
        let host = Host(Kind::Rex(Box::new(remote)));
        let started = |sent: &flume::Receiver<HostCommand>| -> Vec<Option<String>> {
            sent.try_iter()
                .map(|c| match c {
                    HostCommand::CreateSession { shell, .. } => shell,
                    HostCommand::NewTerminal { payload, .. } => {
                        payload["layout"]["block"]["options"]["shell"].as_str().map(str::to_owned)
                    }
                    _ => panic!("unexpected command"),
                })
                .collect()
        };
        let all = |host: &Host| {
            host.new_session(None);
            host.new_tab("session:a", Some("block:1"));
            host.split("session:a", "block:1", Split::Right);
        };
        all(&host);
        assert_eq!(started(&sent), [None, None, None], "the server's login shell");
        host.set_shell(Some("/usr/bin/fish".into()));
        all(&host);
        assert_eq!(started(&sent), vec![Some("/usr/bin/fish".to_owned()); 3]);
    }

    #[test]
    fn a_new_session_with_a_folder_starts_there_in_the_declared_colors_and_opens_by_its_id() {
        let (remote, sent, mut typed) = intercepted(None, true);
        let host = Host(Kind::Rex(Box::new(remote)));
        let Kind::Rex(remote) = &host.0 else { unreachable!() };
        host.set_theme(Some(&crate::Colors { background: Some(0x102030), ..Default::default() }));
        assert!(matches!(sent.try_recv(), Ok(HostCommand::Theme(Some(_)))));
        host.set_shell(Some("zsh".into()));
        host.set_folder(Some("/srv/app".into()));
        let ask = |typed: &mut UnboundedReceiver<Outgoing>| {
            let end = Instant::now() + Duration::from_secs(5);
            loop {
                if let Ok(asked) = typed.try_recv() {
                    return asked;
                }
                assert!(Instant::now() < end, "asked where the answer comes back");
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        host.new_session(Some("deploy"));
        let asked = ask(&mut typed);
        let options = &asked.payload["initial_windows"][0]["layout"]["block"]["options"];
        assert_eq!((asked.method, &asked.payload["label"]), ("session.create", &json!("deploy")));
        assert_eq!((&options["cwd"], &options["shell"]), (&json!("/srv/app"), &json!("zsh")));
        assert_eq!(options["theme"]["background"], "#102030", "in the colors every other terminal gets");
        assert!(remote.core.model.lock().unwrap().theme_declared);
        assert!(sent.try_recv().is_err(), "nothing to open before the answer");
        asked.reply.expect("answered").send(Ok(json!({"session_id": "session:new"}))).unwrap();
        let opened = sent.recv_timeout(Duration::from_secs(5));
        assert!(matches!(opened, Ok(HostCommand::Select(id)) if id == "session:new"), "the one it made, not a guess");

        remote.core.model.lock().unwrap().themes_unsupported = true;
        host.new_session(None);
        let asked = ask(&mut typed);
        assert!(asked.payload["initial_windows"][0]["layout"]["block"]["options"]["theme"].is_null(), "refused colors");
        asked.reply.unwrap().send(Err("no room".into())).unwrap();
        remote.input.wake.recv_timeout(Duration::from_secs(5)).expect("woken");
        assert_eq!(host.snapshot().notice.as_deref(), Some("No session was created: no room"));
        assert!(sent.try_recv().is_err(), "nothing opened");
        host.set_folder(None);
        host.new_session(None);
        assert!(matches!(sent.try_recv(), Ok(HostCommand::CreateSession { .. })), "the core's own way without a folder");
    }

    #[test]
    fn only_a_session_whose_last_programs_exited_has_ended() {
        let (remote, _sent, _typed) = intercepted(None, true);
        let empty = |m: &mut HostModel| m.views.get_mut("session:a").unwrap().windows.clear();
        let event = |kind: &str, payload: Value| {
            json!({"type": "session_event", "payload": {"session_id": "session:a", "event": {"type": kind, "payload": payload}}})
        };
        let exited = |creator: &str| {
            let payload = json!({"block_id": "block:1", "creator_name": creator, "name": "child_exited", "payload": {"exit_code": 0}});
            event("block_event", payload)
        };
        remote.input.state.heard(&event("block_closed", json!({"block_id": "block:1"})));
        remote.input.state.heard(&exited("com.example.other"));
        empty(&mut remote.core.model.lock().unwrap());
        let s = remote.snapshot();
        assert!(s.no_tabs && !s.ended, "another device closed it: Undo close may bring it back");

        let (remote, _sent, _typed) = intercepted(None, true);
        empty(&mut remote.core.model.lock().unwrap());
        assert!(!remote.snapshot().ended, "held for Undo close: its program still runs");
        remote.input.state.heard(&exited(rex_rune::connection::activity::TERMINAL));
        assert!(remote.snapshot().ended, "its program exited, whichever connection heard first");
        remote.core.model.lock().unwrap().selected = Some("session:b".into());
        assert!(!remote.snapshot().ended, "another session");
    }

    #[test]
    fn asking_why_a_box_is_down_leaves_what_a_snapshot_hands_over_once() {
        let (remote, _sent, _typed) = intercepted(None, true);
        remote.core.model.lock().unwrap().bells.push(("session:a".into(), "block:1".into()));
        let host = Host(Kind::Rex(Box::new(remote)));
        assert_eq!(host.problem(), None, "connected");
        assert_eq!(host.snapshot().bells, [("session:a".to_owned(), "window:1".to_owned())], "the bell is still there");
        assert!(host.snapshot().bells.is_empty(), "and handed over once");
    }

    #[test]
    fn closes_are_held_for_undo_as_long_as_set_and_final_when_off() {
        let (remote, sent, _typed) = intercepted(None, true);
        remote.core.model.lock().unwrap().connection_epoch = 7;
        let host = Host(Kind::Rex(Box::new(remote)));
        host.close_tab("session:a", "window:1");
        assert!(matches!(sent.try_recv(), Ok(HostCommand::Close { undo_for_secs: Some(60), .. })), "a minute until set");
        host.set_undo_close(300);
        host.close_pane("session:a", "block:1");
        assert!(matches!(sent.try_recv(), Ok(HostCommand::Close { kind: HumanClose::Pane, undo_for_secs: Some(300), .. })));
        host.set_undo_close(0);
        host.close_session("session:a");
        let closed = sent.try_recv();
        assert!(matches!(closed, Ok(HostCommand::Close { kind: HumanClose::Session, undo_for_secs: Some(0), .. })), "for good");
        host.undo_close();
        assert!(matches!(sent.try_recv(), Ok(HostCommand::UndoClose { epoch: 7 })), "only on the connection asked on");
        assert!(!host.can_undo_close(), "the core refuses it until the server says its API revision");
        if let Kind::Rex(h) = &host.0 {
            h.core.model.lock().unwrap().protocol.api_revision = Some(UNDO_CLOSE_MIN_API_REVISION);
        }
        assert!(host.can_undo_close());
        host.end_empty_session("session:b");
        assert!(matches!(sent.try_recv(), Ok(HostCommand::Request { method, .. }) if method == "session.destroy"));
    }

    #[test]
    fn a_tab_moves_to_another_session_only_where_the_server_can_and_on_this_connection() {
        let (remote, sent, _typed) = intercepted(None, true);
        remote.core.model.lock().unwrap().connection_epoch = 4;
        let host = Host(Kind::Rex(Box::new(remote)));
        assert!(!host.can_transfer_tab(), "the core refuses it until the server says its API revision");
        if let Kind::Rex(h) = &host.0 {
            h.core.model.lock().unwrap().protocol.api_revision = Some(TRANSFER_WINDOW_MIN_API_REVISION);
        }
        assert!(host.can_transfer_tab());
        host.transfer_tab("session:a", "window:2", "session:b");
        let Ok(HostCommand::LayoutDrop { epoch: 4, operation: LayoutDrop::TransferWindow(request) }) = sent.try_recv() else {
            panic!("a transfer on this connection");
        };
        assert_eq!(
            (request.session_id.as_str(), request.window_id.as_str(), request.to_session_id.as_str()),
            ("session:a", "window:2", "session:b")
        );
        assert_eq!(request.before_window_id, None, "to the end");
        assert!(!Host::connect(crate::boxes::LOCAL.into(), None, None).can_transfer_tab(), "shells here stay where they are");
    }

    fn pointer(x: u16, y: u16) -> Pointer {
        Pointer { cell: (x, y), position: (f32::from(x) * 8.0, f32::from(y) * 18.0), cell_width: 8.0, height: 360.0 }
    }

    #[test]
    fn searching_stays_on_this_client_with_plain_bounded_text() {
        let (host, sent, mut typed) = intercepted(Some("client:mac"), true);
        host.search("block:1", &format!("a\u{1b}b{}", "c".repeat(2000)));
        host.search_step("block:1", true);
        host.search("block:1", "");
        let commands: Vec<Command> = (sent.try_iter())
            .map(|c| match c {
                HostCommand::Terminal { block, command, .. } => {
                    assert_eq!(block, "block:1");
                    command
                }
                _ => panic!("a search asks the server for nothing"),
            })
            .collect();
        let wanted = format!("ab{}", "c".repeat(998));
        assert!(
            matches!(&commands[..], [Command::Search(t), Command::SearchStep(true), Command::Search(e)] if *t == wanted && e.is_empty())
        );
        assert!(typed.try_recv().is_err());
    }

    #[test]
    fn copy_mode_prompts_and_reconnects_stay_with_the_pane_and_tab_moves_go_to_the_server() {
        let (host, sent, mut typed) = intercepted(Some("client:mac"), true);
        host.copy_mode("block:1", 7, crate::CopyOp::Move(crate::CopyMotion::Down, 0), Some(30));
        host.copy_mode("block:9", 7, crate::CopyOp::End, None);
        host.prompt_step("block:1", true);
        host.focus_side("session:a", "block:1", Side::Up);
        host.move_tab("session:a", "window:2", Some("window:1"));
        host.move_tab("session:a", "window:1", None);
        let sent: Vec<HostCommand> = sent.try_iter().collect();
        assert!(matches!(&sent[0], HostCommand::Terminal { block, command: Command::CopyMode(i), .. }
            if block == "block:1" && i.epoch == 7 && i.revision == 1 && i.visible_rows == Some(30)
                && i.op == rex_rune::terminal::copy_mode::CopyModeOp::Move {
                    motion: rex_rune::terminal::copy_mode::CopyMotion::Down, count: 1 }));
        assert!(matches!(&sent[1], HostCommand::Terminal { command: Command::PromptStep(true), .. }), "no such pane: nothing");
        let requests: Vec<(String, Value)> = sent[2..]
            .iter()
            .map(|c| match c {
                HostCommand::Request { method, payload } => (method.clone(), payload.clone()),
                _ => panic!("only requests after the pane's own steps"),
            })
            .collect();
        assert_eq!(requests, [
            ("session.focus_direction".into(), json!({"session_id": "session:a", "direction": "up"})),
            (
                "session.move_window".into(),
                json!({"session_id": "session:a", "window_id": "window:2", "before_window_id": "window:1"})
            ),
            ("session.move_window".into(), json!({"session_id": "session:a", "window_id": "window:1"})),
        ]);
        assert!(typed.try_recv().is_err(), "none of it is typing");
        assert_eq!(host.selection("block:1", Select::Press(1), pointer(0, 0)), Some(2), "one count for both");
    }

    #[test]
    fn selecting_stays_on_this_client_and_counts_its_steps() {
        let (host, sent, mut typed) = intercepted(Some("client:mac"), true);
        assert_eq!(host.selection("block:1", Select::Release, pointer(0, 0)), None, "no gesture to end");
        assert_eq!(host.selection("block:1", Select::Press(2), pointer(3, 1)), Some(1));
        assert_eq!(host.selection("block:1", Select::Drag, pointer(9, 2)), Some(2));
        assert_eq!(host.selection("block:1", Select::Release, pointer(40, 9)), Some(3));
        assert_eq!(host.selection("block:1", Select::Release, pointer(0, 0)), None, "it has ended");
        assert_eq!(host.selection("block:1", Select::All, pointer(0, 0)), Some(4));
        assert_eq!(host.selection("block:9", Select::Press(1), pointer(0, 0)), None, "no such pane");
        let steps: Vec<_> = sent
            .try_iter()
            .map(|c| match c {
                HostCommand::Terminal { block, command: Command::Selection(i), .. } => {
                    assert_eq!(block, "block:1");
                    (i.revision, i.at)
                }
                _ => panic!("a selection asks the server for nothing"),
            })
            .collect();
        // A release ends where the drag last was, not where the pointer let go.
        assert_eq!(steps, [(1, (3, 1)), (2, (9, 2)), (3, (9, 2)), (4, (0, 0))]);
        assert!(typed.try_recv().is_err());
    }

    #[test]
    fn of_mouse_reports_only_a_press_takes_the_pane() {
        let (host, sent, mut typed) = intercepted(Some("client:mac"), true);
        host.mouse("block:1", Mouse::Press(Button::Left), (2, 3), "ctrl");
        host.mouse("block:1", Mouse::Drag(Button::Left), (4, 3), "");
        host.mouse("block:1", Mouse::Release(Button::Left), (4, 3), "");
        let mut actions = Vec::new();
        while let Ok(Outgoing { method, payload, .. }) = typed.try_recv() {
            assert_eq!(method, "block.event");
            assert_eq!(payload["event"]["type"], "mouse");
            actions.push(payload["event"]["payload"]["action"].as_str().unwrap().to_owned());
        }
        assert_eq!(actions, ["press", "motion", "release"]);
        assert_eq!(takes(&sent), [["block:1"]]);

        let (host, sent, _typed) = intercepted(None, true);
        host.mouse("block:1", Mouse::Drag(Button::Left), (4, 3), "");
        assert!(sent.try_recv().is_err(), "motion asks for nothing");
        host.mouse("block:1", Mouse::Press(Button::Left), (4, 3), "");
        assert_eq!(takes(&sent), [["block:1"]], "a press takes it");
    }

    #[test]
    fn files_go_to_a_live_pane_of_the_session_on_screen() {
        let (host, sent, _typed) = intercepted(None, false);
        assert!(!host.upload("block:1", vec!["/tmp/a.png".into()]), "not live");
        assert!(sent.try_recv().is_err());
        let (host, sent, _typed) = intercepted(None, true);
        assert!(host.upload("block:1", vec!["/tmp/a.png".into(), "/tmp/b c.txt".into()]));
        let HostCommand::Upload { session, block, files } = sent.try_recv().unwrap() else { panic!("an upload") };
        let names: Vec<_> = files.iter().map(|f| f.name.as_str()).collect();
        assert_eq!((session.as_str(), block.as_str(), names), ("session:a", "block:1", vec!["a.png", "b c.txt"]));
        assert!(sent.try_recv().is_err(), "it takes no size");
        assert!(host.upload_bytes("block:1", "clipboard.png", b"\x89PNG".to_vec()));
        let HostCommand::Upload { files, .. } = sent.try_recv().unwrap() else { panic!("an upload") };
        assert_eq!((files.len(), files[0].name.as_str(), files[0].size().unwrap()), (1, "clipboard.png", 4));
    }

    #[test]
    fn this_computers_server_types_dropped_paths_instead_of_uploading_copies() {
        let (mut host, sent, mut typed) = intercepted(Some("client:me"), true);
        host.here = true;
        assert!(host.upload("block:1", vec!["/tmp/a.png".into(), "/tmp/My Shot.png".into(), "/tmp/dir".into()]));
        let pasted = std::iter::from_fn(|| typed.try_recv().ok()).find(|o| o.method == "block.event");
        let text = pasted.map(|o| o.payload["event"]["payload"]["text"].clone());
        assert_eq!(text, Some(json!("/tmp/a.png '/tmp/My Shot.png' /tmp/dir")), "folders too, quoted as a shell reads them");
        assert!(!std::iter::from_fn(|| sent.try_recv().ok()).any(|c| matches!(c, HostCommand::Upload { .. })), "no copy");
        let (mut host, sent, _typed) = intercepted(Some("client:me"), true);
        host.here = true;
        assert!(host.upload("block:1", vec!["/tmp/line\nbreak".into()]));
        assert!(matches!(sent.try_recv().unwrap(), HostCommand::Upload { .. }), "a name it cannot type still uploads");
        let (mut host, _sent, _typed) = intercepted(None, false);
        host.here = true;
        assert!(!host.upload("block:1", vec!["/tmp/a.png".into()]), "not live");
    }

    #[test]
    fn clearing_reaches_only_a_live_pane() {
        let (host, sent, _typed) = intercepted(None, false);
        host.clear("block:1");
        host.mouse("block:1", Mouse::Press(Button::Left), (0, 0), "");
        assert!(sent.try_recv().is_err());
        let (host, sent, _typed) = intercepted(Some("client:mac"), true);
        host.clear("block:1");
        assert!(matches!(sent.try_recv().unwrap(), HostCommand::Terminal { command: Command::Clear, .. }));
    }

    #[test]
    fn input_to_a_dead_pane_is_dropped_not_queued() {
        for owner in [Some("client:me"), Some("client:mac"), None] {
            let (host, sent, mut typed) = intercepted(owner, false);
            host.key("block:1", &press());
            host.paste("block:1", "rm -rf x".into());
            assert!(sent.try_recv().is_err() && typed.try_recv().is_err());
        }
        let (mut host, sent, _) = intercepted(None, true);
        let (down, mut typed) = Input::intercepted(false);
        host.input = down;
        host.key("block:1", &press());
        assert!(sent.try_recv().is_err() && typed.try_recv().is_err());
        assert!(!host.snapshot().panes[0].live(), "and the pane says so");
    }

    #[test]
    fn a_programs_copy_reaches_the_screen_once_and_only_from_the_pane_in_use() {
        let (host, _, _) = intercepted(Some("client:me"), true);
        let offer = |block: &str, visible: bool| {
            let mut m = host.core.model.lock().unwrap();
            m.visible = visible;
            m.clipboard = Some(clipboard::ClipboardCopy {
                session: "session:a".into(),
                block: block.into(),
                text: "copied".into(),
            });
        };
        offer("block:1", true);
        assert_eq!(host.snapshot().copied.as_deref(), Some("copied"));
        assert_eq!(host.snapshot().copied, None, "once");
        offer("block:1", true);
        host.move_session("session:a", 0);
        assert_eq!(host.snapshot().copied.as_deref(), Some("copied"), "reordering sessions leaves it for the screen");
        offer("block:2", true);
        assert_eq!(host.snapshot().copied, None, "not from a pane without focus");
        offer("block:1", false);
        assert_eq!(host.snapshot().copied, None, "not from a box out of sight");
    }
}
