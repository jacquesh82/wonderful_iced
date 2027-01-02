//! The lines of a menu or of a list of options, in the panel that opens next to
//! its element. A highlight slides from one to the next, under the pointer or
//! by the keyboard.

use std::time::{Duration, Instant};

use iced::advanced::text::{self, Paragraph as _};
use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer};
use iced::{
    Border, Color, Element, Event, Font, Length, Padding, Pixels, Point, Rectangle, Size,
    alignment, keyboard, touch, window,
};

use crate::anchor::{AWAY, Anchored};
use crate::capture::{self, Kept, Offscreen};
use crate::check::tick;
use crate::layer::{self, Layer, layer};
use crate::list::time;
use crate::menu::Style;
use crate::motion::{self, Pace, Spring};
use crate::surface::{Paint, Surface};

pub(crate) const LEAVE: Pace = Pace::new(120, 0.0);
const SLIDE: Pace = Pace::new(130, 0.0);
const LIGHT: Pace = Pace::new(100, 0.0);
const SCROLL: Pace = Pace::new(140, 0.0);
/// Springs want values of the order of one.
const UNIT: f32 = 100.0;
/// Around the rows, and within each.
const AROUND: f32 = 5.0;
const PAD: f32 = 10.0;
const SEPARATOR: f32 = 9.0;
/// For the tick of the chosen one.
const MARK: f32 = 16.0;
/// Letters typed within this time of each other make a word.
const WORD: Duration = Duration::from_millis(800);

/// What the rows say to the widget that opened them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Say {
    Pick(usize),
    Close,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Row {
    pub label: String,
    /// At the end of the row, in a softer color.
    pub detail: Option<String>,
    pub enabled: bool,
    pub danger: bool,
    /// A line between two groups, and nothing else.
    pub separator: bool,
}

/// How the texts are written.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Writing {
    pub size: Option<Pixels>,
    pub font: Option<Font>,
}

impl Writing {
    pub fn text<Content, Renderer: text::Renderer<Font = Font>>(
        self,
        content: Content,
        bounds: Size,
        renderer: &Renderer,
    ) -> text::Text<Content, Font> {
        text::Text {
            content,
            bounds,
            size: self.size.unwrap_or_else(|| renderer.default_size()),
            line_height: text::LineHeight::default(),
            font: self.font.unwrap_or_else(|| renderer.default_font()),
            align_x: text::Alignment::Default,
            align_y: alignment::Vertical::Center,
            shaping: text::Shaping::Advanced,
            wrapping: text::Wrapping::None,
        }
    }

    pub fn measure<Renderer: text::Renderer<Font = Font>>(
        self,
        content: &str,
        renderer: &Renderer,
    ) -> Size {
        let text = self.text(content, Size::INFINITE, renderer);
        let size = Renderer::Paragraph::with_text(text).min_bounds();
        Size::new(size.width.ceil(), size.height.ceil())
    }
}

pub(crate) struct Rows<'a, Theme> {
    pub rows: Vec<Row>,
    /// Ticked; the others keep the same room for theirs.
    pub chosen: Option<Option<usize>>,
    pub writing: Writing,
    pub max_height: f32,
    pub style: std::rc::Rc<dyn Fn(&Theme) -> Style + 'a>,
}

impl<'a, Theme: 'a> Rows<'a, Theme> {
    /// The rows in their panel, as a block to open.
    pub fn panel<Renderer: Offscreen>(self) -> Layer<'a, Say, Theme, Renderer> {
        let style = self.style.clone();
        layer(Surface {
            content: Element::new(self),
            padding: Padding::new(AROUND),
            max_width: f32::INFINITY,
            paint: Box::new(move |theme: &Theme| {
                let style = style(theme);
                Paint {
                    background: style.background,
                    text: style.text,
                    edge: style.edge,
                    radius: style.radius,
                    shadow: style.shadow,
                }
            }),
        })
    }
}

