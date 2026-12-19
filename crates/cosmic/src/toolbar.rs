//! Floating toolbar reveal state (adapted from rex-rune `app/toolbar_reveal.rs`, MIT).
//!
//! In `OnHover`, resting on the top edge floats the toolbar over the panes without resizing
//! terminals. `Hidden` only floats it when toggled with Reveal toolbar or while a menu is open,
//! keeping the tabs in a strip of their own ([`strip`]).
use crate::look::ToolbarBehavior;
use std::time::{Duration, Instant};

/// Top-edge hover band height, kept within the padding above a terminal's first row.
const EDGE: f32 = 8.0;
const HEIGHT: f32 = 48.0;
/// Hover reveal and hide delays so passing over the edge while leaving the window does not trigger it.
const REVEAL_AFTER: Duration = Duration::from_millis(80);
const HIDE_AFTER: Duration = Duration::from_millis(320);

/// Pointer vertical zone for floating toolbar hover tracking.
#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub enum Zone {
    Edge,
    Bar,
    #[default]
    Away,
}

impl Zone {
    pub fn of(y: Option<f32>) -> Self {
        match y {
            Some(y) if (0.0..EDGE).contains(&y) => Self::Edge,
            Some(y) if (0.0..HEIGHT).contains(&y) => Self::Bar,
            _ => Self::Away,
        }
    }
}

/// Ephemeral floating toolbar state (not persisted).
#[derive(Debug, Default)]
pub struct Reveal {
    hover: bool,
    pinned: bool,
    /// Keeps the floating bar visible after clicking it (for dropdown menus) until a click elsewhere or Escape.
    pub held: bool,
    zone: Zone,
    /// Set when a click cancels a pending reveal so the next pointer move rearms it.
    rearm: bool,
    deadline: Option<Instant>,
}

impl Reveal {
    /// Last pointer zone processed by the app, used to filter out redundant moves in the same zone.
    pub fn heard(&self) -> Option<Zone> {
        (!self.rearm).then_some(self.zone)
    }

    /// Update the pointer height (`None` when leaving the window) and return a newly armed timer deadline.
    pub fn pointer(&mut self, y: Option<f32>, now: Instant) -> Option<Instant> {
        self.zone = Zone::of(y);
        self.rearm = false;
        let inside = if self.hover { self.zone != Zone::Away } else { self.zone == Zone::Edge };
        if self.hover == inside {
            self.deadline = None;
            return None;
        }
        if self.deadline.is_some() {
            return None;
        }
        let at = now + if inside { REVEAL_AFTER } else { HIDE_AFTER };
        self.deadline = Some(at);
        Some(at)
    }

    /// Apply a pending reveal or hide transition once its delay elapses.
    pub fn poll(&mut self, now: Instant) -> bool {
        if self.deadline.is_none_or(|d| d > now) {
            return false;
        }
        self.deadline = None;
        self.hover = !self.hover;
        true
    }

    /// Handle a click anywhere in the window, cancelling a pending reveal and holding the bar if clicked.
    /// A button went down: it cancels a pending reveal, and on the floating bar holds it out for its menu.
    pub fn press(&mut self, floating: bool) {
        if !self.hover && self.deadline.take().is_some() {
            self.rearm = true;
        }
        self.held |= floating && self.zone != Zone::Away;
    }

    /// A button came up away from the bar: that lets it go, once the click has reached the menu item under it.
    pub fn release(&mut self) {
        if self.zone == Zone::Away {
            self.held = false;
        }
    }

    pub fn toggle(&mut self, behavior: ToolbarBehavior) {
        self.pinned = !self.pinned && behavior != ToolbarBehavior::Always;
        if !self.pinned {
            // Toggled off, the bar goes, even if a click on it held it or the pointer brought it out.
            (self.held, self.hover, self.deadline) = (false, false, None);
        }
    }
}

/// Whether the toolbar should float over the panes (`holding` is true while an attached menu is open).
pub fn floats(behavior: ToolbarBehavior, reveal: &Reveal, holding: bool) -> bool {
    match behavior {
        ToolbarBehavior::Always => false,
        ToolbarBehavior::OnHover => reveal.hover || reveal.pinned || reveal.held || holding,
        ToolbarBehavior::Hidden => reveal.pinned || reveal.held || holding,
    }
}

