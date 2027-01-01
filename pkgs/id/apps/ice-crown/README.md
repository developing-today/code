# Ice Crown

Slide across the lake in one of eight directions. Parentheses mark your skater, and brackets show the last open square before the shore, a hole or another skater. A slide continues all the way to that square. Every tile you leave collapses into water (`#`), so you cannot return along the same route.

A trapped player is skipped. When none of the other three can move, the last player to slide wins even if the landing traps everyone. Every tile crossed earns one point and the winner earns another 50.

Easy follows a seeded route. Normal looks for landing squares with plenty of exits. Hard also weighs how many replies it leaves each rival and recognizes a winning slide into a dead end.

The view shows `GOAL:`/`DANGER:` lines, the `Score:` line, and a `Grade:` (S–F) for skater A: A’s margin over the best rival, minus 8 points per Hint/Auto assist, 5 per undo and 10 per restart. A clean crown win grades S/A; leaning on the oracle, undoing, or rehearsing a seed drops it, and a heavy loss is F. The grade is projected during play and final at the finish.

## Controls

The view declares its buttons as a verbatim, state-aware row of lowercase commands (`Buttons: left right play hint auto humans level reset e s se` at the opening — the trailing tokens are the compass slides actually open; `Buttons: cpu undo reset` on a CPU turn; `Buttons: next undo reset` after the finish). Every token in the row works exactly as written from buttons, a text box or a terminal; documented aliases (single keys, compass words) drive the same commands, and input is case-insensitive and ignores brackets/spaces, so `[PLAY]`, `Play` and `play` match (calls with `pid == 0` are ignored). Unknown or out-of-phase commands answer with a loud `ERROR:` notice and change nothing but that notice line. The selected slide is previewed with its tile gain and exits after, a `DANGER:` line when it strands you, and a `CROWN SLIDE:` line when it traps every rival; no preview brackets are shown on CPU turns.

- Before the first move, `Humans`/`u` cycles humans `1`–`4` (humans take A first, then B, C, D) and `Level`/`v` cycles the computer level (`1` Easy, `2` Normal, `3` Hard). Both lock once play starts.
- On a human turn: `left`/`right` (`a`/`d`) choose a slide (with one slide open they are an `ERROR:` — it is forced), `play` (`x`/Enter/Space) slides it, `hint` (`h`/`?`) selects the strongest slide and explains it, `auto` (`b`) plays that slide, and a compass token/word (`e`, `east`, `NW`, `south-west`, …) slides that way at once — a blocked direction replies with the open ones. `hint` and `auto` are oracles, so each press is an assist costing 8 grade points.
- On a computer turn: `cpu` (`c`/`f`/Enter) runs every CPU seat until a human is to play or the match ends, and narrates how many CPU slides happened.
- `undo` (`z`) rewinds to the last human decision (dropping one CPU turn would just replay it identically), including taking back a finish; each undo costs 5 grade points and never erases assists/restarts already charged.
- `reset` restarts the same seed keeping the humans/level setup; resetting mid-match or after a finish counts as a restart (10 grade points, counters kept, so rehearsing a seed cannot farm a clean grade), while resetting before the first slide is free but still preserves counters. After a finish, `next` starts a rematch on the next seed with counters reset: the level steps up toward Hard after a human win and eases down toward Easy after a CPU win.
- `records` (`roc-stdio` wrapper only, `stdio/main.roc`) displays `Game.program.records` JSON instead of the board view.

## Records, Wants, and Snapshots

- **`wants`**: Returns `{"v":1,"subscribe":[],"requests":[]}` (pure; no host clock or capability requests).
- **`records`**: Emits JSON with `p1`, `p2`, `p3`, `p4`, `score` (P1 score), `grade` (`"S"`–`"F"`), `assists`, `undos`, `restarts`, `turns`, `humans`, `difficulty` (`1..3`), `seat` (`1..4`), `cpu` (`true`/`false`), and `app_result` (`app_id: "ice-crown"`, `result_kind: "match"`, `players: ["p1", "p2", "p3", "p4"]`, `score`, `outcome` in `"in_progress" | "draw" | "p1" | "p2" | "p3" | "p4"`, `summary`).
- **`snapshot` / `restore`**: Encodes `I2<seed:2><humans:2><difficulty:2><cursor:2><restarts:2><undos:2><assists:2><move_idx:2>*` (even length, at most 45 move indices — only 45 empty tiles exist — `seed` `00..=99`, `humans` `01..=04`, `difficulty` `01..=03`, counters `00..=99`). Legacy `I1<seed:2><humans:2><difficulty:2><cursor:2><move_idx:2>*` snapshots still restore with counters at zero. `restore` replays the ordered legal move indices, enforces cursor bounds (`0` on CPU or finished turns), and checks byte-exact canonical equality (forged counters, non-digits and illegal turn indices are rejected); invalid data restarts at `init(0)`. The transient `notice` feedback line is not encoded; restoring a match drops it.

## Manifest & Platforms

Declared in `app.toml`:

- **Identity:** `id = "ice-crown"`, `name = "Ice Crown"`, `version = "0.1.0"`, `primary_genre = "board"`, `genres = ["board", "strategy"]`
- **Program & web adapter:** `[program]` `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/ice-crown"`
- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (`default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/ice-crown-web.wasm"`, `layout` delegates directly to `view`)
- **Purity & wants:** `purity = "pure"`, `permissions = []` (`game/Game.roc:565` declares `wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"`; 14 inline `expect` checks in `game/Game.roc`)
- **Build & test:** `program/build.sh`, `web/build.sh`, and `stdio/build.sh` delegate to `pkgs/id/scripts/build-midway.sh` (and `stdio/main.roc` binds `Inspect.stdio(Game.program)` via `../../../packages/id-midway-kit/package.roc`). From the repository root:

```sh
nix develop ./pkgs/id --command roc check pkgs/id/apps/ice-crown/game/Game.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/ice-crown/game/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/ice-crown/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/ice-crown/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/ice-crown/stdio/main.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/ice-crown/game/main.roc
nix develop ./pkgs/id --command python3 -I pkgs/id/scripts/roc_app_census.py --check --app ice-crown
nix develop ./pkgs/id --command bash pkgs/id/apps/ice-crown/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/ice-crown/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/ice-crown/stdio/build.sh
```

## Manifest (`app.toml`)

Line-by-line audit of [`app.toml`](app.toml) against [`game/Game.roc`](game/Game.roc), platform entrypoints, and [`../../scripts/build-midway.sh`](../../scripts/build-midway.sh):

| Field                                       | Declared value                                                                                                                 | Verified source                                                                                                                                                   |
| ------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `[app].id` / `name` / `version`             | `ice-crown` / `Ice Crown` / `0.1.0`                                                                                            | `app.toml:2-4`, [`game/Game.roc`](game/Game.roc)                                                                                                                  |
| `[app].description`                         | Slide across the ice in one of eight directions. The tile you leave falls away. Trap your rivals to be the last skater moving. | `app.toml:5`                                                                                                                                                      |
| `[app].primary_genre` / `genres`            | `board` / `["board", "strategy"]`                                                                                              | `app.toml:6-7`                                                                                                                                                    |
| `[program].kind` / `source`                 | `roc-world` / `program/`                                                                                                       | `app.toml:10-11`, [`program/main.roc`](program/main.roc), [`program/build.sh`](program/build.sh) -> `build-midway.sh` (`ice-crown.wasm`)                          |
| `[interfaces.web].mode` / `route`           | `adapter` / `/ice-crown`                                                                                                       | `app.toml:14-15`, [`web/main.roc`](web/main.roc)                                                                                                                  |
| `[platforms].supported`                     | `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`                      | `app.toml:18` (8 platforms)                                                                                                                                       |
| `[platforms].default_surface` / `line_mode` | `text` / `true`                                                                                                                | `app.toml:19-20`, [`stdio/main.roc`](stdio/main.roc) (`Inspect.stdio(Game.program)`), [`stdio/build.sh`](stdio/build.sh) -> `build-midway.sh` (`ice-crown-stdio`) |
| `[platforms].wasm_bundle`                   | `web/ice-crown-web.wasm`                                                                                                       | `app.toml:21`, [`web/build.sh`](web/build.sh) -> `build-midway.sh` (`ice-crown-web.wasm`)                                                                         |
| `[platforms].purity` / `permissions`        | `pure` / `[]`                                                                                                                  | `app.toml:22-23`, `wants =                                                                                                                                        | _m  | "{\"v\":1,\"subscribe\":[],\"requests\":[]}"`at`game/Game.roc:564-565`(empty v1 envelope;`14`inline`expect` checks) |

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`Game.program`, `game/Game.roc:21-31`) targeting the Wasm32 8-callback Plaza ABI v1
  (16 `plaza_*` exports + `memory`, `plaza_abi_version() -> 1`, plus paired profile getters
  `plaza_compiler_dialect_version() -> 1` for `roc-v1` and
  `plaza_state_codec_version() -> 1` for `utf8-text-v1`) specified in
  [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md)
  ([`#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol)).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`Game.program`, `game/Game.roc:21-31`) targeting the Web Wasm ABI v1
  (14 `web_*` exports + `memory`, `web_abi_version() -> 1`, 12 required + 2 optional
  diagnostic exports) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`Inspect.stdio(Game.program)` via [`id-midway-kit`](../../packages/id-midway-kit/package.roc)) targeting the native `x64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Wants & capability parity**: `game/Game.roc:564-565` returns
  `wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"` (zero runtime host
  subscriptions or capability requests per
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)
  and [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol)),
  matching [`app.toml`](app.toml) (`app.toml:22-23`, `purity = "pure"`, `permissions = []`; `Game.program` at
  `game/Game.roc:21-31`, 14 inline `expect` checks).

## Fleet Schedule & CI References

Automated checks and scheduled runs covering `pkgs/id` components are tracked in the repository's central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (UTC) + `workflow_dispatch`.
- [id-check.yml](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (UTC) + `workflow_dispatch`.
- [Patch-Series Exchange Contract](../../../../doc/living/patch-series-exchange.md) — flat `r3` exchange contract for manifest drift series.
