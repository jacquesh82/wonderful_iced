//! Pixels the crate computes itself: blur, and small shapes given by distance.

use iced::advanced::image::Handle;
use iced::{Color, Point, Size};

/// RGBA, premultiplied by alpha.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Pixels {
    width: usize,
    height: usize,
    data: Vec<[u8; 4]>,
}

impl Pixels {
    pub fn from_bytes(size: Size<u32>, bytes: &[u8]) -> Option<Self> {
        let (data, rest) = bytes.as_chunks::<4>();
        let (width, height) = (size.width as usize, size.height as usize);
        (rest.is_empty() && data.len() == width * height).then(|| Self {
            width,
            height,
            data: data.to_vec(),
        })
    }

    /// Computes every pixel of a `size` drawing (logical) at `scale`, from the
    /// logical position of its center.
    pub fn paint(size: Size, scale: f32, color: impl Fn(Point) -> Color + Sync) -> Self {
        /// Below this many pixels, starting a thread takes longer than painting.
        const PER_THREAD: usize = 32 * 1024;

        let width = (size.width * scale).ceil().max(1.0) as usize;
        let height = (size.height * scale).ceil().max(1.0) as usize;
        let mut data = vec![[0; 4]; width * height];
        let paint = |first: usize, rows: &mut [[u8; 4]]| {
            for (n, pixel) in rows.iter_mut().enumerate() {
                let (x, y) = (n % width, first + n / width);
                let at = Point::new((x as f32 + 0.5) / scale, (y as f32 + 0.5) / scale);
                let c = color(at);
                let byte = |v: f32| (v * c.a * 255.0).round() as u8;
                *pixel = [byte(c.r), byte(c.g), byte(c.b), byte(1.0)];
            }
        };
        let most = std::thread::available_parallelism().map_or(1, |n| n.get().min(4));
        let threads = (data.len() / PER_THREAD).clamp(1, most);
        if threads == 1 {
            paint(0, &mut data);
        } else {
            let rows = height.div_ceil(threads);
            std::thread::scope(|scope| {
                for (n, part) in data.chunks_mut(rows * width).enumerate() {
                    let paint = &paint;
                    scope.spawn(move || paint(n * rows, part));
                }
            });
        }
        Self {
            width,
            height,
            data,
        }
    }

    #[cfg(feature = "wgpu")]
    pub fn size(&self) -> (u32, u32) {
        (self.width as u32, self.height as u32)
    }

    #[cfg(feature = "wgpu")]
    pub fn bytes(&self) -> &[u8] {
        self.data.as_flattened()
    }

    pub fn width(&self) -> f32 {
        self.width as f32
    }

    #[cfg(test)]
    pub fn get(&self, x: u32, y: u32) -> [u8; 4] {
        self.data[y as usize * self.width + x as usize]
    }

    /// Color between the four nearest pixels, 0 to 255, premultiplied.
    pub fn sample(&self, x: f32, y: f32) -> [f32; 4] {
        let x = (x - 0.5).clamp(0.0, (self.width - 1) as f32);
        let y = (y - 0.5).clamp(0.0, (self.height - 1) as f32);
        let (x0, y0) = (x as usize, y as usize);
        let (x1, y1) = ((x0 + 1).min(self.width - 1), (y0 + 1).min(self.height - 1));
        let (fx, fy) = (x - x0 as f32, y - y0 as f32);
        let row = |y: usize| {
            let (a, b) = (
                self.data[y * self.width + x0],
                self.data[y * self.width + x1],
            );
            std::array::from_fn::<f32, 4, _>(|c| {
                f32::from(a[c]) + (f32::from(b[c]) - f32::from(a[c])) * fx
            })
        };
        let (a, b) = (row(y0), row(y1));
        std::array::from_fn(|c| a[c] + (b[c] - a[c]) * fy)
    }

    /// Gaussian blur of deviation `sigma`, in pixels. A wide blur leaves no
    /// detail: the result is then up to four times smaller, and as many times
    /// quicker to compute.
    pub fn blurred(&self, sigma: f32) -> Self {
        let factor = match sigma {
            s if s >= 8.0 => 4,
            s if s >= 4.0 => 2,
            _ => 1,
        };
        let sigma = sigma / factor as f32;
        // Three boxes in a row are close to a Gaussian.
        let radius = ((4.0 * sigma * sigma + 1.0).sqrt() - 1.0) / 2.0;
        let mut out = self.reduced(factor);
        for _ in 0..3 {
            out = out.box_blur_turned(radius);
        }
        // Each pass blurs the rows and swaps rows and columns.
        for _ in 0..3 {
            out = out.box_blur_turned(radius);
        }
        out
    }

    pub fn reduced(&self, factor: usize) -> Self {
        if factor == 1 {
            return self.clone();
        }
        let (width, height) = (self.width.div_ceil(factor), self.height.div_ceil(factor));
        let mut data = Vec::with_capacity(width * height);
        for y in 0..height {
            for x in 0..width {
                let mut sum = [0u32; 4];
                let mut count = 0;
                for sy in y * factor..((y + 1) * factor).min(self.height) {
                    for sx in x * factor..((x + 1) * factor).min(self.width) {
                        let p = self.data[sy * self.width + sx];
                        for c in 0..4 {
                            sum[c] += u32::from(p[c]);
                        }
                        count += 1;
                    }
                }
                data.push(sum.map(|s| ((s + count / 2) / count) as u8));
            }
        }
        Self {
            width,
            height,
            data,
        }
    }

