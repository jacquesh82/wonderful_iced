//! A dialog in the middle of the page, or a panel along an edge.
//!
//! ```
//! use iced::widget::{container, text};
//! use wonderful_iced::modal;
//!
//! #[derive(Clone)]
//! enum Message {
//!     Close,
//! }
//!
//! fn view(open: bool) -> iced::Element<'static, Message> {
//!     let dialog = container(text("Delete this file?")).padding(24);
//!     modal(open, text("The page"), dialog)
//!         .on_close(Message::Close)
//!         .into()
//! }
//! ```
//!
//! Put it at the root of the view: it covers the page it is given. While it is
//! open, the page no longer answers, and the focus stays in the dialog.

use std::time::Instant;

use iced::advanced::widget::operation::focusable;
use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer};
use iced::{
    Color, Element, Event, Length, Point, Rectangle, Size, Vector, keyboard, touch, window,
};

use crate::capture::Offscreen;
use crate::layer::{Layer, Look, layer};
use crate::motion::{Pace, Spring};

const COME: Pace = Pace::new(280, 0.0);
const LEAVE: Pace = Pace::new(180, 0.0);
/// Least room around the dialog, where a press closes it.
const MARGIN: f32 = 24.0;

/// Where the dialog stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Side {
    #[default]
    Center,
    /// Along an edge, over its whole length.
    Left,
    Right,
    Top,
    Bottom,
}

impl Side {
    /// Where the dialog comes from, and goes.
    fn away(self) -> Look {
        let (scale, offset) = match self {
            Self::Center => (0.95, Vector::new(0.0, 12.0)),
            Self::Left => (1.0, Vector::new(-80.0, 0.0)),
            Self::Right => (1.0, Vector::new(80.0, 0.0)),
            Self::Top => (1.0, Vector::new(0.0, -80.0)),
            Self::Bottom => (1.0, Vector::new(0.0, 80.0)),
        };
        Look {
            opacity: 0.0,
            blur: 0.0,
            scale,
            offset,
        }
    }

    fn limits(self, page: Size) -> layout::Limits {
        let room = Size::new(
            (page.width - MARGIN).max(0.0),
            (page.height - MARGIN).max(0.0),
        );
        let (least, most) = match self {
            Self::Center => (
                Size::ZERO,
                Size::new(
                    (room.width - MARGIN).max(0.0),
                    (room.height - MARGIN).max(0.0),
                ),
            ),
            Self::Left | Self::Right => (
                Size::new(0.0, page.height),
                Size::new(room.width, page.height),
            ),
            Self::Top | Self::Bottom => (
                Size::new(page.width, 0.0),
                Size::new(page.width, room.height),
            ),
        };
        layout::Limits::new(least, most)
    }

    fn place(self, page: Size, dialog: Size) -> Point {
        let (x, y) = (page.width - dialog.width, page.height - dialog.height);
        match self {
            Self::Center => Point::new((x / 2.0).round(), (y / 2.0).round()),
            Self::Left | Self::Top => Point::ORIGIN,
            Self::Right => Point::new(x, 0.0),
            Self::Bottom => Point::new(0.0, y),
        }
    }
}

pub struct Modal<'a, Message, Theme, Renderer> {
    page: Element<'a, Message, Theme, Renderer>,
    dialog: Layer<'a, Message, Theme, Renderer>,
    open: bool,
    side: Side,
    veil: Color,
    on_close: Option<Box<dyn Fn() -> Message + 'a>>,
}

/// `dialog` over `page` when `open`, and `page` alone otherwise. Give the dialog
/// in both cases: it must still be there to leave.
pub fn modal<'a, Message, Theme, Renderer>(
    open: bool,
    page: impl Into<Element<'a, Message, Theme, Renderer>>,
    dialog: impl Into<Element<'a, Message, Theme, Renderer>>,
) -> Modal<'a, Message, Theme, Renderer> {
    Modal {
        page: page.into(),
        dialog: layer(dialog).pace(if open { COME } else { LEAVE }),
        open,
        side: Side::Center,
        veil: Color::BLACK.scale_alpha(0.5),
        on_close: None,
    }
    .side(Side::Center)
}

impl<'a, Message, Theme, Renderer> Modal<'a, Message, Theme, Renderer> {
    /// Sent on Escape, or a press outside the dialog. Without it, only the
    /// dialog itself can close.
    pub fn on_close(mut self, message: Message) -> Self
    where
        Message: Clone + 'a,
    {
        self.on_close = Some(Box::new(move || message.clone()));
        self
    }

    pub fn side(mut self, side: Side) -> Self {
        self.side = side;
        let look = if self.open { Look::PLAIN } else { side.away() };
        self.dialog = self.dialog.look(look);
        self
    }

    /// Color laid on the page, its opacity included.
    pub fn veil(mut self, color: Color) -> Self {
        self.veil = color;
        self
    }
}

struct State {
    veil: Spring,
    /// The page has lost the focus to the dialog.
    alone: bool,
    /// Pressed outside the dialog, and not released yet.
    pressed: bool,
}

