//! Manages Rex skills and session hooks for local coding agents via `rex skill`.
//! Every invocation passes `--autostart=false` so it never starts a server.
use crate::plain;
use serde::Deserialize;
use std::path::{Path, PathBuf};

/// Known agents in display order (Rex ID to display name). Antigravity was added in Rex 1.1.0-preview.1.
const AGENTS: [(&str, &str); 5] =
    [("claude", "Claude Code"), ("codex", "Codex"), ("opencode", "OpenCode"), ("pi", "Pi"), ("agy", "Antigravity")];
/// Maximum number of agents, items, or steps read from a report.
const LIST_MAX: usize = 32;
/// Maximum length for sanitized paths and reasons.
const TEXT_MAX: usize = 300;

/// Combined status of Rex's skill and hook files for one agent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkillState {
    Current,
    /// Partly installed, installed by an older Rex, or edited since.
    Outdated,
    Missing,
    /// A skill named rex that Rex did not install.
    Foreign,
    Unreadable,
}

/// Status of one coding agent reported by `rex skill status`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentSkill {
    /// Agent ID passed to `--agent`.
    pub id: String,
    pub name: String,
    /// Whether the agent was detected on this machine.
    pub found: bool,
    pub state: SkillState,
    /// Whether Rex has installed at least one file for this agent.
    pub has_rex: bool,
    /// Skill directory path, shortened with `~` for the home directory.
    pub skill: Option<String>,
}

/// Requested change to local agent integrations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SkillChange {
    /// Install or update Rex files for `agents`, or all detected agents when empty.
    /// `force` replaces an existing non-Rex skill named `rex`.
    Setup { agents: Vec<String>, force: bool },
    /// Remove Rex files from every known agent.
    Remove,
}

impl SkillChange {
    /// Build `rex skill` CLI arguments. Setup always passes `--session-naming` explicitly and
    /// rejects invalid agent IDs rather than dropping them and falling back to all agents.
    fn args(&self, naming: bool, dry_run: bool) -> Result<Vec<String>, String> {
        let mut args: Vec<String> = ["--autostart=false", "--color", "never", "skill"].map(String::from).into();
        match self {
            Self::Setup { agents, force } => {
                if !agents.iter().all(|a| valid_id(a)) {
                    return Err("That isn't an agent Rex knows.".into());
                }
                args.push("setup".into());
                args.extend(agents.iter().map(|a| format!("--agent={a}")));
                args.push(format!("--session-naming={naming}"));
                if *force {
                    args.push("--force".into());
                }
            }
            Self::Remove => args.push("remove".into()),
        }
        if dry_run {
            args.push("--dry-run".into());
        }
        args.push("--json".into());
        Ok(args)
    }
}

/// Single file action reported by `rex skill`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkillStep {
    change: String,
    kind: String,
    path: Option<String>,
    agents: Vec<String>,
    reason: Option<String>,
}

impl SkillStep {
    /// Returns true if this step modifies a file or reports a conflict.
    pub fn changes(&self) -> bool {
        !matches!(self.change.as_str(), "absent" | "unchanged" | "keep" | "skipped" | "skip")
    }

    /// Human-readable summary of the step (for example, "Add the hook to ~/.claude/settings.json for Claude Code").
    pub fn words(&self) -> String {
        let what = if self.kind.is_empty() { "an item".to_owned() } else { format!("the {}", self.kind) };
        let at = |preposition: &str| self.path.as_ref().map_or_else(String::new, |p| format!(" {preposition} {p}"));
        let hook = self.kind == "hook";
        let line = match self.change.as_str() {
            "created" | "create" if hook => format!("Add the hook{}", at("to")),
            "created" | "create" => format!("Create {what}{}", at("at")),
            "updated" | "update" => format!("Update {what}{}", at(if hook { "in" } else { "at" })),
            "replaced" | "replace" => format!("Replace {what}{}", at("at")),
            "removed" | "remove" => format!("Remove {what}{}", at(if hook { "from" } else { "at" })),
            "conflict" => format!("Leave {what}{}", at("at")),
            "skipped" | "skip" => format!("Skip {what}"),
            "absent" => format!("Nothing to remove{}", at("at")),
            "unchanged" | "keep" => format!("Keep {what}{}", at("at")),
            other => format!("{other}: {what}{}", at("at")),
        };
        let line = if self.agents.is_empty() { line } else { format!("{line} for {}", listed(&self.agents)) };
        let reason = self.reason.as_deref().or((self.change == "conflict").then_some("Rex didn't install it"));
        match reason {
            Some(reason) => format!("{line} ({reason})"),
            None => line,
        }
    }
}

