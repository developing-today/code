# Rune Caverns

A solo, turn-based dungeon crawl with two procedural floors. Find a key
on each floor, then use the stairs to descend or escape before your
lantern burns out. Escape quickly or take a detour for more treasure.

| Control                           | Action                                                                                                                                                                                                                                                                                 |
| --------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| V / level / mode                  | Choose Easy, Normal or Hard before taking a turn. The word `level` is locked (with a warning) once the run starts; it never moves you                                                                                                                                                  |
| WASD, arrows, words               | Walk, pick up an item or strike a neighboring foe. `< ^ v >`, bracketed `[<] [^] [v] [>]`, `left/up/down/right`, `west/north/south/east` and verb phrases (`go left`, `move east`) all work. `[v]` is always down; bare `v` is down once the first turn is taken. Case does not matter |
| X / Wait                          | Wait for enemies to approach                                                                                                                                                                                                                                                           |
| Z / Tonic                         | Drink a tonic and recover up to six HP (`drink tonic` works too)                                                                                                                                                                                                                       |
| F / Frost                         | Spend a frost rune to stop enemies for the next five turns                                                                                                                                                                                                                             |
| hint / ? / h                      | Toggle a contextual hint (goal, low HP, nearby foes, lantern)                                                                                                                                                                                                                          |
| next / rematch / again / new game | After a win, open a new cave one difficulty harder (on Hard, Heat +1 up to the unlocked cap). After a loss, open a new cave one difficulty **easier** (on Easy, Heat -1). History/unlocks kept; next seed mixes in the finished run's turns. Mid-run it refuses with `ERROR:`          |
| retry / replay                    | Fresh run, same seed/difficulty/Heat, keeping history and unlocks. Abandoning a live run records a failed attempt (no shards), so it cannot dodge a loss                                                                                                                               |
| reset                             | Same as retry: restart preserving seed, difficulty, Heat, ledger and profile; abandoning a live run is recorded                                                                                                                                                                        |

The view ends with a state-aware button row, e.g.
`Buttons: [right] [wait] [frost] [level] [hint] [history]` at the start
and `Buttons: [next] [retry] [reset] [hint] [history]` after a finish.
Every label is a command exactly as typed — the host default-controls
deck, text box and Quake terminal all drive the same words (brackets
optional) — and only commands that work right now are offered: no
blocked directions, no `[tonic]` at full HP, no `[next]` mid-run, no
`[level]` after the first turn. The view also shows `GOAL:`, `DANGER:`
(adjacent/stirring foes, low HP, locked stairs, frozen foes, lantern)
and `SCORE ... GRADE ...` lines (S >=550, A >=450, B >=350, C >=250,
D >=120, else F; the live grade is "so far"). The win/loss notice
quotes the final score and grade. Arrow/word/button input is
canonicalised to the WASD/X/Z/F tape keys before recording, so
snapshots and replay are identical however a move was entered. Foe
posts rotate with the seed.

The hero **@** can cross water **~** for one HP. Walls **#** block
movement. Collect gold **$**, tonics **!**, frost runes **\*** and the
floor key **k**. The stairs **>** stay shut until you have the key. The
inventory carries over between floors except for the spent key. Strikes
leave you where you stand. Gremlins **g** take one strike and inflict one
damage. Ogres **O** take two strikes, inflict two damage and avoid water.

Easy gives 15 HP and foes chase within two steps every other turn. Normal
gives 12 HP and foes act within three steps every turn. Hard gives 9 HP
and foes pursue within six steps. The lantern lasts 120 turns total,
minus 3 per Heat level (Heat also widens foe vision by 1 per 5).
Blocked moves, locked stairs, unavailable items, mistimed meta
commands and unknown junk all refuse loudly with an `ERROR:` notice,
cost no turn, never enter the recorded path, and change no gameplay
state; only host ticks and empty input stay silent. Snapshots are
legacy `R1` plus an additive `!NNN` Heat suffix when Heat > 0 (heat-0
snapshots are byte-identical to legacy; legacy snapshots restore
unchanged). Unlocks are not encoded, since appendable unlock bits
would be forgeable.

Gold is worth 25 points. A gremlin earns 15, an ogre 30, and reaching
the second floor earns 100. Escape adds 200 plus three per remaining HP
and one per unused lantern turn. Each snapshot preserves the initial
seed, level and accepted input sequence so the guest can reproduce the
score, terrain, inventory and surviving enemies.

## Run history, death ghosts, progression, and ID-graph export

Integrates `pkgs/id/packages/id-roguelike` (`RunHistory`, `Progression`)
and `pkgs/id/packages/id-graph` (`Graph`) with `["graph.get", "graph.query"]`
permissions in `app.toml`.

