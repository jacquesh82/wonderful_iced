//! A few words next to an element, while the pointer rests on it.
//!
//! ```
//! use iced::widget::button;
//! use wonderful_iced::tooltip;
//!
//! # #[derive(Clone)] enum Message { Save }
//! fn view() -> iced::Element<'static, Message> {
//!     tooltip(button("Save").on_press(Message::Save), "Ctrl + S").into()
//! }
//! ```
//!
//! It opens by itself, after a delay: nothing to keep in the application. The
//! next one comes at once when the pointer goes from one element to another, as
//! along a toolbar. It also opens when the element has the keyboard focus. A
//! press or Escape sends it away, until the pointer comes back.
//!
//! It only shows: the page under it gets every event.

use std::cell::Cell;
use std::time::{Duration, Instant};

use iced::advanced::overlay::Group;
use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer};
use iced::theme::palette::Extended;
use iced::{
    Alignment, Color, Element, Event, Length, Padding, Pixels, Rectangle, Size, Vector, keyboard,
    touch, window,
};

pub use crate::anchor::Side;
use crate::anchor::{self, AWAY, Anchored, Link, Place};
use crate::capture::Offscreen;
use crate::catalog::{Catalog, StyleFn};
use crate::layer::{self, Layer, Look, layer};
use crate::motion::Pace;
use crate::surface::{Paint, Surface, raised};

const COME: Pace = Pace::new(150, 0.0);
const LEAVE: Pace = Pace::new(100, 0.0);
const DELAY: Duration = Duration::from_millis(500);
/// After one has left, how long the next one comes at once.
const WARM: Duration = Duration::from_millis(300);

thread_local! {
    /// When the pointer last left an element whose tooltip was open.
    static LEFT: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// Colors and shape of a tooltip.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Style {
    pub background: Color,
    pub text: Color,
    /// A line around it; none when transparent.
    pub edge: Color,
    pub radius: f32,
}

impl Style {
    pub fn from_theme(theme: &iced::Theme) -> Self {
        Self::from_palette(theme.extended_palette())
    }

    /// The same, for any theme with such a palette.
    pub fn from_palette(p: &Extended) -> Self {
        let text = p.background.base.text;
        Self {
            background: raised(p),
            text,
            edge: text.scale_alpha(0.16),
            radius: 8.0,
        }
    }
}

pub struct Tooltip<'a, Message, Theme, Renderer> {
    anchor: Element<'a, Message, Theme, Renderer>,
    content: Element<'a, Message, Theme, Renderer>,
    place: Place,
    delay: Duration,
    padding: Padding,
    max_width: f32,
    style: Option<StyleFn<'a, Theme, Style>>,
}

/// `anchor`, with `content` above it while the pointer rests there.
pub fn tooltip<'a, Message, Theme, Renderer>(
    anchor: impl Into<Element<'a, Message, Theme, Renderer>>,
    content: impl Into<Element<'a, Message, Theme, Renderer>>,
) -> Tooltip<'a, Message, Theme, Renderer> {
    Tooltip {
        anchor: anchor.into(),
        content: content.into(),
        place: Place {
            side: Side::Top,
            align: Alignment::Center,
            gap: 6.0,
            wide: false,
        },
        delay: DELAY,
        padding: Padding::from([6, 10]),
        max_width: 280.0,
        style: None,
    }
}

impl<'a, Message, Theme, Renderer> Tooltip<'a, Message, Theme, Renderer> {
    /// The side of the element it opens on: above it by default.
    pub fn side(mut self, side: Side) -> Self {
        self.place.side = side;
        self
    }

    /// Its place along that side: centered by default.
    pub fn align(mut self, align: impl Into<Alignment>) -> Self {
        self.place.align = align.into();
        self
    }

    /// Room between the element and the tooltip.
    pub fn gap(mut self, gap: impl Into<Pixels>) -> Self {
        self.place.gap = gap.into().0;
        self
    }

    /// How long the pointer rests before it opens: half a second by default.
    pub fn delay(mut self, delay: Duration) -> Self {
        self.delay = delay;
        self
    }

    /// Room around the content.
    pub fn padding(mut self, padding: impl Into<Padding>) -> Self {
        self.padding = padding.into();
        self
    }

    /// Width from which a text goes to the next line: 280 by default.
    pub fn max_width(mut self, width: impl Into<Pixels>) -> Self {
        self.max_width = width.into().0;
        self
    }

    pub fn style(mut self, style: impl Fn(&Theme) -> Style + 'a) -> Self {
        self.style = Some(Box::new(style));
        self
    }
}

/// A tooltip once its content is laid on its surface.
struct Hint<'a, Message, Theme, Renderer> {
    anchor: Element<'a, Message, Theme, Renderer>,
    block: Layer<'a, Message, Theme, Renderer>,
    place: Place,
    delay: Duration,
}

#[derive(Default)]
struct State {
    /// The pointer is over the element.
    over: bool,
    /// The element has the keyboard focus.
    focused: bool,
    /// Since when it is wanted.
    since: Option<Instant>,
    /// Sent away; stays so until the pointer and the focus have left.
    dismissed: bool,
    open: bool,
    /// The block was shown since it was last made.
    used: bool,
    /// Never used: a tooltip does not answer.
    link: Link,
}

