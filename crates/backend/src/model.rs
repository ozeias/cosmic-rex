//! What a frontend draws: plain data derived from the core's model.
use crate::Frame;
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use rex_rune::{
    connection::{
        DEFAULT_TAB_LABEL, HostModel, TRANSFER_WINDOW_MIN_API_REVISION, UNDO_CLOSE_MIN_API_REVISION,
        activity::{BlockedKind, DesktopNotice, ProgramState, StatusRecord, TERMINAL, TerminalProgress},
    },
    layout,
};

/// In order of urgency.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum AgentState {
    #[default]
    Idle,
    Working,
    Done,
    Error,
    Blocked,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaitingFor {
    Permission,
    Question,
    Auth,
}

/// A program's own report about itself (OSC 7501). The text is untrusted terminal output: it is
/// already stripped and bounded, and must still only be shown as plain text.
#[derive(Clone, Debug, PartialEq)]
pub struct Agent {
    pub session: String,
    pub window: String,
    pub block: String,
    pub state: AgentState,
    pub waiting_for: Option<WaitingFor>,
    pub app: String,
    pub message: Option<String>,
    /// Session and tab, so a program cannot pose as one in another terminal.
    pub place: String,
    /// When it entered this state, as far as this client can tell.
    pub since: Option<Instant>,
    /// Percent, if it says.
    pub progress: Option<u8>,
    /// Reported while this client was connected; otherwise read back on connecting, and
    /// possibly older than it looks.
    pub live: bool,
    pub program: Program,
}

/// Running program metadata for icon matching: deciding status report app or foreground process,
/// plus executable and script path (untrusted plain text).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Program {
    pub name: Option<String>,
    pub executable: Option<String>,
    pub script: Option<String>,
}

impl Program {
    /// Read a pane's program metadata (matching rex-rune's `PaneProgram::of`).
    fn of(m: &HostModel, block: &str) -> Self {
        Self {
            name: program_name(m, block, 64),
            executable: m.executables.get(block).map(|e| plain(e, 256)),
            script: m.scripts.get(block).map(|s| plain(s, 256)),
        }
    }
}

impl Agent {
    /// Most urgent state first, then the longest wait; an unknown wait goes last.
    pub fn by_urgency(a: &Self, b: &Self) -> std::cmp::Ordering {
        let wait = |a: &Self| (a.since.is_none(), a.since);
        b.state
            .cmp(&a.state)
            .then_with(|| wait(a).cmp(&wait(b)))
            .then_with(|| a.place.cmp(&b.place))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Session {
    pub id: String,
    pub label: String,
    pub state: AgentState,
    /// What its focused pane is running, when no program has reported a status. Plain text.
    pub about: String,
    /// Program running in the focused pane of this client's active tab for this session.
    pub program: Program,
    /// Cached tabs while [`crate::Host::list_tabs`] is active, or `None` until fetched.
    pub tabs: Option<Vec<Tab>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tab {
    pub id: String,
    pub label: String,
    /// Programs running in this tab's panes, focused pane first.
    pub programs: Vec<Program>,
}

/// Sanitized program notification (OSC 9 or 777) resolved to its tab.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProgramNotice {
    pub session: String,
    pub window: Option<String>,
    pub tab: Option<String>,
    pub session_label: String,
    pub title: String,
    pub body: String,
}

/// Terminal progress state from OSC 9/4 or a working program's reported percentage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    Working(Option<u8>),
    Paused(Option<u8>),
    Failed(Option<u8>),
}

/// Folded program state for one tab (Blocked > Error > Working > Done > Idle). All text is sanitized.
#[derive(Clone, Debug, PartialEq)]
pub struct TabActivity {
    pub session: String,
    pub window: String,
    pub tab: String,
    pub session_label: String,
    pub state: AgentState,
    pub waiting_for: Option<WaitingFor>,
    pub message: Option<String>,
    /// Reporting program name, or the focused pane's foreground program.
    pub program: Option<String>,
    /// True if the deciding report arrived live rather than on connect.
    pub live: bool,
    /// True when a program in the tab actively reports status (so Idle is explicit, not silence).
    pub reporting: bool,
    pub progress: Option<Progress>,
    /// Earliest timestamp among reports in this state, or `None` if any report lacks an age.
    pub since: Option<Instant>,
    /// Focused pane's program for the tab icon.
    pub icon: Program,
}

/// Whose size a pane has. Everyone viewing it sees that size.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Size {
    /// This client's.
    Here,
    /// Owned by another client until this window focuses or sends input.
    Elsewhere,
    #[default]
    Unclaimed,
}

/// Connection state of a pane's terminal view.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PaneLink {
    /// Connected, with input and output flowing.
    Live,
    /// Connecting, no frame received yet.
    #[default]
    Loading,
    /// Disconnected after receiving a frame. Last screen is shown and input is dropped.
    Paused,
    /// Non-terminal block that this client cannot render.
    NotTerminal,
}

#[derive(Clone)]
pub struct PaneView {
    pub block: String,
    /// x, y, width, height as fractions of the window.
    pub rect: [f64; 4],
    pub frame: Option<Frame>,
    pub focused: bool,
    pub title: String,
    pub size: Size,
    pub link: PaneLink,
    pub state: AgentState,
    /// Typed but not yet echoed, to draw from the cursor on. Local echo; may be wrong.
    pub guess: String,
    /// It fills the tab while the tab's other panes wait behind it.
    pub zoomed: bool,
    /// Highest copy-mode epoch ended by the backend (for example on screen switch or reconnect).
    pub copy_ended: u64,
    pub program: Program,
}

impl PaneLink {
    pub(crate) fn down(seen: bool) -> Self {
        if seen { Self::Paused } else { Self::Loading }
    }
}

impl PaneView {
    /// Output and input are both flowing. A frame without this is only the last one seen.
    pub fn live(&self) -> bool {
        self.link == PaneLink::Live
    }
}

