//! One option out of a list that opens under the field.
//!
//! ```
//! use wonderful_iced::select;
//!
//! #[derive(Clone)]
//! enum Message {
//!     City(usize),
//! }
//!
//! fn view(city: Option<usize>) -> iced::Element<'static, Message> {
//!     select(["Lyon", "Paris", "Rennes"], city)
//!         .placeholder("City")
//!         .on_select(Message::City)
//!         .into()
//! }
//! ```
//!
//! For two to five short options, [`segmented()`](crate::segmented()) shows them
//! all at once.
//!
//! The list opens by itself, on the chosen option, and scrolls when it is long.
//! From the keyboard, Space, Enter and the arrows open it, and letters go to the
//! option they begin.

use iced::advanced::widget::Id;
use iced::theme::palette::Extended;
use iced::{Alignment, Color, Element, Font, Length, Padding, Pixels};

use crate::anchor::{Place, Side};
use crate::capture::Offscreen;
use crate::catalog::{Catalog, StyleFn};
use crate::menu::{self, styled};
use crate::opener::{Face, Label, Opener};
use crate::rows::{Row, Rows, Writing};

/// Colors and shape of the field. Those of the list are a [`menu::Style`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Style {
    pub background: Color,
    pub text: Color,
    /// Keyboard focus ring.
    pub focus: Color,
    pub radius: f32,
}

impl Style {
    pub fn from_theme(theme: &iced::Theme) -> Self {
        Self::from_palette(theme.extended_palette())
    }

    /// The same, for any theme with such a palette.
    pub fn from_palette(p: &Extended) -> Self {
        let text = p.background.base.text;
        Self {
            background: text.scale_alpha(0.09),
            text,
            focus: p.primary.base.color,
            radius: 10.0,
        }
    }
}

pub struct Select<'a, Message, Theme = iced::Theme> {
    labels: Vec<String>,
    selected: Option<usize>,
    placeholder: String,
    on_select: Option<Box<dyn Fn(usize) -> Message + 'a>>,
    width: Length,
    max_height: f32,
    writing: Writing,
    id: Option<Id>,
    style: Option<StyleFn<'a, Theme, Style>>,
    menu_style: Option<StyleFn<'a, Theme, menu::Style>>,
}

/// A field that shows the option at index `selected`, if any, and opens the list
/// of them all; disabled until [`Select::on_select`] is given.
pub fn select<'a, Message, Theme>(
    labels: impl IntoIterator<Item = impl Into<String>>,
    selected: impl Into<Option<usize>>,
) -> Select<'a, Message, Theme> {
    Select {
        labels: labels.into_iter().map(Into::into).collect(),
        selected: selected.into(),
        placeholder: String::new(),
        on_select: None,
        width: Length::Shrink,
        max_height: 280.0,
        writing: Writing::default(),
        id: None,
        style: None,
        menu_style: None,
    }
}

impl<'a, Message, Theme> Select<'a, Message, Theme> {
    /// Receives the index of the option chosen.
    pub fn on_select(mut self, f: impl Fn(usize) -> Message + 'a) -> Self {
        self.on_select = Some(Box::new(f));
        self
    }

    /// Shown while nothing is chosen.
    pub fn placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    /// Width of the field: that of the widest option by default. The list is at
    /// least as wide.
    pub fn width(mut self, width: impl Into<Length>) -> Self {
        self.width = width.into();
        self
    }

    /// Height from which the list scrolls: 280 by default.
    pub fn max_height(mut self, height: impl Into<Pixels>) -> Self {
        self.max_height = height.into().0;
        self
    }

    /// Size of the text.
    pub fn size(mut self, size: impl Into<Pixels>) -> Self {
        self.writing.size = Some(size.into());
        self
    }

    pub fn font(mut self, font: Font) -> Self {
        self.writing.font = Some(font);
        self
    }

    /// To give it the focus from the application.
    pub fn id(mut self, id: impl Into<Id>) -> Self {
        self.id = Some(id.into());
        self
    }

    pub fn style(mut self, style: impl Fn(&Theme) -> Style + 'a) -> Self {
        self.style = Some(Box::new(style));
        self
    }

    /// Style of the list, that of a menu.
    pub fn menu_style(mut self, style: impl Fn(&Theme) -> menu::Style + 'a) -> Self {
        self.menu_style = Some(Box::new(style));
        self
    }
}

impl<'a, Message, Theme, Renderer> From<Select<'a, Message, Theme>>
    for Element<'a, Message, Theme, Renderer>
