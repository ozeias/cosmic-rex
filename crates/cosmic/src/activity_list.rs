//! Activity list popover matching Rex on macOS: every tab across the chosen boxes whose program reports
//! a status (needs you, error, working, done, and idle when shown), using existing snapshots without
//! extra requests. The filter menu's options are saved as `activity_list`.
use crate::activity::{Tone, blocked_word};
use rex_backend::{AgentState, Program, Snapshot};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, time::Instant};

/// Activity groups ordered to match Rex on macOS.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Group {
    NeedsYou,
    Error,
    Working,
    Done,
    Idle,
}

impl Group {
    pub const fn title(self) -> &'static str {
        match self {
            Self::NeedsYou => "Needs you",
            Self::Error => "Error",
            Self::Working => "Working",
            Self::Done => "Done",
            Self::Idle => "Idle",
        }
    }

    pub const fn tone(self) -> Tone {
        match self {
            Self::NeedsYou => Tone::Warning,
            Self::Error => Tone::Danger,
            // Match macOS gray headings for Working, Done and Idle.
            Self::Working | Self::Done | Self::Idle => Tone::Muted,
        }
    }
}

/// Host filter matching Rex's Activity filter menu.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Hosts {
    #[default]
    All,
    Online,
    /// Non-empty set of selected box IDs.
    Selected(BTreeSet<String>),
}

impl Hosts {
    /// Whether `id` is included in the list (and checked in the filter menu).
    pub fn covers(&self, id: &str, connected: bool) -> bool {
        match self {
            Self::All => true,
            Self::Online => connected,
            Self::Selected(ids) => ids.contains(id),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Grouping {
    #[default]
    Priority,
    Session,
}

/// Persisted Activity filter menu options.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    pub hosts: Hosts,
    /// Include tabs whose program explicitly reports Idle (shown after Done).
    pub idle: bool,
    pub grouping: Grouping,
}

impl Default for Options {
    fn default() -> Self {
        Self { hosts: Hosts::All, idle: true, grouping: Grouping::Priority }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    AllHosts,
    OnlineHosts,
    Host(String),
    Idle,
    Grouping(Grouping),
}

impl Choice {
    /// Host checkboxes keep the menu open (matching Rex), while all other picks close it.
    pub const fn closes(&self) -> bool {
        !matches!(self, Self::Host(_))
    }
}

impl Options {
    /// Drop removed box IDs, falling back to `Hosts::All` if none remain.
    pub fn normalize(mut self, known: &[&str]) -> Self {
        if let Hosts::Selected(ids) = &mut self.hosts {
            ids.retain(|id| known.contains(&id.as_str()));
            if ids.is_empty() {
                self.hosts = Hosts::All;
            }
        }
        self
    }

    /// Apply a filter menu choice given all boxes as `(id, connected)`.
    pub fn choose(&mut self, choice: Choice, boxes: &[(&str, bool)]) {
        match choice {
            Choice::AllHosts => self.hosts = Hosts::All,
            Choice::OnlineHosts => self.hosts = Hosts::Online,
            Choice::Host(id) if boxes.iter().any(|(b, _)| *b == id) => {
                let mut ids: BTreeSet<String> =
                    boxes.iter().filter(|(b, on)| self.hosts.covers(b, *on)).map(|(b, _)| (*b).to_owned()).collect();
                if !ids.remove(&id) {
                    ids.insert(id);
                }
                // Keep the last selected box checked so the list does not go silently empty.
                if ids.is_empty() {
                    return;
                }
                let every = boxes.iter().all(|(b, _)| ids.contains(*b));
                self.hosts = if every { Hosts::All } else { Hosts::Selected(ids) };
            }
            Choice::Host(_) => {}
            Choice::Idle => self.idle = !self.idle,
            Choice::Grouping(grouping) => self.grouping = grouping,
        }
    }
}

/// One activity row (server text already sanitized).
#[derive(Clone, Debug, PartialEq)]
pub struct Row<'a> {
    pub id: &'a str,
    pub session: &'a str,
    pub window: &'a str,
    pub group: Group,
    /// Blocking reason ("Needs approval") or the group title.
    pub word: &'static str,
    pub title: &'a str,
    /// Session label, plus box label when multiple boxes are connected.
    pub place: String,
    pub message: Option<&'a str>,
    /// When the tab entered its state, if known.
    pub since: Option<Instant>,
    pub age: Option<String>,
    pub program: &'a Program,
}

impl Row<'_> {
    /// `(box_id, window_id)` key tracked by the keyboard selection cursor.
    pub fn key(&self) -> (String, String) {
        (self.id.to_owned(), self.window.to_owned())
    }
}

/// A section heading and its rows, grouped by priority or by session.
#[derive(Debug)]
pub struct Section<'a> {
    pub title: String,
    pub tone: Tone,
    pub rows: Vec<Row<'a>>,
}

