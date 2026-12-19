//! Terminal find bar state, match count formatting, and corner placement.
//!
//! Starts in the top-right corner and moves to the first unobstructed corner only when it
//! would cover the selected match, resetting to top-right when closed.

use std::{collections::HashMap, hash::Hash};

pub const WIDTH: f32 = 320.0;
pub const HEIGHT: f32 = 36.0;
pub const INSET: f32 = 6.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Corner {
    #[default]
    TopRight,
    BottomRight,
    TopLeft,
    BottomLeft,
}

impl Corner {
    /// Preferred corner order (right side first since terminal output starts on the left).
    const ALL: [Corner; 4] = [Corner::TopRight, Corner::BottomRight, Corner::TopLeft, Corner::BottomLeft];

    fn top(self) -> bool {
        matches!(self, Corner::TopRight | Corner::TopLeft)
    }

    fn right(self) -> bool {
        matches!(self, Corner::TopRight | Corner::BottomRight)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Find {
    /// Open search query, or `None` when closed.
    pub bar: Option<String>,
    pub focused: bool,
    /// Last non-empty query for Find next after closing.
    pub last: String,
    pub corner: Corner,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    Focus,
    /// Search for this text (empty clears search).
    Search(String),
    /// Step to the next older match (`true`) or newer match (`false`).
    Step(bool),
}

impl Find {
    pub fn open(&mut self) -> Act {
        self.bar.get_or_insert_with(String::new);
        self.focused = true;
        Act::Focus
    }

    /// Close the bar, saving the query for Find next and resetting the corner.
    pub fn close(&mut self) -> Option<Act> {
        let text = self.bar.take()?;
        self.focused = false;
        self.corner = Corner::default();
        if !text.is_empty() {
            self.last = text;
        }
        Some(Act::Search(String::new()))
    }

    pub fn typed(&mut self, text: String) -> Option<Act> {
        let bar = self.bar.as_mut()?;
        bar.clone_from(&text);
        Some(Act::Search(text))
    }

    /// Step matches (`older` = upward). Reopens on the last query without stealing focus if
    /// closed, or opens empty for typing when nothing has been searched yet.
    pub fn step(&mut self, older: bool) -> Act {
        match &self.bar {
            Some(text) if text.is_empty() => {
                self.focused = true;
                Act::Focus
            }
            Some(_) => Act::Step(older),
            None if self.last.is_empty() => self.open(),
            None => {
                self.bar = Some(self.last.clone());
                self.focused = false;
                Act::Search(self.last.clone())
            }
        }
    }
}

/// Per-pane find bars and the last focused find input.
#[derive(Debug)]
pub struct Finds<K> {
    bars: HashMap<K, Find>,
    /// Remembered across unfocus so Escape still closes the bar after the field drops focus.
    typing: Option<K>,
}

impl<K> Default for Finds<K> {
    fn default() -> Self {
        Self { bars: HashMap::new(), typing: None }
    }
}

impl<K: Clone + Eq + Hash> Finds<K> {
    pub fn bar(&self, key: &K) -> Option<&Find> {
        self.bars.get(key).filter(|f| f.bar.is_some())
    }

    /// Some bar is open, on any pane.
    pub fn any_open(&self) -> bool {
        self.bars.values().any(|f| f.bar.is_some())
    }

    pub fn get_mut(&mut self, key: &K) -> Option<&mut Find> {
        self.bars.get_mut(key)
    }

    /// Forget the bars of panes or boxes that went, so `any_open` speaks only for live ones.
    pub fn retain(&mut self, keep: impl Fn(&K) -> bool) {
        self.bars.retain(|k, _| keep(k));
        self.typing = self.typing.take().filter(|k| keep(k));
    }

    /// Open an empty focused find bar for copy-mode `/` or `?` search. An open query is kept for
    /// Find next and the bar goes home, as closing it would.
    pub fn fresh(&mut self, key: K) -> Act {
        let find = self.bars.entry(key.clone()).or_default();
        find.close();
        find.bar = Some(String::new());
        self.hold(key);
        Act::Focus
    }

    /// Give `key`'s bar the keyboard. Only one bar has it: a field that loses it to another says nothing.
    fn hold(&mut self, key: K) {
        for (k, find) in &mut self.bars {
            find.focused = *k == key && find.bar.is_some();
        }
        self.typing = Some(key);
    }

    /// Take the keyboard from every bar, for an overlay's field or a pane gone from the screen.
    pub fn blur(&mut self) {
        self.bars.values_mut().for_each(|find| find.focused = false);
    }

    /// Reopen the last search without stealing focus (used by copy-mode `n`/`N`).
    pub fn again(&mut self, key: &K) -> Option<Act> {
        let find = self.bars.get_mut(key).filter(|f| !f.last.is_empty())?;
        find.bar = Some(find.last.clone());
        find.focused = false;
        Some(Act::Search(find.last.clone()))
    }

    pub fn query(&self, key: &K) -> Option<&str> {
        self.bar(key)?.bar.as_deref().filter(|t| !t.is_empty())
    }

    /// The bar with the keyboard.
    pub fn holding(&self) -> Option<&K> {
        self.bars.iter().find(|(_, f)| f.bar.is_some() && f.focused).map(|(k, _)| k)
    }

    pub fn typing(&self) -> Option<&K> {
        self.typing.as_ref()
    }

    pub fn open(&mut self, key: K) -> Act {
        let act = self.bars.entry(key.clone()).or_default().open();
        self.hold(key);
        act
    }

    pub fn step(&mut self, key: K, older: bool) -> Act {
        let act = self.bars.entry(key.clone()).or_default().step(older);
        if act == Act::Focus {
            self.hold(key);
        }
        act
    }

    pub fn typed(&mut self, key: &K, text: String) -> Option<Act> {
        self.bars.get_mut(key)?.typed(text)
    }

    pub fn focused(&mut self, key: K, focused: bool) {
        match self.bars.get_mut(&key) {
            Some(find) if focused && find.bar.is_some() => self.hold(key),
            Some(find) => find.focused = false,
            None => {}
        }
    }

    /// Focus an open find bar, returning false if it is closed.
    pub fn take_keyboard(&mut self, key: K) -> bool {
        if self.bar(&key).is_none() {
            return false;
        }
        self.hold(key);
        true
    }

    pub fn close(&mut self, key: &K) -> Option<Act> {
        if self.typing.as_ref() == Some(key) {
            self.typing = None;
        }
        self.bars.get_mut(key)?.close()
    }

    pub fn escape(&mut self) -> Option<(K, Act)> {
        let key = self.typing.clone()?;
        let act = self.close(&key)?;
        Some((key, act))
    }
}

/// Format the match counter ("3/12" or "No matches"), returning `(label, is_empty)`.
pub fn count(text: &str, found: Option<(Option<usize>, usize)>) -> Option<(String, bool)> {
    match found {
        _ if text.is_empty() => None,
        Some((_, 0)) => Some(("No matches".to_owned(), true)),
        Some((place, total)) => Some((format!("{}/{total}", place.unwrap_or(0)), false)),
        None => None,
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Area {
    pub size: (f32, f32),
    pub cell: (f32, f32),
}

impl Area {
    fn width(&self) -> f32 {
        WIDTH.min(self.size.0 - 2.0 * INSET).max(0.0)
    }

    /// Bar rectangle `[x, y, width, height]` in `corner`.
    pub fn bar(&self, corner: Corner) -> [f32; 4] {
        let width = self.width();
        let x = if corner.right() { self.size.0 - INSET - width } else { INSET };
        let y = if corner.top() { INSET } else { (self.size.1 - INSET - HEIGHT).max(0.0) };
        [x.max(0.0), y, width, HEIGHT]
    }

    /// True if the bar in `corner` overlaps any visible match piece `(row, first_col, last_col)`.
    fn covers(&self, corner: Corner, pieces: &[(usize, usize, usize)]) -> bool {
        let [x, y, w, h] = self.bar(corner);
        let (cw, ch) = (self.cell.0.max(1.0), self.cell.1.max(1.0));
        pieces.iter().any(|&(row, first, last)| {
            let (left, right) = (first as f32 * cw, (last + 1) as f32 * cw);
            let (top, bottom) = (row as f32 * ch, (row + 1) as f32 * ch);
            left < x + w && right > x && top < y + h && bottom > y
        })
    }

    /// Keep `current` unless it covers the selected match, otherwise pick the first clear corner.
    pub fn settle(&self, current: Corner, pieces: &[(usize, usize, usize)]) -> Corner {
        if !self.covers(current, pieces) {
            return current;
        }
        Corner::ALL.into_iter().find(|corner| !self.covers(*corner, pieces)).unwrap_or(current)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area() -> Area {
        Area { size: (640.0, 480.0), cell: (8.0, 20.0) }
    }

    #[test]
    fn the_bar_leaves_a_corner_only_for_the_selected_match_and_then_stays() {
        let area = area();
        assert_eq!(area.bar(Corner::TopRight), [314.0, 6.0, 320.0, 36.0]);
        assert_eq!(area.bar(Corner::BottomLeft), [6.0, 438.0, 320.0, 36.0]);
        // Row 0 column 70 is under the top-right bar, column 10 is not.
        assert_eq!(area.settle(Corner::TopRight, &[(0, 10, 15)]), Corner::TopRight);
        assert_eq!(area.settle(Corner::TopRight, &[(0, 70, 75)]), Corner::BottomRight);
        assert_eq!(area.settle(Corner::BottomRight, &[(5, 70, 75)]), Corner::BottomRight, "it stays");
        assert_eq!(area.settle(Corner::BottomRight, &[(23, 70, 75)]), Corner::TopRight);
        // A match across the whole top and bottom right leaves the left side.
        assert_eq!(area.settle(Corner::TopRight, &[(0, 50, 79), (23, 50, 79)]), Corner::TopLeft);
        let everywhere: Vec<_> = (0..24).map(|row| (row, 0, 79)).collect();
        assert_eq!(area.settle(Corner::BottomLeft, &everywhere), Corner::BottomLeft, "nowhere better");
        let narrow = Area { size: (200.0, 100.0), cell: (8.0, 20.0) };
        assert_eq!(narrow.bar(Corner::TopRight), [6.0, 6.0, 188.0, 36.0], "narrower in a narrow pane");
    }

    #[test]
    fn find_next_steps_an_open_bar_and_brings_a_closed_one_back_on_its_last_text() {
        let mut find = Find::default();
        assert_eq!(find.step(true), Act::Focus, "nothing searched yet: it opens for typing");
        assert_eq!(find.bar.as_deref(), Some(""));
        assert_eq!(find.step(false), Act::Focus, "an empty field takes the keyboard");
        assert_eq!(find.typed("needle".into()), Some(Act::Search("needle".into())));
        assert_eq!(find.step(true), Act::Step(true));
        assert_eq!(find.step(false), Act::Step(false));
        find.corner = Corner::BottomLeft;
        assert_eq!(find.close(), Some(Act::Search(String::new())));
        assert_eq!((find.bar.as_deref(), find.focused, find.corner), (None, false, Corner::TopRight), "home");
        assert_eq!(find.close(), None, "already closed");
        assert_eq!(find.typed("lost".into()), None, "nothing to type into");
        assert_eq!(find.step(true), Act::Search("needle".into()), "back on the last text");
        assert!(!find.focused, "the keyboard stays with the program");
        assert_eq!(find.open(), Act::Focus);
        assert_eq!(find.bar.as_deref(), Some("needle"), "Find keeps the open bar's text");
        assert!(find.typed(String::new()).is_some() && find.close().is_some());
        assert_eq!(find.last, "needle", "closing an empty bar keeps the last text");
    }

    #[test]
    fn bars_of_panes_that_went_are_forgotten() {
        let mut finds = Finds::default();
        finds.open("a");
        finds.open("b");
        finds.retain(|k| *k != "b");
        assert_eq!((finds.any_open(), finds.holding()), (true, None), "b held the keyboard last");
        finds.retain(|k| *k != "a");
        assert!(!finds.any_open());
    }

    #[test]
    fn a_fresh_copy_mode_search_keeps_the_open_query_for_find_next() {
        let mut finds = Finds::default();
        finds.open("a");
        finds.typed(&"a", "needle".into());
        finds.bars.get_mut(&"a").unwrap().corner = Corner::BottomLeft;
        assert_eq!(finds.fresh("a"), Act::Focus);
        let find = finds.bar(&"a").unwrap();
        assert_eq!((find.bar.as_deref(), find.focused, find.corner), (Some(""), true, Corner::TopRight));
        assert_eq!(find.last, "needle");
    }

    #[test]
    fn escape_closes_the_bar_however_its_field_got_the_keyboard() {
        let mut finds = Finds::default();
        assert_eq!(finds.open("a"), Act::Focus, "the shortcut");
        assert_eq!(finds.holding(), Some(&"a"));
        finds.focused("a", false);
        assert_eq!(finds.escape(), Some(("a", Act::Search(String::new()))), "the field let go first");
        assert!(finds.bar(&"a").is_none() && finds.typing().is_none());
        assert_eq!(finds.escape(), None, "nothing left to close");

        assert_eq!(finds.step("b", true), Act::Focus, "Find next with nothing searched");
        assert_eq!(finds.escape().map(|(k, _)| k), Some("b"));

        assert!(!finds.take_keyboard("c"), "no bar to click");
        finds.open("c");
        assert_eq!(finds.typed(&"c", "x".into()), Some(Act::Search("x".into())));
        finds.focused("c", false);
        assert_eq!(finds.holding(), None, "the terminal has the keyboard");
        assert!(finds.take_keyboard("c"), "a click on the bar");
        assert_eq!(finds.escape().map(|(k, _)| k), Some("c"));
        assert_eq!(finds.step("c", true), Act::Search("x".into()), "reopened without the keyboard");
        assert_eq!(finds.escape(), None, "it never had the keyboard");
        assert!(finds.bar(&"c").is_some());

        finds.open("d");
        finds.open("e");
        assert_eq!(finds.holding(), Some(&"e"), "the newest bar took the keyboard from the other");
        finds.focused("d", false);
        assert_eq!(finds.holding(), Some(&"e"), "the other bar letting go late changes nothing");
        finds.blur();
        assert_eq!(finds.holding(), None, "an overlay took the keyboard");
        assert_eq!(finds.escape().map(|(k, _)| k), Some("e"), "Escape still closes the bar typed in last");
    }

    #[test]
    fn the_count_shows_the_place_or_that_there_are_none_once_there_is_text() {
        assert_eq!(count("", Some((Some(1), 4))), None);
        assert_eq!(count("x", None), None, "the first pass hasn't started");
        assert_eq!(count("x", Some((None, 0))), Some(("No matches".into(), true)));
        assert_eq!(count("x", Some((Some(3), 12))), Some(("3/12".into(), false)));
        assert_eq!(count("x", Some((None, 12))), Some(("0/12".into(), false)));
    }
}
