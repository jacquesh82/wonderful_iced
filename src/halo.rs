//! Hover and press veil, fading in and out behind any content.
//!
//! An iced button swaps its background at once. Wrapped in [`halo()`], with a
//! style that keeps no hover background of its own, it eases in and out.

use std::time::Instant;

use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer};
use iced::{Border, Color, Element, Event, Length, Rectangle, Size, Vector, border, touch, window};

use crate::motion::{self, Pace, Spring};

/// The veil answers at once, and leaves more slowly.
const ENTER: Pace = Pace::new(90, 0.0);
const LEAVE: Pace = Pace::new(180, 0.0);
const PRESS: Pace = Pace::new(80, 0.0);

pub struct Halo<'a, Message, Theme, Renderer> {
    content: Element<'a, Message, Theme, Renderer>,
    color: Option<Color>,
    radius: border::Radius,
    hover: f32,
    press: f32,
}

/// Wraps `content` in a veil of the current text color.
pub fn halo<'a, Message, Theme, Renderer>(
    content: impl Into<Element<'a, Message, Theme, Renderer>>,
) -> Halo<'a, Message, Theme, Renderer> {
    Halo {
        content: content.into(),
        color: None,
        radius: 8.0.into(),
        hover: 0.10,
        press: 0.16,
    }
}

impl<Message, Theme, Renderer> Halo<'_, Message, Theme, Renderer> {
    pub fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    pub fn radius(mut self, radius: impl Into<border::Radius>) -> Self {
        self.radius = radius.into();
        self
    }

    /// Opacity of the veil on hover, then on press.
    pub fn strength(mut self, hover: f32, press: f32) -> Self {
        (self.hover, self.press) = (hover, press);
        self
    }
}

struct State {
    hover: Spring,
    press: Spring,
}

impl State {
    fn aim(&mut self, hover: f32, press: Option<f32>, now: Instant) {
        if self.hover.target() != hover {
            let pace = if hover > 0.0 { ENTER } else { LEAVE };
            self.hover.retarget(hover, pace.effective(), now);
        }
        if let Some(press) = press
            && self.press.target() != press
        {
            self.press.retarget(press, PRESS.effective(), now);
        }
    }

    fn moving(&self, now: Instant) -> bool {
        !self.hover.done(now) || !self.press.done(now)
    }
}

impl<Message, Theme, Renderer> Widget<Message, Theme, Renderer>
    for Halo<'_, Message, Theme, Renderer>
where
    Renderer: iced::advanced::Renderer,
{
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State {
            hover: Spring::rest(0.0),
            press: Spring::rest(0.0),
        })
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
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
        self.content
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
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );

        let now = match event {
            Event::Window(window::Event::RedrawRequested(now)) => *now,
            _ => Instant::now(),
        };
        let over = cursor.is_over(layout.bounds());
        let press = match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
            | Event::Touch(touch::Event::FingerPressed { .. })
                if over =>
            {
                Some(1.0)
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
            | Event::Touch(touch::Event::FingerLifted { .. } | touch::Event::FingerLost { .. }) => {
                Some(0.0)
            }
            _ if !over => Some(0.0),
            _ => None,
        };
        let state = tree.state.downcast_mut::<State>();
        state.aim(if over { 1.0 } else { 0.0 }, press, now);
        motion::next_frame(shell, state.moving(now), layout.bounds(), viewport);
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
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
        let now = Instant::now();
        let (hover, press) = (state.hover.value(now), state.press.value(now));
        let veil = self.hover * hover + (self.press - self.hover) * press;
        if veil > 0.001 {
            renderer.fill_quad(
                renderer::Quad {
                    bounds: layout.bounds(),
                    border: Border::default().rounded(self.radius),
                    ..Default::default()
                },
                self.color
                    .unwrap_or(style.text_color)
                    .scale_alpha(veil.clamp(0.0, 1.0)),
            );
        }
        self.content.as_widget().draw(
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
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, Message, Theme, Renderer> From<Halo<'a, Message, Theme, Renderer>>
    for Element<'a, Message, Theme, Renderer>
where
    Message: 'a,
    Theme: 'a,
    Renderer: iced::advanced::Renderer + 'a,
{
    fn from(halo: Halo<'a, Message, Theme, Renderer>) -> Self {
        Element::new(halo)
    }
}
