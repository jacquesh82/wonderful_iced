//! A column whose rows slide to their new place.
//!
//! Each row has a key. When rows are added, removed or sorted, those that stay
//! slide, and new ones come in. A row removed from the view is gone at once; to
//! see it leave, fade it first, and remove it at the end:
//!
//! ```
//! use iced::widget::text;
//! use wonderful_iced::{layer, list};
//!
//! #[derive(Clone)]
//! enum Message {
//!     Remove(u32),
//! }
//!
//! struct Task {
//!     id: u32,
//!     name: String,
//!     done: bool,
//! }
//!
//! fn view(tasks: &[Task]) -> iced::Element<'_, Message> {
//!     list(tasks.iter().map(|task| {
//!         let row = layer(text(&task.name))
//!             .opacity(if task.done { 0.0 } else { 1.0 })
//!             .on_end(Message::Remove(task.id));
//!         (task.id, row)
//!     }))
//!     .spacing(8)
//!     .into()
//! }
//! ```
//!
//! `on_end` is also sent when a row comes back: check that it is still to be
//! removed.

use std::hash::Hash;
use std::time::Instant;

use iced::advanced::overlay::Group;
use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer};
use iced::{Element, Event, Length, Pixels, Point, Rectangle, Size, Vector, window};

use crate::capture::Offscreen;
use crate::keyed::{self, Kept};
use crate::layer::{Layer, appear};
use crate::motion;

pub struct List<'a, K, Message, Theme, Renderer> {
    rows: Vec<(K, Layer<'a, Message, Theme, Renderer>)>,
    spacing: f32,
    width: Length,
}

/// Rows from top to bottom, each with a key of its own.
pub fn list<'a, K, Message, Theme, Renderer, Row>(
    rows: impl IntoIterator<Item = (K, Row)>,
) -> List<'a, K, Message, Theme, Renderer>
where
    Row: Into<Element<'a, Message, Theme, Renderer>>,
{
    List {
        rows: rows
            .into_iter()
            .map(|(key, row)| (key, appear(row)))
            .collect(),
        spacing: 0.0,
        width: Length::Fill,
    }
}

impl<K, Message, Theme, Renderer> List<'_, K, Message, Theme, Renderer> {
    pub fn spacing(mut self, spacing: impl Into<Pixels>) -> Self {
        self.spacing = spacing.into().0;
        self
    }

    pub fn width(mut self, width: impl Into<Length>) -> Self {
        self.width = width.into();
        self
    }
}

struct State<K> {
    kept: Vec<Kept<K, ()>>,
    /// Rows came, left or moved since the last layout.
    changed: bool,
}

/// The time of an event.
pub(crate) fn time(event: &Event) -> Instant {
    match event {
        Event::Window(window::Event::RedrawRequested(now)) => *now,
        _ => Instant::now(),
    }
}

impl<K, Message, Theme, Renderer> Widget<Message, Theme, Renderer>
    for List<'_, K, Message, Theme, Renderer>
