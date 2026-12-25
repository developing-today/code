# Wireworld Lab

A deterministic circuit lab on the Wireworld rules for Plaza on `roc-world`,
`roc-web-wasm`, and line-oriented `roc-stdio`. The board is 24 by 12 cells.
Each cell is empty (`.`), a conductor (`#`), an electron head (`H`) or an
electron tail (`t`). On every tick a head becomes a tail, a tail becomes a
conductor, and a conductor becomes a head when one or two of its eight
neighbours are heads. Build wires, clocks and diodes, step the automaton tick by
tick and probe a cell to watch its signal timing.

## Controls

The same text commands work on every surface (ASCII case-insensitive, trimmed,
capped at 400 UTF-8 bytes):

- `step` or `step N` (1 to 100) advances the board.
- `wire X Y`, `head X Y`, `tail X Y`, `erase X Y` set one cell.
- `cycle X Y` cycles a cell through empty, conductor, head and tail (also the
  canonical history form recorded for pointer taps).
- `line X1 Y1 X2 Y2` draws conductor along a horizontal, vertical or 45-degree
  line, both ends included.
- `probe X Y` watches a cell; the last 48 ticks of its state are shown.
- `load blank|wire|clock|diode` loads a preset, and `clear` loads the blank
  board. `reset` returns to the seeded preset and clears command history.
- On the web or world board, a click-classified primary pointer release JSON
  event (`{"type":"pointer","event":"release","button":"primary","is_click":true,"x":X,"y":Y}`)
  cycles the cell under `(X, Y)`.

Coordinates start at 0 in the top-left corner. Out-of-range cells, lines that
are not straight, step counts outside 1 to 100, unknown presets, inputs longer
than 400 UTF-8 bytes, and commands that would change nothing are ignored without
changing state.

## Presets and seed

`init(seed)` loads preset `seed % 4`:

- `0` — `blank`: empty board with no active probe (`probe` is `null` in `records`).
- `1` — `wire`: one electron running down a wire, probe at `(21, 1)`.
- `2` — `clock`: a loop sending a pulse down its output wire every 14 ticks, probe at `(20, 2)`.
- `3` — `diode`: two diodes (upper electron passes, lower is blocked), probe at `(19, 2)`.

The rules use no randomness, so the seed and the command list fix every later state.

## State, wants, and records

- **Manifest & wants:** `app.toml` (`id = "wireworld-lab"`, `version = "0.1.0"`,
  `[program] kind = "roc-world"`, `source = "program/"`) declares `roc-world`,
  `roc-web-wasm` (`[interfaces.web]` `mode = "adapter"`, route `/wireworld-lab`,
  bundle `web/wireworld-lab-web.wasm`), `roc-stdio`, `roc-html`, `roc-gopher`,
  `roc-gemini`, `roc-telnet`, and `roc-ssh` with `default_surface = "text"`,
  `line_mode = true`, `purity = "pure"`, and `permissions = []`. `wants` returns
  `"{}"` (`game/Game.roc:344`).
- **Snapshot & restore:** `snapshot` emits JSON with `version` (`1`), `seed`,
  `history`, `tick`, `board`, and `hash`. `restore` replays `history` from
  `init(seed)` and requires `version == 1`, every replayed step to change state,
  and exact agreement on `history`, `tick`, `board`, and `hash`. Invalid
  snapshots restore a fresh `init(0)` lab.
- **Records:** `records` emits `app_id`, `seed`, `preset`, `width` (`24`),
  `height` (`12`), `tick`, `board`, `heads`, `tails`, `conductors`, `probe`
  (`null` or `{ "x", "y", "state" }`), `trace`, `hash`, `moves`, and `app_result`
  (`result_kind: "sandbox"`, `players: ["player"]`, `outcome: "in_progress"`,
  `summary`).

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/wireworld-lab/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/wireworld-lab/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/wireworld-lab/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/wireworld-lab/stdio/build.sh
node pkgs/id/apps/wireworld-lab/test-web.mjs
```

- `program/build.sh` outputs `program/wireworld-lab.wasm`.
- `web/build.sh` outputs `web/wireworld-lab-web.wasm` (exercised by `test-web.mjs`).
- `stdio/build.sh` outputs `stdio/wireworld-lab-stdio`.

All rules, transitions, and 23 inline `expect` tests live in `game/Game.roc`;
the three platform entrypoints only expose that shared implementation. The app
keeps its own small stepper rather than the `id-sim-sdk`, `id-scene` and
`id-live` packages.

Each preset is a challenge with a goal line and score (150/pulse past the probe, 2/wire cell, +500 for the goal): blank = build 20+ wire with an electron running, wire/diode = deliver an electron to the probe, clock = 3 pulses. `next` loads the next challenge; buttons `[Step] [Step 10] [Next] [Reset]`.
