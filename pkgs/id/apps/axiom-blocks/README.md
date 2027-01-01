# Axiom Blocks

A pure, multi-platform Baba Is You-style rule-mutation logic puzzle written in Roc, wrapping [`id-axiom-rules`](../../packages/id-axiom-rules/) (`WordRules.scan`, `Arena.enabled`, `Arena.won`, `Motion.step`, `WordBoard.shift`) and [`id-replay-overlay`](../../packages/id-replay-overlay/) (`Overlay.Timeline`, `Overlay.encode_json`).

Each room displays two synchronized **7×5** planes side-by-side (or stacked when viewport width `< 58`):

- **ARENA** — physical objects (`@`, `O`, `F`, `#`) governed by the currently active rules.
- **WORDS** — rule tokens read rightward or downward as `NOUN IS PROPERTY`. Shift any token into an adjacent blank `.` to rewrite room physics in real time.

## Manifest & Capabilities (`app.toml`)

- **App ID / Version:** `axiom-blocks` (`Axiom Blocks`, `0.1.0`), `primary_genre = "puzzle"`, `genres = ["puzzle", "logic", "replay-overlay"]`
- **Program:** `kind = "roc-world"`, `source = "program/"`
- **Web interface:** `mode = "adapter"`, `route = "/axiom-blocks"`
- **WASM bundle:** `web/axiom-blocks-web.wasm`
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface / input:** `default_surface = "text"`, `line_mode = true`
- **Purity & permissions (`app.toml`):** `purity = "pure"`, `permissions = ["graph", "graph.read"]`
- **Runtime `wants` (`game/Game.roc`):** unconditionally returns `"{}"` (`wants = |_m| "{}"`; graph triples are emitted as pure strings in `graph` view and `records` JSON without host capability requests).

## Controls

| Command                      | Effect                                                                                                                                    |
| ---------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------- |
| `w` / `up` / `north` / `n`   | Move `YOU` object(s) north                                                                                                                |
| `s` / `down` / `south`       | Move `YOU` object(s) south                                                                                                                |
| `a` / `left` / `west`        | Move `YOU` object(s) west                                                                                                                 |
| `d` / `right` / `east` / `e` | Move `YOU` object(s) east                                                                                                                 |
| `shift <x> <y> <dir>`        | Shift word tile at `(x, y)` into an adjacent blank cell (`dir`: `up`/`down`/`left`/`right`/`north`/`south`/`east`/`west`/`n`/`s`/`e`/`w`) |
| `undo`                       | Revert the last move or word shift (up to 64 steps)                                                                                       |
| `retry`                      | Restart current room and record a failed attempt marker in `Overlay.Timeline`                                                             |
| `room <1-8>`                 | Jump to room 1–8                                                                                                                          |
| `next`                       | Advance to the next room (wraps 8 → 1)                                                                                                    |
| `reset`                      | Reset the entire run back to Room 1                                                                                                       |
| `rules`                      | Inspect every scanned rule occurrence with `(x, y)` origin and axis                                                                       |
| `trace`                      | Inspect the multi-attempt replay overlay summary and retry/failure markers                                                                |
| `graph`                      | Print `id.axiom-blocks/v1:...` graph triples                                                                                              |
| `legend`                     | Display arena glyphs and word token legend                                                                                                |
| `help`                       | Show controls reference                                                                                                                   |
| `board` / `play` / `back`    | Return to the main board view                                                                                                             |
| `records` _(stdio)_          | Toggle JSON `records` export view                                                                                                         |

## Tile Legend

### Arena Objects

| Glyph | Noun   | Engine Enum                                     |
| ----- | ------ | ----------------------------------------------- |
| `@`   | `HERO` | `WordRules.Noun.Avatar`                         |
| `O`   | `ROCK` | `WordRules.Noun.Crate`                          |
| `F`   | `FLAG` | `WordRules.Noun.Gate`                           |
| `#`   | `WALL` | `WordRules.Noun.Wall`                           |
| `*`   | Win    | Distinct `YOU` and `WIN` objects sharing a cell |
| `.`   | Floor  | Empty cell                                      |

