# Basalt Borough

Lead an expedition through twelve districts and endless seeded caverns. Mine basalt, build stairs, and light beacons on a route to the deep chamber.

## Manifest Summary (`app.toml`)

- **App ID**: `basalt-borough` (`0.3.0`)
- **Genres**: `primary_genre = "roguelike"`, `genres = ["roguelike", "adventure"]`
- **Program (`[program]`)**: `kind = "roc-world"`, `source = "program/"`
- **Web Interface**: `mode = "adapter"`, `route = "/basalt-borough"`
- **Supported Platforms**: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Default Surface**: `text` (`line_mode = true`)
- **Wasm Bundle**: `web/basalt-borough-web.wasm`
- **Purity & Permissions**: `purity = "pure"`, `permissions = []` (`wants = |_model| "{}"` in `game/Game.roc`; 113 inline `expect` checks)

## Layout

- `game/Game.roc` / `game/main.roc`: Pure 12-district (+ endless seeded mode past Stage 12) expedition puzzle core implementing `init`, `update`, `view`, `layout`, `records`, `wants`, `snapshot`, and `restore` (`v3` debt-carrying snapshots with legacy `v1`/`v2` restore support, `id.run/v1`, `RunGraph`, and `SimSnapshot`).
- `program/main.roc` (`program/build.sh`): Thin `roc-world` entry point exporting `Game.program`.
- `stdio/main.roc` (`stdio/build.sh`): Thin `roc-stdio` line-mode entry point.
- `web/main.roc` (`web/build.sh`): Thin `roc-web-wasm` entry point.

## How to play

**Goal:** in each district, light every `*` beacon, build both stairs, stand on
the `E` exit on depth row D2, then press `next` — before the move limit. Clear
all 12 districts to win; after the win, `endless` continues into seeded
districts 13+ (locked until district 12 is cleared; the move limit keeps
tightening at least one move per district, reaching par+4 by district 40),
or `retry` starts a
same-seed practice rematch carrying debt (below). The view always shows a
`GOAL:` line, a `DANGER:` line (moves left before the expedition is lost,
basalt and debt warnings), live score and grade, stars, moves vs par,
basalt, beacons lit, stair status, debt/attempt, a status/next-step line,
and a declared, state-aware button row whose labels are verbatim commands
that do something right now (no dead buttons: `retry` appears only once
there is progress to retry, `help` disappears once help is showing, and
terminal states offer `retry`/`undo`/`endless` plus `help`). At the start
that row is:

```text
Buttons: [right] [build] [stair01] [stair12] [help]
```

- **Score / grade** (live in the view and in `records`): 100 per star + 50 per
  district cleared + 25 per beacon lit + 10 per stair built in the current
  district, minus 25 per debt. District 12's stars bank on the win; a
  perfect debt-free campaign grades `S` (any debt caps the grade at `A`;
  then `B`/`C` by stars), a loss grades `F`.
- **Undo / retry debt:** neither rescue is free. `undo` steps the worker
  back but does not refund the undone move; `retry` of a district you have
  played (or lost, or won) restarts it at debt starting moves (2 per
  attempt, capped at par/2) while easing the move limit by the same amount,
  so finishing stays possible but par/stars cannot be farmed by replaying
  the identical seeded district. Both add 1 debt, mark the run adjusted and
  leaderboard-ineligible, and survive snapshot/restore (`v3` snapshots carry
  debt/attempt/notice; legacy `v1`/`v2` snapshots still restore, with a
  legacy adjusted run carried in as debt 1). Retrying with no progress is a
  loud `ERROR:` with no move spent.
- **Stars / next / lose:** clearing a district at or under par earns 2 stars,
  over par earns 1. At twice par moves without clearing, the expedition is
  **lost** (`LOSE:`; endless districts past 12 tighten the limit further).
  After a loss, `retry` replays the district with stage, banked stars, and
  seed preserved (debt + eased limit, above), or `undo` steps back (debt,
  move not refunded). The status line says `STAGE CLEAR! Press next ...`
  (or `FINAL EXIT!` on district 12, then `WIN!` with score and grade).
  `next`/`descend` only works once the exit is reached with all beacons lit;
  every rejection (locked exit, no seam/beacon here, already built/queued,
  nothing to undo, endless still locked) explains itself, and junk or
  terminal-state input is a loud `ERROR:` notice with zero state change
  (outcome, moves, and worker untouched; `help` works in terminal states
  without clearing the win/loss).
- **Basalt:** building a stair or lighting a beacon costs 1 basalt; mining an
  `M` seam gains 2. At 0 basalt with work remaining the `DANGER:` line warns
  `WARNING: basalt empty - mine an M seam, undo, or retry`.
- **Build shortcut:** `build` queues and builds the next unbuilt stair in one
  press (1 basalt, 1 move). The original two-step `stair01`/`stair12` then
  `step` work orders still work exactly as before.
- **Seed:** district 1 is the fixed tutorial; the seed shapes seams/beacons
  from district 2 on and is preserved across `retry`, snapshots, and endless.