where
    K: Clone + Eq + Hash + 'static,
    Renderer: Offscreen,
{
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State<K>>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State {
            kept: self
                .rows
                .iter()
                .map(|(key, _)| Kept::<K, ()>::new(key.clone()))
                .collect(),
            changed: false,
        })
    }

    fn children(&self) -> Vec<Tree> {
        // The first rows are there from the start.
        let settled = self.rows.iter().map(|(_, row)| {
            let mut tree = Tree::new(row as &dyn Widget<Message, Theme, Renderer>);
            row.settle(&mut tree);
            tree
        });
        settled.collect()
    }

    fn diff(&self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<State<K>>();
        state.changed |= keyed::follow(
            &mut state.kept,
            &mut tree.children,
            &self.rows,
            |tree, row| tree.diff(row as &dyn Widget<Message, Theme, Renderer>),
            |row| Tree::new(row as &dyn Widget<Message, Theme, Renderer>),
        );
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
        let state = tree.state.downcast_mut::<State<K>>();
        let now = Instant::now();
        let limits = limits.width(self.width);
        let room = layout::Limits::new(Size::ZERO, Size::new(limits.max().width, f32::INFINITY));
        let mut size = Size::ZERO;
        let mut nodes = Vec::with_capacity(self.rows.len());
        for (((_, row), tree), kept) in self
            .rows
            .iter_mut()
            .zip(&mut tree.children)
            .zip(&mut state.kept)
        {
            if !nodes.is_empty() {
                size.height += self.spacing;
            }
            let node = row.layout(tree, renderer, &room);
            kept.slide.place(size.height, state.changed, now);
            size.width = size.width.max(node.size().width);
            let y = size.height;
            size.height += node.size().height;
            nodes.push(node.move_to(Point::new(0.0, y)));
        }
        state.changed = false;
        layout::Node::with_children(limits.resolve(self.width, Length::Shrink, size), nodes)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        operation.container(None, layout.bounds());
        operation.traverse(&mut |operation| {
            for (((_, row), tree), layout) in self
                .rows
                .iter_mut()
                .zip(&mut tree.children)
                .zip(layout.children())
            {
                row.operate(tree, layout, renderer, operation);
            }
        });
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
        let state = tree.state.downcast_ref::<State<K>>();
        let now = time(event);
        for ((((_, row), tree), place), kept) in self
            .rows
            .iter_mut()
            .zip(&mut tree.children)
            .zip(layout.children())
            .zip(&state.kept)
        {
            // A row on its way answers where it is seen.
            let away = Vector::new(0.0, kept.slide.offset(now));
            row.update(
                tree,
                event,
                place,
                cursor - away,
                renderer,
                clipboard,
                shell,
                &(*viewport - away),
            );
        }
        if let Event::Window(window::Event::RedrawRequested(_)) = event {
            let moving = state.kept.iter().any(|kept| !kept.slide.done(now));
            motion::next_frame(shell, moving, layout.bounds(), viewport);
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
        let state = tree.state.downcast_ref::<State<K>>();
        let now = Instant::now();
        self.rows
            .iter()
            .zip(&tree.children)
            .zip(layout.children())
            .zip(&state.kept)
            .map(|((((_, row), tree), place), kept)| {
                let away = Vector::new(0.0, kept.slide.offset(now));
                row.mouse_interaction(tree, place, cursor - away, &(*viewport - away), renderer)
            })
            .max()
            .unwrap_or_default()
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
        let state = tree.state.downcast_ref::<State<K>>();
        let now = Instant::now();
        for ((((_, row), tree), place), kept) in self
            .rows
            .iter()
            .zip(&tree.children)
            .zip(layout.children())
            .zip(&state.kept)
        {
            let away = Vector::new(0.0, kept.slide.offset(now));
            let seen = *viewport - away;
            if !place.bounds().expand(24.0).intersects(&seen) {
                continue;
            }
            if away == Vector::ZERO {
                row.draw(tree, renderer, theme, style, place, cursor, viewport);
            } else {
                renderer.with_translation(away, |renderer| {
                    row.draw(tree, renderer, theme, style, place, cursor - away, &seen);
                });
            }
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
        let overlays: Vec<_> = self
            .rows
            .iter_mut()
            .zip(&mut tree.children)
            .zip(layout.children())
            .filter_map(|(((_, row), tree), layout)| {
                row.overlay(tree, layout, renderer, viewport, translation)
            })
            .collect();
        (!overlays.is_empty()).then(|| Group::with_children(overlays).overlay())
    }
}

impl<'a, K, Message, Theme, Renderer> From<List<'a, K, Message, Theme, Renderer>>
    for Element<'a, Message, Theme, Renderer>
where
    K: Clone + Eq + Hash + 'static,
    Message: 'a,
    Theme: 'a,
    Renderer: Offscreen,
{
    fn from(list: List<'a, K, Message, Theme, Renderer>) -> Self {
        Element::new(list)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture::tests::renderer;
    use crate::layer;
    use iced::Theme;
    use iced::widget::Space;
    use std::time::Duration;

    type Row = Element<'static, (), Theme, iced::Renderer>;

    fn rows(keys: &[u32]) -> Element<'static, (), Theme, iced::Renderer> {
        let row = |key: &u32| -> (u32, Row) { (*key, Space::new().width(50).height(20).into()) };
        list(keys.iter().map(row)).spacing(10).into()
    }

    fn lay(list: &mut Row, tree: &mut Tree) -> layout::Node {
        let limits = layout::Limits::new(Size::ZERO, Size::new(200.0, 400.0));
        list.as_widget_mut().layout(tree, &renderer(), &limits)
    }

    fn offsets(tree: &Tree, now: Instant) -> Vec<(u32, f32)> {
        let state = tree.state.downcast_ref::<State<u32>>();
        let at = |kept: &Kept<u32, ()>| (kept.key, kept.slide.offset(now).round());
        state.kept.iter().map(at).collect()
    }

    #[test]
    fn rows_slide_from_where_they_were() {
        let mut list = rows(&[1, 2, 3]);
        let mut tree = Tree::new(&list);
        let node = lay(&mut list, &mut tree);
        assert_eq!(node.size(), Size::new(200.0, 80.0));
        let now = Instant::now();
        assert_eq!(offsets(&tree, now), [(1, 0.0), (2, 0.0), (3, 0.0)]);
        // There from the start: no entrance.
        assert!(tree.children.iter().all(|row| layer::at_rest(row, now)));

        // 1 leaves, 4 comes, the others swap.
        let mut list = rows(&[3, 2, 4]);
        tree.diff(&list);
        let start = Instant::now();
        lay(&mut list, &mut tree);
        let [(3, third), (2, second), (4, new)] = offsets(&tree, start)[..] else {
            panic!("keys");
        };
        assert!(
            third > 50.0 && second.abs() < 1.0 && new == 0.0,
            "{third} {second}"
        );
        assert!(!layer::at_rest(&tree.children[2], start));
        let end = start + Duration::from_secs(3);
        assert_eq!(offsets(&tree, end), [(3, 0.0), (2, 0.0), (4, 0.0)]);
    }
}
