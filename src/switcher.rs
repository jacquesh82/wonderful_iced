//! One content that gives way to another: pages, steps, a value and its editor.
//!
//! ```
//! use iced::widget::text;
//! use wonderful_iced::switcher;
//!
//! fn view(page: usize) -> iced::Element<'static, ()> {
//!     switcher(page, |page| text(format!("Page {page}")).into())
//!         .ordered()
//!         .into()
//! }
//! ```
//!
//! The key says what is shown. When it changes, what was shown leaves while the
//! new content comes in; only the latter answers, and gives the widget its size.
//!
//! iced has already dropped the former view by then. This is why the content is
//! given by a function: for a moment, it is asked for the key that leaves too,
//! and must still have something to show for it.

use std::cell::RefCell;
use std::time::Instant;

use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer};
use iced::{Element, Event, Length, Rectangle, Size, Vector, window};

use crate::capture::Offscreen;
use crate::layer::{self, Layer, Look, layer};
use crate::motion::Pace;

const COME: Pace = Pace::new(280, 0.0);
const LEAVE: Pace = Pace::new(160, 0.0);
/// How far contents move as they come and go.
const FAR: f32 = 36.0;

/// The way contents move: what leaves and what comes go the same way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Way {
    /// In place.
    #[default]
    Fade,
    Left,
    Right,
    Up,
    Down,
}

impl Way {
    fn away(self, offset: f32) -> Look {
        let (x, y) = match self {
            Self::Fade => (0.0, 0.0),
            Self::Left => (-offset, 0.0),
            Self::Right => (offset, 0.0),
            Self::Up => (0.0, -offset),
            Self::Down => (0.0, offset),
        };
        Look {
            opacity: 0.0,
            scale: if self == Self::Fade { 0.98 } else { 1.0 },
            offset: Vector::new(x, y),
            ..Look::PLAIN
        }
    }

    /// Where the new content starts from.
    fn before(self) -> Look {
        self.away(-FAR)
    }

    /// Where the former one goes.
    fn after(self) -> Look {
        self.away(FAR)
    }
}

type View<'a, K, Message, Theme, Renderer> =
    Box<dyn Fn(&K) -> Element<'a, Message, Theme, Renderer> + 'a>;

/// The way to go from one key to another.
type Ways<'a, K> = Box<dyn Fn(&K, &K) -> Way + 'a>;

pub struct Switcher<'a, K, Message, Theme, Renderer> {
    key: K,
    view: View<'a, K, Message, Theme, Renderer>,
    current: Layer<'a, Message, Theme, Renderer>,
    /// What leaves, made again for as long as it shows.
    former: RefCell<Option<Layer<'a, Message, Theme, Renderer>>>,
    way: Ways<'a, K>,
}

/// The content `view` gives for `key`.
pub fn switcher<'a, K, Message, Theme, Renderer>(
    key: K,
    view: impl Fn(&K) -> Element<'a, Message, Theme, Renderer> + 'a,
) -> Switcher<'a, K, Message, Theme, Renderer> {
    Switcher {
        current: layer(view(&key)).pace(COME),
        former: RefCell::new(None),
        key,
        view: Box::new(view),
        way: Box::new(|_, _| Way::Fade),
    }
}

impl<'a, K, Message, Theme, Renderer> Switcher<'a, K, Message, Theme, Renderer> {
    /// The way contents move, from the key that leaves and the one that comes.
    pub fn way(mut self, way: impl Fn(&K, &K) -> Way + 'a) -> Self {
        self.way = Box::new(way);
        self
    }

    /// For keys in a row, such as the number of a page: a greater one comes from
    /// the right, a lesser one from the left.
    pub fn ordered(self) -> Self
    where
        K: PartialOrd,
    {
        self.way(|from, to| if to > from { Way::Left } else { Way::Right })
    }
}

struct State<K> {
    key: K,
    /// The key of what leaves, whose tree is the second one.
    former: Option<K>,
}

impl<'a, K, Message, Theme, Renderer> Switcher<'a, K, Message, Theme, Renderer>
where
    Renderer: Offscreen,
{
    fn tree(content: &Layer<'a, Message, Theme, Renderer>) -> Tree {
        Tree::new(content as &dyn Widget<Message, Theme, Renderer>)
    }
}

