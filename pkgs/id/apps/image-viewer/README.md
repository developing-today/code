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
- `challenge` / `play` — start Pixel Quest (see below); `answer <n>` or a bare number, `hint`, `next`, `challenge off`

## Pixel Quest (challenge mode)

`challenge` (or `play`) starts an arcade quiz over the sample image and
viewer maths: 6 escalating rounds (ladder rungs, aspect ratio, zoom steps to
800%, megapixels, the 100 MP pixel ceiling, uncompressed RGBA size), 3 lives,
and streak scoring (`round*100 + streak*25` per correct answer). Answer with
`answer <n>` or a bare number; `hint` costs 30 points once per round; the
last life raises a `DANGER` warning. Clearing round 6 wins with an S/A/B/C
grade (losing all lives is grade F); `next` then starts a harder level, and
`challenge off` exits. Viewer commands keep working mid-game, the HUD shows
as `[Challenge] [Hint] [Next] [Help]` with a goal line, and game state rides
in snapshots only while a run is active (legacy snapshots restore idle).

## Manifest contract (`app.toml`) and build

- **Identity:** `id = "image-viewer"`, `name = "Image Viewer"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`
- **Program & web adapter:** `[program]` `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/image-viewer"`
- **Platforms & surface:** `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/image-viewer-web.wasm"`
- **Capabilities & purity:** `purity = "pure"`, `permissions = []` (matches `wants = |_model| "{}"` in `core/App.roc`, covered by 11 inline `expect` tests)
- **Build & test:** `roc test apps/image-viewer/core/main.roc`, `program/build.sh` (`program/image-viewer.wasm`), `web/build.sh` (`web/image-viewer-web.wasm`), and `stdio/build.sh` (`stdio/image-viewer-stdio`)
