//! Any content as an image: what lets a whole block fade, blur or refract.
//!
//! iced draws straight to the window: a widget can neither make its content
//! translucent as a whole, nor read what is behind it. But iced's software
//! renderer can also draw off screen, and accepts the same widgets as the GPU
//! one. The crate draws the content there, works on its pixels, and hands iced
//! an ordinary image. It takes no shader and no change to iced, and gives the
//! same result with both renderers.
//!
//! Two kinds of content do not follow:
//! - custom shaders are skipped, since only the GPU can draw them;
//! - geometry kept in a `canvas::Cache` belongs to the renderer that made it.
//!   When the window is drawn by the GPU, iced **panics** if the software
//!   renderer meets it. Use the crate's own `canvas::Cache` (feature
//!   `canvas`), or draw such a canvas without a cache.

use std::any::Any;
use std::cell::RefCell;
use std::pin::pin;
use std::sync::atomic::{AtomicU32, Ordering};
use std::task::{Context, Poll, Waker};

use iced::advanced::{image, renderer, text};
use iced::{Color, Font, Radians, Rectangle, Size, Vector};

use crate::pixels::Pixels;

/// With the `wgpu` feature, the renderer must also take shaders.
#[cfg(feature = "wgpu")]
#[doc(hidden)]
pub use iced_wgpu::primitive::Renderer as Shaders;

#[cfg(not(feature = "wgpu"))]
#[doc(hidden)]
pub trait Shaders {}

#[cfg(not(feature = "wgpu"))]
impl<R> Shaders for R {}

/// A renderer whose content can be captured: `iced::Renderer`, provided the
/// application keeps iced's `tiny-skia` feature (on by default). Without it,
/// content is drawn plainly, with no effect.
pub trait Offscreen:
    text::Renderer<Font = Font>
    + renderer::Headless
    + image::Renderer<Handle = image::Handle>
    + Shaders
    + 'static
{
}

impl<R> Offscreen for R where
    R: text::Renderer<Font = Font>
        + renderer::Headless
        + image::Renderer<Handle = image::Handle>
        + Shaders
        + 'static
{
}

/// No capture beyond this many pixels: the content is then drawn plainly.
const MAX_PIXELS: u64 = 4096 * 4096;

/// A widget does not know the scale of its window. Until it is told, twice
/// the logical size stays sharp everywhere.
static SCALE: AtomicU32 = AtomicU32::new(2.0_f32.to_bits());

/// Scale of the captures. The crate follows the scale changes iced reports;
/// an application that knows its scale from the start can give it here, which
/// saves work on a screen at 1.
pub fn set_scale(scale: f32) {
    if scale.is_finite() {
        SCALE.store(scale.clamp(0.5, 4.0).to_bits(), Ordering::Relaxed);
    }
}

pub fn scale() -> f32 {
    f32::from_bits(SCALE.load(Ordering::Relaxed))
}

/// Content captured from the screen area it covers.
#[derive(Debug)]
pub(crate) struct Shot {
    pub area: Rectangle,
    pub scale: f32,
    pub pixels: Pixels,
}

thread_local! {
    /// Off-screen renderers at rest. A capture may contain another one: each
    /// takes its own renderer out, and puts it back.
    static POOL: RefCell<Vec<Box<dyn Any>>> = const { RefCell::new(Vec::new()) };
}

fn borrow_renderer<R: Offscreen>(like: &R) -> Option<Box<R>> {
    let kept = POOL.with_borrow_mut(|pool| {
        let at = pool.iter().position(|r| r.is::<R>())?;
        pool.swap_remove(at).downcast::<R>().ok()
    });
    kept.or_else(|| {
        // The software renderer is ready at once: polling it a single time is
        // enough, and no executor is needed.
        let new = pin!(R::new(
            like.default_font(),
            like.default_size(),
            Some("tiny-skia")
        ));
        match new.poll(&mut Context::from_waker(Waker::noop())) {
            Poll::Ready(renderer) => renderer.map(Box::new),
            Poll::Pending => None,
        }
    })
}

