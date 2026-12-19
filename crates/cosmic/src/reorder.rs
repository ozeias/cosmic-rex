//! A column whose rows can be dragged into a new order.
//!
//! The rows stay ordinary buttons: a press that never travels is their click. Once it travels, it
//! is a drag: a bar shows where the row would land, and letting go there reports the move, never
//! the click. Escape, or letting go outside the column, puts nothing anywhere.
use cosmic::{
    Element, Renderer, Theme,
    iced::{
        Background, Border, Event, Length, Point, Rectangle, Size, Vector,
        advanced::{
            Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer,
            widget::{Operation, Tree, tree},
        },
        keyboard,
    },
    widget,
};

/// How far a press travels before it is a drag rather than a click.
const THRESHOLD: f32 = 6.0;
const SPACING: u16 = 2;

type OnMove<'a, M> = Box<dyn Fn(usize, usize) -> Option<M> + 'a>;

pub struct Reorder<'a, M> {
    content: Element<'a, M>,
    on_move: Option<OnMove<'a, M>>,
    by_first: bool,
}

/// `rows` in a column. A row dropped at a slot sends `on_move(row, slot)`, if it gives a message:
/// slot 0 is the top, `rows.len()` the end. Without `on_move` nothing drags.
pub fn reorder<'a, M: 'a>(
    rows: Vec<Element<'a, M>>,
    on_move: Option<impl Fn(usize, usize) -> Option<M> + 'a>,
) -> Reorder<'a, M> {
    Reorder {
        content: widget::column::with_children(rows).spacing(SPACING).into(),
        on_move: on_move.map(|f| Box::new(f) as OnMove<'a, M>),
        by_first: false,
    }
}

impl<M> Reorder<'_, M> {
    /// Rows drag only by their first part, such as a session's label above its tabs, so a press
    /// on the rest is left to it.
    pub fn by_first(mut self) -> Self {
        self.by_first = true;
        self
    }
}

#[derive(Default)]
struct State {
    /// The row a left press landed on, where, and how many rows there were.
    press: Option<(usize, Point, usize)>,
    dragging: bool,
    /// A drag was called off: its release clicks nothing either.
    cancelled: bool,
}

impl State {
    fn cancel(&mut self) {
        self.cancelled |= self.dragging;
        (self.press, self.dragging) = (None, false);
    }
}

/// Where a press picks up each row: anywhere on it, or with `first`, on its first part.
fn grips<'b>(layout: Layout<'b>, first: bool) -> impl Iterator<Item = Rectangle> + 'b {
    let grip = move |r: Layout<'_>| r.children().next().filter(|_| first).map_or(r.bounds(), |h| h.bounds());
    layout.children().next().into_iter().flat_map(|c| c.children()).map(grip)
}

/// The slot under `y`: the number of rows whose middle is above it.
fn slot(layout: Layout<'_>, y: f32) -> usize {
    grips(layout, false).filter(|r| r.center_y() < y).count()
}

/// Letting go here moves the row: over the column, or just above or below it.
fn droppable(layout: Layout<'_>, cursor: mouse::Cursor) -> Option<Point> {
    let b = layout.bounds();
    let reach = Rectangle { y: b.y - 12.0, height: b.height + 24.0, ..b };
    cursor.position().filter(|p| reach.contains(*p))
}

