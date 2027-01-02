# wonderful_iced

[![License: GPL v3+](https://img.shields.io/badge/license-GPL--3.0--or--later-blue)](LICENSE)
![iced 0.14](https://img.shields.io/badge/iced-0.14-7b72f5)
![Rust 1.88+](https://img.shields.io/badge/Rust-1.88%2B-dea584)

**Animated widgets for [iced](https://iced.rs): liquid glass, blocks that fade
and blur as one, rolling numbers and springy controls. No fork of iced.**

![A round lens glides over colorful cards and bends their text and edges, while the page scrolls under a glass bar](assets/glass.gif)

They sit next to iced's own widgets and replace none of them, so you can adopt
them one screen at a time.

## Beyond what iced draws

iced draws straight to the window: a widget can neither make its whole content
translucent, nor read what is behind it. wonderful_iced has iced's software
renderer draw the content off screen, works on the pixels, and hands iced an
ordinary image. It looks the same on the GPU (wgpu) and in software
(tiny-skia).

With the `wgpu` feature, the blur and the refraction of the glass are left to
the graphics card, in windows it draws. Turn it on if your application uses
iced's `wgpu` renderer, which is its default.

![Placeholders give way to rows that come in one after the other out of a blur, amounts are blurred, and a banner fades away as one block](assets/layers.gif)

| Widget | What it does |
|---|---|
| `backdrop` + `glass` | A pane that blurs what is behind it and bends it at the edge, with a shadow and a rim of light. The page may scroll underneath. |
| `appear` | Content comes in out of a blur. Give each row a longer delay for a cascade. |
| `layer` | A whole block with an opacity, a blur, a scale and an offset. Change a value and it is animated; `on_end` tells when a block that fades away can be removed. |

## Controls

![Ticks draw themselves, a slider swells and stretches past its end, a pill slides between options, a section unfolds, rings and bars fill](assets/controls.gif)

| Widget | What it does |
|---|---|
| `button` | Gives under the finger. A ring turns in place of its content while its action goes on, then a tick draws itself. |
| `switch` | The knob slides on a spring and stretches while pressed. |
| `check` | The tick draws itself. Its label answers too. |
| `segmented` | The pill slides from one option to the next, stretching like a drop. |
| `select` | A field that opens its list, on the chosen option. The highlight slides, a long list scrolls, and letters go to an option. |
| `slider` | Swells when held, and gives a little when pulled past its ends. |
| `progress` | A bar or a ring; `None` when the time left is unknown. |

They light up under the pointer. They act on release, so leaving first cancels,
and work from the keyboard: Space, Enter, the arrows, Home and End.

## Over the page

![Rows slide to their new place, toasts come and leave in a corner, a settings panel slides in, and a dialog opens over the darkened page](assets/overlays.gif)

![A menu opens under its button, its highlight slides from one command to the next, a list of themes opens under a field, and a button turns a ring then draws a tick](assets/menus.gif)

| Widget | What it does |
|---|---|
| `modal` | A dialog in the middle of the page, or a panel along an edge. Escape or a press outside closes it, and the focus stays inside. |
| `toasts` | Messages in a corner. Each leaves after its time, which waits under the pointer, or when pressed; then you remove it from your list. |
| `popover` | A block next to an element. It turns over when there is too little room, follows the page as it scrolls, and keeps Tab within it. |
| `menu` | Commands that open when an element is pressed. Nothing to keep in the application. |
| `tooltip` | A few words while the pointer rests on an element, or the keyboard focus. Along a toolbar, the next one comes at once. |
| `list` | Rows with a key slide to their new place when others come, leave or are sorted. |

Put `modal` and `toasts` at the root of the view, and `popover`, `menu`
and `tooltip` where their element is.

## Content

![A home panel: the temperature rolls to its new value, and every number rolls when another room is chosen](assets/home.gif)

| Widget | What it does |
|---|---|
| `number` | Each digit rolls to its new value: up when the number rises, down when it falls. You keep control of the format. |
| `switcher` | One content gives way to another, in the direction you choose: pages, or the steps of a form. |
| `collapse` | A section unfolds and pushes what follows. |
| `skeleton` | A placeholder crossed by a gleam, shared by the whole page. |
| `halo` | A hover and press veil that fades around any content. |

## Install

```toml
[dependencies]
iced = "0.14"
wonderful_iced = { version = "0.6", features = ["wgpu"] }
```

Or from this repository, with
`git = "https://github.com/jacquesh82/wonderful_iced", tag = "v0.6.0"` in place
of the version. What changed: [CHANGELOG.md](CHANGELOG.md).

## Use

```rust
use std::time::Duration;

use iced::widget::{column, container, stack, text};
use iced::{Element, Fill};
use wonderful_iced::{appear, backdrop, glass, layer, number, slider, switch};

fn view(state: &State) -> Element<'_, Message> {
    let page = column![
        // Rows come in one after the other.
        appear(text("First")),
        appear(text("Second")).delay(Duration::from_millis(80)),
        // The value gives the direction, the text is what is shown.
        number(state.price, format!("{:.2} €", state.price)).size(40),
        // Blurred when private, sharp again when not.
        layer(text("IBAN")).blur(if state.private { 8.0 } else { 0.0 }),
        switch(state.private).on_toggle(Message::Private),
        slider(0.0..=1.0, state.volume).on_change(Message::Volume),
    ];
    // What is behind first, then the glass.
    stack![
        backdrop(page),
        container(glass(container(text("Now playing")).padding(16)).radius(30.0))
            .center_x(Fill)
            .align_bottom(Fill),
    ]
    .into()
}
```

There is no message per frame to handle and no subscription to run. Each widget
keeps its motion in its own state, asks for frames while it moves, and stops
asking once at rest. Only `skeleton`, a `progress` of unknown length and a
busy `button` keep moving, at 60 frames per second at most.

iced draws the whole window again for each frame, so widgets scrolled out of
sight ask for none. Only `collapse` still does, since it moves what follows it.

### Reduced motion

iced does not read the desktop's preference, so the application passes it on:

```rust
wonderful_iced::motion::set_reduced(true);
```

Every widget then changes state at once.

### Colors

Widgets take their colors from your iced theme. Controls accept a `.style(…)`,
the others a `.color(…)`, and glass a `.tint(…)`.

`themes` holds seven ready-made ones, from the Kinesis desktop: `slate`,
`light`, `glass`, `amber`, `ink`, `forest` and `high_contrast`. They are plain
iced themes, so iced's own widgets follow too:

```rust
fn theme(&self) -> iced::Theme {
    wonderful_iced::themes::slate()
}
```

A `themes::Pack` adds how much each surface lets through: its opacity, blur,
edge and light. A pane of glass takes them with `.material(pack.menus)`.

**A theme type of your own.** Implement `Catalog` for it: one method gives its
colors, the others restyle each control if you wish.

**Follow the desktop.** With the `kthemes` feature, `kthemes::follow()` is a
subscription that tells the theme of the Kinesis desktop, then each new one,
and whether to reduce motion. On another desktop it says nothing.

## Limits

- **Cached canvases.** iced's `canvas::Cache` belongs to one renderer: inside
  `appear`, `layer` or `backdrop`, it makes iced panic when the window is drawn
  by the GPU. Use `wonderful_iced::canvas::Cache` instead (feature `canvas`),
  which has the same methods and serves both. Widgets that hold iced's cache
  themselves, such as `qr_code`, must stay out of these blocks.
- **Custom shaders** do not show through glass, nor in a block while it fades.
- **`tiny-skia`** must stay among iced's features (it is there by default).
  Without it, blocks appear without a fade and glass is a plain translucent
  pane.
- **Cost.** Glass is computed on the processor each time what is behind it
  changes, and kept otherwise, even while the pane itself or the rest of the
  window is animated: about 3 ms for a 350 × 50 bar on a HiDPI screen, 8 ms for a
  900 × 64 one, on a desktop machine in release mode. The `wgpu` feature makes
  this about three times cheaper; what remains is the capture of the page, which
  iced only allows on the processor. Prefer bars and cards to
  full-window panes, and try it with `--release`: debug builds are much slower.
- **Glass in a `scrollable`** is not supported; the page behind it may scroll.
- **Screen readers.** iced 0.14 has no accessibility tree. Texts and focus are
  exposed to iced operations, nothing more.

## Demo

```sh
cargo run --release --example demo
```

`scripts/demo-gif.sh` records the pages above again, on virtual screens. It
needs Xvfb, xdotool and ffmpeg.

## Inspiration

The ideas come from the web: [Animate UI](https://github.com/imskyleen/animate-ui)
and [Magic UI](https://magicui.design) for controls and entrances,
[Liquid Glass React](https://github.com/rdev/liquid-glass-react) for the glass,
[NumberFlow](https://github.com/barvian/number-flow) for the rolling digits,
[Motion](https://github.com/motiondivision/motion) for springs, and LottieFiles'
[motion design guide](https://github.com/LottieFiles/motion-design-skill) for
timings. The code is written from scratch in Rust.

Made for [hyprdesk](https://github.com/jacquesh82/hyprdesk), a desktop
environment in native Rust.

## License

[GPL-3.0-or-later](LICENSE).