### Word Tokens

| Token                          | Role                                                 | Engine Enum                     |
| ------------------------------ | ---------------------------------------------------- | ------------------------------- |
| `HERO`, `ROCK`, `FLAG`, `WALL` | Subject noun                                         | `WordRules.Token.Subject(_)`    |
| `IS`                           | Linking operator                                     | `WordRules.Token.Is`            |
| `YOU`                          | Controlled by movement commands                      | `WordRules.Property.Controlled` |
| `PUSH`                         | Pushable in single-object chains                     | `WordRules.Property.Pushable`   |
| `STOP`                         | Solid; blocks movement (even `PUSH`)                 | `WordRules.Property.Solid`      |
| `WIN`                          | Goal; win when a distinct `YOU` object shares a cell | `WordRules.Property.Goal`       |
| `.`                            | Blank tile (valid `shift` destination)               | `WordRules.Token.Blank`         |

## The 8 Puzzle Rooms

| #   | Name            | Par | Key Mechanic                                                                  |
| --- | --------------- | --- | ----------------------------------------------------------------------------- |
| 1   | First Axiom     | 5   | Form `FLAG IS WIN`, push a `ROCK`, reach `FLAG`                               |
| 2   | Open Sesame     | 5   | Break `WALL IS STOP` to walk through `#`                                      |
| 3   | Golden Swap     | 4   | Swap `FLAG IS WIN` → `ROCK IS WIN` to bypass a sealed flag                    |
| 4   | Become the Rock | 4   | Swap `HERO IS YOU` → `ROCK IS YOU` to act from outside the prison             |
| 5   | Mirror Self     | 5   | Intersect `ROCK IS YOU` (down) and `ROCK IS WIN` (across); pin one `O` on `#` |
| 6   | Living Wall     | 6   | Form `WALL IS YOU` and break `ROCK IS STOP`                                   |
| 7   | Chain Reaction  | 6   | Form `FLAG IS WIN`, break `WALL IS STOP`, push a 2-`O` chain through `#`      |
| 8   | Grand Axiom     | 7   | Form `FLAG IS YOU` + `ROCK IS WIN`, break `WALL IS STOP`, unite `F` with `O`  |

Scoring: **100 points** per cleared room + **50 points** par bonus (maximum **1200 points**).

## Rule-Mutation Tips

- Rules are scanned **left-to-right** and **top-to-bottom** only — never backward, diagonally, or wrapping across edges.
- Only positive traits exist. Breaking a rule removes its trait immediately on the same turn.
- `STOP` overrides `PUSH`. If a rock blocks a hallway, break `ROCK IS STOP` or `WALL IS STOP`.
- A single object with both `YOU` and `WIN` **cannot** trigger a win alone (`Arena.won` requires two distinct objects sharing a cell — used directly in Room 5!).
- Overlapping a `WIN` object _before_ forming `NOUN IS WIN` wins the instant you shift the rule into place.
- Moving word tiles (`shift`) is independent from moving arena objects (`WASD`).

## Export Schemas

### `records` JSON (`app_result`, `graph_records`, `replay_trace`)

```json
{
  "app_id": "axiom-blocks",
  "seed": 42,
  "room": 1,
  "room_name": "First Axiom",
  "phase": "cleared",
  "moves": 5,
  "total_moves": 5,
  "par": 5,
  "score": 150,
  "cleared_rooms": [1],
  "active_rules": [
    "HERO IS YOU",
    "ROCK IS PUSH",
    "WALL IS STOP",
    "FLAG IS WIN"
  ],
  "rule_breaks": 0,
  "graph_records": [
    "id.axiom-blocks/v1:room:1:status:cleared",
    "id.axiom-blocks/v1:room:1:cleared:true",
    "id.axiom-blocks/v1:room:1:par_achieved:true",
    "id.axiom-blocks/v1:rule:1:hero_is_you:cell_0_across",
    "id.axiom-blocks/v1:run:cleared_count:1",
    "id.axiom-blocks/v1:run:total_moves:5",
    "id.axiom-blocks/v1:run:rule_breaks:0"
  ],
  "replay_trace": {
    "schema": "id.replay-overlay/v1",
    "maxAttempts": 32,
    "durationTicks": 5,
    "attempts": []
  },
  "app_result": {
    "app_id": "axiom-blocks",
    "result_kind": "completion",
    "players": ["p1"],
    "score": 150,
    "outcome": "cleared",
    "summary": "Axiom Blocks cleared, room 1/8, 1/8 cleared, 150 points"
  }
}
```

