//! What every control shares: held by the pointer, or focused by the keyboard.

use std::time::Instant;

use iced::advanced::Shell;
use iced::advanced::mouse;
use iced::advanced::widget::operation;
use iced::{Event, keyboard, touch};

use crate::motion::{Pace, Spring};

const PRESS: Pace = Pace::new(120, 0.0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum By {
    Pointer,
    Keyboard,
}

pub(crate) struct Press {
    spring: Spring,
    pressed: bool,
    focused: bool,
}

impl Press {
    pub fn new() -> Self {
        Self {
            spring: Spring::rest(0.0),
            pressed: false,
            focused: false,
        }
    }

    /// From 0 to 1 while held.
    pub fn value(&self, now: Instant) -> f32 {
        self.spring.value(now)
    }

    pub fn moving(&self, now: Instant) -> bool {
        !self.spring.done(now)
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

    /// Disabled on the way: no longer held nor focused.
    pub fn disable(&mut self) {
        self.focused = false;
        self.hold(false, Instant::now());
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

    /// Steps asked by the arrow keys: −1, 1, or 0.
    pub fn arrows<Message>(&self, event: &Event, shell: &mut Shell<'_, Message>) -> i32 {
        use keyboard::key::Named;
        let Event::Keyboard(keyboard::Event::KeyPressed {
            key: keyboard::Key::Named(key),
            ..
        }) = event
        else {
            return 0;
        };
        let step = match key {
            Named::ArrowLeft | Named::ArrowDown => -1,
            Named::ArrowRight | Named::ArrowUp => 1,
            _ => return 0,
        };
        if !self.focused {
            return 0;
        }
        shell.capture_event();
        step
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

    pub fn key(key: keyboard::key::Named) -> Event {
        let key = keyboard::Key::Named(key);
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
