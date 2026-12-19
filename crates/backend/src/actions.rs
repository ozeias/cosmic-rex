//! Rex config actions, `rex.ui` prompts, and queued client actions adapted to plain, bounded values.
use crate::{model::text, plain};
use rex_rune::connection::{
    actions::Queued as CoreQueued,
    prompt::{Prompt as CorePrompt, PromptEvent, PromptEventKind, PromptIcon, PromptKind as CoreKind},
};
use rexrs::api::client::InspectResponseAction;
use std::{collections::HashSet, sync::Arc, time::Instant};

/// Max length for server-echoed IDs and action names.
const ID_MAX: usize = 200;
/// Maximum server actions accepted from a server keymap.
const ACTIONS_MAX: usize = 512;

/// Action from the box's Rex config or a block kind for the command palette.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerAction {
    pub name: String,
    pub title: String,
    /// Defaults to "Actions" when omitted.
    pub category: String,
    pub keywords: String,
    /// Block action that requires a focused pane.
    pub pane: bool,
}

/// Prompt requested by an action via `rex.ui.input` or `rex.ui.pick`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prompt {
    pub call_id: String,
    pub action: Option<String>,
    pub title: String,
    pub placeholder: Option<String>,
    /// Initial input value.
    pub value: Option<String>,
    /// Custom submit button label.
    pub confirm: Option<String>,
    pub kind: PromptKind,
    pub deadline: Instant,
    pub(crate) epoch: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PromptKind {
    Input,
    Pick { multiple: bool, allow_other: bool, items: Vec<PromptItem> },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PromptItem {
    /// Server item ID, returned on selection and never displayed.
    pub id: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub icon: Option<&'static str>,
    pub detail: Option<String>,
    pub selected: bool,
}

/// Active prompt and any rejection message from the last reply.
#[derive(Clone, Debug)]
pub struct Asked {
    pub prompt: Arc<Prompt>,
    pub rejected: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    Text(String),
    Ids(Vec<String>),
    Cancelled,
}

/// Client action queued by a server action (`rex.client.queue`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Queued {
    /// Switch to this session (`session.select`).
    Select(String),
    /// Zoom or restore a pane (`pane.zoom`), defaulting to the focused one.
    Zoom { session: Option<String>, block: Option<String> },
    /// Toggle the command palette (`client.palette.toggle`).
    Palette,
}

fn plain_id(id: &str) -> bool {
    !id.is_empty() && id.chars().count() <= ID_MAX && !id.chars().any(|c| c.is_control() || c.is_whitespace())
}

/// Filter to titled config and block actions with no required arguments, deduplicated by name,
/// the first `ACTIONS_MAX`.
pub(crate) fn server_actions(listed: &[InspectResponseAction]) -> Vec<ServerAction> {
    let mut out: Vec<ServerAction> = Vec::new();
    let mut names = HashSet::new();
    for action in listed {
        if out.len() == ACTIONS_MAX {
            break;
        }
        let pane = match action.kind.as_deref() {
            Some("lua") => false,
            Some("block") => true,
            _ => continue,
        };
        let required = (action.args.as_ref())
            .and_then(|schema| schema.get("required")?.as_array())
            .is_some_and(|names| !names.is_empty());
        let Some(title) = text(action.title.as_deref(), 80) else { continue };
        if required || !plain_id(&action.name) || !names.insert(action.name.as_str()) {
            continue;
        }
        out.push(ServerAction {
            name: action.name.clone(),
            title,
            category: text(action.category.as_deref(), 40).unwrap_or_else(|| "Actions".to_owned()),
            keywords: text(action.keywords.as_deref(), 200).unwrap_or_default().to_lowercase(),
            pane,
        });
    }
    out
}

fn icon(icon: PromptIcon) -> Option<&'static str> {
    Some(match icon {
        PromptIcon::Document => "document",
        PromptIcon::Folder => "folder",
        PromptIcon::Branch => "branch",
        PromptIcon::Terminal => "terminal",
        PromptIcon::Code => "code",
        PromptIcon::Server => "server",
        PromptIcon::Database => "database",
        PromptIcon::Package => "package",
        PromptIcon::Globe => "globe",
        PromptIcon::Link => "link",
        PromptIcon::Person => "person",
        PromptIcon::Tag => "tag",
        PromptIcon::Clock => "clock",
        PromptIcon::Star => "star",
        PromptIcon::Gear => "gear",
        PromptIcon::Plus => "plus",
        PromptIcon::Generic => return None,
    })
}

