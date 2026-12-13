//! Floating toolbar reveal state (adapted from rex-rune `app/toolbar_reveal.rs`, MIT).
//!
//! In `OnHover`, resting on the top edge floats the toolbar over the panes without resizing
//! terminals. `Hidden` only floats it when toggled with Reveal toolbar or while a menu is open.
use crate::look::ToolbarBehavior;
use std::time::{Duration, Instant};

/// Top-edge hover band height, kept within the padding above a terminal's first row.
pub const EDGE: f32 = 8.0;
pub const HEIGHT: f32 = 48.0;
/// Hover reveal and hide delays so passing over the edge while leaving the window does not trigger it.
const REVEAL_AFTER: Duration = Duration::from_millis(80);
const HIDE_AFTER: Duration = Duration::from_millis(320);

/// Ephemeral floating toolbar state (not persisted).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reveal {
    pub hover: bool,
    pub pinned: bool,
    /// Keeps the floating bar visible after clicking it (for dropdown menus) until a click elsewhere or Escape.
    pub held: bool,
    y: Option<f32>,
    deadline: Option<Instant>,
}

impl Reveal {
    /// Update pointer height (`None` when leaving the window) and return the next timer deadline, if any.
    pub fn pointer(&mut self, y: Option<f32>, now: Instant) -> Option<Instant> {
        self.y = y;
        let band = if self.hover { HEIGHT } else { EDGE };
        let inside = y.is_some_and(|y| (0.0..band).contains(&y));
        if self.hover == inside {
            self.deadline = None;
            return None;
        }
        let delay = if inside { REVEAL_AFTER } else { HIDE_AFTER };
        Some(*self.deadline.get_or_insert(now + delay))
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
    pub fn press(&mut self, floating: bool) {
        if !self.hover {
            self.deadline = None;
        }
        self.held = floating && self.y.is_some_and(|y| (0.0..HEIGHT).contains(&y));
    }

    pub fn toggle(&mut self, behavior: ToolbarBehavior) {
        self.pinned = !self.pinned && behavior != ToolbarBehavior::Always;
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
        assert_eq!(r.pointer(Some(5.0), ms(40)), Some(ms(80)), "moving along the edge keeps the time it came");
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
        assert!(!r.held && !floats(OnHover, &r, false), "a press elsewhere lets it go");
        assert!(!floats(Hidden, &r, false) && floats(Hidden, &r, true), "the session menu brings it out");
        r.toggle(Hidden);
        assert!(r.pinned && floats(Hidden, &r, false));
        r.toggle(Hidden);
        assert!(!r.pinned);
        r.toggle(Always);
        assert!(!r.pinned && !floats(Always, &r, true), "a toolbar with its row has nothing to bring out");
    }
}
