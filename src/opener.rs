//! An element that opens rows next to it, when pressed or from the keyboard:
//! what `menu` and `select` share.

use std::time::Instant;

use iced::advanced::overlay::Group;
use iced::advanced::widget::{Id, Operation, Tree, tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer};
use iced::{
    Border, Color, Element, Event, Font, Length, Padding, Point, Rectangle, Size, Vector, keyboard,
    window,
};

use crate::anchor::{AWAY, Anchored, Link, Place};
use crate::capture::{self, Kept, Offscreen};
use crate::layer::{self, Layer, Look};
use crate::list::time;
use crate::motion::{self, Pace, Spring};
use crate::pixels::{self, Pixels};
use crate::press::{By, Press};
use crate::rows::{self, Begin, LEAVE, Picking, Say, Writing};

const COME: Pace = Pace::new(170, 0.0);
const TURN: Pace = Pace::new(200, 0.0);
/// The arrow of a field, and the room before it.
const ARROW: f32 = 14.0;
const BEFORE: f32 = 10.0;

/// What the element is drawn with.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Face {
    pub background: Color,
    /// That of what is around when absent.
    pub text: Option<Color>,
    pub focus: Color,
    pub radius: f32,
}

pub(crate) struct Opener<'a, Message, Theme, Renderer> {
    pub face: Element<'a, Message, Theme, Renderer>,
    pub paint: Box<dyn Fn(&Theme) -> Face + 'a>,
    pub padding: Padding,
    pub width: Length,
    /// An arrow at the end, which turns as the rows open.
    pub arrow: bool,
    pub enabled: bool,
    pub id: Option<Id>,
    pub panel: Layer<'a, Say, Theme, Renderer>,
    pub place: Place,
    /// Highlighted as it opens; otherwise the first row, from the keyboard only.
    pub current: Option<usize>,
    pub pick: Box<dyn Fn(usize) -> Option<Message> + 'a>,
}

struct State {
    press: Press,
    open: bool,
    /// From 0, closed, to 1.
    turned: Spring,
    /// The panel was shown since it was last made.
    used: bool,
    link: Link,
    arrow: Kept,
}

impl State {
    fn turn(&mut self, open: bool, now: Instant) {
        let to = if open { 1.0 } else { 0.0 };
        if self.turned.target() != to {
            self.turned.retarget(to, TURN.effective(), now);
        }
    }

    fn close(&mut self, panel: &mut Tree, now: Instant) {
        if std::mem::take(&mut self.open) {
            layer::send_away(panel, AWAY, LEAVE, now);
        }
    }
}

/// An arrow pointing down, then up once turned.
fn arrow(scale: f32, turned: f32, color: Color) -> Pixels {
    let bend = (0.5 - turned) * 0.3 * ARROW;
    let middle = ARROW / 2.0;
    let (left, tip, right) = (
        Point::new(0.22 * ARROW, middle - bend),
        Point::new(middle, middle + bend),
        Point::new(0.78 * ARROW, middle - bend),
    );
    Pixels::paint(Size::new(ARROW, ARROW), scale, |p| {
        let distance = pixels::to_segment(p, left, tip).min(pixels::to_segment(p, tip, right));
        color.scale_alpha(((0.8 - distance) * scale + 0.5).clamp(0.0, 1.0))
    })
}

impl<Message, Theme, Renderer> Opener<'_, Message, Theme, Renderer>
where
    Renderer: Offscreen,
{
    fn hidden(&self) -> Tree {
        let mut tree = Tree::new(&self.panel as &dyn Widget<Say, Theme, Renderer>);
        layer::keep_away(&mut tree, AWAY);
        tree
    }
}

impl<Message, Theme, Renderer> Widget<Message, Theme, Renderer>
    for Opener<'_, Message, Theme, Renderer>
