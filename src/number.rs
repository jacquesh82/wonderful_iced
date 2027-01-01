//! A number whose digits each roll to their new value.
//!
//! The caller gives the value and its formatted text: language, unit and
//! decimals stay in its hands. Digits are tracked by rank from the right (units
//! stay units when the number grows longer); they roll up when the value rises
//! and down when it falls.

use std::cmp::Ordering;
use std::time::Instant;

use iced::advanced::text::{self, Paragraph as _};
use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, mouse, renderer};
use iced::{
    Color, Element, Event, Font, Length, Pixels, Point, Rectangle, Size, alignment, window,
};

use crate::motion::{self, Pace, Spring};

const ROLL: Pace = Pace::new(420, 0.0);

pub struct Number {
    value: f64,
    text: String,
    size: Option<Pixels>,
    font: Option<Font>,
    color: Option<Color>,
}

/// The number `value`, shown as `text`.
pub fn number(value: f64, text: impl Into<String>) -> Number {
    Number {
        value,
        text: text.into(),
        size: None,
        font: None,
        color: None,
    }
}

impl Number {
    pub fn size(mut self, size: impl Into<Pixels>) -> Self {
        self.size = Some(size.into());
        self
    }

    pub fn font(mut self, font: Font) -> Self {
        self.font = Some(font);
        self
    }

    pub fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }
}

/// Digits of the text, last one first.
fn digits(text: &str) -> impl Iterator<Item = u8> + '_ {
    text.chars()
        .rev()
        .filter_map(|c| c.to_digit(10))
        .map(|d| d as u8)
}

/// Steps from one digit to the next, in the direction of the number; the
/// shortest way round when the value has no direction.
fn step(old: u8, new: u8, trend: Option<Ordering>) -> i32 {
    let up = (i32::from(new) - i32::from(old)).rem_euclid(10);
    match trend {
        Some(Ordering::Greater) => up,
        Some(Ordering::Less) if up > 0 => up - 10,
        _ if up > 5 => up - 10,
        _ => up,
    }
}

struct Digit {
    /// Position on the wheel, repeating every ten.
    roll: Spring,
    /// Opacity of a digit that has just appeared.
    shown: Spring,
}

struct State {
    value: f64,
    text: String,
    /// By rank from the right.
    digits: Vec<Digit>,
    /// Width of each character, set by the layout.
    widths: Vec<f32>,
    /// Own width of each digit, 0 to 9.
    faces: [f32; 10],
}

impl State {
    fn new(value: f64, text: &str) -> Self {
        Self {
            value,
            text: text.to_owned(),
            digits: digits(text)
                .map(|d| Digit {
                    roll: Spring::rest(f32::from(d)),
                    shown: Spring::rest(1.0),
                })
                .collect(),
            widths: Vec::new(),
            faces: [0.0; 10],
        }
    }

    fn change(&mut self, value: f64, text: &str, pace: Pace, now: Instant) {
        let trend = value.partial_cmp(&self.value);
        let mut count = 0;
        for (rank, new) in digits(text).enumerate() {
            count += 1;
            if rank == self.digits.len() {
                let mut shown = Spring::rest(0.0);
                shown.retarget(1.0, pace, now);
                self.digits.push(Digit {
                    roll: Spring::rest(0.0),
                    shown,
                });
            }
            let roll = &mut self.digits[rank].roll;
            let old = roll.target().rem_euclid(10.0);
            let by = step(old.round() as u8 % 10, new, trend);
            if by != 0 {
                // Back to the first turn: the position never grows without end.
                roll.shift(old - roll.target());
                roll.retarget(old + by as f32, pace, now);
            }
        }
        self.digits.truncate(count);
        self.value = value;
        text.clone_into(&mut self.text);
    }

    fn moving(&self, now: Instant) -> bool {
        self.digits
            .iter()
            .any(|d| !d.roll.done(now) || !d.shown.done(now))
    }
}

impl<Message, Theme, Renderer> Widget<Message, Theme, Renderer> for Number
where
    Renderer: text::Renderer<Font = Font>,
{
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::new(self.value, &self.text))
    }

    fn diff(&self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<State>();
        if state.text != self.text {
            state.change(self.value, &self.text, ROLL.effective(), Instant::now());
        } else {
            state.value = self.value;
        }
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
        let size = self.size.unwrap_or_else(|| renderer.default_size());
        let font = self.font.unwrap_or_else(|| renderer.default_font());
        let measure = |c: char| {
            Renderer::Paragraph::with_text(text::Text {
                content: c.encode_utf8(&mut [0; 4]),
                bounds: Size::INFINITE,
                size,
                line_height: text::LineHeight::default(),
                font,
                align_x: text::Alignment::Default,
                align_y: alignment::Vertical::Top,
                shaping: text::Shaping::Advanced,
                wrapping: text::Wrapping::None,
            })
            .min_width()
        };
        // Every digit gets the same width: nothing shakes while rolling.
        let state = tree.state.downcast_mut::<State>();
        state.faces = std::array::from_fn(|n| measure(char::from(b'0' + n as u8)));
        let digit = state.faces.iter().copied().fold(0.0, f32::max);
        state.widths = self
            .text
            .chars()
            .map(|c| {
                if c.is_ascii_digit() {
                    digit
                } else {
                    measure(c)
                }
            })
            .collect();
        layout::atomic(
            limits,
            state.widths.iter().sum::<f32>(),
            f32::from(text::LineHeight::default().to_absolute(size)),
        )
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

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        if let Event::Window(window::Event::RedrawRequested(now)) = event {
            let moving = tree.state.downcast_ref::<State>().moving(*now);
            motion::next_frame(shell, moving, layout.bounds(), viewport);
        }
    }

    fn draw(
        &self,
        tree: &Tree,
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
        let state = tree.state.downcast_ref::<State>();
        let now = Instant::now();
        let color = self.color.unwrap_or(style.text_color);
        if state.moving(now) {
            // Digits coming in and out stay within the line. The software
            // renderer only clips this text to its layer, and only when the
            // requested clip exceeds it: hence the margin.
            renderer.with_layer(clip, |renderer| {
                self.paint(state, renderer, bounds, clip.expand(1.0), color, now);
            });
        } else {
            self.paint(state, renderer, bounds, clip, color, now);
        }
    }
}

