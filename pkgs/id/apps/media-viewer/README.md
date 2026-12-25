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

## Commands

- `play` / `pause` / `seek <ms>` / `mute` / `unmute`
- `audio present` / `audio absent`
- `parse_vtt <webvtt>` — parse a WebVTT track (supports real newlines or `\n`)
- `stream_open [ceiling] [credit]` — open a MediaStream (default 268435456 B, 5000 credit)
- `stream_push <frame_bytes> [repeat]` — push frame(s) within 64 KiB / 256 MiB limits
- `stream_finish` — finalize buffered stream into a persisted artifact
- `stream_abort` — discard stream buffer with zero partial artifact persisted
- `status` / `quit`
- `challenge` / `hint` / `next` / `help` / `reset` — arcade challenge (below)

## Arcade challenge

Button row in the semantic view: **[Challenge] [Hint] [Next] [Help] [Reset]**.
Three escalating levels against a per-level move budget (only playback/stream
commands spend a move): **1** (3 moves) seek into the second caption
(2000–4999 ms); **2** (3 moves) degrade to captions with `audio absent`;
**3** (5 moves) `stream_open`, `stream_push` at least 1024 bytes, then
`stream_finish`. Clearing a level awards `100 × level + 10` per unused move;
`hint` costs `10 × level` score (floored at 0, no move spent); `next` advances
only after a clear — clearing level 3 and pressing `next` wins, running out of
moves loses. `challenge` (or `challenge restart`) and `reset` restart from
level 1; `help` lists all commands. While the challenge is inactive,
`records`/`snapshot`/`stdio_view` carry no challenge data at all
(byte-identical to the pre-challenge form); the only always-on change is the
button row. Active challenge state round-trips through snapshot/restore.

## Manifest contract (`app.toml`) and build

- **Identity:** `id = "media-viewer"`, `name = "Media Viewer"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`
- **Program & web adapter:** `[program]` `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/media-viewer"`
- **Platforms & surface:** `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/media-viewer-web.wasm"`
- **Capabilities & purity:** `purity = "pure"`, `permissions = []` (matches `wants = |_model| "{}"` in `core/App.roc`, covered by 12 inline `expect` tests)
- **Build & test:** `roc test apps/media-viewer/core/main.roc`, `program/build.sh` (`program/media-viewer.wasm`), `web/build.sh` (`web/media-viewer-web.wasm`), and `stdio/build.sh` (`stdio/media-viewer-stdio`)
