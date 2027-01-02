//! What the controls ask of a theme.
//!
//! iced's own [`Theme`] answers already. An application with a theme type of
//! its own gives its colors, and may restyle each control:
//!
//! ```
//! use iced::theme::palette::Extended;
//! use wonderful_iced::{Catalog, switch};
//!
//! struct Brand {
//!     /// Made once, with `Extended::generate`.
//!     colors: Extended,
//! }
//!
//! impl Catalog for Brand {
//!     fn colors(&self) -> Extended {
//!         self.colors
//!     }
//!
//!     fn switch(&self) -> switch::Style {
//!         switch::Style {
//!             track_on: self.colors.success.base.color,
//!             ..switch::Style::from_palette(&self.colors)
//!         }
//!     }
//! }
//!
//! fn view(on: bool) -> iced::Element<'static, bool, Brand> {
//!     switch(on).on_toggle(|on| on).into()
//! }
//! ```

use iced::Theme;
use iced::theme::palette::Extended;

use crate::{button, check, menu, progress, segmented, select, slider, switch, tooltip};

/// A style given to one widget, which comes before that of its theme.
pub(crate) type StyleFn<'a, Theme, Style> = Box<dyn Fn(&Theme) -> Style + 'a>;

/// A theme the controls can take their colors from.
pub trait Catalog {
    /// Asked for at each draw: better kept than generated again.
    fn colors(&self) -> Extended;

    fn button(&self, kind: button::Kind) -> button::Style {
        button::Style::from_palette(&self.colors(), kind)
    }

    fn switch(&self) -> switch::Style {
        switch::Style::from_palette(&self.colors())
    }

    fn check(&self) -> check::Style {
        check::Style::from_palette(&self.colors())
    }

    fn segmented(&self) -> segmented::Style {
        segmented::Style::from_palette(&self.colors())
    }

    fn slider(&self) -> slider::Style {
        slider::Style::from_palette(&self.colors())
    }

    fn progress(&self) -> progress::Style {
        progress::Style::from_palette(&self.colors())
    }

    /// Menus, and the options of `select`.
    fn menu(&self) -> menu::Style {
        menu::Style::from_palette(&self.colors())
    }

    /// The field of `select`.
    fn select(&self) -> select::Style {
        select::Style::from_palette(&self.colors())
    }

    fn tooltip(&self) -> tooltip::Style {
        tooltip::Style::from_palette(&self.colors())
    }
}

impl Catalog for Theme {
    fn colors(&self) -> Extended {
        *self.extended_palette()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture::tests::renderer;
    use iced::advanced::widget::Tree;
    use iced::advanced::{Layout, layout, mouse, renderer as look};
    use iced::{Color, Element, Rectangle, Size, color, theme};
    use std::cell::RefCell;

    /// A theme that is not iced's, and tells what it was asked.
    struct Mine(Extended, RefCell<Vec<&'static str>>);

    impl Catalog for Mine {
        fn colors(&self) -> Extended {
            self.1.borrow_mut().push("colors");
            self.0
        }

        fn check(&self) -> check::Style {
            self.1.borrow_mut().push("check");
            check::Style::from_palette(&self.0)
        }
    }

    fn draw(theme: &Mine, content: impl Into<Element<'static, f32, Mine>>) -> Vec<&'static str> {
        let mut content = content.into();
        let mut renderer = renderer();
        let mut tree = Tree::new(&content);
        let limits = layout::Limits::new(Size::ZERO, Size::new(200.0, 60.0));
        let node = content
            .as_widget_mut()
            .layout(&mut tree, &renderer, &limits);
        content.as_widget().draw(
            &tree,
            &mut renderer,
            theme,
            &look::Style {
                text_color: Color::BLACK,
            },
            Layout::new(&node),
            mouse::Cursor::Unavailable,
            &Rectangle::with_size(Size::new(200.0, 60.0)),
        );
        theme.1.take()
    }

    #[test]
    fn the_controls_take_a_theme_that_is_not_iceds() {
        let colors = Extended::generate(theme::Palette {
            primary: color!(0xff0066),
            ..theme::Palette::DARK
        });
        let mine = Mine(colors, RefCell::default());
        assert_eq!(draw(&mine, crate::switch(true)), ["colors"]);
        assert_eq!(draw(&mine, crate::segmented(["a", "b"], 0)), ["colors"]);
        assert_eq!(draw(&mine, crate::slider(0.0..=1.0, 0.5)), ["colors"]);
        assert_eq!(draw(&mine, crate::progress(0.5)), ["colors"]);
        // Its own style comes first, and a widget's own before it.
        assert_eq!(draw(&mine, crate::check(true)), ["check"]);
        let own = crate::check(true).style(|mine: &Mine| check::Style::from_palette(&mine.0));
        assert!(draw(&mine, own).is_empty());
    }
}