fn place(open: bool) -> f32 {
    if open { 1.0 } else { 0.0 }
}

/// The layouts of the page and of the dialog.
fn parts<'a>(layout: Layout<'a>) -> Option<(Layout<'a>, Layout<'a>)> {
    let mut parts = layout.children();
    parts.next().zip(parts.next())
}

impl<Message, Theme, Renderer> Widget<Message, Theme, Renderer>
    for Modal<'_, Message, Theme, Renderer>
where
    Renderer: Offscreen,
{
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State {
            veil: Spring::rest(place(self.open)),
            alone: false,
            pressed: false,
        })
    }

    fn children(&self) -> Vec<Tree> {
        vec![
            Tree::new(&self.page),
            Tree::new(&self.dialog as &dyn Widget<Message, Theme, Renderer>),
        ]
    }

    fn diff(&self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<State>();
        let to = place(self.open);
        if state.veil.target() != to {
            let pace = if self.open { COME } else { LEAVE };
            state.veil.retarget(to, pace.effective(), Instant::now());
        }
        if !self.open {
            state.alone = false;
            state.pressed = false;
        }
        let [page, dialog] = &mut tree.children[..] else {
            tree.children = self.children();
            return;
        };
        page.diff(&self.page);
        dialog.diff(&self.dialog as &dyn Widget<Message, Theme, Renderer>);
    }

    fn size(&self) -> Size<Length> {
        self.page.as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.page.as_widget().size_hint()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let page = self
            .page
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits);
        let size = page.size();
        let dialog = self
            .dialog
            .layout(&mut tree.children[1], renderer, &self.side.limits(size));
        let at = self.side.place(size, dialog.size());
        layout::Node::with_children(size, vec![page, dialog.move_to(at)])
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let Some((page, dialog)) = parts(layout) else {
            return;
        };
        // Tab goes round within the dialog.
        if self.open {
            self.dialog
                .operate(&mut tree.children[1], dialog, renderer, operation);
        } else {
            self.page
                .as_widget_mut()
                .operate(&mut tree.children[0], page, renderer, operation);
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
        let Some((page, dialog)) = parts(layout) else {
            return;
        };
        let state = tree.state.downcast_mut::<State>();
        let [page_tree, dialog_tree] = &mut tree.children[..] else {
            return;
        };

        self.dialog.update(
            dialog_tree,
            event,
            dialog,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );

        if self.open && !state.alone {
            state.alone = true;
            self.page.as_widget_mut().operate(
                page_tree,
                page,
                renderer,
                &mut focusable::unfocus::<()>(),
            );
        }
        // Under an open dialog, the page only keeps its own motions going.
        let page_cursor = if self.open {
            mouse::Cursor::Unavailable
        } else {
            cursor
        };
        if !self.open || matches!(event, Event::Window(_)) {
            self.page.as_widget_mut().update(
                page_tree,
                event,
                page,
                page_cursor,
                renderer,
                clipboard,
                shell,
                viewport,
            );
        }

        if self.open && !shell.is_event_captured() {
            let outside = cursor.is_over(layout.bounds()) && !cursor.is_over(dialog.bounds());
            let close = match event {
                Event::Keyboard(keyboard::Event::KeyPressed {
                    key: keyboard::Key::Named(keyboard::key::Named::Escape),
                    repeat: false,
                    ..
                }) => true,
                Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
                | Event::Touch(touch::Event::FingerPressed { .. }) => {
                    state.pressed = outside;
                    shell.capture_event();
                    false
                }
                Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
                | Event::Touch(touch::Event::FingerLifted { .. }) => {
                    std::mem::take(&mut state.pressed) && outside
                }
                Event::Mouse(mouse::Event::WheelScrolled { .. }) => {
                    shell.capture_event();
                    false
                }
                _ => false,
            };
            if close && let Some(message) = &self.on_close {
                shell.publish(message());
                shell.capture_event();
            }
        }
        if let Event::Window(window::Event::RedrawRequested(now)) = event
            && !state.veil.done(*now)
        {
            shell.request_redraw();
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
        let Some((page, dialog)) = parts(layout) else {
            return mouse::Interaction::default();
        };
        if self.open {
            self.dialog
                .mouse_interaction(&tree.children[1], dialog, cursor, viewport, renderer)
                // Not `None`, which would let what is under answer.
                .max(mouse::Interaction::Idle)
        } else {
            self.page.as_widget().mouse_interaction(
                &tree.children[0],
                page,
                cursor,
                viewport,
                renderer,
            )
        }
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
        let Some((page, dialog)) = parts(layout) else {
            return;
        };
        let under = if self.open {
            mouse::Cursor::Unavailable
        } else {
            cursor
        };
        self.page.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            page,
            under,
            viewport,
        );
        let veil = tree
            .state
            .downcast_ref::<State>()
            .veil
            .value(Instant::now());
        if let Some(clip) = layout.bounds().intersection(viewport)
            && (self.open || veil > 0.002)
        {
            renderer.with_layer(clip, |renderer| {
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: layout.bounds(),
                        ..Default::default()
                    },
                    self.veil.scale_alpha(veil.clamp(0.0, 1.0)),
                );
            });
            renderer.with_layer(clip, |renderer| {
                self.dialog.draw(
                    &tree.children[1],
                    renderer,
                    theme,
                    style,
                    dialog,
                    cursor,
                    &clip,
                );
            });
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
        let (page, dialog) = parts(layout)?;
        if self.open {
            self.dialog.overlay(
                &mut tree.children[1],
                dialog,
                renderer,
                viewport,
                translation,
            )
        } else {
            self.page.as_widget_mut().overlay(
                &mut tree.children[0],
                page,
                renderer,
                viewport,
                translation,
            )
        }
    }
}

