//! Title-bar session menu listing all boxes' sessions with filtering and Ctrl+Shift+1…9 shortcuts.
use crate::ui::BoxRow;
use rex_backend::{BoxConfig, Session};

const NUMBERED: u8 = 9;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    Open { id: String, session: String },
    Create { id: String, label: Option<String> },
}

pub struct Entry<'a> {
    pub session: &'a Session,
    /// 1-based shortcut slot across the unfiltered list.
    pub number: Option<u8>,
    pub current: bool,
}

pub struct Group<'a> {
    pub config: &'a BoxConfig,
    pub online: bool,
    pub sessions: Vec<Entry<'a>>,
}

pub struct Menu<'a> {
    pub groups: Vec<Group<'a>>,
    /// Active box if online (target for creating new sessions).
    pub here: Option<&'a BoxConfig>,
    /// Typed name offered for creation on `here` when not already taken.
    pub create: Option<String>,
    filtered: bool,
}

impl<'a> Menu<'a> {
    pub fn new(boxes: &[BoxRow<'a>], current: Option<&str>, filter: &str) -> Self {
        let wanted = filter.trim().to_lowercase();
        let here = boxes.iter().find(|b| Some(b.config.id.as_str()) == current && online(b));
        let mut numbers = 1..=NUMBERED;
        let mut groups = Vec::with_capacity(boxes.len());
        for row in boxes {
            let shown = row.now.and_then(|s| s.session.as_deref()).filter(|_| Some(row.config.id.as_str()) == current);
            let whole_box = row.config.label.to_lowercase().contains(&wanted);
            let sessions: Vec<Entry<'a>> = sessions(row)
                .iter()
                .map(|session| Entry { session, number: numbers.next(), current: shown == Some(session.id.as_str()) })
                .filter(|e| whole_box || e.session.label.to_lowercase().contains(&wanted))
                .collect();
            if wanted.is_empty() || whole_box || !sessions.is_empty() {
                groups.push(Group { config: row.config, online: online(row), sessions });
            }
        }
        let taken = |b: &BoxRow<'_>| sessions(b).iter().any(|s| s.label.trim().eq_ignore_ascii_case(filter.trim()));
        let create = here.filter(|b| !wanted.is_empty() && !taken(b)).map(|_| filter.trim().to_owned());
        Self { groups, here: here.map(|b| b.config), create, filtered: !wanted.is_empty() }
    }

    /// First openable matching `(box_id, session_id)` when filtered.
    pub fn target(&self) -> Option<(&str, &str)> {
        if !self.filtered {
            return None;
        }
        self.groups
            .iter()
            .filter(|g| g.online)
            .find_map(|g| g.sessions.first().map(|e| (g.config.id.as_str(), e.session.id.as_str())))
    }

    /// Open the first matching session, or create one with the typed name.
    pub fn enter(&self) -> Option<Pick> {
        if let Some((id, session)) = self.target() {
            return Some(Pick::Open { id: id.to_owned(), session: session.to_owned() });
        }
        let (here, label) = (self.here?, self.create.clone()?);
        Some(Pick::Create { id: here.id.clone(), label: Some(label) })
    }

    pub fn new_session(&self) -> Option<Pick> {
        self.here.map(|c| Pick::Create { id: c.id.clone(), label: None })
    }
}

/// Return the `n`th session (1..=9) across all boxes if its box is online.
pub fn numbered(boxes: &[BoxRow<'_>], n: u8) -> Option<Pick> {
    if !(1..=NUMBERED).contains(&n) {
        return None;
    }
    let (row, session) =
        boxes.iter().flat_map(|row| sessions(row).iter().map(move |s| (row, s))).nth(usize::from(n - 1))?;
    online(row).then(|| Pick::Open { id: row.config.id.clone(), session: session.id.clone() })
}

fn online(row: &BoxRow<'_>) -> bool {
    row.now.is_some_and(|s| s.connected)
}

fn sessions<'a>(row: &BoxRow<'a>) -> &'a [Session] {
    row.now.map_or(&[], |s| s.sessions.as_slice())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rex_backend::{AgentState, Snapshot};

    fn config(id: &str, label: &str) -> BoxConfig {
        BoxConfig {
            id: id.into(),
            label: label.into(),
            monogram: label[..2].to_uppercase(),
            tint: 0,
            endpoint: format!("ssh://{id}"),
            connect_on_start: true,
        }
    }

    fn snapshot(connected: bool, shown: Option<&str>, labels: &[&str]) -> Snapshot {
        let session = |l: &&str| Session { id: format!("s-{l}"), label: (*l).into(), state: AgentState::Idle, about: String::new() };
        Snapshot {
            connected,
            session: shown.map(|l| format!("s-{l}")),
            sessions: labels.iter().map(session).collect(),
            ..Default::default()
        }
    }

    /// Sample multi-box state (two online, one offline) for tests.
    fn screenshot() -> (Vec<BoxConfig>, Vec<Snapshot>) {
        let configs = vec![config("mac", "This Mac"), config("cachy", "CachyOS"), config("studio", "MacStudio")];
        let now = vec![
            snapshot(true, Some("Trading"), &["General", "Trading", "AllCoda"]),
            snapshot(true, Some("General"), &["General", "Dzo", "AirCaptain", "AirCaptain - CodeRun WT", "AirCaptain - Infra"]),
            snapshot(false, None, &["fish-default-shell", "local-models-ferry"]),
        ];
        (configs, now)
    }

