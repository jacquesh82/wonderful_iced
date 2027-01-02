//! A block that opens next to an element, above the page.
//!
//! ```
//! use iced::widget::{button, container, text};
//! use wonderful_iced::popover;
//!
//! #[derive(Clone)]
//! enum Message {
//!     Open,
//!     Close,
//! }
//!
//! fn view(open: bool) -> iced::Element<'static, Message> {
//!     let details = container(text("Last saved a minute ago")).padding(16);
//!     popover(open, button("Details").on_press(Message::Open), details)
//!         .on_close(Message::Close)
//!         .into()
//! }
//! ```
//!
//! Put it where the element is: it follows it when the page scrolls, and is not
//! shown while the element is out of sight. It opens on the other side when
//! there is too little room on its own, and it never leaves the window.
//!
//! While it is open, Tab goes round within it. The focus then goes back to where
//! it was. What it holds starts afresh at each opening.

use std::time::Instant;

use iced::advanced::overlay::Group;
use iced::advanced::widget::operation::{Focusable, focusable};
use iced::advanced::widget::{Id, Operation, Tree, tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer};
use iced::{Alignment, Element, Event, Length, Pixels, Rectangle, Size, Vector, window};

pub use crate::anchor::Side;
use crate::anchor::{self, Anchored, Link, Place};
use crate::capture::Offscreen;
use crate::layer::{self, Layer, Look, layer};
use crate::motion::Pace;

const COME: Pace = Pace::new(200, 0.0);
const LEAVE: Pace = Pace::new(130, 0.0);

const AWAY: Look = Look {
    opacity: 0.0,
    scale: 0.96,
    ..Look::PLAIN
};

pub struct Popover<'a, Message, Theme, Renderer> {
    anchor: Element<'a, Message, Theme, Renderer>,
    block: Layer<'a, Message, Theme, Renderer>,
    open: bool,
    place: Place,
    on_close: Option<Box<dyn Fn() -> Message + 'a>>,
}

/// `anchor` alone, with `content` next to it when `open`. Give the content in
/// both cases: it must still be there to leave.
pub fn popover<'a, Message, Theme, Renderer>(
    open: bool,
    anchor: impl Into<Element<'a, Message, Theme, Renderer>>,
    content: impl Into<Element<'a, Message, Theme, Renderer>>,
) -> Popover<'a, Message, Theme, Renderer> {
    let (look, pace) = if open {
        (Look::PLAIN, COME)
    } else {
        (AWAY, LEAVE)
    };
    Popover {
        anchor: anchor.into(),
        block: layer(content).look(look).pace(pace),
        open,
        place: Place {
            side: Side::Bottom,
            align: Alignment::Center,
            gap: 8.0,
        },
        on_close: None,
    }
}

impl<'a, Message, Theme, Renderer> Popover<'a, Message, Theme, Renderer> {
    /// Sent on Escape, or a press outside, which the page then does not get.
    /// Without it, the page keeps answering around the popover.
    pub fn on_close(mut self, message: Message) -> Self
    where
        Message: Clone + 'a,
    {
        self.on_close = Some(Box::new(move || message.clone()));
        self
    }

    /// The side of the element it opens on: under it by default.
    pub fn side(mut self, side: Side) -> Self {
        self.place.side = side;
        self
    }

    /// Its place along that side: centered by default.
    pub fn align(mut self, align: impl Into<Alignment>) -> Self {
        self.place.align = align.into();
        self
    }

    /// Room between the element and the popover.
    pub fn gap(mut self, gap: impl Into<Pixels>) -> Self {
        self.place.gap = gap.into().0;
        self
    }
}

struct State {
    link: Link,
    /// The anchor is in sight.
    seen: bool,
    /// The block was shown since it was last made.
    used: bool,
}

