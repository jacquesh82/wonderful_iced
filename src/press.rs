//! What every control shares: under the pointer, held by it, or focused by the
//! keyboard.

use std::time::Instant;

use iced::advanced::Shell;
use iced::advanced::mouse;
use iced::advanced::widget::operation;
use iced::{Event, keyboard, touch, window};

use crate::motion::{Pace, Spring};

const PRESS: Pace = Pace::new(120, 0.0);
const HOVER: Pace = Pace::new(160, 0.0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum By {
    Pointer,
    Keyboard,
}

/// Where a key sends the choice or the value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Go {
    /// −1 or 1.
    Step(i8),
    First,
    Last,
}

pub(crate) struct Press {
    spring: Spring,
    pressed: bool,
    hover: Spring,
    hovered: bool,
    focused: bool,
}

impl Press {
    pub fn new() -> Self {
        Self {
            spring: Spring::rest(0.0),
            pressed: false,
            hover: Spring::rest(0.0),
            hovered: false,
            focused: false,
        }
    }

    /// From 0 to 1 while held.
    pub fn value(&self, now: Instant) -> f32 {
        self.spring.value(now)
    }

    pub fn moving(&self, now: Instant) -> bool {
        !self.spring.done(now) || !self.hover.done(now)
    }

    /// From 0 to 1 while the pointer is over it.
    pub fn hover(&self, now: Instant) -> f32 {
        self.hover.value(now).clamp(0.0, 1.0)
    }

    pub fn hovered(&self) -> bool {
        self.hovered
    }

    pub fn pressed(&self) -> bool {
        self.pressed
    }

    pub fn focused(&self) -> bool {
        self.focused
    }

    fn hold(&mut self, pressed: bool, now: Instant) {
        if self.pressed != pressed {
            self.pressed = pressed;
            let to = if pressed { 1.0 } else { 0.0 };
            self.spring.retarget(to, PRESS.effective(), now);
        }
    }

    fn light(&mut self, hovered: bool, now: Instant) {
        if self.hovered != hovered {
            self.hovered = hovered;
            let to = if hovered { 1.0 } else { 0.0 };
            self.hover.retarget(to, HOVER.effective(), now);
        }
    }

    /// Disabled on the way: no longer held, lit nor focused.
    pub fn disable(&mut self) {
        let now = Instant::now();
        self.focused = false;
        self.hold(false, now);
        self.light(false, now);
    }

    /// Does not answer for now: no longer held nor lit, but it keeps the focus.
    pub fn dim(&mut self, now: Instant) {
        self.hold(false, now);
        self.light(false, now);
    }

    /// Follows an event; says what activated the control, on release: leaving
    /// before releasing cancels.
    pub fn update<Message>(
        &mut self,
        event: &Event,
        over: bool,
        enabled: bool,
        now: Instant,
        shell: &mut Shell<'_, Message>,
    ) -> Option<By> {
        match event {
            Event::Mouse(mouse::Event::CursorMoved { .. }) => self.light(over && enabled, now),
            // A finger leaves no pointer behind.
            Event::Mouse(mouse::Event::CursorLeft) | Event::Touch(_) => self.light(false, now),
            // It may have moved away from a still pointer.
            Event::Window(window::Event::RedrawRequested(_)) if !over => self.light(false, now),
            _ => {}
        }
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
            | Event::Touch(touch::Event::FingerPressed { .. }) => {
                // The ring is for the keyboard only.
                if self.focused {
                    self.focused = false;
                    shell.request_redraw();
                }
                if over && enabled {
                    self.hold(true, now);
                    shell.capture_event();
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
            | Event::Touch(touch::Event::FingerLifted { .. })
                if self.pressed =>
            {
                self.hold(false, now);
                shell.capture_event();
                return (over && enabled).then_some(By::Pointer);
            }
            Event::Touch(touch::Event::FingerLost { .. }) => self.hold(false, now),
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: keyboard::Key::Named(keyboard::key::Named::Space | keyboard::key::Named::Enter),
                repeat: false,
                ..
            }) if self.focused && enabled => {
                shell.capture_event();
                return Some(By::Keyboard);
            }
            _ => {}
        }
        None
    }

    /// What the arrows, Home and End ask for, with the focus.
    pub fn travel<Message>(&self, event: &Event, shell: &mut Shell<'_, Message>) -> Option<Go> {
        use keyboard::key::Named;
        let Event::Keyboard(keyboard::Event::KeyPressed {
            key: keyboard::Key::Named(key),
            ..
        }) = event
        else {
            return None;
        };
        let go = match key {
            Named::ArrowLeft | Named::ArrowDown => Go::Step(-1),
            Named::ArrowRight | Named::ArrowUp => Go::Step(1),
            Named::Home => Go::First,
            Named::End => Go::Last,
            _ => return None,
        };
        if !self.focused {
            return None;
        }
        shell.capture_event();
        Some(go)
    }
}

