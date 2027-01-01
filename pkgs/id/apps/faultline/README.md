# Faultline

A five-stage tectonic grid puzzle-strategy game on a 13 × 9 mine map. Reach all three trapped miners (`M`) and guide them back to the lift (`H`), starting at `@`. Read the aftershock forecast before committing a move, and place structural braces (`B`) to halt cascading chain collapses through fractured veins (`%`).

## Controls

| Input                 | Effect                                                                                                                           |
| --------------------- | -------------------------------------------------------------------------------------------------------------------------------- |
| `w` `a` `s` `d`       | Move or dig north, west, south, east                                                                                             |
| `x`                   | Wait one turn (advances faults and aftershock countdown)                                                                         |
| `b`                   | Place a brace/strut (`B`) at your current tile (costs 1 brace, 0 air, does not advance turn)                                     |
| `u`                   | Undo the last brace placed (refunds 1 brace until locked in by an aftershock)                                                    |
| `n` / `next`          | Advance after a rescue; retry the stage after a loss; after stage 5, start a new cycle with faults shifted                       |
| `hint` / `h` / `help` | Reveal brace/objective advice (which hub to brace, or nearest miner heading); costs 25 score each and forfeits Gold              |
| `1` – `5`             | Jump to a campaign stage up to one past the highest cleared stage (locked stages are ignored; keeps seed shift and cleared mask) |
| `reset` / `retry`     | Restart the current stage (keeps seed shift and cleared mask)                                                                    |
| `records`             | (`roc-stdio` wrapper only) Render the `Game.program.records` JSON instead of the board view                                      |

## Campaign Stages

| Stage | Name          | Air | Braces (Par) | Quake Period | Fault Lanes       | Base Mag |
| ----- | ------------- | --- | ------------ | ------------ | ----------------- | -------- |
| 1     | Shallow Drift | 74  | 3 (1)        | 6 turns      | 2 (speed 1)       | 2        |
| 2     | Twin Shear    | 82  | 4 (1)        | 5 turns      | 3 (speed 1)       | 2        |
| 3     | Shatter Basin | 88  | 5 (2)        | 4 turns      | 3 (up to speed 2) | 3        |
| 4     | Basalt Chasm  | 94  | 5 (2)        | 4 turns      | 4 (up to speed 2) | 3        |
| 5     | Core Rupture  | 98  | 6 (3)        | 3 turns      | 4 (up to speed 2) | 3        |

Each seed shifts fault starting positions and quake schedules deterministically (`shift = seed % 13`). Stage 1 preserves the classic perimeter layout and 40-turn evacuation path.

## Mechanics

