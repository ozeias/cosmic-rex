//! Command palette (Ctrl+Shift+P) with word-based filtering and keyboard navigation.
use crate::{grid::Shortcut, pages::Page, ui::Toolbar};
use rex_backend::{PromptItem, ServerAction};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    NewSession,
    ChangeSession,
    RenameSession,
    CloseSession,
    NewTab,
    RenameTab,
    CloseTab,
    /// Move the active tab to the next (`true`) or previous (`false`) session.
    MoveTabToSession(bool),
    SplitRight,
    SplitDown,
    Zoom,
    ClosePane,
    Copy,
    Paste,
    SelectAll,
    Clear,
    Find,
    FindNext,
    FindPrevious,
    Bigger,
    Smaller,
    ResetSize,
    Inbox,
    Activity,
    Toolbar(Toolbar),
    Page(Page),
    AddHost,
    TestNotification,
    UndoClose,
    /// Built-in shortcut exposed directly in the palette.
    Key(Shortcut),
    /// Server action from the box's Rex config or a block kind, by name.
    Server(String),
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Context {
    pub shown: bool,
    pub session: bool,
    pub pane: bool,
    pub toolbar: Toolbar,
    /// Active host supports Undo close.
    pub undo: bool,
    /// Toolbar has no fixed row, so Reveal toolbar can float it.
    pub reveal: bool,
    /// A previous session on this box can accept the active tab.
    pub earlier: bool,
    /// A next session on this box can accept the active tab.
    pub later: bool,
}

pub struct Entry {
    pub command: Command,
    pub label: String,
    /// Right-aligned hint: keyboard shortcut or server action category.
    pub hint: Option<String>,
    pub keywords: String,
}

/// Built-in commands applicable to the current screen, followed by server actions (excluding
/// pane actions without a focused pane and actions whose title collides with a built-in).
pub fn entries(cx: Context, actions: &[ServerAction]) -> Vec<Entry> {
    use Command as C;
    let entry = |command, label: &str, shortcut: Option<Shortcut>| Entry {
        command,
        label: label.to_owned(),
        hint: shortcut.and_then(crate::grid::keys_for),
        keywords: String::new(),
    };
    let mut all = vec![entry(C::NewSession, "New session", Some(Shortcut::NewSession))];
    if cx.shown {
        all.push(entry(C::ChangeSession, "Change session…", Some(Shortcut::Sessions)));
    }
    if cx.session {
        all.extend([
            entry(C::RenameSession, "Rename session…", None),
            entry(C::CloseSession, "Close session", None),
            // Also available when a session is kept open with no tabs.
            entry(C::NewTab, "New tab", Some(Shortcut::NewTab)),
        ]);
    }
    if cx.undo {
        all.push(entry(C::UndoClose, "Undo close", None));
    }
    if cx.session && cx.pane {
        all.extend([
            entry(C::RenameTab, "Rename tab…", None),
            entry(C::CloseTab, "Close tab", None),
            entry(C::Key(Shortcut::Tab(true)), "Next tab", Some(Shortcut::Tab(true))),
            entry(C::Key(Shortcut::Tab(false)), "Previous tab", Some(Shortcut::Tab(false))),
            entry(C::Key(Shortcut::MoveTab(false)), "Move tab left", Some(Shortcut::MoveTab(false))),
            entry(C::Key(Shortcut::MoveTab(true)), "Move tab right", Some(Shortcut::MoveTab(true))),
        ]);
        if cx.earlier {
            all.push(entry(C::MoveTabToSession(false), "Move tab to previous session", None));
        }
        if cx.later {
            all.push(entry(C::MoveTabToSession(true), "Move tab to next session", None));
        }
        all.extend([
            entry(C::SplitRight, "Split pane right", Some(Shortcut::SplitRight)),
            entry(C::SplitDown, "Split pane down", Some(Shortcut::SplitDown)),
            entry(C::Zoom, "Zoom or restore pane", Some(Shortcut::Zoom)),
            entry(C::ClosePane, "Close pane", Some(Shortcut::ClosePane)),
            entry(C::Copy, "Copy", Some(Shortcut::Copy)),
            entry(C::Paste, "Paste", Some(Shortcut::Paste)),
            entry(C::SelectAll, "Select all", None),
            entry(C::Clear, "Clear screen and scrollback", None),
            entry(C::Find, "Find…", Some(Shortcut::Find)),
            entry(C::FindNext, "Find next", None),
            entry(C::FindPrevious, "Find previous", None),
            entry(C::Key(Shortcut::CopyMode), "Copy mode", Some(Shortcut::CopyMode)),
            entry(C::Key(Shortcut::Prompt(true)), "Previous prompt", Some(Shortcut::Prompt(true))),
            entry(C::Key(Shortcut::Prompt(false)), "Next prompt", Some(Shortcut::Prompt(false))),
            entry(C::Key(Shortcut::Reconnect), "Reconnect terminal", Some(Shortcut::Reconnect)),
        ]);
    }
    all.extend([
        entry(C::Bigger, "Larger text", Some(Shortcut::FontBigger)),
        entry(C::Smaller, "Smaller text", Some(Shortcut::FontSmaller)),
        entry(C::ResetSize, "Default text size", Some(Shortcut::FontReset)),
        entry(C::Inbox, "Inbox", Some(Shortcut::Agents)),
        entry(C::Activity, "Show activity", None),
    ]);
    for other in Toolbar::ALL.into_iter().filter(|t| *t != cx.toolbar) {
        all.push(entry(C::Toolbar(other), &format!("Toolbar layout: {}", other.label()), None));
    }
    if cx.reveal {
        all.push(entry(C::Key(Shortcut::RevealToolbar), "Reveal toolbar", Some(Shortcut::RevealToolbar)));
    }
    all.push(entry(C::Key(Shortcut::Settings), "Settings…", Some(Shortcut::Settings)));
    all.extend(Page::SIDEBAR.map(|page| entry(C::Page(page), &format!("Settings: {}", page.title()), None)));
    all.push(entry(C::AddHost, "Add Remote Host…", None));
    all.push(entry(C::TestNotification, "Send test notification", None));
    let folded = |label: &str| label.trim_end_matches('…').trim().to_lowercase();
    let mut taken: std::collections::HashSet<String> = all.iter().map(|e| folded(&e.label)).collect();
    for action in actions {
        if (action.pane && !(cx.session && cx.pane)) || !taken.insert(folded(&action.title)) {
            continue;
        }
        all.push(Entry {
            command: C::Server(action.name.clone()),
            label: action.title.clone(),
            hint: Some(action.category.clone()),
            keywords: format!("{} {}", action.category.to_lowercase(), action.keywords),
        });
    }
    all
}

