//! Copy mode state machine and key bindings (matching rex-rune `src/app/copy_mode.rs`).
//!
//! Tracks numeric counts, `g`/`y` prefixes, and search direction, translating key presses
//! into backend copy-mode operations without forwarding input to the terminal.
use rex_backend::{CopyMotion, CopyOp, CopyUnit};

const MAX_COUNT: u32 = 9999;

/// Multi-key prefix awaiting its second key (`gg` or `yy`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Prefix {
    G,
    Y,
}

/// Search direction: `/` searches down (newer), `?` searches up (older).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Direction {
    #[default]
    Down,
    Up,
}

impl Direction {
    /// True when a search step should move toward older matches (`n` follows direction, `N` reverses).
    pub fn older(self, opposite: bool) -> bool {
        (self == Direction::Up) ^ opposite
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    /// Escape or Ctrl+C.
    Cancel,
    /// Ctrl + lowercase letter.
    Ctrl(char),
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
    Enter,
    Char(char),
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    Op(CopyOp),
    Exit,
    Search(Direction),
    Again { older: bool, count: u32 },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    pub key: (String, String),
    /// Monotonic ID checked by the backend to ignore stale ops.
    pub epoch: u64,
    pub unit: Option<CopyUnit>,
    pub count: Option<u32>,
    pub prefix: Option<Prefix>,
    /// True if the find bar was opened from copy mode and should close with it.
    pub opened_search: bool,
    pub direction: Direction,
}

impl Session {
    pub fn new(key: (String, String), epoch: u64) -> Self {
        Self { key, epoch, unit: None, count: None, prefix: None, opened_search: false, direction: Direction::Down }
    }

    /// Header badge text (for example `copy`, `copy · visual`, `copy · 12`, `copy · g`).
    pub fn label(&self) -> String {
        let mut label = match self.unit {
            None => "copy",
            Some(CopyUnit::Char) => "copy · visual",
            Some(CopyUnit::Line) => "copy · line",
            Some(CopyUnit::Block) => "copy · block",
        }
        .to_owned();
        let prefix = self.prefix.map(|p| if p == Prefix::G { "g" } else { "y" });
        let suffix = match (self.count, prefix) {
            (Some(n), Some(p)) => format!("{n}{p}"),
            (Some(n), None) => n.to_string(),
            (None, Some(p)) => p.to_owned(),
            (None, None) => return label,
        };
        label.push_str(" · ");
        label.push_str(&suffix);
        label
    }

    fn take_count(&mut self) -> Option<u32> {
        self.prefix = None;
        self.count.take()
    }

    fn moved(&mut self, motion: CopyMotion) -> Vec<Effect> {
        let count = self.take_count().unwrap_or(1);
        vec![Effect::Op(CopyOp::Move(motion, count))]
    }

    fn moved_once(&mut self, motion: CopyMotion) -> Vec<Effect> {
        self.take_count();
        vec![Effect::Op(CopyOp::Move(motion, 1))]
    }

    fn select(&mut self, unit: CopyUnit) -> Vec<Effect> {
        self.take_count();
        self.unit = if self.unit == Some(unit) { None } else { Some(unit) };
        vec![Effect::Op(CopyOp::Select(unit))]
    }

    fn yank(&mut self) -> Vec<Effect> {
        self.take_count();
        if self.unit.is_none() {
            return Vec::new();
        }
        vec![Effect::Op(CopyOp::Yank), Effect::Exit]
    }

