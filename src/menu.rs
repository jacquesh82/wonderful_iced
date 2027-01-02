//! Commands that open next to an element.
//!
//! ```
//! use iced::widget::text;
//! use wonderful_iced::menu::{self, menu};
//!
//! #[derive(Clone)]
//! enum Message {
//!     Rename,
//!     Delete,
//! }
//!
//! fn view(locked: bool) -> iced::Element<'static, Message> {
//!     menu(
//!         text("File"),
//!         [
//!             menu::item("Rename").detail("F2").on_press(Message::Rename),
//!             menu::separator(),
//!             menu::item("Delete")
//!                 .danger()
//!                 .on_press_maybe((!locked).then_some(Message::Delete)),
//!         ],
//!     )
//!     .into()
//! }
//! ```
//!
//! It opens by itself when the element is pressed, and closes once a command is
//! chosen: nothing to keep in the application. The element only has to be seen:
//! a text or an icon, not a button, which would keep the press for itself.
//!
//! From the keyboard, the element takes the focus. Space, Enter and the arrows
//! open it; the arrows, Home and End then go from one command to another, and
//! letters to the one they begin.

use std::rc::Rc;

use iced::advanced::widget::Id;
use iced::theme::palette::Extended;
use iced::{Alignment, Color, Element, Font, Length, Padding, Pixels};

use crate::anchor::Place;
pub use crate::anchor::Side;
use crate::capture::Offscreen;
use crate::catalog::{Catalog, StyleFn};
use crate::opener::{Face, Opener};
use crate::rows::{Row, Rows, Writing, readable};
use crate::surface::raised;

/// Colors and shape of a menu, or of the options of a `select`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Style {
    pub background: Color,
    pub text: Color,
    /// What is at the end of a command.
    pub detail: Color,
    /// Commands that cannot be undone.
    pub danger: Color,
    /// Under the current command.
    pub highlight: Color,
    /// The tick of the chosen option.
    pub tick: Color,
    /// Keyboard focus ring of the element.
    pub focus: Color,
    /// A line around it; none when transparent.
    pub edge: Color,
    pub shadow: Color,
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
            background: raised(p),
            text,
            detail: text.scale_alpha(0.65),
            danger: readable(p.danger.base.color, text),
            highlight: text.scale_alpha(0.1),
            tick: readable(p.primary.base.color, text),
            focus: p.primary.base.color,
            edge: text.scale_alpha(0.12),
            shadow: Color::BLACK.scale_alpha(0.28),
            radius: 11.0,
        }
    }
}

/// A command of a menu, or a line between two groups.
#[derive(Debug, Clone)]
pub struct Item<Message> {
    row: Row,
    message: Option<Message>,
}

/// A command, disabled until [`Item::on_press`] is given.
pub fn item<Message>(label: impl Into<String>) -> Item<Message> {
    Item {
        row: Row {
            label: label.into(),
            ..Row::default()
        },
        message: None,
    }
}

/// A line between two groups of commands.
pub fn separator<Message>() -> Item<Message> {
    Item {
        row: Row {
            separator: true,
            ..Row::default()
        },
        message: None,
    }
}

impl<Message> Item<Message> {
    pub fn on_press(self, message: Message) -> Self {
        self.on_press_maybe(Some(message))
    }

    /// The same, disabled with `None`.
    pub fn on_press_maybe(mut self, message: Option<Message>) -> Self {
        self.message = message;
        self
    }

    /// Written at the end of the line, such as a keyboard shortcut. The
    /// application still has to listen to it.
    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.row.detail = Some(detail.into());
        self
    }

    /// In the color of what cannot be undone.
    pub fn danger(mut self) -> Self {
        self.row.danger = true;
        self
    }
}

pub struct Menu<'a, Message, Theme, Renderer> {
    anchor: Element<'a, Message, Theme, Renderer>,
    items: Vec<Item<Message>>,
    place: Place,
    padding: Padding,
    writing: Writing,
    id: Option<Id>,
    style: Option<StyleFn<'a, Theme, Style>>,
}