/// The state of the rows, in the tree of their panel.
fn state_in(panel: &mut Tree) -> Option<&mut State> {
    let surface = panel.children.first_mut()?;
    let rows = surface.children.first_mut()?;
    Some(rows.state.downcast_mut())
}

/// To be called each time the panel opens.
pub(crate) fn begin(panel: &mut Tree, at: Begin) {
    if let Some(state) = state_in(panel) {
        *state = State::new(at);
    }
}

/// What is highlighted as the panel opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Begin {
    #[default]
    Nowhere,
    First,
    At(usize),
}

struct State {
    begin: Option<Begin>,
    at: Option<usize>,
    /// Top and height of the highlight.
    top: Spring,
    height: Spring,
    light: Spring,
    scroll: Spring,
    /// Pressed within the rows, and not released yet.
    pressed: bool,
    typed: String,
    typed_at: Option<Instant>,
    /// Top and height of each row.
    places: Vec<(f32, f32)>,
    /// What the rows ask for, until the view changes.
    natural: Option<f32>,
    /// Height of what shows.
    view: f32,
    tick: Kept,
}

impl State {
    fn new(begin: Begin) -> Self {
        Self {
            begin: Some(begin),
            at: None,
            top: Spring::rest(0.0),
            height: Spring::rest(0.0),
            light: Spring::rest(0.0),
            scroll: Spring::rest(0.0),
            pressed: false,
            typed: String::new(),
            typed_at: None,
            places: Vec::new(),
            natural: None,
            view: 0.0,
            tick: Kept::default(),
        }
    }

    fn total(&self) -> f32 {
        self.places.last().map_or(0.0, |(top, height)| top + height)
    }

    fn scroll_to(&mut self, y: f32, pace: Pace, now: Instant) {
        let y = y.clamp(0.0, (self.total() - self.view).max(0.0)) / UNIT;
        if self.scroll.target() != y {
            self.scroll.retarget(y, pace.effective(), now);
        }
    }

    /// Moves the highlight. It slides, unless there was none.
    fn light(&mut self, at: Option<usize>, now: Instant) {
        if self.at == at {
            return;
        }
        let was = self.at.is_some();
        self.at = at;
        let to = if at.is_some() { 1.0 } else { 0.0 };
        self.light.retarget(to, LIGHT.effective(), now);
        if let Some((top, height)) = at.and_then(|n| self.places.get(n)).copied() {
            let (top, height) = (top / UNIT, height / UNIT);
            if was {
                self.top.retarget(top, SLIDE.effective(), now);
                self.height.retarget(height, SLIDE.effective(), now);
            } else {
                (self.top, self.height) = (Spring::rest(top), Spring::rest(height));
            }
        }
    }

    /// The same, from the keyboard: the row comes in sight.
    fn go(&mut self, at: usize, pace: Pace, now: Instant) {
        self.light(Some(at), now);
        if let Some((top, height)) = self.places.get(at).copied() {
            let scroll = self.scroll.target() * UNIT;
            self.scroll_to(scroll.clamp(top + height - self.view, top), pace, now);
        }
    }

    fn row_at(&self, y: f32) -> Option<usize> {
        let y = y + self.scroll.target() * UNIT;
        self.places
            .iter()
            .position(|(top, height)| (*top..top + height).contains(&y))
    }

    fn moving(&self, now: Instant) -> bool {
        [&self.top, &self.height, &self.light, &self.scroll]
            .iter()
            .any(|spring| !spring.done(now))
    }
}

