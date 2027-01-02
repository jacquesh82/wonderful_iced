//! Demo of wonderful_iced, one page per family of widgets.
//!
//! `cargo run --release --example demo`, or `-- home|controls|layers|overlays|menus|glass`
//! to start on a page; `scripts/demo-gif.sh` records each one as a GIF.

use std::time::Duration;

use iced::widget::{
    Space, column, container, mouse_area, operation, pin, row, scrollable, stack, text,
};
use iced::{
    Alignment, Border, Center, Color, Element, Fill, Font, Length, Point, Subscription, Task,
    Theme, color, gradient, keyboard, theme,
};
use wonderful_iced::{
    appear, backdrop, button, check, collapse, glass, halo, layer, list, menu, modal, motion,
    number, popover, progress, segmented, select, skeleton, slider, switch, switcher, themes::Pack,
    toast, toasts, tooltip,
};

const PAGES: [&str; 6] = ["Home", "Controls", "Layers", "Overlays", "Menus", "Glass"];
const CITIES: [&str; 12] = [
    "Bordeaux",
    "Brest",
    "Dijon",
    "Grenoble",
    "Lille",
    "Lyon",
    "Marseille",
    "Nantes",
    "Paris",
    "Rennes",
    "Strasbourg",
    "Toulouse",
];
const TRACKS: [&str; 5] = [
    "Blue in Green",
    "Clair de lune",
    "Gymnopédie",
    "Nuvole bianche",
    "So What",
];

fn main() -> iced::Result {
    // The recordings run on a screen at 1: no need for sharper captures.
    if let Some(scale) = std::env::var("DEMO_SCALE")
        .ok()
        .and_then(|s| s.parse().ok())
    {
        wonderful_iced::capture::set_scale(scale);
    }
    iced::application(Demo::default, Demo::update, Demo::view)
        .title("wonderful_iced")
        .theme(Demo::theme)
        .default_font(Font::with_name("Fira Sans"))
        .subscription(Demo::subscription)
        .window_size((760.0, 440.0))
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
    /// One of the crate's themes, instead of the demo's own.
    chosen: Option<Pack>,
    reduced: bool,
    page: usize,
    // Controls
    tasks: [bool; 3],
    volume: f32,
    quality: usize,
    download: f32,
    details: bool,
    // Layers
    loading: bool,
    private: bool,
    banner: bool,
    // Overlays
    tracks: Vec<Track>,
    open: Option<modal::Side>,
    /// The side it keeps while it leaves.
    side: modal::Side,
    news: Vec<(u64, String)>,
    told: u64,
    // Menus
    about: bool,
    city: Option<usize>,
    done: &'static str,
    save: button::Status,
    // Glass
    lens: Point,
}

