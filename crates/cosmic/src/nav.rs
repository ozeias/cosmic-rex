//! Tab cycling and tab reordering helpers (matching rex-rune navigation rules).

/// Target for Ctrl+Tab: a specific tab, or an unfocused session whose tabs aren't loaded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stop {
    pub id: String,
    pub session: String,
    pub window: Option<String>,
}

impl Stop {
    fn holds(&self, current: &Stop) -> bool {
        self == current || (self.id == current.id && self.session == current.session && self.window.is_none())
    }
}

/// Step forward or backward through `stops`, wrapping at the ends.
pub fn across<'a>(stops: &'a [Stop], current: Option<&Stop>, next: bool) -> Option<&'a Stop> {
    let len = stops.len();
    let at = current.and_then(|c| stops.iter().position(|s| s.holds(c)));
    let to = match at {
        Some(at) if next => (at + 1) % len,
        Some(at) => (at + len - 1) % len,
        None if next => 0,
        None => len.checked_sub(1)?,
    };
    stops.get(to)
}

/// Adjacent tab in `tabs` without wrapping.
pub fn beside<'a>(tabs: &[&'a str], current: &str, next: bool) -> Option<&'a str> {
    let at = tabs.iter().position(|t| *t == current)?;
    let to = if next { at + 1 } else { at.checked_sub(1)? };
    tabs.get(to).copied()
}

/// Target tab ID to insert `window` before when moving one slot, or `Some(None)` for the end.
pub fn moved(order: &[&str], window: &str, right: bool) -> Option<Option<String>> {
    let place = order.iter().position(|w| *w == window)?;
    if !right {
        return Some(Some(order[place.checked_sub(1)?].to_owned()));
    }
    match order.get(place + 2) {
        Some(before) => Some(Some((*before).to_owned())),
        None if place + 1 < order.len() => Some(None),
        None => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stop(id: &str, session: &str, window: Option<&str>) -> Stop {
        Stop { id: id.into(), session: session.into(), window: window.map(Into::into) }
    }

    #[test]
    fn ctrl_tab_goes_through_every_boxs_tabs_and_wraps() {
        // Box a shows session s (tabs 1, 2) plus another session t, and box b shows session u.
        let stops = [
            stop("a", "s", Some("1")),
            stop("a", "s", Some("2")),
            stop("a", "t", None),
            stop("b", "u", Some("9")),
        ];
        let on = |id, session, window| stop(id, session, window);
        assert_eq!(across(&stops, Some(&on("a", "s", Some("1"))), true), Some(&stops[1]));
        assert_eq!(across(&stops, Some(&on("a", "s", Some("2"))), true), Some(&stops[2]));
        assert_eq!(across(&stops, Some(&on("b", "u", Some("9"))), true), Some(&stops[0]), "wraps to the first");
        assert_eq!(across(&stops, Some(&on("a", "s", Some("1"))), false), Some(&stops[3]), "and back to the last");
        // A session known only as one stop is where any of its tabs is.
        assert_eq!(across(&stops, Some(&on("a", "t", Some("7"))), true), Some(&stops[3]));
        assert_eq!(across(&stops, None, true), Some(&stops[0]));
        assert_eq!(across(&stops, None, false), Some(&stops[3]));
        assert_eq!(across(&[], None, true), None);
    }

    #[test]
    fn ctrl_page_keys_stop_at_either_end_of_the_session() {
        let tabs = ["1", "2", "3"];
        assert_eq!(beside(&tabs, "1", true), Some("2"));
        assert_eq!(beside(&tabs, "3", true), None);
        assert_eq!(beside(&tabs, "2", false), Some("1"));
        assert_eq!(beside(&tabs, "1", false), None);
        assert_eq!(beside(&tabs, "gone", true), None);
    }

    #[test]
    fn a_tab_moves_one_place_by_naming_the_tab_it_goes_before() {
        let order = ["1", "2", "3", "4"];
        assert_eq!(moved(&order, "2", false), Some(Some("1".into())));
        assert_eq!(moved(&order, "1", false), None, "already first");
        assert_eq!(moved(&order, "2", true), Some(Some("4".into())));
        assert_eq!(moved(&order, "3", true), Some(None), "next to last goes to the end");
        assert_eq!(moved(&order, "4", true), None, "already last");
        assert_eq!(moved(&order, "gone", true), None);
    }
}
