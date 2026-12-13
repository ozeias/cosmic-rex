//! Local copy mode types mapped to rex-rune's terminal copy mode (nothing is sent to the server).
use rex_rune::terminal::copy_mode as core;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopyMotion {
    Left,
    Down,
    Up,
    Right,
    WordForward,
    WordBackward,
    WordEnd,
    BigWordForward,
    BigWordBackward,
    BigWordEnd,
    LineStart,
    FirstNonBlank,
    LineEnd,
    HalfPageUp,
    HalfPageDown,
    PageUp,
    PageDown,
    Top,
    Bottom,
    /// 1-based line number from the top of scrollback.
    LineNumber(usize),
    ViewportTop,
    ViewportMiddle,
    ViewportBottom,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopyUnit {
    Char,
    Line,
    Block,
}

/// Copy mode operation on a pane (counts clamped to 1..=9999).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopyOp {
    Begin,
    End,
    Move(CopyMotion, u32),
    /// Start a selection, switch its unit, or clear it if already using the same unit.
    Select(CopyUnit),
    ClearSelection,
    SwapEnds,
    /// Scroll by lines (negative = up) while keeping the cursor on screen.
    Scroll(i32),
    ToMatch,
    Yank,
    YankLine(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CopyView {
    pub epoch: u64,
    pub cursor: (u16, u16),
    pub wide: bool,
    pub unit: Option<CopyUnit>,
}

/// Text yanked by copy mode, drained once per snapshot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Yank {
    pub block: String,
    pub epoch: u64,
    pub text: String,
}

impl From<CopyUnit> for core::CopyUnit {
    fn from(unit: CopyUnit) -> Self {
        match unit {
            CopyUnit::Char => Self::Char,
            CopyUnit::Line => Self::Line,
            CopyUnit::Block => Self::Block,
        }
    }
}

impl From<core::CopyUnit> for CopyUnit {
    fn from(unit: core::CopyUnit) -> Self {
        match unit {
            core::CopyUnit::Char => Self::Char,
            core::CopyUnit::Line => Self::Line,
            core::CopyUnit::Block => Self::Block,
        }
    }
}

fn motion(m: CopyMotion) -> core::CopyMotion {
    use core::CopyMotion as C;
    match m {
        CopyMotion::Left => C::Left,
        CopyMotion::Down => C::Down,
        CopyMotion::Up => C::Up,
        CopyMotion::Right => C::Right,
        CopyMotion::WordForward => C::WordForward,
        CopyMotion::WordBackward => C::WordBackward,
        CopyMotion::WordEnd => C::WordEnd,
        CopyMotion::BigWordForward => C::BigWordForward,
        CopyMotion::BigWordBackward => C::BigWordBackward,
        CopyMotion::BigWordEnd => C::BigWordEnd,
        CopyMotion::LineStart => C::LineStart,
        CopyMotion::FirstNonBlank => C::FirstNonBlank,
        CopyMotion::LineEnd => C::LineEnd,
        CopyMotion::HalfPageUp => C::HalfPageUp,
        CopyMotion::HalfPageDown => C::HalfPageDown,
        CopyMotion::PageUp => C::PageUp,
        CopyMotion::PageDown => C::PageDown,
        CopyMotion::Top => C::Top,
        CopyMotion::Bottom => C::Bottom,
        CopyMotion::LineNumber(n) => C::LineNumber(n.clamp(1, core::MAX_COUNT as usize)),
        CopyMotion::ViewportTop => C::ViewportTop,
        CopyMotion::ViewportMiddle => C::ViewportMiddle,
        CopyMotion::ViewportBottom => C::ViewportBottom,
    }
}

fn count(n: u32) -> u32 {
    n.clamp(1, core::MAX_COUNT)
}

pub(crate) fn input(generation: u64, epoch: u64, revision: u64, visible_rows: Option<u16>, op: CopyOp) -> core::CopyModeInput {
    use core::CopyModeOp as O;
    let op = match op {
        CopyOp::Begin => O::Begin,
        CopyOp::End => O::End,
        CopyOp::Move(m, n) => O::Move { motion: motion(m), count: count(n) },
        CopyOp::Select(unit) => O::Select(unit.into()),
        CopyOp::ClearSelection => O::ClearSelection,
        CopyOp::SwapEnds => O::SwapEnds,
        CopyOp::Scroll(lines) => O::Scroll(lines),
        CopyOp::ToMatch => O::ToMatch,
        CopyOp::Yank => O::Yank,
        CopyOp::YankLine(n) => O::YankLine { count: count(n) },
    };
    core::CopyModeInput { generation, epoch, revision, visible_rows: visible_rows.filter(|r| *r > 0), op }
}

pub(crate) fn view(v: core::CopyView) -> CopyView {
    CopyView { epoch: v.epoch, cursor: v.cursor, wide: v.wide, unit: v.unit.map(Into::into) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_and_line_numbers_stay_in_the_cores_range() {
        let op = |op| input(1, 2, 3, Some(0), op);
        assert_eq!(
            op(CopyOp::Move(CopyMotion::Down, 0)).op,
            core::CopyModeOp::Move { motion: core::CopyMotion::Down, count: 1 }
        );
        assert_eq!(op(CopyOp::YankLine(u32::MAX)).op, core::CopyModeOp::YankLine { count: core::MAX_COUNT });
        assert_eq!(
            op(CopyOp::Move(CopyMotion::LineNumber(0), 1)).op,
            core::CopyModeOp::Move { motion: core::CopyMotion::LineNumber(1), count: 1 }
        );
        let stamped = op(CopyOp::Begin);
        assert_eq!((stamped.generation, stamped.epoch, stamped.revision, stamped.visible_rows), (1, 2, 3, None));
    }
}