fn prompt(p: &CorePrompt, epoch: u64) -> Prompt {
    let kind = match &p.kind {
        CoreKind::Input => PromptKind::Input,
        CoreKind::Pick { multiple, allow_other, items } => PromptKind::Pick {
            multiple: *multiple,
            allow_other: *allow_other,
            items: (items.iter())
                .map(|item| PromptItem {
                    id: item.id.clone(),
                    title: text(Some(&item.title), 120).unwrap_or_else(|| plain(&item.id, 120)),
                    subtitle: text(item.subtitle.as_deref(), 200),
                    icon: item.icon.and_then(icon),
                    detail: text(item.detail.as_deref(), 40),
                    selected: item.selected,
                })
                .collect(),
        },
    };
    Prompt {
        call_id: p.call_id.clone(),
        action: text(p.action.as_deref(), 60),
        title: text(Some(&p.title), 200).unwrap_or_default(),
        placeholder: text(p.placeholder.as_deref(), 120),
        // Keep spaces in initial input text, stripping only non-printable characters.
        value: p.value.as_deref().map(|v| plain(v, 2000)),
        confirm: text(p.confirm.as_deref(), 60),
        kind,
        deadline: p.deadline,
        epoch,
    }
}

impl Prompt {
    /// Return chosen IDs that exist in the prompt, preserving the server's item order.
    fn offered(&self, ids: &[String]) -> Vec<String> {
        match &self.kind {
            PromptKind::Pick { items, .. } => {
                items.iter().filter(|item| ids.contains(&item.id)).map(|item| item.id.clone()).collect()
            }
            PromptKind::Input => Vec::new(),
        }
    }
}

/// Active prompt for one connection, retained across snapshots since core events arrive once.
#[derive(Default)]
pub(crate) struct Prompts {
    live: Option<Asked>,
}

impl Prompts {
    pub fn apply(&mut self, events: impl IntoIterator<Item = PromptEvent>) {
        for event in events {
            let ends = match event.kind {
                PromptEventKind::Requested(p) => {
                    self.live = Some(Asked { prompt: Arc::new(prompt(&p, event.epoch)), rejected: None });
                    continue;
                }
                PromptEventKind::ReplyRejected { call_id, message } => {
                    if let Some(open) = self.live.as_mut().filter(|open| open.prompt.call_id == call_id) {
                        open.rejected = Some(plain(&message, 200));
                    }
                    continue;
                }
                PromptEventKind::Ended { call_id, .. } | PromptEventKind::ReplyOutcome { call_id, .. } => call_id,
                PromptEventKind::Dropped => continue,
            };
            if self.live.as_ref().is_some_and(|open| open.prompt.call_id == ends) {
                self.live = None;
            }
        }
    }

    /// Return the active prompt, clearing it if the connection (its epoch, `None` while down) changed
    /// or the deadline passed. The core drops a question's events when the connection does.
    pub fn asked(&mut self, epoch: Option<u64>, now: Instant) -> Option<Asked> {
        if self.live.as_ref().is_some_and(|open| Some(open.prompt.epoch) != epoch || now >= open.prompt.deadline) {
            self.live = None;
        }
        self.live.clone()
    }

    /// Sanitize a reply for `call_id` and pair it with the prompt's connection epoch.
    pub fn reply(&self, call_id: &str, answer: Answer) -> Option<(u64, Answer)> {
        let open = self.live.as_ref().filter(|open| open.prompt.call_id == call_id)?;
        let answer = match answer {
            Answer::Ids(ids) => Answer::Ids(open.prompt.offered(&ids)),
            Answer::Text(text) => Answer::Text(crate::model::typed(&text, 4096)),
            Answer::Cancelled => Answer::Cancelled,
        };
        Some((open.prompt.epoch, answer))
    }
}

