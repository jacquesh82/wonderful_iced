# Changelog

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