/// Query `rex skill status --json` for all known agents.
pub async fn skill_status() -> Result<Vec<AgentSkill>, String> {
    let args = ["--autostart=false", "--color", "never", "skill", "status", "--json"].map(String::from).into();
    read_status(&rex(args).await?, home().as_deref())
}

/// Run `rex skill setup` or `remove`, previewing without changes when `dry_run` is true.
pub async fn skill_change(change: SkillChange, naming: bool, dry_run: bool) -> Result<Vec<SkillStep>, String> {
    read_steps(&rex(change.args(naming, dry_run)?).await?, home().as_deref())
}

#[derive(Deserialize)]
struct StatusReport {
    #[serde(default)]
    harnesses: Vec<Harness>,
}

#[derive(Deserialize)]
struct Harness {
    id: String,
    #[serde(default)]
    detected: bool,
    #[serde(default)]
    items: Vec<Item>,
}

#[derive(Deserialize)]
struct Item {
    kind: String,
    #[serde(default)]
    path: Option<String>,
    state: String,
}

#[derive(Deserialize)]
struct ChangeReport {
    #[serde(default)]
    steps: Vec<Step>,
}

#[derive(Deserialize)]
struct Step {
    #[serde(default)]
    harnesses: Vec<String>,
    kind: String,
    #[serde(default)]
    path: Option<String>,
    change: String,
    #[serde(default)]
    reason: Option<String>,
}

pub(crate) fn read_status(out: &str, home: Option<&Path>) -> Result<Vec<AgentSkill>, String> {
    let report: StatusReport = serde_json::from_str(out).map_err(|_| "Rex's report on your agents couldn't be read.".to_owned())?;
    let agents = report.harnesses.into_iter().filter(|h| valid_id(&h.id)).take(LIST_MAX);
    Ok(agents
        .map(|h| {
            let items: Vec<&Item> = h.items.iter().take(LIST_MAX).filter(|i| i.state != "unsupported").collect();
            let any = |state: &str| items.iter().any(|i| i.state == state);
            let state = if any("foreign") {
                SkillState::Foreign
            } else if any("unreadable") {
                SkillState::Unreadable
            } else if !items.is_empty() && items.iter().all(|i| i.state == "current") {
                SkillState::Current
            } else if items.iter().all(|i| i.state == "missing") {
                SkillState::Missing
            } else {
                SkillState::Outdated
            };
            let skill = items.iter().find(|i| i.kind == "skill").and_then(|i| i.path.as_deref()).map(|p| shown(p, home)).filter(|p| !p.is_empty());
            AgentSkill { name: name_of(&h.id), found: h.detected, state, has_rex: any("current") || any("outdated"), skill, id: h.id }
        })
        .collect())
}

pub(crate) fn read_steps(out: &str, home: Option<&Path>) -> Result<Vec<SkillStep>, String> {
    let report: ChangeReport = serde_json::from_str(out).map_err(|_| "Rex's answer couldn't be read.".to_owned())?;
    Ok(report
        .steps
        .into_iter()
        .take(LIST_MAX)
        .map(|s| SkillStep {
            change: plain(&s.change, 40),
            kind: plain(&s.kind, 40),
            path: s.path.as_deref().map(|p| shown(p, home)).filter(|p| !p.is_empty()),
            agents: s.harnesses.iter().take(LIST_MAX).filter(|a| valid_id(a)).map(|a| name_of(a)).collect(),
            reason: s.reason.as_deref().map(|r| plain(r, TEXT_MAX)).filter(|r| !r.is_empty()),
        })
        .collect())
}

/// Run `rex` off the UI thread and return its stdout or a user-facing error.
async fn rex(args: Vec<String>) -> Result<String, String> {
    let (done, wait) = flume::bounded(1);
    std::thread::Builder::new()
        .name("rex-skill".into())
        .spawn(move || {
            let _ = done.send(run(&args));
        })
        .map_err(|e| format!("Couldn't run rex: {}", plain(&e.to_string(), TEXT_MAX)))?;
    wait.recv_async().await.map_err(|_| "rex stopped before it answered.".to_owned())?
}

fn run(args: &[String]) -> Result<String, String> {
    let rex = rex_rune::platform::tools::program("rex");
    let output = std::process::Command::new(rex).args(args).stdin(std::process::Stdio::null()).output().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            "Rex isn't installed on this computer, so agents can't be set up from here.".to_owned()
        } else {
            format!("Couldn't run rex: {}", plain(&e.to_string(), TEXT_MAX))
        }
    })?;
    if output.status.success() {
        return String::from_utf8(output.stdout).map_err(|_| "Rex's answer couldn't be read.".to_owned());
    }
    let said = String::from_utf8_lossy(&output.stderr);
    let first = said.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("it stopped with an error");
    Err(format!("Rex couldn't do it: {}", plain(first, TEXT_MAX)))
}

