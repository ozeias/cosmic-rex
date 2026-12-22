//! Local synthetic terminals through the real Ghostty engine, for looking at and timing the
//! renderer without a server.
use crate::{AgentState, Frame, PaneLink, PaneView, Size};
use ghostty_vt::{Terminal, terminal::Options};
use rex_rune::terminal::{Renderer, copy_mode, search};
use std::{sync::Arc, time::Duration};

struct Source {
    block: &'static str,
    rect: [f64; 4],
    terminal: Terminal,
    renderer: Renderer,
    search: search::Controller,
    copy: copy_mode::Controller,
    revision: u64,
    frame: Frame,
    look: Look,
}

impl Source {
    fn render(&mut self) {
        let _ = self.copy.sync(&mut self.terminal);
        let mut frame = self.renderer.frame(&self.terminal).expect("frame");
        frame.search = self.search.results(&self.terminal).ok().flatten();
        frame.copy = self.copy.view(&self.terminal).ok().flatten();
        frame.selection_revision = self.revision;
        self.frame = Frame(Arc::new(frame));
    }
}

#[derive(Clone, Copy)]
struct Look {
    title: &'static str,
    size: Size,
    state: AgentState,
    link: PaneLink,
}

const CARGO: &str = "$ cargo test --workspace\r\n\
    \x1b[1;32m   Compiling\x1b[0m invoice v0.4.1\r\n\
    \x1b[1;32m    Finished\x1b[0m test profile in 8.42s\r\n\
    \x1b[1;32m     Running\x1b[0m unittests src/lib.rs\r\n\r\n\
    test routes::missing_id_is_404 ... \x1b[32mok\x1b[0m\r\n\
    test routes::totals_round ... \x1b[32mok\x1b[0m\r\n\
    test store::migrates ... ";

pub struct Demo {
    sources: Vec<Source>,
    zoomed: bool,
    ticks: u64,
    build: Duration,
}

impl Default for Demo {
    fn default() -> Self {
        Self::new()
    }
}

const STYLES: &str = "\x1b[1mbold\x1b[0m \x1b[3mitalic\x1b[0m \x1b[4munderline\x1b[0m \
    \x1b[9mstrike\x1b[0m \x1b[7minverse\x1b[0m \x1b[2mfaint\x1b[0m\r\n\
    \x1b[38;2;255;120;0mtrue colour\x1b[0m \x1b[44;97m background \x1b[0m\r\n\
    |日本語|wide|\r\n|abcdef|ascii|\r\n|✅🚀✨|emoji|\r\n\
    ┌──────┬──────┐\r\n│ box  │ draw │\r\n└──────┴──────┘\r\n\
    => != -> :: |> fi fl\r\n$ ";

/// Visible character count, ignoring ANSI escape sequences.
fn shown(text: &str) -> usize {
    let mut escape = false;
    text.chars()
        .filter(|&c| {
            let counts = !escape && c != '\x1b';
            escape = if escape { !c.is_ascii_alphabetic() } else { c == '\x1b' };
            counts
        })
        .count()
}

/// Render a bordered panel of `inner` visible columns using box characters from `kit`.
fn panel(out: &mut String, tint: &str, kit: [char; 6], title: &str, rows: &[String], inner: usize) {
    let [tl, across, tr, down, bl, br] = kit;
    let line = |n: usize| across.to_string().repeat(n);
    out.push_str(&format!("{tint}{tl}{across}{title}{tint}{}{tr}\x1b[0m\r\n", line(inner - 1 - shown(title))));
    for row in rows {
        let pad = " ".repeat(inner.saturating_sub(shown(row)));
        out.push_str(&format!("{tint}{down}\x1b[0m{row}{pad}{tint}{down}\x1b[0m\r\n"));
    }
    out.push_str(&format!("{tint}{bl}{}{br}\x1b[0m\r\n", line(inner)));
}

const ROUND: [char; 6] = ['╭', '─', '╮', '│', '╰', '╯'];

