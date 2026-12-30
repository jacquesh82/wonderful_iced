//! A section that unfolds, pushing what follows.

use std::time::Instant;

use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer};
use iced::{Element, Event, Length, Rectangle, Size, Vector, window};

use crate::motion::{Pace, Spring};

const UNFOLD: Pace = Pace::new(300, 0.0);
const FOLD: Pace = Pace::new(220, 0.0);

pub struct Collapse<'a, Message, Theme, Renderer> {
    content: Element<'a, Message, Theme, Renderer>,
    open: bool,
}

/// Shows `content` at its full height when `open`, and nothing otherwise.
pub fn collapse<'a, Message, Theme, Renderer>(
    open: bool,
    content: impl Into<Element<'a, Message, Theme, Renderer>>,
) -> Collapse<'a, Message, Theme, Renderer> {
    Collapse {
        content: content.into(),
        open,
    }
}

struct State {
    open: Spring,
    /// Share of the height in the last layout.
    laid: f32,
}

fn place(open: bool) -> f32 {
    if open { 1.0 } else { 0.0 }
}

impl<Message, Theme, Renderer> Widget<Message, Theme, Renderer>
    for Collapse<'_, Message, Theme, Renderer>
where
    Renderer: iced::advanced::Renderer,
{
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State {
            open: Spring::rest(place(self.open)),
            laid: place(self.open),
        })
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
        let state = tree.state.downcast_mut::<State>();
        let to = place(self.open);
        if state.open.target() != to {
            let pace = if self.open { UNFOLD } else { FOLD };
            state.open.retarget(to, pace.effective(), Instant::now());
        }
    }

    fn size(&self) -> Size<Length> {
        Size::new(self.content.as_widget().size().width, Length::Shrink)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let state = tree.state.downcast_mut::<State>();
        state.laid = state.open.value(Instant::now()).clamp(0.0, 1.0);
        let share = state.laid;
        let content =
            self.content
                .as_widget_mut()
                .layout(&mut tree.children[0], renderer, &limits.loose());
        let full = content.size();
        layout::Node::with_children(Size::new(full.width, full.height * share), vec![content])
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        // Closed, its fields cannot take the focus.
        if self.open
            && let Some(inner) = layout.children().next()
        {
            self.content
                .as_widget_mut()
                .operate(&mut tree.children[0], inner, renderer, operation);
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
        if (self.open || matches!(event, Event::Window(_)))
            && let Some(inner) = layout.children().next()
        {
            // What is still folded is out of reach.
            let cursor = if cursor.is_over(layout.bounds()) {
                cursor
            } else {
                mouse::Cursor::Unavailable
            };
            let seen = layout.bounds().intersection(viewport).unwrap_or_default();
            self.content.as_widget_mut().update(
                &mut tree.children[0],
                event,
                inner,
                cursor,
                renderer,
                clipboard,
                shell,
                &seen,
            );
        }
        if let Event::Window(window::Event::RedrawRequested(now)) = event {
            let state = tree.state.downcast_ref::<State>();
            if state.laid != state.open.value(*now).clamp(0.0, 1.0) {
                shell.invalidate_layout();
            }
            if !state.open.done(*now) {
                shell.request_redraw();
            }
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
        match layout.children().next() {
            Some(inner) if self.open && cursor.is_over(layout.bounds()) => self
                .content
                .as_widget()
                .mouse_interaction(&tree.children[0], inner, cursor, viewport, renderer),
            _ => mouse::Interaction::default(),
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
        let bounds = layout.bounds();
        let Some(inner) = layout.children().next() else {
            return;
        };
        let draw = |renderer: &mut Renderer, viewport: &Rectangle| {
            self.content.as_widget().draw(
                &tree.children[0],
                renderer,
                theme,
                style,
                inner,
                cursor,
                viewport,
            );
        };
        if bounds.height >= inner.bounds().height {
            draw(renderer, viewport);
        } else if let Some(clip) = bounds.intersection(viewport)
            && clip.height > 0.0
        {
            renderer.with_layer(clip, |renderer| draw(renderer, &clip));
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
        if !self.open {
            return None;
        }
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout.children().next()?,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, Message, Theme, Renderer> From<Collapse<'a, Message, Theme, Renderer>>
    for Element<'a, Message, Theme, Renderer>
where
    Message: 'a,
    Theme: 'a,
    Renderer: iced::advanced::Renderer + 'a,
{
    fn from(collapse: Collapse<'a, Message, Theme, Renderer>) -> Self {
        Element::new(collapse)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::press::tests::{Dyn, tree};
    use iced::Theme;
    use iced::widget::Space;

    #[test]
    fn its_height_follows_the_opening() {
        let height = |open: bool, state: Option<f32>| {
            let content: Element<'_, (), Theme, ()> = Space::new().width(50).height(80).into();
            let mut c = collapse(open, content);
            let w: &mut Dyn<'_, (), ()> = &mut c;
            let mut t = tree(w);
            if let Some(share) = state {
                t.state.downcast_mut::<State>().open = Spring::rest(share);
            }
            let limits = layout::Limits::new(Size::ZERO, Size::new(200.0, 400.0));
            w.layout(&mut t, &(), &limits).size().height
        };
        assert_eq!(height(true, None), 80.0);
        assert_eq!(height(false, None), 0.0);
        assert_eq!(height(true, Some(0.25)), 20.0);
    }
}