/// A line of the queue, by its number in `TRACKS`.
struct Track {
    id: usize,
    leaving: bool,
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
            chosen: None,
            reduced: false,
            page: std::env::args()
                .nth(1)
                .and_then(|name| PAGES.iter().position(|p| p.eq_ignore_ascii_case(&name)))
                .unwrap_or(0),
            tasks: [true, false, false],
            volume: 0.35,
            quality: 1,
            download: 0.2,
            details: false,
            loading: true,
            private: false,
            banner: true,
            tracks: (0..4).map(|id| Track { id, leaving: false }).collect(),
            open: None,
            side: modal::Side::Center,
            news: Vec::new(),
            told: 0,
            about: false,
            city: None,
            done: "Nothing yet",
            save: button::Status::Ready,
            lens: Point::new(560.0, 120.0),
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
    Pack(Box<Pack>),
    #[cfg(feature = "kthemes")]
    Desktop(Box<wonderful_iced::kthemes::Desktop>),
    Reduced(bool),
    Page(usize),
    Check(usize, bool),
    Volume(f32),
    Quality(usize),
    Download,
    Details,
    Load,
    Loaded,
    Private(bool),
    Banner(bool),
    Reverse,
    AddTrack,
    DropTrack(usize),
    TrackGone(usize),
    Open(modal::Side),
    Close,
    Tell(&'static str),
    Gone(u64),
    About(bool),
    City(usize),
    Done(&'static str),
    Save,
    SaveGoesOn,
    CancelSave,
    Lens(Point),
}

impl Demo {
    fn subscription(&self) -> Subscription<Message> {
        let tab = keyboard::listen().filter_map(|event| match event {
            keyboard::Event::KeyPressed {
                key: keyboard::Key::Named(keyboard::key::Named::Tab),
                ..
            } => Some(Message::FocusNext),
            _ => None,
        });
        let load = if self.page == 2 && self.loading {
            iced::time::every(Duration::from_millis(1600)).map(|_| Message::Loaded)
        } else {
            Subscription::none()
        };
        #[cfg(feature = "kthemes")]
        let desktop =
            wonderful_iced::kthemes::follow().map(|desktop| Message::Desktop(Box::new(desktop)));
        #[cfg(not(feature = "kthemes"))]
        let desktop = Subscription::none();
        let save = if self.save == button::Status::Ready {
            Subscription::none()
        } else {
            iced::time::every(Duration::from_millis(1300)).map(|_| Message::SaveGoesOn)
        };
        Subscription::batch([tab, load, save, desktop])
    }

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
            Message::Light(on) => {
                self.light = on;
                self.chosen = None;
            }
            Message::Pack(pack) => self.chosen = Some(*pack),
            #[cfg(feature = "kthemes")]
            Message::Desktop(desktop) => {
                self.chosen = Some(desktop.pack);
                self.reduced = desktop.reduced_motion;
                motion::set_reduced(self.reduced);
            }
            Message::Reduced(on) => {
                self.reduced = on;
                motion::set_reduced(on);
            }
            Message::Page(n) => self.page = n,
            Message::Check(n, on) => self.tasks[n] = on,
            Message::Volume(volume) => self.volume = volume,
            Message::Quality(n) => self.quality = n,
            Message::Download => {
                self.download = if self.download > 0.95 {
                    0.2
                } else {
                    (self.download + 0.4).min(1.0)
                };
            }
            Message::Details => self.details = !self.details,
            Message::Load => self.loading = true,
            Message::Loaded => self.loading = false,
            Message::Private(on) => self.private = on,
            Message::Banner(on) => self.banner = on,
            Message::Reverse => self.tracks.reverse(),
            Message::AddTrack => {
                let missing = (0..TRACKS.len()).find(|id| self.tracks.iter().all(|t| t.id != *id));
                if let Some(id) = missing {
                    self.tracks.insert(0, Track { id, leaving: false });
                }
            }
            Message::DropTrack(id) => {
                for track in &mut self.tracks {
                    track.leaving |= track.id == id;
                }
            }
            Message::TrackGone(id) => self.tracks.retain(|t| t.id != id || !t.leaving),
            Message::Open(side) => {
                self.open = Some(side);
                self.side = side;
            }
            Message::Close => self.open = None,
            Message::Tell(news) => {
                self.open = None;
                self.told += 1;
                self.news.push((self.told, news.to_owned()));
            }
            Message::About(open) => self.about = open,
            Message::City(n) => self.city = Some(n),
            Message::Done(what) => self.done = what,
            Message::Save => self.save = button::Status::Busy,
            Message::CancelSave => self.save = button::Status::Ready,
            Message::SaveGoesOn => {
                self.save = match self.save {
                    button::Status::Busy => button::Status::Done,
                    _ => button::Status::Ready,
                };
            }
            Message::Gone(id) => self.news.retain(|(n, _)| *n != id),
            // `pin` would squeeze the lens past the bottom of the page.
            Message::Lens(at) => self.lens = Point::new(at.x, at.y.min(290.0)),
        }
        Task::none()
    }

