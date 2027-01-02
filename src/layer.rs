//! A whole block of content that fades, blurs, grows and moves as one.
//!
//! [`appear()`] brings it in; [`layer()`] gives control of each value. A change of
//! value is animated: set `opacity(0.0)` and the block fades away. It keeps its
//! place until the application removes it: [`Layer::on_end`] tells when.

use std::cell::RefCell;
use std::time::{Duration, Instant};

use iced::advanced::image::Handle;
use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer};
use iced::{Element, Event, Length, Rectangle, Size, Vector, window};

use crate::capture::{self, Offscreen, Shot};
use crate::motion::{self, Pace, Spring};

const PACE: Pace = Pace::new(320, 0.0);

/// How a block is shown.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    /// 0: invisible, and out of reach of the pointer; 1: opaque.
    pub opacity: f32,
    /// Deviation of the blur, in logical pixels.
    pub blur: f32,
    /// Size, around the center of the block.
    pub scale: f32,
    pub offset: Vector,
}

impl Look {
    /// The block as it is.
    pub const PLAIN: Self = Self {
        opacity: 1.0,
        blur: 0.0,
        scale: 1.0,
        offset: Vector::ZERO,
    };

    /// Where [`appear`] starts from.
    pub const AWAY: Self = Self {
        opacity: 0.0,
        blur: 8.0,
        scale: 0.98,
        offset: Vector::new(0.0, 14.0),
    };

    /// Values of the order of one, as springs want them.
    fn values(self) -> [f32; 5] {
        [
            self.opacity,
            self.blur / 10.0,
            self.scale,
            self.offset.x / 10.0,
            self.offset.y / 10.0,
        ]
    }

    fn from_values([opacity, blur, scale, x, y]: [f32; 5]) -> Self {
        Self {
            opacity: opacity.clamp(0.0, 1.0),
            blur: (blur * 10.0).max(0.0),
            scale: scale.max(0.0),
            offset: Vector::new(x * 10.0, y * 10.0),
        }
    }

    fn hidden(self) -> bool {
        self.opacity < 0.002
    }

    /// Only moved: no need for an image.
    fn whole(self) -> bool {
        self.opacity > 0.998 && self.blur < 0.05 && (self.scale - 1.0).abs() < 0.0005
    }
}

pub struct Layer<'a, Message, Theme, Renderer> {
    content: Element<'a, Message, Theme, Renderer>,
    look: Look,
    from: Option<Look>,
    pace: Pace,
    delay: Duration,
    on_end: Option<Box<dyn Fn() -> Message + 'a>>,
}

/// Content shown as it is, until a value is changed.
pub fn layer<'a, Message, Theme, Renderer>(
    content: impl Into<Element<'a, Message, Theme, Renderer>>,
) -> Layer<'a, Message, Theme, Renderer> {
    Layer {
        content: content.into(),
        look: Look::PLAIN,
        from: None,
        pace: PACE,
        delay: Duration::ZERO,
        on_end: None,
    }
}

/// Content that comes in the first time it is shown: out of a blur, rising.
///
/// With a longer [`delay`](Layer::delay) for each row, a list comes in as a
/// cascade.
pub fn appear<'a, Message, Theme, Renderer>(
    content: impl Into<Element<'a, Message, Theme, Renderer>>,
) -> Layer<'a, Message, Theme, Renderer> {
    layer(content).from(Look::AWAY).pace(Pace::new(420, 0.0))
}

impl<'a, Message, Theme, Renderer> Layer<'a, Message, Theme, Renderer> {
    pub fn opacity(mut self, opacity: f32) -> Self {
        self.look.opacity = opacity.clamp(0.0, 1.0);
        self
    }

    pub fn blur(mut self, blur: f32) -> Self {
        self.look.blur = blur.clamp(0.0, 64.0);
        self
    }

    pub fn scale(mut self, scale: f32) -> Self {
        self.look.scale = scale.max(0.0);
        self
    }

    pub fn offset(mut self, offset: impl Into<Vector>) -> Self {
        self.look.offset = offset.into();
        self
    }

    /// Every value at once.
    pub fn look(mut self, look: Look) -> Self {
        self.look = look;
        self
    }

    /// Look at the first display, from which the block comes in.
    pub fn from(mut self, look: Look) -> Self {
        self.from = Some(look);
        self
    }

    pub fn pace(mut self, pace: Pace) -> Self {
        self.pace = pace;
        self
    }

    /// Wait before coming in.
    pub fn delay(mut self, delay: Duration) -> Self {
        self.delay = delay;
        self
    }

    /// Sent each time the block comes to rest after a motion, its entrance
    /// included. Once it has faded away, this is when to remove it from the
    /// view.
    pub fn on_end(mut self, message: Message) -> Self
    where
        Message: Clone + 'a,
    {
        self.on_end = Some(Box::new(move || message.clone()));
        self
    }
}

