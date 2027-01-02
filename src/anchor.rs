//! What opens next to an element: where it stands, and the overlay that holds
//! it above the page.

use std::time::Instant;

use iced::advanced::widget::operation::{Focusable, Outcome, focusable};
use iced::advanced::widget::{Id, Operation, Tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer};
use iced::{Alignment, Event, Point, Rectangle, Size, Vector, keyboard, touch};

use crate::capture::Offscreen;
use crate::layer::{self, Layer, Look};

/// Least room kept between the block and the edges of the window.
const MARGIN: f32 = 8.0;
/// Under this room on both sides, the block goes over its anchor.
const LEAST: f32 = 48.0;
/// How far the block slides away from its anchor as it comes.
const SLIDE: f32 = 8.0;

/// Where a block comes from, and goes, apart from its slide.
pub(crate) const AWAY: Look = Look {
    opacity: 0.0,
    scale: 0.96,
    ..Look::PLAIN
};

/// The side of the anchor a block opens on. It takes the other one when there
/// is more room there, and this one is too small.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Side {
    Top,
    #[default]
    Bottom,
    Left,
    Right,
}

impl Side {
    fn opposite(self) -> Self {
        match self {
            Self::Top => Self::Bottom,
            Self::Bottom => Self::Top,
            Self::Left => Self::Right,
            Self::Right => Self::Left,
        }
    }

    fn vertical(self) -> bool {
        matches!(self, Self::Top | Self::Bottom)
    }

    /// From the block towards its anchor.
    fn back(self) -> Vector {
        match self {
            Self::Top => Vector::new(0.0, 1.0),
            Self::Bottom => Vector::new(0.0, -1.0),
            Self::Left => Vector::new(1.0, 0.0),
            Self::Right => Vector::new(-1.0, 0.0),
        }
    }
}

/// Where a block stands next to its anchor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Place {
    pub side: Side,
    /// Along the side.
    pub align: Alignment,
    pub gap: f32,
    /// At least as wide as the anchor.
    pub wide: bool,
}

impl Place {
    /// Room for the block on a side of the anchor.
    fn room(&self, side: Side, anchor: Rectangle, window: Size) -> f32 {
        let free = match side {
            Side::Top => anchor.y,
            Side::Bottom => window.height - anchor.y - anchor.height,
            Side::Left => anchor.x,
            Side::Right => window.width - anchor.x - anchor.width,
        };
        free - self.gap - MARGIN
    }

    fn limits(&self, anchor: Rectangle, window: Size) -> layout::Limits {
        let mut most = Size::new(
            (window.width - 2.0 * MARGIN).max(0.0),
            (window.height - 2.0 * MARGIN).max(0.0),
        );
        let room = self.room(self.side, anchor, window).max(self.room(
            self.side.opposite(),
            anchor,
            window,
        ));
        if room >= LEAST {
            let along = if self.side.vertical() {
                &mut most.height
            } else {
                &mut most.width
            };
            *along = along.min(room);
        }
        let least = if self.wide {
            anchor.width.min(most.width)
        } else {
            0.0
        };
        layout::Limits::new(Size::new(least, 0.0), most)
    }

    /// The side a block of this size takes, and its corner.
    fn of(&self, size: Size, anchor: Rectangle, window: Size) -> (Side, Point) {
        let needed = if self.side.vertical() {
            size.height
        } else {
            size.width
        };
        let other = self.side.opposite();
        let here = self.room(self.side, anchor, window);
        let side = if needed > here && self.room(other, anchor, window) > here {
            other
        } else {
            self.side
        };
        let along = |start: f32, anchor: f32, block: f32| match self.align {
            Alignment::Start => start,
            Alignment::Center => start + (anchor - block) / 2.0,
            Alignment::End => start + anchor - block,
        };
        let (x, y) = match side {
            Side::Top => (
                along(anchor.x, anchor.width, size.width),
                anchor.y - self.gap - size.height,
            ),
            Side::Bottom => (
                along(anchor.x, anchor.width, size.width),
                anchor.y + anchor.height + self.gap,
            ),
            Side::Left => (
                anchor.x - self.gap - size.width,
                along(anchor.y, anchor.height, size.height),
            ),
            Side::Right => (
                anchor.x + anchor.width + self.gap,
                along(anchor.y, anchor.height, size.height),
            ),
        };
        let within = |at: f32, block: f32, window: f32| {
            at.round()
                .clamp(MARGIN, (window - MARGIN - block).max(MARGIN))
        };
        let at = Point::new(
            within(x, size.width, window.width),
            within(y, size.height, window.height),
        );
        (side, at)
    }
}