/// Gives the focus to the control of this rank.
struct Refocus {
    rank: usize,
    current: usize,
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

impl<Message, Theme, Renderer> Widget<Message, Theme, Renderer>
    for Popover<'_, Message, Theme, Renderer>
where
    Renderer: Offscreen,
{
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State {
            link: Link::default(),
            seen: true,
            used: self.open,
        })
    }

    fn children(&self) -> Vec<Tree> {
        vec![
            Tree::new(&self.anchor),
            Tree::new(&self.block as &dyn Widget<Message, Theme, Renderer>),
        ]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.state.downcast_mut::<State>().used |= self.open;
        let [anchor, block] = &mut tree.children[..] else {
            tree.children = self.children();
            return;
        };
        anchor.diff(&self.anchor);
        block.diff(&self.block as &dyn Widget<Message, Theme, Renderer>);
    }

    fn size(&self) -> Size<Length> {
        self.anchor.as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.anchor.as_widget().size_hint()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.anchor
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        self.anchor
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<State>();
        let [anchor_tree, block_tree] = &mut tree.children[..] else {
            return;
        };

        // One focus at a time: the anchor leaves it to the block, and takes it
        // back.
        let mut on_anchor = |operation: &mut dyn Operation| {
            self.anchor
                .as_widget_mut()
                .operate(anchor_tree, layout, renderer, operation);
        };
        if self.open && std::mem::take(&mut state.link.inside) {
            if let Some(rank) = anchor::count(&mut on_anchor).focused {
                state.link.lost = Some(rank);
                on_anchor(&mut focusable::unfocus::<()>());
            }
        } else if !self.open {
            state.link.inside = false;
            if let Some(rank) = state.link.lost.take() {
                on_anchor(&mut Refocus { rank, current: 0 });
            }
        }

        if let Event::Window(window::Event::RedrawRequested(now)) = event {
            let seen = layout.bounds().intersects(viewport);
            if state.seen != seen {
                state.seen = seen;
                shell.request_redraw();
            }
            // Gone: what it held is dropped, and so is what its glass asked of
            // the page.
            if state.used && !self.open && layer::at_rest(block_tree, *now) {
                state.used = false;
                *block_tree = Tree::new(&self.block as &dyn Widget<Message, Theme, Renderer>);
            }
        }

        self.anchor.as_widget_mut().update(
            anchor_tree,
            event,
            layout,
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
        self.anchor.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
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
        self.anchor.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        let state = tree.state.downcast_mut::<State>();
        let [anchor_tree, block_tree] = &mut tree.children[..] else {
            return None;
        };
        let under = self.anchor.as_widget_mut().overlay(
            anchor_tree,
            layout,
            renderer,
            viewport,
            translation,
        );
        let shown = state.seen && (self.open || !layer::at_rest(block_tree, Instant::now()));
        let block = shown.then(|| {
            overlay::Element::new(Box::new(Anchored {
                block: &mut self.block,
                tree: block_tree,
                link: &mut state.link,
                anchor: layout.bounds() + translation,
                place: self.place,
                open: self.open,
                on_close: self.on_close.as_deref(),
            }))
        });
        match (under, block) {
            (Some(under), Some(block)) => Some(Group::with_children(vec![under, block]).overlay()),
            (under, block) => under.or(block),
        }
    }
}

impl<'a, Message, Theme, Renderer> From<Popover<'a, Message, Theme, Renderer>>
    for Element<'a, Message, Theme, Renderer>
