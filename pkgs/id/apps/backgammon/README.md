# Roc Backgammon world

A two-player Backgammon world program for `id`, sharing the platform in
`../../examples/roc-world`. X moves its fifteen checkers from point 24 down to
point 1 and bears them off past point 1; O moves the other way, from point 1
up to 24. Each turn starts with a roll of two dice, and each die moves one
checker that many points; doubles give four moves. A checker cannot land on a
point held by two or more of the other side's checkers, and landing on a lone
one hits it to the bar. A side with a checker on the bar has to bring it back
in first (X enters on 25 minus the die, O on the die's point). Once all of a
side's checkers are home (points 1-6 for X, 19-24 for O) it bears off with the
exact die, or with a higher die when no checker sits further from home. When
no move is left the turn passes on its own, and the view notes who could not
move. The first side to bear off all fifteen wins a single game, a gammon if
the other side has borne off none, or a backgammon if that side also still
has a checker on the bar or in the winner's home board.

Two simplifications: there is no doubling cube, and a player is not made to
use both dice when only one of them can be played.

Inputs are `roll`, a move written as `from/to` (`24/18`, `bar/22`, `3/off`),
`cpu`, `hint`, `auto`, `undo`, `next` (or `rematch`), `reset`, and `help`.
Typed commands are case-insensitive and ignore spaces around a move's
slash (`BAR / 22` works); extra words (`reset junk`, `hint junk`,
`auto junk`) are rejected with an `ERROR` notice and zero gameplay
change, as is any unknown command.
`help` lists the commands and the goal in the view. While moving, the
view lists every legal move in that form. `cpu` toggles a solo mode in which
the CPU plays O deterministically, playing its whole turn
inside the update that hands it over, so at rest it is X to move or the game
is over. The CPU has tiers 0-2, shown as `cpu=on tier=N`: tier 1 (the
starting tier) is the greedy play (bear off, hit a blot, make a
point, stack, then advance the furthest checker), tier 0 plays the first
legal move, and tier 2 adds prime-building and blot-safety judgement to
the greedy ranking. In cpu mode an X win escalates the tier (cap 2) and
an O win eases it (floor 0); the tier carries through `next` and
`reset`, so losing on purpose is the only way down and resetting
cannot dodge a harder CPU. `hint` names that same greedy pick for the side to move (or `roll`)
without playing it, and `auto` rolls if needed and plays the side to
move's whole turn with that pick (plus the CPU reply in cpu mode).
Hint and auto share a budget of three per game while moving (asking
for a hint before the roll is free, since it only says `roll`; `auto`
before the roll commits one); a fourth ask is
refused with an `ERROR` notice, and `undo` never refunds a spent
hint/auto. Neither works on a restored cpu-mode O-to-move state, so
the CPU's turn cannot be peeked at or played for it. `undo`
takes back to the start of the current turn -- the checkpoint taken
when the turn was rolled, so re-rolling gives the same dice; against
the CPU it takes back the whole round. Undo is capped at three per
game, so the dice and the CPU reply cannot be peeked at and replayed
forever. A finished game cannot be undone. After a win, `next` starts the next game of the match from a
fresh seed drawn from the generator, keeping the match points (single
1, gammon 2, backgammon 3) and the cpu setting; first to 5 points
wins the match (the view flags `match-winner=`), and `next` after a
match win starts a fresh match with the points cleared. `reset` asks
for confirmation first -- type it twice, any other input cancels --
then starts a fresh match at a fresh seed drawn from the generator
(never a replay of the dice sequence just seen) and clears the points,
keeping the cpu setting, the cpu tier, and the spent hint/auto and
undo debt, so resetting cannot farm back a fresh budget or an easier
CPU. Illegal or mistimed inputs leave the board
untouched and set an `ERROR` notice line saying what was wrong
(`ERROR roll first`,
`ERROR not a legal move here`, `ERROR already rolled`,
`ERROR unknown command`,
`ERROR game over - next for a rematch`, and so on) instead of vanishing
silently; clicking empty board area explains itself the same way,
while pointer presses and drags stay silent.

The view's click button row (row 6) is `[roll] [cpu] [reset] [hint] [undo]
[next]`, and its last line declares the state-aware deck row, e.g.
`Buttons: [roll] [hint] [auto] [cpu] [reset] [help]` before a roll, the legal
moves (then `[hint] [auto]` while the shared budget remains, `[undo]`
while a checkpoint exists and undos remain, `[cpu] [reset] [help]`)
while moving, `Buttons: [cpu] [reset] [help]` on a restored cpu-mode
O-to-move state, and
`Buttons: [next] [rematch] [cpu] [reset] [help]` after a win; every
label works exactly as typed. Below the status it carries a
GOAL/leader line: `GOAL bear off 15, first to 5`, who leads on pip
count with both pip counts (167 each at the start, lower is ahead),
the match score, the winner's grade at a win (S backgammon, A
gammon, B/C/D/E/F for a single win by how much the loser bore off --
fourteen off earns the winner only an F), and a
`DANGER` flag for each side within three checkers of bearing off.
Click-classified primary pointer `release`s work too: on the row-6 buttons,
then on a point (rows 0-1 are points 13-24 and rows 2-3 are points 12-1, four
columns a point) or on `bar` in row 4 to pick a checker that can move, and on
a point or `off` in row 4 to move it there.

It is the starter library's Backgammon witness for seeded randomness under a
full rule set (#21553): the dice come from a xorshift generator seeded by the
host and kept in the state, so a replayed journal or a restored snapshot
rolls exactly the same dice, hits the same blots and bears off the same
checkers on every peer.

Records are published as JSON: the dice left, whose turn it is, the phase,
the legal moves, the bar and borne-off counts, the winner and how it won,
the cpu setting and tier, pip counts, leader, match score, grade, notice code,
hints left, undos left, match winner, the declared button labels, and
an `app_result` block of kind `match`. A snapshot starts with the legacy
fixed-width form: the side to move, the phase, who last could not move, the
dice, both sides' checkers on every point, the bars, the borne-off counts,
the picked checker, then the generator state and the seed, plus a trailing
`1` when cpu is on. Match points, a notice, hints used, or an undo checkpoint append an
additive suffix (cpu digit, `;`, both point totals, the notice digit, `;`,
then the checkpoint snapshot verbatim; checkpoints are themselves
checkpoint-free). When hints were used or the notice needs two digits
the suffix instead carries the notice as two digits and the hint count
before the second `;`, and when undo debt is owed or the cpu tier is
not the starting 1 it instead carries the notice as two digits, the
hint count, the tier and the undo count before the second `;`;
snapshots in both older suffix forms still
restore (with tier 1 and no undo debt). A snapshot with none of those extras is byte-for-byte the
legacy form, and legacy snapshots restore with cpu off, no points, no
notice, no hints or undos used, cpu tier 1 and nothing to undo. One that play could not
leave (not fifteen checkers a side, a point shared by both sides, dice
before a roll, no move left while moving, a winner short of fifteen
off, more than three hints or undos used, a cpu tier above 2, or an undo checkpoint that is not a
canonical snapshot of this same game -- same seed, unfinished, no
notice, no more hints or undos than now, the same cpu tier (or the
pre-win tier at a cpu-mode win), and the same match points, or the
pre-win points at a win) restores a new game.

## Platforms, build, and test

`app.toml` declares `[app]` (`id = "backgammon"`, `name = "Backgammon"`,
`version = "0.1.0"`, `primary_genre = "board"`, `genres = ["board", "strategy"]`),
`[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]`
(`mode = "adapter"`, `route = "/backgammon"`), and `[platforms]`
(`supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`,
`default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/backgammon-web.wasm"`,
`purity = "pure"`, `permissions = []`; `game/Game.roc:984` implements `wants = |_model| "{}"`).
All 93 `expect` tests live in `game/Game.roc`; `program/build.sh` and
`web/build.sh` are standalone Wasm build scripts, while `stdio/build.sh`
delegates to `pkgs/id/scripts/build-midway.sh`.