/// Sample lazygit-like pane with rounded borders, kitty branch glyphs, Nerd Font icons, and Powerline.
fn lazygit() -> String {
    let (blue, green, orange, magenta, yellow, red, off) =
        ("\x1b[34m", "\x1b[32m", "\x1b[38;5;208m", "\x1b[35m", "\x1b[33m", "\x1b[31m", "\x1b[0m");
    let mut out = String::new();
    panel(&mut out, blue, ROUND, "[1]─Status", &[format!(" {green}✓{off} cosmic-rex → main")], 56);
    let file = |icon: &str, tint: &str, name: &str| format!(" {red}??{off} {tint}{icon}{off} {name}");
    let files = [
        file("\u{e5ff}", "\x1b[90m", "screenshots"),
        file("\u{f48a}", blue, "TODO.md"),
        file("\u{f1c5}", "\x1b[36m", "lazygit.png"),
        file("\u{e7a8}", orange, "sprite.rs"),
    ];
    panel(&mut out, orange, ROUND, "[2]─Files", &files, 56);
    // Lane 0 is main, and a side branch on lane 2 merges into the second commit.
    let graph = [
        ("\u{f5f7}  ", "8728150", "Add copy mode and copy on select"),
        ("\u{f604}\u{f5d0}\u{f5d7}", "8aebeba", "Merge branch 'find'"),
        ("\u{f5d1} \u{f5fb}", "1f54952", "Add local find bar"),
        ("\u{f5d1} \u{f5fb}", "f5bdcbc", "Add scrollback search"),
        ("\u{f605}\u{f5d0}\u{f5d9}", "7ecfc92", "Add command palette"),
        ("\u{f5fb}  ", "4e01211", "Add tab activity indicators"),
        ("\u{f5f9}  ", "15976dc", "Add settings pages"),
    ];
    let commits: Vec<String> =
        graph.iter().map(|(lanes, hash, words)| format!(" {yellow}{hash}{off} {magenta}{lanes}{off} {words}")).collect();
    panel(&mut out, blue, ROUND, "[4]─Commits", &commits, 56);
    out.push_str("\x1b[44;97m  ~/cosmic-rex \x1b[34;42m\u{e0b0}\x1b[30;42m \u{e0a0} main \x1b[0;32m\u{e0b0}\x1b[0m ");
    out.push_str("\u{e0b6}\x1b[45;97m 14:02 \x1b[0;35m\u{e0b4}\x1b[0m \u{e0b1} \u{e0b5}\r\n");
    out
}

/// Sample btop-like pane with Braille graphs, block bars, shades, and box-drawing styles.
fn btop() -> String {
    let (green, yellow, red, cyan, off) = ("\x1b[32m", "\x1b[33m", "\x1b[31m", "\x1b[36m", "\x1b[0m");
    let mut out = String::new();
    let cpu = [
        format!(" {green}⡀⣀⣠⣤⣴⣶⣾⣿⣷⣶⣦⣤⣄⣀⡀⢀⣀⣤⣶⣿⣿⣷⣦⣄⣀⡀⢀⣀⣠⣤⣶⣾{off}"),
        format!(" {yellow}⣿⣿⣷⣶⣦⣄⣀⡀  ⢀⣀⣠⣴⣾⣿⣿⣿⣷⣦⣄⡀ ⢀⣠⣴⣾⣿⣿⣿⣷⣦{off}"),
    ];
    panel(&mut out, cyan, ['┏', '━', '┓', '┃', '┗', '┛'], "━ cpu ", &cpu, 36);
    let mem = [
        format!(" Used  {red}█████████████▋      {off}▏ 68%"),
        format!(" Cache {yellow}██████▎             {off}▏ 31%"),
    ];
    panel(&mut out, "", ['╔', '═', '╗', '║', '╚', '╝'], "═ mem ", &mem, 36);
    out.push_str(&format!(" {green}▁▂▃▄▅▆▇█{off} ░▒▓█ ▖▗▘▙▚▛▜▝▞▟ ▔▕\r\n"));
    out.push_str(" ┄┄┄┄ ┅┅┅┅ ╌╌╌╌ ╱╲╳ ┌┬┐ ╓╥╖ ┼╋╬\r\n");
    out.push_str(" \u{f5d2}\u{f5d0}\u{f5d0}\u{f5d3} \u{f5ee}\u{f5d0}\u{f5ef} faded and nodes\r\n$ ");
    out
}

