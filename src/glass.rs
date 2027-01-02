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
//!
//! What is behind is captured again only when it may have changed: the view was
//! built again, an event reached it, or one of its widgets asked for a frame. A
//! motion elsewhere in the window, or in the pane itself, costs nothing here.

use std::cell::{Cell, RefCell};
use std::sync::Arc;

use iced::advanced::image::Handle;
use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer};
use iced::theme::{self, Base};
use iced::{Border, Color, Element, Event, Length, Point, Rectangle, Size, Vector, window};

use crate::capture::{self, Offscreen, Shot};
use crate::motion;
use crate::pixels::Pixels;
use crate::themes::Material;

/// Room around the pane, for its shadow.
pub(crate) const SHADOW: f32 = 24.0;

thread_local! {
    /// Areas the panes want to see; those of every window.
    static WANTED: RefCell<Vec<Rectangle>> = const { RefCell::new(Vec::new()) };
    /// What the last backdrop drawn shows there. iced draws a stack from the
    /// bottom up: the backdrop comes just before its panes.
    static BEHIND: RefCell<Shots> = const { RefCell::new(Vec::new()) };
}

/// Areas asked for, and what shows there.
type Shots = Vec<(Rectangle, Arc<Shot>)>;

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

/// How many areas are asked for.
#[cfg(test)]
pub(crate) fn wanted() -> usize {
    WANTED.with_borrow(Vec::len)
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
pub(crate) struct Optics {
    pub radius: f32,
    pub blur: f32,
    pub bezel: f32,
    pub refraction: f32,
    pub dispersion: f32,
    pub highlight: f32,
}

/// Light under the pointer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Glow {
    /// From the center of the pane.
    pub at: Point,
    pub strength: f32,
    /// Where it has faded to about a third.
    pub radius: f32,
}

impl Optics {
    /// Half the size of `pane`, then its radius and bezel, within its limits.
    pub fn shape(&self, pane: Rectangle) -> (Size, f32, f32) {
        let half = Size::new(pane.width / 2.0, pane.height / 2.0);
        let radius = self.radius.min(half.width).min(half.height);
        (half, radius, self.bezel.min(radius.max(4.0)))
    }
}

pub struct Glass<'a, Message, Theme, Renderer> {
    content: Element<'a, Message, Theme, Renderer>,
    optics: Optics,
    tint: Option<Color>,
    material: Option<Material>,
    glow: f32,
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
            highlight: 1.0,
        },
        tint: None,
        material: None,
        glow: 0.0,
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

    /// Brightness of the light on the edge; 1 by default, 0 for none.
    pub fn highlight(mut self, highlight: f32) -> Self {
        self.optics.highlight = highlight.max(0.0);
        self
    }

    /// A light that follows the pointer over the pane, from 0, none, to 1. It
    /// stays out while motion is reduced.
    pub fn glow(mut self, glow: f32) -> Self {
        self.glow = glow.clamp(0.0, 1.0);
        self
    }

    /// The opacity, blur, edge and light of a surface of a theme, over the
    /// background color of the theme in use.
    pub fn material(mut self, material: Material) -> Self {
        // The edge of the desktop bends light by Snell's law, in glass twice
        // as thick as its edge is wide. This is its shift at the very edge.
        let strength = material.refraction.clamp(0.0, 1.0);
        let index = 1.0 + 0.6 * strength;
        let bent = index * index - 1.0;
        let highlight = material.highlight.clamp(0.0, 1.0);
        self.optics = Optics {
            radius: self.optics.radius,
            blur: if material.blur { 5.0 } else { 0.0 },
            bezel: material.refraction_width.max(0.0),
            refraction: 2.0 * material.refraction_width.max(0.0) * bent.sqrt(),
            dispersion: if bent > 0.0 {
                0.04 * strength * index / bent
            } else {
                0.0
            },
            highlight: (2.5 * highlight).min(1.0) / 0.7,
        };
        self.glow = if material.follows_pointer {
            0.5 * highlight
        } else {
            0.0
        };
        self.material = Some(material);
        self
    }

    /// The light under the pointer, if any.
    fn lit(&self, bounds: Rectangle, cursor: mouse::Cursor) -> Option<Glow> {
        if self.glow <= 0.0 || motion::reduced() {
            return None;
        }
        let at = cursor.position_over(bounds)?;
        Some(Glow {
            at: Point::ORIGIN + (at - bounds.center()),
            strength: self.glow,
            radius: (bounds.width.min(bounds.height) * 0.35).max(40.0),
        })
    }

    /// The area to capture around the pane.
    fn area(&self, bounds: Rectangle) -> Rectangle {
        bounds.expand(SHADOW.max(2.5 * self.optics.blur))
    }
}

