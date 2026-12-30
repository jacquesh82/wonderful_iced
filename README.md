# wonderful_iced

[![License: GPL v3+](https://img.shields.io/badge/license-GPL--3.0--or--later-blue)](LICENSE)
![iced 0.14](https://img.shields.io/badge/iced-0.14-7b72f5)
![Rust 1.88+](https://img.shields.io/badge/Rust-1.88%2B-dea584)

**Animated widgets for [iced](https://iced.rs): a springy switch, numbers
that roll, and a hover halo that fades.**

![The demo page: the temperature rolls from 20.5 to 21.5 °C, a switch stretches and slides, every number rolls when another room is chosen, then the page turns to its light theme and back](assets/demo.gif)

They sit next to iced's own widgets and replace none of them, so you can adopt
them one screen at a time.

| Widget | What it does |
|---|---|
| `switch` | The knob slides on a spring and stretches while pressed. It toggles on release, so leaving first cancels, and works from the keyboard. |
| `number` | Each digit rolls to its new value: up when the number rises, down when it falls. You keep control of the format. |
| `halo` | A hover and press veil that fades around any content: quick to come, slower to leave. |
| `motion` | The spring behind them, and the reduced motion setting. |

## Install

The crate is not on crates.io yet. Pin it to a commit:

```toml
[dependencies]
iced = "0.14"
wonderful_iced = { git = "https://github.com/jacquesh82/wonderful_iced", rev = "…" }
```

## Use

```rust
use iced::widget::{button, column, text};
use iced::{Element, Theme};
use wonderful_iced::{halo, number, switch};

fn view(state: &State) -> Element<'_, Message> {
    column![
        switch(state.lights).on_toggle(Message::Lights),
        // The value gives the direction, the text is what is shown.
        number(state.price, format!("{:.2} €", state.price)).size(40),
        // The halo carries the hover: the button keeps no background.
        halo(
            button(text("Settings"))
                .style(|theme: &Theme, _| button::Style {
                    text_color: theme.palette().text,
                    ..Default::default()
                })
                .on_press(Message::Settings),
        ),
    ]
    .into()
}
```

There is no message per frame to handle and no subscription to run. Each widget
keeps its motion in its own state, asks for frames while it moves, and stops
asking once at rest.

### Reduced motion

iced does not read the desktop's preference, so the application passes it on:

```rust
wonderful_iced::motion::set_reduced(true);
```

Every widget then changes state at once.

### Colors

`switch` takes its colors from your iced theme; change them with `.style(…)`.
`halo` and `number` follow the current text color, unless given a `.color(…)`.

## Demo

```sh
cargo run --example demo
```

`scripts/demo-gif.sh` records the page above again, on a virtual screen. It
needs Xvfb, xdotool and ffmpeg.

## Good to know

- iced draws on the GPU (wgpu) or in software (tiny-skia); the widgets are
  checked with both.
- `number` expects digits from 0 to 9. Other numerals are shown without rolling.
- Screen readers: iced 0.14 has no accessibility tree. The number exposes its
  text and the switch its focus to iced operations, nothing more.

## Inspiration

The ideas come from the web: [Animate UI](https://github.com/imskyleen/animate-ui)
for the switch, [NumberFlow](https://github.com/barvian/number-flow) for the
rolling digits, [Motion](https://github.com/motiondivision/motion) for springs,
and LottieFiles' [motion design guide](https://github.com/LottieFiles/motion-design-skill)
for timings. The code is written from scratch in Rust.

Made for [hyprdesk](https://github.com/jacquesh82/hyprdesk), a desktop
environment in native Rust.

## License

[GPL-3.0-or-later](LICENSE).