/// `anchor`, which opens a menu of `items`.
pub fn menu<'a, Message, Theme, Renderer>(
    anchor: impl Into<Element<'a, Message, Theme, Renderer>>,
    items: impl IntoIterator<Item = Item<Message>>,
) -> Menu<'a, Message, Theme, Renderer> {
    Menu {
        anchor: anchor.into(),
        items: items.into_iter().collect(),
        place: Place {
            side: Side::Bottom,
            align: Alignment::Start,
            gap: 4.0,
            wide: false,
        },
        padding: Padding::from([7, 12]),
        writing: Writing::default(),
        id: None,
        style: None,
    }
}

impl<'a, Message, Theme, Renderer> Menu<'a, Message, Theme, Renderer> {
    /// The side of the element it opens on: under it by default.
    pub fn side(mut self, side: Side) -> Self {
        self.place.side = side;
        self
    }

    /// Its place along that side: at the start by default.
    pub fn align(mut self, align: impl Into<Alignment>) -> Self {
        self.place.align = align.into();
        self
    }

    /// Room between the element and the menu.
    pub fn gap(mut self, gap: impl Into<Pixels>) -> Self {
        self.place.gap = gap.into().0;
        self
    }

    /// Room around the element, which lights up with it.
    pub fn padding(mut self, padding: impl Into<Padding>) -> Self {
        self.padding = padding.into();
        self
    }

    /// Size of the text of the commands.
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
}

/// The style given to a widget, or that of its theme.
pub(crate) fn styled<'a, Theme: Catalog + 'a>(
    style: Option<StyleFn<'a, Theme, Style>>,
) -> Rc<dyn Fn(&Theme) -> Style + 'a> {
    match style {
        Some(style) => Rc::from(style),
        None => Rc::new(|theme: &Theme| theme.menu()),
    }
}

impl<'a, Message, Theme, Renderer> From<Menu<'a, Message, Theme, Renderer>>
    for Element<'a, Message, Theme, Renderer>