/// Pane ID and demo hover cell for [`Demo::urls`].
pub const URLS: &str = "demo:urls";
pub const URL_AT: (u16, u16) = (30, 2);

const LIVE_THEIRS: Look =
    Look { title: "claude-code", size: Size::Elsewhere, state: AgentState::Blocked, link: PaneLink::Live };
const LIVE_MINE: Look =
    Look { title: "cargo test", size: Size::Here, state: AgentState::Working, link: PaneLink::Live };

fn source(block: &'static str, rect: [f64; 4], text: &str, look: Look) -> Source {
    let mut terminal =
        Terminal::new(Options { cols: 80, rows: 24, max_scrollback: 1 << 20 }).expect("terminal");
    rex_rune::terminal::read_steady_requests(&mut terminal).expect("steady requests");
    terminal.vt_write(text.as_bytes());
    let mut renderer = Renderer::new().expect("renderer");
    let frame = Frame(Arc::new(renderer.frame(&terminal).expect("frame")));
    let (search, copy) = (search::Controller::default(), copy_mode::Controller::default());
    Source { block, rect, terminal, renderer, search, copy, revision: 0, frame, look }
}

impl Demo {
    pub fn new() -> Self {
        Self::of(vec![
            source("demo:styles", [0.0, 0.0, 0.4, 1.0], STYLES, LIVE_THEIRS),
            source("demo:busy", [0.4, 0.0, 0.6, 1.0], CARGO, LIVE_MINE),
        ])
    }

    /// Demo layout showing lazygit- and btop-like panes for sprite rendering.
    pub fn glyphs() -> Self {
        let tool = |title| Look { title, size: Size::Here, state: AgentState::Idle, link: PaneLink::Live };
        Self::of(vec![
            source("demo:lazygit", [0.0, 0.0, 0.6, 1.0], &lazygit(), tool("lazygit")),
            source("demo:btop", [0.6, 0.0, 0.4, 1.0], &btop(), tool("btop")),
        ])
    }

    /// One pane showing `text` as a program wrote it, for tests.
    pub fn text(text: &str) -> Self {
        Self::of(vec![source("demo:text", [0.0, 0.0, 1.0, 1.0], text, LIVE_MINE)])
    }

    /// Demo shell with written URLs and an OSC 8 hyperlink for Ctrl+click screenshots.
    pub fn urls() -> Self {
        let text = concat!(
            "$ git push\r\n",
            "remote: Create a pull request for 'links' on GitHub by visiting:\r\n",
            "remote:      https://github.com/example/cosmic-rex/pull/new/links\r\n",
            "$ ls --hyperlink\r\n",
            "\x1b]8;;https://docs.example.org/rex/links\x1b\\README.md\x1b]8;;\x1b\\  Cargo.toml  ",
            "file:///etc/hosts (not a link)\r\n",
            "$ ",
        );
        Self::of(vec![source(URLS, [0.0, 0.0, 1.0, 1.0], text, LIVE_MINE)])
    }