/// What the overlay and the widget that opens it tell each other.
#[derive(Debug, Default)]
pub(crate) struct Link {
    /// Pressed outside the block, and not released yet.
    pressed: bool,
    /// The keyboard moved the focus into the block.
    pub inside: bool,
    /// The focus the anchor lost to the block, to be given back.
    pub lost: Option<usize>,
}

/// A block above the page, next to its anchor.
pub(crate) struct Anchored<'a, 'b, Message, Theme, Renderer> {
    pub block: &'b mut Layer<'a, Message, Theme, Renderer>,
    pub tree: &'b mut Tree,
    pub link: &'b mut Link,
    /// In the window.
    pub anchor: Rectangle,
    pub place: Place,
    /// Otherwise it only shows: the page under it gets every event.
    pub answers: bool,
    /// Sent on Escape, or a press outside.
    pub on_close: Option<&'b (dyn Fn() -> Message + 'a)>,
}

/// The layout of the block, in that of the overlay.
fn block(layout: Layout<'_>) -> Option<Layout<'_>> {
    layout.children().next()
}

impl<Message, Theme, Renderer> Anchored<'_, '_, Message, Theme, Renderer>
where
    Renderer: Offscreen,
{
    /// The pointer, as the block may know it.
    fn seen_by(&self, cursor: mouse::Cursor) -> mouse::Cursor {
        if self.answers {
            cursor
        } else {
            mouse::Cursor::Unavailable
        }
    }

    /// Tab goes round within the block. Says whether it holds any control.
    fn walk(&mut self, back: bool, layout: Layout<'_>, renderer: &Renderer) -> bool {
        // Past the last one, iced leaves nothing focused: once more goes back
        // to the first.
        for _ in 0..2 {
            let step: Box<dyn Operation> = if back {
                Box::new(focusable::focus_previous())
            } else {
                Box::new(focusable::focus_next())
            };
            run(step, |operation| {
                self.block.operate(self.tree, layout, renderer, operation);
            });
            let count = count(|operation| {
                self.block.operate(self.tree, layout, renderer, operation);
            });
            if count.total == 0 || count.focused.is_some() {
                return count.total > 0;
            }
        }
        true
    }
}

/// Gives the focus to the control of this rank.
pub(crate) struct Refocus {
    pub rank: usize,
    pub current: usize,
}

impl Operation for Refocus {
    fn focusable(&mut self, _id: Option<&Id>, _bounds: Rectangle, state: &mut dyn Focusable) {
        if self.current == self.rank {
            state.focus();
        }
        self.current += 1;
    }

    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }
}

/// Runs an operation, and those that follow from it.
pub(crate) fn run(first: Box<dyn Operation>, mut on: impl FnMut(&mut dyn Operation)) {
    let mut next = Some(first);
    while let Some(mut operation) = next.take() {
        on(operation.as_mut());
        if let Outcome::Chain(then) = operation.finish() {
            next = Some(then);
        }
    }
}

/// The controls that take the focus, and the one that has it.
pub(crate) fn count(mut on: impl FnMut(&mut dyn Operation)) -> focusable::Count {
    let mut count = focusable::count();
    on(&mut iced::advanced::widget::operation::black_box(
        &mut count,
    ));
    match count.finish() {
        Outcome::Some(count) => count,
        _ => focusable::Count::default(),
    }
}

impl<Message, Theme, Renderer> overlay::Overlay<Message, Theme, Renderer>
    for Anchored<'_, '_, Message, Theme, Renderer>
