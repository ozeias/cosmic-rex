//! Program activity tracking, tab status labels and progress bars, and desktop notification formatting.
use crate::notify::{Note, Target};
use rex_backend::{AgentState, Progress, Snapshot, TabActivity, WaitingFor};
use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
};

/// Persisted notification and tab-activity preferences.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    pub in_tabs: bool,
    /// Show a muted "Working" label when no progress percentage is reported.
    pub working_in_tabs: bool,
    pub system: bool,
    pub working: bool,
    pub blocked: bool,
    pub error: bool,
    pub done: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { in_tabs: true, working_in_tabs: false, system: true, working: false, blocked: true, error: true, done: true }
    }
}

/// cosmic-config keys in the same order as [`Settings::values`].
const KEYS: [&str; 7] = [
    "activity_in_tabs",
    "working_in_tabs",
    "system_notifications",
    "notify_working",
    "notify_blocked",
    "notify_error",
    "notify_done",
];

impl Settings {
    const fn values(self) -> [bool; 7] {
        [self.in_tabs, self.working_in_tabs, self.system, self.working, self.blocked, self.error, self.done]
    }

    pub fn load(read: impl Fn(&str) -> Option<bool>) -> Self {
        let mut v = Self::default().values();
        for (value, key) in v.iter_mut().zip(KEYS) {
            *value = read(key).unwrap_or(*value);
        }
        let [in_tabs, working_in_tabs, system, working, blocked, error, done] = v;
        Self { in_tabs, working_in_tabs, system, working, blocked, error, done }
    }

    pub fn changes(self, old: Self) -> impl Iterator<Item = (&'static str, bool)> {
        KEYS.into_iter().zip(self.values().into_iter().zip(old.values())).filter(|(_, (a, b))| a != b).map(|(k, (a, _))| (k, a))
    }

    const fn wants(self, state: AgentState) -> bool {
        match state {
            AgentState::Working => self.working,
            AgentState::Blocked => self.blocked,
            AgentState::Error => self.error,
            AgentState::Done => self.done,
            AgentState::Idle => false,
        }
    }
}

type Key = (String, String);

#[derive(Default)]
pub struct Tracker {
    states: HashMap<Key, AgentState>,
    epochs: HashMap<String, u64>,
    unseen_done: HashSet<Key>,
}

/// State change in an unfocused or hidden tab.
#[derive(Clone, Debug, PartialEq)]
pub struct News {
    /// Set to Done when a working or blocked program clears its report.
    pub state: AgentState,
    pub tab: TabActivity,
}

/// True when a working or blocked program transitions to Done or Idle.
const fn finished(before: AgentState, now: AgentState) -> bool {
    matches!(before, AgentState::Working | AgentState::Blocked) && matches!(now, AgentState::Done | AgentState::Idle)
}

impl Tracker {
    /// Diff box `id`'s tab states against the previous snapshot. Latches Done for unseen tabs,
    /// clears viewed tabs, and returns (unseen news, viewed window IDs).
    pub fn track(&mut self, id: &str, now: &Snapshot, seen: impl Fn(&TabActivity) -> bool) -> (Vec<News>, Vec<String>) {
        if self.epochs.insert(id.to_owned(), now.activity_epoch) != Some(now.activity_epoch) {
            self.states.retain(|(b, _), _| b != id);
        }
        let (mut news, mut in_sight, mut states) = (Vec::new(), Vec::new(), HashMap::new());
        for tab in &now.activity {
            let key = (id.to_owned(), tab.window.clone());
            let seen = seen(tab);
            let before = self.states.get(&key).copied();
            let done = before.is_some_and(|b| finished(b, tab.state));
            let fresh = before != Some(tab.state) && (done || (tab.live && tab.state != AgentState::Idle));
            let shown = if done { AgentState::Done } else { tab.state };
            if fresh && !seen && shown == AgentState::Done {
                self.unseen_done.insert(key.clone());
            }
            if seen || matches!(tab.state, AgentState::Working | AgentState::Blocked) {
                self.unseen_done.remove(&key);
            }
            if seen {
                in_sight.push(tab.window.clone());
            } else if fresh {
                news.push(News { state: shown, tab: tab.clone() });
            }
            states.insert(key, tab.state);
        }
        self.unseen_done.retain(|k| k.0 != id || states.contains_key(k));
        self.states.retain(|(b, _), _| b != id);
        self.states.extend(states);
        (news, in_sight)
    }

    pub fn unseen(&self, id: &str, window: &str) -> bool {
        self.unseen_done.contains(&(id.to_owned(), window.to_owned()))
    }

    pub fn retain(&mut self, keep: impl Fn(&str) -> bool) {
        self.states.retain(|(b, _), _| keep(b));
        self.epochs.retain(|b, _| keep(b));
        self.unseen_done.retain(|(b, _)| keep(b));
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Warning,
    Danger,
    Accent,
    Muted,
}

pub const fn blocked_word(waiting_for: Option<WaitingFor>) -> &'static str {
    match waiting_for {
        Some(WaitingFor::Permission) => "Needs approval",
        Some(WaitingFor::Question) => "Question",
        Some(WaitingFor::Auth) => "Needs sign-in",
        None => "Needs input",
    }
}

