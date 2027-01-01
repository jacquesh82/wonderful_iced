//! A choice between a few options: the pill slides, stretching like a drop.

use std::time::Instant;

use iced::advanced::text::{self, Paragraph as _};
use iced::advanced::widget::{Id, Operation, Tree, tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, mouse, renderer};
use iced::theme::palette::Extended;
use iced::{
    Border, Color, Element, Event, Font, Length, Pixels, Point, Rectangle, Size, alignment, window,
};

use crate::catalog::{Catalog, StyleFn};
use crate::mix;
use crate::motion::{self, Pace, Spring};
use crate::press::{By, Go, Press};

/// The edge that leads goes first, the other one catches up.
const LEAD: Pace = Pace::new(170, 0.0);
const FOLLOW: Pace = Pace::new(300, 0.0);
/// Gap between the pill and the edge of the track.
const PAD: f32 = 3.0;

/// Colors of a segmented control.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Style {
    pub track: Color,
    pub pill: Color,
    pub text: Color,
    pub text_selected: Color,
    /// Keyboard focus ring.
    pub focus: Color,
}

impl Style {
    pub fn from_theme(theme: &iced::Theme) -> Self {
        Self::from_palette(theme.extended_palette())
    }

    /// The same, for any theme with such a palette.
    pub fn from_palette(p: &Extended) -> Self {
        let text = p.background.base.text;
        Self {
            track: text.scale_alpha(0.09),
            pill: p.primary.base.color,
            text,
            text_selected: p.primary.base.text,
            focus: p.primary.base.color,
        }
    }
}

pub struct Segmented<'a, Message, Theme = iced::Theme> {
    labels: Vec<String>,
    selected: usize,
    on_select: Option<Box<dyn Fn(usize) -> Message + 'a>>,
    width: Length,
    size: Option<Pixels>,
    font: Option<Font>,
    height: f32,
    id: Option<Id>,
    style: Option<StyleFn<'a, Theme, Style>>,
}

/// Options side by side, the one at index `selected` being chosen; disabled
/// until [`Segmented::on_select`] is given.
pub fn segmented<'a, Message, Theme>(
    labels: impl IntoIterator<Item = impl Into<String>>,
    selected: usize,
) -> Segmented<'a, Message, Theme> {
    Segmented {
        labels: labels.into_iter().map(Into::into).collect(),
        selected,
        on_select: None,
        width: Length::Shrink,
        size: None,
        font: None,
        height: 34.0,
        id: None,
        style: None,
    }
}

impl<'a, Message, Theme> Segmented<'a, Message, Theme> {
    pub fn on_select(mut self, f: impl Fn(usize) -> Message + 'a) -> Self {
        self.on_select = Some(Box::new(f));
        self
    }

    /// By default, each option takes the room of its text; with any other
    /// width, they share it equally.
    pub fn width(mut self, width: impl Into<Length>) -> Self {
        self.width = width.into();
        self
    }

    pub fn height(mut self, height: f32) -> Self {
        self.height = height.max(4.0 * PAD);
        self
    }

    /// Size of the text.
    pub fn size(mut self, size: impl Into<Pixels>) -> Self {
        self.size = Some(size.into());
        self
    }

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

struct State {
    /// Edges of the pill, counted in options: 1.5 is the middle of the second.
    left: Spring,
    right: Spring,
    press: Press,
    /// The option under the pointer, or the last one that was.
    over: Spring,
    /// Where each option starts, and where the last one ends.
    stops: Vec<f32>,
}

impl State {
    fn select(&mut self, n: usize, now: Instant) {
        let (left, right) = (n as f32, n as f32 + 1.0);
        if self.left.target() == left {
            return;
        }
        let (first, second) = if left > self.left.target() {
            (FOLLOW, LEAD)
        } else {
            (LEAD, FOLLOW)
        };
        self.left.retarget(left, first.effective(), now);
        self.right.retarget(right, second.effective(), now);
    }

    /// Abscissa of a position counted in options.
    fn x(&self, at: f32) -> f32 {
        let last = self.stops.len().saturating_sub(2);
        let n = (at.max(0.0) as usize).min(last);
        match (self.stops.get(n), self.stops.get(n + 1)) {
            (Some(a), Some(b)) => a + (b - a) * (at - n as f32).clamp(0.0, 1.0),
            _ => 0.0,
        }
    }

