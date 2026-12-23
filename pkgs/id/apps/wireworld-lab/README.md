# Wireworld Lab

A deterministic circuit lab on the Wireworld rules for Plaza on `roc-world`,
`roc-web-wasm`, and line-oriented `roc-stdio`. The board is 24 by 12 cells.
Each cell is empty, a conductor (`#`), an electron head (`H`) or an electron
tail (`t`). On every tick a head becomes a tail, a tail becomes a conductor,
and a conductor becomes a head when one or two of its eight neighbours are
heads. Build wires, clocks and diodes, step the automaton tick by tick and
probe a cell to watch its signal timing.

## Controls

The same text commands work on every surface:

- `step` or `step N` (1 to 100) advances the board.
- `wire X Y`, `head X Y`, `tail X Y`, `erase X Y` set one cell.
- `line X1 Y1 X2 Y2` draws conductor along a horizontal, vertical or 45-degree
  line, both ends included.
- `probe X Y` watches a cell; the last 48 ticks of its state are shown.
- `load blank|wire|clock|diode` loads a preset, and `clear` loads the blank
  board. `reset` returns to the seeded preset.
- On the web or world board, tap a cell to cycle it through empty, conductor,
  head and tail.

Coordinates start at 0 in the top-left corner. Out-of-range cells, lines that
are not straight, step counts outside 1 to 100, unknown presets and commands
that would change nothing are ignored without changing state.

## Presets and seed

`init(seed)` loads preset `seed % 4`: `blank`, `wire` (one electron running
down a wire), `clock` (a loop that sends a pulse down its output wire every 14
ticks) or `diode` (two diodes; the upper electron passes, the lower one is
blocked). Each preset places the probe on its output. The rules use no
randomness, so the seed and the command list fix every later state.

## State and records

The canonical snapshot holds the seed and every accepted command, plus the
board, tick and a deterministic hash, which must agree with a replay of the
commands. Invalid snapshots restore a fresh seed-zero lab. Records report the
board, the cell counts, the probe and its trace, and the hash, so the same seed
and script always give the same hash and a restored lab continues identically.

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/wireworld-lab/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/wireworld-lab/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/wireworld-lab/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/wireworld-lab/stdio/build.sh
node pkgs/id/apps/wireworld-lab/test-web.mjs
```

All rules and transitions live in `game/Game.roc`; the three platform
entrypoints only expose that shared implementation. The app keeps its own small
stepper rather than the `id-sim-sdk`, `id-scene` and `id-live` packages.
