//! A button that gives under the finger, and tells how its action is going.
//!
//! ```
//! use iced::widget::text;
//! use wonderful_iced::button::{self, button};
//!
//! #[derive(Clone)]
//! enum Message {
//!     Save,
//! }
//!
//! fn view(saving: bool) -> iced::Element<'static, Message> {
//!     button(text("Save"))
//!         .status(if saving {
//!             button::Status::Busy
//!         } else {
//!             button::Status::Ready
//!         })
//!         .on_press(Message::Save)
//!         .into()
//! }
//! ```
//!
//! While it is busy, a ring turns in place of its content, and it no longer
//! answers; once done, a tick draws itself. It keeps its size and the focus all
//! along.

use std::time::Instant;

use iced::advanced::widget::{Id, Operation, Tree, tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer};
use iced::theme::palette::{Extended, Pair};
use iced::{
    Border, Color, Element, Event, Length, Padding, Point, Rectangle, Size, Vector, window,
};

use crate::capture::{self, Kept, Offscreen};
use crate::catalog::{Catalog, StyleFn};
use crate::check::tick;
use crate::layer::{Layer, layer};
use crate::list::time;
use crate::motion::{self, Pace, Spring};
use crate::press::Press;
use crate::progress::{ring, turning};
use crate::rows::readable;

const SWAP: Pace = Pace::new(160, 0.0);
const DRAW: Pace = Pace::new(260, 0.0);

/// How the action of a button is going.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Status {
    #[default]
    Ready,
    /// A ring turns. The button does not answer.
    Busy,
    /// A tick draws itself. The button does not answer: go back to `Ready`
    /// after a moment.
    Done,
}

/// How much a button stands out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Kind {
    /// The main action, in the accent color.
    #[default]
    Filled,
    /// No background of its own, for secondary actions.
    Quiet,
    /// An action that cannot be undone.
    Danger,
}

/// Colors and shape of a button.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Style {
    pub background: Color,
    /// The text, the ring and the tick; also the veil under the pointer.
    pub text: Color,
    /// Keyboard focus ring.
    pub focus: Color,
    pub radius: f32,
}

impl Style {
    pub fn from_theme(theme: &iced::Theme, kind: Kind) -> Self {
        Self::from_palette(theme.extended_palette(), kind)
    }

    /// The same, for any theme with such a palette.
    pub fn from_palette(p: &Extended, kind: Kind) -> Self {
        let (background, text) = match kind {
            Kind::Filled => (p.primary.base.color, on(p.primary.base)),
            Kind::Quiet => (
                Color::TRANSPARENT,
                readable(p.primary.base.color, p.background.base.text),
            ),
            Kind::Danger => (p.danger.base.color, on(p.danger.base)),
        };
        Self {
            background,
            text,
            focus: if kind == Kind::Danger {
                p.danger.base.color
            } else {
                p.primary.base.color
            },
            radius: 9.0,
        }
    }
}

/// White on a strong color when it can be read, as is usual for buttons.
fn on(pair: Pair) -> Color {
    if pair.color.relative_contrast(Color::WHITE) >= 3.0 {
        Color::WHITE
    } else {
        pair.text
    }
}

pub struct Button<'a, Message, Theme, Renderer> {
    content: Layer<'a, Message, Theme, Renderer>,
    on_press: Option<Message>,
    status: Status,
    kind: Kind,
    padding: Padding,
    width: Length,
    id: Option<Id>,
    style: Option<StyleFn<'a, Theme, Style>>,
}

/// A button, disabled until [`Button::on_press`] is given.
pub fn button<'a, Message, Theme, Renderer>(
    content: impl Into<Element<'a, Message, Theme, Renderer>>,
) -> Button<'a, Message, Theme, Renderer> {
    Button {
        content: layer(content).pace(SWAP),
        on_press: None,
        status: Status::Ready,
        kind: Kind::Filled,
        padding: Padding::from([8, 16]),
        width: Length::Shrink,
        id: None,
        style: None,
    }
}