impl<Message, Theme, Renderer> Hint<'_, Message, Theme, Renderer>
where
    Renderer: Offscreen,
{
    /// The tree of a block that is not shown yet.
    fn hidden(&self) -> Tree {
        let mut tree = Tree::new(&self.block as &dyn Widget<Message, Theme, Renderer>);
        layer::keep_away(&mut tree, AWAY);
        tree
    }
}

impl<Message, Theme, Renderer> Widget<Message, Theme, Renderer>
    for Hint<'_, Message, Theme, Renderer>
where
    Renderer: Offscreen,
{
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.anchor), self.hidden()]
    }

    fn diff(&self, tree: &mut Tree) {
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

        let over = cursor.is_over(layout.bounds());
        if state.over != over {
            state.over = over;
            shell.request_redraw();
        }
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(_))
            | Event::Touch(touch::Event::FingerPressed { .. })
            | Event::Keyboard(keyboard::Event::KeyPressed {
                key: keyboard::Key::Named(keyboard::key::Named::Escape),
                ..
            }) if state.over || state.focused => {
                state.dismissed = true;
                shell.request_redraw();
            }
            Event::Window(window::Event::RedrawRequested(now)) => {
                let now = *now;
                state.focused = anchor::count(|operation| {
                    self.anchor
                        .as_widget_mut()
                        .operate(anchor_tree, layout, renderer, operation);
                })
                .focused
                .is_some();

                let here = (state.over || state.focused) && layout.bounds().intersects(viewport);
                state.dismissed &= here;
                let wanted = here && !state.dismissed;
                let open = wanted && {
                    let since = *state.since.get_or_insert(now);
                    let warm = LEFT
                        .get()
                        .is_some_and(|left| now.saturating_duration_since(left) < WARM);
                    let ready = state.open || warm || now >= since + self.delay;
                    if !ready {
                        shell.request_redraw_at(since + self.delay);
                    }
                    ready
                };
                if !wanted {
                    state.since = None;
                }
                if state.open != open {
                    state.open = open;
                    if open {
                        state.used = true;
                        layer::bring(block_tree, Look::PLAIN, COME, now);
                    } else {
                        layer::send_away(block_tree, AWAY, LEAVE, now);
                        LEFT.set((!state.dismissed).then_some(now));
                    }
                    shell.request_redraw();
                } else if state.used && !open && layer::at_rest(block_tree, now) {
                    // Gone: so is what its content held, or asked of the page.
                    state.used = false;
                    *block_tree = self.hidden();
                }
            }
            _ => {}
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
        let shown = state.open || !layer::at_rest(block_tree, Instant::now());
        let block = shown.then(|| {
            overlay::Element::new(Box::new(Anchored {
                block: &mut self.block,
                tree: block_tree,
                link: &mut state.link,
                anchor: layout.bounds() + translation,
                place: self.place,
                answers: false,
                on_close: None,
            }))
        });
        match (under, block) {
            (Some(under), Some(block)) => Some(Group::with_children(vec![under, block]).overlay()),
            (under, block) => under.or(block),
        }
    }
}

impl<'a, Message, Theme, Renderer> From<Tooltip<'a, Message, Theme, Renderer>>
    for Element<'a, Message, Theme, Renderer>
