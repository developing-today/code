# Image Viewer

Pure multi-platform image inspector and viewer built on `Ui`, `Line`, and
`RocJson`. Compiles to `roc-world` (`program/image-viewer.wasm`),
`roc-web-wasm` (`web/image-viewer-web.wasm`), and `roc-stdio`
(`stdio/image-viewer-stdio`) with zero WASM host imports and zero `0x1B` escape
bytes on stdio, and via `line_mode = true` (`default_surface = "semantic"`)
also supports `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and
`roc-ssh` as declared in `app.toml`.

## Features

- Image metadata inspection: dimensions, format, EXIF (`colorSpace=sRGB`,
  camera, orientation), and 64-hex BLAKE3 digest summary.
- Pan and zoom controls (`zoom +`/`-`/`reset`, `pan left`/`right`/`up`/`down`/`reset`).
- Presenter-mediated terminal graphics ladder (`kitty`, `sixel`, `halfblock`,
  `ascii`) with `display text` (`ID_DISPLAY=text`) ASCII enforcement and zero
  raw `0x1B` escape bytes.
- Security guards: magic-byte MIME verification (`mime_magic_mismatch` on HTML
  disguised as `image/png`) and pre-decode pixel ceiling enforcement
  (`pixel_ceiling_exceeded` when `w * h > 100_000_000`).

## Commands

- `info` — display image metadata, EXIF, BLAKE3, zoom, and pan
- `zoom +` / `zoom -` / `zoom reset` — adjust zoom (`+50%`, `-25%` min `25%`, `100%`)
- `pan left` / `pan right` / `pan up` / `pan down` / `pan reset` — pan by 10px steps
- `display text` / `display auto` — toggle text-only ladder clamping
- `ladder kitty` / `ladder sixel` / `ladder halfblock` / `ladder ascii` — select render ladder
- `inspect <mime> <header_text> <w> <h>` — verify magic bytes and pixel ceiling
- `quit` — exit session
