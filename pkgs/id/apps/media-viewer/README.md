# Media Viewer (GIF / Video / Audio + WebVTT + MediaStream)

Pure multi-platform media playback, WebVTT captioning, and MediaStream ceiling
app built on `Ui`, `Line`, and `RocJson`. Compiles to `roc-world`
(`program/media-viewer.wasm`), `roc-web-wasm` (`web/media-viewer-web.wasm`),
and `roc-stdio` (`stdio/media-viewer-stdio`) with zero WASM host imports and
zero `0x1B` escape bytes on stdio, and via `line_mode = true`
(`default_surface = "semantic"`) also supports `roc-html`, `roc-gopher`,
`roc-gemini`, `roc-telnet`, and `roc-ssh` as declared in `app.toml`.

## Features

- Playback controls: `play`, `pause`, `seek <ms>`, `mute`, `unmute`.
- Graceful audio degradation (`audio absent` -> `audio_available=false`,
  `degraded_to_captions=true`) preserving synchronized WebVTT cues.
- Real pure-Roc WebVTT parser (`parse_vtt <text>`) with integer millisecond
  tick `timescale: 1000` and active cue rendering for `position_ms`.
- MediaStream state machine enforcing `MAX_FRAME = 65536` (`FrameTooLarge`
  before credit decrement) and `MAX_MEDIA_BYTES = 268435456` (exact 256 MiB
  accepted, `+1B` rejected with `Oversize` before finish, `stream_abort` leaves
  zero partial artifacts, `stream_finish` persists exact artifact size).
- Arcade challenge mode, **Cue Quest** (see below): caption-timing and
  stream-ceiling rounds scored against a 300-point goal.

## Commands

- `play` / `pause` / `seek <ms>` / `mute` / `unmute`
- `audio present` / `audio absent`
- `parse_vtt <webvtt>` — parse a WebVTT track (supports real newlines or `\n`)
- `stream_open [ceiling] [credit]` — open a MediaStream (default 268435456 B, 5000 credit)
- `stream_push <frame_bytes> [repeat]` — push frame(s) within 64 KiB / 256 MiB limits
- `stream_finish` — finalize buffered stream into a persisted artifact
- `stream_abort` — discard stream buffer with zero partial artifact persisted
- `status` / `quit` / `help` / `reset` (back to the READY demo state)

## Arcade challenge mode: Cue Quest

Declared button row `[Challenge] [Hint] [Next] [Help] [Reset]` in the
semantic view and stdio (with a Goal/Score/Banked/Round/Tries/Streak HUD);
the same commands work as text input / Quake-terminal lines. Playback and
stream state are untouched by the game.

- `challenge` — start (or restart) a set: 5 escalating rounds, 3 tries
  each. Rounds ask for cue counts (NOTE blocks and invalid timing lines are
  traps in later sets), ms until the on-screen caption ends after a seek,
  whole frames that fit under a stream ceiling, silence gaps between cues,
  and credit-capped pushable bytes. Every answer is computed by the real
  WebVTT parser / ceiling math, never stored.
- `answer <n>` — guess (a bare number also answers a live round). Correct
  scores 100/60/30 by try plus a streak bonus (10 per consecutive correct
  round, capped at 40); wrong answers count down tries with a
  `DANGER: last try!` warning, and round 5 below goal raises a
  `DANGER: final round` pace warning. Malformed answers use no try.
- `hint` — −25 points once per round (repeat hints are free): an answer
  range plus the first step, never the answer itself.
- Reach 300 points by the end of round 5 to WIN (otherwise LOSE), with an
  S/A/B/C/D grade (S ≥ 500, A ≥ 400, B ≥ 300, C ≥ 200).
- `next` — after a finished set, bank its score and start a harder set
  (set 2, then set 3, which repeats for later sets). `again` does the same
  after a finish, or restarts the challenge otherwise.
- Snapshot format is additive: challenge state rides as extra JSON keys,
  and legacy v1 snapshots without them restore unchanged with the game
  idle.

## Manifest contract (`app.toml`) and build

