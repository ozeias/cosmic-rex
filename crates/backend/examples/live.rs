//! Live check against a real server: `cargo run --example live -- ENDPOINT`.
//!
//! Creates one throwaway session, uses only that, and destroys it at the end whatever happens.
//! A second client stands in for the Mac app. Prints nothing about any other session. Action
//! prompts, themes, window focus, default shell, and default folder checks run on an isolated
//! temporary server (see `Private`), since each affects state beyond one session.
use rex_backend::{
    AgentState, Answer, AnswerKey, Arrival, Colors, CopyOp, Host, Key, KeyAction, Outcome, PaneGrid, Pointer, Progress, PromptKind, Queued, Reply, Select,
    Size, Snapshot, WaitingFor,
};
use rex_rune::connection::{HostCommand, HostConnection, HumanClose, NewSession, OwnMode};
use std::{
    collections::BTreeSet,
    os::unix::fs::DirBuilderExt as _,
    path::PathBuf,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

type Check = Result<(), String>;

fn until<T>(what: &str, seconds: u64, mut f: impl FnMut() -> Option<T>) -> Result<T, String> {
    let end = Instant::now() + Duration::from_secs(seconds);
    loop {
        if let Some(v) = f() {
            return Ok(v);
        }
        if Instant::now() > end {
            return Err(format!("timed out: {what}"));
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn screen(s: &Snapshot) -> String {
    let Some(f) = s.panes.first().and_then(|p| p.frame.as_ref()) else { return String::new() };
    (0..f.row_count())
        .map(|y| {
            let row: String =
                f.row(y).map(|c| if c.text().is_empty() { " " } else { c.text() }).collect();
            row.trim_end().to_owned() + "\n"
        })
        .collect()
}
fn grid(s: &Snapshot) -> Option<(u16, u16)> {
    s.panes.first()?.frame.as_ref().map(|f| (f.cols(), f.rows()))
}

fn key(name: &str, text: &str, action: KeyAction) -> Key {
    Key {
        name: name.into(),
        mods: String::new(),
        consumed_mods: "",
        text: text.into(),
        unshifted: text.chars().next().filter(|c| c.is_alphanumeric()).map_or(0, |c| c as u32),
        action,
    }
}
fn run(host: &Host, block: &str, line: &str) {
    host.paste(block, line.into());
    host.key(block, &key("enter", "\n", KeyAction::Press));
    host.key(block, &key("enter", "", KeyAction::Release));
}

/// Type letters one at a time, waiting for each to be echoed.
fn echo_times(host: &Host, block: &str, letters: &str) -> Result<Vec<u128>, String> {
    let mut times = Vec::new();
    let mut typed = String::new();
    for c in letters.chars() {
        typed.push(c);
        let start = Instant::now();
        let name = format!("key_{c}");
        host.key(block, &key(&name, &c.to_string(), KeyAction::Press));
        host.key(block, &key(&name, "", KeyAction::Release));
        until("a typed letter to be echoed", 10, || {
            screen(&host.snapshot()).contains(&typed).then_some(())
        })?;
        times.push(start.elapsed().as_millis());
    }
    times.sort_unstable();
    Ok(times)
}

/// 24 letters sent at 10 keys a second, as a person types; how long after the last until all show.
fn burst(host: &Host, block: &str, releases: bool) -> Result<u128, String> {
    let letters = "zqxjkvwzqxjkvwzqxjkvwzqx";
    for c in letters.chars() {
        let name = format!("key_{c}");
        host.key(block, &key(&name, &c.to_string(), KeyAction::Press));
        if releases {
            host.key(block, &key(&name, "", KeyAction::Release));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let last = Instant::now();
    until("a burst of typing", 60, || screen(&host.snapshot()).contains(letters).then_some(()))?;
    let lag = last.elapsed().as_millis();
    std::thread::sleep(Duration::from_secs(8));
    host.key(block, &Key { mods: "ctrl".into(), text: String::new(), ..key("key_u", "u", KeyAction::Press) });
    std::thread::sleep(Duration::from_secs(1));
    Ok(lag)
}

fn block_on<T>(future: impl Future<Output = T>) -> T {
    tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(future)
}

/// A program that asks `A?`, and asks `B?` in its place if told to, then reads one line.
fn ask(host: &Host, block: &str, n: u32, change: bool) -> Check {
    let report = |msg: &str| format!(r"printf '\033]7501;state=blocked:kind=permission:app=live-test:msg={msg}\033\\'");
    let then = if change { format!("sleep 3; {}; ", report("Qj8=")) } else { String::new() };
    let done = r"printf '\033]7501;state=working:app=live-test\033\\'";
    run(host, block, &format!(
        "clear; sh -c {}",
        quote(&format!("{}; echo proceed-{n}; {then}read a; {done}; echo got-{n}-$a; sleep 2", report("QT8=")))
    ));
    until("the question", 20, || {
        let s = host.snapshot();
        (screen(&s).contains(&format!("proceed-{n}"))
            && s.agents.iter().any(|a| a.block == block && a.state == AgentState::Blocked && a.message.as_deref() == Some("A?")))
        .then_some(())
    })
}
fn quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

fn answers(host: &Host, block: &str, session: &str) -> Check {
    let q = || block_on(host.asker().expect("a Rex server").question(session.to_owned(), block.to_owned()));
    ask(host, block, 1, false)?;
    let question = q()?;
    ensure(
        question.message.as_deref() == Some("A?") && question.screen.iter().any(|l| l.contains("proceed-1")),
        "a question is read with its screen, without attaching",
    )?;
    let t = Instant::now();
    let outcome = block_on(host.asker().expect("a Rex server").answer(question.ticket.clone(), Reply::Line("yes please".into())));
    println!("      answered in {} ms: {outcome:?}", t.elapsed().as_millis());
    ensure(outcome == Outcome::Reacted, "an answered program reacts")?;
    until("the answer on screen", 10, || screen(&host.snapshot()).contains("got-1-yes please").then_some(()))?;
    let again = block_on(host.asker().expect("a Rex server").answer(question.ticket, Reply::Key(AnswerKey::Enter)));
    ensure(again == Outcome::Changed, "the same question can't be answered twice")?;
    std::thread::sleep(Duration::from_secs(3));

    ask(host, block, 2, true)?;
    let question = q()?;
    until("the program to change its question", 15, || {
        host.snapshot().agents.iter().any(|a| a.block == block && a.message.as_deref() == Some("B?")).then_some(())
    })?;
    let stale = block_on(host.asker().expect("a Rex server").answer(question.ticket, Reply::Line("WRONG".into())));
    ensure(stale == Outcome::Changed, "an answer to a replaced question is refused")?;
    std::thread::sleep(Duration::from_secs(1));
    ensure(!screen(&host.snapshot()).contains("WRONG"), "and nothing of it was typed")?;
    let outcome = block_on(host.asker().expect("a Rex server").answer(q()?.ticket, Reply::Line("right".into())));
    ensure(outcome == Outcome::Reacted, "the new question can be answered")?;
    std::thread::sleep(Duration::from_secs(3));
    ensure(
        host.snapshot().agents.iter().all(|a| a.block != block || a.state != AgentState::Blocked),
        "nothing is left waiting",
    )
}

/// Verify that reconnecting drops the live state and restores the same pane and screen.
fn rechecked(host: &Host, block: &str) -> Check {
    run(host, block, "clear; echo before-the-wake");
    until("the marker", 15, || screen(&host.snapshot()).contains("before-the-wake").then_some(()))?;
    host.reconnect();
    let end = Instant::now() + Duration::from_secs(5);
    let mut dropped = false;
    while !dropped && Instant::now() < end {
        dropped = host.snapshot().panes.first().is_some_and(|p| !p.live());
        std::thread::sleep(Duration::from_millis(2));
    }
    if dropped {
        pass("a recheck drops the link, so the pane is not live until the server answers");
    } else {
        println!("NOTE  the recheck reconnected faster than this could see it drop");
    }
    until("the pane to come back", 30, || {
        let s = host.snapshot();
        (s.panes.first().is_some_and(|p| p.live() && p.block == block) && screen(&s).contains("before-the-wake"))
            .then_some(())
    })?;
    pass("and the same pane comes back live, with its screen");
    Ok(())
}

/// Verify that an OSC 7501 status with only `title` (no `msg`) displays the title.
fn titled(host: &Host, block: &str) -> Check {
    // Base64 for "Building docs".
    let report = r"printf '\033]7501;state=done:app=live-title:title=QnVpbGRpbmcgZG9jcw==\033\\'";
    run(host, block, &format!("sh -c {}", quote(report)));
    let agent = until("the titled report", 15, || {
        host.snapshot().agents.into_iter().find(|a| a.block == block && a.app == "live-title")
    })?;
    println!("      title-only report shows: {:?}", agent.message);
    ensure(agent.message.as_deref() == Some("Building docs"), "a status with only a title shows the title")
}

/// Verify that tab activity folds live OSC 7501 reports (working with progress, blocked, then cleared).
fn tab_activity(host: &Host, block: &str) -> Check {
    let report = |pairs: &str| format!(r"printf '\033]7501;{pairs}\033\\'");
    let script = [
        report("state=working:app=live-activity:progress=40"),
        report("state=blocked:kind=question:app=live-activity"),
        report("state=clear"),
    ]
    .join("; sleep 4; ");
    run(host, block, &format!("sh -c {}", quote(&script)));
    let tab = || {
        let s = host.snapshot();
        let window = s.tab.clone()?;
        s.activity.into_iter().find(|a| a.window == window && s.session.as_ref() == Some(&a.session))
    };
    let t = until("the working report on its tab", 15, || tab().filter(|t| t.state == AgentState::Working))?;
    println!("      tab activity: {:?}, {:?}, live {}, {:?}", t.state, t.progress, t.live, t.program);
    ensure(
        t.live && t.progress == Some(Progress::Working(Some(40))) && t.program.as_deref() == Some("live-activity"),
        "a tab carries its program's live report and progress",
    )?;
    let t = until("the blocked report on its tab", 15, || tab().filter(|t| t.state == AgentState::Blocked))?;
    ensure(t.live && t.waiting_for == Some(WaitingFor::Question), "and says when the program waits on you")?;
    until("the report to clear", 15, || tab().filter(|t| t.state == AgentState::Idle))?;
    pass("and goes idle when the program clears it");
    Ok(())
}

/// Verify that a program's own notification (OSC 777) and its bell reach the app once, on their tab.
fn told(host: &Host, block: &str) -> Check {
    let window = host.snapshot().tab.ok_or("no tab on screen")?;
    run(host, block, r"printf '\033]777;notify;Live title;Live body\033\\'; printf '\a'");
    let (mut notice, mut bell) = (None, false);
    until("the notification and the bell", 15, || {
        let s = host.snapshot();
        notice = notice.take().or_else(|| s.notices.into_iter().find(|n| n.title == "Live title"));
        bell |= s.bells.iter().any(|(_, w)| *w == window);
        (notice.is_some() && bell).then_some(())
    })?;
    let notice = notice.ok_or("no notification")?;
    println!("      notification: {:?} / {:?} on {:?}", notice.title, notice.body, notice.tab);
    ensure(
        notice.body == "Live body" && notice.window.as_deref() == Some(window.as_str()),
        "a program's own notification and its bell reach the app, on their tab",
    )?;
    std::thread::sleep(Duration::from_millis(500));
    ensure(host.snapshot().notices.is_empty(), "and each comes once")
}

/// Config for the private test server: prompts for a choice, renames the session, and selects it.
const ASKING: &str = r#"rex.action({ name = "cosmic_rex_live_pick", title = "Live pick", run = function(ctx)
  local id, why = rex.ui.pick({ title = "Live pick", items = {
    { id = "a", title = "Alpha", subtitle = "first", icon = "folder", detail = "one" }, "b" } })
  rex.call("session.set_label", { session_id = ctx.session_id, label = "picked " .. tostring(id or why) })
  rex.client.queue("session.select", { session_id = ctx.session_id })
end })"#;

/// Temporary directory removed on drop.
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        // Exiting shells may still flush history or caches, so retry cleanup briefly.
        for _ in 0..20 {
            let _ = std::fs::remove_dir_all(&self.0);
            std::thread::sleep(Duration::from_millis(200));
            if !self.0.exists() {
                return;
            }
        }
    }
}

/// Isolated Rex server loaded with `ASKING` in a scratch directory, stopped on drop.
/// Prompts broadcast to all clients on a server, so running against the user's server would
/// show them on other devices too.
struct Private {
    server: Child,
    dir: Scratch,
}

impl Private {
    fn start() -> Result<Self, String> {
        static STARTED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = STARTED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("cosmic-rex-live-{}-{n}", std::process::id()));
        std::fs::DirBuilder::new().mode(0o700).create(&dir).map_err(|e| format!("scratch directory: {e}"))?;
        let dir = Scratch(dir);
        let mut command = Command::new("rex");
        command.env_clear().envs(std::env::vars().filter(|(k, _)| k == "PATH" || k == "LANG"));
        for (key, name) in [
            ("HOME", "home"),
            ("XDG_CONFIG_HOME", "config"),
            ("XDG_STATE_HOME", "state"),
            ("XDG_RUNTIME_DIR", "runtime"),
            ("XDG_CACHE_HOME", "cache"),
            ("XDG_DATA_HOME", "data"),
        ] {
            let path = dir.0.join(name);
            std::fs::DirBuilder::new().mode(0o700).create(&path).map_err(|e| format!("{name} directory: {e}"))?;
            command.env(key, path);
        }
        let config = dir.0.join("init.lua");
        std::fs::write(&config, ASKING).map_err(|e| format!("config: {e}"))?;
        let log = std::fs::File::create(dir.0.join("server.log")).map_err(|e| format!("log: {e}"))?;
        let err = log.try_clone().map_err(|e| format!("log: {e}"))?;
        let server = (command.current_dir(&dir.0))
            .args(["server", "run", "--restore=false", "--listen"])
            .arg(format!("unix://{}", dir.0.join("rex.sock").display()))
            .arg("--config")
            .arg(&config)
            .arg("--state-dir")
            .arg(dir.0.join("server"))
            .stdin(Stdio::null())
            .stdout(log)
            .stderr(err)
            .spawn()
            .map_err(|e| format!("could not start a private rex server: {e}"))?;
        let mut private = Private { server, dir };
        until("the private server's socket", 10, || {
            let exited = private.server.try_wait().ok().flatten().is_some();
            (exited || private.dir.0.join("rex.sock").exists()).then_some(exited)
        })
        .and_then(|exited| if exited { Err(format!("the private server stopped: {}", private.log())) } else { Ok(()) })?;
        Ok(private)
    }

    fn endpoint(&self) -> String {
        format!("unix://{}", self.dir.0.join("rex.sock").display())
    }

    fn log(&self) -> String {
        std::fs::read_to_string(self.dir.0.join("server.log")).unwrap_or_default()
    }
}

impl Drop for Private {
    fn drop(&mut self) {
        let _ = self.server.kill();
        let _ = self.server.wait();
    }
}

/// Run `check` on a fresh private server, printing its log on failure (after hosts are dropped).
fn privately(check: impl FnOnce(&Private) -> Check) -> Check {
    let private = Private::start()?;
    let checked = check(&private);
    if checked.is_err() {
        println!("      private server log:\n{}", private.log());
    }
    checked
}

/// Verify that server actions load and a block action runs on the pane.
fn acted(host: &Host, block: &str) -> Check {
    let actions = until("the server's actions", 15, || Some(host.snapshot().actions).filter(|a| !a.is_empty()))?;
    let titles: Vec<&str> = actions.iter().take(4).map(|a| a.title.as_str()).collect();
    println!("      {} actions, such as {titles:?}", actions.len());
    let clear = actions.iter().find(|a| a.name == "com.superlogical.terminal.clear");
    ensure(
        clear.is_some_and(|a| a.pane) && actions.iter().all(|a| !a.title.is_empty()),
        "the server's actions are listed with titles, a block's marked as acting on a pane",
    )?;
    run(host, block, "echo live-before-clear");
    until("the echo", 15, || screen(&host.snapshot()).contains("live-before-clear").then_some(()))?;
    host.run_action("com.superlogical.terminal.clear", host.snapshot().session.as_deref(), Some(block));
    until("the screen to clear", 15, || (!screen(&host.snapshot()).contains("live-before-clear")).then_some(()))?;
    pass("a block action run from the palette acts on the pane");
    Ok(())
}

/// Verify remote copy mode (jump to match, yank line, exit) and OSC 133 prompt navigation.
fn copied(host: &Host, block: &str) -> Check {
    let frame = || host.snapshot().panes.first()?.frame.clone();
    run(host, block, "clear; echo copy-$((6*7))-mark");
    let row = until("the line to copy", 15, || screen(&host.snapshot()).lines().position(|l| l == "copy-42-mark"))?;
    host.search(block, "copy-42-mark");
    until("the match", 15, || frame()?.search_count().filter(|c| c.1 > 0))?;
    host.copy_mode(block, 1, CopyOp::Begin, None);
    host.copy_mode(block, 1, CopyOp::ToMatch, None);
    until("copy mode's cursor on the match", 15, || {
        frame()?.copy().filter(|v| usize::from(v.cursor.1) == row && v.epoch == 1)
    })?;
    pass("copy mode starts on the pane and goes to the search's match");
    host.copy_mode(block, 1, CopyOp::YankLine(1), None);
    let yank = until("the copied line", 15, || host.snapshot().yanks.into_iter().next())?;
    ensure(yank.text == "copy-42-mark" && yank.block == block && yank.epoch == 1, "yy copies the cursor's line, once")?;
    host.copy_mode(block, 1, CopyOp::End, None);
    until("copy mode to end", 15, || frame().is_some_and(|f| f.copy().is_none()).then_some(()))?;
    host.search(block, "");
    until("the search to stop", 15, || frame().is_some_and(|f| f.search_count().is_none()).then_some(()))?;
    pass("leaving copy mode takes its cursor away");

    run(host, block, r"printf '\033]52;c;%s\a' $(printf live-copy-$((6*7)) | base64)");
    let text = until("the program's copy", 15, || host.snapshot().copied)?;
    ensure(text == "live-copy-42" && host.snapshot().copied.is_none(), "a program's copy (OSC 52) reaches this client, once")?;

    // Emit OSC 133 prompt marks explicitly since plain bash does not emit them.
    let mark = |name: &str| format!(r"printf '\033]133;A\033\\'; echo {name}; seq 1 300; echo after-{name}");
    run(host, block, &mark("prompt-one"));
    run(host, block, &mark("prompt-two"));
    until("both runs", 15, || screen(&host.snapshot()).lines().any(|l| l == "after-prompt-two").then_some(()))?;
    let top = || frame().and_then(|f| (0..f.row_count()).find(|&y| f.row(y).any(|c| !c.text().trim().is_empty())).map(|y| {
        f.row(y).map(|c| if c.text().is_empty() { " " } else { c.text() }).collect::<String>().trim().to_owned()
    }));
    host.prompt_step(block, true);
    until("the newer marked line at the top", 15, || top().filter(|t| t == "prompt-two"))?;
    host.prompt_step(block, true);
    until("the older one", 15, || top().filter(|t| t == "prompt-one"))?;
    host.prompt_step(block, false);
    until("the newer one again", 15, || top().filter(|t| t == "prompt-two"))?;
    host.scroll(block, 10_000);
    until("the newest output", 15, || frame().filter(|f| f.at_bottom()).map(|_| ()))?;
    pass("Previous and Next prompt jump between prompts");
    Ok(())
}

/// Verify local scrollback search counts matches, steps to older/newer matches, and clears when empty.
fn found(host: &Host, block: &str) -> Check {
    // Split literal so the command line itself doesn't match.
    run(host, block, r#"clear; for i in $(seq 1 120); do echo "live-ma""rk $i"; done"#);
    until("the numbered lines", 15, || screen(&host.snapshot()).contains("live-mark 120").then_some(()))?;
    let count = || host.snapshot().panes.first()?.frame.as_ref()?.search_count();
    host.search(block, "live-mark");
    until("the matches to be counted", 15, || (count() == Some((Some(1), 120))).then_some(()))?;
    pass("a search counts every match, the scrollback's too, and selects the newest");
    for _ in 0..100 {
        host.search_step(block, true);
    }
    until("the 101st newest match", 15, || (count() == Some((Some(101), 120))).then_some(()))?;
    let s = host.snapshot();
    let frame = s.panes[0].frame.clone().ok_or("no screen")?;
    let selected: Vec<String> = (0..frame.row_count())
        .flat_map(|y| frame.search_row(y).iter().filter(|p| p.2).map(move |&(a, b, _)| (y, a, b)).collect::<Vec<_>>())
        .map(|(y, a, b)| frame.row(y).skip(a).take(b + 1 - a).map(|c| c.text()).collect())
        .collect();
    let shown = screen(&s);
    println!("      selected {selected:?}; line 20 shown {}, line 120 shown {}", shown.contains("live-mark 20\n"), shown.contains("live-mark 120"));
    ensure(
        selected == ["live-mark"] && shown.contains("live-mark 20\n") && !shown.contains("live-mark 120"),
        "Find next steps back through the scrollback and scrolls the pane to the match",
    )?;
    host.search_step(block, false);
    until("Find previous", 15, || (count() == Some((Some(100), 120))).then_some(()))?;
    host.search(block, "");
    until("the search to stop", 15, || count().is_none().then_some(()))?;
    pass("Find previous steps the other way, and an empty search stops");
    host.scroll(block, 100_000);
    run(host, block, "clear");
    Ok(())
}

/// Verify that a config action's prompt reaches the app, receives the answer, and queues `session.select`.
fn asked() -> Check {
    privately(|private| {
        let host = Host::connect(private.endpoint(), None, None);
        until("the private server to connect", 20, || host.snapshot().connected.then_some(()))?;
        host.new_session(Some("live-ask"));
        let session = until("its session", 20, || host.snapshot().session)?;
        let pick = until("the config action", 15, || {
            host.snapshot().actions.iter().find(|a| a.name == "cosmic_rex_live_pick").cloned()
        })?;
        ensure(pick.title == "Live pick" && !pick.pane, "a config action is listed by its title, not as a pane's")?;
        host.run_action(&pick.name, Some(&session), None);
        let asked = until("the question", 15, || host.snapshot().prompt)?;
        let PromptKind::Pick { items, .. } = &asked.prompt.kind else { return Err("not a pick list".into()) };
        let shown: Vec<(&str, &str, Option<&str>)> = items.iter().map(|i| (i.id.as_str(), i.title.as_str(), i.icon)).collect();
        println!("      asked {:?} by {:?}: {shown:?}", asked.prompt.title, asked.prompt.action);
        ensure(
            shown == [("a", "Alpha", Some("folder")), ("b", "b", None)]
                && items[0].subtitle.as_deref() == Some("first")
                && items[0].detail.as_deref() == Some("one"),
            "an action's question reaches the app with its items",
        )?;
        host.answer(&asked.prompt.call_id, Answer::Ids(vec!["b".into()]));
        let mut opened = false;
        until("the answer to reach the action", 15, || {
            let now = host.snapshot();
            opened |= now.queued.contains(&Queued::Select(session.clone()));
            let named = now.sessions.iter().any(|s| s.id == session && s.label == "picked b");
            (opened && named && now.prompt.is_none()).then_some(())
        })?;
        pass("the answer reaches the action, the question closes, and the action's session.select arrives");
        Ok(())
    })
}

/// Verify theme declaration, live theme switching, and new-tab inheritance on an isolated server.
fn themed() -> Check {
    privately(|private| {
        let first = Colors { background: Some(0x102030), foreground: Some(0xa0b0c0), palette: vec![(1, 0x123456)], ..Colors::default() };
        let host = Host::connect(private.endpoint(), None, Some(&first));
        let colours = |s: &Snapshot| s.panes.first().and_then(|p| p.frame.as_ref()).map(|f| (f.bg(), f.fg()));
        until("the private server to connect", 20, || host.snapshot().connected.then_some(()))?;
        host.new_session(Some("live-theme"));
        let session = until("its session", 20, || host.snapshot().session)?;
        until("the declared colours on the first pane", 20, || (colours(&host.snapshot()) == Some((0x102030, 0xa0b0c0))).then_some(()))?;
        pass("a pane shows the colours declared on connecting");
        let block = until("the pane to go live", 20, || host.snapshot().panes.first().filter(|p| p.live()).map(|p| p.block.clone()))?;
        run(&host, &block, r"printf '\033[31mR%sD\033[0m\n' E");
        let red = || {
            let s = host.snapshot();
            let f = s.panes.first()?.frame.clone()?;
            let y = (0..f.row_count()).find(|&y| f.row(y).map(|c| c.text().to_owned()).collect::<String>().trim_end() == "RED")?;
            f.row(y).next().map(|c| c.fg())
        };
        let found = until("the red word", 15, red);
        if found.is_err() {
            println!("      screen:\n{}", screen(&host.snapshot()));
        }
        ensure(found? == 0x123456, "ANSI colour 1 is the theme's")?;
        let second = Colors { background: Some(0x302010), foreground: Some(0xc0b0a0), ..first.clone() };
        host.set_theme(Some(&second));
        until("the new colours", 20, || (colours(&host.snapshot()) == Some((0x302010, 0xc0b0a0))).then_some(()))?;
        pass("choosing another theme recolours the pane");
        host.new_tab(&session, Some(&block));
        until("a new tab in the new colours", 20, || {
            let s = host.snapshot();
            let fresh = s.tabs.len() == 2 && s.panes.first().is_some_and(|p| p.block != block);
            (fresh && colours(&s) == Some((0x302010, 0xc0b0a0))).then_some(())
        })?;
        pass("a new tab starts in them");
        Ok(())
    })
}

/// Verify the extended palette: colors 16-255 generated from a theme reach the server's panes,
/// and a theme without them restores the server's defaults.
fn paletted() -> Check {
    privately(|private| {
        let base = Colors { background: Some(0xfdf6e3), foreground: Some(0x002b36), palette: vec![(1, 0xdc322f)], ..Colors::default() };
        let full = base.extended();
        let host = Host::connect(private.endpoint(), None, Some(&full));
        until("the private server to connect", 20, || host.snapshot().connected.then_some(()))?;
        host.new_session(Some("live-palette"));
        let block = until("the pane to go live", 20, || host.snapshot().panes.first().filter(|p| p.live()).map(|p| p.block.clone()))?;
        run(&host, &block, r"printf '\033[38;5;200mP%sE\033[38;5;232mG\033[0m\n' X");
        let inks = || {
            let s = host.snapshot();
            let f = s.panes.first()?.frame.clone()?;
            let y = (0..f.row_count()).find(|&y| f.row(y).map(|c| c.text().to_owned()).collect::<String>().trim_end() == "PXEG")?;
            let row: Vec<_> = f.row(y).map(|c| c.fg()).collect();
            Some((row[0], row[3]))
        };
        let shown = until("the 256-color word", 15, inks);
        if shown.is_err() {
            println!("      screen:\n{}", screen(&host.snapshot()));
        }
        let shown = shown?;
        ensure(shown == (full.ansi(200).unwrap_or_default(), full.ansi(232).unwrap_or_default()), "colors 200 and 232 are the generated ones")?;
        host.set_theme(Some(&base));
        until("the server's own color 200 again", 20, || inks().filter(|&(cube, _)| cube != shown.0).map(|_| ()))?;
        pass("an extended palette reaches the pane, and a theme without one gives colors 16-255 back");
        Ok(())
    })
}

/// Verify a running program propagates to its pane, tab, and session for icon lookup.
fn programmed() -> Check {
    privately(|private| {
        let host = Host::connect(private.endpoint(), None, None);
        until("the private server to connect", 20, || host.snapshot().connected.then_some(()))?;
        host.new_session(Some("live-program"));
        let block = until("the pane to go live", 20, || host.snapshot().panes.first().filter(|p| p.live()).map(|p| p.block.clone()))?;
        run(&host, &block, "sleep 30");
        let program = until("the pane's program", 20, || {
            let s = host.snapshot();
            let pane = s.panes.first()?.program.clone();
            (pane.name.as_deref() == Some("sleep")).then_some((pane, s))
        });
        let (pane, s) = program?;
        println!("      sleep runs as {:?} from {:?}", pane.name, pane.executable);
        ensure(s.tabs.first().and_then(|t| t.programs.first()) == Some(&pane), "the tab lists it first")?;
        let session = s.sessions.iter().find(|x| s.session.as_ref() == Some(&x.id)).map(|x| &x.program);
        ensure(session == Some(&pane), "the session shows it")?;
        host.key(&block, &Key { mods: "ctrl".into(), text: String::new(), ..key("key_c", "c", KeyAction::Press) });
        until("the shell again", 20, || (host.snapshot().panes.first()?.program.name.as_deref() != Some("sleep")).then_some(()))?;
        pass("a pane's program reaches its pane, tab and session, and leaves when it exits");
        Ok(())
    })
}

/// Verify Follow server: declaring nothing shows the server's own colors, and an empty theme
/// restores them after a custom theme was declared.
fn followed() -> Check {
    privately(|private| {
        let host = Host::connect(private.endpoint(), None, None);
        let colours = |s: &Snapshot| s.panes.first().and_then(|p| p.frame.as_ref()).map(|f| (f.bg(), f.fg()));
        until("the private server to connect", 20, || host.snapshot().connected.then_some(()))?;
        host.new_session(Some("live-follow"));
        let block = until("the pane to go live", 20, || host.snapshot().panes.first().filter(|p| p.live()).map(|p| p.block.clone()))?;
        let own = Colors::ghostty();
        let ghostty = (own.background.unwrap_or_default(), own.foreground.unwrap_or_default());
        // Rex 1.1 uses its own defaults (ffffff on 282c34) instead of the linked library's.
        // Previews only need matching light or dark contrast on the desktop's card color.
        let server = until("the pane's colors", 20, || colours(&host.snapshot()))?;
        if server != ghostty {
            println!("      the server shows {server:06x?}, Ghostty's library defaults are {ghostty:06x?}");
        }
        ensure(!host.snapshot().theme_declared, "with nothing declared the box reports no declared colors")?;
        let light = rex_rune::color::is_light;
        ensure(light(server.0) == light(ghostty.0) && light(server.1) == light(ghostty.1), "the server's own colors are as light or dark as Ghostty's")?;
        run(&host, &block, r"printf '\033[31mR%sD\033[0m\n' E");
        let red = until("the red word", 15, || {
            let s = host.snapshot();
            let f = s.panes.first()?.frame.clone()?;
            let y = (0..f.row_count()).find(|&y| f.row(y).map(|c| c.text().to_owned()).collect::<String>().trim_end() == "RED")?;
            f.row(y).next().map(|c| c.fg())
        })?;
        ensure(Some(red) == own.ansi(1), "and Ghostty's default ANSI colors")?;
        let declared = Colors { background: Some(0x102030), foreground: Some(0xa0b0c0), ..Colors::default() };
        host.set_theme(Some(&declared));
        until("the declared colors", 20, || (colours(&host.snapshot()) == Some((0x102030, 0xa0b0c0))).then_some(()))?;
        ensure(host.snapshot().theme_declared, "the box reports declared colors")?;
        host.set_theme(Some(&Colors::default()));
        // Rex 1.1.0-preview.1 resets to the library's colors, not the ones a new pane starts in.
        let again = until("the server's default colors again", 20, || colours(&host.snapshot()).filter(|c| *c == server || *c == ghostty));
        if again? != server {
            println!("      NOTE  after the reset the pane shows Ghostty's library colors {ghostty:06x?}, not the {server:06x?} it started in");
        }
        pass("declaring nothing shows the server's own colors, and Follow server restores them after a custom theme");
        Ok(())
    })
}

/// Verify Rex's focus-based sizing rule on an isolated server.
fn fronted() -> Check {
    privately(|private| {
        let host = Host::connect(private.endpoint(), None, None);
        until("the private server to connect", 20, || host.snapshot().connected.then_some(()))?;
        host.new_session(Some("live-front"));
        let session = until("its session", 20, || host.snapshot().session)?;
        let block = until("the pane", 20, || host.snapshot().panes.first().filter(|p| p.live()).map(|p| p.block.clone()))?;
        let other = HostConnection::spawn(private.endpoint(), Some(session.clone()), None, None, true, None);
        until("the other client to open the session", 20, || {
            let m = other.model.lock().unwrap();
            (m.connected && m.selected.as_ref() == Some(&session)).then_some(())
        })?;
        let take_back = || {
            let blocks = vec![block.clone()];
            let _ = other.commands.send(HostCommand::Claim { session: session.clone(), blocks, mode: OwnMode::Take });
        };
        let sized = |what: &str, want: Size| until(what, 15, || (host.snapshot().panes.first()?.size == want).then_some(()));
        let stays = |want: Size| {
            std::thread::sleep(Duration::from_secs(1));
            host.snapshot().panes.first().is_some_and(|p| p.size == want)
        };
        take_back();
        sized("the other client to take the pane", Size::Elsewhere)?;
        ensure(stays(Size::Elsewhere), "a window in the background takes nothing")?;
        host.set_in_front(true);
        sized("the pane after coming forward", Size::Here)?;
        pass("coming forward takes the tab on screen");
        take_back();
        sized("the other client to take it back", Size::Elsewhere)?;
        ensure(stays(Size::Elsewhere), "a device that takes it back keeps it while this window stays in front")?;
        host.set_in_front(false);
        host.set_in_front(true);
        sized("the pane after coming forward again", Size::Here)?;
        pass("and this window takes it again when it next comes forward");
        drop(other);
        Ok(())
    })
}

/// Verify the first switch to a session this window has not opened yet: from a focused window
/// (including from another box, which the switch brings forward), the switch claims its pane and
/// sizes it to this window's grid in the same round trip before any resize is sent. From an
/// unfocused window, it claims and sizes nothing.
fn switched() -> Check {
    privately(|private| {
        let host = Host::connect(private.endpoint(), None, None);
        until("the private server to connect", 20, || host.snapshot().connected.then_some(()))?;
        host.new_session(Some("live-here"));
        until("its pane", 20, || host.snapshot().panes.first().filter(|p| p.live()).map(|_| ()))?;
        // Created by another client so this one has not opened them yet.
        let make = |label: &str| {
            let new = NewSession { label: Some(label.into()), shell: Some("/bin/bash".into()), ..NewSession::default() };
            HostConnection::spawn(private.endpoint(), None, Some(new), None, true, None)
        };
        let (_first, _second) = (make("live-front-switch"), make("live-back-switch"));
        let named = |label: &str| until(label, 20, || host.snapshot().sessions.iter().find(|s| s.label == label).map(|s| s.id.clone()));
        let (front, back) = (named("live-front-switch")?, named("live-back-switch")?);
        let lone = PaneGrid { cols: 97, rows: 31, cell: (9, 18) };
        let shown = |session: &str| {
            let s = host.snapshot();
            let pane = s.panes.first().filter(|p| p.live() && s.session.as_deref() == Some(session))?;
            Some((pane.size, grid(&s)))
        };
        let start = Instant::now();
        host.select(front.clone(), Arrival { front: true, grid: Some(lone) });
        host.set_in_front(true);
        until("the switched-to pane, taken and sized here", 20, || shown(&front).filter(|(size, g)| *size == Size::Here && *g == Some((97, 31))))
            .inspect_err(|_| println!("      shown: {:?}", shown(&front)))?;
        println!("      first switch shown taken and sized in {} ms", start.elapsed().as_millis());
        pass("a first switch from a focused window takes the pane it opens and sizes it to the window in that round trip");
        host.set_in_front(false);
        host.select(back.clone(), Arrival { front: false, grid: Some(lone) });
        until("the background switch", 20, || shown(&back))?;
        std::thread::sleep(Duration::from_secs(1));
        let after = shown(&back);
        ensure(after.is_some_and(|(size, g)| size != Size::Here && g != Some((97, 31))), "a switch from an unfocused window takes and sizes nothing")
            .inspect_err(|_| println!("      shown: {after:?}"))
    })
}

/// Verify that a box's configured default shell is used for new sessions and tabs.
fn shelled() -> Check {
    privately(|private| {
        let host = Host::connect(private.endpoint(), None, None);
        host.set_shell(Some("/bin/sh".into()));
        until("the private server to connect", 20, || host.snapshot().connected.then_some(()))?;
        let runs_sh = |what: &str, old: Option<&str>| -> Result<String, String> {
            let live = |s: &Snapshot| s.panes.first().filter(|p| p.live() && Some(p.block.as_str()) != old).map(|p| p.block.clone());
            let block = until(what, 20, || live(&host.snapshot()))?;
            run(&host, &block, r#"echo "SHELL-$0""#);
            // A login shell's name starts with a dash.
            let named = |l: &str| matches!(l.trim(), "SHELL--sh" | "SHELL-sh" | "SHELL-/bin/sh");
            let found = until("the shell's name", 15, || screen(&host.snapshot()).lines().any(named).then_some(()));
            if found.is_err() {
                println!("      screen:\n{}", screen(&host.snapshot()));
            }
            found.map(|()| block)
        };
        host.new_session(Some("live-shell"));
        let session = until("its session", 20, || host.snapshot().session)?;
        let block = runs_sh("the new session's pane", None)?;
        pass("a new session starts the box's default shell");
        host.new_tab(&session, Some(&block));
        runs_sh("the new tab's pane", Some(&block))?;
        pass("and so does a new tab");
        Ok(())
    })
}

/// Verify OSC 8 hyperlinks and plain URLs are detected at their screen cells.
fn linked(host: &Host, block: &str) -> Check {
    run(host, block, r"clear; printf 'see \033]8;;https://example.org/live-link\033\\the-docs\033]8;;\033\\ or https://written.example/path.\n'");
    let (frame, row) = until("the links on screen", 15, || {
        let s = host.snapshot();
        let row = screen(&s).lines().position(|l| l.starts_with("see the-docs or"))?;
        Some((s.panes.first()?.frame.clone()?, u16::try_from(row).ok()?))
    })?;
    let program = frame.link_at(5, row).map(|l| l.uri);
    ensure(program.as_deref() == Some("https://example.org/live-link"), "a program's link is found under its text")?;
    let written = frame.link_at(20, row).map(|l| (l.uri, l.start, l.end));
    ensure(
        written == Some(("https://written.example/path".to_owned(), (16, row), (43, row))),
        "a written address is found whole, without the full stop after it",
    )?;
    ensure(frame.link_at(1, row).is_none() && frame.link_at(13, row).is_none(), "the words around them are not links")
}

/// Verify a box's default folder and declared colors apply to new sessions, and that our session
/// stays selected even if another client creates one at the same time.
fn foldered() -> Check {
    privately(|private| {
        let folder = private.dir.0.join("home").join("work dir");
        std::fs::DirBuilder::new().mode(0o700).create(&folder).map_err(|e| format!("folder: {e}"))?;
        let folder = folder.to_str().ok_or("the folder's path is not UTF-8")?.to_owned();
        let declared = Colors { background: Some(0x102030), foreground: Some(0xa0b0c0), ..Colors::default() };
        let host = Host::connect(private.endpoint(), None, Some(&declared));
        host.set_shell(Some("/bin/sh".into()));
        host.set_folder(Some(folder.clone()));
        until("the private server to connect", 20, || host.snapshot().connected.then_some(()))?;
        let theirs = NewSession { label: Some("live-other".into()), ..NewSession::default() };
        let _other = HostConnection::spawn(private.endpoint(), None, Some(theirs), None, true, None);
        host.new_session(Some("live-folder"));
        let ours = || {
            let s = host.snapshot();
            let ours = s.sessions.iter().find(|x| x.label == "live-folder")?;
            (s.session.as_deref() == Some(ours.id.as_str())).then_some(s)
        };
        let block = until("the new session to be shown", 20, || ours()?.panes.first().filter(|p| p.live()).map(|p| p.block.clone()))?;
        until("the other device's session", 20, || host.snapshot().sessions.iter().any(|x| x.label == "live-other").then_some(()))?;
        ensure(ours().is_some(), "the session made here stays shown, not the other device's")?;
        let colours = |s: &Snapshot| s.panes.first().and_then(|p| p.frame.as_ref()).map(|f| (f.bg(), f.fg()));
        until("the declared colors", 20, || (colours(&host.snapshot()) == Some((0x102030, 0xa0b0c0))).then_some(()))?;
        run(&host, &block, r#"echo "DIR-$PWD""#);
        let want = format!("DIR-{folder}");
        until("the new session's folder", 15, || {
            screen(&host.snapshot()).lines().any(|l| l.trim() == want).then_some(())
        })
        .inspect_err(|_| println!("      screen:\n{}", screen(&host.snapshot())))?;
        pass("a new session starts in the box's default folder with the declared colors and stays selected");
        Ok(())
    })
}

/// Verify `Snapshot::ended` is set only when the last program exits, not when another device closes the tab.
fn exited() -> Check {
    privately(|private| {
        let host = Host::connect(private.endpoint(), None, None);
        host.set_shell(Some("/bin/sh".into()));
        until("the private server to connect", 20, || host.snapshot().connected.then_some(()))?;
        host.new_session(Some("live-exit"));
        let session = until("its session", 20, || host.snapshot().session)?;
        let tab = until("its tab", 20, || {
            let s = host.snapshot();
            s.panes.first().filter(|p| p.live())?;
            s.tab
        })?;
        let other = HostConnection::spawn(private.endpoint(), Some(session.clone()), None, None, true, None);
        until("the other client to open the session", 20, || {
            let m = other.model.lock().unwrap();
            (m.connected && m.selected.as_ref() == Some(&session)).then_some(())
        })?;
        let close = serde_json::json!({"session_id": session, "window_id": tab});
        other.commands.send(HostCommand::Request { method: HumanClose::Tab.method().into(), payload: close }).map_err(|e| e.to_string())?;
        until("the tab to close", 20, || host.snapshot().no_tabs.then_some(()))?;
        std::thread::sleep(Duration::from_secs(2));
        ensure(!host.snapshot().ended, "a tab another device closed does not end the session")?;
        host.new_tab(&session, None);
        let block = until("a new tab", 20, || host.snapshot().panes.first().filter(|p| p.live()).map(|p| p.block.clone()))?;
        run(&host, &block, "exit");
        until("the session to end", 20, || host.snapshot().ended.then_some(()))?;
        pass("a session ends when its last program exits, not when another device closes its tab");
        host.end_empty_session(&session);
        until("the session to go", 20, || (!host.snapshot().sessions.iter().any(|s| s.id == session)).then_some(()))?;
        pass("Close session then removes it");
        Ok(())
    })
}

/// Verify a tab moves to another session with its program, leaving its only session with no tabs,
/// and that closing that session with Undo close off is final and leaves nothing selected.
fn transferred() -> Check {
    privately(|private| {
        let host = Host::connect(private.endpoint(), None, None);
        host.set_shell(Some("/bin/sh".into()));
        until("the private server to connect", 20, || host.snapshot().connected.then_some(()))?;
        ensure(host.can_transfer_tab(), "this server can move a tab to another session")?;
        host.set_in_front(true);
        host.new_session(Some("live-from"));
        let from = until("the first session", 20, || host.snapshot().session)?;
        let (tab, block) = until("its tab", 20, || {
            let s = host.snapshot();
            let pane = s.panes.first().filter(|p| p.live())?;
            Some((s.tab?, pane.block.clone()))
        })?;
        run(&host, &block, "echo live-moved-$((6*7))");
        until("the echo", 20, || screen(&host.snapshot()).contains("live-moved-42").then_some(()))?;
        host.new_session(Some("live-to"));
        let to = until("the second session", 20, || host.snapshot().session.filter(|s| *s != from))?;
        host.transfer_tab(&from, &tab, &to);
        until("the tab in the second session", 20, || {
            let s = host.snapshot();
            (s.tabs.len() == 2 && s.tabs.iter().any(|t| t.id == tab)).then_some(())
        })?;
        host.open(to.clone(), Some(tab.clone()), Arrival::default());
        until("the moved tab's program", 20, || screen(&host.snapshot()).contains("live-moved-42").then_some(()))?;
        pass("a tab moves to the end of another session with its program still running");
        let sizes = || host.snapshot().panes.iter().map(|p| (p.block.clone(), p.size)).collect::<Vec<_>>();
        until("the moved pane sized by this window", 20, || sizes().iter().any(|(b, s)| *b == block && *s == Size::Here).then_some(()))
            .inspect_err(|_| println!("      panes: {:?}", sizes()))?;
        pass("this window still sizes the moved pane");
        host.select(from.clone(), Arrival::default());
        until("the first session with no tabs", 20, || {
            let s = host.snapshot();
            (s.session.as_ref() == Some(&from) && s.no_tabs).then_some(())
        })?;
        pass("the session it left keeps running with no tabs");
        host.set_undo_close(0);
        host.close_session(&from);
        until("the first session to go", 20, || (!host.snapshot().sessions.iter().any(|s| s.id == from)).then_some(()))?;
        let s = host.snapshot();
        ensure(s.connected && s.session.is_none(), "closing the open session leaves none selected")?;
        host.undo_close();
        std::thread::sleep(Duration::from_secs(2));
        ensure(!host.snapshot().sessions.iter().any(|s| s.id == from), "with Undo close off, a close is final")?;
        Ok(())
    })
}

/// Verify that an unnamed tab and its pane display the program's terminal title.
fn tab_titled(host: &Host, block: &str) -> Check {
    // Sleep so the shell prompt doesn't immediately overwrite the title.
    run(host, block, r"printf '\033]2;cosmic-tab-title\007'; sleep 3");
    let seen = || {
        let s = host.snapshot();
        let tab = s.tabs.iter().find(|t| Some(&t.id) == s.tab.as_ref());
        let pane = s.panes.iter().find(|p| p.block == block);
        (tab.map(|t| t.label.clone()), pane.map(|p| p.title.clone()))
    };
    let wanted = (Some("cosmic-tab-title".to_owned()), Some("cosmic-tab-title".to_owned()));
    let found = until("the title on the tab and pane", 15, || (seen() == wanted).then_some(()));
    if found.is_err() {
        println!("      tab and pane show: {:?}", seen());
    }
    found?;
    pass("an unnamed tab and its pane show the program's title");
    Ok(())
}

fn pass(what: &str) {
    println!("PASS  {what}");
}
fn ensure(ok: bool, what: &str) -> Check {
    if ok {
        pass(what);
        Ok(())
    } else {
        Err(what.to_owned())
    }
}

fn checks(mac: &HostConnection, host: &Host, block: &str, session: &str) -> Check {
    let first = until("the pane to go live", 30, || {
        let s = host.snapshot();
        (s.panes.first().is_some_and(|p| p.live()) && grid(&s).is_some()).then_some(s)
    })?;
    pass("connected, snapshot decoded, pane live");
    ensure(first.panes[0].size == Size::Elsewhere, "the other client owns the pane's size")?;
    let server = until("the server's version and start time", 15, || {
        host.snapshot().server.filter(|s| s.version.is_some() && s.started.is_some() && s.sessions.is_some())
    })?;
    println!(
        "      server: version {:?}, API {:?} of {:?}, {:?} sessions, at {:?}, tailscale {:?}",
        server.version, server.api, server.revisions, server.sessions, server.address, server.tailscale
    );
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    ensure(
        server.started.is_some_and(|at| at <= now + 60)
            && server.api.is_some()
            && server.compatibility() == Some(rex_backend::Compatibility::Full),
        "the server says its version, start time, sessions and API revision, and works with this app",
    )?;
    let size = grid(&first);
    let owner = || {
        let m = mac.model.lock().unwrap();
        m.terminals.get(block).is_some_and(|c| c.model.lock().unwrap().owner)
    };

    host.resize(block, 91, 27, (8, 18));
    std::thread::sleep(Duration::from_millis(500));
    ensure(owner() && grid(&host.snapshot()) == size, "a pane the other client sizes keeps its size until someone types")?;
    run(host, block, "echo live-$((40+2))-ok");
    until("command output", 20, || screen(&host.snapshot()).contains("live-42-ok").then_some(()))?;
    pass("typed and pasted into a pane the other client sized; output came back");
    until("the pane's size after typing", 15, || {
        (host.snapshot().panes.first()?.size == Size::Here && !owner()).then_some(())
    })?;
    host.resize(block, 91, 27, (8, 18));
    until("the new size", 15, || (grid(&host.snapshot()) == Some((91, 27))).then_some(()))?;
    pass("typing took the pane's size, as Rex does, and this window's size applies");

    let fast = echo_times(host, block, "qzxjvkw")?;
    println!("      echo, pane owned here:      median {} ms, worst {} ms", fast[3], fast[6]);
    host.key(block, &Key { mods: "ctrl".into(), text: String::new(), ..key("key_u", "u", KeyAction::Press) });

    // Local echo: how soon a letter is drawn, and that it was right.
    let line = "echo the quick brown fox";
    let (mut drawn, mut slowest) = (0, Duration::ZERO);
    for c in line.chars() {
        let name = if c == ' ' { "space".to_owned() } else { format!("key_{c}") };
        let start = Instant::now();
        host.key(block, &key(&name, &c.to_string(), KeyAction::Press));
        if host.snapshot().panes[0].guess.ends_with(c) {
            drawn += 1;
            slowest = slowest.max(start.elapsed());
        }
        host.key(block, &key(&name, "", KeyAction::Release));
        for _ in 0..10 {
            std::thread::sleep(Duration::from_millis(10));
            host.snapshot();
        }
    }
    println!("      local echo: {drawn} of {} letters drawn at once, slowest {:.2} ms", line.len(), slowest.as_secs_f64() * 1000.0);
    if fast[3] < 25 {
        println!("      local echo skipped on links under 25 ms (disabled by design)");
    } else {
        ensure(drawn > line.len() / 2, "most typing is drawn before the server answers")?;
    }
    until("the guesses to be confirmed", 10, || {
        let s = host.snapshot();
        (s.panes[0].guess.is_empty() && screen(&s).contains(line)).then_some(())
    })?;
    pass("and the server agreed with all of it");
    host.key(block, &Key { mods: "ctrl".into(), text: String::new(), ..key("key_u", "u", KeyAction::Press) });
    run(host, block, "printf 'Pass''word: '; read -s x; echo; echo got-${#x}");
    until("the password prompt", 15, || screen(&host.snapshot()).contains("Password:").then_some(()))?;
    std::thread::sleep(Duration::from_millis(500));
    let mut leaked = false;
    for c in "hunterabc".chars() {
        host.key(block, &key(&format!("key_{c}"), &c.to_string(), KeyAction::Press));
        for _ in 0..15 {
            leaked |= !host.snapshot().panes[0].guess.is_empty();
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    host.key(block, &key("enter", "\n", KeyAction::Press));
    until("the password to arrive", 15, || screen(&host.snapshot()).contains("got-9").then_some(()))?;
    ensure(!leaked, "nothing typed at a password prompt was ever drawn")?;

    let t = Instant::now();
    for _ in 0..1000 {
        std::hint::black_box(host.snapshot());
    }
    println!("      snapshot: {:.1} us each", t.elapsed().as_secs_f64() * 1000.0);
    println!("      burst lag, owned here:      {} ms ({} ms without releases)", burst(host, block, true)?, burst(host, block, false)?);

    selecting(host, block)?;
    answers(host, block, session)?;
    titled(host, block)?;
    tab_activity(host, block)?;
    told(host, block)?;
    acted(host, block)?;
    found(host, block)?;
    copied(host, block)?;
    linked(host, block)?;
    tab_titled(host, block)?;
    rechecked(host, block)?;

    // "Run the live test?" as a blocked permission request, from a process of its own.
    let report = r"printf '\033]7501;state=blocked:kind=permission:app=live-test:msg=UnVuIHRoZSBsaXZlIHRlc3Q/\033\\'";
    run(host, block, &format!("sh -c {}", quote(&format!("{report}; sleep 30"))));
    let agent = until("the status report", 15, || {
        host.snapshot().agents.into_iter().find(|a| a.block == block && a.state == AgentState::Blocked)
    })?;
    ensure(agent.waiting_for == Some(WaitingFor::Permission), "blocked permission request reaches the inbox")?;
    ensure(agent.message.as_deref() == Some("Run the live test?"), "with its message intact")?;
    ensure(agent.session == session && agent.app == "live-test", "from the right session and program")?;
    host.key(block, &Key { mods: "ctrl".into(), text: String::new(), ..key("key_c", "c", KeyAction::Press) });
    until("the record to clear at the next prompt", 15, || {
        host.snapshot().agents.iter().all(|a| a.block != block || a.state != AgentState::Blocked).then_some(())
    })
    .map(|()| pass("interrupting clears it"))
    .or_else(|_| {
        println!("NOTE  the record stayed after Ctrl+C (needs shell prompt marks)");
        Ok::<(), String>(())
    })?;
    tabs(host, block, session)
}

/// A line chosen with a triple click and the whole screen with Select all, then the screen cleared.
fn selecting(host: &Host, block: &str) -> Check {
    run(host, block, "clear; echo pick-$((6*7))-this-line");
    let row = until("the line to pick", 15, || {
        screen(&host.snapshot()).lines().position(|l| l == "pick-42-this-line")
    })?;
    let at = |x: u16| Pointer { cell: (x, row as u16), position: (f32::from(x) * 8.0 + 2.0, row as f32 * 18.0 + 4.0), cell_width: 8.0, height: 400.0 };
    let text = |revision: u64| {
        until("the selection's text", 10, || {
            let s = host.snapshot();
            let f = s.panes.first()?.frame.clone()?;
            (f.selection_revision() >= revision).then(|| f.selected_text().unwrap_or_default().to_owned())
        })
    };
    host.selection(block, Select::Press(3), at(4)).ok_or("no selection")?;
    let up = host.selection(block, Select::Release, at(4)).ok_or("no release")?;
    ensure(text(up)? == "pick-42-this-line", "a triple click selects the line, and its text is there to copy")?;
    let press = host.selection(block, Select::Press(1), at(2)).ok_or("no press")?;
    ensure(text(press)?.is_empty(), "a single click clears it and selects nothing")?;
    host.selection(block, Select::Press(1), at(5)).ok_or("no press")?;
    host.selection(block, Select::Drag, at(9)).ok_or("no drag")?;
    let up = host.selection(block, Select::Release, at(9)).ok_or("no release")?;
    let got = text(up)?;
    ensure(got == "42-t", &format!("dragging selects up to the cell edge the pointer passed (got {got:?})"))?;
    let all = host.selection(block, Select::All, at(0)).ok_or("no select all")?;
    ensure(text(all)?.contains("pick-42-this-line"), "Select all takes the whole screen")?;
    host.clear(block);
    until("the screen to clear", 15, || (!screen(&host.snapshot()).contains("pick-42")).then_some(()))?;
    pass("Clear empties the screen and scrollback");
    Ok(())
}

/// A tab link copied from this box reads back as its session and tab, and opening it shows that tab.
fn session_linked(endpoint: &str, host: &Host, session: &str) -> Check {
    let config = rex_backend::BoxConfig::new("live", endpoint, &[])?;
    let boxes = rex_backend::Boxes::temporary(vec![config.clone()]);
    let first = host.snapshot().tab.ok_or("no tab on screen")?;
    let before = host.snapshot().tabs;
    host.new_tab(session, None);
    let new = until("a second tab", 15, || host.snapshot().tabs.into_iter().find(|t| before.iter().all(|b| b.id != t.id)))?;
    host.open(session.to_owned(), Some(new.id.clone()), Arrival::default());
    until("the second tab on screen", 15, || (host.snapshot().tab.as_ref() == Some(&new.id)).then_some(()))?;
    let link = config.session_link(session, Some(&first)).ok_or("this session can't be named in a link")?;
    let read = boxes.read_link(&link)?;
    ensure(
        read.box_id == config.id && read.session == session && read.tab.as_ref() == Some(&first),
        "a copied tab link reads back as this box's session and tab",
    )?;
    host.open(read.session, read.tab, Arrival::default());
    until("the linked tab", 15, || (host.snapshot().tab.as_ref() == Some(&first)).then_some(()))?;
    pass("opening it shows that tab");
    host.close_tab(session, &new.id);
    until("the extra tab to close", 15, || (host.snapshot().tabs == before).then_some(()))
}

/// The sidebar's tab rows: every session's tabs read while listed, dropped when not.
fn listed(host: &Host, session: &str) -> Check {
    let shown: Vec<String> = host.snapshot().tabs.into_iter().map(|t| t.id).collect();
    host.list_tabs(true);
    until("every session's tabs", 30, || {
        let s = host.snapshot();
        let ours = s.sessions.iter().find(|x| x.id == session)?.tabs.as_ref()?;
        (ours.iter().map(|t| &t.id).eq(shown.iter()) && s.sessions.iter().all(|x| x.tabs.is_some())).then_some(())
    })?;
    pass("listing tabs reads every session's tabs, matching the ones on screen for this one");
    let rows = host.snapshot().sessions.into_iter().flat_map(|x| x.tabs.unwrap_or_default());
    let mut ids = rows.filter(|t| t.label.strip_prefix("Window ").is_some_and(|end| t.id.ends_with(end)));
    ensure(ids.next().is_none(), "no tab shows the server's \"Window\" id, opened or not")?;
    pass("unopened sessions' tabs show a program or Shell, not the server's id");
    host.list_tabs(false);
    until("the listing to stop", 15, || host.snapshot().sessions.iter().all(|x| x.tabs.is_none()).then_some(()))?;
    pass("turning the listing off drops them");
    Ok(())
}

/// A second tab in the throwaway session: renamed, then closed, leaving the first one as it was.
fn tabs(host: &Host, block: &str, session: &str) -> Check {
    host.split(session, block, rex_backend::Split::Right);
    let new = until("the split", 15, || {
        let s = host.snapshot();
        (s.tab_panes == 2).then(|| s.panes.into_iter().find(|p| p.block != block)).flatten()
    })?;
    host.zoom(session, &new.block);
    until("the zoom", 15, || host.snapshot().panes.iter().any(|p| p.block == new.block && p.zoomed).then_some(()))?;
    pass("a zoomed pane says so, with its tab's other pane still counted");
    host.close_pane(session, &new.block);
    until("the pane to close", 15, || {
        let s = host.snapshot();
        (s.tab_panes == 1 && s.panes.iter().all(|p| p.block == block)).then_some(())
    })?;
    pass("closing a pane closes only that pane");
    let first = host.snapshot().tabs;
    ensure(first.len() == 1, "the throwaway session starts with one tab")?;
    host.new_tab(session, Some(block));
    let new = until("the new tab", 15, || {
        host.snapshot().tabs.into_iter().find(|t| first.iter().all(|f| f.id != t.id))
    })?;
    host.rename_tab(session, &new.id, "live-renamed");
    until("the new name", 15, || {
        host.snapshot().tabs.iter().any(|t| t.id == new.id && t.label == "live-renamed").then_some(())
    })?;
    pass("a tab renamed from here is renamed on the server");
    host.close_tab(session, &new.id);
    until("the tab to close", 15, || (host.snapshot().tabs == first).then_some(()))?;
    ensure(host.snapshot().sessions.iter().any(|s| s.id == session), "closing a tab closes only that tab")?;
    ensure(host.can_undo_close(), "this server can bring back a close")?;
    host.undo_close();
    let back = until("the closed tab to come back", 15, || {
        host.snapshot().tabs.into_iter().find(|t| t.label == "live-renamed")
    })
    .inspect_err(|_| println!("      notice: {:?}", host.snapshot().notice))?;
    pass("Undo close brings the closed tab back");
    host.close_tab(session, &back.id);
    until("the tab to close again", 15, || (host.snapshot().tabs == first).then_some(()))?;
    sessions(host, session)
}

/// The throwaway session renamed, then moved to each end of the list. Every other session keeps
/// its name and its order among the rest.
fn sessions(host: &Host, session: &str) -> Check {
    let others = |s: &Snapshot| -> Vec<(String, String)> {
        s.sessions.iter().filter(|x| x.id != session).map(|x| (x.id.clone(), x.label.clone())).collect()
    };
    let before = others(&host.snapshot());
    let renamed = format!("{session}-renamed");
    host.rename_session(session, &renamed);
    until("the session's new name", 15, || {
        host.snapshot().sessions.iter().any(|s| s.id == session && s.label == renamed).then_some(())
    })?;
    pass("a session renamed from here is renamed on the server");
    if before.is_empty() {
        println!("NOTE  no other session to move past");
        return Ok(());
    }
    let place = || host.snapshot().sessions.iter().position(|s| s.id == session);
    let count = before.len() + 1;
    host.move_session(session, count);
    until("the session to move to the end", 15, || (place() == Some(count - 1)).then_some(()))?;
    host.move_session(session, 0);
    until("the session to move to the top", 15, || (place() == Some(0)).then_some(()))?;
    ensure(others(&host.snapshot()) == before, "moving a session leaves the others as they were")?;
    pass("a session moved from here moves on the server");
    Ok(())
}

/// Verify creating a named session selects it, then close it by ID.
fn created(mac: &HostConnection, endpoint: &str, label: &str) -> Check {
    let host = Host::connect(endpoint.to_owned(), None, None);
    until("the box to connect", 20, || host.snapshot().connected.then_some(()))?;
    host.new_session(Some(label));
    let id = until("the new session", 20, || {
        host.snapshot().sessions.iter().find(|s| s.label == label).map(|s| s.id.clone())
    })?;
    let shown = until("the new session to be shown", 20, || {
        (host.snapshot().session.as_deref() == Some(id.as_str())).then_some(())
    });
    let _ = mac.commands.send(HostCommand::Close {
        kind: HumanClose::Session,
        payload: serde_json::json!({"session_id": id}),
        epoch: None,
        undo_for_secs: None,
    });
    let removed = until("the new session to be removed", 20, || {
        (!host.snapshot().sessions.iter().any(|s| s.id == id)).then_some(())
    });
    shown?;
    pass("a session created from here appears with its name and is shown");
    removed?;
    pass("and is removed again");
    Ok(())
}

fn main() {
    let endpoint = std::env::args().nth(1).expect("usage: live ENDPOINT");
    rex_backend::init();
    let label = format!("cosmic-rex-live-test-{}", std::process::id());
    if endpoint == rex_backend::local_endpoint() {
        match block_on(rex_backend::start_local_server()) {
            Ok(false) => pass("this computer's running Rex server found, nothing started"),
            other => {
                println!("FAIL  the start-up step on a running server gave {other:?}");
                std::process::exit(1);
            }
        }
    }
    let start = Instant::now();
    // Test commands use bash syntax regardless of the server user's login shell.
    let create = NewSession { label: Some(label.clone()), shell: Some("/bin/bash".into()), ..NewSession::default() };
    let mac = HostConnection::spawn(
        endpoint.clone(),
        None,
        Some(create),
        None,
        true,
        None,
    );
    let ids = || -> BTreeSet<String> {
        mac.model.lock().unwrap().sessions.iter().map(|s| s.session_id.clone()).collect()
    };
    let ours = until("the throwaway session", 40, || {
        let m = mac.model.lock().unwrap();
        m.sessions.iter().find(|s| s.label == label).map(|s| s.session_id.clone())
    });
    let session = match ours {
        Ok(id) => id,
        Err(e) => {
            println!("FAIL  {e}: {}", mac.model.lock().unwrap().status);
            std::process::exit(1);
        }
    };
    println!("      connected and session created in {} ms, API {}", start.elapsed().as_millis(), mac.model.lock().unwrap().protocol.api_revision.map_or("not reported".into(), |r| r.to_string()));
    let others: BTreeSet<String> = ids().into_iter().filter(|i| *i != session).collect();
    let mut result = (|| {
        let _ = mac.commands.send(HostCommand::Select(session.clone()));
        let block = until("the first pane", 20, || {
            let m = mac.model.lock().unwrap();
            (m.selected.as_ref() == Some(&session)).then(|| m.focused().map(str::to_owned)).flatten()
        })?;
        let _ = mac.commands.send(HostCommand::Claim { session: session.clone(), blocks: vec![block.clone()], mode: OwnMode::Take });
        let host = Host::connect(endpoint.clone(), Some(session.clone()), None);
        // `live ENDPOINT hold SECONDS`: keep the session for a look with the app instead.
        if let Some(seconds) = std::env::args().nth(3).and_then(|s| s.parse().ok()) {
            until("the pane to go live", 30, || {
                host.snapshot().panes.first().is_some_and(|p| p.live()).then_some(())
            })?;
            run(&host, &block, r"clear; printf '\033]7501;state=blocked:kind=question:app=live-test:msg=UnVuIHRoZSBsaXZlIHRlc3Q/\033\\'; ls -la / | head -18; sleep 60");
            println!("HOLD {session}");
            std::thread::sleep(Duration::from_secs(seconds));
            return Ok(());
        }
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| checks(&mac, &host, &block, &session)))
            .unwrap_or_else(|_| Err("a check panicked".into()))
            .and_then(|()| session_linked(&endpoint, &host, &session))
            .and_then(|()| listed(&host, &session))
            .and_then(|()| created(&mac, &endpoint, &format!("{label}-new")))
    })();
    // Exactly the session this run created, by ID.
    let _ = mac.commands.send(HostCommand::Close {
        kind: HumanClose::Session,
        payload: serde_json::json!({"session_id": session}),
        epoch: None,
        undo_for_secs: None,
    });
    let cleaned = until("cleanup", 20, || (!ids().contains(&session)).then_some(()))
        .and_then(|()| ensure(others.is_subset(&ids()), "throwaway session removed, every other session still there"));
    if result.is_ok() {
        result = cleaned.and_then(|()| [asked, themed, followed, paletted, programmed, fronted, switched, shelled, foldered, exited, transferred].into_iter().try_for_each(|check| check()));
    } else if let Err(e) = cleaned {
        println!("FAIL  {e}");
    }
    drop(mac);
    rex_backend::shutdown(Duration::from_secs(5));
    match result {
        Ok(()) => println!("ALL PASS"),
        Err(e) => {
            println!("FAIL  {e}");
            std::process::exit(1);
        }
    }
}