impl<M> Widget<M, Theme, Renderer> for Reorder<'_, M> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }
    fn diff(&mut self, tree: &mut Tree) {
        // Rows that may no longer move call a drag off at once, not at the next event, so its
        // cursor and drop line go with this view.
        if self.on_move.is_none() {
            tree.state.downcast_mut::<State>().cancel();
        }
        tree.diff_children(std::slice::from_mut(&mut self.content));
    }
    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }
    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let child = self.content.as_widget_mut().layout(&mut tree.children[0], renderer, limits);
        layout::Node::with_children(child.size(), vec![child])
    }
    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let child = layout.children().next().expect("column");
        self.content.as_widget_mut().operate(&mut tree.children[0], child, renderer, operation);
    }
    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, M>,
        viewport: &Rectangle,
    ) {
        let mut cursor = cursor;
        let state = tree.state.downcast_mut::<State>();
        let rows = grips(layout, false).count();
        // A new press: a called-off drag whose release never came (let go outside the window)
        // must not eat this one's.
        if matches!(event, Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))) {
            state.cancelled = false;
        }
        // Rows that came or went under a press (a session closed), or rows that may no longer
        // move, call it off: the row it would move may not be the one picked up.
        if self.on_move.is_none() || state.press.is_some_and(|(.., n)| n != rows) {
            if state.dragging {
                shell.request_redraw();
            }
            state.cancel();
        }
        if let Some(on_move) = &self.on_move {
            match event {
                Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                    state.dragging = false;
                    state.press = cursor
                        .position()
                        .and_then(|p| grips(layout, self.by_first).position(|r| r.contains(p)).map(|i| (i, p, rows)));
                }
                Event::Mouse(mouse::Event::CursorMoved { position }) => {
                    if let Some((_, start, _)) = state.press
                        && !state.dragging
                        && start.distance(*position) > THRESHOLD
                    {
                        state.dragging = true;
                    }
                    if state.dragging {
                        shell.request_redraw();
                    }
                }
                Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                    let press = state.press.take();
                    if std::mem::take(&mut state.dragging) {
                        if let Some((row, ..)) = press
                            && let Some(p) = droppable(layout, cursor)
                            && let Some(moved) = on_move(row, slot(layout, p.y))
                        {
                            shell.publish(moved);
                        }
                        // The row sees its press end away from it, so it does not click.
                        cursor = mouse::Cursor::Unavailable;
                        shell.request_redraw();
                    }
                }
                Event::Keyboard(keyboard::Event::KeyPressed {
                    key: keyboard::Key::Named(keyboard::key::Named::Escape),
                    ..
                }) if state.dragging => {
                    state.cancel();
                    shell.request_redraw();
                    shell.capture_event();
                    return;
                }
                _ => {}
            }
            if state.dragging && !matches!(event, Event::Mouse(mouse::Event::ButtonReleased(_))) {
                // Rows under a drag don't light up as if pointed at.
                cursor = mouse::Cursor::Unavailable;
            }
        }
        // The row a called-off drag started on still holds its press: its release is no click.
        if matches!(event, Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))) && std::mem::take(&mut state.cancelled) {
            cursor = mouse::Cursor::Unavailable;
        }
        let child = layout.children().next().expect("column");
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            child,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
    }
    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        if tree.state.downcast_ref::<State>().dragging {
            return mouse::Interaction::Grabbing;
        }
        let child = layout.children().next().expect("column");
        self.content.as_widget().mouse_interaction(&tree.children[0], child, cursor, viewport, renderer)
    }
    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let child = layout.children().next().expect("column");
        self.content.as_widget().draw(&tree.children[0], renderer, theme, style, child, cursor, viewport);
        let state = tree.state.downcast_ref::<State>();
        let (true, Some(p)) = (state.dragging, droppable(layout, cursor)) else { return };
        let bounds: Vec<Rectangle> = grips(layout, false).collect();
        let slot = slot(layout, p.y);
        let gap = f32::from(SPACING) / 2.0;
        let y = match bounds.get(slot) {
            Some(r) => r.y - gap,
            None => bounds.last().map_or(layout.bounds().y, |r| r.y + r.height + gap),
        };
        let b = layout.bounds();
        let c = theme.cosmic();
        <Renderer as renderer::Renderer>::fill_quad(
            renderer,
            renderer::Quad {
                bounds: Rectangle { x: b.x + 4.0, y: y - 1.0, width: b.width - 8.0, height: 2.0 },
                border: Border { radius: 1.0.into(), ..Default::default() },
                ..Default::default()
            },
            Background::Color(c.accent_color().into()),
        );
    }
    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, M, Theme, Renderer>> {
        let child = layout.children().next().expect("column");
        self.content.as_widget_mut().overlay(&mut tree.children[0], child, renderer, viewport, translation)
    }
}

impl<'a, M: 'a> From<Reorder<'a, M>> for Element<'a, M> {
    fn from(r: Reorder<'a, M>) -> Self {
        Element::new(r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(y: f32, height: f32, children: Vec<layout::Node>) -> layout::Node {
        layout::Node::with_children(Size::new(100.0, height), children).move_to(Point::new(0.0, y))
    }

    #[test]
    fn rows_drag_by_their_first_part_only_when_asked() {
        let session = node(0.0, 60.0, vec![node(0.0, 20.0, vec![]), node(20.0, 40.0, vec![])]);
        let other = node(62.0, 20.0, vec![node(0.0, 20.0, vec![])]);
        let root = node(0.0, 82.0, vec![node(0.0, 82.0, vec![session, other])]);
        let spans = |first| grips(Layout::new(&root), first).map(|r| (r.y, r.height)).collect::<Vec<_>>();
        assert_eq!(spans(false), [(0.0, 60.0), (62.0, 20.0)], "anywhere on a row");
        assert_eq!(spans(true), [(0.0, 20.0), (62.0, 20.0)], "by its label, leaving its tabs to their own presses");
    }

    #[test]
    fn a_called_off_drag_clicks_nothing_when_let_go_and_a_press_that_never_travelled_still_does() {
        let mut drag = State { press: Some((1, Point::ORIGIN, 3)), dragging: true, cancelled: false };
        drag.cancel();
        assert!(drag.cancelled && drag.press.is_none() && !drag.dragging);
        let mut press = State { press: Some((1, Point::ORIGIN, 3)), ..State::default() };
        press.cancel();
        assert!(!press.cancelled && press.press.is_none());
    }
}
