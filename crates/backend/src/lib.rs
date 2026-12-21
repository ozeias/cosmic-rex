//! Frontend-neutral client API over the rex-rune core, and shells on this computer.
//!
//! This is the only crate that names rex-rune types, and none appear in its public API. When a
//! new core revision changes something, the fix belongs here and frontends don't notice.
#![forbid(unsafe_code)]

mod actions;
mod answer;
mod boxes;
mod copy;
pub mod demo;
mod frame;
mod host;
mod input;
mod keys;
mod links;
mod local;
mod model;
mod predict;
mod session_link;
mod setup;
mod skill;
mod tailnet;
mod theme;

pub use actions::{Answer, Asked, Prompt, PromptItem, PromptKind, Queued, ServerAction};
pub use answer::{AnswerKey, Asker, Outcome, Question, Reply, Ticket, pause};
pub use boxes::{BoxConfig, Boxes, HostIcon, LOCAL, TINTS};
pub use copy::{CopyMotion, CopyOp, CopyUnit, CopyView, Yank};
pub use frame::{CellRef, CursorShape, Frame, Underline};
pub use links::{Link, open_link};
pub use host::{Arrival, Button, Host, Key, KeyAction, Mouse, PaneGrid, Pointer, Select, Side, Split, Wake};
pub use keys::{
    KeyCheck, KeyState, add_to_agent_program, check_key, install_key_program, key_state, keys_only_program,
    make_key_program, own_key,
};
pub use predict::set_local_echo;
pub use session_link::SessionLink;
pub use setup::{
    HostKey, Problem, Started, install_program, scan_host_key, start_local_server, start_preview, start_server, trust_host_key,
};
pub use skill::{AgentSkill, SkillChange, SkillState, SkillStep, listed, skill_change, skill_status};
pub use tailnet::{TailnetMachine, tailnet};
pub use theme::{Chrome, Colors, Library, Source as ThemeSource, Swatch, Theme, ghostty_choice, ground};
pub use model::{
    Agent, AgentState, Compatibility, PaneLink, PaneView, Program, ProgramNotice, Progress, ServerView, Session, Size,
    Snapshot, Tab, TabActivity, WaitingFor, plain,
};

/// Call once before anything else.
pub fn init() {
    rex_rune::platform::init();
}

/// Returns `$XDG_CONFIG_HOME` or `~/.config`, ignoring non-absolute paths.
fn config_home() -> Option<std::path::PathBuf> {
    let absolute = |v: &str| std::env::var_os(v).map(std::path::PathBuf::from).filter(|p| p.is_absolute());
    absolute("XDG_CONFIG_HOME").or_else(|| absolute("HOME").map(|h| h.join(".config")))
}

/// The local server's socket.
pub fn local_endpoint() -> String {
    rex_rune::transport::local_endpoint()
}

/// Signal every host worker to close its connection and wait for shutdown so servers drop this
/// client immediately and any stalled SSH gateway forward is terminated.
pub fn shutdown(timeout: std::time::Duration) -> bool {
    rex_rune::connection::shut_down_hosts();
    rex_rune::connection::wait_for_hosts(timeout) & input::finished(timeout)
}

/// The core's newest supported server API revision.
pub const API_REVISION: u32 = rex_rune::transport::API_REVISION;
