//! Activity list popover matching Rex: lists tabs across connected boxes that need attention,
//! errored, finished unseen, or are working, using existing snapshots without extra requests.
use crate::activity::{Tone, blocked_word};
use rex_backend::{AgentState, Program, Snapshot};
use std::time::Instant;

/// Activity groups ordered by urgency.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Group {
    NeedsYou,
    Error,
    Done,
    Working,
}

impl Group {
    pub const fn title(self) -> &'static str {
        match self {
            Self::NeedsYou => "Needs you",
            Self::Error => "Error",
            Self::Done => "Done",
            Self::Working => "Working",
        }
    }

    pub const fn tone(self) -> Tone {
        match self {
            Self::NeedsYou => Tone::Warning,
            Self::Error => Tone::Danger,
            Self::Done => Tone::Accent,
            Self::Working => Tone::Muted,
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
    pub age: Option<String>,
    pub program: &'a Program,
}

impl Row<'_> {
    /// `(box_id, window_id)` key tracked by the keyboard selection cursor.
    pub fn key(&self) -> (String, String) {
        (self.id.to_owned(), self.window.to_owned())
    }
}

/// Build filtered activity rows from `(id, label, snapshot)` tuples in sidebar order.
/// Sorted by group urgency while preserving server order within each group.
pub fn rows<'a>(
    boxes: &[(&'a str, &'a str, &'a Snapshot)],
    unseen: impl Fn(&str, &str) -> bool,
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
                _ if unseen(id, &tab.window) => Group::Done,
                _ => continue,
            };
            let word = if group == Group::NeedsYou { blocked_word(tab.waiting_for) } else { group.title() };
            let session = if tab.session_label.is_empty() { "session" } else { &tab.session_label };
            let place = if many { format!("{session} · {label}") } else { session.to_owned() };
            if !filter.is_empty() {
                let program = tab.icon.name.as_deref().unwrap_or_default();
                let message = tab.message.as_deref().unwrap_or_default();
                let all = format!("{} {place} {label} {program} {message} {word} {}", tab.tab, group.title());
                if !all.to_lowercase().contains(&filter) {
                    continue;
                }
            }
            // A finished tab whose program cleared its status report has no elapsed time.
            let state = if group == Group::Done { AgentState::Done } else { tab.state };
            let age = tab.since.filter(|_| tab.state == state).map(|since| elapsed(since, tab.reported, now));
            rows.push(Row {
                id,
                session: &tab.session,
                window: &tab.window,
                group,
                word,
                title: &tab.tab,
                place,
                message: tab.message.as_deref(),
                age,
                program: &tab.icon,
            });
        }
    }
    rows.sort_by_key(|r| r.group);
    rows
}

/// Footer note counting disconnected boxes not covered by the list.
pub fn coverage(boxes: &[(&str, &str, &Snapshot)]) -> Option<String> {
    match boxes.iter().filter(|(.., s)| !s.connected).count() {
        0 => None,
        1 => Some("1 box is not connected.".into()),
        n => Some(format!("{n} boxes are not connected.")),
    }
}

