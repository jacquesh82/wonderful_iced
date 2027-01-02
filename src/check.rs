//! A checkbox whose tick draws itself, with its label.

use std::time::Instant;

use iced::advanced::text::{self, Paragraph as _};
use iced::advanced::widget::{Id, Operation, Tree, tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, image, layout, mouse, renderer};
use iced::theme::palette::Extended;
use iced::{
    Border, Color, Element, Event, Font, Length, Point, Rectangle, Size, alignment, window,
};

use crate::capture::{self, Kept};
use crate::catalog::{Catalog, StyleFn};
use crate::mix;
use crate::motion::{self, Pace, Spring};
use crate::pixels::{self, Pixels};
use crate::press::Press;

const DRAW: Pace = Pace::new(260, 0.0);
const ERASE: Pace = Pace::new(140, 0.0);

/// Colors of a checkbox.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Style {
    pub border: Color,
    /// Fill once checked; also the keyboard focus ring.
    pub fill: Color,
    pub tick: Color,
}

impl Style {
    pub fn from_theme(theme: &iced::Theme) -> Self {
        Self::from_palette(theme.extended_palette())
    }

    /// The same, for any theme with such a palette.
    pub fn from_palette(p: &Extended) -> Self {
        let base = p.background.base;
        Self {
            border: mix(base.color, base.text, 0.5),
            fill: p.primary.base.color,
            tick: p.primary.base.text,
        }
    }
}

pub struct Check<'a, Message, Theme = iced::Theme> {
    on: bool,
    on_toggle: Option<Box<dyn Fn(bool) -> Message + 'a>>,
    size: f32,
    label: Option<String>,
    text_size: Option<iced::Pixels>,
    font: Option<Font>,
    id: Option<Id>,
    style: Option<StyleFn<'a, Theme, Style>>,
}

/// A checkbox in the `on` state; disabled until [`Check::on_toggle`] is given.
pub fn check<'a, Message, Theme>(on: bool) -> Check<'a, Message, Theme> {
    Check {
        on,
        on_toggle: None,
        size: 20.0,
        label: None,
        text_size: None,
        font: None,
        id: None,
        style: None,
    }
}

impl<'a, Message, Theme> Check<'a, Message, Theme> {
    pub fn on_toggle(mut self, f: impl Fn(bool) -> Message + 'a) -> Self {
        self.on_toggle = Some(Box::new(f));
        self
    }

    /// Side of the box.
    pub fn size(mut self, size: f32) -> Self {
        self.size = size.max(8.0);
        self
    }

    /// Text beside the box, in the current text color. A press on it counts as
    /// a press on the box.
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// Size of the label.
    pub fn text_size(mut self, size: impl Into<iced::Pixels>) -> Self {
        self.text_size = Some(size.into());
        self
    }

    /// Font of the label.
    pub fn font(mut self, font: Font) -> Self {
        self.font = Some(font);
        self
    }

    pub fn id(mut self, id: impl Into<Id>) -> Self {
        self.id = Some(id.into());
        self
    }

    pub fn style(mut self, style: impl Fn(&Theme) -> Style + 'a) -> Self {
        self.style = Some(Box::new(style));
        self
    }
}

/// The label as iced wants it, in `bounds`.
fn written<Content, Renderer: text::Renderer<Font = Font>>(
    content: Content,
    bounds: Size,
    size: Option<iced::Pixels>,
    font: Option<Font>,
    renderer: &Renderer,
) -> text::Text<Content, Font> {
    text::Text {
        content,
        bounds,
        size: size.unwrap_or_else(|| renderer.default_size()),
        line_height: text::LineHeight::default(),
        font: font.unwrap_or_else(|| renderer.default_font()),
        align_x: text::Alignment::Default,
        align_y: alignment::Vertical::Top,
        shaping: text::Shaping::Advanced,
        wrapping: text::Wrapping::default(),
    }
}

struct State {
    drawn: Spring,
    press: Press,
    tick: Kept,
}

fn place(on: bool) -> f32 {
    if on { 1.0 } else { 0.0 }
}

