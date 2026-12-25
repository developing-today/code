# Colony

A platform-agnostic Roc colony hauling simulation on a 4x2 board.
Haul ore from `(2,1)` and `(3,1)` one unit at a time to the stockpile at `(0,1)` with event-id deduplication and succession snapshots.

- Pure game logic: `game/Game.roc` (`33` inline `expect` tests; `wants = |_model| "{}"`)
- `roc-world` target: `program/main.roc` (`bash program/build.sh` → `program/colony.wasm`)
- `roc-web-wasm` target: `web/main.roc` (`bash web/build.sh` → `web/colony-web.wasm`)
- `roc-stdio` line target: `stdio/main.roc` (`bash stdio/build.sh` → `stdio/colony-stdio`)
- Declared platforms (`app.toml`): `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "screen"`, `line_mode = true`, `purity = "pure"`, `permissions = []`)

## Manifest Contract (`app.toml`)

- **App ID / Version**: `colony` (`0.1.0`), genres `simulation`, `sandbox` (`primary_genre = "simulation"`)
- **Program Entry**: `[program] kind = "roc-world"`, `source = "program/"`
- **Web Interface**: `[interfaces.web] mode = "adapter"`, `route = "/colony"`, `wasm_bundle = "web/colony-web.wasm"`
- **Platforms**: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & Input**: `default_surface = "screen"`, `line_mode = true`
- **Purity & Permissions**: `purity = "pure"`, `permissions = []`

## Verification

- Pure tests: `roc test game/main.roc`
- Type checks: `roc check program/main.roc`, `roc check web/main.roc`, `roc check stdio/main.roc`

## Text Controls, Goal, Win/Lose

Both modes are fully playable by keyboard/buttons (button labels like `[mine]`
are accepted verbatim); `hint` sets the outcome to the next suggested move and
`help` lists commands in either mode.

- **Prologue** (`init(0/1)`, 4x2): walk with `w/a/s/d`, `up/down/left/right`,
  `north/south/east/west`, `^/<v/>`, or `walk <dir>`; `mine <dir>` /
  `harvest <dir>`, or bare `mine`/`harvest`/`x` for adjacent ore (E, W, N, S
  order); `deposit`/`drop`/`enter`/`space` at the stockpile. Goal: store
  2 ore (`score = stored*100 + pack*25`, goal score 200) — phase becomes
  `supplied` (further moves answer `already-supplied`), then `next` starts
  the frontier. `next` before that answers `next: supply goal first`.
  View (32x7) shows pack/stored/score, `goal=2`, and a button row
  `[^][<][v][>][mine][drop][hint]` (`[next] start frontier` once supplied).
- **Frontier** (`init(seed>=2)`, 16x10): same walk keys/words plus
  `walk/mine/harvest <dir>` (words or `N/S/E/W`), bare `mine`/`x` harvests an
  adjacent resource, `build <kind>`, `select <id>`, `succession [name]`,
  `day`/`end-day`, and `next` = end day. Goal: score 500 or survive to
  year 2 (`thriving` = win); all crew starved/exhausted is `collapsed`
  (lose). When thriving/collapsed, `next` founds a new frontier at
  `seed+1`. View (40x17 boxed) shows `goal=500`, a danger/goal line
  (`DANGER food low…`, `DANGER winter coming, no hearth…`, `WIN/LOSE … type
  next…`), and buttons `[next][hint][day][build farm]`.
- **Records** add `play_score`, `goal_score` (200 prologue / 500 frontier),
  and `danger` (`""`, `food-low`, `winter-no-hearth`, `thriving`,
  `collapsed`) alongside the existing fields.
