//! Vector sprites for box drawing (U+2500..U+257F), block elements (U+2580..U+259F),
//! Braille (U+2800..U+28FF), Powerline (U+E0B0..U+E0BF), and kitty branch drawing (U+F5D0..U+F60D).
//!
//! Drawn in whole device pixels from the cell's top-left corner so edges meet seamlessly across
//! cells regardless of font or line height. Box drawing, blocks, and Powerline are adapted from
//! rex-rune's `app/sprites.rs` (MIT), with Braille and branch drawing following Ghostty.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weight {
    None,
    Light,
    Heavy,
    Double,
}

/// U+2500–U+257F as Ghostty draws them: the line from each edge to the centre as
/// `up right down left` (`.` none, `l` light, `h` heavy, `d` double). `....` marks the dashed
/// lines, rounded corners and diagonals, which `Sprite::of` names itself.
const BOX_LINES: &str = "\
.l.l .h.h l.l. h.h. .... .... .... .... .... .... .... .... .ll. .hl. .lh. .hh. \
..ll ..lh ..hl ..hh ll.. lh.. hl.. hh.. l..l l..h h..l h..h lll. lhl. hll. llh. \
hlh. hhl. lhh. hhh. l.ll l.lh h.ll l.hl h.hl h.lh l.hh h.hh .lll .llh .hll .hlh \
.lhl .lhh .hhl .hhh ll.l ll.h lh.l lh.h hl.l hl.h hh.l hh.h llll lllh lhll lhlh \
hlll llhl hlhl hllh hhll llhh lhhl hhlh lhhh hlhh hhhl hhhh .... .... .... .... \
.d.d d.d. .dl. .ld. .dd. ..ld ..dl ..dd ld.. dl.. dd.. l..d d..l d..d ldl. dld. \
ddd. l.ld d.dl d.dd .dld .ldl .ddd ld.d dl.l dd.d ldld dldl dddd .... .... .... \
.... .... .... .... ...l l... .l.. ..l. ...h h... .h.. ..h. .h.l l.h. .l.h h.l. ";

/// Max gap between dashes: 4 px (at least one light line), one light line, or one heavy line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DashGap {
    Four,
    Light,
    Heavy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Up,
    Right,
    Down,
    Left,
}