impl<Theme> Rows<'_, Theme> {
    fn mark(&self) -> f32 {
        if self.chosen.is_some() { MARK } else { 0.0 }
    }

    fn enabled(&self, n: usize) -> bool {
        self.rows
            .get(n)
            .is_some_and(|row| row.enabled && !row.separator)
    }

    /// The next row that answers, going round.
    fn step(&self, from: Option<usize>, back: bool) -> Option<usize> {
        let len = self.rows.len();
        let start = match (from, back) {
            (Some(n), false) => n + 1,
            (Some(n), true) => n + len - 1,
            (None, false) => 0,
            (None, true) => len.saturating_sub(1),
        };
        (0..len)
            .map(|k| {
                if back {
                    (start + len - k) % len
                } else {
                    (start + k) % len
                }
            })
            .find(|n| self.enabled(*n))
    }

    /// The row a word leads to, the current one included unless it is a single
    /// letter: typed again, it goes to the next.
    fn search(&self, word: &str, from: Option<usize>) -> Option<usize> {
        let word = word.to_lowercase();
        let len = self.rows.len();
        let start = match from {
            Some(n) if word.chars().count() == 1 => n + 1,
            Some(n) => n,
            None => 0,
        };
        (0..len)
            .map(|k| (start + k) % len)
            .find(|n| self.enabled(*n) && self.rows[*n].label.to_lowercase().starts_with(&word))
    }

    fn key(
        &self,
        state: &mut State,
        (key, modified, modifiers, repeat): (
            &keyboard::Key,
            &keyboard::Key,
            keyboard::Modifiers,
            bool,
        ),
        now: Instant,
        shell: &mut Shell<'_, Say>,
    ) {
        use keyboard::key::Named;
        let typing = state
            .typed_at
            .is_some_and(|at| now.saturating_duration_since(at) < WORD);
        if !typing {
            state.typed.clear();
        }
        let to = match key {
            keyboard::Key::Named(Named::ArrowDown) => self.step(state.at, false),
            keyboard::Key::Named(Named::ArrowUp) => self.step(state.at, true),
            keyboard::Key::Named(Named::Home) => self.step(None, false),
            keyboard::Key::Named(Named::End) => self.step(None, true),
            keyboard::Key::Named(Named::Space) if typing => {
                state.typed.push(' ');
                self.search(&state.typed, state.at)
            }
            keyboard::Key::Named(Named::Enter | Named::Space) => {
                if let Some(n) = state.at.filter(|n| self.enabled(*n) && !repeat) {
                    shell.publish(Say::Pick(n));
                }
                shell.capture_event();
                return;
            }
            // The application moves the focus on.
            keyboard::Key::Named(Named::Tab) => {
                shell.publish(Say::Close);
                return;
            }
            _ => match modified {
                keyboard::Key::Character(letter)
                    if !modifiers.command() && !modifiers.control() && !modifiers.alt() =>
                {
                    state.typed.push_str(letter);
                    state.typed_at = Some(now);
                    self.search(&state.typed, state.at)
                }
                _ => return,
            },
        };
        shell.capture_event();
        if let Some(n) = to {
            state.go(n, SCROLL, now);
            shell.request_redraw();
        }
    }
}