- **Identity:** `id = "media-viewer"`, `name = "Media Viewer"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`
- **Program & web adapter:** `[program]` `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/media-viewer"`
- **Platforms & surface:** `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/media-viewer-web.wasm"`
- **Capabilities & purity:** `purity = "pure"`, `permissions = []` (matches `wants = |_model| "{}"` in `core/App.roc`, covered by 22 inline `expect` tests)
- **Build & test:** From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/media-viewer/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/media-viewer/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/media-viewer/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/media-viewer/stdio/build.sh
```

(`program/build.sh` emits `program/media-viewer.wasm`, `web/build.sh` emits `web/media-viewer-web.wasm`, and `stdio/build.sh` emits `stdio/media-viewer-stdio`.)

## Host ABI & Platform Contracts

`media-viewer` targets three Roc platform bindings (`program/main.roc`, `web/main.roc`, `stdio/main.roc`) alongside multi-protocol adapter delivery declared in `app.toml` (`supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`, `[interfaces.web] mode = "adapter"`, `route = "/media-viewer"`, `wasm_bundle = "web/media-viewer-web.wasm"`):

- **`roc-world`** (`program/main.roc` -> `App.program`): Implements the [`roc-world` Host ABI](../../examples/roc-world/ABI.md) (Wasm32 8-callback Plaza ABI v1 `plaza_*` guest compiled to `program/media-viewer.wasm`) for host execution and semantic/text protocol adapters (`roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).
- **`roc-web-wasm`** (`web/main.roc` -> `App.program`): Implements the [`roc-web-wasm` Host ABI](../../examples/roc-web-wasm/ABI.md) for browser WASM adapter delivery at `/media-viewer`.
- [**`roc-stdio`**](../../examples/roc-stdio/README.md) (`stdio/main.roc` -> `App.stdio_program`): Exposes the native `x64musl` 3-callback line-mode stdio entrypoint directly from `App.stdio_program` (zero `0x1B` escape bytes).

### Capabilities & Wants Contract

- **Manifest declaration (`app.toml`)**: `purity = "pure"`, `permissions = []`.
- **Runtime `wants` (`core/App.roc:154-155`)**: `wants = |_model| "{}"` (checked at `core/App.roc:2200` and wired into `App.program` at `core/App.roc:96`) emits an empty capability request object on every state per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol).
- **Audit status**: Pure manifest declaration and empty `wants` contract match across `app.toml` and Roc bindings with zero runtime ABI drift observed.

## Scheduled CI & Fleet Registry

- **Canonical schedule registry:** [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md)
- **Scheduled `pkgs/id` workflows:**
  - [`id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *`)
  - [`id-check.yml`](../../../../.github/workflows/id-check.yml) (`41 8 * * *`)

## Manifest Drift Audit

Audited at base `64b6f0b5b7613e24d73da6c3c1af359d9e4597ec` (run `20270101-205715z`, model `Gemini`, `2027-01-01T20:57:15Z` / `2027-01-01T14:57:15-06:00`, seed `Gemini|2027-01-01T20:57:15Z|2027-01-01T14:57:15-06:00`):

- **Manifest:** `app.toml` parses cleanly (`tomllib`).
- **Identity:** `id = "media-viewer"`, `name = "Media Viewer"`, `version = "0.1.0"`.
- **Classification:** `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`.
- **Program & Interface:** `program.kind = "roc-world"`, `program.source = "program/"`, `interfaces.web.mode = "adapter"`, `interfaces.web.route = "/media-viewer"`.
- **Platforms:** 8 declared (`roc-world, roc-web-wasm, roc-stdio, roc-html, roc-gopher, roc-gemini, roc-telnet, roc-ssh`), `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/media-viewer-web.wasm"`.
- **Purity & Permissions:** `purity = "pure"`, `permissions = []`.
- **Source Verification (`core/App.roc`):** `wants = |_model| "{}"` (lines 155-155); **22** inline `expect` blocks.
- **Drift Result:** **0 code/manifest drift** detected between `app.toml` and `core/App.roc`.