/// Format elapsed time in Rex's compact style ("now", "17m", "1h", "2d"), prefixed with "reported" when approximate.
pub fn elapsed(since: Instant, reported: bool, now: Instant) -> String {
    let short = match now.saturating_duration_since(since).as_secs() {
        0..60 => "now".into(),
        s @ 60..3600 => format!("{}m", s / 60),
        s @ 3600..86400 => format!("{}h", s / 3600),
        s => format!("{}d", s / 86400),
    };
    if reported { format!("reported {short}") } else { short }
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
            progress: None,
            since: None,
            reported: false,
            icon: Program::default(),
        }
    }

    fn snapshot(activity: Vec<TabActivity>) -> Snapshot {
        Snapshot { connected: true, activity, ..Default::default() }
    }

    fn windows(rows: &[Row<'_>]) -> Vec<String> {
        rows.iter().map(|r| format!("{}:{}", r.id, r.window)).collect()
    }

    #[test]
    fn groups_by_urgency_and_keeps_server_order_within_one() {
        let a = snapshot(vec![
            tab("s", "w1", AgentState::Working),
            tab("s", "w2", AgentState::Blocked),
            tab("s", "w3", AgentState::Idle),
            tab("s", "w4", AgentState::Working),
            tab("s", "w5", AgentState::Done),
        ]);
        let b = snapshot(vec![tab("t", "x1", AgentState::Error), tab("t", "x2", AgentState::Idle)]);
        let boxes = [("a", "alpha", &a), ("b", "beta", &b)];
        // Done shows only while unseen, whatever state the tab reports now.
        let unseen = |id: &str, window: &str| (id, window) == ("b", "x2");
        let rows = rows(&boxes, unseen, "", Instant::now());
        assert_eq!(windows(&rows), ["a:w2", "b:x1", "b:x2", "a:w1", "a:w4"]);
        assert_eq!(rows[2].group, Group::Done);
        assert_eq!(rows[0].place, "s · alpha", "more than one box names it");
    }

    #[test]
    fn a_lone_box_is_not_named_and_an_offline_one_is_counted() {
        let a = snapshot(vec![tab("s", "w", AgentState::Error)]);
        let off = Snapshot { activity: vec![tab("o", "w", AgentState::Blocked)], ..Default::default() };
        let boxes = [("a", "alpha", &a), ("b", "beta", &off)];
        let rows = rows(&boxes, |_, _| false, "", Instant::now());
        assert_eq!((rows.len(), rows[0].place.as_str()), (1, "s"));
        assert_eq!(coverage(&boxes).as_deref(), Some("1 box is not connected."));
        assert_eq!(coverage(&boxes[..1]), None);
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
        let find = |text: &str| windows(&rows(&boxes, |_, _| false, text, Instant::now()));
        assert_eq!(find("  "), ["a:tests", "a:build"]);
        assert_eq!(find("APPROVAL"), ["a:tests"]);
        assert_eq!(find("needs you"), ["a:tests"]);
        assert_eq!(find("claude"), ["a:tests"]);
        assert_eq!(find("themes.png"), ["a:build"]);
        assert_eq!(find("tab build"), ["a:build"]);
        assert_eq!(find("studio"), ["a:tests", "a:build"]);
        assert!(find("nothing").is_empty());
        let rows = rows(&boxes, |_, _| false, "", Instant::now());
        assert_eq!((rows[0].word, rows[1].word), ("Needs approval", "Working"));
    }

    #[test]
    fn a_time_belongs_to_the_state_it_was_read_for() {
        let now = Instant::now();
        let ago = |m: u64| now.checked_sub(Duration::from_secs(60 * m));
        let mut done = tab("s", "done", AgentState::Done);
        done.since = ago(17);
        let mut latched = tab("s", "latched", AgentState::Idle);
        latched.since = ago(5);
        let mut working = tab("s", "working", AgentState::Working);
        (working.since, working.reported) = (ago(90), true);
        let s = snapshot(vec![done, latched, working]);
        let rows = rows(&[("a", "alpha", &s)], |_, _| true, "", now);
        let ages: Vec<_> = rows.iter().map(|r| r.age.as_deref()).collect();
        assert_eq!(ages, [Some("17m"), None, Some("reported 1h")]);
    }

    #[test]
    fn ages_read_as_rex_writes_them() {
        let now = Instant::now();
        let at = |s: u64| elapsed(now.checked_sub(Duration::from_secs(s)).unwrap_or(now), false, now);
        assert_eq!([at(0), at(59), at(60), at(3599), at(3600), at(86399), at(86400 * 2)], [
            "now", "now", "1m", "59m", "1h", "23h", "2d"
        ]);
        assert_eq!(elapsed(now, true, now), "reported now");
    }
}