/// Distance to the edge of a rounded rectangle centered on the origin,
/// negative inside, and the direction of the nearest edge.
pub(crate) fn edge(p: Point, half: Size, radius: f32) -> (f32, Vector) {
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

/// The pane, with its shadow, over the area of `shot`. `gpu.wgsl` does the same
/// on the graphics card.
fn refract(shot: &Shot, pane: Rectangle, optics: &Optics, tint: Color) -> Pixels {
    /// Light comes from the top left.
    const LIGHT: Vector = Vector::new(-0.5, -0.866);

    let (half, radius, bezel) = optics.shape(pane);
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
        let shine = (shine * optics.highlight).min(1.0);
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

/// The light under the pointer, to lay on a pane of this size.
fn shine(size: Size, scale: f32, optics: &Optics, glow: Glow) -> Pixels {
    let (half, radius, _) = optics.shape(Rectangle::with_size(size));
    let center = Vector::new(size.width / 2.0, size.height / 2.0);
    Pixels::paint(size, scale, |at| {
        let p = at - center;
        let cover = (0.5 - edge(p, half, radius).0 * scale).clamp(0.0, 1.0);
        let far = p.distance(glow.at) / glow.radius;
        Color::WHITE.scale_alpha(cover * glow.strength * (-far * far).exp())
    })
}

/// What a capture depends on, besides the content itself.
#[derive(Debug, Clone, PartialEq)]
struct Setting {
    bounds: Rectangle,
    background: Color,
    text: Color,
    theme: (String, theme::Style, Option<theme::Palette>),
    cursor: mouse::Cursor,
    scale: f32,
}

#[derive(Default)]
struct Behind {
    /// The captures of the last draw, and what they were made with.
    kept: RefCell<Option<(Setting, Shots)>>,
    /// The content may have changed since.
    stale: Cell<bool>,
    /// The content was moving at the last frame: it may end its motion in
    /// this one, without asking for another.
    moving: bool,
}

impl<Message, Theme, Renderer> Widget<Message, Theme, Renderer>
    for Backdrop<'_, Message, Theme, Renderer>
where
    Theme: Base,
    Renderer: Offscreen,
{
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Behind>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Behind::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
        tree.state.downcast_ref::<Behind>().stale.set(true);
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
        tree.state.downcast_ref::<Behind>().stale.set(true);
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
        // It may move the focus, or scroll.
        tree.state.downcast_ref::<Behind>().stale.set(true);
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
        let overlay = self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        );
        if overlay.is_some() {
            // An open menu acts on its widget without going through `update`.
            tree.state.downcast_ref::<Behind>().stale.set(true);
        }
        overlay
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
        // A shell of its own tells what the content asks from what the panes
        // and the rest of the window do.
        let mut messages = Vec::new();
        let mut inner = Shell::new(&mut messages);
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            &mut inner,
            viewport,
        );
        let state = tree.state.downcast_mut::<Behind>();
        if let Event::Window(window::Event::RedrawRequested(_)) = event {
            let moving = inner.redraw_request() != window::RedrawRequest::Wait;
            if moving || state.moving {
                state.stale.set(true);
            }
            state.moving = moving;
        } else {
            state.stale.set(true);
        }
        shell.merge(inner, |message| message);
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
        let content = &tree.children[0];
        let draw = |renderer: &mut Renderer, viewport: &Rectangle| {
            self.content
                .as_widget()
                .draw(content, renderer, theme, style, layout, cursor, viewport);
        };
        draw(renderer, viewport);

        let bounds = layout.bounds();
        let areas: Vec<Rectangle> = WANTED.with_borrow(|wanted| {
            let seen = wanted.iter().filter(|area| area.intersects(&bounds));
            seen.copied().collect()
        });
        let background = self.background.unwrap_or(theme.base().background_color);
        let setting = Setting {
            bounds,
            background,
            text: style.text_color,
            theme: (theme.name().to_owned(), theme.base(), theme.palette()),
            cursor,
            scale: capture::scale(),
        };
        let state = tree.state.downcast_ref::<Behind>();
        let kept = match state.kept.take() {
            Some((with, shots)) if !state.stale.get() && with == setting => shots,
            _ => Vec::new(),
        };
        let behind: Shots = areas
            .into_iter()
            .filter_map(|area| {
                if let Some((_, shot)) = kept.iter().find(|(seen, _)| *seen == area) {
                    return Some((area, Arc::clone(shot)));
                }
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
                Some((area, Arc::new(shot)))
            })
            .collect();
        state.stale.set(false);
        state.kept.replace(Some((setting, behind.clone())));
        BEHIND.set(behind);
    }
}