/// Draws `area` of a content off screen, on a transparent background.
pub(crate) fn capture<R: Offscreen>(
    like: &R,
    area: Rectangle,
    draw: impl FnOnce(&mut R),
) -> Option<Shot> {
    let scale = scale();
    // On whole pixels, and a multiple of four: blurs work on a reduced image.
    let snap = |v: f32| (v * scale).floor() / scale;
    let length = |v: f32| ((v * scale).ceil().max(0.0) as u32 + 1).next_multiple_of(4);
    let size = Size::new(length(area.width), length(area.height));
    if area.width <= 0.0
        || area.height <= 0.0
        || u64::from(size.width) * u64::from(size.height) > MAX_PIXELS
    {
        return None;
    }
    let area = Rectangle {
        x: snap(area.x),
        y: snap(area.y),
        width: size.width as f32 / scale,
        height: size.height as f32 / scale,
    };

    let mut renderer = borrow_renderer(like)?;
    renderer.reset(Rectangle::with_size(area.size()));
    renderer.with_translation(Vector::new(-area.x, -area.y), draw);
    let bytes = renderer.screenshot(size, scale, Color::TRANSPARENT);
    POOL.with_borrow_mut(|pool| pool.push(renderer));

    Some(Shot {
        area,
        scale,
        pixels: Pixels::from_bytes(size, &bytes)?,
    })
}

/// Draws `handle` over what is already there, within `clip`.
pub(crate) fn show<R>(
    renderer: &mut R,
    handle: image::Handle,
    bounds: Rectangle,
    clip: Rectangle,
    opacity: f32,
) where
    R: image::Renderer<Handle = image::Handle>,
{
    /// iced loads images above this size in the background, and shows nothing
    /// meanwhile: these are loaded first.
    const IN_BACKGROUND: usize = 2 * 1024 * 1024;

    let loaded = match &handle {
        image::Handle::Rgba { pixels, .. } if pixels.len() >= IN_BACKGROUND => {
            renderer.load_image(&handle).ok()
        }
        _ => None,
    };
    // A layer of its own: within one, iced draws images under texts.
    renderer.with_layer(clip, |renderer| {
        renderer.draw_image(
            image::Image {
                handle,
                filter_method: image::FilterMethod::Linear,
                rotation: Radians(0.0),
                border_radius: 0.0.into(),
                opacity,
                snap: false,
            },
            bounds,
            bounds,
        );
    });
    drop(loaded);
}

/// A small drawing kept while its parameters stay the same.
#[derive(Default)]
pub(crate) struct Kept(RefCell<Option<(Vec<f32>, image::Handle)>>);

impl Kept {
    pub fn get(&self, key: &[f32], make: impl FnOnce() -> Pixels) -> image::Handle {
        let mut kept = self.0.borrow_mut();
        match &*kept {
            Some((old, handle)) if old == key => handle.clone(),
            _ => {
                let handle = make().into_handle();
                *kept = Some((key.to_vec(), handle.clone()));
                handle
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use iced::advanced::renderer::Quad;

    pub fn renderer() -> iced::Renderer {
        let new = pin!(<iced::Renderer as renderer::Headless>::new(
            Font::DEFAULT,
            16.0.into(),
            Some("tiny-skia"),
        ));
        match new.poll(&mut Context::from_waker(Waker::noop())) {
            Poll::Ready(Some(renderer)) => renderer,
            _ => panic!("no software renderer"),
        }
    }

    /// The GPU renderer, if this machine has one (a software driver will do).
    /// `WONDERFUL_GPU=1` makes it mandatory.
    #[cfg(any(feature = "canvas", feature = "wgpu"))]
    pub fn gpu() -> Option<iced::Renderer> {
        let new =
            <iced::Renderer as renderer::Headless>::new(Font::DEFAULT, 16.0.into(), Some("wgpu"));
        let found = iced::futures::executor::block_on(new);
        assert!(
            found.is_some() || std::env::var_os("WONDERFUL_GPU").is_none(),
            "no GPU renderer"
        );
        found
    }

    #[test]
    fn captures_an_area_on_a_transparent_background() {
        let red = Color::from_rgb(1.0, 0.0, 0.0);
        let area = Rectangle::new([100.0, 50.0].into(), Size::new(40.0, 20.0));
        let shot = capture(&renderer(), area, |r| {
            use iced::advanced::Renderer as _;
            // The left half only.
            r.fill_quad(
                Quad {
                    bounds: Rectangle::new(area.position(), Size::new(20.0, 20.0)),
                    ..Default::default()
                },
                red,
            );
        })
        .expect("captured");
        let at = |x: f32, y: f32| {
            shot.pixels.get(
                ((x - shot.area.x) * shot.scale) as u32,
                ((y - shot.area.y) * shot.scale) as u32,
            )
        };
        assert_eq!(at(110.0, 60.0), [255, 0, 0, 255]);
        assert_eq!(at(130.0, 60.0), [0, 0, 0, 0]);
    }

    #[test]
    fn an_empty_or_huge_area_is_refused() {
        let r = renderer();
        for size in [Size::new(0.0, 10.0), Size::new(1e6, 1e6)] {
            assert!(capture(&r, Rectangle::with_size(size), |_| {}).is_none());
        }
    }
}