where
    Message: Clone + 'a,
    Theme: Catalog + 'a,
    Renderer: Offscreen,
{
    fn from(menu: Menu<'a, Message, Theme, Renderer>) -> Self {
        let style = styled(menu.style);
        let (rows, messages): (Vec<_>, Vec<_>) = menu
            .items
            .into_iter()
            .map(|item| {
                let enabled = item.message.is_some();
                (
                    Row {
                        enabled,
                        ..item.row
                    },
                    item.message,
                )
            })
            .unzip();
        let rows = Rows {
            rows,
            chosen: None,
            writing: menu.writing,
            max_height: f32::INFINITY,
            style: style.clone(),
        };
        Element::new(Opener {
            face: menu.anchor,
            paint: Box::new(move |theme| Face {
                background: Color::TRANSPARENT,
                text: None,
                focus: style(theme).focus,
                radius: 8.0,
            }),
            padding: menu.padding,
            width: Length::Shrink,
            arrow: false,
            enabled: true,
            id: menu.id,
            panel: rows.panel(),
            place: menu.place,
            current: None,
            pick: Box::new(move |n| messages.get(n).cloned().flatten()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anchor::tests::{Window, frame, pixel};
    use crate::press::tests::{down, key, letter, moved, up};
    use iced::keyboard::key::Named;
    use iced::widget::{Space, column, container};
    use iced::{Event, Point, Theme};

    type View = Element<'static, &'static str, Theme, iced::Renderer>;

    const RED: Color = Color::from_rgb(1.0, 0.0, 0.0);
    const PAGE: Point = Point::new(10.0, 10.0);
    const ANCHOR: Point = Point::new(20.0, 110.0);

    /// Rows are 32 high: the element ends at 134, the first one starts at 143,
    /// and the separator takes 9.
    fn view() -> View {
        let page = crate::switch(false).on_toggle(|_| "page");
        column![
            container(page).height(100),
            menu(
                Space::new().width(60).height(20),
                [
                    item("Cut").on_press("cut"),
                    item("Copy").detail("Ctrl + C").on_press("copy"),
                    separator(),
                    item("Paste"),
                    item("Delete").danger().on_press("delete"),
                ],
            )
            .style(|theme| Style {
                background: RED,
                ..Style::from_theme(theme)
            }),
        ]
        .into()
    }

    const CUT: Point = Point::new(30.0, 159.0);
    const COPY: Point = Point::new(30.0, 191.0);
    const PASTE: Point = Point::new(30.0, 232.0);
    const DELETE: Point = Point::new(30.0, 264.0);

    fn click(w: &mut Window, at: Point) -> Vec<&'static str> {
        w.send(view(), &[moved(at), down(), up(), frame()], at)
    }

    fn type_keys(w: &mut Window, keys: &[Event]) -> Vec<&'static str> {
        keys.iter()
            .flat_map(|key| w.send(view(), &[key.clone(), frame()], PAGE))
            .collect()
    }

    fn open(w: &mut Window) -> bool {
        let seen = w.rest(view);
        // Beside the texts, in the disabled row.
        pixel(&seen, 16, 232) == [255, 0, 0]
    }

    #[test]
    fn a_press_opens_it_and_a_command_closes_it() {
        let mut w = Window::new();
        assert!(!open(&mut w));
        assert!(click(&mut w, ANCHOR).is_empty());
        assert!(open(&mut w));
        assert_eq!(click(&mut w, COPY), ["copy"]);
        assert!(!open(&mut w));
        click(&mut w, ANCHOR);
        assert_eq!(click(&mut w, DELETE), ["delete"]);
    }

    #[test]
    fn a_disabled_command_does_nothing() {
        let mut w = Window::new();
        click(&mut w, ANCHOR);
        assert!(click(&mut w, PASTE).is_empty());
        assert!(open(&mut w));
        assert_eq!(click(&mut w, CUT), ["cut"]);
    }

    #[test]
    fn a_press_outside_only_closes_it() {
        for at in [PAGE, ANCHOR] {
            let mut w = Window::new();
            click(&mut w, ANCHOR);
            assert!(click(&mut w, at).is_empty());
            assert!(!open(&mut w), "{at:?}");
        }
        let mut w = Window::new();
        assert_eq!(click(&mut w, PAGE), ["page"]);
    }

    #[test]
    fn the_keyboard_goes_over_what_answers() {
        let chosen = |keys: &[Event]| {
            let mut w = Window::new();
            // 0 is the switch of the page.
            w.focus(view(), 1);
            let mut all = vec![key(Named::Enter)];
            all.extend_from_slice(keys);
            all.push(key(Named::Enter));
            type_keys(&mut w, &all)
        };
        let [down, up] = [key(Named::ArrowDown), key(Named::ArrowUp)];
        assert_eq!(chosen(&[]), ["cut"]);
        assert_eq!(chosen(std::slice::from_ref(&down)), ["copy"]);
        // Over the separator and the disabled one, then round.
        assert_eq!(chosen(&[down.clone(), down.clone()]), ["delete"]);
        assert_eq!(chosen(&[down.clone(), down.clone(), down]), ["cut"]);
        assert_eq!(chosen(&[up]), ["delete"]);
        assert_eq!(chosen(&[key(Named::End), key(Named::Home)]), ["cut"]);
        // The same letter goes from one to the next.
        assert_eq!(chosen(&[letter("c")]), ["copy"]);
        assert_eq!(chosen(&[letter("d"), letter("e")]), ["delete"]);
        assert_eq!(chosen(&[letter("p")]), ["cut"]);
    }

    #[test]
    fn escape_and_tab_close_it() {
        for named in [Named::Escape, Named::Tab] {
            let mut w = Window::new();
            w.focus(view(), 1);
            type_keys(&mut w, &[key(Named::ArrowDown)]);
            assert!(open(&mut w));
            assert!(type_keys(&mut w, &[key(named)]).is_empty());
            assert!(!open(&mut w), "{named:?}");
            // It kept the focus.
            assert_eq!(w.focused(view()), Some(1));
        }
    }
}