    /// Demo layout showing one pane for each link and size state.
    pub fn links() -> Self {
        let quiet = |title, link| Look { title, size: Size::Unclaimed, state: AgentState::Idle, link };
        let uptime = "$ uptime\r\n 14:02:11 up 12 days,  3:41,  2 users,  load average: 0.31\r\n$ ";
        Self::of(vec![
            source("demo:styles", [0.0, 0.0, 0.4, 0.5], STYLES, LIVE_THEIRS),
            source("demo:busy", [0.4, 0.0, 0.6, 0.5], CARGO, LIVE_MINE),
            source("demo:paused", [0.0, 0.5, 0.4, 0.5], uptime, quiet("ssh build-box", PaneLink::Paused)),
            source("demo:loading", [0.4, 0.5, 0.3, 0.5], "", quiet("Shell", PaneLink::Loading)),
            source("demo:other", [0.7, 0.5, 0.3, 0.5], "", quiet("Browser", PaneLink::NotTerminal)),
        ])
    }

    pub fn set_cursor_style(&mut self, shape: crate::CursorShape) {
        for source in &mut self.sources {
            let _ = rex_rune::terminal::set_default_cursor(&mut source.terminal, shape.core());
            source.render();
        }
    }

    pub fn set_theme(&mut self, theme: Option<&crate::Colors>) {
        for source in &mut self.sources {
            crate::theme::paint(&mut source.terminal, theme);
            source.render();
        }
    }

    fn of(sources: Vec<Source>) -> Self {
        Self { sources, zoomed: false, ticks: 0, build: Duration::ZERO }
    }

    /// Show only the first pane zoomed to fill the window.
    pub fn zoomed(mut self) -> Self {
        self.sources.truncate(1);
        for s in &mut self.sources {
            s.rect = [0.0, 0.0, 1.0, 1.0];
        }
        self.zoomed = true;
        self
    }

    /// The pane the stress test writes to: the busy one, or with none the last.
    fn busy(&self) -> usize {
        (self.sources.iter().position(|s| s.block == "demo:busy")).unwrap_or(self.sources.len().saturating_sub(1))
    }

    /// Full-screen coloured output every tick: worse than any agent, about a busy `cat`.
    pub fn tick(&mut self) {
        self.ticks += 1;
        let at = self.busy();
        let Some(busy) = self.sources.get_mut(at) else { return };
        let mut out = String::new();
        for i in 0..busy.frame.rows() as u64 {
            let n = self.ticks * 7 + i;
            out.push_str(&format!("\x1b[38;5;{}m{n:08} ", 16 + n % 216));
            out.push_str(&"the quick brown fox jumps over the lazy dog ".repeat(3));
            out.truncate(out.len().saturating_sub(1));
            out.push_str("\x1b[0m\r\n");
        }
        busy.terminal.vt_write(out.as_bytes());
        let start = std::time::Instant::now();
        busy.render();
        self.build += start.elapsed();
    }

    pub fn resize(&mut self, block: &str, cols: u16, rows: u16) {
        for s in self.sources.iter_mut().filter(|s| s.block == block) {
            if s.terminal.resize(cols, rows, 8, 18).is_ok() {
                s.render();
            }
        }
    }

    pub fn search(&mut self, block: &str, text: &str) {
        for s in self.sources.iter_mut().filter(|s| s.block == block) {
            if s.search.set_needle(Some(&s.terminal), crate::host::search_text(text)).is_ok() {
                crate::local::settle(&mut s.search, &s.terminal);
            }
            s.render();
        }
    }

    pub fn copy_mode(&mut self, block: &str, epoch: u64, op: crate::CopyOp) -> Option<crate::Yank> {
        let s = self.sources.iter_mut().find(|s| s.block == block)?;
        s.revision += 1;
        let input = crate::copy::input(0, epoch, s.revision, None, op);
        let yank = s.copy.apply(&mut s.terminal, Some(&s.search), input).ok().and_then(|o| o.yank);
        s.render();
        yank.map(|y| crate::Yank { block: block.to_owned(), epoch: y.epoch, text: y.text })
    }

    pub fn search_step(&mut self, block: &str, older: bool) {
        for s in self.sources.iter_mut().filter(|s| s.block == block) {
            let _ = s.search.step(&s.terminal, older);
            if s.copy.is_active() {
                let _ = s.copy.move_to_match(&mut s.terminal, &s.search);
            }
            s.render();
        }
    }

