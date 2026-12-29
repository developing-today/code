# Roc Farkle world

A two-player Farkle world program for `id`, sharing the platform in
`../../examples/roc-world`. Farkle is a traditional dice game played with six
dice; the first player to bank 10,000 points wins. On a turn the player rolls,
sets aside at least one scoring combination, then either rolls the dice that
are left or banks the points gathered this turn. A roll with nothing that
scores is a farkle: the turn's points are lost and play passes on. Setting
aside all six dice ("hot dice") lets the next roll use all six again.

Scoring: a single 1 is 100 and a single 5 is 50; three of a kind is the face
times 100 (three 1s are 1,000), and each die past three doubles it; a 1-6
straight or three pairs among six dice is 1,500. Every die set aside has to
score.

The view always shows the goal (first to bank the level's target — 10,000
at level 1), a state-aware `Buttons: [...]` row whose labels work exactly
as typed, a `DANGER:` warning when the opponent is within 2,000 of winning
or a farkle would cost a big turn, and a notice explaining every refused
input (refusals change nothing else). Inputs are case-insensitive and
brackets are optional: `roll`, `bank`, `keep` (the selected dice), `k`
followed by the positions of the dice to set aside (`k15` keeps the first
and fifth dice shown), `t<position>` to toggle a selection, `hint`, and
`reset` (same seed and level). A hint judges only the dice showing and the
public farkle odds — never the next roll — and only three are available per
match. After a win the winner is graded (S/A/B/C/D by margin, docked for
hints spent); `next` starts a harder match with the target raised by 5,000
(up to level 9), while `reset` replays the same level.
Click-classified primary pointer `release`s work too: on a die in row 0 (four
columns per die) to select or deselect it (selected dice show bracketed, with
the selection's score previewed as `keep_score=`), then on `[keep]` in row 1
to set the whole selection aside — so combinations like three of a kind, a
straight, or three pairs are reachable by click, not only by typing `k`. The
typed equivalents are `t<position>` to toggle a die and `confirm` to keep the
selection. `[roll]` and `[bank]` are also in row 1.

It is the starter library's Farkle witness for seeded randomness with a
choice (#21553): the dice come from a xorshift generator seeded by the host
and kept in the state, so a replayed journal or a restored snapshot rolls
exactly the same dice on every peer.

Records are published as JSON: the dice in play, whose turn it is, the phase,
the turn's points, both scores, the winner, and an `app_result` block of kind
`match`. A snapshot is fixed width: the side to move, the phase, the dice left
and shown, the turn's points, both scores, who last farkled, then the
generator state and the seed, plus an additive `;level;hints;notice`
suffix only when those differ from a plain level-1 game (so plain games
snapshot byte-identically to the legacy form, and legacy snapshots still
restore). One that play could not leave (dice shown
before a roll, points off the 50-point steps, or a winner short of 10,000)
restores a new game.

## Build and test

`app.toml` registers `farkle` (`primary_genre = "dice"`,
`genres = ["dice", "push-your-luck"]`) on `/farkle` (`mode = "adapter"`) and
declares `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`
with `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, and
`permissions = []` (web bundle: `web/farkle-web.wasm`).

Run from the repository root using the pinned `pkgs/id` Nix development shell:

```sh
# Unit tests (64 expects in game/Game.roc + 5 in stdio/main.roc)
nix develop ./pkgs/id --command roc test pkgs/id/apps/farkle/game/main.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/farkle/stdio/main.roc

# roc-world host
nix develop ./pkgs/id --command bash -c 'cd pkgs/id/apps/farkle && bash program/build.sh'

# roc-web-wasm and roc-stdio hosts
nix develop ./pkgs/id --command bash -c 'cd pkgs/id/apps/farkle && bash web/build.sh'
nix develop ./pkgs/id --command bash -c 'cd pkgs/id/apps/farkle && bash stdio/build.sh'
```

CI builds and tests it with the pinned Roc toolchain in the
[`id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) workflow's
`board-games` job (`17 7 * * *` UTC and `workflow_dispatch`,
`timeout-minutes: 60`), running `roc test` on [`program/main.roc`](program/main.roc)
and `bash` on [`program/build.sh`](program/build.sh) (see
[`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md)).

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
  (`Inspect.stdio_turns(Game.program, "farkle", summary, seat)` via `id-midway-kit`) targeting the native `x64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Wants & capability parity**: `game/Game.roc:380-381` returns `wants = |_model| "{}"`
  (zero runtime host subscriptions or capability requests per
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)),
  matching `app.toml` (`purity = "pure"`, `permissions = []`; `Game.program` at
  `game/Game.roc:49`, 64 inline `expect` checks).