    fn theme(&self) -> Theme {
        if let Some(pack) = &self.chosen {
            return pack.theme.clone();
        }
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
        let page = switcher(self.page, |page| match page {
            0 => self.home(),
            1 => self.controls(),
            2 => self.layers(),
            3 => self.overlays(),
            4 => self.menus(),
            _ => self.glass(),
        })
        .ordered();
        let page = column![
            row![
                text("wonderful_iced").size(18).width(Fill),
                segmented(PAGES, self.page)
                    .size(14)
                    .style(|theme| segmented::Style {
                        text_selected: on_accent(theme),
                        ..segmented::Style::from_theme(theme)
                    })
                    .on_select(Message::Page),
            ]
            .align_y(Center)
            .padding([14, 28]),
            page,
        ]
        .height(Fill);

        let news = self.news.iter().map(|(id, line)| {
            let line = container(text(line).size(14)).padding([12, 16]);
            toast(
                *id,
                line.style(|theme: &Theme| {
                    let strong = theme.extended_palette().background.strong;
                    raised(theme).background(strong.color).color(strong.text)
                }),
            )
            .timeout(Duration::from_secs(4))
        });
        let page = modal(self.open.is_some(), page, self.dialog())
            .side(self.side)
            .on_close(Message::Close);
        toasts(page, news).on_close(Message::Gone).into()
    }

