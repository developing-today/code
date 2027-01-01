# Orb Merge

A deterministic Suika-style integer-board physics drop and merge puzzle written in pure Roc, wrapping two shared packages:

- [`pkgs/id/packages/id-orb-merge/`](../../packages/id-orb-merge/package.roc) (`Contact`, `Drop`, `Game`) — integer-board circle radius table (tiers 1–10), canonical contact resolution, vertical landing with wall clipping and support detection, and seeded 3-orb preview queue in an `800 x 900` arena.
- [`pkgs/id/packages/id-replay-overlay/`](../../packages/id-replay-overlay/package.roc) (`Overlay`) — bounded multi-attempt replay timeline with drop/merge/top-out frames, failure markers, and canonical `id.replay-overlay/v1` JSON export.

## Multi-Host Fit

Pure, zero-I/O, escape-free line-mode design supporting all 8 platforms:

`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`

- `program/main.roc` + `program/build.sh` — `roc-world` platform entrypoint (`Game.program`).
- `web/main.roc` + `web/build.sh` — `roc-web-wasm` browser bundle entrypoint (`Game.program`).
- `stdio/main.roc` + `stdio/build.sh` — `roc-stdio` line-oriented native host entrypoint (`Game.stdio_program`, with `"records"` toggle for raw JSON export).
- Zero ANSI escape bytes (`0x1B`) are emitted by any view or `layout`, and all interactive views stay within 78 columns.

## Gameplay & Mechanics

- **Arena & goal line**: `800 x 900` integer board units rendered as a `40 x 15` ASCII playfield. Every view shows a `GOAL` line — e.g. `GOAL Lv1: merge pairs to T4 Amber (best T0); T10 wins. DANGER: y180.` — plus a `DANGER` status line, and switches to the win/lose grade banner (`GRADE S-F`, `[next]`/`[reset]`) when the run ends. The side panel shows the 3-orb next queue, aim coordinate, merge/combo counters, danger indicator, target tier, hint budget/debt, grade, and level/run. It carries no free landing/merge oracle: exact preview is what the capped `scout`/`hint` budget pays for.
- **Tiers (1–10)**: `1` Pebble (r40), `2` Drop (r55), `3` Bead (r72), `4` Amber (r94), `5` Jade (r120), `6` Cobalt (r150), `7` Ruby (r188), `8` Pearl (r235), `9` Solar (r292), `A` Nova (r360).
- **Chain merges, combo & scoring feedback**:
  - Each drop runs `OrbGame.play` for the vertical drop and first contact, then resolves up to 16 subsequent chain contacts via `Contact.resolve` while keeping merged orbs clipped inside the arena.
  - Chain step `k` (1-indexed within a drop) producing tier `T` contributes `T * T * k` base points. Consecutive merging drops increment `combo` (`x1`, `x2`, `x3`, ...); a non-merging drop resets `combo` to `0` (and says so). Drop score gain is `chain_base * combo`; every drop notice reports points gained and the running score. Settling without a merge scores +0.
- **Target tier progression, levels & winning**: Level 1 starts at goal `T4 Amber`. Whenever `best_tier` reaches `target_tier`, awards a `target_tier * 25` bonus, increments `targets_cleared`, and advances `target_tier` up to `T10 Nova`; the final +250 Nova bonus is paid exactly once. Reaching Nova wins (`phase = "won"`): you may keep merging for score, or press `[next]` to archive the run and start the next, harder level on a fresh seed, with the starting goal one tier higher (Lv2 → T5, … Lv7+ → T10). `next` is only earned at run end: mid-run it merely shows the queue (the offered button is `[queue]`). `reset` retries the same seed at the same level. The S–F grade (best tier, goals cleared, net score after hint debt, merges, win bonus, minus hint/attempt penalties; S≥1800, A≥1500, B≥1100, C≥700, D≥350) is shown on the win/lose banners and in the side panel.
- **Danger warnings & losing**:
  - The `DANGER:` status line warns _before_ you lose: `DANGER: warning, stack high…` when the highest orb top reaches `y <= 360`, `DANGER: stack crossed y180 line…` at `y <= 180` (also `in_danger`), and `DANGER: drop here tops out` whenever the currently aimed drop would be blocked — aiming at such a column warns immediately too.
  - A blocked drop (`TopOut` or `Full` from `Drop.land`) ends the run (`phase = "top_out"`) and records a failure marker in the replay overlay; reaching 256 accepted drops ends it as `turn_limit` (a Nova on the last turn still wins). After a loss, `[next]` archives the run and starts a fresh-seed run eased one level (floor Lv1); `[reset]` retries the same seed/level. Neither is a dead end, and attempt count and hint debt survive both.