    pub fn press(&mut self, key: Key) -> Vec<Effect> {
        match key {
            // Cancel clears pending count/prefix first, then selection, then exits copy mode.
            Key::Cancel if self.count.is_some() || self.prefix.is_some() => {
                self.take_count();
                Vec::new()
            }
            Key::Cancel if self.unit.is_some() => {
                self.unit = None;
                vec![Effect::Op(CopyOp::ClearSelection)]
            }
            Key::Cancel => vec![Effect::Exit],
            Key::Ctrl('u') => self.moved(CopyMotion::HalfPageUp),
            Key::Ctrl('d') => self.moved(CopyMotion::HalfPageDown),
            Key::Ctrl('b') => self.moved(CopyMotion::PageUp),
            Key::Ctrl('f') => self.moved(CopyMotion::PageDown),
            Key::Ctrl('v') => self.select(CopyUnit::Block),
            Key::Left => self.moved(CopyMotion::Left),
            Key::Right => self.moved(CopyMotion::Right),
            Key::Up => self.moved(CopyMotion::Up),
            Key::Down => self.moved(CopyMotion::Down),
            Key::PageUp => self.moved(CopyMotion::PageUp),
            Key::PageDown => self.moved(CopyMotion::PageDown),
            Key::Home => self.moved_once(CopyMotion::LineStart),
            Key::End => self.moved_once(CopyMotion::LineEnd),
            Key::Enter => self.yank(),
            Key::Char(c) => self.typed(c),
            Key::Ctrl(_) | Key::Other => {
                self.take_count();
                Vec::new()
            }
        }
    }