where
    Message: 'a,
    Theme: 'a,
    Renderer: Offscreen,
{
    fn from(popover: Popover<'a, Message, Theme, Renderer>) -> Self {
        Element::new(popover)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture::tests::renderer;
    use crate::press::tests::{down, key, up};
    use crate::{backdrop, glass};
    use iced::advanced::clipboard;
    use iced::advanced::renderer::Headless as _;
    use iced::keyboard::key::Named;
    use iced::widget::{Space, column, container, row, scrollable};
    use iced::{Color, Fill, Point, Theme, keyboard};
    use iced_runtime::user_interface::{Cache, UserInterface};
    use std::time::Duration;

    #[derive(Debug, Clone, PartialEq)]
    enum Message {
        Page,
        Anchor,
        First,
        Second,
        Close,
    }

    type View = Element<'static, Message, Theme, iced::Renderer>;

    const SIZE: Size = Size::new(400.0, 300.0);
    const PAGE: Point = Point::new(10.0, 10.0);
    const ANCHOR: Point = Point::new(10.0, 110.0);
    /// 8 under the anchor, which is 22 high.
    const FIRST: Point = Point::new(15.0, 140.0);

    fn control(message: Message) -> View {
        crate::switch(false)
            .on_toggle(move |_| message.clone())
            .into()
    }

    /// A switch at the top of the page, another one lower with a popover that
    /// holds two.
    fn bare(open: bool) -> Popover<'static, Message, Theme, iced::Renderer> {
        let content = column![control(Message::First), control(Message::Second)];
        popover(open, control(Message::Anchor), content).align(Alignment::Start)
    }

    fn page(popover: Popover<'static, Message, Theme, iced::Renderer>) -> View {
        column![container(control(Message::Page)).height(100), row![popover]].into()
    }

    fn closing(open: bool) -> View {
        page(bare(open).on_close(Message::Close))
    }

    /// The page as iced runs it, overlays included.
    struct Window {
        cache: Option<Cache>,
        renderer: iced::Renderer,
        now: Instant,
    }

    impl Window {
        fn new() -> Self {
            Self {
                cache: Some(Cache::new()),
                renderer: renderer(),
                now: Instant::now(),
            }
        }

        fn with<T>(
            &mut self,
            view: View,
            run: impl FnOnce(
                &mut UserInterface<'_, Message, Theme, iced::Renderer>,
                &mut iced::Renderer,
            ) -> T,
        ) -> T {
            let cache = self.cache.take().unwrap_or_default();
            let mut ui = UserInterface::build(view, SIZE, cache, &mut self.renderer);
            let result = run(&mut ui, &mut self.renderer);
            self.cache = Some(ui.into_cache());
            result
        }

        fn send(&mut self, view: View, events: &[Event], at: Point) -> Vec<Message> {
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

        /// What shows once every motion has ended.
        fn rest(&mut self, view: fn() -> View) -> Vec<u8> {
            self.with(view(), |_, _| {});
            std::thread::sleep(Duration::from_millis(450));
            self.now = Instant::now();
            let frame = Event::Window(window::Event::RedrawRequested(self.now));
            self.with(view(), |ui, renderer| {
                for _ in 0..2 {
                    ui.update(
                        std::slice::from_ref(&frame),
                        mouse::Cursor::Unavailable,
                        renderer,
                        &mut clipboard::Null,
                        &mut Vec::new(),
                    );
                }
                let style = renderer::Style {
                    text_color: Color::BLACK,
                };
                ui.draw(renderer, &Theme::Light, &style, mouse::Cursor::Unavailable);
                renderer.screenshot(Size::new(400, 300), 1.0, Color::WHITE)
            })
        }

        /// Ranks of the focused controls, those of the anchor's page first.
        fn focused(&mut self, view: View) -> Option<usize> {
            self.with(view, |ui, renderer| {
                anchor::count(|operation| ui.operate(renderer, operation)).focused
            })
        }

        fn focus(&mut self, view: View, rank: usize) {
            self.with(view, |ui, renderer| {
                ui.operate(renderer, &mut Refocus { rank, current: 0 });
            });
        }
    }

    fn pixel(image: &[u8], x: usize, y: usize) -> [u8; 3] {
        let at = (y * 400 + x) * 4;
        [image[at], image[at + 1], image[at + 2]]
    }

    fn frame() -> Event {
        Event::Window(window::Event::RedrawRequested(Instant::now()))
    }

    #[test]
    fn closed_only_the_page_answers() {
        let mut w = Window::new();
        let click = [down(), up()];
        assert_eq!(w.send(closing(false), &click, PAGE), [Message::Page]);
        assert_eq!(w.send(closing(false), &click, ANCHOR), [Message::Anchor]);
        assert_eq!(w.send(closing(false), &click, FIRST), []);
        assert_eq!(w.send(closing(false), &[key(Named::Escape)], PAGE), []);
    }

    #[test]
    fn open_it_answers_and_closes_from_outside() {
        let mut w = Window::new();
        let click = [down(), up()];
        assert_eq!(w.send(closing(true), &click, FIRST), [Message::First]);
        // The page, and even the anchor, do not get the press.
        assert_eq!(w.send(closing(true), &click, PAGE), [Message::Close]);
        assert_eq!(w.send(closing(true), &click, ANCHOR), [Message::Close]);
        let escape = [key(Named::Escape)];
        assert_eq!(w.send(closing(true), &escape, PAGE), [Message::Close]);
        // Pressed outside, released inside: a gesture taken back.
        assert_eq!(w.send(closing(true), &[down()], PAGE), []);
        assert_eq!(w.send(closing(true), &[up()], FIRST), []);
    }

    #[test]
    fn without_a_way_to_close_the_page_goes_on() {
        let mut w = Window::new();
        let click = [down(), up()];
        assert_eq!(w.send(page(bare(true)), &click, PAGE), [Message::Page]);
        assert_eq!(w.send(page(bare(true)), &click, FIRST), [Message::First]);
    }

    #[test]
    fn tab_goes_round_within_it_then_the_focus_goes_back() {
        let mut w = Window::new();
        let tab = [key(Named::Tab), frame()];
        // 0: the page; 1: the anchor; 2 and 3: the popover.
        w.focus(closing(false), 1);
        for rank in [2, 3, 2] {
            assert_eq!(w.send(closing(true), &tab, PAGE), []);
            assert_eq!(w.focused(closing(true)), Some(rank));
        }
        let back = match key(Named::Tab) {
            Event::Keyboard(keyboard::Event::KeyPressed {
                key,
                modified_key,
                physical_key,
                location,
                text,
                repeat,
                ..
            }) => Event::Keyboard(keyboard::Event::KeyPressed {
                key,
                modified_key,
                physical_key,
                location,
                modifiers: keyboard::Modifiers::SHIFT,
                text,
                repeat,
            }),
            event => event,
        };
        w.send(closing(true), &[back], PAGE);
        assert_eq!(w.focused(closing(true)), Some(3));
        let enter = [key(Named::Enter)];
        assert_eq!(w.send(closing(true), &enter, PAGE), [Message::Second]);
        w.send(closing(false), &[frame()], PAGE);
        assert_eq!(w.focused(closing(false)), Some(1));
    }

    #[test]
    fn closed_by_the_pointer_it_leaves_no_focus() {
        let mut w = Window::new();
        w.focus(closing(false), 1);
        w.send(closing(true), &[key(Named::Tab), frame()], PAGE);
        w.send(closing(true), &[down(), up()], PAGE);
        w.send(closing(false), &[frame()], PAGE);
        assert_eq!(w.focused(closing(false)), None);
    }

    fn block(color: Color) -> View {
        container(Space::new().width(60).height(40))
            .style(move |_| container::Style::default().background(color))
            .into()
    }

    const RED: Color = Color::from_rgb(1.0, 0.0, 0.0);

    /// A page twice as high as the window; the anchor is 100 down.
    fn scrolled() -> View {
        let anchor = Space::new().width(60).height(20);
        scrollable(column![
            Space::new().height(100),
            popover(true, anchor, block(RED)),
            Space::new().width(Fill).height(480),
        ])
        .into()
    }

    #[test]
    fn it_follows_its_anchor_and_hides_with_it() {
        let mut w = Window::new();
        let seen = w.rest(scrolled);
        assert_eq!(pixel(&seen, 30, 126), [255, 255, 255]);
        assert_eq!(pixel(&seen, 30, 130), [255, 0, 0]);
        let scroll = |y| {
            Event::Mouse(mouse::Event::WheelScrolled {
                delta: mouse::ScrollDelta::Pixels { x: 0.0, y },
            })
        };
        w.send(scrolled(), &[scroll(-50.0)], Point::new(300.0, 200.0));
        let seen = w.rest(scrolled);
        assert_eq!(pixel(&seen, 30, 80), [255, 0, 0]);
        assert_eq!(pixel(&seen, 30, 130), [255, 255, 255]);
        w.send(scrolled(), &[scroll(-150.0)], Point::new(300.0, 200.0));
        let seen = w.rest(scrolled);
        assert!(seen.chunks(4).all(|p| p[..3] != [255, 0, 0]));
    }

    /// Stripes 4 wide, black and white, under a pane that blurs them.
    fn through_glass(open: bool) -> View {
        let stripes = (0..100).map(|n| {
            let color = if n % 2 == 0 {
                Color::BLACK
            } else {
                Color::WHITE
            };
            container(Space::new().width(4).height(300))
                .style(move |_| container::Style::default().background(color))
                .into()
        });
        let anchor = Space::new().width(60).height(20);
        let pane = glass(Space::new().width(120).height(100))
            .blur(12.0)
            .tint(Color::TRANSPARENT);
        backdrop(iced::widget::stack![
            row(stripes),
            container(popover(open, anchor, pane)).padding(iced::padding::left(150).top(60)),
        ])
        .into()
    }

    #[test]
    fn glass_bends_the_page_from_an_overlay() {
        let mut w = Window::new();
        let seen = w.rest(|| through_glass(true));
        // The middle of the pane: 88 + 50 down.
        let row: Vec<u8> = (170..190).map(|x| pixel(&seen, x, 138)[0]).collect();
        assert!(row.iter().all(|v| (90..=220).contains(v)), "{row:?}");
        // And the page around it is as sharp as before.
        let around: Vec<u8> = (20..40).map(|x| pixel(&seen, x, 138)[0]).collect();
        assert!(around.contains(&0) && around.contains(&255), "{around:?}");
    }

    #[test]
    fn once_gone_its_glass_asks_nothing_of_the_page() {
        let mut w = Window::new();
        let before = crate::glass::wanted();
        w.rest(|| through_glass(true));
        assert_eq!(crate::glass::wanted(), before + 1);
        w.rest(|| through_glass(false));
        assert_eq!(crate::glass::wanted(), before);
    }
}
