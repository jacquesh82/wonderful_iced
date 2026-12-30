//! Liquid glass: a pane that blurs and bends what is behind it.
//!
//! [`backdrop()`] wraps what is behind, [`glass()`] the pane, in this order in a
//! `stack!`:
//!
//! ```
//! use iced::widget::{container, stack, text};
//! use wonderful_iced::{backdrop, glass};
//!
//! let page: iced::Element<'_, ()> = stack![
//!     backdrop(text("The page")),
//!     glass(container(text("The pane")).padding(16)),
//! ]
//! .into();
//! ```
//!
//! What is behind may scroll or move: the pane follows. The pane itself must
//! not be inside a `scrollable`, which would shift it from its backdrop.

use std::cell::RefCell;

use iced::advanced::image::Handle;
use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer};
use iced::theme::Base;
use iced::{Border, Color, Element, Event, Length, Point, Rectangle, Size, Vector, window};

use crate::capture::{self, Offscreen, Shot};
use crate::pixels::Pixels;

/// Room around the pane, for its shadow.
const SHADOW: f32 = 24.0;

thread_local! {
    /// Areas the panes want to see; those of every window.
    static WANTED: RefCell<Vec<Rectangle>> = const { RefCell::new(Vec::new()) };
    /// What the last backdrop drawn shows there. iced draws a stack from the
    /// bottom up: the backdrop comes just before its panes.
    static BEHIND: RefCell<Vec<(Rectangle, Shot)>> = const { RefCell::new(Vec::new()) };
}

/// An area wanted for as long as this lives.
struct Request(Rectangle);

impl Request {
    fn new(area: Rectangle) -> Self {
        WANTED.with_borrow_mut(|wanted| wanted.push(area));
        Self(area)
    }
}

impl Drop for Request {
    fn drop(&mut self) {
        // At the end of the thread, the list may already be gone.
        let _ = WANTED.try_with(|wanted| {
            let mut wanted = wanted.borrow_mut();
            if let Some(at) = wanted.iter().position(|area| *area == self.0) {
                wanted.swap_remove(at);
            }
        });
    }
}

/// What is behind the panes.
pub struct Backdrop<'a, Message, Theme, Renderer> {
    content: Element<'a, Message, Theme, Renderer>,
    background: Option<Color>,
}

pub fn backdrop<'a, Message, Theme, Renderer>(
    content: impl Into<Element<'a, Message, Theme, Renderer>>,
) -> Backdrop<'a, Message, Theme, Renderer> {
    Backdrop {
        content: content.into(),
        background: None,
    }
}

impl<Message, Theme, Renderer> Backdrop<'_, Message, Theme, Renderer> {
    /// Color under the content; by default, that of the theme.
    pub fn background(mut self, color: Color) -> Self {
        self.background = Some(color);
        self
    }
}

/// How the pane bends light. Lengths are in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Optics {
    radius: f32,
    blur: f32,
    bezel: f32,
    refraction: f32,
    dispersion: f32,
}

pub struct Glass<'a, Message, Theme, Renderer> {
    content: Element<'a, Message, Theme, Renderer>,
    optics: Optics,
    tint: Option<Color>,
}

/// A pane of glass around `content`, over a [`backdrop()`].
pub fn glass<'a, Message, Theme, Renderer>(
    content: impl Into<Element<'a, Message, Theme, Renderer>>,
) -> Glass<'a, Message, Theme, Renderer> {
    Glass {
        content: content.into(),
        optics: Optics {
            radius: 24.0,
            blur: 3.0,
            bezel: 22.0,
            refraction: 30.0,
            dispersion: 0.12,
        },
        tint: None,
    }
}

impl<Message, Theme, Renderer> Glass<'_, Message, Theme, Renderer> {
    /// Radius of the corners; more than half the height makes a pill.
    pub fn radius(mut self, radius: f32) -> Self {
        self.optics.radius = radius.max(0.0);
        self
    }

    /// 0: clear glass.
    pub fn blur(mut self, blur: f32) -> Self {
        self.optics.blur = blur.clamp(0.0, 64.0);
        self
    }

    /// Width of the curved edge, limited by the radius of the corners.
    pub fn bezel(mut self, bezel: f32) -> Self {
        self.optics.bezel = bezel.max(0.0);
        self
    }

    /// How far the edge looks inwards; 0: flat glass.
    pub fn refraction(mut self, refraction: f32) -> Self {
        self.optics.refraction = refraction.max(0.0);
        self
    }

    /// How much the edge splits colors, from 0 to 1.
    pub fn dispersion(mut self, dispersion: f32) -> Self {
        self.optics.dispersion = dispersion.clamp(0.0, 1.0);
        self
    }

    /// Color laid on the glass, its opacity included; by default, a light veil
    /// of the background of the theme.
    pub fn tint(mut self, tint: Color) -> Self {
        self.tint = Some(tint);
        self
    }

    /// The area to capture around the pane.
    fn area(&self, bounds: Rectangle) -> Rectangle {
        bounds.expand(SHADOW.max(2.5 * self.optics.blur))
    }
}