#[derive(Default)]
struct State {
    request: Option<Request>,
    /// The last pane drawn, and what it was made from.
    image: RefCell<Option<Drawn>>,
    /// Where the pointer lights the pane.
    lit: Option<Glow>,
    #[cfg(feature = "wgpu")]
    key: crate::gpu::Key,
}

struct Drawn {
    behind: Arc<Shot>,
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
        if let Event::Mouse(mouse::Event::CursorMoved { .. } | mouse::Event::CursorLeft) = event {
            let lit = self.lit(layout.bounds(), cursor);
            let seen = &mut tree.state.downcast_mut::<State>().lit;
            if *seen != lit {
                *seen = lit;
                shell.request_redraw();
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
        let tint = self.tint.unwrap_or_else(|| match &self.material {
            Some(material) => material.veil(background),
            None => background.scale_alpha(0.22),
        });
        let glow = self.lit(bounds, cursor);

        let shot = BEHIND.with_borrow_mut(|behind| {
            let at = behind.iter().position(|(seen, _)| *seen == area)?;
            Some(behind.swap_remove(at).1)
        });
        #[cfg(feature = "wgpu")]
        let drawn = shot.as_ref().is_some_and(|shot| {
            // A capture of this pane, in a fade, is made by the software
            // renderer even in a window drawn by the graphics card.
            let gpu = renderer.name() == "wgpu";
            if gpu {
                let pane = crate::gpu::Pane {
                    key: Arc::clone(&state.key),
                    shot: Arc::clone(shot),
                    bounds,
                    optics: self.optics,
                    tint,
                    glow,
                };
                renderer.with_layer(*viewport, |renderer| {
                    renderer.draw_primitive(shot.area, pane);
                });
            }
            gpu
        });
        #[cfg(not(feature = "wgpu"))]
        let drawn = false;

        if let Some(shot) = shot.as_ref().filter(|_| !drawn) {
            let mut image = state.image.borrow_mut();
            let same = image.as_ref().is_some_and(|drawn| {
                drawn.pane == bounds
                    && drawn.optics == self.optics
                    && drawn.tint == tint
                    && (Arc::ptr_eq(&drawn.behind, shot) || drawn.behind.pixels == shot.pixels)
            });
            if !same {
                *image = Some(Drawn {
                    pane: bounds,
                    optics: self.optics,
                    tint,
                    handle: refract(shot, bounds, &self.optics, tint).into_handle(),
                    behind: Arc::clone(shot),
                });
            }
            if let Some(drawn) = &*image {
                let handle = drawn.handle.clone();
                capture::show(renderer, handle, shot.area, *viewport, 1.0);
            }
            if let Some(glow) = glow {
                let light = shine(bounds.size(), shot.scale, &self.optics, glow).into_handle();
                capture::show(renderer, light, bounds, *viewport, 1.0);
            }
        } else if !drawn {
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
                // A material has its own opacity: the desktop may blur behind.
                if self.material.is_some() {
                    tint
                } else {
                    tint.scale_alpha(0.8 / tint.a.max(0.01))
                },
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
    use iced::Theme;
    use std::time::{Duration, Instant};

    const CLEAR: Optics = Optics {
        radius: 20.0,
        blur: 0.0,
        bezel: 16.0,
        refraction: 24.0,
        dispersion: 0.0,
        highlight: 1.0,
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
    fn a_material_sets_the_glass() {
        let plain = Material::default();
        let pane = |material| {
            glass::<(), Theme, iced::Renderer>(iced::widget::Space::new())
                .radius(9.0)
                .material(material)
        };
        let flat = pane(plain);
        assert_eq!((flat.optics.refraction, flat.optics.blur), (0.0, 0.0));
        assert_eq!((flat.optics.radius, flat.glow), (9.0, 0.0));

        let clear = pane(crate::themes::Pack::glass().menus);
        assert!(clear.optics.blur > 0.0 && clear.optics.dispersion > 0.0);
        // Snell's law: 16.4 px at the very edge, for 12 px of edge.
        assert!((clear.optics.refraction - 16.35).abs() < 0.1);
        assert!((clear.glow - 0.07).abs() < 1e-6);
    }

    #[test]
    fn the_light_is_under_the_pointer_and_inside_the_pane() {
        let size = Size::new(120.0, 60.0);
        let glow = Glow {
            at: Point::new(-50.0, -20.0),
            strength: 0.5,
            radius: 40.0,
        };
        let light = shine(size, 1.0, &CLEAR, glow);
        let alpha = |x, y| light.get(x, y)[3];
        assert!(alpha(12, 12) > 100, "{}", alpha(12, 12));
        assert!(alpha(60, 30) < alpha(12, 12));
        assert_eq!(alpha(0, 0), 0, "beyond the round corner");
        assert!(alpha(115, 50) < 3);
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

    /// A page under a pane, and what the page shows there after each step.
    struct Window<'a> {
        page: Element<'a, bool, Theme, iced::Renderer>,
        tree: Tree,
        node: layout::Node,
        renderer: iced::Renderer,
        _pane: Request,
    }

    impl<'a> Window<'a> {
        fn new(content: impl Into<Element<'a, bool, Theme, iced::Renderer>>) -> Self {
            let mut page = Element::from(backdrop(content));
            let mut tree = Tree::new(&page);
            let renderer = renderer();
            let limits = layout::Limits::new(Size::ZERO, Size::new(200.0, 100.0));
            let node = page.as_widget_mut().layout(&mut tree, &renderer, &limits);
            Self {
                page,
                tree,
                node,
                renderer,
                _pane: Request::new(Rectangle::with_size(Size::new(40.0, 20.0))),
            }
        }

        fn send(&mut self, event: Event) {
            self.page.as_widget_mut().update(
                &mut self.tree,
                &event,
                Layout::new(&self.node),
                mouse::Cursor::Unavailable,
                &self.renderer,
                &mut iced::advanced::clipboard::Null,
                &mut Shell::new(&mut Vec::new()),
                &Rectangle::with_size(Size::INFINITE),
            );
        }

        fn frame(&mut self, now: Instant) -> Arc<Shot> {
            self.send(Event::Window(window::Event::RedrawRequested(now)));
            self.draw(&Theme::Dark)
        }

        fn draw(&mut self, theme: &Theme) -> Arc<Shot> {
            self.page.as_widget().draw(
                &self.tree,
                &mut self.renderer,
                theme,
                &renderer::Style::default(),
                Layout::new(&self.node),
                mouse::Cursor::Unavailable,
                &Rectangle::with_size(Size::INFINITE),
            );
            BEHIND.with_borrow(|behind| Arc::clone(&behind[0].1))
        }
    }

    #[test]
    fn a_still_page_is_captured_once() {
        let mut w = Window::new(crate::switch(false).on_toggle(|on| on));
        let first = w.frame(Instant::now());
        for _ in 0..3 {
            assert!(Arc::ptr_eq(&first, &w.frame(Instant::now())));
        }
    }

    #[test]
    fn a_page_that_may_have_changed_is_captured_again() {
        let mut w = Window::new(crate::switch(false).on_toggle(|on| on));
        let mut last = w.frame(Instant::now());
        let mut changed = |what: &str, shot: Arc<Shot>| {
            assert!(!Arc::ptr_eq(&last, &shot), "{what}");
            last = shot;
        };
        w.send(Event::Mouse(mouse::Event::CursorLeft));
        changed("event", w.frame(Instant::now()));
        changed("theme", w.draw(&Theme::Light));
        w.page.as_widget().diff(&mut w.tree);
        changed("view", w.draw(&Theme::Light));
        w.page.as_widget_mut().operate(
            &mut w.tree,
            Layout::new(&w.node),
            &w.renderer,
            &mut iced::advanced::widget::operation::focusable::focus_next::<()>(),
        );
        changed("operation", w.draw(&Theme::Light));
    }

    #[test]
    fn a_motion_is_captured_up_to_its_last_frame() {
        let mut w = Window::new(crate::switch(false).on_toggle(|on| on));
        w.frame(Instant::now());
        // The application answers the click: the knob slides.
        let on: Element<'_, bool, Theme, iced::Renderer> =
            backdrop(crate::switch(true).on_toggle(|on| on)).into();
        w.tree.diff(&on);
        w.page = on;
        let start = Instant::now();
        let after = |ms| start + Duration::from_millis(ms);
        let moving = w.frame(after(50));
        let end = w.frame(after(3000));
        assert!(!Arc::ptr_eq(&moving, &end));
        assert!(Arc::ptr_eq(&end, &w.frame(after(3016))));
    }

    /// Both ways to compute the glass, drawn by the graphics card on `under`.
    #[cfg(feature = "wgpu")]
    fn both(
        gpu: &mut iced::Renderer,
        (shot, pane): (&Arc<Shot>, Rectangle),
        optics: Optics,
        tint: Color,
        glow: Option<crate::glass::Glow>,
        under: Color,
    ) -> [Vec<u8>; 2] {
        use iced::advanced::Renderer as _;
        use iced::advanced::renderer::Headless as _;
        use iced_wgpu::primitive::Renderer as _;

        let image = refract(shot, pane, &optics, tint).into_handle();
        let light = glow.map(|glow| shine(pane.size(), shot.scale, &optics, glow).into_handle());
        let size = Size::new(400, 300);
        let window = Rectangle::with_size(Size::new(200.0, 150.0));
        [false, true].map(|shader| {
            gpu.reset(window);
            if shader {
                let pane = crate::gpu::Pane {
                    key: crate::gpu::Key::default(),
                    shot: Arc::clone(shot),
                    bounds: pane,
                    optics,
                    tint,
                    glow,
                };
                gpu.with_layer(window, |gpu| gpu.draw_primitive(shot.area, pane));
            } else {
                capture::show(gpu, image.clone(), shot.area, window, 1.0);
                if let Some(light) = &light {
                    capture::show(gpu, light.clone(), pane, window, 1.0);
                }
            }
            gpu.screenshot(size, 2.0, under)
        })
    }

    #[cfg(feature = "wgpu")]
    #[test]
    fn the_graphics_card_draws_the_same_glass() {
        let Some(mut gpu) = crate::capture::tests::gpu() else {
            return;
        };
        let (shot, pane) = stripes();
        let shot = Arc::new(shot);
        // Blurs computed at full size, at half, and at a quarter of it.
        for blur in [0.0, 1.0, 3.0, 9.0] {
            for tint in [Color::TRANSPARENT, Color::from_rgba(0.9, 0.2, 0.1, 0.3)] {
                let optics = Optics {
                    blur,
                    dispersion: 0.12,
                    ..CLEAR
                };
                let [a, b] = both(&mut gpu, (&shot, pane), optics, tint, None, Color::WHITE);
                let gaps: Vec<u32> = a
                    .iter()
                    .zip(&b)
                    .map(|(a, b)| a.abs_diff(*b).into())
                    .collect();
                let mean = gaps.iter().sum::<u32>() as f32 / gaps.len() as f32;
                let worst = gaps.iter().max().copied().unwrap_or_default();
                // The refraction is the same; the blurs differ a little, three
                // boxes in a row on one side and a Gaussian on the other.
                let most = if blur == 0.0 { 1 } else { 8 };
                assert!(mean < 1.0 && worst <= most, "blur {blur}: {mean} {worst}");
            }
        }
    }

    #[cfg(feature = "wgpu")]
    #[test]
    fn the_graphics_card_lights_it_the_same() {
        let Some(mut gpu) = crate::capture::tests::gpu() else {
            return;
        };
        let (shot, pane) = stripes();
        let shot = Arc::new(shot);
        let glow = Glow {
            at: Point::new(-40.0, 12.0),
            strength: 0.5,
            radius: 40.0,
        };
        for highlight in [0.0, 0.5, 1.43] {
            let optics = Optics { highlight, ..CLEAR };
            let tint = Color::from_rgba(0.1, 0.1, 0.2, 0.42);
            let [a, b] = both(
                &mut gpu,
                (&shot, pane),
                optics,
                tint,
                Some(glow),
                Color::WHITE,
            );
            let worst = a.iter().zip(&b).map(|(a, b)| a.abs_diff(*b)).max();
            // The light is a second image on one side: one more rounding.
            assert!(worst <= Some(3), "{highlight}: {worst:?}");
        }
    }

    #[cfg(feature = "wgpu")]
    #[test]
    fn a_pane_partly_outside_the_window_is_drawn() {
        let Some(mut gpu) = crate::capture::tests::gpu() else {
            return;
        };
        let (shot, _) = stripes();
        let shot = Arc::new(Shot {
            area: Rectangle {
                x: -60.0,
                y: 90.0,
                ..shot.area
            },
            ..shot
        });
        let pane = shot.area.shrink(SHADOW);
        let [a, b] = both(
            &mut gpu,
            (&shot, pane),
            CLEAR,
            Color::TRANSPARENT,
            None,
            Color::WHITE,
        );
        assert!(a.iter().zip(&b).all(|(a, b)| a.abs_diff(*b) <= 14));
        assert!(b.iter().any(|v| *v < 255));
    }
}
