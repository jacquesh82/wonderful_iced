//! A switch: the knob slides on a spring and stretches while pressed.
//!
//! It toggles on release, like a button: leaving before releasing cancels.
//! From the keyboard, it takes focus and toggles on Space or Enter.

use std::time::Instant;

use iced::advanced::widget::{Id, Operation, Tree, tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, mouse, renderer};
use iced::{Border, Color, Element, Event, Length, Point, Rectangle, Size, Theme, window};

use crate::mix;
use crate::motion::{self, Pace, Spring};
use crate::press::Press;

const SLIDE: Pace = Pace::new(220, 0.22);
/// Gap between the knob and the edge of the track.
const PAD: f32 = 2.0;
/// Share of its diameter by which the knob stretches while pressed.
const STRETCH: f32 = 0.22;

/// Colors of a switch.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Style {
    pub track_off: Color,
    pub track_on: Color,
    pub knob_off: Color,
    pub knob_on: Color,
    /// Keyboard focus ring.
    pub focus: Color,
}

impl Style {
    /// Colors taken from the iced theme palette. When off, the track sits
    /// between background and text, so the knob shows in light and dark alike
    /// (3:1, the WCAG threshold for a control).
    pub fn from_theme(theme: &Theme) -> Self {
        let p = theme.extended_palette();
        let base = p.background.base;
        Self {
            track_off: mix(base.color, base.text, 0.45),
            track_on: p.primary.base.color,
            knob_off: if p.is_dark { base.text } else { base.color },
            knob_on: p.primary.base.text,
            focus: p.primary.base.color,
        }
    }
}

pub struct Switch<'a, Message> {
    on: bool,
    on_toggle: Option<Box<dyn Fn(bool) -> Message + 'a>>,
    height: f32,
    id: Option<Id>,
    style: Box<dyn Fn(&Theme) -> Style + 'a>,
}

/// A switch in the `on` state; disabled until [`Switch::on_toggle`] is
/// given.
pub fn switch<'a, Message>(on: bool) -> Switch<'a, Message> {
    Switch {
        on,
        on_toggle: None,
        height: 22.0,
        id: None,
        style: Box::new(Style::from_theme),
    }
}

impl<'a, Message> Switch<'a, Message> {
    pub fn on_toggle(mut self, f: impl Fn(bool) -> Message + 'a) -> Self {
        self.on_toggle = Some(Box::new(f));
        self
    }

    pub fn height(mut self, height: f32) -> Self {
        self.height = height.max(3.0 * PAD);
        self
    }

    pub fn id(mut self, id: impl Into<Id>) -> Self {
        self.id = Some(id.into());
        self
    }

    pub fn style(mut self, style: impl Fn(&Theme) -> Style + 'a) -> Self {
        self.style = Box::new(style);
        self
    }

    /// The knob within `track`, at progress `slide`, stretched by `press`.
    /// Bounce never takes it out of the track.
    fn knob(&self, track: Rectangle, slide: f32, press: f32) -> Rectangle {
        let side = track.height - 2.0 * PAD;
        let width = side * (1.0 + STRETCH * press.clamp(0.0, 1.0));
        let travel = track.width - 2.0 * PAD - width;
        let x = (PAD + travel * slide).clamp(PAD / 2.0, track.width - width - PAD / 2.0);
        Rectangle::new(
            Point::new(track.x + x, track.y + PAD),
            Size::new(width, side),
        )
    }
}

struct State {
    slide: Spring,
    press: Press,
}

fn place(on: bool) -> f32 {
    if on { 1.0 } else { 0.0 }
}

