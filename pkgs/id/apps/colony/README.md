# Colony

A platform-agnostic Roc colony hauling simulation: a 4x2 outpost prologue
that expands into a seeded 16x10 frontier colony. Haul ore one unit at a
time to the stockpile, then keep the frontier crew fed through the seasons,
with event-id deduplication and succession snapshots.

- Pure game logic: `game/Game.roc` (`84` inline `expect` tests; `wants = |_model| "{}"`)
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

Both modes are fully playable by keyboard/buttons. The view declares
state-aware verbatim `Buttons:` rows (only currently-valid orders, exact
command tokens), and the same commands work typed in the text box or
terminal. Input is case/bracket/whitespace-insensitive (`[Mine East]`,
`MINE east` and `mine east` are one order); every rejected order answers
with an explanatory `NOTICE ...` and changes nothing. The view always
shows `GOAL:`, `DANGER` and `GRADE` lines. `hint` costs 15 score (max
3/round, charged as debt even at score 0); `undo` costs 10 (max 3/round,
never refunds hints, cannot undo a finished round); `quit`/`abandon`
records a loss; `reset` preserves the seed (and frontier level).

- **Prologue** (`init(0/1)`, 4x2): walk with `w/a/s/d`, arrows or
  `walk <dir>`; `mine [dir]` / `harvest [dir]` / `x` beside an ore vein;
  `drop`/`deposit` at the stockpile (pack holds 1). Goal: store 2 ore
  (score 200) for the `supplied` win, then `next` starts the frontier;
  `next` before that explains itself. Declared buttons cover the valid
  walks, `mine`/`drop` when usable, `hint`, `undo`, `help`, `reset`,
  `quit` — a button-only win is covered by an `expect`.
- **Frontier** (`init(seed>=2)`, 16x10): same walk/mine orders plus
  `build farm|workshop|hearth|stockpile|watchtower` (at your tile,
  costs shown in refusal notices), `select <id>`, `succession [name]`
  (once per day; repeats earn nothing), and `day`/`next` to end the day.
  Resources are auto-stored up to the storage cap; foraged ground is
  spent once harvested. Goal: score 500 or survive to year 2
  (`thriving` = win); a crew starved to hunger 100 is `collapsed`
  (lose) — idling without food production loses before year 2. A
  finished colony mints no further points by text or JSON. `next`
  after a win founds seed+1 at the next level (goal +100, starting
  food -2, capped at level 5); after a loss/abandon it retries seed+1
  at the same level.
- **Records** add `play_score` (net of hint/undo debt), `goal_score`
  (200 prologue / 500+ frontier by level), `danger`, `grade`,
  `hints`, `undos`, `level` and `quit` alongside the existing fields.
  Snapshots stay v2 with additive `hints`/`undos`/`level`/`quit`/
  `history` fields, so legacy v1/v2 saves still restore; forged
  snapshots are clamped to reachable states (a restored win needs
  the goal score or year 2, a collapse needs a starved crew).

## Host ABI & Platform Contracts

- **Canonical ABI specs**: [roc-world/ABI.md](../../examples/roc-world/ABI.md) (Wasm32 8-callback Plaza guest ABI v1: `plaza_*`, `plaza_abi_version() -> 1`, compiled to `program/colony.wasm`), [roc-web-wasm/ABI.md](../../examples/roc-web-wasm/ABI.md) (browser Web Wasm ABI v1: `web_*`), and [roc-stdio/README.md](../../examples/roc-stdio/README.md) (stdio host adapter).
- **Program hooks & capabilities (`wants`) protocol**: [WANTS_PROTOCOL.md](../../crates/id-caps/WANTS_PROTOCOL.md) — [game/Game.roc](game/Game.roc) defines `layout` (`lines 1465-1466`), `records` (`lines 1560-1561`), `wants = |_model| "{}"` (`lines 1605-1606`, returning `"{}"` unconditionally, matching `purity = "pure"` and `permissions = []` in [app.toml](app.toml)), `snapshot` (`lines 1610-1611`), and `restore` (`lines 1658-1659`).
- **Platform bindings**:
  - [program/main.roc](program/main.roc) (`line 10`) — binds `Game.program` to [roc-world/platform.roc](../../examples/roc-world/platform.roc).
  - [web/main.roc](web/main.roc) (`line 17`) — binds `Game.program` to [roc-web-wasm/platform.roc](../../examples/roc-web-wasm/platform.roc) (`wasm_bundle = "web/colony-web.wasm"`).
  - [stdio/main.roc](stdio/main.roc) (`line 12`) — binds `{ init, update, view }` to [roc-stdio/platform.roc](../../examples/roc-stdio/platform.roc) and [stdio_host.zig](../../examples/roc-stdio/host/src/stdio_host.zig).
- **Manifest parity ([app.toml](app.toml))**:
  - `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "screen"`, `line_mode = true`, `purity = "pure"`, `permissions = []`.