- **Hint/scout oracle (capped, escalating debt)**: `hint` scouts every column (plus every orb's exact `x`) with the real landing/chain physics and aims at the best drop; `scout` previews the exact landing at the current aim. Both draw on one shared budget of 5 uses per session at escalating debt 10/20/40/80/160 points (deducted from net score/grade, shown in every notice). The budget and debt survive `reset`, `next`, `seed`, loss, and snapshot restore, so they cannot be shed; a 6th oracle is a loud `ERROR` with no state change, and the `[hint]`/`[scout]` buttons disappear once spent.
- **Deterministic seeding**: `init(seed)` and `seed <n>` normalize `seed mod 1_000_000` and produce identical orb sequences, physics, scores, snapshots, and JSON exports. `seed <n>` archives the current run and starts the new seed at the same level, preserving level, attempt count, hint debt, and the replay timeline (and logging the seed change on the snapshot tape), so it cannot shed difficulty or debt; `reset`/`next` preserve them too.

## Controls

Every view ends with a state-aware `Buttons:` row (last view line; clicking the aim/board rows aims at that column) whose labels are verbatim commands the parser accepts as-is — the default-controls deck sends the label unchanged, and the text box/terminal take the same commands, so button play logs and replays identically. Only live commands are offered (no `[next]` mid-run, no aim/drop/hint after a loss, no `[hint]`/`[scout]` once the oracle budget is spent); button-only play can aim, drop, win, lose, and continue:

```
Buttons: [left] [right] [drop] [hint] [scout] [queue] [reset] [help]   (playing)
Buttons: [left] [right] [drop] [hint] [scout] [next] [reset] [help]    (won)
Buttons: [next] [reset] [help] [trace] [records]                       (lost)
Buttons: [back] ...                                                    (inspect/records)
```

Inspect views (`help`/`legend`/`orbs`/`trace`/`records`) show the GOAL/DANGER lines and current notice, so feedback is never hidden; any click off the Buttons row leaves the `records` JSON view.

| Command                             | Effect                                                                                                      |
| ----------------------------------- | ----------------------------------------------------------------------------------------------------------- |
| `left` / `a` / `h`                  | Aim left by 40 board units (1 column)                                                                       |
| `right` / `d` / `l`                 | Aim right by 40 board units (1 column)                                                                      |
| `col <0-20>`                        | Aim directly at column `n` (`x = n * 40`)                                                                   |
| `x <0-800>`                         | Aim directly at exact integer board coordinate `x`                                                          |
| `drop` / `space` / `enter` / `" "`  | Drop the next orb at the current aim position                                                               |
| `drop <0-800>`                      | Aim at `x` and drop immediately                                                                             |
| `hint` / `tip` / `suggest`          | Oracle: aim at the best drop (shared 5-use cap, escalating debt)                                            |
| `scout`                             | Oracle: preview landing here (shared 5-use cap, escalating debt)                                            |
| `next` / `continue` / `again` / `n` | Mid-run: show the 3-orb queue. After a win: harder level, fresh seed. After a loss: eased level, fresh seed |
| `queue` / `preview`                 | Show the 3-orb preview queue only (never starts a run)                                                      |
| `orbs`                              | Toggle exact integer orb list inspector                                                                     |
| `trace` / `replay`                  | Toggle `id-replay-overlay` attempt timeline & failure markers                                               |
| `seed <n>`                          | New seed `n mod 1_000_000`; level/attempts/hint debt/timeline preserved                                     |
| `reset` / `retry` / `restart` / `r` | Archive the current run into the replay overlay and retry the same seed/level                               |
| `records`                           | Toggle raw JSON export (`stdio_program` and `view`)                                                         |
| `help` / `?` / `menu`               | Toggle command reference                                                                                    |
| `legend`                            | Toggle tier radius legend                                                                                   |
| `look` / `back` / `close` / `board` | Return to the board                                                                                         |

Empty, unknown, missing-arg, and extra-arg input is a loud `ERROR:` notice with zero state change (board, tape, debt, and inspect view preserved).

## Export & Save Schemas

### `records` JSON

Emits a single valid JSON object containing:

- `app_id`: `"orb-merge"`
- `seed`, `level`, `attempt`, `turns`, `score`, `net_score`, `hints_used`, `hint_debt`, `grade`, `grade_points`, `best_tier`, `target_tier`, `targets_cleared`, `merges`, `chain_merges`, `combo`, `best_combo`, `orbs`, `in_danger`, `over`, `phase`, `aim_x`, `next` (the `records` view wraps this JSON with notice/GOAL/DANGER/`Buttons: [back]` lines; `records` itself stays pure JSON)
- `replay_overlay`: canonical `id.replay-overlay/v1` timeline JSON from `Overlay.encode_json`
- `app_result`: `{ "app_id": "orb-merge", "result_kind": "score", "players": ["p1"], "score", "outcome", "summary" }`

### Canonical Snapshot / Restore

`snapshot` produces `OM1:<seed>:<count>:<tape>`, where `<seed>` is the tape-origin seed (byte-identical to the old encoding whenever no `next`/`seed` changed the run seed, and it makes tapes containing `next`/`seed` replay to the true state) and `<tape>` is `;`-separated canonical commands (`x <n>` aims, `drop`/`drop <n>`, `hint`, `scout`, `next`, `reset`, `seed <n>`; legacy `left`/`right`/`col <n>` entries are still accepted). Consecutive aims coalesce into one tape entry (hint/scout never coalesce — each charged debt), so aim spam cannot overflow the tape; the cap is 4096 entries, and state-changing commands are refused with an `ERROR` once it is full rather than being played but dropped from the snapshot. `restore` strictly validates the `OM1` prefix, canonical decimal `seed` (`< 1_000_000`) and `count` (`<= 4096`), validates every tape command, and replays them from `init(seed)`, requiring each command to actually log itself on replay (forged drop-after-loss, `next` mid-run, or a 6th oracle is rejected) and the final hints/debt/level/attempt to be reachable values — legacy tapes restore to the same state even though their tape canonicalizes. Any malformed or tampered input falls back cleanly to `init(0)`.

## Manifest (`app.toml`)

- **App**: `id = "orb-merge"`, `name = "Orb Merge"`, `version = "0.1.0"`, `primary_genre = "casual"`, `genres = ["casual", "physics", "merge", "replay-overlay"]`
- **Program**: `kind = "roc-world"`, `source = "program/"`
- **Web Interface**: `mode = "adapter"`, `route = "/orb-merge"`, `wasm_bundle = "web/orb-merge-web.wasm"`
- **Platforms & Capabilities**: `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, `permissions = []` (`game/Game.roc:1175` `wants = |_m| "{}"`; see [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md))

## Verification

`game/Game.roc` carries 57 inline `expect` tests (exercised via `roc test pkgs/id/apps/orb-merge/game/main.roc`). Checked-in build scripts live at `program/build.sh`, `web/build.sh`, and `stdio/build.sh`.

From the repository root using the pinned `pkgs/id` Nix development shell:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/orb-merge/game/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/orb-merge/game/Game.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/orb-merge/game/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/orb-merge/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/orb-merge/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/orb-merge/stdio/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/orb-merge/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/orb-merge/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/orb-merge/stdio/build.sh
python3 -I pkgs/id/scripts/roc_app_census.py --check --app orb-merge
```

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`Game.program`) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`Game.program`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`Game.stdio_program`) targeting the native `x64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capability protocol (`game/Game.roc:1174-1175`)**: `wants = |_m| "{}"` declares
  zero subscriptions or host capability requests under
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)
  and [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol),
  matching `purity = "pure"` and `permissions = []` in [`app.toml`](app.toml) (lines 22–23).

## Fleet Schedule & CI References

Automated checks and scheduled runs covering `pkgs/id` components are tracked in the repository's central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (UTC).
- [id-check.yml](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (UTC).
- [Patch Series Exchange Contract](../../../../doc/living/patch-series-exchange.md) — flat `r3` handoff rules for producer patch series.

## Manifest (`app.toml`) Audit

Audited line-by-line on `2027-01-01T13:15:26Z` / `2027-01-01T07:15:26-06:00` (base `3f95dfa787f61912937943e3be3254c0829a618b`, model `Gemini` generic runtime name, seed `Gemini|2027-01-01T13:15:26Z`):

| Manifest section             | Declared value (`app.toml`)                                                                                                                               | Verified source alignment                                                                                                                                                                                            |
| ---------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `[app]`                      | `id = "orb-merge"`, `name = "Orb Merge"`, `version = "0.1.0"`, `primary_genre = "casual"`, `genres = ["casual", "physics", "merge", "replay-overlay"]`    | Matches `records` `"app_id": "orb-merge"` (`game/Game.roc:1474-1475+`) and directory `pkgs/id/apps/orb-merge/`.                                                                                                      |
| `[program]`                  | `kind = "roc-world"`, `source = "program/"`                                                                                                               | `program/main.roc:10` binds `Game.program` (`game/Game.roc:48-58`); `program/build.sh` delegates to `../../scripts/build-midway.sh`.                                                                                 |
| `[interfaces.web]`           | `mode = "adapter"`, `route = "/orb-merge"`                                                                                                                | `web/main.roc:10` binds `Game.program` with `wasm_bundle = "web/orb-merge-web.wasm"`; `web/build.sh` delegates to `../../scripts/build-midway.sh`.                                                                   |
| `[platforms]` (targets)      | `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`; `default_surface = "text"`; `line_mode = true` | `stdio/main.roc:10` binds `Game.stdio_program` (`game/Game.roc:60-65`); `stdio/build.sh` delegates to `../../scripts/build-midway.sh`. `game/Game.roc` has 2,364 lines and 57 inline `expect` checks (`L1681-2354`). |
| `[platforms]` (capabilities) | `purity = "pure"`, `permissions = []`                                                                                                                     | `wants =                                                                                                                                                                                                             | _m  | "{}"` (`game/Game.roc:1174-1175`) matches zero runtime capability requests. |