/// Map supported queued client actions, ignoring unknown action names.
pub(crate) fn queued(actions: Vec<CoreQueued>) -> Vec<Queued> {
    (actions.into_iter())
        .filter_map(|q| match q.action.action.as_str() {
            "session.select" => (q.action.args.as_ref())
                .and_then(|args| args.get("session_id")?.as_str())
                .filter(|id| plain_id(id))
                .map(|id| Queued::Select(id.to_owned())),
            "pane.zoom" => Some(Queued::Zoom {
                session: q.session.filter(|id| plain_id(id)),
                block: q.block.filter(|id| plain_id(id)),
            }),
            "client.palette.toggle" => Some(Queued::Palette),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rex_rune::connection::prompt::PromptItem as CoreItem;
    use rexrs::api::client::ClientAction;
    use serde_json::json;
    use std::time::Duration;

    fn listed(value: serde_json::Value) -> Vec<InspectResponseAction> {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn the_palette_offers_titled_config_and_block_actions_that_need_no_arguments() {
        let actions = server_actions(&listed(json!([
            {"name": "open_project", "kind": "lua", "title": "Open Project…", "keywords": "Repo Workspace",
             "args": {"type": "object", "properties": {"project": {"type": "string"}}}},
            {"name": "com.superlogical.terminal.reset", "kind": "block", "title": "Reset Terminal", "category": "Pane"},
            {"name": "pane.split", "kind": "client", "title": "Split Pane"},
            {"name": "deploy", "kind": "lua", "title": "Deploy", "args": {"type": "object", "required": ["env"]}},
            {"name": "untitled", "kind": "lua", "title": "  "},
            {"name": "bad name", "kind": "lua", "title": "Spaced"},
            {"name": "open_project", "kind": "lua", "title": "Again"},
            {"name": "evil", "kind": "lua", "title": "Ti\u{202e}tle\u{7}", "category": "\u{1b}[31mRed"},
        ])));
        let names: Vec<&str> = actions.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["open_project", "com.superlogical.terminal.reset", "evil"]);
        assert_eq!(actions[0].category, "Actions", "the default, as in Rex");
        assert_eq!(actions[0].keywords, "repo workspace");
        assert!(!actions[0].pane && actions[1].pane, "a block action acts on a pane");
        assert_eq!((actions[2].title.as_str(), actions[2].category.as_str()), ("Title", "[31mRed"), "plain text");
    }

    fn core_prompt(kind: CoreKind) -> CorePrompt {
        CorePrompt {
            call_id: "c1".into(),
            action: Some("open_project".into()),
            title: "Open Project".into(),
            placeholder: None,
            value: Some("  my ".into()),
            confirm: None,
            kind,
            timeout_ms: 300_000,
            deadline: Instant::now() + Duration::from_secs(300),
        }
    }

    fn pick() -> CoreKind {
        let item = |id: &str, icon| CoreItem {
            id: id.into(),
            title: format!("{id} title"),
            subtitle: Some("cachyos: /home/me/x".into()),
            icon,
            detail: None,
            selected: false,
        };
        CoreKind::Pick { multiple: true, allow_other: false, items: vec![item("a", Some(PromptIcon::Folder)), item("b", None)] }
    }

    fn requested(p: CorePrompt, epoch: u64) -> PromptEvent {
        PromptEvent { epoch, kind: PromptEventKind::Requested(Arc::new(p)) }
    }

    #[test]
    fn a_question_stays_open_across_snapshots_until_it_ends_and_answers_keep_the_offer_order() {
        let mut prompts = Prompts::default();
        prompts.apply([requested(core_prompt(pick()), 3)]);
        let now = Instant::now();
        let open = prompts.asked(Some(3), now).expect("open");
        assert_eq!(open.prompt.value.as_deref(), Some("  my "), "starting text keeps its spaces");
        let PromptKind::Pick { items, .. } = &open.prompt.kind else { panic!("a pick") };
        assert_eq!((items[0].icon, items[1].icon), (Some("folder"), None));
        assert!(prompts.asked(Some(3), now).is_some(), "still open on the next snapshot");
        let reply = prompts.reply("c1", Answer::Ids(vec!["b".into(), "zzz".into(), "a".into()]));
        assert_eq!(reply, Some((3, Answer::Ids(vec!["a".into(), "b".into()]))), "only offered IDs, in order");
        assert_eq!(prompts.reply("other", Answer::Cancelled), None, "not the open question");
        let typed = prompts.reply("c1", Answer::Text(format!("a\u{1b}b{}", "c".repeat(5000))));
        assert_eq!(typed, Some((3, Answer::Text(format!("ab{}", "c".repeat(4094))))), "typed text plain and bounded");

        let rejected = PromptEventKind::ReplyRejected { call_id: "c1".into(), message: "Too\u{7} long".into() };
        prompts.apply([PromptEvent { epoch: 3, kind: rejected }]);
        assert_eq!(prompts.asked(Some(3), now).unwrap().rejected.as_deref(), Some("Too long"), "still open, with why");

        let ended = PromptEventKind::Ended { call_id: "c1".into(), reason: rex_rune::connection::prompt::EndReason::Cancelled };
        prompts.apply([PromptEvent { epoch: 3, kind: ended }]);
        assert!(prompts.asked(Some(3), now).is_none(), "closed elsewhere");
    }

    #[test]
    fn a_question_from_an_earlier_connection_or_past_its_time_is_gone() {
        let mut prompts = Prompts::default();
        prompts.apply([requested(core_prompt(CoreKind::Input), 1)]);
        assert!(prompts.asked(Some(2), Instant::now()).is_none(), "the connection it came on ended");
        prompts.apply([requested(core_prompt(CoreKind::Input), 2)]);
        assert!(prompts.asked(Some(2), Instant::now() + Duration::from_secs(301)).is_none(), "its time ran out");
        prompts.apply([requested(core_prompt(CoreKind::Input), 2)]);
        assert!(prompts.asked(None, Instant::now()).is_none(), "the connection dropped");
        assert!(prompts.asked(Some(2), Instant::now()).is_none(), "and it stays gone");
    }

    #[test]
    fn queued_requests_this_client_knows_are_passed_on_and_the_rest_ignored() {
        let q = |action: &str, args| CoreQueued {
            generation: 0,
            session: Some("session:1".into()),
            block: None,
            action: ClientAction { action: action.into(), args },
        };
        let out = queued(vec![
            q("session.select", Some(json!({"session_id": "session:2"}))),
            q("session.select", Some(json!({"session_id": "has space"}))),
            q("session.select", None),
            q("client.sidebar.toggle", None),
            q("pane.zoom", None),
            q("client.palette.toggle", None),
        ]);
        assert_eq!(out, [
            Queued::Select("session:2".into()),
            Queued::Zoom { session: Some("session:1".into()), block: None },
            Queued::Palette,
        ]);
    }
}