/// Filter entries matching all typed words in label or keywords, ranked by label prefix, word prefix, then rest.
pub fn matching(entries: Vec<Entry>, filter: &str) -> Vec<Entry> {
    let wanted = filter.trim().to_lowercase();
    let words: Vec<&str> = wanted.split_whitespace().collect();
    let mut found: Vec<(u8, Entry)> = entries
        .into_iter()
        .filter_map(|e| {
            let label = e.label.to_lowercase();
            let all = format!("{label} {}", e.keywords);
            if !words.iter().all(|w| all.contains(w)) {
                return None;
            }
            let rank = if label.starts_with(&wanted) {
                0
            } else if label.split(|c: char| !c.is_alphanumeric()).any(|w| w.starts_with(&wanted)) {
                1
            } else {
                2
            };
            Some((rank, e))
        })
        .collect();
    found.sort_by_key(|(rank, _)| *rank);
    found.into_iter().map(|(_, e)| e).collect()
}

pub fn highlight<T: Clone + PartialEq>(rows: &[T], cursor: Option<&T>) -> Option<T> {
    cursor.filter(|c| rows.contains(c)).or_else(|| rows.first()).cloned()
}

pub fn moved<T: Clone + PartialEq>(rows: &[T], cursor: Option<&T>, step: isize) -> Option<T> {
    let at = highlight(rows, cursor).and_then(|h| rows.iter().position(|r| *r == h));
    let last = rows.len().checked_sub(1)?;
    let next = at.map_or(0, |i| i.saturating_add_signed(step).min(last));
    rows.get(next).cloned()
}

/// Row in an action prompt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    /// Submit typed text (for input prompts or `allow_other` pick lists).
    Typed,
    Done,
    Item(String),
}