    pub fn shows(&self, block: &str) -> bool {
        self.sources.iter().any(|s| s.block == block)
    }

    pub fn panes(&self) -> Vec<PaneView> {
        self.sources
            .iter()
            .enumerate()
            .map(|(i, s)| PaneView {
                block: s.block.into(),
                rect: s.rect,
                frame: matches!(s.look.link, PaneLink::Live | PaneLink::Paused).then(|| s.frame.clone()),
                focused: i == 0,
                title: s.look.title.into(),
                size: s.look.size,
                link: s.look.link,
                guess: String::new(),
                zoomed: self.zoomed,
                state: s.look.state,
                copy_ended: s.copy.ended_epoch(),
                program: crate::Program { name: s.look.title.split(' ').next().map(str::to_owned), ..Default::default() },
            })
            .collect()
    }

    pub fn report(&self, wall: Duration, shaped: u64) {
        let Some(f) = self.sources.get(self.busy()).map(|s| &s.frame) else { return };
        println!(
            "wall {:.1}s, {} updates ({:.1}/s), grid {}x{}, rows shaped {shaped}, frame build {:.2} ms each",
            wall.as_secs_f64(),
            self.ticks,
            self.ticks as f64 / wall.as_secs_f64(),
            f.cols(),
            f.rows(),
            self.build.as_secs_f64() * 1000.0 / self.ticks.max(1) as f64,
        );
    }
}