    fn typed(&mut self, c: char) -> Vec<Effect> {
        if let Some(prefix) = self.prefix {
            let count = self.take_count();
            return match (prefix, c) {
                (Prefix::G, 'g') => {
                    let motion = count.map_or(CopyMotion::Top, |n| CopyMotion::LineNumber(n as usize));
                    vec![Effect::Op(CopyOp::Move(motion, 1))]
                }
                (Prefix::Y, 'y') => vec![Effect::Op(CopyOp::YankLine(count.unwrap_or(1))), Effect::Exit],
                // Any other key after `g` or `y` cancels the prefix.
                _ => Vec::new(),
            };
        }
        match c {
            '1'..='9' | '0' if c != '0' || self.count.is_some() => {
                let digit = c.to_digit(10).unwrap_or(0);
                let count = self.count.unwrap_or(0).saturating_mul(10).saturating_add(digit);
                self.count = Some(count.clamp(1, MAX_COUNT));
                Vec::new()
            }
            '0' => self.moved_once(CopyMotion::LineStart),
            'h' => self.moved(CopyMotion::Left),
            'j' => self.moved(CopyMotion::Down),
            'k' => self.moved(CopyMotion::Up),
            'l' => self.moved(CopyMotion::Right),
            'w' => self.moved(CopyMotion::WordForward),
            'b' => self.moved(CopyMotion::WordBackward),
            'e' => self.moved(CopyMotion::WordEnd),
            'W' => self.moved(CopyMotion::BigWordForward),
            'B' => self.moved(CopyMotion::BigWordBackward),
            'E' => self.moved(CopyMotion::BigWordEnd),
            '^' => self.moved_once(CopyMotion::FirstNonBlank),
            '$' => self.moved_once(CopyMotion::LineEnd),
            'H' => self.moved_once(CopyMotion::ViewportTop),
            'M' => self.moved_once(CopyMotion::ViewportMiddle),
            'L' => self.moved_once(CopyMotion::ViewportBottom),
            'g' => {
                self.prefix = Some(Prefix::G);
                Vec::new()
            }
            'G' => {
                let motion = self.take_count().map_or(CopyMotion::Bottom, |n| CopyMotion::LineNumber(n as usize));
                vec![Effect::Op(CopyOp::Move(motion, 1))]
            }
            'v' => self.select(CopyUnit::Char),
            'V' => self.select(CopyUnit::Line),
            'o' => {
                self.take_count();
                vec![Effect::Op(CopyOp::SwapEnds)]
            }
            'y' if self.unit.is_some() => self.yank(),
            'y' => {
                self.prefix = Some(Prefix::Y);
                Vec::new()
            }
            'Y' => {
                let count = self.take_count().unwrap_or(1);
                vec![Effect::Op(CopyOp::YankLine(count)), Effect::Exit]
            }
            '/' | '?' => {
                self.take_count();
                let direction = if c == '/' { Direction::Down } else { Direction::Up };
                self.direction = direction;
                self.opened_search = true;
                vec![Effect::Search(direction)]
            }
            'n' | 'N' => {
                let count = self.take_count().unwrap_or(1).min(100);
                vec![Effect::Again { older: self.direction.older(c == 'N'), count }]
            }
            'q' => vec![Effect::Exit],
            _ => {
                self.take_count();
                Vec::new()
            }
        }
    }
}

/// Map a key event to a copy-mode key (AltGr symbols like `$ ^ / ?` count as characters).
pub fn key(named: Option<NamedKey>, text: Option<char>, ctrl: bool, alt: bool, logo: bool) -> Key {
    if logo {
        return Key::Other;
    }
    if ctrl && !alt {
        return match (named, text) {
            (_, Some(c)) if c.is_ascii_alphabetic() => match c.to_ascii_lowercase() {
                'c' => Key::Cancel,
                letter => Key::Ctrl(letter),
            },
            _ => Key::Other,
        };
    }
    match named {
        Some(NamedKey::Escape) if !alt => return Key::Cancel,
        Some(NamedKey::Left | NamedKey::Backspace) if !alt => return Key::Left,
        Some(NamedKey::Right) if !alt => return Key::Right,
        Some(NamedKey::Up) if !alt => return Key::Up,
        Some(NamedKey::Down) if !alt => return Key::Down,
        Some(NamedKey::Home) if !alt => return Key::Home,
        Some(NamedKey::End) if !alt => return Key::End,
        Some(NamedKey::PageUp) if !alt => return Key::PageUp,
        Some(NamedKey::PageDown) if !alt => return Key::PageDown,
        Some(NamedKey::Enter) if !alt => return Key::Enter,
        Some(_) => return Key::Other,
        None => {}
    }
    match text {
        Some(c) if !alt && !ctrl && !c.is_control() => Key::Char(c),
        Some(c @ ('$' | '^' | '/' | '?')) => Key::Char(c),
        _ => Key::Other,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NamedKey {
    Escape,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
    Enter,
    Backspace,
    Other,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session() -> Session {
        Session::new(("box".into(), "block:1".into()), 3)
    }

    fn typed(s: &mut Session, keys: &str) -> Vec<Effect> {
        keys.chars().flat_map(|c| s.press(Key::Char(c))).collect()
    }

    #[test]
    fn counts_prefixes_and_motions_follow_the_core() {
        let mut s = session();
        assert_eq!(typed(&mut s, "5"), []);
        assert_eq!(s.label(), "copy · 5");
        assert_eq!(typed(&mut s, "j"), [Effect::Op(CopyOp::Move(CopyMotion::Down, 5))]);
        assert_eq!(s.count, None, "a step uses the count up");
        assert_eq!(typed(&mut s, "0"), [Effect::Op(CopyOp::Move(CopyMotion::LineStart, 1))], "0 alone is a motion");
        assert_eq!(typed(&mut s, "10w"), [Effect::Op(CopyOp::Move(CopyMotion::WordForward, 10))], "after a digit, a digit");
        assert_eq!(typed(&mut s, "gg"), [Effect::Op(CopyOp::Move(CopyMotion::Top, 1))]);
        assert_eq!(typed(&mut s, "12g"), []);
        assert_eq!(s.label(), "copy · 12g");
        assert_eq!(typed(&mut s, "g"), [Effect::Op(CopyOp::Move(CopyMotion::LineNumber(12), 1))]);
        assert_eq!(typed(&mut s, "G"), [Effect::Op(CopyOp::Move(CopyMotion::Bottom, 1))]);
        assert_eq!(typed(&mut s, "3$"), [Effect::Op(CopyOp::Move(CopyMotion::LineEnd, 1))], "$ takes no count");
        assert_eq!(typed(&mut s, "gx"), [], "another key drops the prefix");
        assert_eq!((s.prefix, s.count), (None, None));
        assert_eq!(typed(&mut s, "99999"), []);
        assert_eq!(s.count, Some(MAX_COUNT));
        assert_eq!(s.press(Key::Ctrl('d')), [Effect::Op(CopyOp::Move(CopyMotion::HalfPageDown, MAX_COUNT))]);
        assert_eq!(s.press(Key::Home), [Effect::Op(CopyOp::Move(CopyMotion::LineStart, 1))]);
        assert_eq!(s.press(Key::PageUp), [Effect::Op(CopyOp::Move(CopyMotion::PageUp, 1))]);
    }

    #[test]
    fn selecting_and_copying_end_copy_mode_and_escape_backs_out_one_step_at_a_time() {
        let mut s = session();
        assert_eq!(s.press(Key::Enter), [], "nothing selected: Enter does nothing");
        assert_eq!(typed(&mut s, "v"), [Effect::Op(CopyOp::Select(CopyUnit::Char))]);
        assert_eq!(s.label(), "copy · visual");
        assert_eq!(typed(&mut s, "V"), [Effect::Op(CopyOp::Select(CopyUnit::Line))], "switches");
        assert_eq!(s.press(Key::Ctrl('v')), [Effect::Op(CopyOp::Select(CopyUnit::Block))]);
        assert_eq!(s.press(Key::Ctrl('v')), [Effect::Op(CopyOp::Select(CopyUnit::Block))], "the same unit ends it");
        assert_eq!(s.unit, None);
        typed(&mut s, "v");
        typed(&mut s, "4");
        assert_eq!(s.press(Key::Cancel), [], "the count goes first");
        assert_eq!(s.press(Key::Cancel), [Effect::Op(CopyOp::ClearSelection)], "then the selection");
        assert_eq!(s.press(Key::Cancel), [Effect::Exit], "then copy mode");
        typed(&mut s, "v");
        assert_eq!(typed(&mut s, "y"), [Effect::Op(CopyOp::Yank), Effect::Exit]);
        let mut s = session();
        typed(&mut s, "V");
        assert_eq!(s.press(Key::Enter), [Effect::Op(CopyOp::Yank), Effect::Exit]);
        let mut s = session();
        assert_eq!(typed(&mut s, "3yy"), [Effect::Op(CopyOp::YankLine(3)), Effect::Exit]);
        assert_eq!(typed(&mut s, "Y"), [Effect::Op(CopyOp::YankLine(1)), Effect::Exit]);
        assert_eq!(typed(&mut s, "o"), [Effect::Op(CopyOp::SwapEnds)]);
        assert_eq!(typed(&mut s, "q"), [Effect::Exit]);
        assert_eq!(typed(&mut s, "z"), [], "other keys are swallowed");
    }

    #[test]
    fn search_keys_open_the_find_bar_and_repeat_its_way_or_the_other() {
        let mut s = session();
        assert_eq!(typed(&mut s, "?"), [Effect::Search(Direction::Up)]);
        assert!(s.opened_search);
        assert_eq!(typed(&mut s, "n"), [Effect::Again { older: true, count: 1 }]);
        assert_eq!(typed(&mut s, "3N"), [Effect::Again { older: false, count: 3 }]);
        assert_eq!(typed(&mut s, "/"), [Effect::Search(Direction::Down)]);
        assert_eq!(typed(&mut s, "500n"), [Effect::Again { older: false, count: 100 }], "at most 100 steps");
    }

    #[test]
    fn keys_are_read_as_copy_mode_reads_them() {
        use NamedKey as N;
        assert_eq!(key(Some(N::Escape), None, false, false, false), Key::Cancel);
        assert_eq!(key(None, Some('c'), true, false, false), Key::Cancel, "Ctrl+C");
        assert_eq!(key(None, Some('V'), true, false, false), Key::Ctrl('v'));
        assert_eq!(key(Some(N::Backspace), None, false, false, false), Key::Left);
        assert_eq!(key(None, Some('G'), false, false, false), Key::Char('G'));
        assert_eq!(key(None, Some('$'), true, true, false), Key::Char('$'), "AltGr's $");
        assert_eq!(key(None, Some('x'), false, true, false), Key::Other, "Alt+x");
        assert_eq!(key(None, Some('j'), false, false, true), Key::Other, "Super+j");
        assert_eq!(key(Some(N::Other), None, false, false, false), Key::Other);
    }
}
