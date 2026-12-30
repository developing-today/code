# Tunnel Digger

A dig-and-drop arcade game on a 16 by 12 field (#26054). Tunnel through the
soil, pump up the burrowers that chase you, and drop apples on them.

## The field

| Glyph   | Meaning                                       |
| ------- | --------------------------------------------- |
| `@`     | the digger                                    |
| `#`     | soil                                          |
| (space) | an open cell                                  |
| `a`     | an apple at rest                              |
| `A`     | an apple wobbling or falling                  |
| `e`     | a burrower                                    |
| `1`-`3` | a burrower inflated that many times by a pump |

Row 0 is open ground and the digger starts at its middle. Level 1 has two
burrowers, level 2 three and level 3 four, each starting in a short tunnel of
its own, and every level hides four apples in the soil. The seed lays out all
three levels.

## A tick

Every action is one tick: a move, a pump or a wait. Within the tick:

1. The digger acts. A move turns it that way and steps, digging the cell,
   unless an apple or an inflated burrower is in the way. A pump reaches up to
   three open cells ahead and inflates the first burrower there; the fourth
   pump pops it for 200 points plus 50 for every three rows of depth.
2. Walking into a burrower that is not inflated loses a life.
3. Apples move, bottom row first and left to right. An apple with an open cell
   below it (and the digger not standing there) wobbles for two ticks, then
   falls a cell a tick. It crushes burrowers, and the digger, in its way. When
   it lands it breaks; one apple crushing one to five burrowers scores 500,
   1000, 2000, 4000 or 8000.
4. On even ticks each burrower that is not inflated steps one cell closer to
   the digger through open cells, if it can (up, left, down, right break
   ties). Being caught loses a life.
5. Every third tick, burrowers not pumped this tick deflate by one.

Losing a life puts the digger and the burrowers back where they started; the
third loss ends the game. Clearing every burrower moves on to the next level,
and clearing level 3 wins. The view shows `GOAL:`, `SCORE:` (net of debt)
and `GRADE:` lines, a `DANGER:` line when an uninflated burrower is within
two open cells, an apple is wobbling or falling overhead, or it is the last
life, and a notice line explaining blocked moves, pump whiffs, lost lives,
cleared levels and rejected commands. A finished run is graded S–F: a win
grades on net score plus 250 per life left (S at 3500, A 3000, B 2500,
C 2000, D 1500, E 1000), a loss on how deep it got, and a forfeit is F.
`next` after a win starts a harder rematch cycle on the next seed —
burrowers chase on more ticks (cycle 2 adds `tick % 4 == 3`, cycle 3 and up
chase every tick, capped at cycle 10), each pop pays 100 more per cycle,
and the settled debt clears — while `next` after a loss eases the cycle by
one and keeps the debt. `reset` and `new <seed>` re-deal an attempt-salted
layout (never the identical field, so memorised tapes and seed shopping do
not replay) for 25 more debt; debt survives reset, `new`, `quit` and
snapshot restore. `quit` forfeits: the run ends as a loss, grade F, plus
50 debt.

## Commands

The view declares a verbatim, state-aware button row — `Buttons: [left]
[up] [down] [right] [pump] [wait] [hint] [quit] [reset]` at the start of a
run, with `[undo]` appearing once there is an action to undo and exhausted
`[hint]`/`[undo]` dropping off the row, and `Buttons: [next] [reset]` once
the run ends — and every label is an exact command in the current state.
The text box and the Quake terminal accept the same commands: bracketed,
capitalised and whole-word forms alike (`[Pump]`, `PUMP` and `pump` are one
command; words are never decomposed into letters).

- `w`, `a`, `s`, `d` (or `up`, `left`, `down`, `right`, `north`/`west`/
  `south`/`east`, `^`/`<`/`v`/`>`, arrow keys): move and dig.
- `p`, `pump` or `fire` (or space): pump the way the digger faces.
- `.` or `wait`: let a tick pass. The host clock does this every 400 ms.
- `h` or `hint`: name the next step toward the nearest burrower (or `pump`
  when one is in reach), at the cost of a tick plus 50 debt, at most five
  times per attempt.
- `u` or `undo`: replay all but the last action, for 50 debt, at most
  three times per attempt (play only).
- `q` or `quit`: forfeit the run (loss, grade F, plus 50 debt).
- `?` or `help`: list the keys. `restart`/`reset`/`r`: re-deal this seed
  and cycle, attempt-salted, debt carried plus 25. `next`/`n`: after the
  run ends, the rematch cycle (harder after a win, easier after a loss).
  `new <seed>`: a cycle-1 game on another seed, attempt-salted, debt
  carried plus 25.

Junk input — unknown commands, bad seeds, empty input, off-field or
middle clicks, `next` mid-run, exhausted hint/undo, and moves after the
run has ended — is rejected with a loud `ERROR: ...` notice, consumes no
tick, and changes no gameplay state.

A click steps toward the clicked cell along the longer way (a tie goes
sideways); a click on the digger, or a secondary click, pumps.

## Records and snapshots

`records` reports the field row by row, the digger, every burrower and apple,
net score, gross score, debt, hints, undos, attempt, forfeit, lives, level,
phase, cycle, notice, grade and danger, with an `app_result` net score. A
snapshot holds the seed, cycle, notice and the actions so far, plus
debt/hints/undos/attempt/forfeit keys only when nonzero — so a fresh game's
snapshot is byte-identical to the previous format. Restoring replays the
actions on the attempt-salted layout and checks the tick (exactly the
action count, bounded), score and debt consistency (debt at least the
hint/undo fees claimed; hint/undo/forfeit notices backed by their
counters), so an edited snapshot (including one forged to an easier cycle
or a free hint) restores a fresh game instead. Legacy version-1 snapshots
without the cycle/notice/debt keys still restore exactly (all default
to 0).

## Tests

`roc test game/main.roc` checks the layouts, pumping, deflating, an apple
drop, a death, full winning and losing runs with grades, button/word/
capital aliases, priced and capped hint/undo, debt surviving reset/new/
quit/restore, attempt-salted re-deals, junk ERROR with zero state change,
DANGER and notices, rematch-cycle escalation/easing, and legacy and forged
snapshots. `test-web.mjs` checks the web build over seeded runs, host
ticks, clicks, text commands and snapshot round trips.

## Host ABI & Platform Contracts

Declared in [`app.toml`](app.toml) and verified against `game/Game.roc` and the platform adapters:

- **Identity & genres:** `id = "tunnel-digger"`, `name = "Tunnel Digger"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action", "maze"]`
- **Program & web adapter:** `[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`, `route = "/tunnel-digger"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Surface & input:** `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/tunnel-digger-web.wasm"`
- **Purity & permissions:** `purity = "impure"`, `permissions = ["time.tick"]` (`wants` at `game/Game.roc:632-633` returns `{"subscribe":["time.tick:400"]}` while `m.phase == "play"` and `{}` otherwise, omitting optional `v` and `requests` per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`roc-world` Capability Protocol](../../examples/roc-world/ABI.md#capability-protocol); 35 inline `expect` checks)
- **Adapter bindings & callbacks (`game/Game.roc`):** `program/main.roc` binds [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) (`Game.program`, [`roc-world` ABI](../../examples/roc-world/ABI.md)); `web/main.roc` binds [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) (`Game.program`, [`roc-web-wasm` ABI](../../examples/roc-web-wasm/ABI.md)); `stdio/main.roc` binds [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) (`Game.stdio_program`, driven by [`stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig); see [`roc-stdio` host guide](../../examples/roc-stdio/README.md)); exports `program` (`L94`), `stdio_program` (`L96`), `layout` (`L594-595`), `records` (`L600-601`), `wants` (`L632-633`), `snapshot` (`L638-639`), and `restore` (`L657-659`).

## Build and checks

From the repository root, through Fleet:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/tunnel-digger/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/tunnel-digger/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/tunnel-digger/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/tunnel-digger/stdio/build.sh
nix develop ./pkgs/id --command node pkgs/id/apps/tunnel-digger/test-web.mjs
```