#[derive(Clone, Default)]
pub struct Snapshot {
    pub connected: bool,
    /// Panes in the tab on screen, shown or hidden behind a zoomed one.
    pub tab_panes: usize,
    pub status: String,
    /// Why an `ssh://` box isn't connected, when the core could tell.
    pub problem: Option<crate::Problem>,
    pub notice: Option<String>,
    pub sessions: Vec<Session>,
    pub session: Option<String>,
    pub tabs: Vec<Tab>,
    /// Active session is loaded with no tabs (its last tab closed and the session was kept).
    pub no_tabs: bool,
    /// Active session has no tabs because its last programs exited, not because a client closed them.
    pub ended: bool,
    /// Whether this client has declared terminal colors to the server (which persists them per pane).
    pub theme_declared: bool,
    pub tab: Option<String>,
    pub panes: Vec<PaneView>,
    /// Most urgent first.
    pub agents: Vec<Agent>,
    /// Folded activity per tab across sessions with known layouts.
    pub activity: Vec<TabActivity>,
    /// Incremented when the core clears activity on reconnect so diffing resets.
    pub activity_epoch: u64,
    /// Bells rung since the last snapshot as (session, window), drained once.
    pub bells: Vec<(String, String)>,
    /// Program notifications since the last snapshot, drained once.
    pub notices: Vec<ProgramNotice>,
    /// Actions offered by the server's Rex config and block kinds.
    pub actions: std::sync::Arc<Vec<crate::ServerAction>>,
    /// Active prompt requested by a server action.
    pub prompt: Option<crate::Asked>,
    /// Client actions queued since the last snapshot, drained once.
    pub queued: Vec<crate::Queued>,
    /// Server metadata from `server.version` and `server.status` (None for local shells and demo).
    pub server: Option<ServerView>,
    /// Copy-mode yanks produced since the last snapshot, drained once.
    pub yanks: Vec<crate::Yank>,
    /// Text copied by the focused pane's program (OSC 52 or server-side selection), drained once.
    /// Never log this value, as it may contain secrets.
    pub copied: Option<String>,
}

/// Sanitized metadata reported by a Rex server. Fields may be None on older servers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerView {
    pub version: Option<String>,
    /// Supported API revision range `(min, max)`.
    pub revisions: Option<(u32, u32)>,
    /// Negotiated API revision for this connection.
    pub api: Option<u32>,
    /// Server start time in Unix seconds.
    pub started: Option<u64>,
    pub sessions: Option<u64>,
    pub address: Option<String>,
    /// Built-in Tailscale state (e.g. `disabled`, `running`, `needs_login`).
    pub tailscale: Option<String>,
    pub tailnet_name: Option<String>,
}

/// Whether the server's minimum API revision is supported by this client.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Compatibility {
    Full,
    /// Server requires at least this API revision.
    Newer(u32),
}

impl ServerView {
    fn new(m: &HostModel) -> Option<Self> {
        let info = &m.server_info;
        let process = info.process.reported();
        let view = Self {
            version: text(info.build.reported().and_then(|b| b.rex_version.as_deref()), 40),
            revisions: info.api_revisions,
            api: m.protocol.api_revision.filter(|_| m.connected),
            started: process.and_then(|p| started(p.started_at.as_deref()?, SystemTime::now())),
            sessions: process.and_then(|p| p.session_count),
            address: process.and_then(|p| text(p.listeners.first().map(|l| l.endpoint.as_str()), 300)),
            tailscale: process.and_then(|p| text(p.tailscale.as_ref().map(|t| t.state.as_str()), 40)),
            tailnet_name: process.and_then(|p| text(p.tailscale.as_ref()?.dns_name.as_deref(), 200)),
        };
        (view != Self::default()).then_some(view)
    }

    pub fn compatibility(&self) -> Option<Compatibility> {
        let (min, _) = self.revisions?;
        Some(if min > rex_rune::transport::API_REVISION { Compatibility::Newer(min) } else { Compatibility::Full })
    }
}

/// When a server says it started, in Unix seconds, read as the core reads report times: RFC 3339,
/// a minute ahead of `wall` counting as now, and nothing over a year old.
fn started(at: &str, wall: SystemTime) -> Option<u64> {
    let since = wall.checked_sub(rex_rune::connection::activity::time::reported_elapsed(at, wall)?)?;
    Some(since.duration_since(UNIX_EPOCH).ok()?.as_secs())
}

impl Snapshot {
    /// Whether the connected Rex server can bring back a close.
    pub fn can_undo_close(&self) -> bool {
        self.api_at_least(UNDO_CLOSE_MIN_API_REVISION)
    }
    /// Whether the connected Rex server can move a tab to another session (API 22+).
    pub fn can_transfer_tab(&self) -> bool {
        self.api_at_least(TRANSFER_WINDOW_MIN_API_REVISION)
    }
    fn api_at_least(&self, min: u32) -> bool {
        self.server.as_ref().and_then(|s| s.api).is_some_and(|api| api >= min)
    }
    pub fn focused(&self) -> Option<&str> {
        self.panes.iter().find(|p| p.focused).map(|p| p.block.as_str())
    }
    pub fn waiting(&self) -> usize {
        self.agents.iter().filter(|a| a.state == AgentState::Blocked).count()
    }

    pub(crate) fn new(m: &HostModel) -> Self {
        let agents = agents(m);
        let sessions = m
            .sessions
            .iter()
            .map(|s| {
                // Use this client's active tab for the session so another device's switch does not move it.
                let focused = m.window_of(&s.session_id).and_then(focused_block);
                Session {
                    id: s.session_id.clone(),
                    label: plain(&s.label, 60),
                    state: agents
                        .iter()
                        .filter(|a| a.session == s.session_id)
                        .map(|a| a.state)
                        .max()
                        .unwrap_or_default(),
                    about: focused.map_or_else(String::new, |b| pane_title(m, b)),
                    program: focused.and_then(|b| b.block_id.as_deref()).map_or_else(Program::default, |b| Program::of(m, b)),
                    tabs: None,
                }
            })
            .collect();
        let window = m.window();
        let focused = window.and_then(|w| w.focused_block_id.as_deref());
        let panes = window.map_or_else(Vec::new, |w| layout::placements(w, None).0);
        Self {
            connected: m.connected,
            tab_panes: window.map_or(0, |w| w.layers.iter().flat_map(|l| &l.blocks).count()),
            status: plain(&m.status, 300),
            problem: None,
            notice: m.notice.as_deref().map(|n| plain(n, 300)),
            sessions,
            session: m.selected.clone(),
            tabs: m.view().map_or_else(Vec::new, |v| tabs(m, v)),
            no_tabs: m.view().is_some_and(|v| v.windows.is_empty()),
            ended: false,
            theme_declared: m.theme_declared,
            tab: window.and_then(|w| w.window_id.clone()),
            panes: panes
                .into_iter()
                .map(|p| {
                    let (frame, link, copy_ended) = match m.terminals.get(&p.block) {
                        Some(c) => {
                            let t = c.model.lock().expect("terminal model");
                            let link = if m.connected && t.connected && t.control_connected {
                                PaneLink::Live
                            } else {
                                PaneLink::down(t.frame.is_some())
                            };
                            (t.frame.clone().map(Frame), link, t.copy_ended_epoch)
                        }
                        None if layer_block(window, &p.block).and_then(|b| b.creator_name.as_deref()) == Some(TERMINAL) => {
                            (None, PaneLink::Loading, 0)
                        }
                        None => (None, PaneLink::NotTerminal, 0),
                    };
                    PaneView {
                        focused: focused == Some(p.block.as_str()),
                        title: layer_block(window, &p.block).map_or_else(|| UNNAMED.to_owned(), |b| pane_title(m, b)),
                        size: size(m, m.selected.as_deref().unwrap_or_default(), &p.block),
                        state: agents
                            .iter()
                            .find(|a| a.block == p.block)
                            .map(|a| a.state)
                            .unwrap_or_default(),
                        link,
                        guess: String::new(),
                        zoomed: window.is_some_and(|w| layout::is_zoomed(w, &p.block)),
                        program: Program::of(m, &p.block),
                        block: p.block,
                        rect: p.rect,
                        frame,
                        copy_ended,
                    }
                })
                .collect(),
            agents,
            activity: activity(m),
            activity_epoch: m.activity_epoch,
            bells: Vec::new(),
            notices: Vec::new(),
            actions: Default::default(),
            prompt: None,
            queued: Vec::new(),
            server: ServerView::new(m),
            yanks: Vec::new(),
            copied: None,
        }
    }
}