const UP: u8 = 8;
const RIGHT: u8 = 4;
const DOWN: u8 = 2;
const LEFT: u8 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Branch {
    /// Edge bitmask for straight lines or node connections.
    lines: u8,
    /// Rounded corners joining two edges (e.g. `UP | LEFT` = ╯, `DOWN | RIGHT` = ╭).
    arcs: [u8; 2],
    fade: Option<Edge>,
    /// Commit node: `Some(true)` filled (merge), `Some(false)` hollow.
    node: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sprite {
    /// Box-drawing lines: `[up, right, down, left]`.
    Lines([Weight; 4]),
    Dashes {
        vertical: bool,
        heavy: bool,
        count: u8,
        gap: DashGap,
    },
    /// Rounded corner joining `dx` (`1` right, `-1` left) and `dy` (`1` down, `-1` up).
    Arc {
        dx: f32,
        dy: f32,
    },
    Diagonal {
        rising: bool,
        falling: bool,
    },
    Block(char),
    Braille(u8),
    /// Powerline separator (U+E0B0..U+E0BE, with diagonal dividers handled by `Diagonal`).
    Powerline(char),
    Branch(Branch),
}

/// Drawing primitive in device pixels relative to the cell's top-left corner.
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    /// Rectangle `[x0, y0, x1, y1]` with alpha multiplier.
    Rect([f32; 4], f32),
    /// Filled disc (`ring == 0`) or hollow ring of thickness `ring`.
    Circle { center: [f32; 2], radius: f32, ring: f32 },
    Fill(Vec<Seg>),
    Stroke { path: Vec<Seg>, width: f32, round: bool },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Seg {
    Move([f32; 2]),
    Line([f32; 2]),
    Cubic([f32; 2], [f32; 2], [f32; 2]),
    Close,
}

impl Sprite {
    pub fn of(glyph: char) -> Option<Self> {
        match glyph {
            '\u{2580}'..='\u{259f}' => return Some(Self::Block(glyph)),
            '\u{2800}'..='\u{28ff}' => return Some(Self::Braille((glyph as u32 - 0x2800) as u8)),
            '\u{e0b9}' | '\u{e0bf}' => return Some(Self::Diagonal { rising: false, falling: true }),
            '\u{e0bb}' | '\u{e0bd}' => return Some(Self::Diagonal { rising: true, falling: false }),
            '\u{e0b0}'..='\u{e0be}' => return Some(Self::Powerline(glyph)),
            '\u{f5d0}'..='\u{f60d}' => return Some(Self::Branch(branch(glyph as u32 - 0xf5d0))),
            _ => {}
        }
        let index = (glyph as u32).checked_sub(0x2500).filter(|&i| i < 0x80)? as usize;
        let dashes = |vertical, heavy, count, gap| Self::Dashes { vertical, heavy, count, gap };
        Some(match glyph {
            '┄' => dashes(false, false, 3, DashGap::Four),
            '┅' => dashes(false, true, 3, DashGap::Four),
            '┆' => dashes(true, false, 3, DashGap::Four),
            '┇' => dashes(true, true, 3, DashGap::Four),
            '┈' => dashes(false, false, 4, DashGap::Four),
            '┉' => dashes(false, true, 4, DashGap::Four),
            '┊' => dashes(true, false, 4, DashGap::Four),
            '┋' => dashes(true, true, 4, DashGap::Four),
            '╌' => dashes(false, false, 2, DashGap::Light),
            '╍' => dashes(false, true, 2, DashGap::Heavy),
            '╎' => dashes(true, false, 2, DashGap::Heavy),
            '╏' => dashes(true, true, 2, DashGap::Heavy),
            '╭' => Self::Arc { dx: 1., dy: 1. },
            '╮' => Self::Arc { dx: -1., dy: 1. },
            '╯' => Self::Arc { dx: -1., dy: -1. },
            '╰' => Self::Arc { dx: 1., dy: -1. },
            '╱' => Self::Diagonal { rising: true, falling: false },
            '╲' => Self::Diagonal { rising: false, falling: true },
            '╳' => Self::Diagonal { rising: true, falling: true },
            _ => {
                let weight = |b| match b {
                    b'l' => Weight::Light,
                    b'h' => Weight::Heavy,
                    b'd' => Weight::Double,
                    _ => Weight::None,
                };
                let code = &BOX_LINES.as_bytes()[index * 5..index * 5 + 4];
                Self::Lines([weight(code[0]), weight(code[1]), weight(code[2]), weight(code[3])])
            }
        })
    }

    /// Generate shapes for a `w` x `h` device-pixel cell with light-line thickness `light`.
    pub fn shapes(self, w: f32, h: f32, light: f32) -> Vec<Shape> {
        if w < 1. || h < 1. {
            return Vec::new();
        }
        let mut cell = Cell { w, h, light: light.round().max(1.), out: Vec::new() };
        match self {
            Self::Lines(lines) => cell.lines(lines),
            Self::Dashes { vertical, heavy, count, gap } => cell.dashes(vertical, heavy, count, gap),
            Self::Arc { dx, dy } => cell.arc(dx, dy),
            Self::Diagonal { rising, falling } => cell.diagonal(rising, falling),
            Self::Block(glyph) => cell.block(glyph),
            Self::Braille(dots) => cell.braille(dots),
            Self::Powerline(glyph) => cell.powerline(glyph),
            Self::Branch(b) => cell.branch(b),
        }
        cell.out
    }
}

/// Decode kitty branch-drawing character `U+F5D0 + i`.
fn branch(i: u32) -> Branch {
    const UD: u8 = UP | DOWN;
    const LR: u8 = LEFT | RIGHT;
    const TL: u8 = UP | LEFT;
    const TR: u8 = UP | RIGHT;
    const BL: u8 = DOWN | LEFT;
    const BR: u8 = DOWN | RIGHT;
    let plain = |lines, arcs| Branch { lines, arcs, fade: None, node: None };
    let fade = |edge| Branch { lines: 0, arcs: [0, 0], fade: Some(edge), node: None };
    match i {
        0 => plain(LR, [0, 0]),
        1 => plain(UD, [0, 0]),
        2 => fade(Edge::Right),
        3 => fade(Edge::Left),
        4 => fade(Edge::Down),
        5 => fade(Edge::Up),
        6 => plain(0, [BR, 0]),
        7 => plain(0, [BL, 0]),
        8 => plain(0, [TR, 0]),
        9 => plain(0, [TL, 0]),
        10 => plain(UD, [TR, 0]),
        11 => plain(UD, [BR, 0]),
        12 => plain(0, [TR, BR]),
        13 => plain(UD, [TL, 0]),
        14 => plain(UD, [BL, 0]),
        15 => plain(0, [TL, BL]),
        16 => plain(LR, [BL, 0]),
        17 => plain(LR, [BR, 0]),
        18 => plain(0, [BR, BL]),
        19 => plain(LR, [TL, 0]),
        20 => plain(LR, [TR, 0]),
        21 => plain(0, [TR, TL]),
        22 => plain(UD, [TL, TR]),
        23 => plain(UD, [BL, BR]),
        24 => plain(LR, [BL, TL]),
        25 => plain(LR, [TR, BR]),
        26 => plain(UD, [TL, BR]),
        27 => plain(UD, [TR, BL]),
        28 => plain(LR, [TL, BR]),
        29 => plain(LR, [TR, BL]),
        _ => {
            // Nodes come in pairs, filled then hollow, for each set of connections.
            const JOINS: [u8; 16] = [
                0, RIGHT, LEFT, LR, DOWN, UP, UD, BR, BL, TR, TL, UD | RIGHT, UD | LEFT, BL | RIGHT, TL | RIGHT, UD | LR,
            ];
            let n = (i - 30) as usize;
            Branch { lines: JOINS[(n / 2).min(15)], arcs: [0, 0], fade: None, node: Some(n.is_multiple_of(2)) }
        }
    }
}

struct Cell {
    w: f32,
    h: f32,
    light: f32,
    out: Vec<Shape>,
}

impl Cell {
    fn middle(extent: f32, thick: f32) -> f32 {
        ((extent - thick) / 2.).floor().max(0.)
    }

    fn fill(&mut self, [x0, y0, x1, y1]: [f32; 4], alpha: f32) {
        if x1 > x0 && y1 > y0 {
            self.out.push(Shape::Rect([x0, y0, x1, y1], alpha));
        }
    }

    fn rect(&mut self, x0: f32, y0: f32, x1: f32, y1: f32) {
        self.fill([x0, y0, x1, y1], 1.);
    }

    /// Ghostty's `linesChar`: each line runs from its edge to where it meets the others.
    fn lines(&mut self, [up, right, down, left]: [Weight; 4]) {
        use Weight::{Double, Heavy, Light, None};
        let (w, h, light) = (self.w, self.h, self.light);
        let heavy = 2. * light;
        let h_light_top = Self::middle(h, light);
        let h_light_bottom = h_light_top + light;
        let h_heavy_top = Self::middle(h, heavy);
        let h_heavy_bottom = h_heavy_top + heavy;
        let h_double_top = (h_light_top - light).max(0.);
        let h_double_bottom = h_light_bottom + light;
        let v_light_left = Self::middle(w, light);
        let v_light_right = v_light_left + light;
        let v_heavy_left = Self::middle(w, heavy);
        let v_heavy_right = v_heavy_left + heavy;
        let v_double_left = (v_light_left - light).max(0.);
        let v_double_right = v_light_right + light;

        let up_bottom = if left == Heavy || right == Heavy {
            h_heavy_bottom
        } else if left != right || down == up {
            if left == Double || right == Double { h_double_bottom } else { h_light_bottom }
        } else if left == None && right == None {
            h_light_bottom
        } else {
            h_light_top
        };
        let down_top = if left == Heavy || right == Heavy {
            h_heavy_top
        } else if left != right || up == down {
            if left == Double || right == Double { h_double_top } else { h_light_top }
        } else if left == None && right == None {
            h_light_top
        } else {
            h_light_bottom
        };
        let left_right = if up == Heavy || down == Heavy {
            v_heavy_right
        } else if up != down || left == right {
            if up == Double || down == Double { v_double_right } else { v_light_right }
        } else if up == None && down == None {
            v_light_right
        } else {
            v_light_left
        };
        let right_left = if up == Heavy || down == Heavy {
            v_heavy_left
        } else if up != down || right == left {
            if up == Double || down == Double { v_double_left } else { v_light_left }
        } else if up == None && down == None {
            v_light_left
        } else {
            v_light_right
        };

        match up {
            None => {}
            Light => self.rect(v_light_left, 0., v_light_right, up_bottom),
            Heavy => self.rect(v_heavy_left, 0., v_heavy_right, up_bottom),
            Double => {
                let left_bottom = if left == Double { h_light_top } else { up_bottom };
                let right_bottom = if right == Double { h_light_top } else { up_bottom };
                self.rect(v_double_left, 0., v_light_left, left_bottom);
                self.rect(v_light_right, 0., v_double_right, right_bottom);
            }
        }
        match right {
            None => {}
            Light => self.rect(right_left, h_light_top, w, h_light_bottom),
            Heavy => self.rect(right_left, h_heavy_top, w, h_heavy_bottom),
            Double => {
                let top_left = if up == Double { v_light_right } else { right_left };
                let bottom_left = if down == Double { v_light_right } else { right_left };
                self.rect(top_left, h_double_top, w, h_light_top);
                self.rect(bottom_left, h_light_bottom, w, h_double_bottom);
            }
        }
        match down {
            None => {}
            Light => self.rect(v_light_left, down_top, v_light_right, h),
            Heavy => self.rect(v_heavy_left, down_top, v_heavy_right, h),
            Double => {
                let left_top = if left == Double { h_light_bottom } else { down_top };
                let right_top = if right == Double { h_light_bottom } else { down_top };
                self.rect(v_double_left, left_top, v_light_left, h);
                self.rect(v_light_right, right_top, v_double_right, h);
            }
        }
        match left {
            None => {}
            Light => self.rect(0., h_light_top, left_right, h_light_bottom),
            Heavy => self.rect(0., h_heavy_top, left_right, h_heavy_bottom),
            Double => {
                let top_right = if up == Double { v_light_left } else { left_right };
                let bottom_right = if down == Double { v_light_left } else { left_right };
                self.rect(0., h_double_top, top_right, h_light_top);
                self.rect(0., h_light_bottom, bottom_right, h_double_bottom);
            }
        }
    }

    /// Ghostty's dashed lines: `count` dashes per cell that tile into an even line, with half
    /// gaps at both ends of a horizontal cell and a whole gap at the foot of a vertical one.
    fn dashes(&mut self, vertical: bool, heavy: bool, count: u8, gap: DashGap) {
        let light = self.light;
        let thick = if heavy { 2. * light } else { light };
        let desired = match gap {
            DashGap::Four => light.max(4.),
            DashGap::Light => light,
            DashGap::Heavy => 2. * light,
        };
        let n = f32::from(count);
        let (along, across) = if vertical { (self.h, self.w) } else { (self.w, self.h) };
        let side = Self::middle(across, thick);
        let span = along.floor();
        if span < 2. * n {
            if vertical {
                let x = Self::middle(self.w, light);
                self.rect(x, 0., x + light, self.h);
            } else {
                let y = Self::middle(self.h, light);
                self.rect(0., y, self.w, y + light);
            }
            return;
        }
        let gap = desired.min((span / (2. * n)).floor());
        let total = span - n * gap;
        let dash = (total / n).floor();
        let mut extra = total - dash * n;
        let mut at = if vertical { 0. } else { (gap / 2.).floor() };
        for _ in 0..count {
            let mut end = at + dash;
            // Leftover pixels lengthen dashes, which shows less than uneven gaps.
            if extra > 0. {
                extra -= 1.;
                end += 1.;
            }
            if vertical {
                self.rect(side, at, side + thick, end);
            } else {
                self.rect(at, side, end, side + thick);
            }
            at = end + gap;
        }
    }

    /// Ghostty's rounded corner: a curve from the middle of one edge to the middle of the other.
    /// Its straight ends are drawn again as whole-pixel lines over the curve, so they meet the
    /// neighbouring cells' lines exactly.
    fn arc(&mut self, dx: f32, dy: f32) {
        let (w, h, light) = (self.w, self.h, self.light);
        let left = Self::middle(w, light);
        let top = Self::middle(h, light);
        let (cx, cy) = (left + light / 2., top + light / 2.);
        let r = (w.min(h) / 2.)
            .min(if dx > 0. { w - cx } else { cx })
            .min(if dy > 0. { h - cy } else { cy });
        // How far the inner control points sit from the corner, as a share of `r`.
        let s = 0.25;
        let path = vec![
            Seg::Move([cx, cy + dy * r]),
            Seg::Cubic([cx, cy + dy * s * r], [cx + dx * s * r, cy], [cx + dx * r, cy]),
        ];
        self.out.push(Shape::Stroke { path, width: light, round: false });
        // Within a fifth of `r` of its ends the curve is less than 1% of `r` off straight.
        let (x, y) = ((cx + dx * 0.8 * r).round(), (cy + dy * 0.8 * r).round());
        if dy > 0. {
            self.rect(left, y, left + light, h);
        } else {
            self.rect(left, 0., left + light, y);
        }
        if dx > 0. {
            self.rect(x, top, w, top + light);
        } else {
            self.rect(0., top, x, top + light);
        }
    }

    /// Corner-to-corner lines that overshoot the cell slightly along their own slope, so
    /// diagonals in neighbouring cells join.
    fn diagonal(&mut self, rising: bool, falling: bool) {
        let (w, h) = (self.w, self.h);
        let (sx, sy) = ((w / h).min(1.) * 0.5, (h / w).min(1.) * 0.5);
        let mut line = |from: [f32; 2], to: [f32; 2]| {
            let path = vec![Seg::Move(from), Seg::Line(to)];
            self.out.push(Shape::Stroke { path, width: self.light, round: false });
        };
        if rising {
            line([w + sx, -sy], [-sx, h + sy]);
        }
        if falling {
            line([-sx, -sy], [w + sx, h + sy]);
        }
    }

    /// Block elements: fills with edges at eighths and halves of the cell, rounded to whole
    /// pixels, and the three shades as translucent fills.
    fn block(&mut self, glyph: char) {
        let (w, h) = (self.w, self.h);
        let x = |share: f32| (w * share).round();
        let y = |share: f32| (h * share).round();
        // Lower and left blocks count eighths up from U+2580 and down to U+2590.
        let eighths = |from: u32, to: u32| (to - from) as f32 / 8.;
        match glyph {
            '▀' => self.rect(0., 0., w, y(0.5)),
            '▁'..='▇' => self.rect(0., y(1. - eighths(0x2580, glyph as u32)), w, h),
            '█' => self.rect(0., 0., w, h),
            '▉'..='▏' => self.rect(0., 0., x(eighths(glyph as u32, 0x2590)), h),
            '▐' => self.rect(x(0.5), 0., w, h),
            '░' => self.fill([0., 0., w, h], 0.25),
            '▒' => self.fill([0., 0., w, h], 0.5),
            '▓' => self.fill([0., 0., w, h], 0.75),
            '▔' => self.rect(0., 0., w, y(1. / 8.)),
            '▕' => self.rect(x(7. / 8.), 0., w, h),
            quadrant => {
                // Upper left, upper right, lower left and lower right.
                let bits = match quadrant {
                    '▖' => 0b0100,
                    '▗' => 0b1000,
                    '▘' => 0b0001,
                    '▙' => 0b1101,
                    '▚' => 0b1001,
                    '▛' => 0b0111,
                    '▜' => 0b1011,
                    '▝' => 0b0010,
                    '▞' => 0b0110,
                    '▟' => 0b1110,
                    _ => 0,
                };
                let (mx, my) = (x(0.5), y(0.5));
                let quarters = [[0., 0., mx, my], [mx, 0., w, my], [0., my, mx, h], [mx, my, w, h]];
                for (bit, edges) in quarters.into_iter().enumerate() {
                    if bits & (1 << bit) != 0 {
                        self.fill(edges, 1.);
                    }
                }
            }
        }
    }

    /// Braille as square dots on a two-by-four grid, each centred in its share of the cell, so
    /// graphs drawn across many cells keep an even spacing.
    fn braille(&mut self, dots: u8) {
        let (w, h) = (self.w, self.h);
        let size = (w / 4.).min(h / 8.).floor().max(1.);
        // Dots 1-3 run down the left column, 4-6 down the right, and 7-8 at the bottom.
        const PLACES: [(u8, u8); 8] = [(0, 0), (0, 1), (0, 2), (1, 0), (1, 1), (1, 2), (0, 3), (1, 3)];
        for (bit, (col, row)) in PLACES.into_iter().enumerate() {
            if dots & (1 << bit) == 0 {
                continue;
            }
            let x = (f32::from(col) * w / 2. + (w / 2. - size) / 2.).floor();
            let y = (f32::from(row) * h / 4. + (h / 4. - size) / 2.).floor();
            self.rect(x, y, x + size, y + size);
        }
    }

    /// Ghostty's Powerline separators: solid triangles, thin chevrons and rounded half-pills
    /// to the cell's exact pixel edges, so neighbouring backgrounds meet them flush.
    fn powerline(&mut self, glyph: char) {
        // Quarter-circle cubic Bézier handle factor: 4/3 * (sqrt(2) - 1).
        const ARC_K: f32 = 0.552_284_8;
        let (w, h, light) = (self.w, self.h, self.light);
        let half = light / 2.;
        let mirror = |p: [f32; 2], left: bool| if left { [w - p[0], p[1]] } else { p };
        let half_pill = |top: f32, bot: f32, r: f32, left: bool| {
            let k = r * ARC_K;
            let mut path = vec![
                Seg::Move(mirror([0., top], left)),
                Seg::Cubic(mirror([k, top], left), mirror([r, top + r - k], left), mirror([r, top + r], left)),
            ];
            if bot - top - 2. * r > 1e-3 {
                path.push(Seg::Line(mirror([r, bot - r], left)));
            }
            path.push(Seg::Cubic(mirror([r, bot - r + k], left), mirror([k, bot], left), mirror([0., bot], left)));
            path
        };
        match glyph {
            '\u{e0b0}' | '\u{e0b2}' | '\u{e0b8}' | '\u{e0ba}' | '\u{e0bc}' | '\u{e0be}' => {
                let [a, b, c] = match glyph {
                    '\u{e0b0}' => [[0., 0.], [w, h / 2.], [0., h]],
                    '\u{e0b2}' => [[w, 0.], [0., h / 2.], [w, h]],
                    '\u{e0b8}' => [[0., 0.], [w, h], [0., h]],
                    '\u{e0ba}' => [[w, 0.], [w, h], [0., h]],
                    '\u{e0bc}' => [[0., 0.], [w, 0.], [0., h]],
                    _ => [[0., 0.], [w, 0.], [w, h]],
                };
                self.out.push(Shape::Fill(vec![Seg::Move(a), Seg::Line(b), Seg::Line(c), Seg::Close]));
            }
            '\u{e0b1}' | '\u{e0b3}' => {
                // Round ends, kept half a line inside the cell so they never reach the next row.
                let left = glyph == '\u{e0b3}';
                let path = vec![
                    Seg::Move(mirror([0., half], left)),
                    Seg::Line(mirror([(w - half).max(0.), h / 2.], left)),
                    Seg::Line(mirror([0., h - half], left)),
                ];
                self.out.push(Shape::Stroke { path, width: light, round: true });
            }
            '\u{e0b4}' | '\u{e0b6}' => {
                let mut path = half_pill(0., h, w.min(h / 2.), glyph == '\u{e0b6}');
                path.push(Seg::Close);
                self.out.push(Shape::Fill(path));
            }
            '\u{e0b5}' | '\u{e0b7}' => {
                let top = half.min(h / 2.);
                let bot = h - top;
                let r = (w - half).min((bot - top) / 2.).max(0.);
                let path = half_pill(top, bot, r, glyph == '\u{e0b7}');
                self.out.push(Shape::Stroke { path, width: light, round: false });
            }
            _ => {}
        }
    }

    /// Ghostty's branch drawing: light lines and corners as in box drawing, lines that fade out
    /// one pixel at a time, and nodes as circles on the lines' crossing, as wide as the cell
    /// allows, with the lines that join them stopping at their edge.
    fn branch(&mut self, b: Branch) {
        let on = |bit: u8| if b.lines & bit != 0 { Weight::Light } else { Weight::None };
        let (w, h, light) = (self.w, self.h, self.light);
        let (left, top) = (Self::middle(w, light), Self::middle(h, light));
        if let Some(filled) = b.node {
            let (cx, cy) = (left + light / 2., top + light / 2.);
            let r = cx.min(w - cx).min(cy).min(h - cy);
            // The lines run under the circle's edge, so no seam shows between them.
            let reach = light / 2.;
            if b.lines & UP != 0 {
                self.rect(left, 0., left + light, (cy - r + reach).round());
            }
            if b.lines & DOWN != 0 {
                self.rect(left, (cy + r - reach).round(), left + light, h);
            }
            if b.lines & LEFT != 0 {
                self.rect(0., top, (cx - r + reach).round(), top + light);
            }
            if b.lines & RIGHT != 0 {
                self.rect((cx + r - reach).round(), top, w, top + light);
            }
            let ring = if filled { 0. } else { light };
            self.out.push(Shape::Circle { center: [cx, cy], radius: r, ring });
            return;
        }
        if b.lines != 0 {
            self.lines([on(UP), on(RIGHT), on(DOWN), on(LEFT)]);
        }
        for corner in b.arcs.into_iter().filter(|&c| c != 0) {
            let dx = if corner & RIGHT != 0 { 1. } else { -1. };
            let dy = if corner & DOWN != 0 { 1. } else { -1. };
            self.arc(dx, dy);
        }
        if let Some(edge) = b.fade {
            let vertical = matches!(edge, Edge::Up | Edge::Down);
            let steps = (if vertical { h } else { w }) as usize;
            for i in 0..steps {
                let t = i as f32 / steps as f32;
                // Solid at the far edge from the one it fades toward.
                let alpha = if matches!(edge, Edge::Down | Edge::Right) { 1. - t } else { t };
                let at = i as f32;
                if alpha <= 0. {
                    continue;
                }
                if vertical {
                    self.fill([left, at, left + light, at + 1.], alpha);
                } else {
                    self.fill([at, top, at + 1., top + light], alpha);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: f32 = 13.;
    const H: f32 = 29.;

    fn rects(c: char, light: f32) -> Vec<[f32; 4]> {
        (Sprite::of(c).unwrap().shapes(W, H, light).into_iter())
            .filter_map(|s| match s {
                Shape::Rect(e, 1.) => Some(e),
                _ => None,
            })
            .collect()
    }

    /// The pixel columns or rows a line covers where it crosses the edge at `edge`.
    fn crossing(c: char, edge: Edge, light: f32) -> Option<(f32, f32)> {
        let (w, h) = (W, H);
        rects(c, light).into_iter().find_map(|[x0, y0, x1, y1]| match edge {
            Edge::Up if y0 == 0. => Some((x0, x1)),
            Edge::Down if y1 == h => Some((x0, x1)),
            Edge::Left if x0 == 0. => Some((y0, y1)),
            Edge::Right if x1 == w => Some((y0, y1)),
            _ => None,
        })
    }

    #[test]
    fn box_lines_meet_their_neighbours_on_the_same_whole_pixels() {
        for light in [1., 2., 3.] {
            let vertical = crossing('│', Edge::Down, light).unwrap();
            assert_eq!(vertical.1 - vertical.0, light, "light lines are `light` pixels wide");
            assert_eq!(vertical.0.fract(), 0.0);
            // A line leaving one cell is the line the cell below or beside picks up.
            for (from, to) in [('┌', '│'), ('┬', '└'), ('╭', '│'), ('├', '╰'), ('╮', '┘')] {
                assert_eq!(crossing(from, Edge::Down, light), crossing(to, Edge::Up, light), "{from} over {to}");
            }
            for (from, to) in [('─', '┐'), ('╰', '─'), ('┴', '╯'), ('\u{f5d0}', '\u{f5f4}')] {
                assert_eq!(crossing(from, Edge::Right, light), crossing(to, Edge::Left, light), "{from} then {to}");
            }
            let heavy = crossing('┃', Edge::Up, light).unwrap();
            assert_eq!(heavy.1 - heavy.0, 2. * light);
        }
        assert_eq!(crossing('│', Edge::Up, 1.), crossing('\u{f5d1}', Edge::Up, 1.), "branch lines are box lines");
    }

    #[test]
    fn corners_are_curves_whose_straight_ends_reach_the_edges() {
        let shapes = Sprite::of('╭').unwrap().shapes(W, H, 2.);
        assert!(shapes.iter().any(|s| matches!(s, Shape::Stroke { round: false, .. })));
        assert!(crossing('╭', Edge::Down, 2.).is_some() && crossing('╭', Edge::Right, 2.).is_some());
        assert!(crossing('╭', Edge::Up, 2.).is_none() && crossing('╭', Edge::Left, 2.).is_none());
    }

    #[test]
    fn blocks_fill_their_share_of_the_cell() {
        assert_eq!(rects('█', 1.), [[0., 0., W, H]]);
        assert_eq!(rects('▀', 1.), [[0., 0., W, (H / 2.).round()]]);
        assert_eq!(rects('▐', 1.), [[(W / 2.).round(), 0., W, H]]);
        assert_eq!(rects('▁', 1.), [[0., (H * 7. / 8.).round(), W, H]]);
        assert_eq!(rects('▚', 1.).len(), 2);
        let shade = Sprite::of('▒').unwrap().shapes(W, H, 1.);
        assert_eq!(shade, [Shape::Rect([0., 0., W, H], 0.5)]);
    }

    #[test]
    fn braille_dots_sit_on_an_even_two_by_four_grid() {
        assert!(Sprite::of('\u{2800}').unwrap().shapes(W, H, 1.).is_empty(), "the blank pattern");
        let all = rects('\u{28ff}', 1.);
        assert_eq!(all.len(), 8);
        let mut xs: Vec<f32> = all.iter().map(|r| r[0]).collect();
        let mut ys: Vec<f32> = all.iter().map(|r| r[1]).collect();
        xs.sort_by(f32::total_cmp);
        xs.dedup();
        ys.sort_by(f32::total_cmp);
        ys.dedup();
        assert_eq!((xs.len(), ys.len()), (2, 4));
        assert!(all.iter().all(|r| r[2] - r[0] == r[3] - r[1] && r[2] <= W && r[3] <= H), "square dots inside the cell");
        // Dot 1 top left, dot 4 top right, dot 7 bottom left.
        let one = rects('\u{2801}', 1.)[0];
        let four = rects('\u{2808}', 1.)[0];
        let seven = rects('\u{2840}', 1.)[0];
        assert!(one[0] < four[0] && one[1] == four[1]);
        assert!(seven[0] == one[0] && seven[1] > one[1]);
    }

    #[test]
    fn lazygit_commits_are_circles_on_a_line_that_runs_through_every_row() {
        let commit = Sprite::of('\u{f5fb}').unwrap().shapes(W, H, 2.);
        let circle = commit.iter().find_map(|s| match s {
            Shape::Circle { center, radius, ring } => Some((*center, *radius, *ring)),
            _ => None,
        });
        let (center, radius, ring) = circle.expect("a circle");
        assert_eq!(ring, 2., "hollow, as lazygit's commits are");
        assert_eq!(radius, center[0].min(W - center[0]), "as wide as the cell allows");
        // The line joining it to the commits above and below meets the plain vertical line.
        assert_eq!(crossing('\u{f5fb}', Edge::Up, 2.), crossing('\u{f5d1}', Edge::Down, 2.));
        assert_eq!(crossing('\u{f5fb}', Edge::Down, 2.), crossing('\u{f5d1}', Edge::Up, 2.));
        let merge = Sprite::of('\u{f5fa}').unwrap().shapes(W, H, 2.);
        assert!(merge.iter().any(|s| matches!(s, Shape::Circle { ring, .. } if *ring == 0.)), "merges are filled");
        assert!(crossing('\u{f5ee}', Edge::Up, 2.).is_none(), "a lone node joins nothing");
        assert!(crossing('\u{f60d}', Edge::Left, 2.).is_some() && crossing('\u{f60d}', Edge::Right, 2.).is_some());
    }

    #[test]
    fn branch_corners_and_fades_read_as_kitty_defines_them() {
        assert_eq!(Sprite::of('\u{f5d6}'), Some(Sprite::Branch(branch(6))));
        // ╭ on a horizontal line: the line goes right through, the corner turns down.
        let shapes = Sprite::of('\u{f5e1}').unwrap().shapes(W, H, 1.);
        assert_eq!(shapes.iter().filter(|s| matches!(s, Shape::Stroke { .. })).count(), 1);
        assert!(crossing('\u{f5e1}', Edge::Left, 1.).is_some() && crossing('\u{f5e1}', Edge::Down, 1.).is_some());
        assert!(crossing('\u{f5e1}', Edge::Up, 1.).is_none());
        // Fading toward the bottom: solid at the top, gone by the bottom.
        let fade = Sprite::of('\u{f5d4}').unwrap().shapes(W, H, 1.);
        assert_eq!(fade.len(), H as usize);
        let alpha = |s: &Shape| match s {
            Shape::Rect(_, a) => *a,
            _ => -1.,
        };
        assert_eq!(alpha(&fade[0]), 1.);
        assert!(alpha(fade.last().unwrap()) < 0.05);
        let up = Sprite::of('\u{f5d5}').unwrap().shapes(W, H, 1.);
        assert!(alpha(&up[0]) < 0.05 && alpha(up.last().unwrap()) > 0.95);
    }

    #[test]
    fn only_drawn_ranges_are_sprites() {
        for c in ['a', '─', '▌', '⣿', '\u{e0b0}', '\u{f5d0}', '\u{f60d}', '\u{f07c}', '\u{f60e}'] {
            let drawn = !matches!(c, 'a' | '\u{f07c}' | '\u{f60e}');
            assert_eq!(Sprite::of(c).is_some(), drawn, "{c:?}");
        }
        assert!(Sprite::of('\u{e0b0}').unwrap().shapes(W, H, 1.).iter().all(|s| matches!(s, Shape::Fill(_))));
        assert!(Sprite::of('─').unwrap().shapes(0., H, 1.).is_empty(), "no room, nothing drawn");
    }
}
