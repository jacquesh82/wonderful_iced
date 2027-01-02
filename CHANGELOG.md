# Changelog

## 0.6.0 — 2027-01-02

### Added

- `popover`: a block that opens next to an element, above the page. It may be
  made of `glass`.
- `tooltip`: a few words next to an element, while the pointer rests on it.
- `menu`: commands that open next to an element.
- `select`: one option out of a list that opens under the field.
- `button`: filled, quiet or for danger, it also tells how its action is going.
- `switcher`: a content that gives way to another.

## 0.5.1 — 2027-01-01

### Added

- `switch`, `check`, `slider` and `segmented` light up under the pointer.
- `slider` and `segmented`: Home and End go to the first and last value.

## 0.5.0 — 2027-01-01

### Added

- `themes`: seven ready-made iced themes, from the Kinesis desktop, and `Pack`,
  which adds the opacity, blur and light of each surface.
- `Catalog`: the controls take any theme type, not only iced's.
- `kthemes`, a feature: the theme of the Kinesis desktop, followed as it changes.
- `glass`: `.material(…)`, `.highlight(…)` and `.glow(…)`, a light that follows
  the pointer.

### Changed

- `switch`, `check`, `segmented` and `slider` have one more type parameter, the
  theme. `switch::<Message>(…)` becomes `switch::<Message, _>(…)`, and a closure
  given to `.style(…)` may have to name its type: `|theme: &Theme| …`.

### Fixed

- `switch`: when off, its knob stays visible in themes with softer colors.

## 0.4.0 — 2027-01-01

### Added

- `modal`: a dialog in the middle of the page, or a panel along an edge.
- `toasts` and `toast`: messages that come over the page, wait, and leave.
- `list`: rows with a key, that slide to their new place.

## 0.3.0 — 2027-01-01

### Added

- Feature `wgpu`: the graphics card blurs and bends the glass in the windows it
  draws, about three times quicker while the page scrolls underneath.
- `check`: `label`, with `text_size` and `font`. The label answers the pointer.
- `layer` and `appear`: `on_end`, a message once the block comes to rest.

### Changed

- What is behind the glass is captured only when it may have changed. A motion
  in the pane, or elsewhere in the window, no longer costs a capture per frame.
- Widgets out of sight ask for no frame, except `collapse`, which moves what
  follows it.
- `check` needs a renderer that draws text, as `iced::Renderer` does.

## 0.2.1 — 2026-12-30

- `canvas::Cache` (feature `canvas`), for cached canvases inside fades and under
  glass.

## 0.2.0 — 2026-12-30

- Liquid glass, whole-block fades and blurs, `check`, `segmented`, `slider`,
  `progress`, `collapse` and `skeleton`.