fn window_of<'a>(m: &'a HostModel, session: &str, block: &str) -> Option<&'a rexrs::api::session::Window> {
    m.views.get(session)?.windows.iter().find(|w| w.layers.iter().flat_map(|l| &l.blocks).any(|b| b.block_id.as_deref() == Some(block)))
}

fn session_label(m: &HostModel, session: &str) -> String {
    let label = m.sessions.iter().find(|s| s.session_id == session).map(|s| s.label.as_str());
    plain(label.or_else(|| m.views.get(session)?.label.as_deref()).unwrap_or_default(), 40)
}

/// Map rung bells to (session, window), dropping panes without a known tab.
pub(crate) fn bells(m: &HostModel, rung: Vec<(String, String)>) -> Vec<(String, String)> {
    rung.into_iter()
        .filter_map(|(session, block)| {
            let window = window_of(m, &session, &block)?.window_id.clone()?;
            Some((session, window))
        })
        .collect()
}

pub(crate) fn notices(m: &HostModel, asked: Vec<DesktopNotice>) -> Vec<ProgramNotice> {
    asked
        .into_iter()
        .map(|n| {
            let window = window_of(m, &n.session, &n.block);
            ProgramNotice {
                window: window.and_then(|w| w.window_id.clone()),
                tab: window.map(|w| tab_label(m, w)),
                session_label: session_label(m, &n.session),
                title: plain(&n.title, 80).trim().to_owned(),
                body: plain(&n.body, 300).trim().to_owned(),
                session: n.session,
            }
        })
        .collect()
}

/// Pick the highest-priority status record (state, then presence of progress, then latest start).
fn deciding<'a>(records: impl Iterator<Item = &'a StatusRecord>) -> Option<&'a StatusRecord> {
    records.max_by(|a, b| {
        (a.state, a.progress.is_some()).cmp(&(b.state, b.progress.is_some())).then_with(|| match (a.age, b.age) {
            (Some(a), Some(b)) => a.cmp_start(b),
            (a, b) => a.is_some().cmp(&b.is_some()),
        })
    })
}

fn activity(m: &HostModel) -> Vec<TabActivity> {
    let mut all = Vec::new();
    for (session, view) in &m.views {
        let session_label = session_label(m, session);
        for w in &view.windows {
            let Some(window) = &w.window_id else { continue };
            let blocks = || w.layers.iter().flat_map(|l| &l.blocks).filter_map(|b| b.block_id.as_deref());
            let records = || blocks().filter_map(|b| m.activity.get(b)).flat_map(|r| r.values());
            let top = deciding(records());
            let age = top.and_then(|top| {
                let ages = records().filter(|r| r.state == top.state).map(|r| r.age);
                ages.collect::<Option<Vec<_>>>()?.into_iter().min_by(|a, b| a.cmp_start(*b))
            });
            let focused = focused_block(w).and_then(|b| b.block_id.as_deref());
            let program = top.and_then(|r| text(r.app.as_deref(), 32)).or_else(|| text(m.programs.get(focused?).map(String::as_str), 32));
            // Prefer explicit terminal progress over status-record percentages.
            let clamp = |n: Option<u8>| n.map(|n| n.min(100));
            let progress = match blocks().filter_map(|b| m.progress.get(b).copied()).max_by_key(|p| p.rank()) {
                Some(TerminalProgress::Set(n)) => Some(Progress::Working(clamp(n))),
                Some(TerminalProgress::Indeterminate) => Some(Progress::Working(None)),
                Some(TerminalProgress::Paused(n)) => Some(Progress::Paused(clamp(n))),
                Some(TerminalProgress::Error(n)) => Some(Progress::Failed(clamp(n))),
                None => top.filter(|r| r.state == ProgramState::Working).and_then(|r| r.progress).map(|n| Progress::Working(clamp(Some(n)))),
            };
            all.push(TabActivity {
                session: session.clone(),
                window: window.clone(),
                tab: tab_label(m, w),
                session_label: session_label.clone(),
                state: top.map_or(AgentState::Idle, |r| state(r.state)),
                waiting_for: top.and_then(|r| r.kind).map(waiting_for),
                message: top.and_then(|r| text(r.msg.as_deref(), 200).or_else(|| text(r.title.as_deref(), 200))),
                program,
                live: top.is_some_and(|r| r.live),
                reporting: top.is_some(),
                progress,
                since: age.and_then(|a| a.observed.checked_sub(a.initial)),
                icon: focused.map(|b| Program::of(m, b)).unwrap_or_default(),
            });
        }
    }
    // Preserve server order: sessions as listed, tabs as laid out (stable sort keeps each view's tab order).
    let listed: std::collections::HashMap<&str, usize> = m.sessions.iter().enumerate().map(|(i, s)| (s.session_id.as_str(), i)).collect();
    let order = |s: &str| listed.get(s).copied().unwrap_or(usize::MAX);
    all.sort_by(|a, b| order(&a.session).cmp(&order(&b.session)).then_with(|| a.session.cmp(&b.session)));
    all
}

impl Snapshot {
    /// Give each session the tabs the core has read for it.
    pub(crate) fn list_tabs(&mut self, m: &HostModel) {
        for s in &mut self.sessions {
            // The open session's are read already, from the same view.
            s.tabs = match m.views.get(&s.id) {
                Some(_) if m.selected.as_ref() == Some(&s.id) => Some(self.tabs.clone()),
                Some(v) => Some(tabs(m, v)),
                None => None,
            };
        }
    }
}