| Command                            | Action                                                                                                                                                                                                                                                             |
| ---------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `retry`                            | Start a fresh run on the same seed at the same difficulty while keeping ledger history, ghosts, shards, and unlocks                                                                                                                                                |
| `next`                             | After a win: new seed one difficulty harder (Hard: Heat +1 to cap). After a loss: one difficulty easier (Easy: Heat -1). Ledger, ghosts, shards, unlocks kept                                                                                                      |
| `history`                          | Toggle the run history, death ghosts, meta-currency, heat, and unlocks panel                                                                                                                                                                                       |
| `graph`                            | Toggle ID-graph JSONL / operation export for attempts, floor ghosts, and profile                                                                                                                                                                                   |
| `heat <0-20>`                      | Select an unlocked heat level before taking a turn (lantern -3/level, foe vision +1 per 5); locked/mid-run attempts refuse with `ERROR:`                                                                                                                           |
| `unlock <class\|relic\|perk> <id>` | Spend shards before the first turn or after a finish (mid-run refuses). All mechanical: `iron-tonic` +1 starting tonic, `gold-compass` gold worth 30, `frost-sigil` +1 starting rune, `lantern-oil` +20 lantern, `spelunker` water costs no HP, `warden` +3 max HP |

`reset` and `retry` both restart preserving seed, difficulty, Heat,
ledger and profile; abandoning a live run records a failed attempt
without shard pay.

### Snapshot & `records` Schemas

`snapshot` encodes `R1` + 7-digit offset seed (`1000000 + seed`) +
1-digit `difficulty` (`1`–`3`) + canonical `path`, plus an optional
`!<100 + heat>` suffix (`101`–`120`) when `heat > 0`. `restore` accepts
10–134 UTF-8 bytes and replays the path, accepting only an exact
re-encode (`snapshot(replay) == input`) and falling back to `init(0)`
otherwise; legacy heat-0 `R1` snapshots restore unchanged.

`records` emits a single JSON object containing base fields `humans` (`1`),
`seat` (`1`), `cpu` (`false`), `difficulty`, `p1`, `score`, `grade`,
`depth`, `turns`, `hp`, `gold`, and `app_result` (`app_id: "rune-caverns"`,
`result_kind: "completion"`, `players: ["p1"]`, `score`, `outcome`,
`summary`), plus:

- `run_history`: `id.roguelike.ledger/v1` JSON ledger of all attempts.
- `run_stats`: `id.roguelike.stats/v1` aggregate stats (wins, losses, streaks, nemesis).
- `ghosts`: `id.roguelike.ghost/v1` markers for failed runs on the current floor.
- `progression`: `id.roguelike.profile/v1` shards, unlocks, and `max_ascension`.
- `heat`: `id.roguelike.heat/v1` active difficulty modifiers.
- `graph_records`: `{"operations":[...]}` proposal produced by `Graph.plan`.

## Platforms & build

`app.toml` declares `id = "rune-caverns"` (`name = "Rune Caverns"`,
`version = "0.1.0"`, `primary_genre = "roguelike"`,
`genres = ["roguelike", "adventure"]`), `[program] kind = "roc-world"`
(`source = "program/"`), `[interfaces.web] mode = "adapter"`
(`route = "/rune-caverns"`), and `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]` with
`default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/rune-caverns-web.wasm"`,
`purity = "pure"`, and `permissions = ["graph.get", "graph.query"]`.
`game/Game.roc:810-811` defines `wants = |_m| "{}"` (graph operations are exported
passively in `records` JSON rather than requested via `wants`) and contains
64 inline `expect` tests (`L883-1250`). All three build scripts (`program/build.sh`,
`web/build.sh`, and `stdio/build.sh`) delegate to
[`../../scripts/build-midway.sh`](../../scripts/build-midway.sh).