- **Moving fault lanes**: Avoid both each boulder (`O`) and its next position (`+`). Solid basalt seams (`#`) and map edges block movement without spending a turn.
- **Aftershock forecast**: The header and status line always preview the next quake countdown (`Q:<n>`), vector (`N^`, `E>`, `Sv`, `W<`), epicenter (`cXrY`), and magnitude. When `Q:1` (`QUAKE NEXT`), the board previews the epicenter (`*`), unbraced collapse wave (`~`), and braced tiles that will stop the wave (`=`).
- **Chain collapses & bracing**: When a quake fires, the shockwave travels along its vector and branches across orthogonally adjacent fracture veins (`%`), turning unbraced cells into cave-in rubble (`R`, costing 3 air to re-dig). Caught on a collapsing tile? You lose 6 air (fatal if air ≤ 6) and 10 extra structural integrity. Placing a brace (`B`) halts propagation through that tile and blocks downstream collapse. Braces tested by an aftershock lock in and can no longer be undone with `u`.
- **Air economy**: Solid ground (`:`), miners, and air tanks cost 2 air to excavate; open tunnels (`.`) and waiting cost 1; rubble (`R`) costs 3. Air tanks (`T`) restore 12 air once. Reaching `H` with all 3 miners on your last breath counts.
- **Goal, danger, and feedback lines**: The view always shows a goal/score/medal-pace line (`crew n/3 -> H`, current score, Gold/Silver/Bronze pace with hub-brace/blocked/used counts), a `DANGER:` line when a quake is imminent (naming the unbraced hub, or confirming a brace will block), the player stands in the collapse/fault path, integrity ≤ 30%, or air ≤ 12, and a feedback line explaining why an action would fail right now (e.g. bracing the lift, no braces left) plus the valid command set — unknown commands are ignored. A declared button row (`[w] [a] [s] [d] [x] [b] [u] [hint] [next] [reset]` in play, `[next] [reset] [1] [2] [3] [4] [5]` after a stage ends) lets the host controls deck build buttons; the text box / terminal send the same commands, and word/uppercase aliases (`north`, `wait`, `brace`, `undo`, `W`, …) normalize to the canonical command.
- **Hints**: `hint` reveals which quake hub to brace (or the nearest miner's heading / return-to-lift advice). Each hint costs 25 score and forfeits Gold (Silver/Bronze remain available); hints are recorded in the replay path, so snapshots reproduce them exactly.
- **Structural integrity & medals**: Integrity starts at `100%` and drops `5%` per newly collapsed cell (`+10%` per cave-in hit on the player); at `0%` the mine crushes you (`crushed`), unless that same move completes the rescue. Rescued stages earn:
  - **Gold**: `braces_used ≤ par_braces`, all par braces placed on quake hubs, `blocked_waves ≥ par_braces`, `0` cave-ins, and no hints taken (first-cycle waves fire before any brace can reach them, so integrity loss is unavoidable and no longer gates Gold)
  - **Silver**: `braces_used ≤ par_braces + 1` and (at least one hub brace or `integrity ≥ 60%`)
  - **Bronze**: any other valid rescue
- **Scoring**: `100 × saved + 25 × blocked_waves + rescue_bonus (100 + air + integrity) + medal_bonus (Gold 150 / Silver 75 / Bronze 25) − 25 × hints` (floored at 0).

## Symbol Legend

| Symbol    | Meaning                                            |
| --------- | -------------------------------------------------- |
| `@` / `!` | Player / player crushed                            |
| `H`       | Lift (start and extraction point)                  |
| `O` / `+` | Active fault boulder / next boulder position       |
| `*`       | Imminent aftershock epicenter (`Q:1`)              |
| `~` / `=` | Imminent unbraced quake path / braced intercept    |
| `#`       | Solid basalt seam (impassable)                     |
| `B`       | Placed structural brace / strut                    |
| `R`       | Collapsed rubble (3 air to clear)                  |
| `%`       | Fractured stress vein (propagates chain collapses) |
| `M`       | Trapped miner                                      |
| `T`       | Air tank (+12 air once)                            |
| `.` / `:` | Open tunnel (1 air) / solid ground (2 air)         |

## Records, Wants, and Snapshots

- **`wants`**: Returns `"{}"` unconditionally (`game/Game.roc:983-984`; pure, zero host clock or capability requests per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)).
- **`records`**: Emits JSON with `air`, `saved`, `turns`, `stage`, `stages_cleared`, `braces`, `braces_used`, `par_braces`, `integrity`, `blocked`, `collapses`, `hints`, `medal` (`"Gold" | "Silver" | "Bronze" | "none"`), `quake_in`, `quake_vec` (`"<dir>@c<col>r<row>"`), and `app_result` (`app_id: "faultline"`, `result_kind: "completion"`, `players: ["guide"]`, `outcome` in `"in_progress" | "rescued" | "crushed" | "out_of_air"`, `score`, `summary`).
- **Snapshots** (`max_path_bytes = 180`, path bytes limited to `w`, `a`, `s`, `d`, `x`, `b`, `u`, plus `h` for a paid hint; legacy saves without `h` restore exactly as before):
  - `F1<shift:2><path>` (`4..=184` bytes, `shift` `00..=12`): classic Stage 1 replay snapshot (used when `stage == 1` and `cleared == 0`).
  - `F2<stage:1><shift:2><cleared:2><path>` (`7..=187` bytes, `stage` `1..=5`, `shift` `00..=12`, `cleared` bitmask `00..=31`): full multi-stage campaign replay snapshot.

Unknown commands, invalid digits, out-of-range stage/shift/cleared values, and post-game tails are rejected cleanly back to `init(0)`.

## Platforms, Build, and Verification

Declared in [`app.toml`](app.toml):

- **App ID / Name / Genres**: `faultline` (`name = "Faultline"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`).
- **Program & Web Interface**: `[program] kind = "roc-world"` (`source = "program/"`), `[interfaces.web] mode = "adapter"` (`route = "/faultline"`, `wasm_bundle = "web/faultline-web.wasm"`).
- **Platforms**: `["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]` (`default_surface = "text"`, `line_mode = true`, `layout` switches from stacked `view` to a side-by-side status panel at `width >= 76`).
- **Purity & Permissions**: `purity = "pure"`, `permissions = []`.

Build and test commands (from the repository root):

- `nix develop ./pkgs/id --command roc check pkgs/id/apps/faultline/game/Game.roc` — type-checks the core game module.
- `nix develop ./pkgs/id --command roc check pkgs/id/apps/faultline/game/main.roc` — type-checks the pure game package entrypoint.
- `nix develop ./pkgs/id --command roc test pkgs/id/apps/faultline/game/main.roc` — runs the 85 inline `expect` tests in `game/Game.roc` covering classic evacuation, cascade determinism, live brace interception, undo locking, campaign progression, medals, responsive layout, F1/F2 round-trips, declared buttons, goal/danger/feedback lines, paid hints, and next-after-loss/new-cycle progression.
- `nix develop ./pkgs/id --command roc check pkgs/id/apps/faultline/program/main.roc` — type-checks the `roc-world` entrypoint.
- `nix develop ./pkgs/id --command roc check pkgs/id/apps/faultline/web/main.roc` — type-checks the `roc-web-wasm` entrypoint.
- `nix develop ./pkgs/id --command roc check pkgs/id/apps/faultline/stdio/main.roc` — type-checks the `roc-stdio` entrypoint.
- `nix develop ./pkgs/id --command bash pkgs/id/apps/faultline/program/build.sh` — builds the `roc-world` target.
- `nix develop ./pkgs/id --command bash pkgs/id/apps/faultline/web/build.sh` — builds `web/faultline-web.wasm`.
- `nix develop ./pkgs/id --command bash pkgs/id/apps/faultline/stdio/build.sh` — builds the `roc-stdio` binary.
- `python3 -I pkgs/id/scripts/roc_app_census.py --check --app faultline` — validates manifest and platform census metadata.