impl<'a, Message, Theme, Renderer> Button<'a, Message, Theme, Renderer> {
    pub fn on_press(self, message: Message) -> Self {
        self.on_press_maybe(Some(message))
    }

    /// The same, disabled with `None`.
    pub fn on_press_maybe(mut self, message: Option<Message>) -> Self {
        self.on_press = message;
        self
    }

    /// How its action is going.
    pub fn status(mut self, status: Status) -> Self {
        self.status = status;
        let shown = if status == Status::Ready { 1.0 } else { 0.0 };
        self.content = self.content.opacity(shown);
        self
    }

    pub fn kind(mut self, kind: Kind) -> Self {
        self.kind = kind;
        self
    }

    /// Without a background of its own: the same as `kind(Kind::Quiet)`.
    pub fn quiet(self) -> Self {
        self.kind(Kind::Quiet)
    }

    /// For what cannot be undone: the same as `kind(Kind::Danger)`.
    pub fn danger(self) -> Self {
        self.kind(Kind::Danger)
    }

    pub fn padding(mut self, padding: impl Into<Padding>) -> Self {
        self.padding = padding.into();
        self
    }

    /// Width of the button, its content being in the middle.
    pub fn width(mut self, width: impl Into<Length>) -> Self {
        self.width = width.into();
        self
    }

    /// To give it the focus from the application.
    pub fn id(mut self, id: impl Into<Id>) -> Self {
        self.id = Some(id.into());
        self
    }

    pub fn style(mut self, style: impl Fn(&Theme) -> Style + 'a) -> Self {
        self.style = Some(Box::new(style));
        self
    }

    fn answers(&self) -> bool {
        self.on_press.is_some() && self.status == Status::Ready
    }

    /// Busy or done, it keeps the focus it had.
    fn alive(&self) -> bool {
        self.on_press.is_some() || self.status != Status::Ready
    }
}

struct State {
    press: Press,
    busy: Spring,
    done: Spring,
    /// The turning ring started then.
    start: Instant,
    ring: Kept,
    tick: Kept,
}

fn place(on: bool) -> f32 {
    if on { 1.0 } else { 0.0 }
}

impl<Message, Theme, Renderer> Widget<Message, Theme, Renderer>
    for Button<'_, Message, Theme, Renderer>