fn tabs(m: &HostModel, v: &rexrs::api::session::ViewResponse) -> Vec<Tab> {
    let tab = |w: &rexrs::api::session::Window| {
        Some(Tab { id: w.window_id.clone()?, label: tab_label(m, w), programs: programs(m, w) })
    };
    v.windows.iter().filter_map(tab).collect()
}

/// A tab's pane programs, focused pane first (matching rex-rune's `tab_programs`).
fn programs(m: &HostModel, w: &rexrs::api::session::Window) -> Vec<Program> {
    let focused = focused_block(w).and_then(|b| b.block_id.as_deref());
    let rest = w.layers.iter().flat_map(|l| &l.blocks).filter_map(|b| b.block_id.as_deref()).filter(|b| Some(*b) != focused);
    focused.into_iter().chain(rest).map(|b| Program::of(m, b)).collect()
}

/// Display name for a pane: its terminal title while the server label is still the default
/// flavor name (such as `shell`), otherwise the server label. Matches rex-rune's `pane_name`.
fn pane_title(m: &HostModel, block: &rexrs::api::session::LayerBlock) -> String {
    let label = block.label.as_deref().filter(|l| !l.is_empty());
    let flavor = block.flavor.as_deref().and_then(|f| f.rsplit('.').next());
    let default = block.creator_name.as_deref() == Some(TERMINAL) && label.is_none_or(|l| flavor == Some(l));
    // Each source is cleaned before it is chosen, so an invisible title falls through to the next.
    let title = default.then(|| text(m.title(block.block_id.as_deref()?), 60)).flatten();
    title.or_else(|| text(label, 60)).unwrap_or_else(|| UNNAMED.to_owned())
}

fn layer_block<'a>(
    window: Option<&'a rexrs::api::session::Window>,
    block: &str,
) -> Option<&'a rexrs::api::session::LayerBlock> {
    window?.layers.iter().flat_map(|l| &l.blocks).find(|b| b.block_id.as_deref() == Some(block))
}

pub(crate) fn size(m: &HostModel, session: &str, block: &str) -> Size {
    let mut blocks = m.views.get(session).into_iter().flat_map(|v| &v.windows).flat_map(|w| &w.layers).flat_map(|l| &l.blocks);
    match blocks.find(|b| b.block_id.as_deref() == Some(block)).and_then(|b| b.owner.as_deref()) {
        None | Some("") => Size::Unclaimed,
        Some(id) if id == m.client_id => Size::Here,
        Some(_) => Size::Elsewhere,
    }
}

fn state(s: ProgramState) -> AgentState {
    match s {
        ProgramState::Idle => AgentState::Idle,
        ProgramState::Working => AgentState::Working,
        ProgramState::Done => AgentState::Done,
        ProgramState::Error => AgentState::Error,
        ProgramState::Blocked => AgentState::Blocked,
    }
}

const fn waiting_for(kind: BlockedKind) -> WaitingFor {
    match kind {
        BlockedKind::Permission => WaitingFor::Permission,
        BlockedKind::Question => WaitingFor::Question,
        BlockedKind::Auth => WaitingFor::Auth,
    }
}

const UNNAMED: &str = "Terminal";

/// Returns true if the tab still has a default label (empty, "Shell", or "Window <last-8-of-id>"),
/// matching rex-rune's `default_title`.
fn default_tab_label(w: &rexrs::api::session::Window) -> bool {
    let label = w.label.as_deref().filter(|l| !l.is_empty());
    let generated = label.and_then(|l| l.strip_prefix("Window ")).is_some_and(|suffix| {
        suffix.len() == 8 && w.window_id.as_deref().is_some_and(|id| id.ends_with(suffix))
    });
    generated || label.is_none_or(|l| l == DEFAULT_TAB_LABEL)
}

fn focused_block(w: &rexrs::api::session::Window) -> Option<&rexrs::api::session::LayerBlock> {
    let mut blocks = w.layers.iter().flat_map(|l| &l.blocks);
    let focused = w.focused_block_id.as_deref();
    blocks.clone().find(|b| b.block_id.is_some() && b.block_id.as_deref() == focused).or_else(|| blocks.next())
}

/// The app its deciding status record names, else its foreground program, each cleaned to `max`
/// before it is picked.
fn program_name(m: &HostModel, block: &str, max: usize) -> Option<String> {
    let named = m.activity.get(block).and_then(|records| deciding(records.values())).and_then(|r| r.app.as_deref());
    text(named, max).or_else(|| text(m.programs.get(block).map(String::as_str), max))
}

/// Tab label. An unnamed tab shows its focused pane's terminal title, else what that pane runs, else "Shell":
/// the server's "Window xxxxxxxx" is an id, and the core reads titles only for the session on screen.
fn tab_label(m: &HostModel, w: &rexrs::api::session::Window) -> String {
    let label = w.label.as_deref().filter(|_| !default_tab_label(w));
    let block = || focused_block(w).and_then(|b| b.block_id.as_deref());
    let shown = text(label, 40).or_else(|| block().and_then(|b| text(m.title(b), 40).or_else(|| program_name(m, b, 40))));
    shown.unwrap_or_else(|| DEFAULT_TAB_LABEL.to_owned())
}

fn agents(m: &HostModel) -> Vec<Agent> {
    let mut all = Vec::new();
    for (session, view) in &m.views {
        // The session list follows renames; a cached view can lag behind.
        let label = session_label(m, session);
        for w in &view.windows {
            let Some(window) = &w.window_id else { continue };
            let blocks = w.layers.iter().flat_map(|l| &l.blocks).filter_map(|b| b.block_id.as_ref());
            let reports = blocks.filter_map(|block| Some((block, deciding(m.activity.get(block)?.values())?))).collect::<Vec<_>>();
            if reports.is_empty() {
                continue;
            }
            let place = format!("{label} / {}", tab_label(m, w));
            all.extend(reports.into_iter().map(|(block, r)| agent(r, session, window, block, place.clone(), Program::of(m, block))));
        }
    }
    all.sort_by(Agent::by_urgency);
    all
}

fn agent(r: &StatusRecord, session: &str, window: &str, block: &str, place: String, program: Program) -> Agent {
    Agent {
        session: session.to_owned(),
        window: window.to_owned(),
        block: block.to_owned(),
        state: state(r.state),
        waiting_for: r.kind.map(waiting_for),
        app: text(r.app.as_deref(), 32).unwrap_or_else(|| "program".to_owned()),
        message: text(r.msg.as_deref(), 200).or_else(|| text(r.title.as_deref(), 200)),
        place,
        since: r.age.and_then(|a| a.observed.checked_sub(a.initial)),
        progress: r.progress,
        live: r.live,
        program,
    }
}

/// [`plain`] text without the spaces around it, or `None` when nothing is left.
pub(crate) fn text(value: Option<&str>, max: usize) -> Option<String> {
    let shown = plain(value?.trim(), max);
    let shown = shown.trim();
    (!shown.is_empty()).then(|| shown.to_owned())
}