/// Status label for a tab: Blocked/Error first, then progress trouble, unseen Done, then opt-in Working.
pub fn word(tab: &TabActivity, unseen_done: bool, working: bool) -> Option<(Cow<'static, str>, Tone)> {
    match tab.state {
        AgentState::Blocked => Some((blocked_word(tab.waiting_for).into(), Tone::Warning)),
        AgentState::Error => Some(("Error".into(), Tone::Danger)),
        _ => match tab.progress {
            Some(Progress::Failed(_)) => Some(("Error".into(), Tone::Danger)),
            Some(Progress::Paused(Some(n))) => Some((format!("Paused {n}%").into(), Tone::Warning)),
            Some(Progress::Paused(None)) => Some(("Paused".into(), Tone::Warning)),
            _ if unseen_done => Some(("Done".into(), Tone::Accent)),
            None if working && tab.state == AgentState::Working => Some(("Working".into(), Tone::Muted)),
            _ => None,
        },
    }
}

/// Progress bar for a tab (hidden while Blocked or Error).
pub fn bar(tab: &TabActivity) -> Option<(Option<u8>, Tone)> {
    match tab.state {
        AgentState::Blocked | AgentState::Error => None,
        _ => match tab.progress? {
            Progress::Working(n) => Some((n, Tone::Accent)),
            Progress::Paused(n) => Some((n, Tone::Warning)),
            Progress::Failed(n) => Some((n, Tone::Danger)),
        },
    }
}

