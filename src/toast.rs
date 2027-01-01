//! Messages that come over the page, wait, and leave.
//!
//! ```
//! use std::time::Duration;
//! use iced::widget::{container, text};
//! use wonderful_iced::{toast, toasts};
//!
//! #[derive(Clone)]
//! enum Message {
//!     /// The toast has left: remove it from the list.
//!     Gone(u64),
//! }
//!
//! fn view(news: &[(u64, String)]) -> iced::Element<'_, Message> {
//!     let news = news.iter().map(|(id, line)| {
//!         toast(*id, container(text(line)).padding(14)).timeout(Duration::from_secs(4))
//!     });
//!     toasts(text("The page"), news).on_close(Message::Gone).into()
//! }
//! ```
//!
//! Put it at the root of the view. The last toast is the closest to the edge.
//! A press on a toast sends it away, and so does its timeout, which waits while
//! the pointer is over any of them.

use std::hash::Hash;
use std::time::{Duration, Instant};

use iced::advanced::overlay::Group;
use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer};
use iced::{Element, Event, Length, Point, Rectangle, Size, Vector, alignment, touch, window};

use crate::capture::Offscreen;
use crate::keyed::{self, Kept};
use crate::layer::{self, Layer, Look};
use crate::motion::{self, Pace};

const LEAVE: Pace = Pace::new(220, 0.0);
/// Room around the toasts, and between them.
const MARGIN: f32 = 16.0;
const SPACING: f32 = 10.0;

/// A message, with a key of its own.
pub struct Toast<'a, K, Message, Theme, Renderer> {
    key: K,
    content: Element<'a, Message, Theme, Renderer>,
    timeout: Option<Duration>,
}

/// `content` shown until it is pressed.
pub fn toast<'a, K, Message, Theme, Renderer>(
    key: K,
    content: impl Into<Element<'a, Message, Theme, Renderer>>,
) -> Toast<'a, K, Message, Theme, Renderer> {
    Toast {
        key,
        content: content.into(),
        timeout: None,
    }
}

impl<K, Message, Theme, Renderer> Toast<'_, K, Message, Theme, Renderer> {
    /// Leaves by itself after this time.
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }
}

struct Item<'a, Message, Theme, Renderer> {
    layer: Layer<'a, Message, Theme, Renderer>,
    timeout: Option<Duration>,
}

pub struct Toasts<'a, K, Message, Theme, Renderer> {
    page: Element<'a, Message, Theme, Renderer>,
    items: Vec<(K, Item<'a, Message, Theme, Renderer>)>,
    align_x: alignment::Horizontal,
    align_y: alignment::Vertical,
    width: f32,
    on_close: Option<Box<dyn Fn(K) -> Message + 'a>>,
}

/// Toasts over `page`, at its bottom right. They only leave once
/// [`Toasts::on_close`] is given.
pub fn toasts<'a, K, Message, Theme, Renderer>(
    page: impl Into<Element<'a, Message, Theme, Renderer>>,
    toasts: impl IntoIterator<Item = Toast<'a, K, Message, Theme, Renderer>>,
) -> Toasts<'a, K, Message, Theme, Renderer> {
    let items = toasts.into_iter().map(|toast| {
        let item = Item {
            layer: layer::appear(toast.content),
            timeout: toast.timeout,
        };
        (toast.key, item)
    });
    Toasts {
        page: page.into(),
        items: items.collect(),
        align_x: alignment::Horizontal::Right,
        align_y: alignment::Vertical::Bottom,
        width: 360.0,
        on_close: None,
    }
    .come_from_the_edge()
}

impl<'a, K, Message, Theme, Renderer> Toasts<'a, K, Message, Theme, Renderer> {
    /// Sent with the key of a toast once it has left: remove it from the view.
    pub fn on_close(mut self, f: impl Fn(K) -> Message + 'a) -> Self {
        self.on_close = Some(Box::new(f));
        self
    }

    pub fn align_x(mut self, align: impl Into<alignment::Horizontal>) -> Self {
        self.align_x = align.into();
        self.come_from_the_edge()
    }

