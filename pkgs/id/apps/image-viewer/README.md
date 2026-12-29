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

`challenge` (or `play`) starts an arcade quiz over image/viewer maths: 6
escalating rounds, 3 lives, and streak scoring (`round*100 + streak*25` per
correct answer). Answer with `answer <n>` or a bare number; a wrong answer
costs 150 points and a life, and `hint` costs 30 once per round. Unpaid
costs become debt (capped at 300) that survives `challenge off`, restarting,
and losing, and is repaid from future gains first — hints cannot be farmed
by quitting. The last life (or debt near the cap) raises a `DANGER` warning
next to the `GOAL` line.

Every phase shows a verbatim, state-aware `Buttons: [cmd] [cmd]...` row
whose bracketed tokens are exact accepted commands — answer choices while
playing, `[next]`/`[challenge]`/`[challenge off]` after a finish, viewer
commands while idle — so buttons, typed commands, and terminals all drive
the same game, and both winning and losing are reachable by buttons alone.
Questions vary by seed and by restart cycle (seed 0's first run is the
legacy set); quitting or losing advances to a fresh variant instead of
replaying memorised answers. Clearing round 6 wins with an S/A/B/C/D grade
(all reachable in real play); losing all lives caps the grade at F. `next`
after a win starts a harder level, after a loss an easier retry.

While a round is live the viewer locks (`info`/`zoom`/`pan`/`ladder`/
`display`/`inspect`/`help` refuse with a zero-change `NOTICE`) and
dimensions/zoom/pan/BLAKE3 mask in stdio, semantic view, and records, so
the viewer cannot be used as an answer oracle; everything unlocks when the
run finishes. Junk or extra-argument input is likewise a zero-change
`NOTICE`. Game state rides in snapshots only while a run is active, with
seed/debt/cycle as additive keys omitted at their legacy defaults, so
legacy snapshots restore byte-compatibly; forged snapshot state is
validated against reachable play and normalised or dropped.

## Manifest contract (`app.toml`) and build

- **Identity:** `id = "image-viewer"`, `name = "Image Viewer"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`
- **Program & web adapter:** `[program]` `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/image-viewer"`
- **Platforms & surface:** `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/image-viewer-web.wasm"`
- **Capabilities & purity:** `purity = "pure"`, `permissions = []` (matches `wants = |_model| "{}"` in `core/App.roc`, covered by 18 inline `expect` tests)
- **Build & test:** `roc test apps/image-viewer/core/main.roc`, `program/build.sh` (`program/image-viewer.wasm`), `web/build.sh` (`web/image-viewer-web.wasm`), and `stdio/build.sh` (`stdio/image-viewer-stdio`)

## Host ABI & Platform Contracts

- **Host & capability specs:** Conforms to the [`roc-world` ABI](../../examples/roc-world/ABI.md), the [`roc-web-wasm` ABI](../../examples/roc-web-wasm/ABI.md), the [`roc-stdio` README](../../examples/roc-stdio/README.md) (Zig host [`stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)), and the [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) capability contract.
- **Adapter entrypoints:** `program/main.roc:12` ([`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)) and `web/main.roc:12` ([`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)) expose `App.program`; `stdio/main.roc:17` ([`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)) exposes `App.stdio_program`.
- **Core ABI hooks & capability declarations:** `app.toml` declares `purity = "pure"` and `permissions = []`, matching `core/App.roc:108-109` (`wants = |_model| "{}"`), alongside `layout` (`core/App.roc:409-410`), `records` (`core/App.roc:543-544`), `snapshot` (`core/App.roc:579-580`), and `restore` (`core/App.roc:616-617`).
- **Build scripts & outputs:** `program/build.sh` builds and validates `program/image-viewer.wasm`, `web/build.sh` builds and validates `web/image-viewer-web.wasm` (checked via `wasm_size_budget image-viewer image-viewer-web.wasm`), and `stdio/build.sh` builds `stdio/image-viewer-stdio`.