/// Validate that an agent ID is a short lowercase identifier and cannot be parsed as a CLI flag.
fn valid_id(id: &str) -> bool {
    let word = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
    id.len() <= 32 && id.bytes().next().is_some_and(word) && id.bytes().all(|b| word(b) || b == b'-' || b == b'_')
}

fn name_of(id: &str) -> String {
    AGENTS.iter().find(|(a, _)| *a == id).map_or(id, |(_, name)| name).to_owned()
}

fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from).filter(|h| h.is_absolute())
}

/// Sanitize a path and shorten the home directory prefix to `~`.
fn shown(path: &str, home: Option<&Path>) -> String {
    let path = plain(path, TEXT_MAX);
    let Some(home) = home.and_then(Path::to_str).map(|h| h.trim_end_matches('/')).filter(|h| !h.is_empty()) else { return path };
    match path.strip_prefix(home) {
        Some("") => "~".into(),
        Some(rest) if rest.starts_with('/') => format!("~{rest}"),
        _ => path,
    }
}

/// Join names as "A", "A and B", or "A, B and C".
pub fn listed(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOME: &str = "/home/me";

    /// `rex skill status --json` from rex 1.0.1, with Codex's hook from an older Rex.
    const STATUS: &str = r#"{"scope": "user", "harnesses": [
        {"id": "claude", "detected": true, "items": [
            {"kind": "skill", "path": "/home/me/.claude/skills/rex", "state": "current"},
            {"kind": "hook", "path": "/home/me/.claude/settings.json", "state": "current"}]},
        {"id": "codex", "detected": true, "items": [
            {"kind": "skill", "path": "/home/me/.agents/skills/rex", "state": "current"},
            {"kind": "hook", "path": "/home/me/.codex/hooks.json", "state": "outdated"}]},
        {"id": "opencode", "detected": false, "items": [
            {"kind": "skill", "path": "/home/me/.agents/skills/rex", "state": "missing"},
            {"kind": "hook", "state": "unsupported"}]},
        {"id": "pi", "detected": true, "items": [
            {"kind": "skill", "path": "/home/me/.agents/skills/rex", "state": "foreign"},
            {"kind": "hook", "state": "unsupported"}]},
        {"id": "Bad Name", "detected": true, "items": []}]}"#;

    #[test]
    fn an_agents_state_folds_its_skill_and_hook_and_ignores_what_it_cant_hold() {
        let agents = read_status(STATUS, Some(Path::new(HOME))).unwrap();
        let states: Vec<_> = agents.iter().map(|a| (a.name.as_str(), a.found, a.state, a.has_rex)).collect();
        assert_eq!(
            states,
            [
                ("Claude Code", true, SkillState::Current, true),
                ("Codex", true, SkillState::Outdated, true),
                ("OpenCode", false, SkillState::Missing, false),
                ("Pi", true, SkillState::Foreign, false),
            ],
            "invalid agent IDs are dropped"
        );
        assert_eq!(agents[0].skill.as_deref(), Some("~/.claude/skills/rex"));
        let unreadable = r#"{"harnesses": [{"id": "x", "items": [{"kind": "skill", "state": "current"}, {"kind": "hook", "state": "unreadable"}]}]}"#;
        assert_eq!(read_status(unreadable, None).unwrap()[0].state, SkillState::Unreadable);
        let unknown = r#"{"harnesses": [{"id": "x", "items": [{"kind": "skill", "state": "someday"}]}]}"#;
        assert_eq!(read_status(unknown, None).unwrap()[0].state, SkillState::Outdated, "unknown states fall back to Outdated");
        assert_eq!(read_status(r#"{"harnesses": [{"id": "x"}]}"#, None).unwrap()[0].state, SkillState::Missing);
        let preview = r#"{"harnesses": [{"id": "agy", "detected": true, "items": [
            {"kind": "skill", "state": "current"}, {"kind": "hook", "state": "missing"}, {"kind": "hook", "state": "unsupported"}]}]}"#;
        let agy = &read_status(preview, None).unwrap()[0];
        assert_eq!((agy.name.as_str(), agy.state), ("Antigravity", SkillState::Outdated), "a hook a newer Rex added is an update");
        assert!(read_status("rex: unknown command", None).is_err());
    }

    #[test]
    fn setup_always_states_the_naming_choice_and_never_starts_a_server() {
        let setup = SkillChange::Setup { agents: vec!["claude".into()], force: false };
        assert_eq!(
            setup.args(true, true).unwrap(),
            ["--autostart=false", "--color", "never", "skill", "setup", "--agent=claude", "--session-naming=true", "--dry-run", "--json"]
        );
        let all = SkillChange::Setup { agents: Vec::new(), force: true };
        assert_eq!(all.args(false, false).unwrap(), ["--autostart=false", "--color", "never", "skill", "setup", "--session-naming=false", "--force", "--json"]);
        assert_eq!(SkillChange::Remove.args(true, false).unwrap(), ["--autostart=false", "--color", "never", "skill", "remove", "--json"]);
        let flag = SkillChange::Setup { agents: vec!["--force".into()], force: true };
        assert!(flag.args(false, false).is_err(), "invalid agent IDs are rejected rather than targeting all agents");
    }

    #[test]
    fn each_step_reads_as_a_sentence_and_files_already_as_asked_are_not_changes() {
        // `rex skill setup --dry-run --json` from rex 1.0.1.
        let out = r#"{"dry_run": true, "action": "install", "scope": "user", "steps": [
            {"harnesses": ["claude"], "kind": "skill", "path": "/home/me/.claude/skills/rex", "change": "created"},
            {"harnesses": ["codex", "opencode", "pi"], "kind": "skill", "path": "/home/me/.agents/skills/rex", "change": "created"},
            {"harnesses": ["claude"], "kind": "hook", "path": "/home/me/.claude/settings.json", "change": "created"},
            {"harnesses": ["codex"], "kind": "hook", "path": "/home/me/.codex/hooks.json", "change": "updated"},
            {"harnesses": ["opencode"], "kind": "hook", "change": "skipped", "reason": "OpenCode has no command hooks"},
            {"harnesses": ["codex"], "kind": "skill", "path": "/home/me/.codex/skills/rex", "change": "absent"},
            {"harnesses": ["claude"], "kind": "hook", "path": "/home/me/.claude/settings.json", "change": "removed"},
            {"harnesses": ["pi"], "kind": "skill", "path": "/home/me/.agents/skills/rex", "change": "conflict"},
            {"harnesses": [], "kind": "skill", "path": "/x\u001b[2J/rex", "change": "renamed"},
            {"harnesses": ["claude"], "kind": "", "path": "\u001b", "change": "created"}]}"#;
        let steps = read_steps(out, Some(Path::new(HOME))).unwrap();
        let words: Vec<_> = steps.iter().map(SkillStep::words).collect();
        assert_eq!(
            words,
            [
                "Create the skill at ~/.claude/skills/rex for Claude Code",
                "Create the skill at ~/.agents/skills/rex for Codex, OpenCode and Pi",
                "Add the hook to ~/.claude/settings.json for Claude Code",
                "Update the hook in ~/.codex/hooks.json for Codex",
                "Skip the hook for OpenCode (OpenCode has no command hooks)",
                "Nothing to remove at ~/.codex/skills/rex for Codex",
                "Remove the hook from ~/.claude/settings.json for Claude Code",
                "Leave the skill at ~/.agents/skills/rex for Pi (Rex didn't install it)",
                "renamed: the skill at /x[2J/rex",
                "Create an item for Claude Code",
            ]
        );
        assert_eq!(steps.iter().filter(|s| !s.changes()).count(), 2, "the skipped hook and the absent file");
        assert!(read_steps("{", None).is_err());
    }

    #[test]
    #[ignore = "runs this computer's rex, read-only: status and dry runs"]
    fn this_computers_rex_reports_its_agents_and_previews_changes() {
        let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let agents = runtime.block_on(skill_status()).unwrap();
        assert_eq!(agents.iter().take(4).map(|a| a.id.as_str()).collect::<Vec<_>>(), ["claude", "codex", "opencode", "pi"]);
        for agent in &agents {
            println!("{}: found {}, {:?}, skill at {:?}", agent.name, agent.found, agent.state, agent.skill);
        }
        for change in [SkillChange::Setup { agents: Vec::new(), force: false }, SkillChange::Remove] {
            let steps = runtime.block_on(skill_change(change, false, true)).unwrap();
            assert!(!steps.is_empty());
            steps.iter().for_each(|s| println!("{} {}", if s.changes() { "*" } else { " " }, s.words()));
        }
    }

    #[test]
    fn home_is_shown_as_a_tilde_only_at_a_folder_boundary() {
        let home = Some(Path::new("/home/me/"));
        assert_eq!(shown("/home/me", home), "~");
        assert_eq!(shown("/home/me/.codex/hooks.json", home), "~/.codex/hooks.json");
        assert_eq!(shown("/home/meg/.codex", home), "/home/meg/.codex");
        assert_eq!(shown("/etc/rex", None), "/etc/rex");
    }
}
