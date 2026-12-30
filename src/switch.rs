//! A switch: the knob slides on a spring and stretches while pressed.
//!
//! It toggles on release, like a button: leaving before releasing cancels.
//! From the keyboard, it takes focus and toggles on Space or Enter.

use std::time::Instant;

use iced::advanced::widget::{Id, Operation, Tree, operation, tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, mouse, renderer};
use iced::{
    Border, Color, Element, Event, Length, Point, Rectangle, Size, Theme, keyboard, touch, window,
};

use crate::mix;
use crate::motion::{Pace, Spring};

const SLIDE: Pace = Pace::new(220, 0.22);
const PRESS: Pace = Pace::new(120, 0.0);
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
    press: Spring,
    pressed: bool,
    focused: bool,
}

impl State {
    fn press(&mut self, pressed: bool, now: Instant) {
        self.pressed = pressed;
        self.press
            .retarget(if pressed { 1.0 } else { 0.0 }, PRESS.effective(), now);
    }
}

impl operation::Focusable for State {
    fn is_focused(&self) -> bool {
        self.focused
    }
    fn focus(&mut self) {
        self.focused = true;
    }
    fn unfocus(&mut self) {
        self.focused = false;
    }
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
            press: Spring::rest(0.0),
            pressed: false,
            focused: false,
        })
    }

    fn diff(&self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<State>();
        let to = place(self.on);
        if state.slide.target() != to {
            state.slide.retarget(to, SLIDE.effective(), Instant::now());
        }
        // Disabled on the way, it is no longer held.
        if self.on_toggle.is_none() {
            state.focused = false;
            if state.pressed {
                state.press(false, Instant::now());
            }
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
                tree.state.downcast_mut::<State>(),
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
        _viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<State>();
        let over = cursor.is_over(layout.bounds());
        let mut now = Instant::now();

        match event {
            Event::Window(window::Event::RedrawRequested(at)) => now = *at,
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
            | Event::Touch(touch::Event::FingerPressed { .. }) => {
                // The ring is for the keyboard only.
                if state.focused {
                    state.focused = false;
                    shell.request_redraw();
                }
                if over && self.on_toggle.is_some() {
                    state.press(true, now);
                    shell.capture_event();
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
            | Event::Touch(touch::Event::FingerLifted { .. })
                if state.pressed =>
            {
                state.press(false, now);
                if over && let Some(f) = &self.on_toggle {
                    shell.publish(f(!self.on));
                }
                shell.capture_event();
            }
            Event::Touch(touch::Event::FingerLost { .. }) if state.pressed => {
                state.press(false, now);
            }
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: keyboard::Key::Named(keyboard::key::Named::Space | keyboard::key::Named::Enter),
                repeat: false,
                ..
            }) if state.focused => {
                if let Some(f) = &self.on_toggle {
                    shell.publish(f(!self.on));
                    shell.capture_event();
                }
            }
            _ => {}
        }

        if !state.slide.done(now) || !state.press.done(now) {
            shell.request_redraw();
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

        if state.focused {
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
    use iced::advanced::clipboard;

    type Dyn<'a> = dyn Widget<bool, Theme, ()> + 'a;

    const IN: Point = Point::new(10.0, 10.0);
    const OUT: Point = Point::new(300.0, 300.0);

    /// Sends events to the switch, returns the published messages.
    fn play(widget: &mut Dyn<'_>, tree: &mut Tree, events: &[(Event, Point)]) -> Vec<bool> {
        let node = layout::Node::new(Size::new(38.5, 22.0));
        let mut messages = Vec::new();
        for (event, at) in events {
            widget.update(
                tree,
                event,
                Layout::new(&node),
                mouse::Cursor::Available(*at),
                &(),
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
            children: Vec::new(),
        }
    }

    fn down() -> Event {
        Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
    }

    fn up() -> Event {
        Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
    }

    #[test]
    fn toggles_on_release_and_cancels_outside() {
        let mut s = switch(false).on_toggle(|on| on);
        let w: &mut Dyn<'_> = &mut s;
        let mut t = tree(w);
        assert_eq!(play(w, &mut t, &[(down(), IN)]), []);
        assert_eq!(play(w, &mut t, &[(up(), IN)]), [true]);
        assert_eq!(play(w, &mut t, &[(down(), IN), (up(), OUT)]), []);
        // A release without a press here toggles nothing.
        assert_eq!(play(w, &mut t, &[(down(), OUT), (up(), IN)]), []);
    }

    #[test]
    fn disabled_it_does_not_answer() {
        let mut s = switch::<bool>(false);
        let w: &mut Dyn<'_> = &mut s;
        let mut t = tree(w);
        assert_eq!(play(w, &mut t, &[(down(), IN), (up(), IN)]), []);
    }

    #[test]
    fn the_keyboard_toggles_it_only_with_focus() {
        let space = || {
            let key = keyboard::Key::Named(keyboard::key::Named::Space);
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: key.clone(),
                modified_key: key,
                physical_key: keyboard::key::Physical::Code(keyboard::key::Code::Space),
                location: keyboard::Location::Standard,
                modifiers: keyboard::Modifiers::empty(),
                text: None,
                repeat: false,
            })
        };
        let mut s = switch(true).on_toggle(|on| on);
        let w: &mut Dyn<'_> = &mut s;
        let mut t = tree(w);
        assert_eq!(play(w, &mut t, &[(space(), OUT)]), []);
        operation::Focusable::focus(t.state.downcast_mut::<State>());
        assert_eq!(play(w, &mut t, &[(space(), OUT)]), [false]);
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