impl Number {
    fn paint<Renderer: text::Renderer<Font = Font>>(
        &self,
        state: &State,
        renderer: &mut Renderer,
        bounds: Rectangle,
        clip: Rectangle,
        color: Color,
        now: Instant,
    ) {
        let size = self.size.unwrap_or_else(|| renderer.default_size());
        let font = self.font.unwrap_or_else(|| renderer.default_font());
        // Placed from the left at its own width: the software renderer redraws
        // from this position, so centered text would leave a trail.
        let mut write = |c: char, x: f32, width: f32, dy: f32, alpha: f32| {
            renderer.fill_text(
                text::Text {
                    content: c.to_string(),
                    bounds: Size::new(width.ceil() + 1.0, bounds.height),
                    size,
                    line_height: text::LineHeight::default(),
                    font,
                    align_x: text::Alignment::Left,
                    align_y: alignment::Vertical::Top,
                    shaping: text::Shaping::Advanced,
                    wrapping: text::Wrapping::None,
                },
                Point::new(x, bounds.y + dy),
                color.scale_alpha(alpha),
                clip,
            );
        };

        let mut rank = state.digits.len();
        let mut x = bounds.x;
        for (c, width) in self.text.chars().zip(&state.widths) {
            let left = x;
            x += width;
            if !c.is_ascii_digit() {
                write(c, left, *width, 0.0, 1.0);
                continue;
            }
            rank -= 1;
            let digit = &state.digits[rank];
            let shown = digit.shown.value(now).clamp(0.0, 1.0);
            let at = digit.roll.value(now);
            let part = at - at.floor();
            let mut face = |n: f32, dy: f32, alpha: f32| {
                let n = n.rem_euclid(10.0) as u8 % 10;
                let own = state.faces[usize::from(n)];
                write(
                    char::from(b'0' + n),
                    left + (width - own) / 2.0,
                    own,
                    dy * bounds.height,
                    shown * alpha,
                );
            };
            face(at.floor(), -part, 1.0 - part * part);
            if part > 0.001 {
                face(at.floor() + 1.0, 1.0 - part, part * (2.0 - part));
            }
        }
    }
}

impl<'a, Message, Theme, Renderer> From<Number> for Element<'a, Message, Theme, Renderer>
where
    Renderer: text::Renderer<Font = Font> + 'a,
{
    fn from(number: Number) -> Self {
        Element::new(number)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn targets(s: &State) -> Vec<i32> {
        s.digits
            .iter()
            .map(|d| d.roll.target().round() as i32)
            .collect()
    }

    #[test]
    fn direction_follows_the_value() {
        assert_eq!(step(9, 0, Some(Ordering::Greater)), 1);
        assert_eq!(step(0, 9, Some(Ordering::Less)), -1);
        assert_eq!(step(2, 8, Some(Ordering::Greater)), 6);
        assert_eq!(step(8, 2, Some(Ordering::Less)), -6);
        assert_eq!(step(4, 4, Some(Ordering::Less)), 0);
        // No direction: the shortest way round.
        assert_eq!(step(1, 9, None), -2);
    }

    #[test]
    fn units_stay_units_when_the_number_grows_longer() {
        let now = Instant::now();
        let mut s = State::new(99.0, "99 %");
        s.change(100.0, "100 %", ROLL, now);
        // 9 → 10, 9 → 10 (one step up), and a 1 that appears.
        assert_eq!(targets(&s), [10, 10, 1]);
        assert!(s.moving(now));
        s.change(99.0, "99 %", ROLL, now + Duration::from_secs(5));
        assert_eq!(targets(&s), [-1, -1]);
    }

    #[test]
    fn the_position_stays_bounded() {
        let mut now = Instant::now();
        let mut s = State::new(0.0, "0");
        for n in 1..500 {
            now += Duration::from_millis(40);
            s.change(f64::from(n), &(n % 10).to_string(), ROLL, now);
            assert!(s.digits[0].roll.target().abs() <= 20.0);
        }
        now += Duration::from_secs(5);
        assert!(!s.moving(now));
        assert_eq!(s.digits[0].roll.value(now).rem_euclid(10.0), 9.0);
    }
}