### Graph Triples (`id.axiom-blocks/v1:...`)

- `id.axiom-blocks/v1:room:<n>:status:<phase>`
- `id.axiom-blocks/v1:room:<n>:cleared:true`
- `id.axiom-blocks/v1:room:<n>:par_achieved:true`
- `id.axiom-blocks/v1:rule:<room>:<noun>_is_<prop>:cell_<origin>_<across|down>`
- `id.axiom-blocks/v1:run:cleared_count:<n>`
- `id.axiom-blocks/v1:run:total_moves:<n>`
- `id.axiom-blocks/v1:run:rule_breaks:<n>`

### Snapshot Format (`AB1:...`)

Canonical format: `AB1:<seed>:<view>:<history>`

- `<seed>`: canonical unsigned integer `0..999999`
- `<view>`: `b` (board), `r` (rules), `t` (trace), `g` (graph), `h` (help), `l` (legend), `c` (records)
- `<history>`: `;`-separated canonical command tokens (`w`, `a`, `s`, `d`, `sh:<x>:<y>:<n|s|e|w>`, `u`, `rt`, `rm:<1-8>`, `nx`)

`restore` strictly validates the prefix, seed, view code, every history token, and canonical round-trip equality (`snapshot(final) == raw`), falling back to `init(0)` on any malformed input.

## Verified Solutions (All at Par)

1. **First Axiom (5):** `shift 3 4 left`, `d`, `d`, `d`, `d`
2. **Open Sesame (5):** `shift 2 2 down`, `d`, `d`, `d`, `d`
3. **Golden Swap (4):** `shift 0 1 down`, `shift 0 0 down`, `d`, `d`
4. **Become the Rock (4):** `shift 0 1 up`, `shift 0 2 up`, `d`, `d`
5. **Mirror Self (5):** `shift 1 1 left`, `shift 3 0 left`, `d`, `d`, `d`
6. **Living Wall (6):** `shift 3 0 left`, `shift 2 2 down`, `d`, `d`, `d`, `d`
7. **Chain Reaction (6):** `shift 3 4 left`, `shift 2 2 down`, `d`, `d`, `d`, `d`
8. **Grand Axiom (7):** `shift 0 1 up`, `shift 0 2 up`, `shift 3 3 left`, `shift 2 4 right`, `d`, `d`, `d`

## Verification

`game/Game.roc` includes 37 `expect` tests covering all 8 puzzle rooms, rule scanning, undo/retry replay markers, `wants`, `records`, and `AB1:` snapshot/restore validation.

```bash
nix develop ./pkgs/id --command roc test pkgs/id/apps/axiom-blocks/game/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/axiom-blocks/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/axiom-blocks/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/axiom-blocks/stdio/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/axiom-blocks/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/axiom-blocks/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/axiom-blocks/stdio/build.sh
python3 -I pkgs/id/scripts/roc_app_census.py --check --app axiom-blocks
```

## Arcade pass (2026-12-24, lane TE)