/// Invented boxes, sessions and agents.
pub fn sample() -> (Vec<crate::BoxConfig>, Vec<(String, crate::Snapshot)>) {
    use crate::{Agent, AgentState as S, BoxConfig, Program, Progress, Session, Snapshot, Tab, TabActivity, WaitingFor};
    let program = |name: &str| Program { name: Some(name.into()), ..Program::default() };
    let config = |n: u8, label: &str, monogram: &str| BoxConfig {
        id: format!("box-{n}"),
        label: label.into(),
        monogram: monogram.into(),
        tint: n - 1,
        endpoint: format!("ssh://demo@{label}"),
        connect_on_start: false,
        shell: None,
        folder: None,
        icon: Default::default(),
    };
    let session = |id: &str, state, runs: &str| Session {
        id: id.into(),
        label: id.into(),
        state,
        about: "zsh ~/src".into(),
        program: program(runs),
        tabs: None,
    };
    let agent = |session: &str, tab: &str, state, waiting_for, app: &str, message: &str| Agent {
        session: session.into(),
        window: tab.into(),
        block: format!("{session}:{tab}"),
        state,
        waiting_for,
        app: app.into(),
        message: Some(message.into()),
        place: format!("{session} / {tab}"),
        since: std::time::Instant::now()
            .checked_sub(Duration::from_secs(60 * (2 + message.len() as u64 % 9))),
        progress: (state == S::Working).then_some(35),
        live: true,
        program: program(app),
    };
    let tab = |id: &str, runs: &[&str]| Tab { id: id.into(), label: id.into(), programs: runs.iter().map(|r| program(r)).collect() };
    // Tab in `session` running `runs` in `state` for `minutes`.
    let activity = |session: &str, window: &str, state, runs: &str, message: Option<&str>, minutes: u64| TabActivity {
        session: session.into(),
        window: window.into(),
        tab: window.into(),
        session_label: session.into(),
        state,
        waiting_for: (state == S::Blocked).then_some(WaitingFor::Permission),
        message: message.map(Into::into),
        program: Some(runs.into()),
        live: true,
        // Keep the demo's idle shell silent (its idle agent sets reporting = true below).
        reporting: state != S::Idle,
        progress: None,
        since: std::time::Instant::now().checked_sub(Duration::from_secs(60 * minutes)),
        icon: program(runs),
    };
    let with = |s: Session, tabs: Vec<Tab>| Session { tabs: Some(tabs), ..s };
    let refactor = vec![tab("tests", &["claude-code", "cargo"]), tab("server", &["python", "redis-cli"]), tab("shell", &["lazygit", "zsh"])];
    let studio = Snapshot {
        connected: true,
        sessions: vec![
            with(session("api-refactor", S::Blocked, "claude-code"), refactor.clone()),
            with(session("billing-migration", S::Working, "codex"), vec![tab("run", &["codex"])]),
            with(session("docs-site", S::Idle, "node"), vec![tab("build", &["node"]), tab("review", &["claude-code"])]),
        ],
        session: Some("api-refactor".into()),
        tabs: refactor,
        tab: Some("tests".into()),
        tab_panes: 2,
        agents: vec![
            agent("api-refactor", "tests", S::Blocked, Some(WaitingFor::Permission), "claude-code", "Run cargo test --workspace?"),
            agent("billing-migration", "run", S::Working, None, "codex", "Updating the invoice schema"),
        ],
        activity: vec![
            activity("api-refactor", "tests", S::Blocked, "claude-code", Some("Run cargo test --workspace?"), 3),
            TabActivity {
                progress: Some(Progress::Working(Some(35))),
                ..activity("api-refactor", "server", S::Working, "python", Some("Reading src/routes/invoice.rs"), 0)
            },
            TabActivity {
                progress: Some(Progress::Paused(Some(60))),
                ..activity("api-refactor", "shell", S::Idle, "lazygit", None, 0)
            },
            activity("billing-migration", "run", S::Working, "codex", Some("Updating the invoice schema"), 17),
            activity("docs-site", "build", S::Done, "node", Some("Built in 41 s"), 45),
            TabActivity { reporting: true, ..activity("docs-site", "review", S::Idle, "claude-code", None, 120) },
        ],
        actions: std::sync::Arc::new(vec![crate::ServerAction {
            name: "open_project".into(),
            title: "Open Project…".into(),
            category: "Projects".into(),
            keywords: String::new(),
            pane: false,
        }]),
        ..Default::default()
    };
    let forge = Snapshot {
        connected: true,
        sessions: vec![
            with(session("infra", S::Blocked, "terraform"), vec![tab("plan", &["codex"]), tab("apply", &["terraform"])]),
            with(session("nightly-evals", S::Done, "uv"), vec![tab("run", &["claude-code"])]),
        ],
        session: Some("infra".into()),
        agents: vec![
            agent("infra", "plan", S::Blocked, Some(WaitingFor::Question), "codex", "Two modules define the same bucket. Which one should own it?"),
            agent("infra", "apply", S::Error, None, "terraform", "Provider returned 403 for staging"),
            agent("nightly-evals", "run", S::Done, None, "claude-code", "412 of 412 cases passed"),
        ],
        activity: vec![
            activity("infra", "plan", S::Blocked, "codex", Some("Two modules define the same bucket"), 9),
            activity("infra", "apply", S::Error, "terraform", Some("Provider returned 403 for staging"), 64),
            activity("nightly-evals", "run", S::Done, "claude-code", Some("412 of 412 cases passed"), 1500),
        ],
        ..Default::default()
    };
    let attic = Snapshot {
        status: "Connection refused".into(),
        sessions: vec![session("backups", S::Idle, "rclone")],
        ..Default::default()
    };
    // The app's own shells: no server, no agents.
    let here = BoxConfig { endpoint: crate::LOCAL.into(), ..config(4, "Shells in this app", "SH") };
    let local = Snapshot {
        connected: true,
        sessions: vec![with(Session { about: "htop".into(), ..session("Shell", S::Idle, "htop") }, vec![tab("htop", &["htop"])])],
        ..Default::default()
    };
    (
        vec![config(1, "studio", "ST"), config(2, "forge", "FG"), config(3, "attic", "AT"), here],
        vec![("box-1".into(), studio), ("box-2".into(), forge), ("box-3".into(), attic), ("box-4".into(), local)],
    )
}

