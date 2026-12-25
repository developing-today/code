# Harbor Hex

A pure route model for an original two-seat hex-channel connection game on a radius-two axial hex board (19 cells). `X` links the west and east docks; `O` links the north and south docks. See `RULES.md` for the full rules and test oracle specification.

## Manifest Summary (`app.toml`)

- **App ID / Metadata**: `harbor-hex` (`name = "Harbor Hex"`, `version = "0.1.0"`, `primary_genre = "board"`, `genres = ["board", "strategy"]`)
- **Program**: `kind = "roc-world"`, `source = "program/"`
- **Web Interface**: `mode = "adapter"`, `route = "/harbor-hex"`
- **Supported Platforms (8)**: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & Input**: `default_surface = "text"`, `line_mode = true`
- **Wasm Bundle**: `web/harbor-hex-web.wasm`
- **Purity & Permissions**: `purity = "pure"`, `permissions = []` (`game/Game.roc` returns `wants = |_model| "{}"`)

## Layout

- `game/Game.roc` / `game/main.roc`: Pure connection-game model implementing `init`, `update`, `view`, `layout`, `records`, `wants`, `snapshot`, and `restore` (10 inline `expect` tests in `game/Game.roc`).
- `program/main.roc`: Thin `roc-world` entry point exporting `Game.program` (no standalone `program/build.sh` is checked in yet).
- `stdio/main.roc`: Thin `roc-stdio` entry point supporting `records` / `state` inspection and `reset` (no standalone `stdio/build.sh` is checked in yet).
- `web/main.roc` (`web/build.sh`, delegating to `pkgs/id/scripts/build-midway.sh`): Thin `roc-web-wasm` entry point.

## Commands & Persistence

- **Move input**: `<cell> <axis>` where `<cell>` is `1`..`19` and `<axis>` is `q` (`─`), `r` (`╲`), or `s` (`╱`) (for example, `10 q`).
- **Reset**: `reset` restores the initial empty board.
- **Records JSON**: `{"app_id":"harbor-hex","moves":<ply_count>,"turn":"<turn>","result":"<result>"}`
- **Snapshot format**: `HH1;<move1>;<move2>;...` (max 98 UTF-8 bytes; verified on `restore` by replaying moves and comparing canonical `snapshot` output).