/// Build pick-list rows for `filter`: Done (when `multiple`), typed text (when `allow_other`),
/// then items matching all typed words in title, subtitle, or detail.
pub fn pick_rows(items: &[PromptItem], filter: &str, multiple: bool, allow_other: bool) -> Vec<Pick> {
    let wanted = filter.trim().to_lowercase();
    let words: Vec<&str> = wanted.split_whitespace().collect();
    let mut rows = Vec::with_capacity(items.len() + 1);
    if multiple {
        rows.push(Pick::Done);
    }
    if allow_other && !wanted.is_empty() {
        rows.push(Pick::Typed);
    }
    rows.extend(
        (items.iter())
            .filter(|item| {
                if words.is_empty() {
                    return true;
                }
                let all = [Some(&item.title), item.subtitle.as_ref(), item.detail.as_ref()];
                let all = all.into_iter().flatten().map(|t| t.to_lowercase()).collect::<Vec<_>>().join(" ");
                words.iter().all(|w| all.contains(w))
            })
            .map(|item| Pick::Item(item.id.clone())),
    );
    rows
}

/// Keep cursor if still listed, otherwise default to the first answer row instead of Done.
pub fn pick_highlight(rows: &[Pick], cursor: Option<&Pick>) -> Option<Pick> {
    cursor.filter(|c| rows.contains(c)).or_else(|| rows.iter().find(|r| **r != Pick::Done)).or(rows.first()).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(rows: &[Entry]) -> Vec<&str> {
        rows.iter().map(|r| r.label.as_str()).collect()
    }

    #[test]
    fn only_commands_that_can_act_are_listed_with_their_keys() {
        let bare = entries(Context::default(), &[]);
        assert!(!labels(&bare).contains(&"New tab") && !labels(&bare).contains(&"Change session…"), "no box on screen");
        assert!(labels(&bare).contains(&"Toolbar layout: Left (sidebar)"));
        assert!(labels(&bare).contains(&"Settings…") && labels(&bare).contains(&"Settings: Notifications"), "Settings, and each page");
        let session = entries(Context { shown: true, session: true, pane: false, toolbar: Toolbar::Above, ..Context::default() }, &[]);
        assert!(labels(&session).contains(&"Close session") && !labels(&session).contains(&"Close tab"), "no pane");
        assert!(labels(&session).contains(&"New tab"), "a session kept with no tabs gets one");
        assert!(!labels(&session).contains(&"Undo close") && !labels(&session).contains(&"Reveal toolbar"));
        let full = entries(Context { shown: true, session: true, pane: true, toolbar: Toolbar::Left, ..Context::default() }, &[]);
        assert!(labels(&full).contains(&"Split pane right") && labels(&full).contains(&"Toolbar layout: Above"));
        let layouts = |l: &[&str]| l.iter().filter(|l| l.starts_with("Toolbar layout: ")).count();
        assert_eq!((layouts(&labels(&full)), labels(&full).contains(&"Toolbar layout: Left (sidebar)")), (2, false), "the other two");
        let keys = |label: &str| full.iter().find(|r| r.label == label).and_then(|r| r.hint.clone());
        assert_eq!(keys("Split pane right").as_deref(), Some("Ctrl+Shift+D"));
        assert_eq!(keys("Larger text").as_deref(), Some("Ctrl+="));
        assert_eq!(keys("Rename tab…"), None);
        assert!(!labels(&full).iter().any(|l| l.starts_with("Move tab to")), "no session beside it can take the tab");
        let cx = Context { shown: true, session: true, pane: true, toolbar: Toolbar::Left, undo: true, reveal: true, earlier: true, later: false };
        let more = entries(cx, &[]);
        let more_keys = |label: &str| more.iter().find(|r| r.label == label).map(|r| r.hint.clone());
        assert_eq!(more_keys("Move tab to previous session"), Some(None), "unbound, as in Rex");
        assert_eq!(more_keys("Move tab to next session"), None, "the last session");
        assert_eq!(more_keys("Undo close"), Some(None), "no key: Ctrl+Shift+T is New tab");
        assert_eq!(more_keys("Reveal toolbar"), Some(Some("Ctrl+Alt+Shift+T".to_owned())));
        assert!(full.iter().enumerate().all(|(i, r)| full[..i].iter().all(|o| o.command != r.command)), "each once");
    }

    #[test]
    fn typing_narrows_by_words_and_puts_the_best_start_first() {
        let all = || entries(Context { shown: true, session: true, pane: true, toolbar: Toolbar::Above, ..Context::default() }, &[]);
        assert_eq!(labels(&matching(all(), "split down")), ["Split pane down"]);
        assert_eq!(labels(&matching(all(), "  TAB ")[..3]), ["New tab", "Rename tab…", "Close tab"], "any case, trimmed");
        assert_eq!(labels(&matching(all(), "copy mode")), ["Copy mode"]);
        let close = matching(all(), "close");
        assert_eq!(labels(&close), ["Close session", "Close tab", "Close pane"], "starts first, in order");
        let text = matching(all(), "text");
        assert_eq!(labels(&text)[..3], ["Larger text", "Smaller text", "Default text size"], "a word that starts with it");
        assert!(matching(all(), "zzz").is_empty());
        assert_eq!(matching(all(), "").len(), all().len());
    }

    #[test]
    fn the_highlight_follows_the_list_and_stops_at_the_ends() {
        let rows: Vec<Command> = matching(entries(Context::default(), &[]), "text").into_iter().map(|r| r.command).collect();
        assert_eq!(highlight(&rows, None), Some(Command::Bigger));
        assert_eq!(highlight(&rows, Some(&Command::NewTab)), Some(Command::Bigger), "the cursor's row is gone");
        assert_eq!(moved(&rows, None, 1), Some(Command::Smaller));
        assert_eq!(moved(&rows, Some(&Command::ResetSize), 1), Some(Command::ResetSize));
        assert_eq!(moved(&rows, Some(&Command::Bigger), -1), Some(Command::Bigger));
        assert_eq!(moved::<Command>(&[], None, 1), None);
    }

    fn action(name: &str, title: &str, pane: bool) -> ServerAction {
        let keywords = if name == "open_project" { "repo workspace".to_owned() } else { String::new() };
        ServerAction { name: name.into(), title: title.into(), category: "Actions".into(), keywords, pane }
    }

    #[test]
    fn the_boxs_own_actions_follow_with_their_category_and_are_found_by_keywords() {
        let actions = [
            action("open_project", "Open Project…", false),
            action("com.superlogical.terminal.reset", "Reset Terminal", true),
            action("copy_it", "Copy…", false),
        ];
        let session = Context { shown: true, session: true, pane: false, toolbar: Toolbar::Above, ..Context::default() };
        let rows = entries(session, &actions);
        let at = |label: &str| rows.iter().position(|r| r.label == label).expect(label);
        assert!(at("Open Project…") > at("Send test notification"), "after the built-in commands");
        assert_eq!(rows[at("Open Project…")].hint.as_deref(), Some("Actions"));
        assert!(!labels(&rows).contains(&"Reset Terminal"), "a pane's action needs a focused pane");
        let full = entries(Context { pane: true, ..session }, &actions);
        assert!(labels(&full).contains(&"Reset Terminal"));
        assert_eq!(labels(&full).iter().filter(|l| l.starts_with("Copy")).count(), 2, "named like a command: left out");
        assert!(!labels(&full).contains(&"Copy…"));
        let found = matching(entries(session, &actions), "workspace");
        assert_eq!(labels(&found), ["Open Project…"], "by its keywords");
        assert_eq!(found[0].command, Command::Server("open_project".into()));
    }

    fn item(id: &str, title: &str, subtitle: Option<&str>) -> PromptItem {
        PromptItem {
            id: id.into(),
            title: title.into(),
            subtitle: subtitle.map(str::to_owned),
            icon: None,
            detail: None,
            selected: false,
        }
    }

    #[test]
    fn a_pick_list_filters_its_items_and_offers_typed_text_and_done_only_when_they_apply() {
        let items = [item("a", "Cosmic Rex", Some("cachyos: /home/me/cosmic-rex")), item("b", "Dotfiles", None)];
        let ids = |rows: Vec<Pick>| rows.into_iter().map(|r| format!("{r:?}")).collect::<Vec<_>>().join(" ");
        assert_eq!(ids(pick_rows(&items, "", false, false)), r#"Item("a") Item("b")"#);
        assert_eq!(ids(pick_rows(&items, "CACHYOS rex", false, false)), r#"Item("a")"#, "words in title or subtitle");
        assert_eq!(ids(pick_rows(&items, "", false, true)), r#"Item("a") Item("b")"#, "nothing typed to answer with");
        assert_eq!(ids(pick_rows(&items, "new", false, true)), "Typed", "only the typed answer matches");
        let several = pick_rows(&items, "", true, false);
        assert_eq!(ids(several.clone()), r#"Done Item("a") Item("b")"#);
        assert_eq!(pick_highlight(&several, None), Some(Pick::Item("a".into())), "Enter takes an item, not Done");
        assert_eq!(pick_highlight(&several, Some(&Pick::Done)), Some(Pick::Done));
        assert_eq!(pick_highlight(&[Pick::Done], None), Some(Pick::Done));
    }
}