```sh
nix develop ./pkgs/id --command roc check pkgs/id/apps/rune-caverns/game/Game.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/rune-caverns/game/main.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/rune-caverns/game/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/rune-caverns/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/rune-caverns/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/rune-caverns/stdio/main.roc
python3 -I pkgs/id/scripts/roc_app_census.py --check --app rune-caverns
nix develop ./pkgs/id --command bash pkgs/id/apps/rune-caverns/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/rune-caverns/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/rune-caverns/stdio/build.sh
```

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`Game.program` at `game/Game.roc:28-38`) targeting the Wasm32 8-callback Plaza ABI v1 (16 `plaza_*` exports plus `memory`, including `plaza_abi_version() -> 1` and paired profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md)
  ([capability protocol](../../examples/roc-world/ABI.md#capability-protocol)).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`Game.program`) targeting the Web Wasm ABI v1 (14 `web_*` exports plus `memory`, with `web_abi_version() -> 1`, 12 required and 2 optional diagnostic exports) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  and [`../../packages/id-midway-kit/package.roc`](../../packages/id-midway-kit/package.roc)
  (`Inspect.stdio(Game.program)`) targeting the native `x64musl` and `arm64musl` 3-callback
  stdio platform (built as `x64musl` by `stdio/build.sh` via `../../scripts/build-midway.sh`) (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Wants & capability parity**: `game/Game.roc:810-811` returns `wants = |_m| "{}"`
  (zero runtime host subscriptions or capability requests per
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)),
  while [`app.toml`](app.toml) (`app.toml:22-23`) declares `purity = "pure"` alongside
  `permissions = ["graph.get", "graph.query"]` (`Game.program` at `game/Game.roc:28-38`,
  64 inline `expect` checks at `L883-1250`; see [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol)).

## Scheduled CI coverage

- [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md) —
  authoritative inventory of scheduled CI workflows and cron cadences (manifest census via
  [`roc_app_census.py`](../../scripts/roc_app_census.py); flat `r3` patch-series handoff follows
  [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md)).
- [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) —
  nightly `pkgs/id` workspace checks (`41 8 * * *` / daily `08:41 UTC` + `workflow_dispatch`).
- [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) —
  nightly Roc game app build and contract checks (`17 7 * * *` / daily `07:17 UTC` + `workflow_dispatch`).

### Manifest (`app.toml`) Audit

Audited line-by-line against [`app.toml`](app.toml), [`game/Game.roc`](game/Game.roc) (1,260 lines, 64 inline `expect` checks at `L883-1250`), [`program/main.roc`](program/main.roc), [`web/main.roc`](web/main.roc), [`stdio/main.roc`](stdio/main.roc), and host ABI docs on `2027-01-02T15:56:28Z` (`2027-01-02T09:56:28-06:00`, `origin/main` `86f6292e02bc`, producer `Gemini (executing runtime exposes only the generic model name Gemini)`, seed `Gemini|2027-01-02T15:56:28Z|2027-01-02T09:56:28-0600`, 1 manifest-vs-`wants` capability discrepancy noted, `compiled_by_producer: false`):

| Manifest section             | Declared value (`app.toml`)                                                                                                                                                                                          | Verified source / contract alignment                                                                                                                                                                                                                                                                 |
| ---------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `[app]`                      | `id = "rune-caverns"`, `name = "Rune Caverns"`, `version = "0.1.0"`, `primary_genre = "roguelike"`, `genres = ["roguelike", "adventure"]`                                                                            | Matches `records` `"app_id":"rune-caverns"` (`game/Game.roc:646,820`) and directory `pkgs/id/apps/rune-caverns/`.                                                                                                                                                                                    |
| `[program]`                  | `kind = "roc-world"`, `source = "program/"`                                                                                                                                                                          | [`program/main.roc`](program/main.roc) (`L10`) binds `Game.program` (`game/Game.roc:28-38`) to [`roc-world`](../../examples/roc-world/platform.roc); [`program/build.sh`](program/build.sh) delegates to [`build-midway.sh`](../../scripts/build-midway.sh).                                         |
| `[interfaces.web]`           | `mode = "adapter"`, `route = "/rune-caverns"`                                                                                                                                                                        | [`web/main.roc`](web/main.roc) (`L10`) binds `Game.program` to [`roc-web-wasm`](../../examples/roc-web-wasm/platform.roc); [`web/build.sh`](web/build.sh) delegates to [`build-midway.sh`](../../scripts/build-midway.sh).                                                                           |
| `[platforms]` (targets)      | 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/rune-caverns-web.wasm"` | [`stdio/main.roc`](stdio/main.roc) (`L12`) binds `Inspect.stdio(Game.program)`; [`stdio/build.sh`](stdio/build.sh) delegates to [`build-midway.sh`](../../scripts/build-midway.sh). `game/Game.roc` has 64 inline `expect` checks (`L883-1250`).                                                     |
| `[platforms]` (capabilities) | `purity = "pure"`, `permissions = ["graph.get", "graph.query"]`                                                                                                                                                      | **Discrepancy flagged:** `wants = \|_m\| "{}"` (`game/Game.roc:810-811`) emits zero host subscriptions or requests, yet `app.toml:22-23` combines `purity = "pure"` with non-empty `permissions = ["graph.get", "graph.query"]` (see [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)). |