/// Distance to the edge of a rounded rectangle centered on the origin,
/// negative inside, and the direction of the nearest edge.
fn edge(p: Point, half: Size, radius: f32) -> (f32, Vector) {
    let q =
        Vector::new(p.x.abs() - half.width, p.y.abs() - half.height) + Vector::new(radius, radius);
    let sign = Vector::new(1.0f32.copysign(p.x), 1.0f32.copysign(p.y));
    if q.x > 0.0 && q.y > 0.0 {
        let length = q.x.hypot(q.y);
        let n = Vector::new(q.x / length * sign.x, q.y / length * sign.y);
        (length - radius, n)
    } else if q.x > q.y {
        (q.x - radius, Vector::new(sign.x, 0.0))
    } else {
        (q.y - radius, Vector::new(0.0, sign.y))
    }
}

/// The pane, with its shadow, over the area of `shot`.
fn refract(shot: &Shot, pane: Rectangle, optics: &Optics, tint: Color) -> Pixels {
    /// Light comes from the top left.
    const LIGHT: Vector = Vector::new(-0.5, -0.866);

    let half = Size::new(pane.width / 2.0, pane.height / 2.0);
    let radius = optics.radius.min(half.width).min(half.height);
    let bezel = optics.bezel.min(radius.max(4.0));
    let center = pane.center() - shot.area.position();
    let blurred;
    let behind = if optics.blur < 0.05 {
        &shot.pixels
    } else {
        blurred = shot.pixels.blurred(optics.blur * shot.scale);
        &blurred
    };
    let to_pixel = behind.width() / shot.area.width;
    let look = |p: Point| {
        let at = p + center;
        behind.sample(at.x * to_pixel, at.y * to_pixel)
    };

    Pixels::paint(shot.area.size(), shot.scale, |at| {
        let p = at - center;
        let (distance, normal) = edge(p, half, radius);
        // The shadow falls a little lower.
        let (below, _) = edge(p - Vector::new(0.0, 5.0), half, radius);
        let shade = 0.28 * (1.0 - (below / (SHADOW - 6.0)).clamp(0.0, 1.0)).powi(3);
        let cover = (0.5 - distance * shot.scale).clamp(0.0, 1.0);
        if cover <= 0.0 {
            return Color::BLACK.scale_alpha(shade);
        }

        // From 0 on the flat part to 1 at the edge: a quarter of a circle,
        // which bends light more and more.
        let t = if bezel > 0.0 {
            (1.0 + distance / bezel).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let shift = optics.refraction * (1.0 - (1.0 - t * t).sqrt());
        let mut light = look(p - normal * shift);
        if shift > 0.5 && optics.dispersion > 0.0 {
            light[0] = look(p - normal * (shift * (1.0 - optics.dispersion)))[0];
            light[2] = look(p - normal * (shift * (1.0 + optics.dispersion)))[2];
        }
        let [r, g, b, a] = light.map(|v| v / 255.0);

        // Glass livens colors up a little.
        let gray = 0.3 * r + 0.59 * g + 0.11 * b;
        let facing = normal.x * LIGHT.x + normal.y * LIGHT.y;
        let line = (1.0 - (distance + 0.8).abs()).clamp(0.0, 1.0);
        let shine = line * (0.12 + 0.7 * facing * facing) + 0.06 * t * t * t;
        let mix = |v: f32, over: f32| {
            let v = (gray + (v - gray) * 1.15).clamp(0.0, 1.0);
            let v = v + (over - v) * tint.a;
            v + (1.0 - v) * shine
        };
        // What is behind may be transparent, on a transparent window.
        let solid = cover * (a + (1.0 - a) * tint.a.max(shine));
        let alpha = solid + (1.0 - cover) * shade;
        let share = solid / alpha.max(0.001);
        Color {
            r: mix(r, tint.r) * share,
            g: mix(g, tint.g) * share,
            b: mix(b, tint.b) * share,
            a: alpha,
        }
    })
}

impl<Message, Theme, Renderer> Widget<Message, Theme, Renderer>
    for Backdrop<'_, Message, Theme, Renderer>
where
    Theme: Base,
    Renderer: Offscreen,
{
    // The backdrop keeps nothing: it shares the tree of its content.
    fn tag(&self) -> tree::Tag {
        self.content.as_widget().tag()
    }

    fn state(&self) -> tree::State {
        self.content.as_widget().state()
    }

    fn children(&self) -> Vec<Tree> {
        self.content.as_widget().children()
    }

    fn diff(&self, tree: &mut Tree) {
        self.content.as_widget().diff(tree);
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content.as_widget_mut().layout(tree, renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        self.content
            .as_widget_mut()
            .operate(tree, layout, renderer, operation);
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.content
            .as_widget()
            .mouse_interaction(tree, layout, cursor, viewport, renderer)
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        self.content
            .as_widget_mut()
            .overlay(tree, layout, renderer, viewport, translation)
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
        if let Event::Window(window::Event::Rescaled(scale)) = event {
            capture::set_scale(*scale);
        }
        self.content.as_widget_mut().update(
            tree, event, layout, cursor, renderer, clipboard, shell, viewport,
        );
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
        let draw = |renderer: &mut Renderer, viewport: &Rectangle| {
            self.content
                .as_widget()
                .draw(tree, renderer, theme, style, layout, cursor, viewport);
        };
        draw(renderer, viewport);

        let bounds = layout.bounds();
        let areas: Vec<Rectangle> = WANTED.with_borrow(|wanted| {
            let seen = wanted.iter().filter(|area| area.intersects(&bounds));
            seen.copied().collect()
        });
        let background = self.background.unwrap_or(theme.base().background_color);
        let behind = areas
            .into_iter()
            .filter_map(|area| {
                let shot = capture::capture(renderer, area, |renderer| {
                    renderer.fill_quad(
                        renderer::Quad {
                            bounds: area.expand(8.0),
                            ..Default::default()
                        },
                        background,
                    );
                    // Content clips itself to what it is told is visible.
                    draw(renderer, &area.expand(8.0));
                })?;
                Some((area, shot))
            })
            .collect();
        BEHIND.set(behind);
    }
}

#[derive(Default)]
struct State {
    request: Option<Request>,
    /// The last pane drawn, and what it was made from.
    image: RefCell<Option<Drawn>>,
}

struct Drawn {
    behind: Pixels,
    pane: Rectangle,
    optics: Optics,
    tint: Color,
    handle: Handle,
}

impl<Message, Theme, Renderer> Widget<Message, Theme, Renderer>
    for Glass<'_, Message, Theme, Renderer>
where
    Theme: Base,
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
        self.content.as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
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
            layout,
            cursor,
            viewport,
            renderer,
        )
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
            layout,
            renderer,
            viewport,
            translation,
        )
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
        // iced sends this event just before it draws: the backdrop will know
        // where the pane is.
        if let Event::Window(window::Event::RedrawRequested(_)) = event {
            let area = self.area(layout.bounds());
            let request = &mut tree.state.downcast_mut::<State>().request;
            if request.as_ref().is_none_or(|request| request.0 != area) {
                *request = Some(Request::new(area));
            }
        }
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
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
        let state = tree.state.downcast_ref::<State>();
        let bounds = layout.bounds();
        let area = self.area(bounds);
        let background = theme.base().background_color;
        let tint = self.tint.unwrap_or(background.scale_alpha(0.22));

        let shot = BEHIND.with_borrow_mut(|behind| {
            let at = behind.iter().position(|(seen, _)| *seen == area)?;
            Some(behind.swap_remove(at).1)
        });
        if let Some(shot) = shot {
            let mut image = state.image.borrow_mut();
            let same = image.as_ref().is_some_and(|drawn| {
                drawn.pane == bounds
                    && drawn.optics == self.optics
                    && drawn.tint == tint
                    && drawn.behind == shot.pixels
            });
            if !same {
                *image = Some(Drawn {
                    pane: bounds,
                    optics: self.optics,
                    tint,
                    handle: refract(&shot, bounds, &self.optics, tint).into_handle(),
                    behind: shot.pixels,
                });
            }
            if let Some(drawn) = &*image {
                let handle = drawn.handle.clone();
                capture::show(renderer, handle, shot.area, *viewport, 1.0);
            }
        } else {
            // No backdrop, or no software renderer: a plain translucent pane.
            renderer.fill_quad(
                renderer::Quad {
                    bounds,
                    border: Border::default()
                        .rounded(self.optics.radius)
                        .width(1.0)
                        .color(Color::WHITE.scale_alpha(0.2)),
                    ..Default::default()
                },
                tint.scale_alpha(0.8 / tint.a.max(0.01)),
            );
        }
        renderer.with_layer(*viewport, |renderer| {
            self.content.as_widget().draw(
                &tree.children[0],
                renderer,
                theme,
                style,
                layout,
                cursor,
                viewport,
            );
        });
    }
}