/// Sample prompt for the demo "Open Project…" action.
pub fn asked() -> crate::Asked {
    use crate::{Prompt, PromptItem, PromptKind};
    let item = |id: &str, title: &str, at: &str, icon, detail: Option<&str>| PromptItem {
        id: id.into(),
        title: title.into(),
        subtitle: Some(at.into()),
        icon: Some(icon),
        detail: detail.map(Into::into),
        selected: false,
    };
    let items = vec![
        item("api", "api-refactor", "studio: ~/src/api", "folder", Some("main")),
        item("billing", "billing-migration", "studio: ~/src/billing", "folder", None),
        item("docs", "docs-site", "studio: ~/src/docs", "document", None),
        item("infra", "infra", "forge: ~/infra", "server", Some("plan")),
    ];
    let prompt = Prompt {
        call_id: "demo".into(),
        action: Some("open_project".into()),
        title: "Open Project".into(),
        placeholder: None,
        value: None,
        confirm: None,
        kind: PromptKind::Pick { multiple: false, allow_other: false, items },
        deadline: std::time::Instant::now() + Duration::from_secs(3600),
        epoch: 0,
    };
    crate::Asked { prompt: std::sync::Arc::new(prompt), rejected: None }
}

/// Demo agent status with Rex installed and an outdated Codex hook.
pub fn agent_skills() -> Vec<crate::AgentSkill> {
    let report = r#"{"harnesses": [
        {"id": "claude", "detected": true, "items": [{"kind": "skill", "state": "current"}, {"kind": "hook", "state": "current"}]},
        {"id": "codex", "detected": true, "items": [{"kind": "skill", "state": "current"}, {"kind": "hook", "state": "outdated"}]},
        {"id": "opencode", "detected": true, "items": [{"kind": "skill", "state": "current"}, {"kind": "hook", "state": "unsupported"}]},
        {"id": "pi", "detected": false, "items": [{"kind": "skill", "state": "missing"}, {"kind": "hook", "state": "unsupported"}]}]}"#;
    crate::skill::read_status(report, None).unwrap_or_default()
}

/// Demo dry-run steps for `change`.
pub fn skill_steps(change: &crate::SkillChange) -> Vec<crate::SkillStep> {
    let report = match change {
        crate::SkillChange::Remove => {
            r#"{"steps": [
            {"harnesses": ["claude"], "kind": "skill", "path": "~/.claude/skills/rex", "change": "removed"},
            {"harnesses": ["codex", "opencode", "pi"], "kind": "skill", "path": "~/.agents/skills/rex", "change": "removed"},
            {"harnesses": ["claude"], "kind": "hook", "path": "~/.claude/settings.json", "change": "removed"},
            {"harnesses": ["codex"], "kind": "hook", "path": "~/.codex/hooks.json", "change": "removed"}]}"#
        }
        crate::SkillChange::Setup { .. } => {
            r#"{"steps": [
            {"harnesses": ["claude"], "kind": "skill", "path": "~/.claude/skills/rex", "change": "unchanged"},
            {"harnesses": ["codex"], "kind": "hook", "path": "~/.codex/hooks.json", "change": "updated"},
            {"harnesses": ["opencode"], "kind": "hook", "change": "skipped", "reason": "OpenCode has no command hooks"}]}"#
        }
    };
    crate::skill::read_steps(report, None).unwrap_or_default()
}

/// An invented question to look at.
pub fn question(agent: &crate::Agent) -> crate::Question {
    let screen = [
        "● Updated src/routes/invoice.rs",
        "",
        "  Run command",
        "    cargo test --workspace",
        "",
        "  Do you want to proceed?",
        "  ❯ 1. Yes",
        "    2. Yes, and do not ask again for cargo test",
        "    3. No, and say what to do instead",
    ];
    crate::Question {
        waiting_for: agent.waiting_for,
        app: agent.app.clone(),
        message: agent.message.clone(),
        screen: screen.map(str::to_owned).to_vec(),
        ticket: crate::Ticket::sample(),
    }
}