    fn dialog(&self) -> Element<'_, Message> {
        if self.side == modal::Side::Center {
            return container(
                column![
                    text("Clear the queue?").size(20),
                    text("The page behind no longer answers. Escape closes this.").size(14),
                    row![
                        plain_button("Cancel", Message::Close),
                        plain_button("Clear", Message::Tell("The queue was spared, this time")),
                    ]
                    .spacing(8),
                ]
                .spacing(14),
            )
            .padding(24)
            .style(raised)
            .into();
        }
        container(
            column![
                text("Settings").size(20),
                self.themes().width(Fill),
                setting("Light theme", self.light, Message::Light),
                setting("Reduced motion", self.reduced, Message::Reduced),
                plain_button("Done", Message::Close),
            ]
            .spacing(18),
        )
        .width(260)
        .height(Fill)
        .padding(24)
        .style(|theme| raised(theme).border(Border::default()))
        .into()
    }

    fn overlays(&self) -> Element<'_, Message> {
        let tracks = self.tracks.iter().map(|track| {
            let line = row![
                text(TRACKS[track.id]).size(15).width(Fill),
                plain_button("Remove", Message::DropTrack(track.id)),
            ]
            .align_y(Center);
            let line = layer(container(line).padding([6, 14]).style(surface))
                .opacity(if track.leaving { 0.0 } else { 1.0 })
                .on_end(Message::TrackGone(track.id));
            (track.id, line)
        });
        row![
            column![
                row![
                    plain_button("Add", Message::AddTrack),
                    plain_button("Reverse", Message::Reverse),
                ]
                .spacing(6),
                list(tracks).spacing(8),
            ]
            .spacing(10)
            .width(Length::FillPortion(1)),
            card(
                "Over the page",
                column![
                    plain_button("Open a dialog", Message::Open(modal::Side::Center)),
                    plain_button("Open a panel", Message::Open(modal::Side::Right)),
                    plain_button("Send a toast", Message::Tell("The file is saved")),
                ]
                .spacing(8),
            ),
        ]
        .spacing(16)
        .padding([8, 28])
        .into()
    }

    fn themes(&self) -> wonderful_iced::Select<'_, Message> {
        let packs = Pack::all();
        let chosen = packs.iter().position(|p| Some(p) == self.chosen.as_ref());
        select(packs.iter().map(ToString::to_string), chosen)
            .placeholder("Theme")
            .size(14)
            .on_select(move |n| Message::Pack(Box::new(packs[n].clone())))
    }

    fn menus(&self) -> Element<'_, Message> {
        let file = menu(
            text("File").size(14),
            [
                menu::item("New")
                    .detail("Ctrl + N")
                    .on_press(Message::Done("New")),
                menu::item("Open…")
                    .detail("Ctrl + O")
                    .on_press(Message::Done("Open")),
                menu::item("Reopen"),
                menu::separator(),
                menu::item("Rename")
                    .detail("F2")
                    .on_press(Message::Done("Rename")),
                menu::item("Delete")
                    .danger()
                    .on_press(Message::Done("Delete")),
            ],
        )
        .size(14);
        let sort = menu(
            text("Sort").size(14),
            ["By name", "By date", "By size"].map(|by| menu::item(by).on_press(Message::Done(by))),
        )
        .size(14);
        let top = row![
            card(
                "Next to an element",
                column![
                    row![
                        tooltip(file, text("A menu").size(13)),
                        tooltip(sort, text("Another one").size(13)),
                        popover(
                            self.about,
                            plain_button("About", Message::About(true)),
                            container(
                                column![
                                    text("Next to its button").size(15),
                                    text("On the other side if there is no room here.").size(13),
                                    plain_button("Got it", Message::About(false)),
                                ]
                                .spacing(8),
                            )
                            .width(240)
                            .padding(16)
                            .style(|theme| {
                                let strong = theme.extended_palette().background.strong;
                                raised(theme).background(strong.color).color(strong.text)
                            }),
                        )
                        .align(Alignment::Start)
                        .on_close(Message::About(false)),
                    ]
                    .spacing(4),
                    text(format!("Last command: {}", self.done)).size(14),
                ]
                .spacing(16),
            ),
            card(
                "Out of a list",
                column![
                    self.themes().width(Fill),
                    select(CITIES, self.city)
                        .placeholder("City")
                        .size(14)
                        .width(Fill)
                        .max_height(190)
                        .on_select(Message::City),
                ]
                .spacing(12),
            ),
        ]
        .spacing(16);
        let save = card(
            "An action that takes time",
            row![
                button(text("Save").size(14))
                    .status(self.save)
                    .on_press(Message::Save),
                button(text("Cancel").size(14)).quiet().on_press_maybe(
                    (self.save == button::Status::Busy).then_some(Message::CancelSave)
                ),
                Space::new().width(Fill),
                button(text("Delete").size(14))
                    .danger()
                    .on_press(Message::Done("Delete")),
            ]
            .spacing(8),
        );
        column![top, save].spacing(16).padding([8, 28]).into()
    }

    fn home(&self) -> Element<'_, Message> {
        let room = &self.rooms[self.current];

        let rooms = self.rooms.iter().enumerate().map(|(n, room)| {
            let chosen = n == self.current;
            halo(
                iced::widget::button(text(room.name).size(15))
                    .width(Fill)
                    .padding([10, 14])
                    .style(move |theme: &Theme, _| iced::widget::button::Style {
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
        let side = container(column(rooms).spacing(4)).width(172);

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
            .spacing(18),
        ]
        .spacing(28)
        .padding([8, 28])
        .into()
    }

    fn controls(&self) -> Element<'_, Message> {
        let tasks = ["Water the plants", "Charge the car", "Close the shutters"];
        let tasks = tasks.into_iter().enumerate().map(|(n, task)| {
            check(self.tasks[n])
                .size(22.0)
                .label(task)
                .text_size(15)
                .style(|theme| check::Style {
                    tick: on_accent(theme),
                    ..check::Style::from_theme(theme)
                })
                .on_toggle(move |on| Message::Check(n, on))
                .into()
        });
        let percent = self.volume * 100.0;
        let volume = card(
            "Volume",
            row![
                slider(0.0..=1.0, self.volume)
                    .step(0.01)
                    .on_change(Message::Volume),
                container(number(f64::from(percent), format!("{percent:.0} %")).size(20))
                    .align_right(62),
            ]
            .spacing(12)
            .align_y(Center),
        );
        let done = self.download * 100.0;
        let download = card(
            "Download",
            column![
                row![
                    progress(self.download).ring(58.0).thickness(7.0),
                    number(f64::from(done), format!("{done:.0} %")).size(26),
                    Space::new().width(Fill),
                    plain_button("Continue", Message::Download),
                    progress(None).ring(34.0).thickness(4.0),
                ]
                .spacing(18)
                .align_y(Center),
                progress(self.download),
                progress(None),
            ]
            .spacing(16),
        );
        let quality = card(
            "Quality",
            column![
                segmented(["Low", "Medium", "High"], self.quality)
                    .width(Fill)
                    .size(14)
                    .style(|theme| segmented::Style {
                        text_selected: on_accent(theme),
                        ..segmented::Style::from_theme(theme)
                    })
                    .on_select(Message::Quality),
                column![
                    container(plain_button(
                        if self.details { "Less" } else { "More" },
                        Message::Details
                    ))
                    .align_right(Fill),
                    collapse(
                        self.details,
                        container(
                            text("Higher quality takes more time, and more room on the disk.")
                                .size(14),
                        )
                        .padding(iced::padding::top(8)),
                    ),
                ],
            ]
            .spacing(10),
        );
        row![
            column![card("Today", column(tasks).spacing(12)), volume].spacing(16),
            column![quality, download].spacing(16),
        ]
        .spacing(16)
        .padding([8, 28])
        .into()
    }

    fn layers(&self) -> Element<'_, Message> {
        let people = [
            ("Ada", "The engine is ready", 0x7b72f5),
            ("Grace", "I found the bug: a moth", 0xe0659a),
            ("Alan", "Can we talk about it?", 0x3fae8f),
            ("Hedy", "Hop to the next channel", 0xe39a3b),
        ];
        let rows = people
            .into_iter()
            .enumerate()
            .map(|(n, (name, said, hue))| {
                let line = |picture: Element<'static, Message>,
                            lines: Element<'static, Message>| {
                    container(row![picture, lines].spacing(14).align_y(Center))
                        .width(Fill)
                        .padding(12)
                        .style(surface)
                };
                if self.loading {
                    return line(
                        skeleton(38, 38).radius(19).into(),
                        column![skeleton(70, 12), skeleton(190, 12)]
                            .spacing(8)
                            .into(),
                    )
                    .into();
                }
                appear(line(
                    container(text(&name[..1]).size(17).color(Color::WHITE))
                        .center(38)
                        .style(move |_| {
                            container::Style::default()
                                .background(Color::from_rgb8(
                                    (hue >> 16) as u8,
                                    (hue >> 8) as u8,
                                    hue as u8,
                                ))
                                .border(Border::default().rounded(19))
                        })
                        .into(),
                    column![text(name).size(15), text(said).size(13)]
                        .spacing(2)
                        .into(),
                ))
                .delay(Duration::from_millis(90 * n as u64))
                .into()
            });
        let account = card(
            "Account",
            column![
                layer(
                    column![
                        text("12,480.55 €").size(32),
                        text("Savings, up 2.4 % this month").size(14),
                    ]
                    .spacing(4)
                )
                .blur(if self.private { 9.0 } else { 0.0 }),
                setting("Hide amounts", self.private, Message::Private),
            ]
            .spacing(14),
        );
        let banner = layer(
            container(
                row![
                    text("A whole block fades as one: text, background and button.")
                        .size(14)
                        .width(Fill),
                    plain_button("Close", Message::Banner(false)),
                ]
                .spacing(8)
                .align_y(Center),
            )
            .padding(14)
            .style(|theme: &Theme| {
                let primary = theme.palette().primary;
                surface(theme).background(primary.scale_alpha(0.35))
            }),
        )
        .opacity(if self.banner { 1.0 } else { 0.0 })
        .scale(if self.banner { 1.0 } else { 0.9 })
        .blur(if self.banner { 0.0 } else { 6.0 });
        row![
            column(rows).spacing(10).width(Length::FillPortion(1)),
            column![
                account,
                banner,
                row![
                    plain_button("Reload", Message::Load),
                    plain_button("Show the banner", Message::Banner(true)),
                ]
                .spacing(6),
            ]
            .spacing(16)
            .width(Length::FillPortion(1)),
        ]
        .spacing(16)
        .padding([8, 28])
        .into()
    }

    fn glass(&self) -> Element<'_, Message> {
        let tiles = [
            ("Aurora", 0x5b4bff, 0x19c3a6),
            ("Ember", 0xff5f4a, 0xffc048),
            ("Lagoon", 0x0f8bff, 0x52e0ff),
            ("Orchid", 0xb63bff, 0xff6fb1),
            ("Meadow", 0x16a34a, 0xc6e24b),
        ];
        let tiles = tiles.into_iter().map(|(name, from, to)| {
            let hue = |h: u32| Color::from_rgb8((h >> 16) as u8, (h >> 8) as u8, h as u8);
            container(
                column![
                    text(name).size(44).color(Color::WHITE),
                    text("The quick brown fox jumps over the lazy dog, again and again.")
                        .size(15)
                        .color(Color::WHITE),
                ]
                .spacing(2),
            )
            .width(Fill)
            .height(132)
            .padding([20, 26])
            .style(move |_| {
                container::Style::default()
                    .background(
                        gradient::Linear::new(1.9)
                            .add_stop(0.0, hue(from))
                            .add_stop(1.0, hue(to)),
                    )
                    .border(Border::default().rounded(18))
            })
            .into()
        });
        let page = scrollable(column(tiles).spacing(14).padding([8, 28])).height(Fill);
        let lens = glass(Space::new().width(150).height(150))
            .radius(75.0)
            .blur(0.0)
            .bezel(46.0)
            .refraction(54.0)
            .tint(Color::TRANSPARENT);
        let dock = glass(
            row![
                text("Now playing").size(15),
                progress(None)
                    .width(120)
                    .color(Color::WHITE)
                    .track(Color::WHITE.scale_alpha(0.3)),
                number(
                    f64::from(self.lens.x),
                    format!("{:.0} · {:.0}", self.lens.x, self.lens.y)
                )
                .size(15),
            ]
            .spacing(18)
            .align_y(Center)
            .padding([16, 26]),
        )
        .radius(40.0);
        let dock = match &self.chosen {
            Some(pack) => dock.material(pack.launcher),
            None => dock,
        };
        mouse_area(stack![
            backdrop(page),
            pin(lens).x(self.lens.x - 75.0).y(self.lens.y - 75.0),
            container(dock)
                .center_x(Fill)
                .align_bottom(Fill)
                .padding(18),
        ])
        .on_move(Message::Lens)
        .into()
    }
}

fn plain_button<'a>(label: &'a str, message: Message) -> Element<'a, Message> {
    button(text(label).size(14))
        .quiet()
        .padding([7, 12])
        .on_press(message)
        .into()
}

/// A round button without background: the halo carries hover and press.
fn step<'a>(label: &'a str, by: i32) -> Element<'a, Message> {
    button(text(label).size(22).center().width(38).height(38))
        .padding(0)
        .style(|theme: &Theme| button::Style {
            text: theme.palette().text,
            radius: 19.0,
            ..button::Style::from_theme(theme, button::Kind::Quiet)
        })
        .on_press(Message::Warmer(by))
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

/// White where it shows on the accent, else what the theme puts there.
fn on_accent(theme: &Theme) -> Color {
    let accent = theme.extended_palette().primary.base;
    if accent.color.relative_contrast(Color::WHITE) >= 3.0 {
        Color::WHITE
    } else {
        accent.text
    }
}

/// Opaque, for what stands over the page.
fn raised(theme: &Theme) -> container::Style {
    let palette = theme.extended_palette();
    container::Style::default()
        .background(palette.background.weak.color)
        .color(palette.background.weak.text)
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