where
    Message: 'a,
    Theme: Catalog + 'a,
    Renderer: Offscreen,
{
    fn from(select: Select<'a, Message, Theme>) -> Self {
        let chosen = select.selected.and_then(|n| select.labels.get(n)).cloned();
        let face = Label {
            faint: chosen.is_none(),
            text: chosen.unwrap_or_else(|| select.placeholder.clone()),
            // Choosing another option does not move what is around.
            widest: if select.width == Length::Shrink {
                let mut all = select.labels.clone();
                all.push(select.placeholder);
                all
            } else {
                Vec::new()
            },
            writing: select.writing,
        };
        let rows = Rows {
            rows: select
                .labels
                .into_iter()
                .map(|label| Row {
                    label,
                    enabled: true,
                    ..Row::default()
                })
                .collect(),
            chosen: Some(select.selected),
            writing: select.writing,
            max_height: select.max_height,
            style: styled(select.menu_style),
        };
        let style = select.style;
        let (selected, on_select) = (select.selected, select.on_select);
        Element::new(Opener {
            face: Element::new(face),
            paint: Box::new(move |theme: &Theme| {
                let style = style
                    .as_ref()
                    .map_or_else(|| theme.select(), |style| style(theme));
                Face {
                    background: style.background,
                    text: Some(style.text),
                    focus: style.focus,
                    radius: style.radius,
                }
            }),
            padding: Padding::from([8, 12]),
            width: select.width,
            arrow: true,
            enabled: on_select.is_some(),
            id: select.id,
            panel: rows.panel(),
            place: Place {
                side: Side::Bottom,
                align: Alignment::Start,
                gap: 4.0,
                wide: true,
            },
            current: selected,
            pick: Box::new(move |n| {
                let f = on_select.as_ref()?;
                (selected != Some(n)).then(|| f(n))
            }),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anchor::tests::{Window, frame, pixel};
    use crate::press::tests::{down, key, letter, moved, up};
    use iced::keyboard::key::Named;
    use iced::{Event, Point, Theme, mouse};

    type View = Element<'static, usize, Theme, iced::Renderer>;

    const FIELD: Point = Point::new(20.0, 15.0);
    /// The field is 37 high, the rows 32; the first one starts at 46.
    const FIRST: Point = Point::new(30.0, 62.0);
    const THIRD: Point = Point::new(30.0, 126.0);

    fn view(selected: Option<usize>) -> View {
        let labels = (0..26u8).map(|n| format!("{}{}", char::from(b'A' + n), "bc"));
        select(labels, selected)
            .width(200)
            .max_height(128)
            .menu_style(|theme| menu::Style {
                background: Color::from_rgb(1.0, 0.0, 0.0),
                ..menu::Style::from_theme(theme)
            })
            .on_select(|n| n)
            .into()
    }

    fn click(w: &mut Window, selected: Option<usize>, at: Point) -> Vec<usize> {
        w.send(view(selected), &[moved(at), down(), up(), frame()], at)
    }

    fn type_keys(w: &mut Window, selected: Option<usize>, keys: &[Event]) -> Vec<usize> {
        keys.iter()
            .flat_map(|key| w.send(view(selected), &[key.clone(), frame()], FIRST))
            .collect()
    }

    #[test]
    fn it_gives_the_option_pressed() {
        let mut w = Window::new();
        click(&mut w, None, FIELD);
        assert_eq!(click(&mut w, None, THIRD), [2]);
        click(&mut w, Some(2), FIELD);
        // Already chosen: nothing to say.
        assert!(click(&mut w, Some(2), THIRD).is_empty());
        click(&mut w, Some(2), FIELD);
        assert_eq!(click(&mut w, Some(2), FIRST), [0]);
    }

    #[test]
    fn it_opens_on_the_chosen_one_in_sight() {
        let mut w = Window::new();
        click(&mut w, Some(10), FIELD);
        // The last of the four rows in sight.
        assert_eq!(click(&mut w, Some(10), FIRST), [7]);
        let down = key(Named::ArrowDown);
        let keys = [key(Named::Enter), down, key(Named::Enter)];
        let mut w = Window::new();
        w.focus(view(Some(10)), 0);
        assert_eq!(type_keys(&mut w, Some(10), &keys), [11]);
    }

    #[test]
    fn it_scrolls() {
        let mut w = Window::new();
        click(&mut w, None, FIELD);
        let wheel = Event::Mouse(mouse::Event::WheelScrolled {
            delta: mouse::ScrollDelta::Pixels { x: 0.0, y: -64.0 },
        });
        w.send(view(None), std::slice::from_ref(&wheel), THIRD);
        assert_eq!(click(&mut w, None, THIRD), [4]);
        // No further than its end.
        click(&mut w, None, FIELD);
        for _ in 0..30 {
            w.send(view(None), std::slice::from_ref(&wheel), THIRD);
        }
        assert_eq!(click(&mut w, None, THIRD), [24]);
    }

    #[test]
    fn letters_go_to_an_option() {
        let mut w = Window::new();
        w.focus(view(None), 0);
        let enter = || key(Named::Enter);
        let keys = [enter(), letter("t"), letter("B"), enter()];
        assert_eq!(type_keys(&mut w, None, &keys), [19]);
    }

    #[test]
    fn its_list_is_as_wide_as_the_field() {
        let mut w = Window::new();
        click(&mut w, None, FIELD);
        let seen = w.rest(|| view(None));
        assert_eq!(pixel(&seen, 190, 62), [255, 0, 0]);
        assert_ne!(pixel(&seen, 210, 62), [255, 0, 0]);
    }

    #[test]
    fn a_row_cut_by_the_end_of_the_list_does_not_go_past_it() {
        let view = || -> View {
            select(["MMMM"; 9], None)
                .max_height(112)
                .on_select(|n| n)
                .into()
        };
        let mut w = Window::new();
        w.send(view(), &[moved(FIELD), down(), up(), frame()], FIELD);
        let seen = w.rest(view);
        let dark = |y| (40..70).any(|x| pixel(&seen, x, y)[0] < 90);
        // The list ends at 158, in the middle of the text of the fourth row.
        assert!((150..158).any(dark));
        assert!(!(158..172).any(dark));
    }

    #[test]
    fn without_an_answer_it_stays_closed() {
        let view = || -> View { select(["A", "B"], None).into() };
        let mut w = Window::new();
        w.send(view(), &[moved(FIELD), down(), up(), frame()], FIELD);
        let click = [moved(FIRST), down(), up(), frame()];
        assert!(w.send(view(), &click, FIRST).is_empty());
        assert_eq!(w.focused(view()), None);
    }
}