impl<Message, Renderer> Widget<Message, Theme, Renderer> for Switch<'_, Message>
where
    Renderer: iced::advanced::Renderer,
{
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State {
            slide: Spring::rest(place(self.on)),
            press: Press::new(),
        })
    }

    fn diff(&self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<State>();
        let to = place(self.on);
        if state.slide.target() != to {
            state.slide.retarget(to, SLIDE.effective(), Instant::now());
        }
        if self.on_toggle.is_none() {
            state.press.disable();
        }
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Shrink, Length::Shrink)
    }

    fn layout(
        &mut self,
        _tree: &mut Tree,
        _renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::atomic(limits, self.height * 1.75, self.height)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        _renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        if self.on_toggle.is_some() {
            operation.focusable(
                self.id.as_ref(),
                layout.bounds(),
                &mut tree.state.downcast_mut::<State>().press,
            );
        }
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<State>();
        let now = match event {
            Event::Window(window::Event::RedrawRequested(now)) => *now,
            _ => Instant::now(),
        };
        let over = cursor.is_over(layout.bounds());
        let enabled = self.on_toggle.is_some();
        if state
            .press
            .update(event, over, enabled, now, shell)
            .is_some()
            && let Some(f) = &self.on_toggle
        {
            shell.publish(f(!self.on));
        }
        let moving = !state.slide.done(now) || state.press.moving(now);
        motion::next_frame(shell, moving, layout.bounds(), viewport);
    }

    fn mouse_interaction(
        &self,
        _tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &Renderer,
    ) -> mouse::Interaction {
        if self.on_toggle.is_some() && cursor.is_over(layout.bounds()) {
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
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_ref::<State>();
        let now = Instant::now();
        let slide = state.slide.value(now);
        let style = (self.style)(theme);
        let alpha = if self.on_toggle.is_some() { 1.0 } else { 0.45 };
        let track = layout.bounds();
        let mut pill = |bounds: Rectangle, border: Border, color: Color| {
            renderer.fill_quad(
                renderer::Quad {
                    bounds,
                    border: border.rounded(bounds.height / 2.0),
                    ..Default::default()
                },
                color.scale_alpha(alpha),
            );
        };

        if state.press.focused() {
            pill(
                track.expand(3.0),
                Border::default().width(2.0).color(style.focus),
                Color::TRANSPARENT,
            );
        }
        pill(
            track,
            Border::default(),
            mix(style.track_off, style.track_on, slide),
        );
        pill(
            self.knob(track, slide, state.press.value(now)),
            Border::default(),
            mix(style.knob_off, style.knob_on, slide),
        );
    }
}

impl<'a, Message, Renderer> From<Switch<'a, Message>> for Element<'a, Message, Theme, Renderer>
where
    Message: 'a,
    Renderer: iced::advanced::Renderer + 'a,
{
    fn from(switch: Switch<'a, Message>) -> Self {
        Element::new(switch)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::press::tests::{Dyn, down, key, play, tree, up};
    use iced::advanced::widget::operation::Focusable;
    use iced::keyboard::key::Named;

    const SIZE: Size = Size::new(38.5, 22.0);
    const IN: Point = Point::new(10.0, 10.0);
    const OUT: Point = Point::new(300.0, 300.0);

    #[test]
    fn toggles_on_release_and_cancels_outside() {
        let mut s = switch(false).on_toggle(|on| on);
        let w: &mut Dyn<'_, bool, ()> = &mut s;
        let mut t = tree(w);
        assert_eq!(play(w, &mut t, &(), SIZE, &[(down(), IN)]), []);
        assert_eq!(play(w, &mut t, &(), SIZE, &[(up(), IN)]), [true]);
        assert_eq!(play(w, &mut t, &(), SIZE, &[(down(), IN), (up(), OUT)]), []);
        // A release without a press here toggles nothing.
        assert_eq!(play(w, &mut t, &(), SIZE, &[(down(), OUT), (up(), IN)]), []);
    }

    #[test]
    fn disabled_it_does_not_answer() {
        let mut s = switch::<bool>(false);
        let w: &mut Dyn<'_, bool, ()> = &mut s;
        let mut t = tree(w);
        assert_eq!(play(w, &mut t, &(), SIZE, &[(down(), IN), (up(), IN)]), []);
    }

    #[test]
    fn the_keyboard_toggles_it_only_with_focus() {
        let mut s = switch(true).on_toggle(|on| on);
        let w: &mut Dyn<'_, bool, ()> = &mut s;
        let mut t = tree(w);
        assert_eq!(play(w, &mut t, &(), SIZE, &[(key(Named::Space), OUT)]), []);
        t.state.downcast_mut::<State>().press.focus();
        assert_eq!(
            play(w, &mut t, &(), SIZE, &[(key(Named::Space), OUT)]),
            [false]
        );
    }

    #[test]
    fn the_knob_shows_on_its_track() {
        for theme in [Theme::Light, Theme::Dark] {
            let s = Style::from_theme(&theme);
            for (state, a, b) in [
                ("off", s.track_off, s.knob_off),
                ("on", s.track_on, s.knob_on),
            ] {
                let c = a.relative_contrast(b);
                assert!(c >= 3.0, "{theme} {state}: {c:.2}");
            }
        }
    }

    #[test]
    fn the_knob_stays_within_the_track() {
        let s = switch::<bool>(true);
        let track = Rectangle::new(Point::new(5.0, 5.0), Size::new(38.5, 22.0));
        for slide in [-0.3, 0.0, 0.5, 1.0, 1.3] {
            for press in [0.0, 1.0] {
                let k = s.knob(track, slide, press);
                assert!(k.x >= track.x, "{slide} {press}");
                assert!(k.x + k.width <= track.x + track.width, "{slide} {press}");
            }
        }
    }
}