impl operation::Focusable for Press {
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

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use iced::advanced::layout::{self, Layout};
    use iced::advanced::widget::Tree;
    use iced::advanced::{Widget, clipboard};
    use iced::{Point, Rectangle, Size, Theme};

    pub type Dyn<'a, Message, Renderer> = dyn Widget<Message, Theme, Renderer> + 'a;

    pub fn down() -> Event {
        Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
    }

    pub fn up() -> Event {
        Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
    }

    pub fn moved(to: Point) -> Event {
        Event::Mouse(mouse::Event::CursorMoved { position: to })
    }

    #[test]
    fn it_lights_under_the_pointer_only() {
        let mut press = Press::new();
        let mut messages: Vec<()> = Vec::new();
        let frame = || Event::Window(window::Event::RedrawRequested(Instant::now()));
        let finger = Event::Touch(touch::Event::FingerLifted {
            id: touch::Finger(0),
            position: Point::ORIGIN,
        });
        for (event, over, enabled, lit) in [
            (moved(Point::ORIGIN), true, true, true),
            (frame(), true, true, true),
            // Scrolled away under a still pointer.
            (frame(), false, true, false),
            (moved(Point::ORIGIN), true, false, false),
            (moved(Point::ORIGIN), true, true, true),
            (Event::Mouse(mouse::Event::CursorLeft), false, true, false),
            (moved(Point::ORIGIN), true, true, true),
            (finger, true, true, false),
        ] {
            let mut shell = Shell::new(&mut messages);
            press.update(&event, over, enabled, Instant::now(), &mut shell);
            assert_eq!(press.hovered(), lit, "{event:?}");
        }
    }

    pub fn key(key: keyboard::key::Named) -> Event {
        pressed(keyboard::Key::Named(key))
    }

    pub fn letter(letter: &str) -> Event {
        pressed(keyboard::Key::Character(letter.into()))
    }

    fn pressed(key: keyboard::Key) -> Event {
        Event::Keyboard(keyboard::Event::KeyPressed {
            key: key.clone(),
            modified_key: key,
            physical_key: keyboard::key::Physical::Code(keyboard::key::Code::Space),
            location: keyboard::Location::Standard,
            modifiers: keyboard::Modifiers::empty(),
            text: None,
            repeat: false,
        })
    }

    pub fn tree<Message, Renderer: iced::advanced::Renderer>(
        widget: &Dyn<'_, Message, Renderer>,
    ) -> Tree {
        Tree {
            tag: widget.tag(),
            state: widget.state(),
            children: widget.children(),
        }
    }

    /// Sends events to a widget of a given size, returns its messages.
    pub fn play<Message, Renderer: iced::advanced::Renderer>(
        widget: &mut Dyn<'_, Message, Renderer>,
        tree: &mut Tree,
        renderer: &Renderer,
        size: Size,
        events: &[(Event, Point)],
    ) -> Vec<Message> {
        let node = layout::Node::new(size);
        let mut messages = Vec::new();
        for (event, at) in events {
            widget.update(
                tree,
                event,
                Layout::new(&node),
                mouse::Cursor::Available(*at),
                renderer,
                &mut clipboard::Null,
                &mut Shell::new(&mut messages),
                &Rectangle::with_size(Size::INFINITE),
            );
        }
        messages
    }
}