/// Whether Hidden's tab strip stands in for the title bar's row: not while an open sidebar lists
/// the tabs, since it would have only the sidebar toggle to show.
pub fn strip(behavior: ToolbarBehavior, tabs_in_sidebar: bool) -> bool {
    behavior == ToolbarBehavior::Hidden && !tabs_in_sidebar
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_top_edge_brings_it_out_after_a_rest_and_the_bar_keeps_it_until_a_moment_after_leaving() {
        let t0 = Instant::now();
        let ms = |n| t0 + Duration::from_millis(n);
        let mut r = Reveal::default();
        assert_eq!(r.pointer(Some(20.0), t0), None, "below the edge");
        assert_eq!(r.pointer(Some(3.0), t0), Some(ms(80)));
        assert_eq!(r.pointer(Some(5.0), ms(40)), None, "moving along the edge keeps the timer it started");
        assert!(!r.poll(ms(79)) && r.poll(ms(80)) && r.hover);
        assert_eq!(r.pointer(Some(40.0), ms(100)), None, "the bar it brought out keeps it");
        assert_eq!(r.pointer(Some(200.0), ms(200)), Some(ms(520)));
        assert_eq!(r.pointer(Some(10.0), ms(300)), None, "back on the bar in time");
        assert!(!r.poll(ms(600)) && r.hover);
        r.pointer(None, ms(700));
        assert!(r.poll(ms(1020)) && !r.hover, "leaving the window puts it away");
        assert_eq!(r.pointer(Some(2.0), ms(1100)), Some(ms(1180)));
        assert_eq!(r.pointer(Some(30.0), ms(1150)), None, "a pass over the edge shows nothing");
        assert!(!r.poll(ms(1200)) && !r.hover);
    }

    #[test]
    fn only_a_move_into_another_zone_is_worth_sending() {
        let t0 = Instant::now();
        let ms = |n| t0 + Duration::from_millis(n);
        assert_eq!([3.0, 20.0, 48.0, -1.0].map(|y| Zone::of(Some(y))), [Zone::Edge, Zone::Bar, Zone::Away, Zone::Away]);
        let mut r = Reveal::default();
        assert_eq!(r.heard(), Some(Zone::Away), "a move below the bar changes nothing");
        r.pointer(Some(3.0), t0);
        assert_eq!(r.heard(), Some(Zone::Edge));
        r.press(false);
        assert_eq!(r.heard(), None, "a press that cancelled the wait needs the next move");
        assert_eq!(r.pointer(Some(4.0), ms(100)), Some(ms(180)), "which arms it again");
        assert_eq!(r.heard(), Some(Zone::Edge));
    }

    #[test]
    fn a_press_on_the_bar_holds_it_and_reveal_toolbar_pins_it_where_it_has_no_row() {
        use ToolbarBehavior::{Always, Hidden, OnHover};
        let t0 = Instant::now();
        let mut r = Reveal::default();
        r.pointer(Some(2.0), t0);
        r.press(false);
        assert!(!r.poll(t0 + Duration::from_secs(1)), "a press before it showed cancels the wait");
        r.pointer(Some(20.0), t0);
        r.press(true);
        assert!(r.held && floats(OnHover, &r, false), "a menu opened on the bar keeps it");
        r.pointer(Some(300.0), t0);
        r.press(true);
        assert!(r.held, "a press in its menu keeps it for the click to land");
        r.release();
        assert!(!r.held && !floats(OnHover, &r, false), "a click elsewhere lets it go");
        assert!(!floats(Hidden, &r, false) && floats(Hidden, &r, true), "the session menu brings it out");
        r.toggle(Hidden);
        assert!(r.pinned && floats(Hidden, &r, false));
        r.pointer(Some(20.0), t0);
        r.press(true);
        r.toggle(Hidden);
        assert!(!r.pinned && !floats(Hidden, &r, false), "toggling it off puts it away even after a click on it");
        r.toggle(Always);
        assert!(!r.pinned && !floats(Always, &r, true), "a toolbar with its row has nothing to bring out");
    }

    #[test]
    fn only_hidden_keeps_its_tabs_in_a_strip_unless_the_sidebar_lists_them() {
        use ToolbarBehavior::{Always, Hidden, OnHover};
        assert!(strip(Hidden, false) && !strip(Hidden, true));
        assert!(!strip(Always, false) && !strip(OnHover, false), "a row of its own, or Rex's hover");
    }
}
