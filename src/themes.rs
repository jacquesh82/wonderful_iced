//! Ready-made iced themes, from the Kinesis desktop.
//!
//! They are plain [`iced::Theme`]s: iced's own widgets take them too.
//!
//! ```
//! # struct App;
//! impl App {
//!     fn theme(&self) -> iced::Theme {
//!         wonderful_iced::themes::slate()
//!     }
//! }
//! ```
//!
//! [`all`] lists them, for a menu: a theme displays as its name.
//!
//! On the desktop, a theme also says how much its surfaces let through. A
//! [`Pack`] holds both, and a pane of glass takes the [`Material`] of a
//! surface:
//!
//! ```
//! use iced::widget::{stack, text};
//! use wonderful_iced::{backdrop, glass, themes::Pack};
//!
//! fn view(pack: &Pack) -> iced::Element<'_, ()> {
//!     stack![
//!         backdrop(text("The page")),
//!         glass(text("A menu")).material(pack.menus),
//!     ]
//!     .into()
//! }
//! ```

use std::fmt;

use iced::theme::Palette;
use iced::{Color, Theme, color};

use crate::mix;

/// What a surface lets through, and how it bends and catches light.
///
/// [`Glass::material`](crate::Glass::material) draws it over a page. In a
/// window the desktop blurs itself, [`Material::veil`] is enough.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Material {
    /// Of the background color, from 0 to 1.
    pub opacity: f32,
    /// Blurs what is behind.
    pub blur: bool,
    /// Color mixed into the background, by `tint_strength`.
    pub tint: Option<Color>,
    pub tint_strength: f32,
    /// From 0, flat, to 1.
    pub refraction: f32,
    /// Width of the edge that bends light, in logical pixels.
    pub refraction_width: f32,
    /// Light on the edge and under the pointer, from 0 to 1.
    pub highlight: f32,
    pub follows_pointer: bool,
}

impl Default for Material {
    /// Opaque, with a faint light on its edge.
    fn default() -> Self {
        Self {
            opacity: 1.0,
            blur: false,
            tint: None,
            tint_strength: 0.0,
            refraction: 0.0,
            refraction_width: 10.0,
            highlight: 0.08,
            follows_pointer: false,
        }
    }
}

impl Material {
    /// The color to lay over what is behind, from that of the background.
    pub fn veil(&self, background: Color) -> Color {
        let color = match self.tint {
            Some(tint) => mix(background, tint, self.tint_strength),
            None => background,
        };
        Color {
            a: self.opacity.clamp(0.0, 1.0),
            ..color
        }
    }
}

/// A theme of the desktop, with the materials of its surfaces. It displays as
/// the name of its theme.
#[derive(Debug, Clone, PartialEq)]
pub struct Pack {
    pub theme: Theme,
    pub bar: Material,
    pub menus: Material,
    pub launcher: Material,
    /// The settings, and other large windows.
    pub settings: Material,
    /// Never blurred: they lie on the wallpaper.
    pub widgets: Material,
}

impl Pack {
    /// Every pack, in the order of [`all`].
    pub fn all() -> [Self; 7] {
        [
            Self::slate(),
            Self::light(),
            Self::glass(),
            Self::amber(),
            Self::ink(),
            Self::forest(),
            Self::high_contrast(),
        ]
    }

    pub fn slate() -> Self {
        Self::new(slate(), [0.72, 0.9, 0.88, 0.97, 0.84], true)
    }

    pub fn light() -> Self {
        Self::new(light(), [0.82, 0.95, 0.92, 0.98, 0.9], true)
    }

    /// The clearest: its edges bend light, and it shines under the pointer.
    pub fn glass() -> Self {
        let pack = Self::new(glass(), [0.42, 0.66, 0.55, 0.82, 0.55], true);
        pack.map(|material| Material {
            refraction: 0.35,
            refraction_width: 12.0,
            highlight: 0.14,
            follows_pointer: true,
            ..material
        })
    }

    pub fn amber() -> Self {
        Self::new(amber(), [0.76, 0.92, 0.88, 0.97, 0.86], true)
    }

    pub fn ink() -> Self {
        Self::new(ink(), [0.94, 0.97, 0.95, 1.0, 0.92], false)
    }

    pub fn forest() -> Self {
        Self::new(forest(), [0.74, 0.92, 0.88, 0.97, 0.84], true)
    }

    /// Opaque everywhere.
    pub fn high_contrast() -> Self {
        Self::new(high_contrast(), [1.0; 5], false)
    }

    fn new(theme: Theme, opacities: [f32; 5], blur: bool) -> Self {
        let [bar, menus, launcher, settings, widgets] = opacities.map(|opacity| Material {
            opacity,
            blur,
            ..Material::default()
        });
        Self {
            theme,
            bar,
            menus,
            launcher,
            settings,
            widgets: Material {
                blur: false,
                ..widgets
            },
        }
    }

