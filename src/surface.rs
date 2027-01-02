//! The panel under what opens next to an element: a background, an edge, and
//! some room around the content.

use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer};
use iced::theme::palette::Extended;
use iced::{Border, Color, Element, Event, Length, Padding, Point, Rectangle, Size, Vector};

use crate::capture::{self, Kept, Offscreen};
use crate::glass::{SHADOW, edge};
use crate::mix;
use crate::pixels::Pixels;

/// What a surface is drawn with.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Paint {
    pub background: Color,
    pub text: Color,
    pub edge: Color,
    pub radius: f32,
    /// Left out under a background that would let it through.
    pub shadow: Color,
}

pub(crate) struct Surface<'a, Message, Theme, Renderer> {
    pub content: Element<'a, Message, Theme, Renderer>,
    pub padding: Padding,
    pub max_width: f32,
    pub paint: Box<dyn Fn(&Theme) -> Paint + 'a>,
}

/// The color of what stands above the page: lighter than it, in light themes as
/// in dark ones.
pub(crate) fn raised(p: &Extended) -> Color {
    let base = p.background.base;
    if p.is_dark {
        mix(base.color, base.text, 0.13)
    } else {
        mix(base.color, Color::WHITE, 0.7)
    }
}

#[derive(Default)]
struct State {
    shadow: Kept,
}

/// The shadow of a panel, with room for it all around. iced's own, in software,
/// is drawn again over itself when only a part of the window changes.
fn shade(panel: Size, radius: f32, scale: f32, color: Color) -> Pixels {
    /// It falls a little lower.
    const DOWN: f32 = 4.0;

    let half = Size::new(panel.width / 2.0, panel.height / 2.0);
    let area = panel.expand(Size::new(2.0 * SHADOW, 2.0 * SHADOW));
    let center = Point::new(area.width / 2.0, area.height / 2.0 + DOWN);
    Pixels::paint(area, scale, |p| {
        let p = Point::new(p.x - center.x, p.y - center.y);
        let out = edge(p, half, radius).0 / (SHADOW - DOWN);
        color.scale_alpha((1.0 - out.clamp(0.0, 1.0)).powi(3))
    })
}

/// The layout of the content, in that of the surface.
fn inner(layout: Layout<'_>) -> Layout<'_> {
    layout.children().next().unwrap_or(layout)
}

impl<Message, Theme, Renderer> Widget<Message, Theme, Renderer>
    for Surface<'_, Message, Theme, Renderer>
where
    Renderer: Offscreen,
{
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Shrink, Length::Shrink)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::padded(
            &limits.max_width(self.max_width),
            Length::Shrink,
            Length::Shrink,
            self.padding,
            |limits| {
                self.content
                    .as_widget_mut()
                    .layout(&mut tree.children[0], renderer, limits)
            },
        )
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        self.content.as_widget_mut().operate(
            &mut tree.children[0],
            inner(layout),
            renderer,
            operation,
        );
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
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            inner(layout),
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            inner(layout),
            cursor,
            viewport,
            renderer,
        )
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let paint = (self.paint)(theme);
        let bounds = layout.bounds();
        if paint.shadow.a > 0.0 && paint.background.a > 0.99 {
            let state = tree.state.downcast_ref::<State>();
            let scale = capture::scale();
            let [r, g, b, a] = paint.shadow.into_linear();
            let Size { width, height } = bounds.size();
            let key = [width, height, paint.radius, scale, r, g, b, a];
            let handle = state.shadow.get(&key, || {
                shade(bounds.size(), paint.radius, scale, paint.shadow)
            });
            capture::show(renderer, handle, bounds.expand(SHADOW), *viewport, 1.0);
        }
        // Over the shadow, which has a layer of its own.
        renderer.with_layer(*viewport, |renderer| {
            renderer.fill_quad(
                renderer::Quad {
                    bounds,
                    border: Border::default()
                        .rounded(paint.radius)
                        .width(if paint.edge.a > 0.0 { 1.0 } else { 0.0 })
                        .color(paint.edge),
                    ..Default::default()
                },
                paint.background,
            );
            self.content.as_widget().draw(
                &tree.children[0],
                renderer,
                theme,
                &renderer::Style {
                    text_color: paint.text,
                },
                inner(layout),
                cursor,
                viewport,
            );
        });
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            inner(layout),
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, Message, Theme, Renderer> From<Surface<'a, Message, Theme, Renderer>>
    for Element<'a, Message, Theme, Renderer>
where
    Message: 'a,
    Theme: 'a,
    Renderer: Offscreen,
{
    fn from(surface: Surface<'a, Message, Theme, Renderer>) -> Self {
        Element::new(surface)
    }
}