## Host ABI & Platform Contracts

- **Canonical ABI & capability specs**: [`roc-world/ABI.md`](../../examples/roc-world/ABI.md) (and [`roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol)), [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) (browser WASM host ABI), [`roc-stdio/README.md`](../../examples/roc-stdio/README.md) & [`stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig) (`roc-stdio` line host), and [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md).
- **Platform bindings**:
  - `program/main.roc` — binds `Game.program` (`game/Game.roc:78-88`) to [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc).
  - `web/main.roc` — binds `Game.program` (`game/Game.roc:78-88`) to [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) (`wasm_bundle = "web/faultline-web.wasm"`).
  - `stdio/main.roc:12` — wraps `Game.program` via `Inspect.stdio(Game.program)` from [`../../packages/id-midway-kit/package.roc`](../../packages/id-midway-kit/package.roc) against [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc).
- **Manifest & capability parity (`app.toml` vs `game/Game.roc`)**:
  - `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`, `line_mode = true`.
  - `app.toml:22-23` declares `purity = "pure"`, `permissions = []`.
  - `wants` (`game/Game.roc:983-984`) returns `"{}"` unconditionally (`wants = |_m| "{}"`), matching `purity = "pure"` and `permissions = []` with zero runtime ABI drift.

## Fleet Schedule & CI References

Automated checks and scheduled runs covering `pkgs/id` components are tracked in the repository's central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (UTC).
- [id-check.yml](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (UTC).
- [Patch Series Exchange Contract](../../../../doc/living/patch-series-exchange.md) — flat `r3` Drive patch-series publication and verification protocol.

## Manifest (`app.toml`) Audit

Line-by-line parity check against `pkgs/id/apps/faultline/app.toml`, `game/Game.roc` (1223 lines, 85 inline `expect` tests), `program/main.roc`, `web/main.roc`, `stdio/main.roc`, and `web/build.sh` (audited at `origin/main` `7de87a496888`):

| Manifest Key                  | Declared Value (`app.toml`)                                                                                           | Verified Source / Contract                                                                    | Status |
| ----------------------------- | --------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------- | ------ |
| `[app].id`                    | `"faultline"`                                                                                                         | `game/Game.roc:994` (`"app_id":"faultline"` in `records`)                                     | Match  |
| `[app].name`                  | `"Faultline"`                                                                                                         | `README.md` title and header                                                                  | Match  |
| `[app].version`               | `"0.1.0"`                                                                                                             | Initial release manifest version                                                              | Match  |
| `[app].primary_genre`         | `"puzzle"`                                                                                                            | Five-stage tectonic grid puzzle-strategy game                                                 | Match  |
| `[app].genres`                | `["puzzle", "logic"]`                                                                                                 | Deterministic grid puzzle and brace-planning mechanics                                        | Match  |
| `[program].kind`              | `"roc-world"`                                                                                                         | `program/main.roc:10` binds `Game.program` (`game/Game.roc:78-88`)                            | Match  |
| `[program].source`            | `"program/"`                                                                                                          | `program/main.roc` and `program/build.sh` present                                             | Match  |
| `[interfaces.web].mode`       | `"adapter"`                                                                                                           | `web/main.roc:10` binds `Game.program` to `roc-web-wasm`                                      | Match  |
| `[interfaces.web].route`      | `"/faultline"`                                                                                                        | Canonical adapter route matching `app.id`                                                     | Match  |
| `[platforms].supported`       | 8 targets (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) | `program/main.roc:10`, `web/main.roc:10`, `stdio/main.roc:12` (`Inspect.stdio(Game.program)`) | Match  |
| `[platforms].default_surface` | `"text"`                                                                                                              | Text board + responsive layout in `game/Game.roc`                                             | Match  |
| `[platforms].line_mode`       | `true`                                                                                                                | Line-command input protocol (`w`/`a`/`s`/`d`/`x`/`b`/`u`/`hint`/`next`/`reset`)               | Match  |
| `[platforms].wasm_bundle`     | `"web/faultline-web.wasm"`                                                                                            | `web/build.sh:9` invokes `pkgs/id/scripts/build-midway.sh`                                    | Match  |
| `[platforms].purity`          | `"pure"`                                                                                                              | `wants` returns `"{}"` unconditionally (`game/Game.roc:983-984`)                              | Match  |
| `[platforms].permissions`     | `[]`                                                                                                                  | Zero host capabilities or subscriptions requested in `wants`                                  | Match  |