pub fn keys(sections: &[Section<'_>]) -> Vec<(String, String)> {
    sections.iter().flat_map(|s| &s.rows).map(Row::key).collect()
}

/// Build filtered activity sections from `(id, label, snapshot)` tuples in sidebar order.
/// Rows are sorted by group then newest first (unknown times last), and sessions by their most urgent tab.
pub fn sections<'a>(
    boxes: &[(&'a str, &'a str, &'a Snapshot)],
    unseen: impl Fn(&str, &str) -> bool,
    options: &Options,
    filter: &str,
    now: Instant,
) -> Vec<Section<'a>> {
    let covered: Vec<_> = boxes.iter().copied().filter(|(id, _, s)| options.hosts.covers(id, s.connected)).collect();
    let mut rows = rows(&covered, unseen, options.idle, filter, now);
    // Option orders None first, so comparing b to a puts the newest first and unknown times last.
    let order = |a: &Row<'_>, b: &Row<'_>| a.group.cmp(&b.group).then_with(|| b.since.cmp(&a.since));
    if options.grouping == Grouping::Priority {
        rows.sort_by(order);
        let mut sections: Vec<Section<'a>> = Vec::new();
        for row in rows {
            match sections.last_mut() {
                Some(section) if section.rows[0].group == row.group => section.rows.push(row),
                _ => sections.push(Section { title: row.group.title().into(), tone: row.group.tone(), rows: vec![row] }),
            }
        }
        return sections;
    }
    // Sessions in sidebar and server order, each with its most urgent group. Names are not identity:
    // identically named sessions keep separate headings.
    let mut sessions: Vec<((&str, &str), Group)> = Vec::new();
    for row in &rows {
        match sessions.iter_mut().find(|(key, _)| *key == (row.id, row.session)) {
            Some((_, best)) => *best = (*best).min(row.group),
            None => sessions.push(((row.id, row.session), row.group)),
        }
    }
    sessions.sort_by_key(|(_, best)| *best);
    sessions
        .into_iter()
        .map(|(key, _)| {
            let (mut mine, rest): (Vec<_>, Vec<_>) = rows.drain(..).partition(|r| (r.id, r.session) == key);
            rows = rest;
            mine.sort_by(order);
            Section { title: mine[0].place.clone(), tone: Tone::Muted, rows: mine }
        })
        .collect()
}

/// Rows for covered boxes in sidebar order, then server order.
fn rows<'a>(
    boxes: &[(&'a str, &'a str, &'a Snapshot)],
    unseen: impl Fn(&str, &str) -> bool,
    idle: bool,
    filter: &str,
    now: Instant,
) -> Vec<Row<'a>> {
    let many = boxes.iter().filter(|(.., s)| s.connected).count() > 1;
    let filter = filter.trim().to_lowercase();
    let mut rows = Vec::new();
    for &(id, label, snapshot) in boxes.iter().filter(|(.., s)| s.connected) {
        for tab in &snapshot.activity {
            let group = match tab.state {
                AgentState::Blocked => Group::NeedsYou,
                AgentState::Error => Group::Error,
                AgentState::Working => Group::Working,
                AgentState::Done => Group::Done,
                AgentState::Idle if unseen(id, &tab.window) => Group::Done,
                // Ignore silent shells, listing only programs that explicitly report Idle.
                AgentState::Idle if idle && tab.reporting => Group::Idle,
                AgentState::Idle => continue,
            };
            let word = if group == Group::NeedsYou { blocked_word(tab.waiting_for) } else { group.title() };
            let session = if tab.session_label.is_empty() { "session" } else { &tab.session_label };
            let place = if many { format!("{session} · {label}") } else { session.to_owned() };
            if !filter.is_empty() {
                // The program the state is from, and the one the icon shows (they differ when another pane reports).
                let program = tab.program.as_deref().unwrap_or_default();
                let icon = tab.icon.name.as_deref().unwrap_or_default();
                let message = tab.message.as_deref().unwrap_or_default();
                let all = format!("{} {place} {label} {program} {icon} {message} {word} {}", tab.tab, group.title());
                if !all.to_lowercase().contains(&filter) {
                    continue;
                }
            }
            // A finished tab whose program cleared its status report has no elapsed time.
            let since = tab.since.filter(|_| !(group == Group::Done && tab.state == AgentState::Idle));
            rows.push(Row {
                id,
                session: &tab.session,
                window: &tab.window,
                group,
                word,
                title: &tab.tab,
                place,
                message: tab.message.as_deref(),
                since,
                age: since.map(|since| elapsed(since, now)),
                program: &tab.icon,
            });
        }
    }
    rows
}

/// Footer note counting covered boxes that are currently disconnected.
pub fn coverage(boxes: &[(&str, &str, &Snapshot)], hosts: &Hosts) -> Option<String> {
    match boxes.iter().filter(|(id, _, s)| !s.connected && hosts.covers(id, false)).count() {
        0 => None,
        1 => Some("1 box is not connected.".into()),
        n => Some(format!("{n} boxes are not connected.")),
    }
}

/// Format elapsed time in Rex's compact style ("now", "17m", "1h", "2d").
pub fn elapsed(since: Instant, now: Instant) -> String {
    match now.saturating_duration_since(since).as_secs() {
        0..60 => "now".into(),
        s @ 60..3600 => format!("{}m", s / 60),
        s @ 3600..86400 => format!("{}h", s / 3600),
        s => format!("{}d", s / 86400),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rex_backend::{TabActivity, WaitingFor};
    use std::time::Duration;

    fn tab(session: &str, window: &str, state: AgentState) -> TabActivity {
        TabActivity {
            session: session.into(),
            window: window.into(),
            tab: format!("tab {window}"),
            session_label: session.into(),
            state,
            waiting_for: None,
            message: None,
            program: None,
            live: true,
            reporting: state != AgentState::Idle,
            progress: None,
            since: None,
            icon: Program::default(),
        }
    }

    fn snapshot(activity: Vec<TabActivity>) -> Snapshot {
        Snapshot { connected: true, activity, ..Default::default() }
    }

    fn list<'a>(
        boxes: &[(&'a str, &'a str, &'a Snapshot)],
        unseen: impl Fn(&str, &str) -> bool,
        options: &Options,
        filter: &str,
        now: Instant,
    ) -> Vec<Row<'a>> {
        sections(boxes, unseen, options, filter, now).into_iter().flat_map(|s| s.rows).collect()
    }

    fn rows<'a>(boxes: &[(&'a str, &'a str, &'a Snapshot)], filter: &str) -> Vec<Row<'a>> {
        list(boxes, |_, _| false, &Options::default(), filter, Instant::now())
    }

    fn windows(rows: &[Row<'_>]) -> Vec<String> {
        rows.iter().map(|r| format!("{}:{}", r.id, r.window)).collect()
    }

    #[test]
    fn lists_every_reported_status_by_group_as_the_mac_does() {
        let a = snapshot(vec![
            tab("s", "w1", AgentState::Done),
            tab("s", "w2", AgentState::Working),
            tab("s", "w3", AgentState::Idle),
            tab("s", "w4", AgentState::Blocked),
        ]);
        let b = snapshot(vec![tab("t", "x1", AgentState::Error), tab("t", "x2", AgentState::Idle)]);
        let boxes = [("a", "alpha", &a), ("b", "beta", &b)];
        // Done rows appear whether seen or not, while quiet idle tabs appear only when seen finishing.
        let unseen = |id: &str, window: &str| (id, window) == ("b", "x2");
        let sections = sections(&boxes, unseen, &Options::default(), "", Instant::now());
        let titles: Vec<_> = sections.iter().map(|s| s.title.as_str()).collect();
        assert_eq!(titles, ["Needs you", "Error", "Working", "Done"]);
        assert_eq!(windows(&sections.into_iter().flat_map(|s| s.rows).collect::<Vec<_>>()), [
            "a:w4", "b:x1", "a:w2", "a:w1", "b:x2"
        ]);
        assert_eq!(rows(&boxes, "")[0].place, "s · alpha", "more than one box names it");
    }

    #[test]
    fn idle_programs_follow_done_unless_hidden() {
        let now = Instant::now();
        let dzo = TabActivity {
            reporting: true,
            since: now.checked_sub(Duration::from_secs(7200)),
            ..tab("s", "dzo", AgentState::Idle)
        };
        let s = snapshot(vec![dzo, tab("s", "shell", AgentState::Idle), tab("s", "build", AgentState::Done)]);
        let boxes = [("a", "alpha", &s)];
        let shown = list(&boxes, |_, _| false, &Options::default(), "", now);
        assert_eq!(windows(&shown), ["a:build", "a:dzo"], "a quiet shell is not an idle program");
        assert_eq!((shown[1].group, shown[1].age.as_deref()), (Group::Idle, Some("2h")));
        let hidden = Options { idle: false, ..Options::default() };
        assert_eq!(windows(&list(&boxes, |_, _| false, &hidden, "", now)), ["a:build"]);
        assert_eq!(windows(&list(&boxes, |_, _| false, &Options::default(), "idle", now)), ["a:dzo"]);
    }

    #[test]
    fn newest_first_within_a_group_and_unknown_times_last() {
        let now = Instant::now();
        let ago = |m: u64| now.checked_sub(Duration::from_secs(60 * m));
        let done = |window: &str, minutes: Option<u64>| TabActivity {
            since: minutes.and_then(ago),
            ..tab("s", window, AgentState::Done)
        };
        let s = snapshot(vec![done("old", Some(2880)), done("unknown", None), done("new", Some(17)), done("mid", Some(60))]);
        let rows = list(&[("a", "alpha", &s)], |_, _| false, &Options::default(), "", now);
        assert_eq!(windows(&rows), ["a:new", "a:mid", "a:old", "a:unknown"]);
        let ages: Vec<_> = rows.iter().map(|r| r.age.as_deref()).collect();
        assert_eq!(ages, [Some("17m"), Some("1h"), Some("2d"), None]);
    }

    #[test]
    fn by_session_follows_the_most_urgent_tab_and_keeps_sidebar_order_among_equals() {
        let now = Instant::now();
        let at = |window: &str, session: &str, state, minutes: u64| TabActivity {
            since: now.checked_sub(Duration::from_secs(60 * minutes)),
            ..tab(session, window, state)
        };
        let a = snapshot(vec![
            at("docs-build", "docs", AgentState::Done, 5),
            at("api-old", "api", AgentState::Working, 30),
            at("api-tests", "api", AgentState::Blocked, 2),
            at("api-new", "api", AgentState::Working, 1),
        ]);
        let b = snapshot(vec![at("web-build", "web", AgentState::Done, 50), at("same", "docs", AgentState::Error, 9)]);
        let boxes = [("a", "alpha", &a), ("b", "beta", &b)];
        let options = Options { grouping: Grouping::Session, ..Options::default() };
        let sections = sections(&boxes, |_, _| false, &options, "", now);
        let titles: Vec<_> = sections.iter().map(|s| (s.title.as_str(), s.tone)).collect();
        assert_eq!(titles, [
            ("api · alpha", Tone::Muted),
            ("docs · beta", Tone::Muted),
            ("docs · alpha", Tone::Muted),
            ("web · beta", Tone::Muted)
        ]);
        assert_eq!(windows(&sections[0].rows), ["a:api-tests", "a:api-new", "a:api-old"], "by group, then newest");
        let keys = keys(&sections);
        assert_eq!(keys.first().map(|k| k.1.as_str()), Some("api-tests"));
        assert_eq!(keys.len(), 6);
    }

    #[test]
    fn the_host_filter_covers_all_online_or_chosen_boxes() {
        let a = snapshot(vec![tab("s", "w", AgentState::Error)]);
        let b = snapshot(vec![tab("t", "x", AgentState::Working)]);
        let off = Snapshot { activity: vec![tab("o", "y", AgentState::Blocked)], ..Default::default() };
        let boxes = [("a", "alpha", &a), ("b", "beta", &b), ("c", "gamma", &off)];
        let shown = |hosts: Hosts| {
            let options = Options { hosts, ..Options::default() };
            windows(&list(&boxes, |_, _| false, &options, "", Instant::now()))
        };
        assert_eq!(shown(Hosts::All), ["a:w", "b:x"], "an offline box has no rows");
        assert_eq!(shown(Hosts::Online), ["a:w", "b:x"]);
        assert_eq!(shown(Hosts::Selected(["b".to_owned()].into())), ["b:x"]);
        assert_eq!(coverage(&boxes, &Hosts::All).as_deref(), Some("1 box is not connected."));
        assert_eq!(coverage(&boxes, &Hosts::Online), None, "only online boxes were asked for");
        assert_eq!(coverage(&boxes, &Hosts::Selected(["a".to_owned()].into())), None);
        let one = Options { hosts: Hosts::Selected(["b".to_owned()].into()), ..Options::default() };
        let rows = list(&boxes, |_, _| false, &one, "", Instant::now());
        assert_eq!(rows[0].place, "t", "one covered box is not named");
    }

    #[test]
    fn ticking_boxes_narrows_the_list_and_ticking_every_box_covers_all_again() {
        let boxes = [("a", true), ("b", true), ("c", false)];
        let mut options = Options::default();
        options.choose(Choice::Host("b".into()), &boxes);
        assert_eq!(options.hosts, Hosts::Selected(["a".to_owned(), "c".to_owned()].into()));
        options.choose(Choice::Host("b".into()), &boxes);
        assert_eq!(options.hosts, Hosts::All);
        options.choose(Choice::OnlineHosts, &boxes);
        options.choose(Choice::Host("a".into()), &boxes);
        assert_eq!(options.hosts, Hosts::Selected(["b".to_owned()].into()), "from Online, the online boxes are ticked");
        options.choose(Choice::Host("b".into()), &boxes);
        assert_eq!(options.hosts, Hosts::Selected(["b".to_owned()].into()), "the last ticked box stays");
        options.choose(Choice::Host("gone".into()), &boxes);
        assert_eq!(options.hosts, Hosts::Selected(["b".to_owned()].into()), "an unknown box is ignored");
        options.choose(Choice::AllHosts, &boxes);
        options.choose(Choice::Idle, &boxes);
        options.choose(Choice::Grouping(Grouping::Session), &boxes);
        assert_eq!(options, Options { hosts: Hosts::All, idle: false, grouping: Grouping::Session });
        assert!(Choice::Idle.closes() && !Choice::Host("a".into()).closes());
    }

    #[test]
    fn saved_boxes_that_are_gone_are_forgotten() {
        let saved = Options { hosts: Hosts::Selected(["a".to_owned(), "gone".to_owned()].into()), ..Options::default() };
        assert_eq!(saved.clone().normalize(&["a", "b"]).hosts, Hosts::Selected(["a".to_owned()].into()));
        assert_eq!(saved.normalize(&["b"]).hosts, Hosts::All, "none left covers every box");
    }

    #[test]
    fn options_survive_the_settings_file_and_missing_ones_take_defaults() {
        use cosmic::cosmic_config::{ConfigGet as _, ConfigSet as _};
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-config");
        let config = cosmic::cosmic_config::Config::with_custom_path("activity-list-test", 1, dir.clone()).unwrap();
        let saved = Options { hosts: Hosts::Selected(["a".to_owned()].into()), idle: false, grouping: Grouping::Session };
        config.set("activity_list", &saved).unwrap();
        assert_eq!(config.get::<Options>("activity_list").unwrap(), saved);
        std::fs::write(dir.join("cosmic/activity-list-test/v1/older"), "(idle: false)").unwrap();
        assert_eq!(config.get::<Options>("older").unwrap(), Options { idle: false, ..Options::default() });
    }

    #[test]
    fn the_filter_reads_title_place_program_message_and_state() {
        let mut blocked = tab("api", "tests", AgentState::Blocked);
        blocked.waiting_for = Some(WaitingFor::Permission);
        blocked.icon.name = Some("claude-code".into());
        let mut working = tab("docs", "build", AgentState::Working);
        working.message = Some("Reading /tmp/themes.png".into());
        let s = snapshot(vec![blocked, working]);
        let boxes = [("a", "studio", &s)];
        let find = |text: &str| windows(&rows(&boxes, text));
        assert_eq!(find("  "), ["a:tests", "a:build"]);
        assert_eq!(find("APPROVAL"), ["a:tests"]);
        assert_eq!(find("needs you"), ["a:tests"]);
        assert_eq!(find("claude"), ["a:tests"]);
        assert_eq!(find("themes.png"), ["a:build"]);
        assert_eq!(find("tab build"), ["a:build"]);
        assert_eq!(find("studio"), ["a:tests", "a:build"]);
        assert!(find("nothing").is_empty());
        let rows = rows(&boxes, "");
        assert_eq!((rows[0].word, rows[1].word), ("Needs approval", "Working"));
    }

    #[test]
    fn a_tab_that_cleared_its_report_has_no_time() {
        let now = Instant::now();
        let latched = TabActivity { since: now.checked_sub(Duration::from_secs(300)), ..tab("s", "w", AgentState::Idle) };
        let s = snapshot(vec![latched]);
        let rows = list(&[("a", "alpha", &s)], |_, _| true, &Options::default(), "", now);
        assert_eq!((rows[0].group, rows[0].age.as_deref()), (Group::Done, None));
    }

    #[test]
    fn ages_read_as_rex_writes_them() {
        let now = Instant::now();
        let at = |s: u64| elapsed(now.checked_sub(Duration::from_secs(s)).unwrap_or(now), now);
        assert_eq!([at(0), at(59), at(60), at(3599), at(3600), at(86399), at(86400 * 2)], [
            "now", "now", "1m", "59m", "1h", "23h", "2d"
        ]);
    }
}