where
    Message: 'a,
    Theme: Catalog + 'a,
    Renderer: Offscreen,
{
    fn from(tooltip: Tooltip<'a, Message, Theme, Renderer>) -> Self {
        let style = tooltip.style;
        let surface = Surface {
            content: tooltip.content,
            padding: tooltip.padding,
            max_width: tooltip.max_width,
            paint: Box::new(move |theme: &Theme| {
                let style = style
                    .as_ref()
                    .map_or_else(|| theme.tooltip(), |style| style(theme));
                Paint {
                    background: style.background,
                    text: style.text,
                    edge: style.edge,
                    radius: style.radius,
                    shadow: Color::TRANSPARENT,
                }
            }),
        };
        Element::new(Hint {
            anchor: tooltip.anchor,
            block: layer(surface),
            place: tooltip.place,
            delay: tooltip.delay,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anchor::tests::{Window, pixel};
    use crate::press::tests::{down, key, up};
    use iced::keyboard::key::Named;
    use iced::widget::{Space, column, container, row};
    use iced::{Point, Theme};

    type View = Element<'static, &'static str, Theme, iced::Renderer>;

    const RED: Color = Color::from_rgb(1.0, 0.0, 0.0);
    const AWAY_FROM_ALL: Point = Point::new(300.0, 250.0);
    const A: Point = Point::new(10.0, 110.0);
    const B: Point = Point::new(110.0, 110.0);
    /// Inside the block of A, 6 over it: a switch of the page is under.
    const OVER_A: Point = Point::new(15.0, 85.0);

    fn control(name: &'static str) -> View {
        crate::switch(false).on_toggle(move |_| name).into()
    }

    fn hinted(name: &'static str) -> View {
        let content = Space::new().width(40).height(20);
        tooltip(container(control(name)).width(60), content)
            .align(Alignment::Start)
            .padding(0)
            .style(|_| Style {
                background: RED,
                text: RED,
                edge: Color::TRANSPARENT,
                radius: 0.0,
            })
            .into()
    }

    /// Two elements side by side, 100 down; a switch just over the first.
    fn view() -> View {
        column![
            Space::new().height(74),
            container(control("under")).height(26),
            row![hinted("A"), hinted("B")].spacing(40),
        ]
        .into()
    }

    /// Events in the past: motions are over by the time the page is drawn.
    struct Play {
        window: Window,
        start: Instant,
    }

    impl Play {
        fn new() -> Self {
            Self {
                window: Window::new(),
                start: Instant::now()
                    .checked_sub(Duration::from_secs(20))
                    .expect("a clock older than that"),
            }
        }

        fn frame(&mut self, ms: u64, at: Point) {
            let now = self.start + Duration::from_millis(ms);
            let frame = Event::Window(window::Event::RedrawRequested(now));
            self.window.send(view(), &[frame], at);
        }

        fn event(&mut self, event: Event, at: Point) -> Vec<&'static str> {
            self.window.send(view(), &[event], at)
        }

        /// Whether the tooltips of A and B are open. The frame it takes is that
        /// of a pointer which stayed there, `ms` after the start.
        fn shown(&mut self, ms: u64, at: Point) -> [bool; 2] {
            let now = self.start + Duration::from_millis(ms);
            let image = self.window.draw_at(view(), now, at);
            [10, 110].map(|x| pixel(&image, x, 80) == [255, 0, 0])
        }
    }

    #[test]
    fn it_opens_after_its_delay_and_leaves_with_the_pointer() {
        let mut p = Play::new();
        p.frame(0, A);
        assert_eq!(p.shown(400, A), [false, false]);
        assert_eq!(p.shown(500, A), [true, false]);
        assert_eq!(p.shown(600, AWAY_FROM_ALL), [false, false]);
        // Short visits do not add up.
        p.frame(2000, A);
        p.frame(2300, AWAY_FROM_ALL);
        p.frame(2400, A);
        assert_eq!(p.shown(2700, A), [false, false]);
        assert_eq!(p.shown(2900, A), [true, false]);
    }

    #[test]
    fn the_next_one_comes_at_once_for_a_while() {
        let mut p = Play::new();
        p.frame(0, A);
        p.frame(500, A);
        p.frame(600, B);
        assert_eq!(p.shown(616, B), [false, true]);
        p.frame(700, AWAY_FROM_ALL);
        p.frame(1100, A);
        assert_eq!(p.shown(1116, A), [false, false]);
    }

    #[test]
    fn a_press_or_escape_sends_it_away_until_the_pointer_is_back() {
        for (event, answer) in [(down(), vec!["A"]), (key(Named::Escape), vec![])] {
            let mut p = Play::new();
            p.frame(0, A);
            assert_eq!(p.shown(500, A), [true, false]);
            let mut said = p.event(event, A);
            said.extend(p.event(up(), A));
            // The element still gets its press.
            assert_eq!(said, answer);
            p.frame(600, A);
            assert_eq!(p.shown(5000, A), [false, false]);
            p.frame(5100, AWAY_FROM_ALL);
            p.frame(5200, A);
            assert_eq!(p.shown(5700, A), [true, false]);
        }
    }

    #[test]
    fn it_opens_with_the_keyboard_focus() {
        let mut p = Play::new();
        // 0 is the switch over them.
        p.window.focus(view(), 2);
        p.frame(0, AWAY_FROM_ALL);
        assert_eq!(p.shown(500, AWAY_FROM_ALL), [false, true]);
    }

    #[test]
    fn what_is_under_it_still_answers() {
        let mut p = Play::new();
        p.window.focus(view(), 1);
        p.frame(0, AWAY_FROM_ALL);
        assert_eq!(p.shown(500, AWAY_FROM_ALL), [true, false]);
        p.event(down(), OVER_A);
        assert_eq!(p.event(up(), OVER_A), ["under"]);
    }

    #[test]
    fn its_surface_takes_the_colors_of_the_theme() {
        let theme = |theme: &Theme| Style {
            radius: 0.0,
            background: theme.palette().primary,
            ..Style::from_theme(theme)
        };
        let view = || -> Element<'static, (), Theme, iced::Renderer> {
            let content = Space::new().width(40).height(20);
            let anchor = Space::new().width(60).height(20);
            column![tooltip(anchor, content).side(Side::Bottom).style(theme)].into()
        };
        let mut window = Window::new();
        let start = Instant::now()
            .checked_sub(Duration::from_secs(20))
            .expect("a clock older than that");
        let at = Point::new(10.0, 10.0);
        window.draw_at(view(), start, at);
        let image = window.draw_at(view(), start + DELAY, at);
        let [r, g, b, _] = theme(&Theme::Light).background.into_rgba8();
        assert_eq!(pixel(&image, 30, 40), [r, g, b]);
    }
}
