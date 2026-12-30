//! Demo page of wonderful_iced: a small home panel using every widget.
//!
//! `cargo run --example demo`; `scripts/demo-gif.sh` records it as a GIF.

use iced::widget::{Space, button, column, container, operation, row, text};
use iced::{
    Alignment, Border, Color, Element, Fill, Font, Length, Task, Theme, color, keyboard, theme,
};
use wonderful_iced::{halo, motion, number, switch};

fn main() -> iced::Result {
    iced::application(Demo::default, Demo::update, Demo::view)
        .title("wonderful_iced")
        .theme(Demo::theme)
        .default_font(Font::with_name("Fira Sans"))
        .subscription(|_| {
            keyboard::listen().filter_map(|event| match event {
                keyboard::Event::KeyPressed {
                    key: keyboard::Key::Named(keyboard::key::Named::Tab),
                    ..
                } => Some(Message::FocusNext),
                _ => None,
            })
        })
        .window_size((760.0, 378.0))
        .run()
}

struct Room {
    name: &'static str,
    /// Tenths of a degree.
    target: i32,
    watts: i32,
    lights: bool,
    heating: bool,
}

struct Demo {
    rooms: [Room; 4],
    current: usize,
    light: bool,
    reduced: bool,
}

impl Default for Demo {
    fn default() -> Self {
        let room = |name, target, watts, lights, heating| Room {
            name,
            target,
            watts,
            lights,
            heating,
        };
        Self {
            rooms: [
                room("Living room", 205, 184, false, true),
                room("Kitchen", 190, 1267, true, false),
                room("Bedroom", 178, 42, false, false),
                room("Workshop", 163, 936, true, true),
            ],
            current: 0,
            light: false,
            reduced: false,
        }
    }
}

#[derive(Debug, Clone)]
enum Message {
    FocusNext,
    Room(usize),
    Warmer(i32),
    Lights(bool),
    Heating(bool),
    Light(bool),
    Reduced(bool),
}

impl Demo {
    fn update(&mut self, message: Message) -> Task<Message> {
        let room = &mut self.rooms[self.current];
        match message {
            Message::FocusNext => return operation::focus_next(),
            Message::Room(n) => self.current = n,
            Message::Warmer(by) => room.target += by,
            Message::Lights(on) => {
                room.lights = on;
                room.watts += if on { 75 } else { -75 };
            }
            Message::Heating(on) => {
                room.heating = on;
                room.watts += if on { 850 } else { -850 };
            }
            Message::Light(on) => self.light = on,
            Message::Reduced(on) => {
                self.reduced = on;
                motion::set_reduced(on);
            }
        }
        Task::none()
    }

    fn theme(&self) -> Theme {
        let palette = if self.light {
            theme::Palette {
                background: color!(0xf4f5f9),
                text: color!(0x1d2130),
                primary: color!(0x5146d8),
                ..theme::Palette::LIGHT
            }
        } else {
            theme::Palette {
                background: color!(0x12141c),
                text: color!(0xeceef6),
                primary: color!(0x7b72f5),
                ..theme::Palette::DARK
            }
        };
        Theme::custom("Demo", palette)
    }

    fn view(&self) -> Element<'_, Message> {
        let room = &self.rooms[self.current];

        let rooms = self.rooms.iter().enumerate().map(|(n, room)| {
            let chosen = n == self.current;
            halo(
                button(text(room.name).size(15))
                    .width(Fill)
                    .padding([10, 14])
                    .style(move |theme: &Theme, _| button::Style {
                        text_color: if chosen {
                            theme.palette().primary
                        } else {
                            theme.palette().text
                        },
                        ..Default::default()
                    })
                    .on_press(Message::Room(n)),
            )
            .radius(10)
            .into()
        });
        let side = container(
            column![
                container(text("wonderful_iced").size(17)).padding([0, 14]),
                column(rooms).spacing(4),
            ]
            .spacing(18),
        )
        .width(200)
        .height(Fill)
        .padding([24, 14])
        .style(|theme| surface(theme).border(Border::default()));

        let degrees = f64::from(room.target) / 10.0;
        let temperature = card(
            "Temperature",
            row![
                number(degrees, format!("{degrees:.1} °C")).size(36),
                Space::new().width(Fill),
                step("−", -5),
                step("+", 5),
            ]
            .align_y(Alignment::Center),
        );
        let power = card(
            "Power",
            number(f64::from(room.watts), format!("{} W", grouped(room.watts))).size(36),
        );
        let settings = card(
            "Controls",
            row![
                column![
                    setting("Lights", room.lights, Message::Lights),
                    setting("Heating", room.heating, Message::Heating),
                ]
                .spacing(18),
                column![
                    setting("Light theme", self.light, Message::Light),
                    setting("Reduced motion", self.reduced, Message::Reduced),
                ]
                .spacing(18),
            ]
            .spacing(48),
        );

        row![
            side,
            column![
                text(room.name).size(26),
                row![temperature, power].spacing(16),
                settings,
            ]
            .spacing(20)
            .padding(28),
        ]
        .into()
    }
}

/// A round button without background: the halo carries hover and press.
fn step<'a>(label: &'a str, by: i32) -> Element<'a, Message> {
    halo(
        button(text(label).size(22).center())
            .width(38)
            .height(38)
            .padding(0)
            .style(|theme: &Theme, _| button::Style {
                text_color: theme.palette().text,
                ..Default::default()
            })
            .on_press(Message::Warmer(by)),
    )
    .radius(19)
    .strength(0.12, 0.24)
    .into()
}

fn setting<'a>(label: &'a str, on: bool, message: fn(bool) -> Message) -> Element<'a, Message> {
    row![
        text(label).size(15).width(Fill),
        switch(on)
            .height(24.0)
            .style(|theme| switch::Style {
                knob_on: Color::WHITE,
                ..switch::Style::from_theme(theme)
            })
            .on_toggle(message)
    ]
    .align_y(Alignment::Center)
    .into()
}

fn card<'a>(
    title: &'a str,
    content: impl Into<Element<'a, Message>>,
) -> container::Container<'a, Message> {
    container(
        column![
            text(title).size(13).style(|theme: &Theme| text::Style {
                color: Some(theme.palette().text.scale_alpha(0.7)),
            }),
            content.into(),
        ]
        .spacing(12),
    )
    .width(Length::FillPortion(1))
    .padding(18)
    .style(surface)
}

fn surface(theme: &Theme) -> container::Style {
    let fill = if theme.extended_palette().is_dark {
        Color::from_rgba(1.0, 1.0, 1.0, 0.05)
    } else {
        Color::WHITE
    };
    container::Style::default()
        .background(fill)
        .border(Border::default().rounded(14))
}

/// Thousands separated by a comma.
fn grouped(n: i32) -> String {
    if n >= 1000 {
        format!("{},{:03}", n / 1000, n % 1000)
    } else {
        n.to_string()
    }
}
