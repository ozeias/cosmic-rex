//! `rex://session` links in rex-rune's format for opening a session or tab on a saved box.
//! Links are treated as untrusted input: rex-rune's parser rejects anything unrecognized, links
//! only resolve to saved boxes (never adding one), and errors never echo the input link.
use crate::{BoxConfig, Boxes};
use rex_rune::session_link::{self as link, Refusal, Resolution};

/// Resolved target of a session link: a saved box, session ID, and optional tab ID.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionLink {
    pub box_id: String,
    pub session: String,
    pub tab: Option<String>,
}

/// Whether a launch argument starts with `rex:` (case-insensitive), validated later by [`Boxes::read_link`].
pub fn looks_like_link(argument: &str) -> bool {
    link::looks_like_link(argument)
}

impl BoxConfig {
    /// Formats a `rex://session` link for `session` (and optional tab `window`), stripping any
    /// password, query, or fragment. Returns `None` for local shells or unencodable IDs.
    pub fn session_link(&self, session: &str, window: Option<&str>) -> Option<String> {
        (!self.is_local()).then(|| link::format(&self.endpoint, session, window)).flatten()
    }
}

impl Boxes {
    /// Parses and resolves a session link against saved boxes (`host=local` matches this computer's server).
    pub fn read_link(&self, text: &str) -> Result<SessionLink, String> {
        let read = link::parse(text).map_err(refused)?;
        let servers: Vec<&BoxConfig> = self.iter().filter(|c| !c.is_local()).collect();
        match link::resolve(&read.host, servers.iter().map(|c| c.endpoint.as_str()), &crate::local_endpoint()) {
            Resolution::Found(at) => {
                Ok(SessionLink { box_id: servers[at].id.clone(), session: read.session, tab: read.window })
            }
            Resolution::Unknown => Err("This link names a host that isn't saved here.".into()),
            Resolution::Ambiguous => Err("More than one saved host has this link's address.".into()),
        }
    }
}

/// Maps rex-rune refusal reasons to this app's wording.
fn refused(why: Refusal) -> String {
    match why {
        Refusal::Pair => "Pairing links don't open here.".into(),
        Refusal::UnknownKind => "This kind of Rex link doesn't open here.".into(),
        Refusal::UnknownKey => "This Rex link has a setting this app doesn't know.".into(),
        Refusal::BadHost => "This Rex link names a host this app can't read.".into(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boxes() -> Boxes {
        let make = |id: &str, endpoint: &str| BoxConfig {
            id: id.into(),
            label: id.into(),
            monogram: id[..2].into(),
            tint: 0,
            endpoint: endpoint.into(),
            connect_on_start: false,
            shell: None,
            folder: None,
        };
        Boxes::temporary(vec![
            make("here", &crate::local_endpoint()),
            make("far", "ssh://me@far.example"),
            make("shells", crate::LOCAL),
        ])
    }

    #[test]
    fn a_copied_link_opens_its_session_and_tab_on_the_same_box() {
        let boxes = boxes();
        let far = boxes.config("far").unwrap();
        let tab = far.session_link("session:a", Some("window:1")).unwrap();
        assert_eq!(tab, "rex://session?host=ssh://me%40far.example&session=session:a&tab=window:1");
        let opened = boxes.read_link(&tab).unwrap();
        assert_eq!(opened, SessionLink { box_id: "far".into(), session: "session:a".into(), tab: Some("window:1".into()) });
        let session = boxes.config("here").unwrap().session_link("session:b", None).unwrap();
        assert_eq!(boxes.read_link(&session).unwrap().box_id, "here");
        assert_eq!(boxes.read_link("rex://session?host=local&session=s1").unwrap().box_id, "here", "local is this computer's server");
        assert_eq!(boxes.config("shells").unwrap().session_link("s1", None), None, "shells here have no Rex sessions");
    }

    #[test]
    fn a_link_never_reaches_a_box_that_isnt_saved_or_anything_it_doesnt_understand() {
        let boxes = boxes();
        let refused = |text: &str| boxes.read_link(text).unwrap_err();
        assert_eq!(refused("rex://session?host=ssh%3A%2F%2Fother&session=s1"), "This link names a host that isn't saved here.");
        assert_eq!(refused("rex://pair?code=x"), "Pairing links don't open here.");
        assert_eq!(refused("rex://settings/terminal"), "This kind of Rex link doesn't open here.");
        assert_eq!(refused("rex://session?host=local&session=s1&run=rm"), "This Rex link has a setting this app doesn't know.");
        assert!(boxes.read_link("rex://session?host=local").is_err(), "a session is needed");
        assert!(boxes.read_link("https://example.org").is_err());
        let secret = "rex://session?host=local&session=hunter2%00";
        assert!(!refused(secret).contains("hunter2"), "a refusal never repeats the link");
        assert!(looks_like_link("REX://session") && !looks_like_link("--demo"));
    }
}