/// Build a desktop notification for a tab state change if enabled by `settings`.
pub fn note(news: &News, id: &str, box_label: &str, settings: Settings) -> Option<Note> {
    if !settings.system || !settings.wants(news.state) {
        return None;
    }
    let tab = &news.tab;
    let word = match news.state {
        AgentState::Blocked => blocked_word(tab.waiting_for),
        AgentState::Error => "Error",
        AgentState::Done => "Done",
        _ => "Working",
    };
    let session = if tab.session_label.is_empty() { "session" } else { &tab.session_label };
    let place = format!("{session} · {box_label}");
    Some(Note {
        summary: format!("{} · {word}", tab.program.as_deref().unwrap_or(&tab.tab)),
        body: tab.message.as_ref().map_or_else(|| place.clone(), |m| format!("{m}\n{place}")),
        target: Some(Target { id: id.to_owned(), session: tab.session.clone(), window: tab.window.clone() }),
        urgent: matches!(news.state, AgentState::Blocked | AgentState::Error),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use AgentState::{Blocked, Done, Error, Idle, Working};

    fn tab(window: &str, state: AgentState, live: bool) -> TabActivity {
        TabActivity {
            session: "s".into(),
            window: window.into(),
            tab: format!("tab {window}"),
            session_label: "work".into(),
            state,
            waiting_for: None,
            message: None,
            program: None,
            live,
            progress: None,
        }
    }

    fn snapshot(epoch: u64, tabs: Vec<TabActivity>) -> Snapshot {
        Snapshot { activity: tabs, activity_epoch: epoch, ..Default::default() }
    }

    fn states(news: &[News]) -> Vec<(&str, AgentState)> {
        news.iter().map(|n| (n.tab.window.as_str(), n.state)).collect()
    }

    #[test]
    fn only_live_changes_and_finishing_are_news_and_only_out_of_sight() {
        let mut t = Tracker::default();
        let away = |_: &TabActivity| false;
        // Read back on connecting: already true, not news, even out of sight.
        let (news, _) = t.track("b", &snapshot(1, vec![tab("1", Blocked, false), tab("2", Working, false)]), away);
        assert!(news.is_empty());
        // A live change is news, repeating the same state is not.
        let (news, _) = t.track("b", &snapshot(1, vec![tab("1", Error, true), tab("2", Working, true)]), away);
        assert_eq!(states(&news), [("1", Error)]);
        let (news, _) = t.track("b", &snapshot(1, vec![tab("1", Error, true), tab("2", Working, true)]), away);
        assert!(news.is_empty());
        let (news, _) = t.track("b", &snapshot(1, vec![tab("1", Error, true), tab("2", Idle, false)]), away);
        assert_eq!(states(&news), [("2", Done)]);
        assert!(t.unseen("b", "2"), "Done stays until the tab is seen");
        let (news, seen) = t.track("b", &snapshot(1, vec![tab("1", Working, true), tab("2", Idle, false)]), |a| a.window == "2");
        assert_eq!((states(&news), seen), (vec![("1", Working)], vec!["2".to_owned()]));
        assert!(!t.unseen("b", "2"));
        let (news, _) = t.track("b", &snapshot(1, vec![tab("1", Done, true)]), |_| true);
        assert!(news.is_empty(), "seen as it happened");
        assert!(!t.unseen("b", "1"));
    }

    #[test]
    fn reconnecting_starts_the_comparison_over_and_a_closed_tab_is_forgotten() {
        let mut t = Tracker::default();
        let away = |_: &TabActivity| false;
        t.track("b", &snapshot(1, vec![tab("1", Working, true), tab("2", Working, true)]), away);
        // The core dropped every report on reconnecting: the gap is not programs finishing.
        let (news, _) = t.track("b", &snapshot(2, vec![tab("1", Idle, false), tab("2", Idle, false)]), away);
        assert!(news.is_empty());
        t.track("b", &snapshot(2, vec![tab("1", Working, true)]), away);
        let (news, _) = t.track("b", &snapshot(2, vec![tab("1", Done, true)]), away);
        assert_eq!(states(&news), [("1", Done)]);
        t.track("b", &snapshot(2, vec![]), away);
        assert!(!t.unseen("b", "1"), "its tab closed");
        t.track("c", &snapshot(1, vec![tab("1", Working, true)]), away);
        let (news, _) = t.track("b", &snapshot(2, vec![tab("1", Working, true)]), away);
        assert_eq!(states(&news), [("1", Working)]);
        t.retain(|b| b == "b");
        assert!(!t.states.keys().any(|(b, _)| b == "c"), "a removed box is forgotten");
    }

    #[test]
    fn a_tab_says_trouble_first_then_progress_trouble_then_done_then_working() {
        let mut a = tab("1", Blocked, true);
        a.progress = Some(Progress::Paused(Some(60)));
        let say = |a: &TabActivity, done, working| word(a, done, working).map(|(w, tone)| (w.into_owned(), tone));
        assert_eq!(say(&a, true, true), Some(("Needs input".into(), Tone::Warning)));
        a.waiting_for = Some(WaitingFor::Permission);
        assert_eq!(say(&a, false, false), Some(("Needs approval".into(), Tone::Warning)));
        assert_eq!(bar(&a), None, "trouble has the tab's attention");
        a.state = Error;
        assert_eq!(say(&a, false, false), Some(("Error".into(), Tone::Danger)));
        a.state = Idle;
        assert_eq!(say(&a, true, false), Some(("Paused 60%".into(), Tone::Warning)));
        assert_eq!(bar(&a), Some((Some(60), Tone::Warning)));
        a.progress = Some(Progress::Failed(None));
        assert_eq!(say(&a, true, false), Some(("Error".into(), Tone::Danger)));
        a.progress = None;
        assert_eq!(say(&a, true, false), Some(("Done".into(), Tone::Accent)));
        assert_eq!(say(&a, false, true), None, "idle says nothing");
        a.state = Working;
        assert_eq!(say(&a, false, false), None, "Working is opt-in");
        assert_eq!(say(&a, false, true), Some(("Working".into(), Tone::Muted)));
        a.progress = Some(Progress::Working(Some(35)));
        assert_eq!(say(&a, false, true), None, "a percentage is a bar, not a word");
        assert_eq!(bar(&a), Some((Some(35), Tone::Accent)));
    }

    #[test]
    fn a_notification_names_the_program_its_words_and_where_and_obeys_the_settings() {
        let mut a = tab("w", Blocked, true);
        a.waiting_for = Some(WaitingFor::Question);
        a.program = Some("claude-code".into());
        a.message = Some("Which bucket?".into());
        let news = News { state: Blocked, tab: a };
        let n = note(&news, "box-1", "studio", Settings::default()).expect("blocked is on by default");
        assert_eq!((n.summary.as_str(), n.body.as_str()), ("claude-code · Question", "Which bucket?\nwork · studio"));
        assert_eq!(n.target, Some(Target { id: "box-1".into(), session: "s".into(), window: "w".into() }));
        assert!(n.urgent);
        let quiet = News { state: Done, tab: TabActivity { program: None, message: None, ..news.tab.clone() } };
        let n = note(&quiet, "box-1", "studio", Settings::default()).expect("done is on");
        assert_eq!((n.summary.as_str(), n.body.as_str(), n.urgent), ("tab w · Done", "work · studio", false));
        let working = News { state: Working, ..quiet.clone() };
        assert_eq!(note(&working, "box-1", "studio", Settings::default()), None, "working is off by default");
        assert!(note(&working, "box-1", "studio", Settings { working: true, ..Settings::default() }).is_some());
        assert_eq!(note(&news, "box-1", "studio", Settings { system: false, ..Settings::default() }), None);
        assert_eq!(note(&news, "box-1", "studio", Settings { blocked: false, ..Settings::default() }), None);
    }

    #[test]
    fn settings_load_with_defaults_and_save_only_what_changed() {
        assert_eq!(Settings::load(|_| None), Settings::default());
        let read = Settings::load(|k| (k == "notify_working").then_some(true));
        assert_eq!(read, Settings { working: true, ..Settings::default() });
        let changed: Vec<_> = Settings { done: false, ..read }.changes(read).collect();
        assert_eq!(changed, [("notify_done", false)]);
        assert_eq!(KEYS.iter().collect::<HashSet<_>>().len(), KEYS.len(), "one key each");
    }
}