/// What a person typed, to send on: no control characters, at most `max` of them.
pub(crate) fn typed(value: &str, max: usize) -> String {
    value.chars().filter(|c| !c.is_control()).take(max).collect()
}

/// Terminal text made safe to show in a label: no control, direction or invisible characters,
/// and bounded.
pub fn plain(text: &str, max: usize) -> String {
    let mut out: String = text.chars().filter(|c| !c.is_control() && !hidden(*c)).take(max + 1).collect();
    if out.chars().count() > max {
        out.pop();
        out.push('…');
    }
    out
}

/// Invisible or reordering characters: Unicode format characters (Cf), line/paragraph separators,
/// and blank Hangul fillers.
fn hidden(c: char) -> bool {
    matches!(c,
        '\u{00ad}' | '\u{0600}'..='\u{0605}' | '\u{061c}' | '\u{06dd}' | '\u{070f}'
        | '\u{0890}'..='\u{0891}' | '\u{08e2}' | '\u{115f}'..='\u{1160}' | '\u{180e}'
        | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}'
        | '\u{3164}' | '\u{feff}' | '\u{ffa0}' | '\u{fff9}'..='\u{fffb}'
        | '\u{110bd}' | '\u{110cd}' | '\u{13430}'..='\u{1343f}' | '\u{1bca0}'..='\u{1bca3}'
        | '\u{1d173}'..='\u{1d17a}' | '\u{e0001}' | '\u{e0020}'..='\u{e007f}')
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_sessions_subtitle_follows_this_clients_tab_not_another_devices() {
        let tab = |id: &str, block: &str| {
            json!({"window_id": id, "focused_block_id": block, "layers": [{"layer_id": "l", "kind": "tiled",
                "bounds": [0.0, 0.0, 1.0, 1.0], "layout": {"rect": [0.0, 0.0, 1.0, 1.0], "block_id": block},
                "blocks": [{"block_id": block, "label": block}]}]})
        };
        let view = json!({"revision": 1, "session_id": "s", "label": "s", "active_window_id": "window:theirs",
            "windows": [tab("window:ours", "block:ours"), tab("window:theirs", "block:theirs")]});
        let mut m = HostModel {
            sessions: vec![serde_json::from_value(json!({"session_id": "s", "label": "s"})).unwrap()],
            ..Default::default()
        };
        m.views.insert("s".into(), serde_json::from_value(view).unwrap());
        m.programs.insert("block:ours".into(), "nvim".into());
        m.programs.insert("block:theirs".into(), "htop".into());
        let session = |m: &HostModel| Snapshot::new(m).sessions.remove(0);
        let theirs = session(&m);
        assert_eq!(theirs.about, "block:theirs", "the server's tab until this client has its own");
        assert_eq!(theirs.program.name.as_deref(), Some("htop"));
        let ours = rex_rune::connection::LocalTab { window_id: "window:ours".into(), index: 0, choice_seq: 1 };
        m.local_tabs.insert("s".into(), ours);
        let ours = session(&m);
        assert_eq!((ours.about.as_str(), ours.program.name.as_deref()), ("block:ours", Some("nvim")));
    }

    #[test]
    fn a_panes_program_is_its_report_else_its_process_and_a_tab_lists_its_focused_pane_first() {
        let mut m = model();
        m.programs.insert("block:1".into(), "zsh".into());
        m.programs.insert("block:2".into(), "node".into());
        m.executables.insert("block:2".into(), "/usr/bin/node".into());
        m.scripts.insert("block:2".into(), "/opt/pi-coding-agent/dist/cli.js".into());
        let s = Snapshot::new(&m);
        let names = |programs: &[Program]| programs.iter().map(|p| p.name.clone().unwrap_or_default()).collect::<Vec<_>>();
        assert_eq!(names(&s.tabs[0].programs), ["claude-code", "cargo"], "reports first, the focused pane first");
        let focused = s.panes.iter().find(|p| p.focused).unwrap();
        assert_eq!(focused.program.executable.as_deref(), Some("/usr/bin/node"));
        assert_eq!(focused.program.script.as_deref(), Some("/opt/pi-coding-agent/dist/cli.js"));
        assert_eq!(s.sessions[0].program, focused.program, "a session shows its tab's focused pane");
        assert_eq!(s.sessions[1].program, Program::default(), "a session whose layout is unknown");
        let blocked = s.agents.iter().find(|a| a.block == "block:2").unwrap();
        assert_eq!(blocked.program.name.as_deref(), Some("claude-code"), "its own report");
        m.activity.clear();
        assert_eq!(names(&Snapshot::new(&m).tabs[0].programs), ["node", "zsh"], "else the foreground process");
        m.programs.insert("block:2".into(), "\u{1b}]0;x\u{7}vim".into());
        assert_eq!(Snapshot::new(&m).tabs[0].programs[0].name.as_deref(), Some("]0;xvim"), "plain text only");
    }

    #[test]
    fn server_times_are_read_as_rfc_3339_and_nothing_else() {
        let wall = UNIX_EPOCH + std::time::Duration::from_secs(1_797_027_745 + 3600);
        assert_eq!(started("2026-12-11T22:22:25.508038979Z", wall), Some(1_797_027_745));
        assert_eq!(started("2026-12-11T23:22:25+01:00", wall), Some(1_797_027_745), "an offset is taken off");
        assert_eq!(started("2026-12-11T23:23:25Z", wall), Some(1_797_031_345), "a minute ahead is now");
        for bad in ["", "yesterday", "2026-12-11", "2026-13-01T00:00:00Z", "2026-02-31T00:00:00Z", "2026-12-11T22:22:60Z",
            "2026-12-11T22:22:25", "2026-12-11T22:22:25.Z", "2026-12-11T22:22:25Zjunk", "2026-12-11T24:00:00Z", "２026-12-11T22:22:25Z",
            "2026-12-11T23:24:26Z", "2025-12-01T00:00:00Z"]
        {
            assert_eq!(started(bad, wall), None, "{bad:?}");
        }
    }

    #[test]
    fn a_server_says_what_it_is_cleaned_and_how_it_meets_this_app() {
        use rex_rune::connection::server_info::{Answer, Build, Process, ServerInfo};
        let ours = rex_rune::transport::API_REVISION;
        let mut m = HostModel::default();
        assert_eq!(ServerView::new(&m), None, "nothing said yet");
        m.server_info = ServerInfo {
            api_revisions: Some((0, ours)),
            build: Answer::Reported(Build { rex_version: Some(" 1.0.1\u{202e}\n".into()), ..Default::default() }),
            process: Answer::Reported(Process {
                started_at: Some("2026-12-11T22:22:25.5Z".into()),
                session_count: Some(6),
                listeners: vec![serde_json::from_value(json!({"endpoint": "unix:///run/rex.sock", "transport": "unix"})).unwrap()],
                tailscale: Some(serde_json::from_value(json!({"state": "running", "dns_name": "box.tail1.ts.net", "allow_tailnet_members": false})).unwrap()),
                ..Default::default()
            }),
            tailscale_stale: false,
        };
        assert_eq!(ServerView::new(&m).unwrap().api, None, "no revision is settled while disconnected");
        m.connected = true;
        m.protocol.api_revision = Some(ours);
        let view = ServerView::new(&m).unwrap();
        assert_eq!(view.api, Some(ours));
        assert_eq!(view.version.as_deref(), Some("1.0.1"), "control and bidi characters are dropped");
        assert_eq!(view.sessions, Some(6), "its start time is read by `started`, against the clock");
        assert_eq!(view.address.as_deref(), Some("unix:///run/rex.sock"));
        assert_eq!((view.tailscale.as_deref(), view.tailnet_name.as_deref()), (Some("running"), Some("box.tail1.ts.net")));
        assert_eq!(view.compatibility(), Some(Compatibility::Full));
        let older = ServerView { revisions: Some((0, ours - 6)), ..view.clone() };
        assert_eq!(older.compatibility(), Some(Compatibility::Full), "the core speaks older revisions too");
        let newer = ServerView { revisions: Some((ours + 1, ours + 3)), ..view };
        assert_eq!(newer.compatibility(), Some(Compatibility::Newer(ours + 1)));
        assert_eq!(ServerView::default().compatibility(), None);
    }

    /// Contract with the core: built from server JSON, so a core upgrade that changes parsing,
    /// layout or status handling fails here rather than in a frontend.
    fn model() -> HostModel {
        let block = |id: &str| json!({"block_id": id, "creator_name": "com.superlogical.terminal"});
        let view = json!({
            "revision": 1, "session_id": "session:a", "label": "stale", "active_window_id": "window:1",
            "windows": [{
                "window_id": "window:1", "label": "Shell", "focused_block_id": "block:2",
                "layers": [{
                    "layer_id": "layer:1", "kind": "tiled", "bounds": [0.0, 0.0, 1.0, 1.0],
                    "layout": {"rect": [0.0, 0.0, 1.0, 1.0], "split": {
                        "split_id": "split:1", "direction": "horizontal", "ratio": 0.25,
                        "before": {"rect": [0.0, 0.0, 0.25, 1.0], "block_id": "block:1"},
                        "after": {"rect": [0.25, 0.0, 0.75, 1.0], "block_id": "block:2"}}},
                    "blocks": [block("block:1"), block("block:2")]
                }]
            }]
        });
        let mut m = HostModel {
            connected: true,
            selected: Some("session:a".into()),
            sessions: vec![
                serde_json::from_value(json!({"session_id": "session:a", "label": "work"})).unwrap(),
                serde_json::from_value(json!({"session_id": "session:b", "label": "quiet"})).unwrap(),
            ],
            ..Default::default()
        };
        m.views.insert("session:a".into(), serde_json::from_value(view).unwrap());
        let record = |v| StatusRecord::parse(&v);
        m.activity.entry("block:1".into()).or_default().insert(
            String::new(),
            record(json!({"state": "working", "app": "cargo"})),
        );
        let two = m.activity.entry("block:2".into()).or_default();
        two.insert(String::new(), record(json!({"state": "idle", "app": "claude-code"})));
        two.insert(
            "worker".into(),
            record(json!({"state": "blocked", "kind": "permission", "app": "claude-code",
                          "msg": "Run tests\u{202e}?"})),
        );
        m
    }

    #[test]
    fn snapshot_places_panes_and_marks_focus() {
        let s = Snapshot::new(&model());
        let placed: Vec<_> =
            s.panes.iter().map(|p| (p.block.as_str(), p.rect, p.focused)).collect();
        assert_eq!(
            placed,
            [
                ("block:1", [0.0, 0.0, 0.25, 1.0], false),
                ("block:2", [0.25, 0.0, 0.75, 1.0], true)
            ]
        );
        assert_eq!(s.focused(), Some("block:2"));
        assert_eq!(s.tab_panes, 2);
        assert!(s.panes.iter().all(|p| !p.zoomed));
        assert_eq!(s.tab.as_deref(), Some("window:1"));
    }

    #[test]
    fn agents_sort_by_urgency_and_take_a_blocks_worst_record() {
        let s = Snapshot::new(&model());
        assert_eq!(s.waiting(), 1);
        assert_eq!(s.agents[0].state, AgentState::Blocked);
        assert_eq!(s.agents[0].waiting_for, Some(WaitingFor::Permission));
        assert_eq!(s.agents[0].message.as_deref(), Some("Run tests?"));
        assert_eq!(s.agents[0].place, "work / claude-code", "an unnamed tab shows what its pane runs");
        assert_eq!(s.agents[1].app, "cargo");
        assert_eq!(s.sessions[0].state, AgentState::Blocked);
        assert_eq!(s.sessions[1].state, AgentState::Idle);
    }

    #[test]
    fn a_tab_speaks_with_its_most_pressing_program_as_the_core_folds_it() {
        let mut m = model();
        m.activity_epoch = 3;
        let s = Snapshot::new(&m);
        assert_eq!((s.activity.len(), s.activity_epoch), (1, 3), "only sessions whose layout is known");
        let tab = |m: &HostModel| Snapshot::new(m).activity.into_iter().next().expect("one tab");
        let t = tab(&m);
        assert_eq!((t.session.as_str(), t.window.as_str()), ("session:a", "window:1"));
        assert_eq!((t.tab.as_str(), t.session_label.as_str()), ("claude-code", "work"));
        assert_eq!((t.state, t.waiting_for), (AgentState::Blocked, Some(WaitingFor::Permission)));
        assert_eq!(t.message.as_deref(), Some("Run tests?"), "plain text only");
        assert_eq!(t.program.as_deref(), Some("claude-code"));
        assert!(!t.live, "read back on connecting, not watched");
        assert_eq!(t.progress, None);

        // Working outranks Done here (matching the core).
        let record = |v| StatusRecord::parse(&v);
        let report = |m: &mut HostModel, block: &str, v| {
            m.activity.entry(block.into()).or_default().insert(String::new(), record(v));
        };
        m.activity.clear();
        report(&mut m, "block:1", json!({"state": "done", "app": "make"}));
        report(&mut m, "block:2", json!({"state": "working", "app": "cargo", "progress": 40}));
        let t = tab(&m);
        assert_eq!((t.state, t.program.as_deref()), (AgentState::Working, Some("cargo")));
        assert_eq!(t.progress, Some(Progress::Working(Some(40))), "a working program's own percentage");
        m.progress.insert("block:1".into(), TerminalProgress::Paused(Some(60)));
        assert_eq!(tab(&m).progress, Some(Progress::Paused(Some(60))), "a progress report wins");
        m.progress.insert("block:2".into(), TerminalProgress::Error(None));
        assert_eq!(tab(&m).progress, Some(Progress::Failed(None)), "a failed report outranks a pause");

        m.activity.clear();
        m.progress.clear();
        m.programs.insert("block:2".into(), "htop".into());
        let t = tab(&m);
        assert_eq!((t.state, t.program.as_deref(), t.progress, t.live), (AgentState::Idle, Some("htop"), None, false));
        assert!(!t.reporting, "a program that says nothing is not an idle report");
        report(&mut m, "block:2", json!({"state": "idle", "app": "dzo"}));
        let t = tab(&m);
        assert_eq!((t.state, t.reporting), (AgentState::Idle, true), "a program that says it is idle");
        m.activity.clear();
        let mut watched = record(json!({"state": "blocked"}));
        watched.live = true;
        m.activity.entry("block:1".into()).or_default().insert(String::new(), watched);
        let t = tab(&m);
        assert_eq!((t.state, t.waiting_for, t.live), (AgentState::Blocked, None, true), "reported while connected");
    }

    #[test]
    fn a_tabs_time_is_its_oldest_report_in_that_state_and_tabs_keep_server_order() {
        use rex_rune::connection::activity::time::Age;
        use std::time::Duration;
        let now = Instant::now();
        let aged = |v, minutes: Option<u64>| {
            let mut r = StatusRecord::parse(&v);
            r.age = minutes.map(|m| Age { observed: now, initial: Duration::from_secs(60 * m), reported: false });
            r
        };
        let mut m = model();
        m.activity.clear();
        let report = |m: &mut HostModel, block: &str, r| {
            m.activity.entry(block.into()).or_default().insert(String::new(), r);
        };
        report(&mut m, "block:1", aged(json!({"state": "working"}), Some(30)));
        report(&mut m, "block:2", aged(json!({"state": "working", "app": "claude-code"}), Some(5)));
        let t = Snapshot::new(&m).activity.remove(0);
        let ago = |t: &TabActivity| t.since.map(|s| now.saturating_duration_since(s).as_secs() / 60);
        assert_eq!(ago(&t), Some(30), "the older pane says how long the tab has worked");
        report(&mut m, "block:1", aged(json!({"state": "working"}), None));
        assert_eq!(ago(&Snapshot::new(&m).activity[0]), None, "one pane of unknown age leaves the tab's unknown");
        report(&mut m, "block:1", aged(json!({"state": "done"}), None));
        assert_eq!(ago(&Snapshot::new(&m).activity[0]), Some(5), "a pane in another state does not count");
        assert_eq!(Snapshot::new(&m).activity[0].icon.name.as_deref(), Some("claude-code"), "the focused pane's");

        // Sessions as the server lists them, not by ID.
        let other = m.views["session:a"].clone();
        m.views.insert("session:0".into(), other);
        m.sessions.push(serde_json::from_value(json!({"session_id": "session:0", "label": "later"})).unwrap());
        let order: Vec<_> = Snapshot::new(&m).activity.into_iter().map(|t| t.session).collect();
        assert_eq!(order, ["session:a", "session:0"]);
    }

    #[test]
    fn bells_and_program_notifications_land_on_their_tabs_as_plain_text() {
        let m = model();
        let rung = bells(&m, vec![("session:a".into(), "block:2".into()), ("session:a".into(), "block:9".into())]);
        assert_eq!(rung, [("session:a".to_owned(), "window:1".to_owned())], "a pane in no known tab is dropped");
        let notice = |session: &str, block: &str, title: &str, body: String| DesktopNotice {
            session: session.into(),
            block: block.into(),
            title: title.into(),
            body,
        };
        let asked = notices(&m, vec![
            notice("session:a", "block:1", " Build\u{202e} done ", "all\ngreen".into()),
            notice("session:b", "block:7", "", "x".repeat(400)),
        ]);
        let first = ProgramNotice {
            session: "session:a".into(),
            window: Some("window:1".into()),
            tab: Some("claude-code".into()),
            session_label: "work".into(),
            title: "Build done".into(),
            body: "allgreen".into(),
        };
        assert_eq!(asked[0], first, "control and direction characters are dropped");
        assert_eq!((asked[1].window.as_deref(), asked[1].tab.as_deref(), asked[1].session_label.as_str()), (None, None, "quiet"));
        assert!(asked[1].body.chars().count() == 301 && asked[1].body.ends_with('…'), "300 characters and an ellipsis");
    }

    #[test]
    fn a_tab_shows_its_panes_title_until_someone_names_it() {
        let mut m = model();
        m.titles.insert("block:2".into(), ("TODO list item 1".into(), None));
        let named = |m: &mut HostModel, id: &str, label: Option<&str>| {
            let w = &mut m.views.get_mut("session:a").unwrap().windows[0];
            w.window_id = Some(id.into());
            w.label = label.map(str::to_owned);
            Snapshot::new(m).tabs[0].label.clone()
        };
        let id = "window:01a25165-5229-7190-8991-4afdc559dae3";
        assert_eq!(named(&mut m, id, None), "TODO list item 1");
        assert_eq!(named(&mut m, id, Some("")), "TODO list item 1");
        assert_eq!(named(&mut m, id, Some("Shell")), "TODO list item 1");
        assert_eq!(named(&mut m, id, Some("Window c559dae3")), "TODO list item 1", "the server's default");
        let other = "window:01a265c9-23b6-771b-a051-1a80041ab902";
        assert_eq!(named(&mut m, other, Some("Window c559dae3")), "Window c559dae3", "named after another window");
        assert_eq!(named(&mut m, id, Some("Work")), "Work", "a chosen name");
        m.titles.clear();
        m.activity.clear();
        m.programs.insert("block:2".into(), "htop".into());
        assert_eq!(named(&mut m, id, Some("Window c559dae3")), "htop", "no title: what its pane runs");
        m.titles.insert("block:2".into(), ("\u{200b} \u{202e}".into(), None));
        assert_eq!(named(&mut m, id, None), "htop", "an invisible title is no title");
        assert_eq!(named(&mut m, id, Some(" \u{2066}")), "htop", "nor is an invisible name");
        m.titles.clear();
        assert_eq!(named(&mut m, id, None), "htop");
        assert_eq!(named(&mut m, other, Some("Window c559dae3")), "Window c559dae3", "a chosen name still wins");
        m.programs.clear();
        assert_eq!(named(&mut m, id, Some("Window c559dae3")), "Shell", "nothing read yet: not the server's id");
        assert_eq!(named(&mut m, id, None), "Shell");
    }

    #[test]
    fn a_pane_shows_its_title_while_its_label_is_its_terminals_own() {
        let mut m = model();
        m.titles.insert("block:2".into(), ("htop".into(), None));
        let titled = |m: &mut HostModel, label: Option<&str>| {
            let b = &mut m.views.get_mut("session:a").unwrap().windows[0].layers[0].blocks[1];
            b.label = label.map(str::to_owned);
            b.flavor = Some("com.superlogical.terminal.shell".into());
            Snapshot::new(m).panes[1].title.clone()
        };
        assert_eq!(titled(&mut m, None), "htop");
        assert_eq!(titled(&mut m, Some("shell")), "htop");
        assert_eq!(titled(&mut m, Some("logs")), "logs", "a chosen name");
        m.titles.insert("block:2".into(), ("\u{200b}".into(), None));
        assert_eq!(titled(&mut m, Some("shell")), "shell", "an invisible title falls through to the label");
        m.titles.clear();
        assert_eq!(titled(&mut m, Some("shell")), "shell");
        assert_eq!(titled(&mut m, None), "Terminal");
    }

    #[test]
    fn size_follows_the_owner_and_a_dead_link_is_never_live() {
        let mut m = model();
        m.client_id = "client:me".into();
        for (owner, want) in [
            (None, Size::Unclaimed),
            (Some("client:me"), Size::Here),
            (Some("client:mac"), Size::Elsewhere),
        ] {
            let view = m.views.get_mut("session:a").unwrap();
            view.windows[0].layers[0].blocks[1].owner = owner.map(str::to_owned);
            assert_eq!(Snapshot::new(&m).panes[1].size, want);
        }
        assert!(Snapshot::new(&m).panes.iter().all(|p| !p.live()));
    }

    fn terminal(m: &mut HostModel, block: &str, live: bool, screen: bool) {
        use rex_rune::connection::{Connection, Model, TerminalSender};
        use std::sync::{Arc, Mutex};
        let frame = screen.then(|| {
            let options = ghostty_vt::terminal::Options { cols: 10, rows: 2, max_scrollback: 0 };
            let terminal = ghostty_vt::Terminal::new(options).unwrap();
            Arc::new(rex_rune::terminal::Renderer::new().unwrap().frame(&terminal).unwrap())
        });
        let (commands, _) = flume::unbounded();
        let (_, wake) = flume::bounded(1);
        let model = Model { connected: live, control_connected: live, frame, ..Default::default() };
        m.terminals.insert(
            block.into(),
            Connection {
                model: Arc::new(Mutex::new(model)),
                commands: TerminalSender::new(commands, "session:a".into(), block.into()),
                wake,
            },
        );
    }

    #[test]
    fn a_pane_says_whether_its_screen_is_current_and_a_blank_one_is_never_paused() {
        let mut m = model();
        assert!(Snapshot::new(&m).panes.iter().all(|p| p.link == PaneLink::Loading), "nothing seen yet");
        terminal(&mut m, "block:1", false, true);
        terminal(&mut m, "block:2", true, true);
        let s = Snapshot::new(&m);
        assert_eq!(s.panes[0].link, PaneLink::Paused);
        assert_eq!(s.panes[1].link, PaneLink::Live);
        assert!(s.panes[1].live() && !s.panes[0].live());
        m.connected = false;
        assert_eq!(Snapshot::new(&m).panes[1].link, PaneLink::Paused, "a pane on a lost box is not live");
        terminal(&mut m, "block:1", false, false);
        assert_eq!(Snapshot::new(&m).panes[0].link, PaneLink::Loading, "down before its first screen");
    }

    #[test]
    fn a_block_another_program_made_is_not_a_terminal() {
        let mut m = model();
        let view = m.views.get_mut("session:a").unwrap();
        view.windows[0].layers[0].blocks[0].creator_name = Some("com.example.browser".into());
        let s = Snapshot::new(&m);
        assert_eq!(s.panes[0].link, PaneLink::NotTerminal);
        assert_eq!(s.panes[1].link, PaneLink::Loading);
    }

    #[test]
    fn the_longest_wait_comes_first_and_progress_survives() {
        let mut m = model();
        m.activity.clear();
        for (block, ago) in [("block:1", 10), ("block:2", 90)] {
            let mut r = StatusRecord::parse(&json!({"state": "blocked", "progress": 40}));
            r.age = Some(rex_rune::connection::activity::time::Age {
                observed: Instant::now(),
                initial: std::time::Duration::from_secs(ago),
                reported: false,
            });
            m.activity.entry(block.into()).or_default().insert(String::new(), r);
        }
        let s = Snapshot::new(&m);
        assert_eq!(s.agents[0].block, "block:2");
        assert_eq!(s.agents[0].progress, Some(40));
    }

    #[test]
    fn unknown_states_never_alarm() {
        let mut m = model();
        m.activity.clear();
        m.activity
            .entry("block:1".into())
            .or_default()
            .insert(String::new(), StatusRecord::parse(&json!({"state": "from-the-future"})));
        assert_eq!(Snapshot::new(&m).waiting(), 0);
    }

    #[test]
    fn plain_strips_and_bounds() {
        assert_eq!(plain("a\u{1b}[31m\u{202e}b\nc", 20), "a[31mbc");
        assert_eq!(plain("abcdef", 3), "abc…");
        assert_eq!(plain("abc", 3), "abc");
    }

    #[test]
    fn plain_drops_every_invisible_or_reordering_character() {
        // C1 controls, bidi controls, soft hyphen, fillers, and Unicode tag characters.
        let hidden = [
            '\u{9b}', '\u{9d}', '\u{ad}', '\u{61c}', '\u{115f}', '\u{180e}', '\u{200b}', '\u{200d}',
            '\u{200f}', '\u{2028}', '\u{202a}', '\u{202e}', '\u{2060}', '\u{2064}', '\u{2066}',
            '\u{2069}', '\u{206a}', '\u{206f}', '\u{3164}', '\u{feff}', '\u{ffa0}', '\u{fff9}',
            '\u{fffb}', '\u{1d173}', '\u{e0001}', '\u{e0041}', '\u{e007f}',
        ];
        for c in hidden {
            assert_eq!(plain(&format!("ok{c}?"), 10), "ok?", "U+{:04X}", u32::from(c));
        }
        assert_eq!(plain("Allow `rm -rf build/`? (y/n) «café» 日本 ✓", 80), "Allow `rm -rf build/`? (y/n) «café» 日本 ✓");
    }
}
