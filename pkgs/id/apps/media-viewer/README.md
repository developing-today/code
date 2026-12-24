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