impl<K, Message, Theme, Renderer> Widget<Message, Theme, Renderer>
    for Switcher<'_, K, Message, Theme, Renderer>
where
    K: Clone + PartialEq + 'static,
    Renderer: Offscreen,
{
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State<K>>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State {
            key: self.key.clone(),
            former: None,
        })
    }

    fn children(&self) -> Vec<Tree> {
        vec![Self::tree(&self.current)]
    }

    fn diff(&self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<State<K>>();
        let trees = &mut tree.children;
        if state.key != self.key {
            let now = Instant::now();
            let way = (self.way)(&state.key, &self.key);
            let back = state.former.as_ref() == Some(&self.key) && trees.len() == 2;
            if back {
                // It had not left yet: it turns back from where it is.
                trees.swap(0, 1);
            } else {
                trees.truncate(1);
                let mut new = Self::tree(&self.current);
                layer::keep_away(&mut new, way.before());
                trees.insert(0, new);
            }
            layer::bring(&mut trees[0], Look::PLAIN, COME, now);
            layer::send_away(&mut trees[1], way.after(), LEAVE, now);
            state.former = Some(std::mem::replace(&mut state.key, self.key.clone()));
        }
        trees[0].diff(&self.current as &dyn Widget<Message, Theme, Renderer>);
        let former = state.former.as_ref().map(|key| layer((self.view)(key)));
        if let (Some(former), Some(tree)) = (&former, trees.get_mut(1)) {
            tree.diff(former as &dyn Widget<Message, Theme, Renderer>);
        }
        self.former.replace(former);
    }

    fn size(&self) -> Size<Length> {
        self.current.size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.current.size_hint()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let mut trees = tree.children.iter_mut();
        let mut nodes = Vec::with_capacity(2);
        if let Some(tree) = trees.next() {
            nodes.push(self.current.layout(tree, renderer, limits));
        }
        if let (Some(former), Some(tree)) = (self.former.get_mut(), trees.next()) {
            nodes.push(former.layout(tree, renderer, limits));
        }
        let size = nodes.first().map_or(Size::ZERO, layout::Node::size);
        layout::Node::with_children(size, nodes)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        if let Some(place) = layout.children().next() {
            self.current
                .operate(&mut tree.children[0], place, renderer, operation);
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
        let mut parts = tree.children.iter_mut().zip(layout.children());
        if let Some((tree, place)) = parts.next() {
            self.current.update(
                tree, event, place, cursor, renderer, clipboard, shell, viewport,
            );
        }
        let Event::Window(window::Event::RedrawRequested(now)) = event else {
            return;
        };
        let gone = match (self.former.get_mut(), parts.next()) {
            (Some(former), Some((tree, place))) => {
                former.update(
                    tree,
                    event,
                    place,
                    mouse::Cursor::Unavailable,
                    renderer,
                    clipboard,
                    shell,
                    viewport,
                );
                layer::at_rest(tree, *now)
            }
            _ => false,
        };
        if gone {
            tree.children.truncate(1);
            tree.state.downcast_mut::<State<K>>().former = None;
            self.former.replace(None);
            shell.invalidate_layout();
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
        let Some(place) = layout.children().next() else {
            return mouse::Interaction::default();
        };
        self.current
            .mouse_interaction(&tree.children[0], place, cursor, viewport, renderer)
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
        let mut parts = tree.children.iter().zip(layout.children());
        let current = parts.next();
        if let (Some(former), Some((tree, place))) = (&*self.former.borrow(), parts.next()) {
            former.draw(
                tree,
                renderer,
                theme,
                style,
                place,
                mouse::Cursor::Unavailable,
                viewport,
            );
        }
        if let Some((tree, place)) = current {
            self.current
                .draw(tree, renderer, theme, style, place, cursor, viewport);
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
        self.current.overlay(
            &mut tree.children[0],
            layout.children().next()?,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, K, Message, Theme, Renderer> From<Switcher<'a, K, Message, Theme, Renderer>>
    for Element<'a, Message, Theme, Renderer>
where
    K: Clone + PartialEq + 'static,
    Message: 'a,
    Theme: 'a,
    Renderer: Offscreen,
{
    fn from(switcher: Switcher<'a, K, Message, Theme, Renderer>) -> Self {
        Element::new(switcher)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anchor::tests::{Window, frame, pixel};
    use crate::press::tests::{down, up};
    use iced::widget::{Space, column, container, text_input};
    use iced::{Color, Point, Theme};
    use std::rc::Rc;

    type View = Element<'static, usize, Theme, iced::Renderer>;
    type Asked = Rc<RefCell<Vec<usize>>>;

    const AT: Point = Point::new(10.0, 10.0);
    const COLORS: [Color; 3] = [
        Color::from_rgb(1.0, 0.0, 0.0),
        Color::from_rgb(0.0, 1.0, 0.0),
        Color::from_rgb(0.0, 0.0, 1.0),
    ];

    /// A switch, over a block whose color and height tell the page.
    fn view(page: usize, asked: &Asked) -> View {
        let asked = asked.clone();
        let page = switcher(page, move |page| {
            let page = *page;
            asked.borrow_mut().push(page);
            let block = Space::new().width(100).height(40.0 * (page + 1) as f32);
            column![
                crate::switch(false).on_toggle(move |_| page),
                container(block)
                    .style(move |_| container::Style::default().background(COLORS[page])),
            ]
            .into()
        });
        column![page.ordered(), crate::switch(false).on_toggle(|_| 9)].into()
    }

    #[test]
    fn only_what_comes_answers_from_the_start() {
        let asked = Asked::default();
        let mut w = Window::new();
        let click = [down(), up()];
        assert_eq!(w.send(view(0, &asked), &click, AT), [0]);
        assert_eq!(w.send(view(1, &asked), &click, AT), [1]);
        // It has its size at once: 22 + 80, then what follows.
        let after = Point::new(10.0, 110.0);
        assert_eq!(w.send(view(1, &asked), &click, after), [9]);
        // One switch in the page, and the one that follows.
        w.focus(view(1, &asked), 1);
        assert_eq!(w.focused(view(1, &asked)), Some(1));
    }

    #[test]
    fn what_leaves_is_asked_for_until_it_has_left() {
        let asked = Asked::default();
        let mut w = Window::new();
        w.send(view(0, &asked), &[frame()], AT);
        assert_eq!(asked.take(), [0]);
        w.send(view(1, &asked), &[frame()], AT);
        assert_eq!(asked.take(), [1, 0]);
        let seen = w.rest(|| view(1, &asked));
        assert_eq!(pixel(&seen, 50, 90), [0, 255, 0]);
        asked.take();
        w.send(view(1, &asked), &[frame()], AT);
        assert_eq!(asked.take(), [1]);
    }

    #[test]
    fn in_a_hurry_only_the_last_two_show() {
        let asked = Asked::default();
        let mut w = Window::new();
        w.send(view(0, &asked), &[frame()], AT);
        w.send(view(1, &asked), &[frame()], AT);
        asked.take();
        w.send(view(2, &asked), &[frame()], AT);
        assert_eq!(asked.take(), [2, 1]);
        let seen = w.rest(|| view(2, &asked));
        assert_eq!(pixel(&seen, 50, 130), [0, 0, 255]);
    }

    #[test]
    fn what_turns_back_has_kept_its_state() {
        let view = |page: usize| -> View {
            switcher(page, |page| {
                let field: View = text_input("", "").on_input(|_| 0).into();
                if *page == 0 {
                    field
                } else {
                    Space::new().into()
                }
            })
            .into()
        };
        let mut w = Window::new();
        w.focus(view(0), 0);
        w.send(view(1), &[frame()], AT);
        assert_eq!(w.focused(view(1)), None);
        w.send(view(0), &[frame()], AT);
        assert_eq!(w.focused(view(0)), Some(0));
        // Once it has left, it starts afresh.
        w.rest(|| view(1));
        assert_eq!(w.focused(view(0)), None);
    }

    #[test]
    fn both_go_the_same_way() {
        for way in [Way::Left, Way::Right, Way::Up, Way::Down] {
            let (before, after) = (way.before().offset, way.after().offset);
            assert_eq!(before, after * -1.0);
            assert_ne!(before, after);
        }
        // A greater key comes from the right, and goes left.
        let ordered = switcher(1, |_| -> View { Space::new().into() }).ordered();
        assert_eq!((ordered.way)(&0, &1), Way::Left);
        assert!(Way::Left.before().offset.x > 0.0);
        assert_eq!((ordered.way)(&2, &1), Way::Right);
    }
}