enum Entrance {
    /// Not displayed yet.
    Ahead,
    At(Instant),
    Done,
}

struct State {
    springs: [Spring; 5],
    entrance: Entrance,
    /// Sent away by the widget that holds the block, whatever the view says.
    away: Option<Look>,
    /// Moving, or about to: its end is still to be told.
    under_way: bool,
    shot: RefCell<Option<Shot>>,
    /// The shot at a given blur, as iced draws it.
    image: RefCell<Option<(f32, Handle)>>,
}

impl State {
    fn look(&self, now: Instant) -> Look {
        Look::from_values(self.springs.map(|s| s.value(now)))
    }

    fn target(&self) -> Look {
        Look::from_values(self.springs.map(|s| s.target()))
    }

    fn aim(&mut self, look: Look, pace: Pace, now: Instant) {
        if look.blur > self.target().blur {
            // The margin of the shot may be too small.
            self.forget();
        }
        for (spring, to) in self.springs.iter_mut().zip(look.values()) {
            if spring.target() != to {
                spring.retarget(to, pace, now);
                self.under_way = true;
            }
        }
    }

    fn moving(&self, now: Instant) -> bool {
        self.springs.iter().any(|s| !s.done(now))
    }

    /// Everywhere the block may show on its way to its target.
    fn reach(&self, bounds: Rectangle, now: Instant) -> Rectangle {
        [self.look(now), self.target()]
            .into_iter()
            .fold(bounds, |reach, look| {
                let size = bounds.size() * look.scale;
                let corner = bounds.center() - Vector::new(size.width, size.height) * 0.5;
                let placed = Rectangle::new(corner + look.offset, size);
                reach.union(&placed.expand(2.5 * look.blur))
            })
    }

    fn forget(&mut self) {
        *self.shot.get_mut() = None;
        *self.image.get_mut() = None;
    }
}

/// For the widgets of the crate that hold layers.
impl<Message, Theme, Renderer> Layer<'_, Message, Theme, Renderer> {
    /// The look wanted, by the view or by the widget that holds the block.
    fn sought(&self, state: &State) -> Look {
        state.away.unwrap_or(self.look)
    }

    /// Already there: no entrance.
    pub(crate) fn settle(&self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<State>();
        state.springs = self.look.values().map(Spring::rest);
        state.entrance = Entrance::Done;
    }
}

/// Sends the block of a layer away.
pub(crate) fn send_away(tree: &mut Tree, look: Look, pace: Pace, now: Instant) {
    let state = tree.state.downcast_mut::<State>();
    state.away = Some(look);
    state.entrance = Entrance::Done;
    state.aim(look, pace.effective(), now);
}

/// Brings back the block of a layer that was away.
pub(crate) fn bring(tree: &mut Tree, look: Look, pace: Pace, now: Instant) {
    let state = tree.state.downcast_mut::<State>();
    state.away = None;
    state.aim(look, pace.effective(), now);
}

/// The block of a layer is away from the start, until it is brought.
pub(crate) fn keep_away(tree: &mut Tree, look: Look) {
    let state = tree.state.downcast_mut::<State>();
    state.springs = look.values().map(Spring::rest);
    state.away = Some(look);
    state.entrance = Entrance::Done;
}

/// How much the block of a layer shows, from 0 to 1.
pub(crate) fn opacity(tree: &Tree, now: Instant) -> f32 {
    tree.state.downcast_ref::<State>().look(now).opacity
}

/// Whether the block of a layer has come to rest.
pub(crate) fn at_rest(tree: &Tree, now: Instant) -> bool {
    let state = tree.state.downcast_ref::<State>();
    matches!(state.entrance, Entrance::Done) && !state.moving(now)
}

impl<Message, Theme, Renderer> Widget<Message, Theme, Renderer>
    for Layer<'_, Message, Theme, Renderer>