    fn rows<'a>(configs: &'a [BoxConfig], now: &'a [Snapshot]) -> Vec<BoxRow<'a>> {
        configs.iter().zip(now).map(|(config, now)| BoxRow { config, now: Some(now) }).collect()
    }

    fn open(id: &str, session: &str) -> Option<Pick> {
        Some(Pick::Open { id: id.into(), session: format!("s-{session}") })
    }

    fn create(id: &str, label: &str) -> Option<Pick> {
        Some(Pick::Create { id: id.into(), label: Some(label.into()) })
    }

    #[test]
    fn every_box_lists_its_sessions_numbered_down_the_whole_menu() {
        let (configs, now) = screenshot();
        let menu = Menu::new(&rows(&configs, &now), Some("cachy"), "");
        let names: Vec<&str> = menu.groups.iter().map(|g| g.config.label.as_str()).collect();
        assert_eq!(names, ["This Mac", "CachyOS", "MacStudio"]);
        let numbers: Vec<Option<u8>> = menu.groups.iter().flat_map(|g| g.sessions.iter().map(|e| e.number)).collect();
        let mut expected: Vec<Option<u8>> = (1..=9).map(Some).collect();
        expected.push(None);
        assert_eq!(numbers, expected, "only the first nine get a number");
        let checked: Vec<(&str, &str)> = (menu.groups.iter())
            .flat_map(|g| g.sessions.iter().filter(|e| e.current).map(|e| (g.config.id.as_str(), e.session.label.as_str())))
            .collect();
        assert_eq!(checked, [("cachy", "General")], "only the box on screen's session is checked");
        assert_eq!(menu.groups.iter().map(|g| g.online).collect::<Vec<_>>(), [true, true, false]);
        assert_eq!((menu.target(), menu.enter(), menu.create.as_deref()), (None, None, None), "nothing typed");
    }

    #[test]
    fn typing_narrows_by_session_or_box_name_and_keeps_the_numbers() {
        let (configs, now) = screenshot();
        let rows = rows(&configs, &now);
        let menu = Menu::new(&rows, Some("cachy"), "air");
        assert_eq!(menu.groups.len(), 1, "boxes with no match are left out");
        let found: Vec<(&str, Option<u8>)> =
            menu.groups[0].sessions.iter().map(|e| (e.session.label.as_str(), e.number)).collect();
        assert_eq!(found, [("AirCaptain", Some(6)), ("AirCaptain - CodeRun WT", Some(7)), ("AirCaptain - Infra", Some(8))]);
        let menu = Menu::new(&rows, Some("cachy"), "GEN");
        assert_eq!(menu.groups.iter().map(|g| g.config.id.as_str()).collect::<Vec<_>>(), ["mac", "cachy"]);
        let menu = Menu::new(&rows, Some("cachy"), " studio ");
        assert_eq!(menu.groups.len(), 1);
        assert_eq!(menu.groups[0].sessions.len(), 2, "a box's name brings all its sessions");
    }

    #[test]
    fn enter_opens_the_first_match_it_can_else_makes_the_typed_name_here() {
        let (configs, now) = screenshot();
        let rows = rows(&configs, &now);
        let enter = |typed: &str| Menu::new(&rows, Some("cachy"), typed).enter();
        assert_eq!(enter("dzo"), open("cachy", "Dzo"));
        assert_eq!(enter("general"), open("mac", "General"), "the first match in the menu");
        assert_eq!(enter("ferry"), create("cachy", "ferry"), "a box that isn't connected can't open it");
        assert_eq!(enter("  new project "), create("cachy", "new project"));
        assert_eq!(enter("   "), None);
        let menu = Menu::new(&rows, Some("cachy"), "dzo");
        assert_eq!(menu.create, None, "the box on screen already has a session with that name");
        assert_eq!(menu.target(), Some(("cachy", "s-Dzo")));
        assert_eq!(Menu::new(&rows, Some("cachy"), "trading").create.as_deref(), Some("trading"), "only the box on screen counts");
        assert_eq!(Menu::new(&rows, Some("cachy"), "").new_session(), Some(Pick::Create { id: "cachy".into(), label: None }));
    }

    #[test]
    fn nothing_is_made_on_a_box_that_isnt_connected() {
        let (configs, now) = screenshot();
        let rows = rows(&configs, &now);
        let menu = Menu::new(&rows, Some("studio"), "scratch");
        assert_eq!((menu.here, menu.create.as_deref(), menu.enter(), menu.new_session()), (None, None, None, None));
        let gone = [BoxRow { config: &configs[0], now: None }];
        let menu = Menu::new(&gone, Some("mac"), "");
        assert_eq!((menu.groups.len(), menu.groups[0].sessions.len(), menu.groups[0].online), (1, 0, false));
    }

    #[test]
    fn ctrl_shift_numbers_open_only_sessions_that_can_be_opened() {
        let (configs, now) = screenshot();
        let rows = rows(&configs, &now);
        assert_eq!(numbered(&rows, 2), open("mac", "Trading"));
        assert_eq!(numbered(&rows, 4), open("cachy", "General"));
        assert_eq!(numbered(&rows, 8), open("cachy", "AirCaptain - Infra"));
        assert_eq!(numbered(&rows, 9), None, "MacStudio isn't connected");
        assert_eq!((numbered(&rows, 0), numbered(&rows, 10)), (None, None));
    }
}