impl<'a, Message, Theme, Renderer> From<Modal<'a, Message, Theme, Renderer>>
    for Element<'a, Message, Theme, Renderer>
where
    Message: 'a,
    Theme: 'a,
    Renderer: Offscreen,
{
    fn from(modal: Modal<'a, Message, Theme, Renderer>) -> Self {
        Element::new(modal)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture::tests::renderer;
    use crate::press::tests::{down, key, up};
    use iced::Theme;
    use iced::advanced::clipboard;
    use iced::keyboard::key::Named;
    use iced::widget::{column, container};

    #[derive(Debug, Clone, PartialEq)]
    enum Message {
        Page,
        Dialog,
        Close,
    }

    type View = Element<'static, Message, Theme, iced::Renderer>;

    /// A switch at the top left of the page, another one filling the dialog.
    fn view(open: bool) -> View {
        let page = container(column![crate::switch(false).on_toggle(|_| Message::Page)])
            .width(400)
            .height(300);
        let dialog = crate::switch(false).on_toggle(|_| Message::Dialog);
        modal(open, page, dialog).on_close(Message::Close).into()
    }

    struct Window {
        view: View,
        tree: Tree,
        node: layout::Node,
    }

    impl Window {
        fn new(open: bool) -> Self {
            let mut view = view(open);
            let mut tree = Tree::new(&view);
            let limits = layout::Limits::new(Size::ZERO, Size::new(400.0, 300.0));
            let node = view.as_widget_mut().layout(&mut tree, &renderer(), &limits);
            Self { view, tree, node }
        }

        fn send(&mut self, events: &[Event], at: Point) -> Vec<Message> {
            let mut messages = Vec::new();
            for event in events {
                self.view.as_widget_mut().update(
                    &mut self.tree,
                    event,
                    Layout::new(&self.node),
                    mouse::Cursor::Available(at),
                    &renderer(),
                    &mut clipboard::Null,
                    &mut Shell::new(&mut messages),
                    &Rectangle::with_size(Size::INFINITE),
                );
            }
            messages
        }

        fn focused(&mut self) -> usize {
            let mut count = focusable::count();
            self.view.as_widget_mut().operate(
                &mut self.tree,
                Layout::new(&self.node),
                &renderer(),
                &mut iced::advanced::widget::operation::black_box(&mut count),
            );
            match count.finish() {
                iced::advanced::widget::operation::Outcome::Some(count) => count.total,
                _ => 0,
            }
        }
    }

    const PAGE: Point = Point::new(10.0, 10.0);
    const DIALOG: Point = Point::new(200.0, 150.0);

    #[test]
    fn closed_only_the_page_answers() {
        let mut w = Window::new(false);
        assert_eq!(w.send(&[down(), up()], PAGE), [Message::Page]);
        assert_eq!(w.send(&[down(), up()], DIALOG), []);
        assert_eq!(w.send(&[key(Named::Escape)], PAGE), []);
    }

    #[test]
    fn open_only_the_dialog_answers() {
        let mut w = Window::new(true);
        assert_eq!(w.send(&[down(), up()], DIALOG), [Message::Dialog]);
        // Outside: it closes, and the page does not toggle.
        assert_eq!(w.send(&[down(), up()], PAGE), [Message::Close]);
        assert_eq!(w.send(&[key(Named::Escape)], DIALOG), [Message::Close]);
        // Pressed inside, released outside: a gesture taken back.
        assert_eq!(w.send(&[down()], DIALOG), []);
        assert_eq!(w.send(&[up()], PAGE), []);
    }

    #[test]
    fn the_focus_stays_in_the_dialog() {
        // One control on each side; only one can be reached at a time.
        assert_eq!(Window::new(true).focused(), 1);
        assert_eq!(Window::new(false).focused(), 1);
    }

    #[test]
    fn panels_take_the_length_of_their_edge() {
        let page = Size::new(400.0, 300.0);
        let panel = Side::Right.limits(page);
        assert_eq!(panel.min().height, 300.0);
        assert!(panel.max().width < 400.0);
        let at = Side::Right.place(page, Size::new(120.0, 300.0));
        assert_eq!(at, Point::new(280.0, 0.0));
        assert_eq!(
            Side::Bottom.place(page, Size::new(400.0, 80.0)),
            Point::new(0.0, 220.0)
        );
    }
}