impl<Theme, Renderer> Widget<Say, Theme, Renderer> for Rows<'_, Theme>
where
    Renderer: Offscreen,
{
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::new(Begin::Nowhere))
    }

    fn diff(&self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<State>();
        state.natural = None;
        if state.at.is_some_and(|n| !self.enabled(n)) {
            state.light(None, Instant::now());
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
        let state = tree.state.downcast_mut::<State>();
        let writing = self.writing;
        let width = *state.natural.get_or_insert_with(|| {
            let line = writing.measure("X", renderer).height;
            let mut y = 0.0;
            state.places.clear();
            let widths = self.rows.iter().map(|row| {
                let height = if row.separator {
                    SEPARATOR
                } else {
                    (line + 11.0).round()
                };
                state.places.push((y, height));
                y += height;
                let detail = row.detail.as_deref().map_or(0.0, |detail| {
                    2.0 * PAD + writing.measure(detail, renderer).width
                });
                writing.measure(&row.label, renderer).width + detail
            });
            widths.fold(0.0, f32::max)
        });
        let natural = Size::new(
            width + 2.0 * PAD + self.mark(),
            state.total().min(self.max_height),
        );
        let size = limits.resolve(Length::Shrink, Length::Shrink, natural);
        state.view = size.height;
        let now = Instant::now();
        match state.begin.take() {
            Some(Begin::At(n)) if self.enabled(n) => state.go(n, Pace::new(0, 0.0), now),
            Some(Begin::First | Begin::At(_)) => {
                if let Some(n) = self.step(None, false) {
                    state.light(Some(n), now);
                }
            }
            _ => {}
        }
        state.scroll_to(state.scroll.target() * UNIT, SCROLL, now);
        layout::Node::new(size)
    }

    fn operate(
        &mut self,
        _tree: &mut Tree,
        layout: Layout<'_>,
        _renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        for row in self.rows.iter().filter(|row| !row.separator) {
            operation.text(None, layout.bounds(), &row.label);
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
        shell: &mut Shell<'_, Say>,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<State>();
        let now = time(event);
        let bounds = layout.bounds();
        let under = |state: &State| {
            cursor
                .position_over(bounds)
                .and_then(|p| state.row_at(p.y - bounds.y))
                .filter(|n| self.enabled(*n))
        };
        match event {
            Event::Mouse(mouse::Event::CursorMoved { .. })
            | Event::Touch(touch::Event::FingerMoved { .. }) => {
                let at = under(state);
                state.light(at, now);
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
            | Event::Touch(touch::Event::FingerPressed { .. })
                if cursor.is_over(bounds) =>
            {
                let at = under(state);
                state.light(at, now);
                state.pressed = true;
                shell.capture_event();
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
            | Event::Touch(touch::Event::FingerLifted { .. })
                if state.pressed =>
            {
                state.pressed = false;
                shell.capture_event();
                if let Some(n) = under(state) {
                    shell.publish(Say::Pick(n));
                }
            }
            Event::Mouse(mouse::Event::WheelScrolled { delta }) if cursor.is_over(bounds) => {
                let (by, pace) = match delta {
                    mouse::ScrollDelta::Lines { y, .. } => (y * 60.0, SCROLL),
                    mouse::ScrollDelta::Pixels { y, .. } => (*y, Pace::new(0, 0.0)),
                };
                state.scroll_to(state.scroll.target() * UNIT - by, pace, now);
                let at = under(state);
                state.light(at, now);
                shell.capture_event();
                shell.request_redraw();
            }
            Event::Keyboard(keyboard::Event::KeyPressed {
                key,
                modified_key,
                modifiers,
                repeat,
                ..
            }) => self.key(state, (key, modified_key, *modifiers, *repeat), now, shell),
            _ => {}
        }
        motion::next_frame(shell, state.moving(now), bounds, viewport);
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &Renderer,
    ) -> mouse::Interaction {
        let state = tree.state.downcast_ref::<State>();
        let bounds = layout.bounds();
        let row = cursor
            .position_over(bounds)
            .and_then(|p| state.row_at(p.y - bounds.y));
        if row.is_some_and(|n| self.enabled(n)) {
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
        let style = (self.style)(theme);
        let bounds = layout.bounds();
        let Some(clip) = bounds.intersection(viewport) else {
            return;
        };
        let scroll = state.scroll.value(now) * UNIT;
        let quad = |bounds: Rectangle, radius: f32| renderer::Quad {
            bounds,
            border: Border::default().rounded(radius),
            ..Default::default()
        };
        let place = |top: f32, height: f32| Rectangle {
            y: bounds.y + top - scroll,
            height,
            ..bounds
        };
        // In software, iced only cuts a text when its limits go past the layer.
        let past = clip.expand(1.0);
        renderer.with_layer(clip, |renderer| {
            let light = state.light.value(now).clamp(0.0, 1.0);
            if light > 0.0 {
                let (top, height) = (state.top.value(now), state.height.value(now));
                renderer.fill_quad(
                    quad(
                        place(top * UNIT, height * UNIT),
                        (style.radius - AROUND).max(4.0),
                    ),
                    style.highlight.scale_alpha(light),
                );
            }
            for (n, (row, (top, height))) in self.rows.iter().zip(&state.places).enumerate() {
                let place = place(*top, *height);
                if !place.intersects(&clip) {
                    continue;
                }
                if row.separator {
                    let line = Rectangle {
                        x: place.x + PAD,
                        y: place.center_y().floor(),
                        width: (place.width - 2.0 * PAD).max(0.0),
                        height: 1.0,
                    };
                    renderer.fill_quad(quad(line, 0.0), style.text.scale_alpha(0.14));
                    continue;
                }
                let alpha = if row.enabled { 1.0 } else { 0.45 };
                let color = if row.danger { style.danger } else { style.text };
                let text = self.writing.text(row.label.clone(), place.size(), renderer);
                renderer.fill_text(
                    text,
                    Point::new(place.x + PAD + self.mark(), place.center_y()),
                    color.scale_alpha(alpha),
                    past,
                );
                if let Some(detail) = &row.detail {
                    let text = text::Text {
                        align_x: text::Alignment::Right,
                        ..self.writing.text(detail.clone(), place.size(), renderer)
                    };
                    renderer.fill_text(
                        text,
                        Point::new(place.x + place.width - PAD, place.center_y()),
                        style.detail.scale_alpha(alpha),
                        past,
                    );
                }
                if self.chosen == Some(Some(n)) {
                    let side = MARK;
                    let scale = capture::scale();
                    let [r, g, b, a] = style.tick.into_linear();
                    let handle = state.tick.get(&[side, scale, r, g, b, a], || {
                        tick(side, scale, 1.0, style.tick)
                    });
                    let at = Rectangle::new(
                        Point::new(place.x + PAD * 0.5, place.center_y() - side / 2.0),
                        Size::new(side, side),
                    );
                    capture::show(renderer, handle, at, clip, alpha);
                }
            }
            let total = state.total();
            if total > bounds.height + 0.5 {
                let share = bounds.height / total;
                let bar = Rectangle {
                    x: bounds.x + bounds.width - 3.0,
                    y: bounds.y + scroll * share,
                    width: 3.0,
                    height: bounds.height * share,
                };
                renderer.fill_quad(quad(bar, 1.5), style.text.scale_alpha(0.25));
            }
        });
    }
}

/// The panel above the page, and what its rows lead to.
pub(crate) struct Picking<'a, 'b, Message, Theme, Renderer> {
    pub panel: Anchored<'a, 'b, Say, Theme, Renderer>,
    pub open: &'b mut bool,
    pub pick: &'b (dyn Fn(usize) -> Option<Message> + 'a),
}

impl<Message, Theme, Renderer> overlay::Overlay<Message, Theme, Renderer>
    for Picking<'_, '_, Message, Theme, Renderer>
where
    Renderer: Offscreen,
{
    fn layout(&mut self, renderer: &Renderer, window: Size) -> layout::Node {
        self.panel.layout(renderer, window)
    }

    fn operate(&mut self, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
        self.panel.operate(layout, renderer, operation);
    }

    fn update(
        &mut self,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
    ) {
        let mut said = Vec::new();
        let mut inner = Shell::new(&mut said);
        self.panel
            .update(event, layout, cursor, renderer, clipboard, &mut inner);
        match inner.redraw_request() {
            window::RedrawRequest::NextFrame => shell.request_redraw(),
            window::RedrawRequest::At(at) => shell.request_redraw_at(at),
            window::RedrawRequest::Wait => {}
        }
        if inner.is_event_captured() {
            shell.capture_event();
        }
        // The first word is the last: then it is closed.
        if let Some(say) = said.first().filter(|_| *self.open) {
            *self.open = false;
            self.panel.answers = false;
            layer::send_away(self.panel.tree, AWAY, LEAVE, time(event));
            shell.request_redraw();
            if let Say::Pick(n) = say
                && let Some(message) = (self.pick)(*n)
            {
                shell.publish(message);
            }
        }
    }

    fn mouse_interaction(
        &self,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.panel.mouse_interaction(layout, cursor, renderer)
    }

    fn draw(
        &self,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
    ) {
        self.panel.draw(renderer, theme, style, layout, cursor);
    }
}

/// A color that stays readable on a background close to it.
pub(crate) fn readable(color: Color, text: Color) -> Color {
    crate::mix(color, text, 0.3)
}