where
    Renderer: Offscreen,
{
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State {
            springs: self.from.unwrap_or(self.look).values().map(Spring::rest),
            entrance: match self.from {
                Some(_) => Entrance::Ahead,
                None => Entrance::Done,
            },
            away: None,
            under_way: false,
            shot: RefCell::new(None),
            image: RefCell::new(None),
        })
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
        let state = tree.state.downcast_mut::<State>();
        // The application drew its view again: the content may have changed.
        state.forget();
        if matches!(state.entrance, Entrance::Done) {
            state.aim(self.sought(state), self.pace.effective(), Instant::now());
        }
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        tree.state.downcast_mut::<State>().forget();
        self.content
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
        let hidden = self.sought(tree.state.downcast_ref()).hidden();
        if !hidden {
            self.content.as_widget_mut().operate(
                &mut tree.children[0],
                layout,
                renderer,
                operation,
            );
        }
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

        // Once hidden, or on its way there, the content no longer answers.
        if !self.sought(state).hidden() || matches!(event, Event::Window(_)) {
            let mut messages = Vec::new();
            let mut inner = Shell::new(&mut messages);
            self.content.as_widget_mut().update(
                &mut tree.children[0],
                event,
                layout,
                cursor,
                renderer,
                clipboard,
                &mut inner,
                viewport,
            );
            if inner.redraw_request() != window::RedrawRequest::Wait {
                state.forget();
            }
            shell.merge(inner, |message| message);
        }

        match event {
            Event::Window(window::Event::Rescaled(scale)) => {
                capture::set_scale(*scale);
                state.forget();
            }
            Event::Window(window::Event::RedrawRequested(now)) => {
                if let Entrance::Ahead = state.entrance {
                    state.entrance = Entrance::At(*now + self.delay);
                }
                if let Entrance::At(start) = state.entrance {
                    if *now >= start || motion::reduced() {
                        state.entrance = Entrance::Done;
                        state.aim(self.sought(state), self.pace.effective(), *now);
                    } else {
                        shell.request_redraw_at(start);
                    }
                }
                let moving = state.moving(*now);
                if let Some(message) = &self.on_end {
                    // Even out of sight, its end is awaited.
                    if moving {
                        shell.request_redraw();
                    } else if state.under_way {
                        shell.publish(message());
                    }
                }
                state.under_way &= moving;
                let seen = state.reach(layout.bounds(), *now);
                motion::next_frame(shell, moving, seen, viewport);
            }
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        if self.sought(tree.state.downcast_ref()).hidden() {
            return mouse::Interaction::default();
        }
        self.content.as_widget().mouse_interaction(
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
        let state = tree.state.downcast_ref::<State>();
        let look = state.look(Instant::now());
        let draw = |renderer: &mut Renderer, viewport: &Rectangle| {
            self.content.as_widget().draw(
                &tree.children[0],
                renderer,
                theme,
                style,
                layout,
                cursor,
                viewport,
            );
        };

        if look.hidden() {
            return;
        }
        if look == Look::PLAIN {
            return draw(renderer, viewport);
        }
        if look.whole() {
            return renderer.with_translation(look.offset, |renderer| {
                draw(renderer, &(*viewport - look.offset));
            });
        }

        let bounds = layout.bounds();
        let mut shot = state.shot.borrow_mut();
        if shot.is_none() {
            // Room for the shadows of the content, and for the blur.
            let margin = 24.0 + 2.5 * look.blur.max(state.target().blur);
            let area = bounds.expand(margin);
            *shot = capture::capture(renderer, area, |renderer| draw(renderer, &area));
        }
        let Some(shot) = &*shot else {
            return draw(renderer, viewport);
        };
        let mut image = state.image.borrow_mut();
        let handle = match &*image {
            Some((blur, handle)) if *blur == look.blur => handle.clone(),
            _ => {
                let pixels = if look.blur < 0.05 {
                    shot.pixels.clone()
                } else {
                    shot.pixels.blurred(look.blur * shot.scale)
                };
                let handle = pixels.into_handle();
                *image = Some((look.blur, handle.clone()));
                handle
            }
        };
        let center = bounds.center();
        let placed = Rectangle::new(
            center + (shot.area.position() - center) * look.scale + look.offset,
            shot.area.size() * look.scale,
        );
        capture::show(renderer, handle, placed, *viewport, look.opacity);
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        if self.sought(tree.state.downcast_ref()).hidden() {
            return None;
        }
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, Message, Theme, Renderer> From<Layer<'a, Message, Theme, Renderer>>
    for Element<'a, Message, Theme, Renderer>
where
    Message: 'a,
    Theme: 'a,
    Renderer: Offscreen,
{
    fn from(layer: Layer<'a, Message, Theme, Renderer>) -> Self {
        Element::new(layer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture::tests::renderer;
    use iced::advanced::clipboard;
    use iced::{Point, Theme};

    type Dyn<'a> = dyn Widget<bool, Theme, iced::Renderer> + 'a;

    fn click(widget: &mut Dyn<'_>, tree: &mut Tree) -> Vec<bool> {
        let node = layout::Node::new(Size::new(38.5, 22.0));
        let mut messages = Vec::new();
        for event in [
            mouse::Event::ButtonPressed(mouse::Button::Left),
            mouse::Event::ButtonReleased(mouse::Button::Left),
        ] {
            widget.update(
                tree,
                &Event::Mouse(event),
                Layout::new(&node),
                mouse::Cursor::Available(Point::new(10.0, 10.0)),
                &renderer(),
                &mut clipboard::Null,
                &mut Shell::new(&mut messages),
                &Rectangle::with_size(Size::INFINITE),
            );
        }
        messages
    }

    fn tree(widget: &Dyn<'_>) -> Tree {
        Tree {
            tag: widget.tag(),
            state: widget.state(),
            children: widget.children(),
        }
    }

    #[test]
    fn hidden_content_does_not_answer() {
        for (opacity, wanted) in [(1.0, vec![true]), (0.4, vec![true]), (0.0, vec![])] {
            let mut l = layer(crate::switch(false).on_toggle(|on| on)).opacity(opacity);
            let w: &mut Dyn<'_> = &mut l;
            let mut t = tree(w);
            assert_eq!(click(w, &mut t), wanted, "{opacity}");
        }
    }

    #[test]
    fn values_survive_the_springs() {
        for look in [Look::PLAIN, Look::AWAY] {
            let back = Look::from_values(look.values());
            for (a, b) in back.values().into_iter().zip(look.values()) {
                assert!((a - b).abs() < 1e-5);
            }
        }
        assert!(Look::PLAIN.whole() && !Look::PLAIN.hidden());
        assert!(Look::AWAY.hidden());
    }

    #[test]
    fn coming_in_waits_for_its_delay_then_ends_plain() {
        let delay = Duration::from_millis(100);
        let mut l = appear(crate::switch(false).on_toggle(|on| on)).delay(delay);
        let w: &mut Dyn<'_> = &mut l;
        let mut t = tree(w);
        let node = layout::Node::new(Size::new(38.5, 22.0));
        let start = Instant::now();
        let mut at = |ms: u64| {
            let now = start + Duration::from_millis(ms);
            w.update(
                &mut t,
                &Event::Window(window::Event::RedrawRequested(now)),
                Layout::new(&node),
                mouse::Cursor::Unavailable,
                &renderer(),
                &mut clipboard::Null,
                &mut Shell::new(&mut Vec::new()),
                &Rectangle::with_size(Size::INFINITE),
            );
            t.state.downcast_ref::<State>().look(now)
        };
        assert!(at(0).hidden());
        assert!(at(90).hidden());
        at(110);
        let midway = at(230);
        assert!(midway.opacity > 0.1 && midway.opacity < 1.0);
        assert_eq!(at(3000), Look::PLAIN);
    }

    #[test]
    fn its_reach_covers_the_whole_way() {
        let bounds = Rectangle::new(Point::new(100.0, 100.0), Size::new(40.0, 20.0));
        let now = Instant::now();
        let reach = |look: Look| {
            let mut state = State {
                springs: Look::PLAIN.values().map(Spring::rest),
                entrance: Entrance::Done,
                away: None,
                under_way: false,
                shot: RefCell::new(None),
                image: RefCell::new(None),
            };
            state.aim(look, PACE, now);
            state.reach(bounds, now)
        };
        assert_eq!(reach(Look::PLAIN), bounds);
        // Coming from, or going to, a place far from its bounds.
        let far = reach(Look {
            offset: Vector::new(-300.0, 0.0),
            ..Look::PLAIN
        });
        assert!(far.x <= -199.0 && far.x + far.width >= 140.0, "{far:?}");
        let large = reach(Look {
            scale: 3.0,
            ..Look::PLAIN
        });
        assert!(large.width >= 119.0 && large.height >= 59.0, "{large:?}");
    }

    #[test]
    fn its_end_is_told_once_even_out_of_sight() {
        let content = || crate::switch::<bool, Theme>(false);
        let mut shown = layer(content()).on_end(true);
        let mut t = tree(&shown as &Dyn<'_>);
        let mut gone = layer(content()).opacity(0.0).on_end(true);
        let node = layout::Node::new(Size::new(38.5, 22.0));
        let start = Instant::now();
        let frame = |w: &mut Dyn<'_>, t: &mut Tree, ms: u64| {
            let mut messages = Vec::new();
            let mut shell = Shell::new(&mut messages);
            w.update(
                t,
                &Event::Window(window::Event::RedrawRequested(
                    start + Duration::from_millis(ms),
                )),
                Layout::new(&node),
                mouse::Cursor::Unavailable,
                &renderer(),
                &mut clipboard::Null,
                &mut shell,
                // Far from the block.
                &Rectangle::new(Point::new(0.0, 5000.0), Size::new(100.0, 100.0)),
            );
            let asked = shell.redraw_request() == window::RedrawRequest::NextFrame;
            (asked, messages.len())
        };
        // At rest, there is nothing to tell.
        assert_eq!(frame(&mut shown, &mut t, 0), (false, 0));
        (&gone as &Dyn<'_>).diff(&mut t);
        assert_eq!(frame(&mut gone, &mut t, 50), (true, 0));
        assert_eq!(frame(&mut gone, &mut t, 5000), (false, 1));
        assert_eq!(frame(&mut gone, &mut t, 5016), (false, 0));
    }
}