    pub fn align_y(mut self, align: impl Into<alignment::Vertical>) -> Self {
        self.align_y = align.into();
        self.come_from_the_edge()
    }

    /// Most width a toast may take.
    pub fn max_width(mut self, width: f32) -> Self {
        self.width = width.max(0.0);
        self
    }

    fn come_from_the_edge(mut self) -> Self {
        let away = self.away();
        self.items = self
            .items
            .into_iter()
            .map(|(key, item)| {
                let layer = item.layer.from(away);
                (key, Item { layer, ..item })
            })
            .collect();
        self
    }

    /// Where toasts come from, and go.
    fn away(&self) -> Look {
        let offset = match (self.align_x, self.align_y) {
            (alignment::Horizontal::Left, _) => Vector::new(-40.0, 0.0),
            (alignment::Horizontal::Right, _) => Vector::new(40.0, 0.0),
            (_, alignment::Vertical::Top) => Vector::new(0.0, -20.0),
            _ => Vector::new(0.0, 20.0),
        };
        Look {
            offset,
            ..Look::AWAY
        }
    }
}

#[derive(Default)]
struct Life {
    deadline: Option<Instant>,
    pressed: bool,
    leaving: bool,
    told: bool,
}

struct State<K> {
    kept: Vec<Kept<K, Life>>,
    changed: bool,
    /// Since when the pointer is over a toast: their time stands still.
    held: Option<Instant>,
}