where
    Renderer: Offscreen,
{
    fn layout(&mut self, renderer: &Renderer, window: Size) -> layout::Node {
        let limits = self.place.limits(self.anchor, window);
        let node = self.block.layout(self.tree, renderer, &limits);
        let (_, at) = self.place.of(node.size(), self.anchor, window);
        // iced cuts an overlay at its bounds: with those of the window, the
        // block keeps its shadow.
        layout::Node::with_children(window, vec![node.move_to(at)])
    }

    fn operate(&mut self, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
        if let Some(block) = block(layout).filter(|_| self.answers) {
            self.block.operate(self.tree, block, renderer, operation);
        }
    }

    fn update(
        &mut self,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
    ) {
        let Some(place) = block(layout) else {
            return;
        };
        let pressed = matches!(
            event,
            Event::Mouse(mouse::Event::ButtonPressed(_))
                | Event::Touch(touch::Event::FingerPressed { .. })
        );
        if pressed {
            // The pointer took over from the keyboard.
            self.link.lost = None;
        }
        // Its own motions go on even when it does not answer.
        if self.answers || matches!(event, Event::Window(_)) {
            self.block.update(
                self.tree,
                event,
                place,
                self.seen_by(cursor),
                renderer,
                clipboard,
                shell,
                &layout.bounds(),
            );
        }
        if !self.answers || shell.is_event_captured() {
            return;
        }

        let over = cursor.is_over(place.bounds());
        let close = match event {
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: keyboard::Key::Named(keyboard::key::Named::Escape),
                repeat: false,
                ..
            }) => true,
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: keyboard::Key::Named(keyboard::key::Named::Tab),
                modifiers,
                ..
            }) => {
                if self.walk(modifiers.shift(), place, renderer) {
                    self.link.inside = true;
                    shell.capture_event();
                    shell.request_redraw();
                }
                false
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
            | Event::Touch(touch::Event::FingerPressed { .. }) => {
                self.link.pressed = !over && self.on_close.is_some();
                if over || self.link.pressed {
                    shell.capture_event();
                }
                false
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
            | Event::Touch(touch::Event::FingerLifted { .. })
                if self.link.pressed =>
            {
                self.link.pressed = false;
                shell.capture_event();
                !over
            }
            Event::Mouse(mouse::Event::WheelScrolled { .. }) if over => {
                shell.capture_event();
                false
            }
            _ => false,
        };
        if close && let Some(message) = self.on_close {
            shell.publish(message());
            shell.capture_event();
        }
    }

    fn mouse_interaction(
        &self,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        match block(layout) {
            Some(place) if self.answers && cursor.is_over(place.bounds()) => self
                .block
                .mouse_interaction(self.tree, place, cursor, &layout.bounds(), renderer)
                // Not `None`, which would let the page under it answer.
                .max(mouse::Interaction::Idle),
            _ => mouse::Interaction::None,
        }
    }

    fn draw(
        &self,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
    ) {
        let Some(place) = block(layout) else {
            return;
        };
        let window = layout.bounds();
        let size = place.bounds().size();
        let (side, _) = self.place.of(size, self.anchor, window.size());
        let by = side.back() * (SLIDE * (1.0 - layer::opacity(self.tree, Instant::now())));
        renderer.with_translation(by, |renderer| {
            self.block.draw(
                self.tree,
                renderer,
                theme,
                style,
                place,
                self.seen_by(cursor),
                &(window - by),
            );
        });
    }

    fn overlay<'c>(
        &'c mut self,
        layout: Layout<'c>,
        renderer: &Renderer,
    ) -> Option<overlay::Element<'c, Message, Theme, Renderer>> {
        let place = block(layout).filter(|_| self.answers)?;
        self.block
            .overlay(self.tree, place, renderer, &layout.bounds(), Vector::ZERO)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::capture::tests::renderer;
    use iced::advanced::clipboard;
    use iced::advanced::renderer::Headless as _;
    use iced::{Color, Element, Theme, window};
    use iced_runtime::user_interface::{Cache, UserInterface};
    use std::time::Duration;

    /// A page of 400 × 300 as iced runs it, overlays included.
    pub struct Window {
        cache: Option<Cache>,
        renderer: iced::Renderer,
    }

    type View<Message> = Element<'static, Message, Theme, iced::Renderer>;

    impl Window {
        pub fn new() -> Self {
            Self {
                cache: Some(Cache::new()),
                renderer: renderer(),
            }
        }

        fn with<Message, T>(
            &mut self,
            view: View<Message>,
            run: impl FnOnce(
                &mut UserInterface<'_, Message, Theme, iced::Renderer>,
                &mut iced::Renderer,
            ) -> T,
        ) -> T {
            let cache = self.cache.take().unwrap_or_default();
            let mut ui = UserInterface::build(view, WINDOW, cache, &mut self.renderer);
            let result = run(&mut ui, &mut self.renderer);
            self.cache = Some(ui.into_cache());
            result
        }

        pub fn send<Message>(
            &mut self,
            view: View<Message>,
            events: &[Event],
            at: Point,
        ) -> Vec<Message> {
            let mut messages = Vec::new();
            self.with(view, |ui, renderer| {
                for event in events {
                    ui.update(
                        std::slice::from_ref(event),
                        mouse::Cursor::Available(at),
                        renderer,
                        &mut clipboard::Null,
                        &mut messages,
                    );
                }
            });
            messages
        }

        /// What shows in the light theme, after a frame at a given time.
        pub fn draw_at<Message>(
            &mut self,
            view: View<Message>,
            now: Instant,
            at: impl Into<Option<Point>>,
        ) -> Vec<u8> {
            let cursor = match at.into() {
                Some(at) => mouse::Cursor::Available(at),
                None => mouse::Cursor::Unavailable,
            };
            self.with(view, |ui, renderer| {
                // Once for what ends, once for what it leaves.
                for _ in 0..2 {
                    ui.update(
                        &[Event::Window(window::Event::RedrawRequested(now))],
                        cursor,
                        renderer,
                        &mut clipboard::Null,
                        &mut Vec::new(),
                    );
                }
                let style = renderer::Style {
                    text_color: Color::BLACK,
                };
                ui.draw(renderer, &Theme::Light, &style, cursor);
                renderer.screenshot(Size::new(400, 300), 1.0, Color::WHITE)
            })
        }

        /// What shows once every motion has ended.
        pub fn rest<Message>(&mut self, view: impl Fn() -> View<Message>) -> Vec<u8> {
            self.with(view(), |_, _| {});
            // A spring of 280 ms, the longest here, stops after 625 ms.
            std::thread::sleep(Duration::from_millis(750));
            self.draw_at(view(), Instant::now(), None)
        }

        /// The rank of the focused control: those of the page come first.
        pub fn focused<Message>(&mut self, view: View<Message>) -> Option<usize> {
            self.with(view, |ui, renderer| {
                count(|operation| ui.operate(renderer, operation)).focused
            })
        }

        pub fn focus<Message>(&mut self, view: View<Message>, rank: usize) {
            self.with(view, |ui, renderer| {
                ui.operate(renderer, &mut Refocus { rank, current: 0 });
            });
        }
    }

    pub fn pixel(image: &[u8], x: usize, y: usize) -> [u8; 3] {
        let at = (y * 400 + x) * 4;
        [image[at], image[at + 1], image[at + 2]]
    }

    pub fn frame() -> Event {
        Event::Window(window::Event::RedrawRequested(Instant::now()))
    }

    const WINDOW: Size = Size::new(400.0, 300.0);
    const BELOW: Place = Place {
        side: Side::Bottom,
        align: Alignment::Start,
        gap: 6.0,
        wide: false,
    };

    fn anchor(x: f32, y: f32) -> Rectangle {
        Rectangle::new(Point::new(x, y), Size::new(80.0, 20.0))
    }

    #[test]
    fn it_opens_on_its_side() {
        let size = Size::new(100.0, 60.0);
        let at = |side, align| {
            let place = Place {
                side,
                align,
                ..BELOW
            };
            place.of(size, anchor(160.0, 140.0), WINDOW)
        };
        for (side, align, x, y) in [
            (Side::Bottom, Alignment::Start, 160.0, 166.0),
            (Side::Bottom, Alignment::Center, 150.0, 166.0),
            (Side::Bottom, Alignment::End, 140.0, 166.0),
            (Side::Top, Alignment::Start, 160.0, 74.0),
            (Side::Left, Alignment::Center, 54.0, 120.0),
            (Side::Right, Alignment::Start, 246.0, 140.0),
        ] {
            assert_eq!(at(side, align), (side, Point::new(x, y)), "{side:?}");
        }
    }

    #[test]
    fn it_turns_over_only_for_more_room() {
        let low = anchor(10.0, 250.0);
        let (side, at) = BELOW.of(Size::new(100.0, 60.0), low, WINDOW);
        assert_eq!((side, at.y), (Side::Top, 184.0));
        // Small enough: it stays.
        assert_eq!(
            BELOW.of(Size::new(100.0, 10.0), low, WINDOW).0,
            Side::Bottom
        );
        // Too high for both sides: the larger one.
        let high = anchor(10.0, 40.0);
        assert_eq!(
            BELOW.of(Size::new(100.0, 290.0), high, WINDOW).0,
            Side::Bottom
        );
    }

    #[test]
    fn it_stays_in_the_window() {
        let size = Size::new(100.0, 60.0);
        assert_eq!(BELOW.of(size, anchor(350.0, 20.0), WINDOW).1.x, 292.0);
        assert_eq!(BELOW.of(size, anchor(-40.0, 20.0), WINDOW).1.x, MARGIN);
        // Larger than the window: its start is what shows.
        let wide = Size::new(900.0, 60.0);
        assert_eq!(BELOW.of(wide, anchor(50.0, 20.0), WINDOW).1.x, MARGIN);
    }

    #[test]
    fn it_is_given_the_room_there_is() {
        let most = |y| BELOW.limits(anchor(10.0, y), WINDOW).max();
        assert_eq!(most(20.0), Size::new(384.0, 246.0));
        // The other side has more.
        assert_eq!(most(200.0).height, 186.0);
        // An anchor as high as the window: over it.
        let whole = Rectangle::with_size(WINDOW);
        assert_eq!(BELOW.limits(whole, WINDOW).max().height, 284.0);
    }
}