`hint`/`h` reveals the hint hidden at room load for -10 points (recorded in history, so
snapshot replay and score agree); the board declares a button row
`[Up] [Down] [Left] [Right] [Hint] [Undo] [Retry] [Next]` for the
default-controls deck, auto text box and Quake terminal, states the goal
with par danger warnings, and grades a full clear S/A/B/C/D.

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`Game.program`, 8-field record at `game/Game.roc:63-73`) targeting the
  Wasm32 8-callback Plaza guest ABI v1 (`plaza_*`, `plaza_abi_version() -> 1`)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md)
  (capability protocol: [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol)).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`Game.program`, `route = "/axiom-blocks"`, `mode = "adapter"`, bundle
  `web/axiom-blocks-web.wasm`) targeting the 8-callback Web Wasm ABI v1
  (`web_*`) specified in [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`Game.stdio_program`, defined at `game/Game.roc:75-90`) targeting the native
  `x64musl` 3-callback stdio host (`roc_init`, `roc_update`, `roc_view`),
  driven by [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capabilities (`wants`)**: `game/Game.roc:1248-1249` unconditionally returns
  `"{}"` (zero live subscriptions or capability requests under
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md));
  note the manifest-vs-code discrepancy in [`app.toml`](app.toml) (`app.toml:22-23`),
  which declares `purity = "pure"` alongside `permissions = ["graph", "graph.read"]`
  even though the guest emits no runtime `graph` requests (37 inline `expect`
  checks in `game/Game.roc`).

## Fleet Schedule & CI References

Automated checks and scheduled runs covering `pkgs/id` components are tracked in the repository's central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (UTC).
- [id-check.yml](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (UTC).

### Manifest (`app.toml`) Audit

Audited line-by-line against [`app.toml`](app.toml), [`game/Game.roc`](game/Game.roc), [`program/main.roc`](program/main.roc), [`web/main.roc`](web/main.roc), [`stdio/main.roc`](stdio/main.roc), and host ABI docs on `2026-12-31T23:00:48Z` (`origin/main` `a28d53ab675c`, producer `Gemini`, capability discrepancy noted below):

| Manifest section             | Declared value (`app.toml`)                                                                                                                                                                                          | Verified source / contract alignment                                                                                                                                                                                                                                        |
| ---------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `[app]`                      | `id = "axiom-blocks"`, `name = "Axiom Blocks"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic", "replay-overlay"]`                                                                    | Matches `records` `"app_id":"axiom-blocks"` (`game/Game.roc:1259,1264`) and directory `pkgs/id/apps/axiom-blocks/`.                                                                                                                                                         |
| `[program]`                  | `kind = "roc-world"`, `source = "program/"`                                                                                                                                                                          | [`program/main.roc`](program/main.roc) (`L10`) binds `Game.program` (`game/Game.roc:73`) to [`roc-world`](../../examples/roc-world/platform.roc); [`program/build.sh`](program/build.sh) delegates to [`build-midway.sh`](../../scripts/build-midway.sh).                   |
| `[interfaces.web]`           | `mode = "adapter"`, `route = "/axiom-blocks"`                                                                                                                                                                        | [`web/main.roc`](web/main.roc) (`L10`) binds `Game.program` to [`roc-web-wasm`](../../examples/roc-web-wasm/platform.roc); [`web/build.sh`](web/build.sh) delegates to [`build-midway.sh`](../../scripts/build-midway.sh).                                                  |
| `[platforms]` (targets)      | 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/axiom-blocks-web.wasm"` | [`stdio/main.roc`](stdio/main.roc) (`L10`) binds `Game.stdio_program` (`game/Game.roc:80`); [`stdio/build.sh`](stdio/build.sh) delegates to [`build-midway.sh`](../../scripts/build-midway.sh). `game/Game.roc` has 37 inline `expect` checks (`L1430-1781`).               |
| `[platforms]` (capabilities) | `purity = "pure"`, `permissions = ["graph", "graph.read"]`                                                                                                                                                           | **Discrepancy:** `wants = \|_m\| "{}"` (`game/Game.roc:1248-1249`) issues zero host `graph` requests (triples are serialized purely in `records`/views); reconcile `permissions` to `[]` or wire `wants` per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md). |