impl<'a, Message, Theme, Renderer> From<Backdrop<'a, Message, Theme, Renderer>>
    for Element<'a, Message, Theme, Renderer>
where
    Message: 'a,
    Theme: Base + 'a,
    Renderer: Offscreen,
{
    fn from(backdrop: Backdrop<'a, Message, Theme, Renderer>) -> Self {
        Element::new(backdrop)
    }
}

impl<'a, Message, Theme, Renderer> From<Glass<'a, Message, Theme, Renderer>>
    for Element<'a, Message, Theme, Renderer>
where
    Message: 'a,
    Theme: Base + 'a,
    Renderer: Offscreen,
{
    fn from(glass: Glass<'a, Message, Theme, Renderer>) -> Self {
        Element::new(glass)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture::tests::renderer;

    const CLEAR: Optics = Optics {
        radius: 20.0,
        blur: 0.0,
        bezel: 16.0,
        refraction: 24.0,
        dispersion: 0.0,
    };

    /// Vertical stripes of 4 px behind a 120 × 60 pane.
    fn stripes() -> (Shot, Rectangle) {
        let pane = Rectangle::new(Point::new(40.0, 40.0), Size::new(120.0, 60.0));
        let shot = capture::capture(&renderer(), pane.expand(SHADOW), |r| {
            use iced::advanced::Renderer as _;
            for n in 0..60 {
                let gray = if n % 2 == 0 { 0.8 } else { 0.2 };
                r.fill_quad(
                    renderer::Quad {
                        bounds: Rectangle::new(
                            Point::new(n as f32 * 4.0, 0.0),
                            Size::new(4.0, 200.0),
                        ),
                        ..Default::default()
                    },
                    Color::from_rgb(gray, gray, gray),
                );
            }
        })
        .expect("captured");
        (shot, pane)
    }

    fn at(shot: &Shot, pixels: &Pixels, p: Point) -> [u8; 4] {
        let p = (p - shot.area.position()) * shot.scale;
        pixels.get(p.x as u32, p.y as u32)
    }

    #[test]
    fn the_middle_is_clear_and_the_edge_bends() {
        let (shot, pane) = stripes();
        let out = refract(&shot, pane, &CLEAR, Color::TRANSPARENT);
        let changed = |x: f32| {
            let p = Point::new(x, pane.center_y());
            at(&shot, &out, p)[0].abs_diff(at(&shot, &shot.pixels, p)[0]) > 8
        };
        // 30 px of flat glass, then 12 px of bezel.
        assert!((85..115).all(|x| !changed(x as f32 + 0.25)));
        assert!((42..54).any(|x| changed(x as f32 + 0.25)));
    }

    #[test]
    fn outside_the_pane_only_a_shadow_remains() {
        let (shot, pane) = stripes();
        let out = refract(&shot, pane, &CLEAR, Color::TRANSPARENT);
        let [r, g, b, a] = at(&shot, &out, Point::new(pane.center_x(), 104.0));
        assert_eq!([r, g, b], [0, 0, 0]);
        assert!(a > 10 && a < 120, "{a}");
        // The pane itself hides what is behind: nothing shows twice.
        assert_eq!(at(&shot, &out, pane.center())[3], 255);
    }

    #[test]
    fn the_edge_faces_outwards() {
        let half = Size::new(60.0, 30.0);
        for (p, distance, normal) in [
            (Point::new(60.0, 0.0), 0.0, Vector::new(1.0, 0.0)),
            (Point::new(-50.0, 0.0), -10.0, Vector::new(-1.0, 0.0)),
            (Point::new(0.0, -30.0), 0.0, Vector::new(0.0, -1.0)),
        ] {
            let (d, n) = edge(p, half, 20.0);
            assert!((d - distance).abs() < 1e-4, "{p:?}: {d}");
            assert_eq!(n, normal);
        }
        // The corner is round.
        assert!(edge(Point::new(59.0, 29.0), half, 20.0).0 > 0.0);
    }

    #[test]
    fn a_request_lives_as_long_as_its_pane() {
        let area = Rectangle::with_size(Size::new(10.0, 10.0));
        let count = || WANTED.with_borrow(Vec::len);
        let (a, b) = (Request::new(area), Request::new(area));
        assert_eq!(count(), 2);
        drop(a);
        assert_eq!(count(), 1);
        drop(b);
        assert_eq!(count(), 0);
    }
}