where
    Renderer: Offscreen,
{
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State {
            press: Press::new(),
            open: false,
            turned: Spring::rest(0.0),
            used: false,
            link: Link::default(),
            arrow: Kept::default(),
        })
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.face), self.hidden()]
    }

    fn diff(&self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<State>();
        let [face, panel] = &mut tree.children[..] else {
            tree.children = self.children();
            return;
        };
        face.diff(&self.face);
        panel.diff(&self.panel as &dyn Widget<Say, Theme, Renderer>);
        if !self.enabled {
            state.press.disable();
            state.close(panel, Instant::now());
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
        let mut padding = self.padding;
        if self.arrow {
            padding.right += BEFORE + ARROW;
        }
        layout::padded(limits, self.width, Length::Shrink, padding, |limits| {
            self.face
                .as_widget_mut()
                .layout(&mut tree.children[0], renderer, &limits.loose())
        })
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        if self.enabled {
            operation.focusable(
                self.id.as_ref(),
                layout.bounds(),
                &mut tree.state.downcast_mut::<State>().press,
            );
        }
        if let Some(face) = layout.children().next() {
            self.face
                .as_widget_mut()
                .operate(&mut tree.children[0], face, renderer, operation);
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
        use keyboard::key::Named;
        let state = tree.state.downcast_mut::<State>();
        let [face_tree, panel] = &mut tree.children[..] else {
            return;
        };
        if let Some(face) = layout.children().next() {
            self.face.as_widget_mut().update(
                face_tree, event, face, cursor, renderer, clipboard, shell, viewport,
            );
        }

        let now = time(event);
        let bounds = layout.bounds();
        let over = cursor.is_over(bounds);
        let mut by = state.press.update(event, over, self.enabled, now, shell);
        if let Event::Keyboard(keyboard::Event::KeyPressed {
            key: keyboard::Key::Named(Named::ArrowDown | Named::ArrowUp),
            ..
        }) = event
            && state.press.focused()
            && self.enabled
        {
            shell.capture_event();
            by = Some(By::Keyboard);
        }
        if let Some(by) = by.filter(|_| !state.open) {
            state.open = true;
            state.used = true;
            let begin = match (self.current, by) {
                (Some(n), _) => Begin::At(n),
                (None, By::Keyboard) => Begin::First,
                (None, By::Pointer) => Begin::Nowhere,
            };
            rows::begin(panel, begin);
            layer::bring(panel, Look::PLAIN, COME, now);
            shell.request_redraw();
        }

        if let Event::Window(window::Event::RedrawRequested(_)) = event {
            // Scrolled out of sight.
            if state.open && !bounds.intersects(viewport) {
                state.close(panel, now);
                shell.request_redraw();
            }
            state.turn(state.open, now);
            if state.used && !state.open && layer::at_rest(panel, now) {
                state.used = false;
                *panel = self.hidden();
            }
        }
        let moving = state.press.moving(now) || !state.turned.done(now);
        motion::next_frame(shell, moving, bounds, viewport);
    }

    fn mouse_interaction(
        &self,
        _tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &Renderer,
    ) -> mouse::Interaction {
        if self.enabled && cursor.is_over(layout.bounds()) {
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
        inherited: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_ref::<State>();
        let now = Instant::now();
        let paint = (self.paint)(theme);
        let alpha = if self.enabled { 1.0 } else { 0.45 };
        let text = paint.text.unwrap_or(inherited.text_color);
        let bounds = layout.bounds();
        let turned = state.turned.value(now).clamp(0.0, 1.0);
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
        let round = |more: f32| Border::default().rounded(paint.radius + more);
        if state.press.focused() {
            fill(
                bounds.expand(3.0),
                round(3.0).width(2.0).color(paint.focus),
                Color::TRANSPARENT,
            );
        }
        fill(bounds, round(0.0), paint.background.scale_alpha(alpha));
        let veil = 0.08 * state.press.hover(now).max(turned) + 0.06 * state.press.value(now);
        if veil > 0.0 {
            fill(bounds, round(0.0), text.scale_alpha(veil));
        }
        if let Some(face) = layout.children().next() {
            self.face.as_widget().draw(
                &tree.children[0],
                renderer,
                theme,
                &renderer::Style {
                    text_color: text.scale_alpha(alpha),
                },
                face,
                cursor,
                viewport,
            );
        }
        if self.arrow
            && let Some(clip) = bounds.intersection(viewport)
        {
            let scale = capture::scale();
            let [r, g, b, a] = text.into_linear();
            let handle = state
                .arrow
                .get(&[scale, turned, r, g, b, a], || arrow(scale, turned, text));
            let at = Point::new(
                bounds.x + bounds.width - self.padding.right - ARROW,
                bounds.center_y() - ARROW / 2.0,
            );
            let place = Rectangle::new(at, Size::new(ARROW, ARROW));
            capture::show(renderer, handle, place, clip, 0.7 * alpha);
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
        let state = tree.state.downcast_mut::<State>();
        let [face_tree, panel] = &mut tree.children[..] else {
            return None;
        };
        let under = layout.children().next().and_then(|face| {
            self.face
                .as_widget_mut()
                .overlay(face_tree, face, renderer, viewport, translation)
        });
        let shown = state.open || !layer::at_rest(panel, Instant::now());
        let panel = shown.then(|| {
            overlay::Element::new(Box::new(Picking {
                panel: Anchored {
                    block: &mut self.panel,
                    tree: panel,
                    link: &mut state.link,
                    anchor: layout.bounds() + translation,
                    place: self.place,
                    answers: state.open,
                    on_close: Some(&|| Say::Close),
                },
                open: &mut state.open,
                pick: &*self.pick,
            }))
        });
        match (under, panel) {
            (Some(under), Some(panel)) => Some(Group::with_children(vec![under, panel]).overlay()),
            (under, panel) => under.or(panel),
        }
    }
}

/// A text on one line, as wide as the widest of several.
pub(crate) struct Label {
    pub text: String,
    /// Softer than what is around.
    pub faint: bool,
    pub widest: Vec<String>,
    pub writing: Writing,
}

impl<Message, Theme, Renderer> Widget<Message, Theme, Renderer> for Label
where
    Renderer: iced::advanced::text::Renderer<Font = Font>,
{
    fn size(&self) -> Size<Length> {
        Size::new(Length::Shrink, Length::Shrink)
    }

    fn layout(
        &mut self,
        _tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let own = self.writing.measure(&self.text, renderer);
        let width = self
            .widest
            .iter()
            .map(|text| self.writing.measure(text, renderer).width)
            .fold(own.width, f32::max);
        let height = own.height.max(self.writing.measure("X", renderer).height);
        layout::Node::new(limits.resolve(Length::Shrink, Length::Shrink, Size::new(width, height)))
    }

    fn operate(
        &mut self,
        _tree: &mut Tree,
        layout: Layout<'_>,
        _renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        operation.text(None, layout.bounds(), &self.text);
    }

    fn draw(
        &self,
        _tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let Some(clip) = bounds.intersection(viewport) else {
            return;
        };
        let text = self
            .writing
            .text(self.text.clone(), bounds.size(), renderer);
        let alpha = if self.faint { 0.6 } else { 1.0 };
        renderer.with_layer(clip, |renderer| {
            renderer.fill_text(
                text,
                Point::new(bounds.x, bounds.center_y()),
                style.text_color.scale_alpha(alpha),
                // In software, iced only cuts a text when its limits go past
                // the layer.
                clip.expand(1.0),
            );
        });
    }
}