/// The first `progress` of the tick, in a square of side `side`.
pub(crate) fn tick(side: f32, scale: f32, progress: f32, color: Color) -> Pixels {
    let at = |x: f32, y: f32| Point::new(x * side, y * side);
    let (start, turn, end) = (at(0.26, 0.53), at(0.43, 0.70), at(0.75, 0.33));
    let (down, up) = (start.distance(turn), turn.distance(end));
    let length = progress.clamp(0.0, 1.0) * (down + up);
    let first = start + (turn - start) * (length / down).min(1.0);
    let second = turn + (end - turn) * ((length - down) / up).clamp(0.0, 1.0);
    let half = side * 0.055;
    Pixels::paint(Size::new(side, side), scale, |p| {
        let mut distance = pixels::to_segment(p, start, first);
        if length > down {
            distance = distance.min(pixels::to_segment(p, turn, second));
        }
        color.scale_alpha(((half - distance) * scale + 0.5).clamp(0.0, 1.0))
    })
}

impl<Message, Theme, Renderer> Widget<Message, Theme, Renderer> for Check<'_, Message, Theme>
where
    Theme: Catalog,
    Renderer: image::Renderer<Handle = image::Handle> + text::Renderer<Font = Font>,
{
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State {
            drawn: Spring::rest(place(self.on)),
            press: Press::new(),
            tick: Kept::default(),
        })
    }

    fn diff(&self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<State>();
        let to = place(self.on);
        if state.drawn.target() != to {
            let pace = if self.on { DRAW } else { ERASE };
            state.drawn.retarget(to, pace.effective(), Instant::now());
        }
        if self.on_toggle.is_none() {
            state.press.disable();
        }
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Shrink, Length::Shrink)
    }

    fn layout(
        &mut self,
        _tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let square = layout::Node::new(Size::new(self.size, self.size));
        let Some(label) = &self.label else {
            return layout::Node::with_children(
                limits.resolve(Length::Shrink, Length::Shrink, square.size()),
                vec![square],
            );
        };
        let left = self.size * 1.5;
        let room = Size::new((limits.max().width - left).max(0.0), f32::INFINITY);
        let text = written(label.as_str(), room, self.text_size, self.font, renderer);
        let line = f32::from(text.line_height.to_absolute(text.size));
        let text = Renderer::Paragraph::with_text(text).min_bounds();
        // The box sits in the middle of the first line.
        let (down, text_down) = (
            ((line - self.size) / 2.0).max(0.0),
            ((self.size - line) / 2.0).max(0.0),
        );
        let natural = Size::new(
            left + text.width,
            (down + self.size).max(text_down + text.height),
        );
        layout::Node::with_children(
            limits.resolve(Length::Shrink, Length::Shrink, natural),
            vec![
                square.move_to(Point::new(0.0, down)),
                // Rounded up: at its exact width, the last word may wrap.
                layout::Node::new(Size::new(text.width.ceil(), text.height))
                    .move_to(Point::new(left, text_down)),
            ],
        )
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        _renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        if self.on_toggle.is_some() {
            operation.focusable(
                self.id.as_ref(),
                layout.bounds(),
                &mut tree.state.downcast_mut::<State>().press,
            );
        }
        if let Some(label) = &self.label {
            operation.text(None, layout.bounds(), label);
        }
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<State>();
        let now = match event {
            Event::Window(window::Event::RedrawRequested(now)) => *now,
            _ => Instant::now(),
        };
        let over = cursor.is_over(layout.bounds());
        let enabled = self.on_toggle.is_some();
        if state
            .press
            .update(event, over, enabled, now, shell)
            .is_some()
            && let Some(f) = &self.on_toggle
        {
            shell.publish(f(!self.on));
        }
        let moving = !state.drawn.done(now) || state.press.moving(now);
        motion::next_frame(shell, moving, layout.bounds(), viewport);
    }

    fn mouse_interaction(
        &self,
        _tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &Renderer,
    ) -> mouse::Interaction {
        if self.on_toggle.is_some() && cursor.is_over(layout.bounds()) {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::default()
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        inherited: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_ref::<State>();
        let now = Instant::now();
        let drawn = state.drawn.value(now).clamp(0.0, 1.0);
        let style = self
            .style
            .as_ref()
            .map_or_else(|| theme.check(), |style| style(theme));
        let alpha = if self.on_toggle.is_some() { 1.0 } else { 0.45 };
        let mut parts = layout.children();
        let Some(bounds) = parts.next().map(|square| square.bounds()) else {
            return;
        };
        if let (Some(label), Some(place)) = (&self.label, parts.next()) {
            let place = place.bounds();
            let text = written(
                label.clone(),
                place.size(),
                self.text_size,
                self.font,
                renderer,
            );
            let color = inherited.text_color.scale_alpha(alpha);
            renderer.fill_text(text, place.position(), color, *viewport);
        }
        // The box gives a little under the finger.
        let square = bounds.shrink(self.size * 0.06 * state.press.value(now));
        let radius = self.size * 0.28;

        // The fill is there before the tick is half drawn.
        let fill = (drawn * 2.0).min(1.0);
        let edge = mix(style.border, style.fill, fill);
        let hover = state.press.hover(now);
        if hover > 0.0 {
            renderer.fill_quad(
                renderer::Quad {
                    bounds: bounds.expand(4.0 * hover),
                    border: Border::default().rounded(radius + 4.0 * hover),
                    ..Default::default()
                },
                edge.scale_alpha(0.25 * hover),
            );
        }
        if state.press.focused() {
            renderer.fill_quad(
                renderer::Quad {
                    bounds: bounds.expand(3.0),
                    border: Border::default()
                        .rounded(radius + 3.0)
                        .width(2.0)
                        .color(style.fill),
                    ..Default::default()
                },
                Color::TRANSPARENT,
            );
        }
        renderer.fill_quad(
            renderer::Quad {
                bounds: square,
                border: Border::default()
                    .rounded(radius)
                    .width(1.5)
                    .color(edge.scale_alpha(alpha)),
                ..Default::default()
            },
            style.fill.scale_alpha(fill * alpha),
        );
        if drawn > 0.01
            && let Some(clip) = bounds.intersection(viewport)
        {
            let scale = capture::scale();
            let [r, g, b, a] = style.tick.into_linear();
            let key = [self.size, scale, drawn, r, g, b, a];
            let handle = state
                .tick
                .get(&key, || tick(self.size, scale, drawn, style.tick));
            capture::show(renderer, handle, square, clip, alpha);
        }
    }
}