where
    Message: Clone,
    Theme: Catalog,
    Renderer: Offscreen,
{
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State {
            press: Press::new(),
            busy: Spring::rest(place(self.status == Status::Busy)),
            done: Spring::rest(place(self.status == Status::Done)),
            start: Instant::now(),
            ring: Kept::default(),
            tick: Kept::default(),
        })
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(
            &self.content as &dyn Widget<Message, Theme, Renderer>,
        )]
    }

    fn diff(&self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<State>();
        let now = Instant::now();
        let busy = place(self.status == Status::Busy);
        if state.busy.target() != busy {
            if state.busy.done(now) && busy > 0.0 {
                state.start = now;
            }
            state.busy.retarget(busy, SWAP.effective(), now);
        }
        let done = place(self.status == Status::Done);
        if state.done.target() != done {
            let pace = if done > 0.0 { DRAW } else { SWAP };
            state.done.retarget(done, pace.effective(), now);
        }
        if !self.alive() {
            state.press.disable();
        }
        match &mut tree.children[..] {
            [content] => content.diff(&self.content as &dyn Widget<Message, Theme, Renderer>),
            _ => tree.children = self.children(),
        }
    }

    fn size(&self) -> Size<Length> {
        Size::new(self.width, Length::Shrink)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::positioned(
            limits,
            self.width,
            Length::Shrink,
            self.padding,
            |limits| {
                self.content
                    .layout(&mut tree.children[0], renderer, &limits.loose())
            },
            |content, size| content.align(iced::Alignment::Center, iced::Alignment::Center, size),
        )
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        if self.alive() {
            operation.focusable(
                self.id.as_ref(),
                layout.bounds(),
                &mut tree.state.downcast_mut::<State>().press,
            );
        }
        if let Some(content) = layout.children().next() {
            self.content
                .operate(&mut tree.children[0], content, renderer, operation);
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
        if let Some(content) = layout.children().next() {
            self.content.update(
                &mut tree.children[0],
                event,
                content,
                cursor,
                renderer,
                clipboard,
                shell,
                viewport,
            );
        }
        let answers = self.answers();
        let state = tree.state.downcast_mut::<State>();
        let now = time(event);
        let bounds = layout.bounds();
        let over = cursor.is_over(bounds);
        if !answers {
            state.press.dim(now);
        }
        if state
            .press
            .update(event, over, answers, now, shell)
            .is_some()
            && let Some(message) = &self.on_press
        {
            shell.publish(message.clone());
        }
        let moving = state.press.moving(now) || !state.busy.done(now) || !state.done.done(now);
        motion::next_frame(shell, moving, bounds, viewport);
        if let Event::Window(window::Event::RedrawRequested(_)) = event
            && self.status == Status::Busy
            && !motion::reduced()
            && bounds.intersects(viewport)
        {
            shell.request_redraw_at(now + motion::AMBIENT);
        }
    }

    fn mouse_interaction(
        &self,
        _tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &Renderer,
    ) -> mouse::Interaction {
        if self.answers() && cursor.is_over(layout.bounds()) {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::default()
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_ref::<State>();
        let now = Instant::now();
        let style = self
            .style
            .as_ref()
            .map_or_else(|| theme.button(self.kind), |style| style(theme));
        let alpha = if self.alive() { 1.0 } else { 0.45 };
        let bounds = layout.bounds();
        let pressed = state.press.value(now);
        // It gives by the same length on every side, whatever its size.
        let face = bounds.shrink(1.5 * pressed);
        let mut fill = |bounds: Rectangle, border: Border, color: Color| {
            renderer.fill_quad(
                renderer::Quad {
                    bounds,
                    border,
                    ..Default::default()
                },
                color,
            );
        };
        if state.press.focused() {
            fill(
                bounds.expand(3.0),
                Border::default()
                    .rounded(style.radius + 3.0)
                    .width(2.0)
                    .color(style.focus),
                Color::TRANSPARENT,
            );
        }
        let round = Border::default().rounded(style.radius);
        fill(face, round, style.background.scale_alpha(alpha));
        let veil = 0.1 * state.press.hover(now) + 0.06 * pressed;
        if veil > 0.0 {
            fill(face, round, style.text.scale_alpha(veil));
        }

        let Some(clip) = bounds.intersection(viewport) else {
            return;
        };
        if let Some(content) = layout.children().next() {
            self.content.draw(
                &tree.children[0],
                renderer,
                theme,
                &renderer::Style {
                    text_color: style.text.scale_alpha(alpha),
                },
                content,
                cursor,
                viewport,
            );
        }
        let scale = capture::scale();
        let [r, g, b, a] = style.text.into_linear();
        let middle = |side: f32| {
            let corner = bounds.center() - Vector::new(side, side) * 0.5;
            Rectangle::new(
                Point::new(corner.x.round(), corner.y.round()),
                Size::new(side, side),
            )
        };
        let busy = state.busy.value(now).clamp(0.0, 1.0);
        if busy > 0.01 {
            let side = (bounds.height * 0.5).clamp(10.0, 20.0).round();
            let (from, to) = turning(now, state.start);
            let handle = state.ring.get(&[side, scale, from, to, r, g, b, a], || {
                let track = style.text.scale_alpha(0.2);
                ring(side, 2.0, scale, (from, to), style.text, track)
            });
            capture::show(renderer, handle, middle(side), clip, busy);
        }
        let done = state.done.value(now).clamp(0.0, 1.0);
        if done > 0.01 {
            let side = (bounds.height * 0.75).clamp(14.0, 26.0).round();
            // It draws itself, then fades away whole.
            let drawn = if self.status == Status::Done {
                done
            } else {
                1.0
            };
            let opacity = if self.status == Status::Done {
                1.0
            } else {
                done
            };
            let handle = state.tick.get(&[side, scale, drawn, r, g, b, a], || {
                tick(side, scale, drawn, style.text)
            });
            capture::show(renderer, handle, middle(side), clip, opacity);
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        self.content.overlay(
            &mut tree.children[0],
            layout.children().next()?,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, Message, Theme, Renderer> From<Button<'a, Message, Theme, Renderer>>
    for Element<'a, Message, Theme, Renderer>
where
    Message: Clone + 'a,
    Theme: Catalog + 'a,
    Renderer: Offscreen,
{
    fn from(button: Button<'a, Message, Theme, Renderer>) -> Self {
        Element::new(button)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anchor::tests::{Window, frame, pixel};
    use crate::press::tests::{down, key, moved, up};
    use iced::keyboard::key::Named;
    use iced::widget::{Space, container};
    use iced::{Point, Theme};

    type View = Element<'static, &'static str, Theme, iced::Renderer>;

    const AT: Point = Point::new(30.0, 15.0);
    const RED: Color = Color::from_rgb(1.0, 0.0, 0.0);
    const BLUE: Color = Color::from_rgb(0.0, 0.0, 1.0);

    /// A blue button of 72 × 36, whose content is a red block.
    fn view(status: Status) -> View {
        let content = container(Space::new().width(40).height(20))
            .style(|_| container::Style::default().background(RED));
        button(content)
            .status(status)
            .style(|_| Style {
                background: BLUE,
                text: Color::WHITE,
                focus: BLUE,
                radius: 0.0,
            })
            .on_press("pressed")
            .into()
    }

    #[test]
    fn it_answers_on_release_and_from_the_keyboard() {
        let ready = || view(Status::Ready);
        let mut w = Window::new();
        assert!(w.send(ready(), &[moved(AT), down()], AT).is_empty());
        assert_eq!(w.send(ready(), &[up()], AT), ["pressed"]);
        // Released outside: a gesture taken back.
        w.send(ready(), &[down()], AT);
        let out = Point::new(200.0, 200.0);
        assert!(w.send(ready(), &[moved(out), up()], out).is_empty());
        w.focus(ready(), 0);
        assert_eq!(w.send(ready(), &[key(Named::Enter)], out), ["pressed"]);
    }

    #[test]
    fn busy_or_done_it_waits_and_keeps_the_focus() {
        for status in [Status::Busy, Status::Done] {
            let mut w = Window::new();
            w.focus(view(Status::Ready), 0);
            let enter = [key(Named::Enter), frame()];
            assert!(w.send(view(status), &enter, AT).is_empty());
            assert_eq!(w.focused(view(status)), Some(0));
            assert!(w.send(view(status), &[down(), up()], AT).is_empty());
        }
    }

    #[test]
    fn without_a_message_it_is_disabled() {
        let view = || -> View { button(Space::new().width(40).height(20)).into() };
        let mut w = Window::new();
        w.focus(view(), 0);
        assert_eq!(w.focused(view()), None);
        assert!(w.send(view(), &[down(), up()], AT).is_empty());
    }

    #[test]
    fn its_content_gives_way_to_the_ring_then_to_the_tick() {
        let mut w = Window::new();
        let corner = |image: &[u8]| pixel(image, 20, 10);
        let light = |image: &[u8]| {
            let all = (16..56).flat_map(|x| (4..32).map(move |y| (x, y)));
            all.filter(|(x, y)| pixel(image, *x, *y)[1] > 120).count()
        };
        let ready = w.rest(|| view(Status::Ready));
        assert_eq!(corner(&ready), [255, 0, 0]);
        assert_eq!(light(&ready), 0);
        let busy = w.rest(|| view(Status::Busy));
        assert_eq!(corner(&busy), [0, 0, 255]);
        assert!(light(&busy) > 8);
        let done = w.rest(|| view(Status::Done));
        assert_eq!(corner(&done), [0, 0, 255]);
        assert!(light(&done) > 8);
        // The ring and the tick are not the same drawing.
        assert_ne!(busy, done);
        assert_eq!(w.rest(|| view(Status::Ready)), ready);
    }
}