    /// Averages each row over `radius` pixels on both sides (fractions count:
    /// a blur that fades never steps), and turns rows into columns.
    fn box_blur_turned(&self, radius: f32) -> Self {
        let whole = radius as usize;
        let part = radius - whole as f32;
        let weight = 1.0 / (2.0 * radius + 1.0);
        let last = self.width - 1;
        let mut data = vec![[0; 4]; self.data.len()];
        for (y, row) in self.data.chunks_exact(self.width).enumerate() {
            let px = |x: isize| row[x.clamp(0, last as isize) as usize].map(f32::from);
            let reach = whole as isize;
            let mut sum = [0.0f32; 4];
            for x in -reach..=reach {
                let p = px(x);
                for c in 0..4 {
                    sum[c] += p[c];
                }
            }
            for x in 0..self.width as isize {
                let (before, after) = (px(x - reach - 1), px(x + reach + 1));
                let left = px(x - reach);
                data[x as usize * self.height + y] = std::array::from_fn(|c| {
                    ((sum[c] + (before[c] + after[c]) * part) * weight + 0.5) as u8
                });
                for c in 0..4 {
                    sum[c] += after[c] - left[c];
                }
            }
        }
        Self {
            width: self.height,
            height: self.width,
            data,
        }
    }

    /// The image iced draws: iced wants colors that are not premultiplied.
    pub fn into_handle(self) -> Handle {
        let mut bytes = Vec::with_capacity(self.data.len() * 4);
        for [r, g, b, a] in self.data {
            let straight = |v: u8| match a {
                0 => 0,
                255 => v,
                _ => ((u32::from(v) * 255 + u32::from(a) / 2) / u32::from(a)).min(255) as u8,
            };
            bytes.extend([straight(r), straight(g), straight(b), a]);
        }
        Handle::from_rgba(self.width as u32, self.height as u32, bytes)
    }
}

/// Distance from `p` to the segment `a`–`b`.
pub(crate) fn to_segment(p: Point, a: Point, b: Point) -> f32 {
    let (ab, ap) = (b - a, p - a);
    let length = ab.x * ab.x + ab.y * ab.y;
    let t = if length > 0.0 {
        ((ap.x * ab.x + ap.y * ab.y) / length).clamp(0.0, 1.0)
    } else {
        0.0
    };
    p.distance(a + ab * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(color: Color) -> Pixels {
        Pixels::paint(Size::new(40.0, 24.0), 1.0, |_| color)
    }

    #[test]
    fn a_plain_color_stays_the_same_under_any_blur() {
        let source = plain(Color::from_rgba8(200, 100, 40, 0.5));
        for sigma in [0.0, 0.3, 2.0, 5.0, 12.0] {
            let blurred = source.blurred(sigma);
            for p in &blurred.data {
                for c in 0..4 {
                    assert!(p[c].abs_diff(source.data[0][c]) <= 1, "{sigma}: {p:?}");
                }
            }
        }
    }

    #[test]
    fn no_blur_changes_nothing() {
        let source = Pixels::paint(Size::new(16.0, 8.0), 1.0, |p| {
            Color::from_rgb(p.x / 16.0, p.y / 8.0, 0.5)
        });
        assert_eq!(source.blurred(0.0), source);
    }

    #[test]
    fn blur_spreads_light_without_losing_any() {
        let dot = Pixels::paint(Size::new(41.0, 41.0), 1.0, |p| {
            if p.distance(Point::new(20.5, 20.5)) < 5.0 {
                Color::WHITE
            } else {
                Color::TRANSPARENT
            }
        });
        let light = |p: &Pixels| p.data.iter().map(|p| f64::from(p[3])).sum::<f64>();
        let blurred = dot.blurred(3.0);
        assert!((light(&blurred) / light(&dot) - 1.0).abs() < 0.05);
        assert!(blurred.get(20, 20)[3] < 255);
        assert!(blurred.get(20, 13)[3] > 0);
        // The same on both axes.
        assert!(blurred.get(20, 13)[3].abs_diff(blurred.get(13, 20)[3]) <= 1);
    }

    #[test]
    fn iced_gets_colors_that_are_not_premultiplied() {
        let Handle::Rgba { pixels, .. } = plain(Color::from_rgba8(200, 100, 40, 0.5)).into_handle()
        else {
            panic!("expected pixels");
        };
        for (got, wanted) in pixels[..3].iter().zip([200u8, 100, 40]) {
            assert!(got.abs_diff(wanted) <= 1);
        }
        assert_eq!(pixels[3], 128);
    }

    #[test]
    fn a_large_drawing_has_no_seam() {
        // Painted by several threads; each pixel tells its own row.
        let big = Pixels::paint(Size::new(700.0, 250.0), 1.0, |p| {
            Color::from_rgb8(p.y as u8, (p.x / 4.0) as u8, 0)
        });
        for y in 0..250 {
            for x in [0, 350, 699] {
                assert_eq!(big.get(x, y), [y as u8, (x / 4) as u8, 0, 255]);
            }
        }
    }
}