impl<'a, Message, Theme, Renderer> From<Check<'a, Message, Theme>>
    for Element<'a, Message, Theme, Renderer>
where
    Message: 'a,
    Theme: Catalog + 'a,
    Renderer: image::Renderer<Handle = image::Handle> + text::Renderer<Font = Font> + 'a,
{
    fn from(check: Check<'a, Message, Theme>) -> Self {
        Element::new(check)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tick_grows_along_its_stroke() {
        let ink = |progress: f32| {
            let pixels = tick(20.0, 2.0, progress, Color::WHITE);
            (0..40)
                .flat_map(|y| (0..40).map(move |x| (x, y)))
                .map(|(x, y)| u32::from(pixels.get(x, y)[3]))
                .sum::<u32>()
        };
        let steps: Vec<u32> = [0.1, 0.3, 0.6, 1.0].into_iter().map(ink).collect();
        assert!(steps.is_sorted_by(|a, b| a < b), "{steps:?}");
        // Halfway, the long branch has barely started.
        let half = tick(20.0, 2.0, 0.4, Color::WHITE);
        assert_eq!(half.get(29, 14)[3], 0);
        assert!(tick(20.0, 2.0, 1.0, Color::WHITE).get(29, 14)[3] > 200);
    }

    #[test]
    fn its_label_answers_and_wraps() {
        use crate::capture::tests::renderer;
        use crate::press::tests::{Dyn, down, play, tree, up};

        let r = renderer();
        let laid = |label: Option<&str>, width: f32| {
            let mut c = check(false).on_toggle(|on| on);
            c.label = label.map(str::to_owned);
            let w: &mut Dyn<'_, bool, iced::Renderer> = &mut c;
            let mut t = tree(w);
            let limits = layout::Limits::new(Size::ZERO, Size::new(width, 400.0));
            let node = w.layout(&mut t, &r, &limits);
            let inside = Point::new(node.size().width - 4.0, 10.0);
            let sent = play(
                w,
                &mut t,
                &r,
                node.size(),
                &[(down(), inside), (up(), inside)],
            );
            (node, sent)
        };
        let (alone, _) = laid(None, 600.0);
        assert_eq!(alone.size(), Size::new(20.0, 20.0));

        let label = "Close the shutters before the night";
        let (wide, sent) = laid(Some(label), 600.0);
        assert!(wide.size().width > 100.0);
        // Pressed on its last letter.
        assert_eq!(sent, [true]);

        let (narrow, _) = laid(Some(label), 120.0);
        assert!(narrow.size().width <= 120.0);
        assert!(narrow.size().height > 1.8 * wide.size().height);
        // The box stays on the first line.
        assert_eq!(narrow.children()[0].bounds(), wide.children()[0].bounds());
    }
}