    fn option_at(&self, x: f32) -> Option<usize> {
        self.stops
            .windows(2)
            .position(|s| (s[0]..s[1]).contains(&x))
    }
}

impl<Message, Theme, Renderer> Widget<Message, Theme, Renderer> for Segmented<'_, Message, Theme>
where
    Theme: Catalog,
    Renderer: text::Renderer<Font = Font>,
{
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State {
            left: Spring::rest(self.selected as f32),
            right: Spring::rest(self.selected as f32 + 1.0),
            press: Press::new(),
            over: Spring::rest(0.0),
            stops: Vec::new(),
        })
    }

    fn diff(&self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<State>();
        state.select(self.selected, Instant::now());
        if self.on_select.is_none() {
            state.press.disable();
        }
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
        let size = self.size.unwrap_or_else(|| renderer.default_size());
        let font = self.font.unwrap_or_else(|| renderer.default_font());
        let mut widths: Vec<f32> = self
            .labels
            .iter()
            .map(|label| {
                let text = Renderer::Paragraph::with_text(text::Text {
                    content: label.as_str(),
                    bounds: Size::INFINITE,
                    size,
                    line_height: text::LineHeight::default(),
                    font,
                    align_x: text::Alignment::Default,
                    align_y: alignment::Vertical::Top,
                    shaping: text::Shaping::Advanced,
                    wrapping: text::Wrapping::None,
                });
                (text.min_width() + self.height * 0.8).ceil()
            })
            .collect();
        let natural = widths.iter().sum::<f32>() + 2.0 * PAD;
        let limits = limits.width(self.width).height(self.height);
        let bounds = limits.resolve(self.width, self.height, Size::new(natural, self.height));
        if self.width != Length::Shrink || bounds.width < natural {
            let share = (bounds.width - 2.0 * PAD).max(0.0) / widths.len().max(1) as f32;
            widths.fill(share);
        }
        let mut x = PAD;
        let state = tree.state.downcast_mut::<State>();
        state.stops = std::iter::once(x)
            .chain(widths.into_iter().map(|width| {
                x += width;
                x
            }))
            .collect();
        layout::Node::new(bounds)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        _renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        if self.on_select.is_some() {
            operation.focusable(
                self.id.as_ref(),
                layout.bounds(),
                &mut tree.state.downcast_mut::<State>().press,
            );
        }
        for label in &self.labels {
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
        let bounds = layout.bounds();
        let under = cursor
            .position_over(bounds)
            .and_then(|p| state.option_at(p.x - bounds.x));
        if let Some(f) = &self.on_select {
            let was = state.press.hovered();
            let by = state.press.update(event, under.is_some(), true, now, shell);
            if let Some(n) = under.filter(|_| state.press.hovered()) {
                // The veil follows the pointer, but does not come from afar.
                if !was {
                    state.over = Spring::rest(n as f32);
                } else if state.over.target() != n as f32 {
                    state.over.retarget(n as f32, FOLLOW.effective(), now);
                }
            }
            let chosen = match (by, state.press.travel(event, shell)) {
                (Some(By::Pointer), _) => under,
                (_, None) => None,
                (_, Some(Go::First)) => (!self.labels.is_empty()).then_some(0),
                (_, Some(Go::Last)) => self.labels.len().checked_sub(1),
                (_, Some(Go::Step(step))) => self
                    .selected
                    .checked_add_signed(step.into())
                    .filter(|n| *n < self.labels.len()),
            };
            if let Some(n) = chosen
                && n != self.selected
            {
                shell.publish(f(n));
            }
        }
        let moving = !state.left.done(now)
            || !state.right.done(now)
            || !state.over.done(now)
            || state.press.moving(now);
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
        if self.on_select.is_some() && cursor.is_over(layout.bounds()) {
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
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_ref::<State>();
        let now = Instant::now();
        let style = self
            .style
            .as_ref()
            .map_or_else(|| theme.segmented(), |style| style(theme));
        let alpha = if self.on_select.is_some() { 1.0 } else { 0.45 };
        let bounds = layout.bounds();
        let mut fill = |bounds: Rectangle, border: Border, color: Color| {
            renderer.fill_quad(
                renderer::Quad {
                    bounds,
                    border: border.rounded(bounds.height / 2.0),
                    ..Default::default()
                },
                color.scale_alpha(alpha),
            );
        };
        if state.press.focused() {
            fill(
                bounds.expand(3.0),
                Border::default().width(2.0).color(style.focus),
                Color::TRANSPARENT,
            );
        }
        fill(bounds, Border::default(), style.track);

        let hover = state.press.hover(now);
        if hover > 0.0 {
            let at = state.over.value(now);
            let (left, right) = (state.x(at), state.x(at + 1.0));
            let veil = Rectangle {
                x: bounds.x + left,
                y: bounds.y + PAD,
                width: right - left,
                height: bounds.height - 2.0 * PAD,
            };
            let color = style.text.scale_alpha(0.1 * hover);
            fill(veil, Border::default(), color);
        }

        let (left, right) = (state.left.value(now), state.right.value(now));
        let give = 1.5 * state.press.value(now);
        let pill = Rectangle {
            x: bounds.x + state.x(left),
            y: bounds.y + PAD,
            width: state.x(right) - state.x(left),
            height: bounds.height - 2.0 * PAD,
        }
        .shrink(give);
        if self.selected < self.labels.len() && pill.width > 0.0 {
            fill(pill, Border::default(), style.pill);
        }

        let size = self.size.unwrap_or_else(|| renderer.default_size());
        let font = self.font.unwrap_or_else(|| renderer.default_font());
        for (n, label) in self.labels.iter().enumerate() {
            let [Some(a), Some(b)] = [state.stops.get(n), state.stops.get(n + 1)] else {
                continue;
            };
            // Share of the option the pill covers.
            let n = n as f32;
            let covered = (right.min(n + 1.0) - left.max(n)).clamp(0.0, 1.0);
            renderer.fill_text(
                text::Text {
                    content: label.clone(),
                    bounds: Size::new(b - a, bounds.height),
                    size,
                    line_height: text::LineHeight::default(),
                    font,
                    align_x: text::Alignment::Center,
                    align_y: alignment::Vertical::Center,
                    shaping: text::Shaping::Advanced,
                    wrapping: text::Wrapping::None,
                },
                Point::new(bounds.x + (a + b) / 2.0, bounds.center_y()),
                mix(style.text, style.text_selected, covered).scale_alpha(alpha),
                *viewport,
            );
        }
    }
}

impl<'a, Message, Theme, Renderer> From<Segmented<'a, Message, Theme>>
    for Element<'a, Message, Theme, Renderer>
where
    Message: 'a,
    Theme: Catalog + 'a,
    Renderer: text::Renderer<Font = Font> + 'a,
{
    fn from(segmented: Segmented<'a, Message, Theme>) -> Self {
        Element::new(segmented)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture::tests::renderer;
    use crate::press::tests::{Dyn, down, key, moved, play, tree, up};
    use iced::advanced::widget::operation::Focusable;
    use iced::keyboard::key::Named;

    fn laid(w: &mut Dyn<'_, usize, iced::Renderer>, r: &iced::Renderer) -> (Tree, Size) {
        let mut t = tree(w);
        let limits = layout::Limits::new(Size::ZERO, Size::new(600.0, 100.0));
        let size = w.layout(&mut t, r, &limits).size();
        (t, size)
    }

    #[test]
    fn the_pointer_and_the_arrows_choose() {
        let r = renderer();
        let mut s = segmented(["One", "Two", "Three"], 1)
            .width(306)
            .on_select(|n| n);
        let w: &mut Dyn<'_, usize, iced::Renderer> = &mut s;
        let (mut t, size) = laid(w, &r);
        assert_eq!(size.width, 306.0);
        let third = Point::new(280.0, 15.0);
        let mut send = |t: &mut Tree, events: &[_]| play(w, t, &r, size, events);
        assert_eq!(send(&mut t, &[(down(), third), (up(), third)]), [2]);
        // Already chosen: nothing to say.
        let second = Point::new(150.0, 15.0);
        assert!(send(&mut t, &[(down(), second), (up(), second)]).is_empty());
        // Arrows need the focus.
        assert!(send(&mut t, &[(key(Named::ArrowLeft), third)]).is_empty());
        t.state.downcast_mut::<State>().press.focus();
        assert_eq!(send(&mut t, &[(key(Named::ArrowLeft), third)]), [0]);
        assert_eq!(send(&mut t, &[(key(Named::ArrowRight), third)]), [2]);
        assert_eq!(send(&mut t, &[(key(Named::Home), third)]), [0]);
        assert_eq!(send(&mut t, &[(key(Named::End), third)]), [2]);
    }

    #[test]
    fn the_veil_follows_the_pointer_from_where_it_enters() {
        let r = renderer();
        let mut s = segmented(["One", "Two", "Three"], 1)
            .width(306)
            .on_select(|n| n);
        let w: &mut Dyn<'_, usize, iced::Renderer> = &mut s;
        let (mut t, size) = laid(w, &r);
        let mut to = |t: &mut Tree, x: f32| {
            let p = Point::new(x, 15.0);
            play(w, t, &r, size, &[(moved(p), p)]);
            let state = t.state.downcast_ref::<State>();
            let over = (state.over.value(Instant::now()), state.over.target());
            (state.press.hovered(), over)
        };
        // At once on the third option, then towards the first.
        assert_eq!(to(&mut t, 280.0), (true, (2.0, 2.0)));
        let (lit, (at, target)) = to(&mut t, 20.0);
        assert!(lit && at > 1.0 && target == 0.0, "{at} {target}");
        // Out, it fades where it is.
        assert!(!to(&mut t, 900.0).0);
        assert_eq!(t.state.downcast_ref::<State>().over.target(), 0.0);
    }

    #[test]
    fn the_pill_stretches_then_settles() {
        let r = renderer();
        let mut s = segmented(["One", "Two", "Three"], 0).on_select(|n| n);
        let w: &mut Dyn<'_, usize, iced::Renderer> = &mut s;
        let (mut t, _) = laid(w, &r);
        let state = t.state.downcast_mut::<State>();
        let start = Instant::now();
        state.select(2, start);
        let width = |ms| {
            let now = start + std::time::Duration::from_millis(ms);
            state.right.value(now) - state.left.value(now)
        };
        assert!(width(90) > 1.2);
        assert_eq!(width(3000), 1.0);
    }
}