From the repository root:

```sh
# Unit tests (game/Game.roc via game/main.roc)
nix develop ./pkgs/id --command roc test pkgs/id/apps/backgammon/game/main.roc

# roc-world module (program/backgammon.wasm)
nix develop ./pkgs/id --command bash pkgs/id/apps/backgammon/program/build.sh

# roc-web-wasm bundle (web/backgammon-web.wasm)
nix develop ./pkgs/id --command bash pkgs/id/apps/backgammon/web/build.sh

# roc-stdio binary
nix develop ./pkgs/id --command bash pkgs/id/apps/backgammon/stdio/build.sh
```

CI builds and tests it with the pinned Roc toolchain in the `id roc game`
workflow's board-games job.

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`Game.program`, 8-field record at `game/Game.roc:106-116`) targeting the
  Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1) specified in
  [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`Game.program`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  via `Inspect.stdio_resettable(Game.program)` targeting the native `x64musl` and `arm64musl`
  3-callback stdio platform (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capabilities (`wants`)**: `game/Game.roc:983-984` returns `"{}"` (no live
  subscriptions or requests), matching `purity = "pure"` and `permissions = []`
  in `app.toml:22-23` under the host capability contract in
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md),
  [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol),
  and [`../../examples/roc-web-wasm/ABI.md#capability-protocol`](../../examples/roc-web-wasm/ABI.md#capability-protocol)
  (93 inline `expect` checks in `game/Game.roc`).

## Scheduled CI & Fleet Registry

Recurring CI checks for `pkgs/id` apps are cataloged in the [fleet schedule registry](../../../../doc/fleet-schedule-registry.md):

- [`id roc game`](../../../../.github/workflows/id-roc-game.yml) — daily at `07:17 UTC` (`17 7 * * *`) plus `workflow_dispatch` (per-job timeouts `5`–`180` min).
- [`id`](../../../../.github/workflows/id-check.yml) — daily at `08:41 UTC` (`41 8 * * *`) plus `workflow_dispatch` (per-job timeouts `5`–`60` min).

## `app.toml` Manifest Drift Audit

- **Audit timestamp:** `2026-12-31T07:03:16Z` / `2026-12-31T01:03:16-06:00` (base commit `add19d45c13c16ecfbf74714e78abe1a17db550d`; model: `Gemini` generic runtime name)
- **Manifest fields verified (`tomllib.load`):** `id = "backgammon"`, `name = "Backgammon"`, `version = "0.1.0"`, `primary_genre = "board"`, `genres = ["board", "strategy"]`, `[program]` `kind = "roc-world"` (`source = "program/"`), `[interfaces.web]` `mode = "adapter"`, `route = "/backgammon"`, 8 supported platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/backgammon-web.wasm"`, `purity = "pure"`, `permissions = []`.
- **Source parity (`game/Game.roc`, 1,500 lines; 93 inline `expect` checks at `L1271-1496`):** `program` (`L116`), `wants = |_model| "{}"` (`L983-984`), `records` (`L990-1031`), `snapshot` (`L1054-1080`), `restore` (`L1091-1145`), `web/build.sh` emits `backgammon-web.wasm`, and `program/main.roc`, `web/main.roc`, and `stdio/main.roc` (`Inspect.stdio_resettable`) match declared entrypoints.
- **Discrepancies:** None (0 code-level drift).

### Records JSON Schema & Checkpoint Anchors

Verified against `records : Model -> Str` (`game/Game.roc:990-1031`), `snapshot : Model -> Str` (`game/Game.roc:1054-1080`), and `restore : Str -> Model` (`game/Game.roc:1091-1145`) in [`game/Game.roc`](game/Game.roc):

| JSON path                | Type       | Description / Source                                                          |
| ------------------------ | ---------- | ----------------------------------------------------------------------------- |
| `dice`                   | `number[]` | Remaining die values to play this turn (`model.dice`).                        |
| `turn`                   | `string`   | Active side (`"X"` or `"O"`, `model.turn`).                                   |
| `phase`                  | `string`   | Turn phase (`"roll"`, `"move"`, or `"over"`, `model.phase`).                  |
| `moves`                  | `string[]` | Legal moves formatted as `from/to` (`legal(model)`).                          |
| `bar`                    | `object`   | Checkers on the bar: `{ "X": number, "O": number }`.                          |
| `off`                    | `object`   | Checkers borne off: `{ "X": number, "O": number }`.                           |
| `winner`                 | `string`   | `"X"`, `"O"`, or `""` while game is active.                                   |
| `cpu`                    | `string`   | `"on"` or `"off"` (`model.cpu`).                                              |
| `win_kind`               | `string`   | `"single"`, `"gammon"`, `"backgammon"`, or `""` (`win_kind(model)`).          |
| `pip`                    | `object`   | Pip counts: `{ "X": number, "O": number }` (`pip(model, side)`).              |
| `leader`                 | `string`   | Current pip leader (`leader(model)`).                                         |
| `score`                  | `object`   | Match points: `{ "X": number, "O": number }` (`x_points`/`o_points`).         |
| `grade`                  | `string`   | Winner's grade (`S`–`F`, `grade(model)`).                                     |
| `notice`                 | `number`   | Numeric notice code (`model.notice`).                                         |
| `hints_left`             | `number`   | Remaining hint/auto budget (`3 - model.hints`).                               |
| `cpu_tier`               | `number`   | Current CPU strength tier (`0..2`, `model.cpu_tier`).                         |
| `undos_left`             | `number`   | Remaining undo budget (`3 - model.undos`).                                    |
| `match_winner`           | `string`   | `"X"`, `"O"`, or `""` (`match_winner(model)`).                                |
| `buttons`                | `string[]` | State-aware declared button deck labels (`buttons(model)`).                   |
| `app_result.app_id`      | `string`   | Constant `"backgammon"` (`game/Game.roc:1023`).                               |
| `app_result.result_kind` | `string`   | Constant `"match"` (`game/Game.roc:1024`).                                    |
| `app_result.players`     | `string[]` | Constant `["X", "O"]` (`game/Game.roc:1025`).                                 |
| `app_result.outcome`     | `string`   | `"X"`, `"O"`, or `"in_progress"`.                                             |
| `app_result.summary`     | `string`   | `"<winner> wins (<win_kind>)"` or `"In progress (off X <x_off>, O <o_off>)"`. |

- **Checkpoints (`utf8-text-v1`)**: `snapshot` (`game/Game.roc:1054-1080`) emits the legacy fixed-width base plus optional additive `;`-delimited match/notice/hint/tier/undo/checkpoint suffix; `restore` (`game/Game.roc:1091-1145`) validates board invariants and accepts both legacy and extended suffixes.