## Commands

- **Core game commands** (`game/Game.roc`): `left`, `right`, `up`, `down`,
  `mine`, `light`, `stair01`, `stair12`, `build`, `step`, `next`/`descend`,
  `retry`, `undo`, `endless`, `help`. Case, aliases, and bracketed button
  labels all canonicalise to the same commands before they reach the tape, so
  the button deck, the text box, and the terminal behave identically:
  `BUILD`, `[Build build]`, and `build` are one command, and JSON action
  kinds canonicalise the same way
  (`{"kind":"Build"}` is `build`). A bracketed label must alias to its
  command (`[Build build]`, `[v down]`); `[junk right]` is refused, not
  decomposed. Aliases: `^`/`v`/`<`/`>`,
  `north`/`south`/`west`/`east`, `w`/`a`/`s`/`d`, `dig`/`harvest`,
  `beacon`/`ignite`, `stair 01`/`stair_01` (likewise `12`), `wait`/`work`,
  `exit`/`finish`, `reset`/`restart`/`rematch`/`again`, `back`, `?`.
  Unbracketed multi-word junk is refused with an `ERROR:` notice instead of
  decomposing into keys. Restore also bounds forgery: claimed
  mines/lights/stairs/position must cost at least that many moves, and
  `descended`/`retry`/`ready` outcomes must match a fresh district, so a
  2-move forged district-12 win is rejected (legacy snapshots preserved).
- **Stdio wrapper commands** (`stdio/main.roc`): `records` / `state`,
  `snapshot`, `quit` (case/bracket-folded). `exit` is the game's `next` and
  `reset` is the game's `retry` on this surface too — neither drops the
  current setup or seed.

## Build and test

From the repository root (remote CI is the supported verification path; `game/Game.roc` contains 113 inline `expect` tests):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/basalt-borough/game/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/basalt-borough/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/basalt-borough/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/basalt-borough/stdio/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/basalt-borough/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/basalt-borough/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/basalt-borough/stdio/build.sh
python3 -I pkgs/id/scripts/roc_app_census.py --check --app basalt-borough
```

## Host ABI & Platform Contracts

- **Canonical ABI specs**: [`roc-world/ABI.md`](../../examples/roc-world/ABI.md) ([capability protocol](../../examples/roc-world/ABI.md#capability-protocol)), [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) (browser WASM host ABI), [`roc-stdio/README.md`](../../examples/roc-stdio/README.md) ([`stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)), and [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md).
- **Platform bindings**:
  - [`program/main.roc`](program/main.roc) — binds `Game.program` ([`game/Game.roc`](game/Game.roc) lines 72–82) to [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc).
  - [`web/main.roc`](web/main.roc) — binds `Game.program` to [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) (`wasm_bundle = "web/basalt-borough-web.wasm"`).
  - [`stdio/main.roc`](stdio/main.roc) — binds a line-oriented `{ init, update, view }` wrapper (`stdio/main.roc:12`) delegating to `Game.program` (using `lib.RocText` from [`../../examples/roc-world/package.roc`](../../examples/roc-world/package.roc)) to [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc).
- **Manifest & capability parity ([`app.toml`](app.toml) vs [`game/Game.roc`](game/Game.roc))**:
  - `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`, `line_mode = true`.
  - `purity = "pure"`, `permissions = []` (`app.toml:22-23`).
  - `wants` (`game/Game.roc:1085-1086`) returns `"{}"` unconditionally (`wants = |_model| "{}"`), matching `purity = "pure"` and `permissions = []` with zero runtime ABI drift.

## Fleet Schedule & CI Governance

- **Fleet schedule registry**: [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and recurring fleet cadences.
- **ID Roc game CI workflow**: [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (UTC) covering Roc game builds and checks.
- **ID CI check workflow**: [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (UTC) covering `pkgs/id` checks.
- **Patch-series exchange contract**: [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md) — flat `r3` handoff rules for producer patch series.

## Manifest Drift Audit

Verified line-by-line against [`app.toml`](app.toml) (`app.toml:1-23`) and Roc sources at commit `1108a4e57a6f`:

- **Identity & routing:** `id = "basalt-borough"`, `name = "Basalt Borough"`, `version = "0.3.0"`, `primary_genre = "roguelike"`, `genres = ["roguelike", "adventure"]`, `[program]` `kind = "roc-world"` / `source = "program/"`, `[interfaces.web]` `mode = "adapter"` / `route = "/basalt-borough"`, `wasm_bundle = "web/basalt-borough-web.wasm"`.
- **Platforms & surface:** `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`, `line_mode = true`.
- **Purity, wants & tests:** `purity = "pure"`, `permissions = []` (`app.toml:22-23`) match `wants = |_model| "{}"` (`game/Game.roc:1085-1086`) with zero host capability requests and `113` inline `expect` assertions (`game/Game.roc:1320-1612`); `program/main.roc:10`, `web/main.roc:10`, and `stdio/main.roc:12` bind `Game.program` (`game/Game.roc:82`) with zero code-level manifest drift.