    fn map(self, f: impl Fn(Material) -> Material) -> Self {
        Self {
            theme: self.theme,
            bar: f(self.bar),
            menus: f(self.menus),
            launcher: f(self.launcher),
            settings: f(self.settings),
            widgets: f(self.widgets),
        }
    }
}

impl fmt::Display for Pack {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.theme.fmt(f)
    }
}

/// Every theme of this module.
pub fn all() -> [Theme; 7] {
    [
        slate(),
        light(),
        glass(),
        amber(),
        ink(),
        forest(),
        high_contrast(),
    ]
}

/// Smoked blue, iris accent.
pub fn slate() -> Theme {
    dark(
        "Slate",
        [color!(0x171b27), color!(0xf2f4fc), color!(0xa69cff)],
        color!(0xef4243),
    )
}

/// Pale grey, indigo accent.
pub fn light() -> Theme {
    let palette = Palette {
        background: color!(0xf3f4f8),
        text: color!(0x1f2330),
        primary: color!(0x5b5bd6),
        success: color!(0x00821d),
        warning: color!(0xa55f00),
        danger: color!(0xd72730),
    };
    Theme::custom("Light", palette)
}

/// Night blue, pink accent.
pub fn glass() -> Theme {
    dark(
        "Glass",
        [color!(0x1b1f33), color!(0xf6f7ff), color!(0xff80bf)],
        color!(0xf44747),
    )
}

/// Warm browns, amber accent.
pub fn amber() -> Theme {
    dark(
        "Amber",
        [color!(0x241a14), color!(0xfbf3e6), color!(0xffb86c)],
        color!(0xef4344),
    )
}

/// Deep black, aqua accent.
pub fn ink() -> Theme {
    dark(
        "Ink",
        [color!(0x000000), color!(0xe8e8ec), color!(0x80ffea)],
        color!(0xed4042),
    )
}

/// Deep greens, mint accent.
pub fn forest() -> Theme {
    dark(
        "Forest",
        [color!(0x16221b), color!(0xeef3ea), color!(0x8aff80)],
        color!(0xf34647),
    )
}

/// White on black, yellow accent.
pub fn high_contrast() -> Theme {
    dark(
        "High contrast",
        [color!(0x000000), color!(0xffffff), color!(0xffd400)],
        color!(0xed4042),
    )
}

/// The dark themes share their green and their orange; the red is a little
/// lighter where the background asks for it.
fn dark(name: &'static str, [background, text, primary]: [Color; 3], danger: Color) -> Theme {
    let palette = Palette {
        background,
        text,
        primary,
        success: color!(0x54bf5c),
        warning: color!(0xf9ad26),
        danger,
    };
    Theme::custom(name, palette)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{check, segmented, slider, switch};

    #[test]
    fn they_read_well() {
        for theme in all() {
            let p = theme.palette();
            for (what, color) in [
                ("text", p.text),
                ("primary", p.primary),
                ("success", p.success),
                ("warning", p.warning),
                ("danger", p.danger),
            ] {
                let c = color.relative_contrast(p.background);
                assert!(c >= 4.5, "{theme}, {what}: {c:.2}");
            }
        }
    }

    /// 3:1, the WCAG threshold for a control, 4.5:1 for text.
    #[test]
    fn the_controls_show() {
        let mut faint = Vec::new();
        for theme in all() {
            let page = theme.palette().background;
            let switch = switch::Style::from_theme(&theme);
            let check = check::Style::from_theme(&theme);
            let segmented = segmented::Style::from_theme(&theme);
            let slider = slider::Style::from_theme(&theme);
            for (what, a, b, least) in [
                ("switch off", switch.track_off, switch.knob_off, 3.0),
                ("switch on", switch.track_on, switch.knob_on, 3.0),
                ("check border", check.border, page, 3.0),
                ("check tick", check.tick, check.fill, 3.0),
                ("segment", segmented.text_selected, segmented.pill, 4.5),
                ("slider", slider.fill, page, 3.0),
            ] {
                let c = a.relative_contrast(b);
                if c < least {
                    faint.push(format!("{theme}, {what}: {c:.2}"));
                }
            }
        }
        assert!(faint.is_empty(), "{faint:#?}");
    }

    #[test]
    fn a_pack_goes_with_each_theme() {
        assert_eq!(Pack::all().map(|pack| pack.theme), all());
    }

    #[test]
    fn a_veil_has_the_opacity_and_the_tint_of_its_material() {
        let plain = Material {
            opacity: 0.4,
            ..Material::default()
        };
        assert_eq!(plain.veil(Color::BLACK), Color::BLACK.scale_alpha(0.4));
        let tinted = Material {
            tint: Some(Color::WHITE),
            tint_strength: 0.5,
            ..plain
        };
        let gray = Color::from_rgba(0.5, 0.5, 0.5, 0.4);
        assert_eq!(tinted.veil(Color::BLACK), gray);
    }

    #[test]
    fn their_names_differ() {
        let names: std::collections::HashSet<_> = all().iter().map(Theme::to_string).collect();
        assert_eq!(names.len(), all().len());
    }
}