impl<K, Message, Theme, Renderer> Widget<Message, Theme, Renderer>
    for Toasts<'_, K, Message, Theme, Renderer>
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
                .items
                .iter()
                .map(|(key, _)| Kept::<K, Life>::new(key.clone()))
                .collect(),
            changed: false,
            held: None,
        })
    }

    fn children(&self) -> Vec<Tree> {
        let items = self
            .items
            .iter()
            .map(|(_, item)| Tree::new(&item.layer as &dyn Widget<Message, Theme, Renderer>));
        std::iter::once(Tree::new(&self.page))
            .chain(items)
            .collect()
    }

    fn diff(&self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<State<K>>();
        let mut items = tree.children.split_off(1);
        tree.children[0].diff(&self.page);
        state.changed |= keyed::follow(
            &mut state.kept,
            &mut items,
            &self.items,
            |tree, item| tree.diff(&item.layer as &dyn Widget<Message, Theme, Renderer>),
            |item| Tree::new(&item.layer as &dyn Widget<Message, Theme, Renderer>),
        );
        tree.children.append(&mut items);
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
        let state = tree.state.downcast_mut::<State<K>>();
        let (page_tree, trees) = tree.children.split_first_mut().expect("the page");
        let page = self
            .page
            .as_widget_mut()
            .layout(page_tree, renderer, limits);
        let size = page.size();
        let most = (size.width - 2.0 * MARGIN).clamp(0.0, self.width);
        let room = layout::Limits::new(Size::ZERO, Size::new(most, f32::INFINITY));
        let mut nodes: Vec<layout::Node> = self
            .items
            .iter_mut()
            .zip(trees)
            .map(|((_, item), tree)| item.layer.layout(tree, renderer, &room))
            .collect();

        let gaps = SPACING * nodes.len().saturating_sub(1) as f32;
        let total = nodes.iter().map(|node| node.size().height).sum::<f32>() + gaps;
        let top = matches!(self.align_y, alignment::Vertical::Top);
        let mut y = match self.align_y {
            alignment::Vertical::Top => MARGIN,
            alignment::Vertical::Center => (size.height - total) / 2.0,
            alignment::Vertical::Bottom => size.height - MARGIN - total,
        };
        let now = Instant::now();
        // From top to bottom; the last toast is the closest to the edge.
        let mut order: Vec<usize> = (0..nodes.len()).collect();
        if top {
            order.reverse();
        }
        for n in order {
            let node = &mut nodes[n];
            let x = match self.align_x {
                alignment::Horizontal::Left => MARGIN,
                alignment::Horizontal::Center => (size.width - node.size().width) / 2.0,
                alignment::Horizontal::Right => size.width - MARGIN - node.size().width,
            };
            node.move_to_mut(Point::new(x.round(), y.round()));
            state.kept[n].slide.place(y.round(), state.changed, now);
            y += node.size().height + SPACING;
        }
        state.changed = false;
        nodes.insert(0, page);
        layout::Node::with_children(size, nodes)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let mut places = layout.children();
        let mut trees = tree.children.iter_mut();
        if let (Some(place), Some(tree)) = (places.next(), trees.next()) {
            self.page
                .as_widget_mut()
                .operate(tree, place, renderer, operation);
        }
        for (((_, item), tree), place) in self.items.iter_mut().zip(trees).zip(places) {
            item.layer.operate(tree, place, renderer, operation);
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
        let now = crate::list::time(event);
        let away = self.away();
        let state = tree.state.downcast_mut::<State<K>>();
        let (page_tree, trees) = tree.children.split_first_mut().expect("the page");
        let mut places = layout.children();
        let Some(page) = places.next() else {
            return;
        };

        let mut over_any = false;
        for ((((key, item), tree), place), kept) in self
            .items
            .iter_mut()
            .zip(trees)
            .zip(places)
            .zip(&mut state.kept)
        {
            let by = Vector::new(0.0, kept.slide.offset(now));
            let life = &mut kept.more;
            let over = !life.leaving && (cursor - by).is_over(place.bounds());
            over_any |= over;
            if !shell.is_event_captured() || matches!(event, Event::Window(_)) {
                item.layer.update(
                    tree,
                    event,
                    place,
                    cursor - by,
                    renderer,
                    clipboard,
                    shell,
                    &(*viewport - by),
                );
            }

            // What the content did not take sends the toast away.
            let mut leaves = false;
            if !shell.is_event_captured() {
                match event {
                    Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
                    | Event::Touch(touch::Event::FingerPressed { .. }) => {
                        life.pressed = over;
                        if over {
                            shell.capture_event();
                        }
                    }
                    Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
                    | Event::Touch(touch::Event::FingerLifted { .. }) => {
                        leaves = std::mem::take(&mut life.pressed) && over;
                    }
                    _ => {}
                }
            }

            if let Event::Window(window::Event::RedrawRequested(_)) = event {
                if let Some(timeout) = item.timeout
                    && !life.leaving
                {
                    let deadline = *life.deadline.get_or_insert(now + timeout);
                    if state.held.is_some() {
                        // It waits for the pointer to go.
                    } else if now >= deadline {
                        leaves = true;
                    } else if self.on_close.is_some() {
                        shell.request_redraw_at(deadline);
                    }
                }
                if life.leaving
                    && !life.told
                    && layer::at_rest(tree, now)
                    && let Some(f) = &self.on_close
                {
                    life.told = true;
                    shell.publish(f(key.clone()));
                }
            }
            if leaves && !life.leaving && self.on_close.is_some() {
                life.leaving = true;
                layer::send_away(tree, away, LEAVE, now);
                shell.request_redraw();
            }
        }

        match (over_any, state.held) {
            (true, None) => state.held = Some(now),
            (false, Some(since)) => {
                let held = now.saturating_duration_since(since);
                for kept in &mut state.kept {
                    if let Some(deadline) = &mut kept.more.deadline {
                        *deadline += held;
                    }
                }
                state.held = None;
                shell.request_redraw();
            }
            _ => {}
        }
        if let Event::Window(window::Event::RedrawRequested(_)) = event {
            let moving = state.kept.iter().any(|kept| !kept.slide.done(now));
            motion::next_frame(shell, moving, layout.bounds(), viewport);
        }

        if !shell.is_event_captured() || matches!(event, Event::Window(_)) {
            let cursor = if over_any { cursor.levitate() } else { cursor };
            self.page.as_widget_mut().update(
                page_tree, event, page, cursor, renderer, clipboard, shell, viewport,
            );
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
        let mut places = layout.children();
        let Some(page) = places.next() else {
            return mouse::Interaction::default();
        };
        for ((((_, item), tree), place), kept) in self
            .items
            .iter()
            .zip(&tree.children[1..])
            .zip(places)
            .zip(&state.kept)
        {
            let by = Vector::new(0.0, kept.slide.offset(now));
            if !kept.more.leaving && (cursor - by).is_over(place.bounds()) {
                let inside = item.layer.mouse_interaction(
                    tree,
                    place,
                    cursor - by,
                    &(*viewport - by),
                    renderer,
                );
                let own = if self.on_close.is_some() {
                    mouse::Interaction::Pointer
                } else {
                    mouse::Interaction::Idle
                };
                return inside.max(own);
            }
        }
        self.page
            .as_widget()
            .mouse_interaction(&tree.children[0], page, cursor, viewport, renderer)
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
        let mut places = layout.children();
        let Some(page) = places.next() else {
            return;
        };
        let over_any = layout
            .children()
            .skip(1)
            .zip(&state.kept)
            .any(|(place, kept)| {
                let by = Vector::new(0.0, kept.slide.offset(now));
                !kept.more.leaving && (cursor - by).is_over(place.bounds())
            });
        let under = if over_any { cursor.levitate() } else { cursor };
        self.page.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            page,
            under,
            viewport,
        );
        let Some(clip) = layout.bounds().intersection(viewport) else {
            return;
        };
        for ((((_, item), tree), place), kept) in self
            .items
            .iter()
            .zip(&tree.children[1..])
            .zip(places)
            .zip(&state.kept)
        {
            let by = Vector::new(0.0, kept.slide.offset(now));
            renderer.with_layer(clip, |renderer| {
                renderer.with_translation(by, |renderer| {
                    let seen = clip - by;
                    item.layer
                        .draw(tree, renderer, theme, style, place, cursor - by, &seen);
                });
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
        let mut places = layout.children();
        let mut trees = tree.children.iter_mut();
        let page = self.page.as_widget_mut().overlay(
            trees.next()?,
            places.next()?,
            renderer,
            viewport,
            translation,
        );
        let items = self.items.iter_mut().zip(trees).zip(places).filter_map(
            |(((_, item), tree), place)| {
                item.layer
                    .overlay(tree, place, renderer, viewport, translation)
            },
        );
        let overlays: Vec<_> = page.into_iter().chain(items).collect();
        (!overlays.is_empty()).then(|| Group::with_children(overlays).overlay())
    }
}

impl<'a, K, Message, Theme, Renderer> From<Toasts<'a, K, Message, Theme, Renderer>>
    for Element<'a, Message, Theme, Renderer>
where
    K: Clone + Eq + Hash + 'static,
    Message: 'a,
    Theme: 'a,
    Renderer: Offscreen,
{
    fn from(toasts: Toasts<'a, K, Message, Theme, Renderer>) -> Self {
        Element::new(toasts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture::tests::renderer;
    use crate::press::tests::{down, up};
    use iced::Theme;
    use iced::advanced::clipboard;
    use iced::widget::{Space, container};

    #[derive(Debug, Clone, PartialEq)]
    enum Message {
        Page,
        Gone(u32),
    }

    type View = Element<'static, Message, Theme, iced::Renderer>;

    /// A page that is one large switch, under toasts of 100 × 40.
    fn view(keys: &[u32]) -> View {
        let page = container(
            crate::switch(false)
                .height(300.0)
                .on_toggle(|_| Message::Page),
        )
        .width(400)
        .height(300);
        let items = keys.iter().map(|key| {
            toast(*key, Space::new().width(100).height(40)).timeout(Duration::from_secs(4))
        });
        toasts(page, items.collect::<Vec<_>>())
            .on_close(Message::Gone)
            .into()
    }

    struct Window {
        view: View,
        tree: Tree,
        node: layout::Node,
        start: Instant,
    }

    impl Window {
        fn new(keys: &[u32]) -> Self {
            let mut view = view(keys);
            let mut tree = Tree::new(&view);
            let node = Self::lay(&mut view, &mut tree);
            Self {
                view,
                tree,
                node,
                start: Instant::now(),
            }
        }

        fn lay(view: &mut View, tree: &mut Tree) -> layout::Node {
            let limits = layout::Limits::new(Size::ZERO, Size::new(400.0, 300.0));
            view.as_widget_mut().layout(tree, &renderer(), &limits)
        }

        fn show(&mut self, keys: &[u32]) {
            self.view = view(keys);
            self.tree.diff(&self.view);
            self.node = Self::lay(&mut self.view, &mut self.tree);
        }

        fn send(&mut self, event: Event, at: Point) -> Vec<Message> {
            let mut messages = Vec::new();
            self.view.as_widget_mut().update(
                &mut self.tree,
                &event,
                Layout::new(&self.node),
                mouse::Cursor::Available(at),
                &renderer(),
                &mut clipboard::Null,
                &mut Shell::new(&mut messages),
                &Rectangle::with_size(Size::INFINITE),
            );
            messages
        }

        fn frame(&mut self, ms: u64, at: Point) -> Vec<Message> {
            let now = self.start + Duration::from_millis(ms);
            self.send(Event::Window(window::Event::RedrawRequested(now)), at)
        }
    }

    const PAGE: Point = Point::new(20.0, 20.0);
    /// Over the last toast: 100 × 40, 16 px from the bottom right corner.
    const TOAST: Point = Point::new(330.0, 260.0);

    #[test]
    fn the_last_one_is_the_closest_to_the_edge() {
        let w = Window::new(&[1, 2]);
        let at = |n: usize| w.node.children()[n].bounds().position();
        assert_eq!(at(2), Point::new(284.0, 244.0));
        assert_eq!(at(1), Point::new(284.0, 194.0));
    }

    #[test]
    fn it_leaves_after_its_time_then_tells_it_once() {
        let mut w = Window::new(&[7]);
        assert_eq!(w.frame(0, PAGE), []);
        assert_eq!(w.frame(3900, PAGE), []);
        // Its time has come: it starts to leave.
        assert_eq!(w.frame(4100, PAGE), []);
        assert_eq!(w.frame(4150, PAGE), []);
        assert_eq!(w.frame(8000, PAGE), [Message::Gone(7)]);
        assert_eq!(w.frame(8016, PAGE), []);
    }

    #[test]
    fn its_time_stands_still_under_the_pointer() {
        let mut w = Window::new(&[7]);
        w.frame(0, PAGE);
        w.frame(1000, TOAST);
        assert_eq!(w.frame(20_000, TOAST), []);
        // 19 s went by under the pointer: 3 s are left.
        w.frame(20_000, PAGE);
        w.frame(22_800, PAGE);
        assert!(
            !w.tree.state.downcast_ref::<State<u32>>().kept[0]
                .more
                .leaving
        );
        w.frame(23_200, PAGE);
        assert!(
            w.tree.state.downcast_ref::<State<u32>>().kept[0]
                .more
                .leaving
        );
    }

    #[test]
    fn a_press_sends_it_away_and_spares_the_page() {
        let mut w = Window::new(&[7]);
        w.frame(0, TOAST);
        w.frame(2000, TOAST);
        assert_eq!(w.send(down(), TOAST), []);
        assert_eq!(w.send(up(), TOAST), []);
        assert!(
            w.tree.state.downcast_ref::<State<u32>>().kept[0]
                .more
                .leaving
        );
        // On its way out, it no longer covers the page.
        assert_eq!(w.send(down(), TOAST), []);
        assert_eq!(w.send(up(), TOAST), [Message::Page]);
    }

    #[test]
    fn the_others_keep_their_time_and_slide() {
        let mut w = Window::new(&[1, 2]);
        w.frame(0, PAGE);
        w.show(&[1]);
        let state = w.tree.state.downcast_ref::<State<u32>>();
        let first = &state.kept[0];
        assert_eq!(first.key, 1);
        assert_eq!(first.more.deadline, Some(w.start + Duration::from_secs(4)));
        // Down by one place.
        assert!(first.slide.offset(Instant::now()) < -30.0);
    }
}
