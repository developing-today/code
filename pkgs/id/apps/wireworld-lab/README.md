# Wireworld Lab

A deterministic circuit lab on the Wireworld rules for Plaza on `roc-world`,
`roc-web-wasm`, line-oriented `roc-stdio`, and the gateway targets `roc-html`,
`roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`. The board is 24 by 12 cells.
Each cell is empty (`.`), a conductor (`#`), an electron head (`H`) or an
electron tail (`t`). On every tick a head becomes a tail, a tail becomes a
conductor, and a conductor becomes a head when one or two of its eight
neighbours are heads. Build wires, clocks and diodes, step the automaton tick by
tick and probe a cell to watch its signal timing.

## Controls

The same text commands work on every surface (ASCII case-insensitive, tabs
count as spaces, trimmed, capped at 400 UTF-8 bytes). Every rejected command
shows a `Notice:` explaining why and is free: no tick, no history entry, no
score change. A non-click or off-board pointer release is not a command
attempt and stays silent; brace-led text that is not valid JSON is junk
and gets the unknown-command notice.

- `step` or `step N` (1 to 100) advances the board.
- `wire X Y`, `head X Y`, `tail X Y`, `erase X Y` set one cell.
- `cycle X Y` cycles a cell through empty, conductor, head and tail (also the
  canonical history form recorded for pointer taps).
- `line X1 Y1 X2 Y2` draws conductor along a horizontal, vertical or 45-degree
  line, both ends included.
- `probe X Y` watches a cell; the last 48 ticks of its state are shown.
  Moving the probe resets the pulse count, and goal pulses only ever count
  at the preset's target probe, so chasing an electron with the probe earns
  nothing. On the delivery presets, painting a head/tail (or cycling into
  one) is source-only (`X` 0 to 4, where each preset's electron starts and
  a repeat pulse is repainted): injecting an electron partway down the
  wire to mint a pulse near the target is refused, so electrons must
  travel there. The blank board is unrestricted.
- `load blank|wire|clock|diode` loads a preset as a fresh run (level 1,
  banked score cleared), and `clear` loads the blank board the same way, so
  the easiest preset cannot be replayed at a high level for banked points.
  `hint` (or `help`) toggles a preset-specific hint; showing it during a
  challenge costs 100 points once and caps the grade at B. `restart`
  retries the current challenge at the same level, keeping banked score;
  it hides the hint but does not refund it (the cost and grade cap stay
  for that challenge, since the knowledge does too) — only abandoning the
  run with `load`/`reset` clears it, along with the banked score. `next` is locked until a win;
  then it banks the score, raises the level (one more pulse demanded, five
  more wire on blank, capped at 100 so the goal always fits the board) and
  moves to the next preset. `reset` returns to the seeded preset at level 1
  and clears command history.
- The view's last line is the declared, state-aware button row for the
  default-controls deck — in play
  `Buttons: [step] [step 10] [hint] [restart] [load blank] [load wire] [load clock] [load diode]`,
  after a win `[next]` replaces the step buttons, and after a loss only
  `[restart]`, `[hint]` and the loads are offered, so no button is dead.
  Every label is itself a text command, so buttons, text box and Quake
  terminal accept exactly the same commands.
- On the web or world board, a click-classified primary pointer release JSON
  event (`{"type":"pointer","event":"release","button":"primary","is_click":true,"x":X,"y":Y}`)
  cycles the cell under `(X, Y)`.

Each preset is an arcade challenge with a tick budget (blank 30, wire/diode
`10 + 20*level`, clock `30 + 20*level`): meet the goal (blank:
`min(15 + 5*level, 100)` wire with an electron kept running for five ticks;
clock: `2 + level` pulses past the target probe; wire/diode: `level`
electrons delivered to the target probe) before the budget runs out to win,
or lose when it expires. A big `step N` stops at the winning/losing tick,
and after the verdict board commands are refused (with a notice) until
`hint`/`load`/`next`/`restart`/`reset`. The header always shows the grade a
win right now would earn (`S`/`A`/`B`/`C` by ticks to spare, capped by a
paid hint or heavy repainting; `F` on a loss), the status line always shows
`GOAL:` progress and ticks left, warns `DANGER:` when no electron is running
or ten or fewer ticks remain, and names the way out on `WIN!`/`LOSE:`.
Score is banked points from earlier levels plus 150 a goal pulse capped at
the target (blank pulses never score; pulses are counted cumulatively, so
they never age out of the 48-tick trace window), 2 a wire cell capped at
the goal on blank or 32 elsewhere (filling the board farms nothing), and on
a win 500 plus 10 a tick to spare, minus the 100-point hint if used.

Coordinates start at 0 in the top-left corner. Out-of-range cells, lines that
are not straight, step counts outside 1 to 100, unknown presets or commands,
extra or missing words, inputs longer than 400 UTF-8 bytes, and commands that
would change nothing are refused with a notice and change neither board, tick,
history nor score.

## Presets and seed

`init(seed)` loads preset `seed % 4`:

- `0` — `blank`: empty board with no active probe (`probe` is `null` in `records`).
- `1` — `wire`: one electron running down a wire, probe at `(21, 1)`.
- `2` — `clock`: a loop with an output wire, probe at `(20, 2)`.
- `3` — `diode`: two diode structures, probe at `(19, 2)`.

The rules use no randomness, so the seed and the command list fix every later state.

## State, wants, and records

- **Manifest & wants:** `app.toml` (`id = "wireworld-lab"`, `name = "Wireworld Lab"`, `version = "0.1.0"`, `primary_genre = "simulation"`, `genres = ["simulation", "sandbox"]`, `[program] kind = "roc-world"`, `source = "program/"`) declares `roc-world`, `roc-web-wasm` (`[interfaces.web]` `mode = "adapter"`, route `/wireworld-lab`, bundle `web/wireworld-lab-web.wasm`), `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` with `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, and `permissions = []`. `wants` returns `"{}"`.
- **Snapshot & restore:** `snapshot` emits JSON with `version` (`3`), `seed`,
  `history`, `tick`, `board`, `hash`, `legacy`, and `notice` (a code from the
  fixed notice list, never free text, since a rejected command leaves no
  history to replay its feedback from). `restore` replays `history` from
  `init(seed)`, requires every replayed command to be accepted, and requires
  exact agreement on `history`, `tick`, `board`, and `hash`, so score, level
  and banked points are re-derived and cannot be forged. Version-2 snapshots
  restore with no notice. Legacy version-1 snapshots (no `legacy` field)
  still restore: they replay unblocked as pre-arcade labs, so histories that
  stepped past a goal or a budget reproduce exactly, and the restored lab
  keeps stepping freely (including the old `load`/`next` freedoms and
  unrestricted electron injection). A legacy lab never banks score or
  raises the level on `next` — the pre-arcade lab had neither — so a
  fabricated or flag-flipped legacy snapshot is a free sandbox, not a
  progression farm, and its `WIN!` line says so.
  Invalid snapshots restore a fresh `init(0)` lab.
- **Records:** `records` emits `app_id`, `seed`, `preset`, `width` (`24`),
  `height` (`12`), `tick`, `board`, `heads`, `tails`, `conductors`, `probe`
  (`null` or `{ "x", "y", "state" }`), `trace`, `hash`, `moves`, `score`,
  `pulses`, `level`, `banked`, `budget`, `ticks_left`, `goal_target`,
  `danger` (`1`/`0`), `grade`, `edits`, `hint_used` (`1`/`0`), `notice`,
  `notice_code`, and `app_result` (`result_kind: "sandbox"`,
  `players: ["player"]`, `outcome: "in_progress"|"won"|"lost"`, `summary`).

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/wireworld-lab/game/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/wireworld-lab/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/wireworld-lab/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/wireworld-lab/stdio/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/wireworld-lab/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/wireworld-lab/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/wireworld-lab/stdio/build.sh
node pkgs/id/apps/wireworld-lab/test-web.mjs
python3 -I pkgs/id/scripts/roc_app_census.py --check --app wireworld-lab
```

- `program/build.sh` outputs `program/wireworld-lab.wasm`.
- `web/build.sh` outputs `web/wireworld-lab-web.wasm` (exercised by `test-web.mjs`).
- `stdio/build.sh` outputs `stdio/wireworld-lab-stdio`.

All rules, transitions, and 45 inline `expect` tests live in `game/Game.roc`,
including playing a win (and the escalated next level) and a loss to
completion both by text commands and by button labels alone, the
anti-farming rules, and restoring legacy version-1 and version-2 snapshots;
the three platform entrypoints only expose that shared implementation. The app
keeps its own small stepper rather than the `id-sim-sdk`, `id-scene` and
`id-live` packages.

`test-web.mjs` steps every preset against an independent oracle to its
win/lose verdict, checks the terminal freeze with its refusal notice,
button-only win/lose play, the locked `next`, fresh-run `load`, the paid
hint that restart does not refund, probe-chase and source-only injection
refusals, a fabricated legacy snapshot banking nothing, and verifies
replay and restores.

## Manifest & Platforms

`app.toml` declares `[app]` (`id = "wireworld-lab"`, `name = "Wireworld Lab"`,
`version = "0.1.0"`, `primary_genre = "simulation"`, `genres = ["simulation", "sandbox"]`),
`[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]`
(`mode = "adapter"`, `route = "/wireworld-lab"`), and `[platforms]`
(`supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher",
"roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`,
`line_mode = true`, `wasm_bundle = "web/wireworld-lab-web.wasm"`, `purity = "pure"`,
`permissions = []`). `game/Game.roc:627` defines `wants = |_model| "{}"` and all three
build scripts (`program/build.sh`, `web/build.sh`, `stdio/build.sh`) are standalone.

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`Game.program`) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md) ([`#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol)).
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
- **Wants & Capabilities ([`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md))**:
  [`game/Game.roc`](game/Game.roc) (lines 626–627) implements `wants = |_model| "{}"`,
  matching `purity = "pure"` and `permissions = []` in [`app.toml`](app.toml).

## Fleet Schedule & CI Governance

- **Fleet schedule registry**: [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and recurring fleet cadences.
- **ID CI check workflow**: [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) — repository CI workflow covering `pkgs/id` checks.
- **ID Roc game CI workflow**: [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) — repository CI workflow covering `pkgs/id/apps/*` Roc game checks.
- **Patch-series exchange contract**: [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md) — flat `r3` handoff rules for producer patch series.

### Manifest (`app.toml`) Audit

- **Run:** `20270102-015524z` (2027-01-02T01:55:24Z / 2027-01-01T19:55:24-06:00)
- **Model:** `Gemini` (executing runtime exposes only the generic name `Gemini`)
- **Selection seed:** `Gemini|2027-01-02T01:55:24Z|2027-01-01T19:55:24-06:00`
- **Base SHA:** `ea7bb8d0daa70d9afed5f5ccc9a93abbf9f8d199`
- **Parity:** `id = "wireworld-lab"`, `version = "0.1.0"`, `purity = "pure"`, `permissions = []`, `wants = |_model| "{}"` at `game/Game.roc:627`, `45` inline `expect` checks in `game/Game.roc`.
- **Notes:** No semantic or schema drift found between app.toml and game/Game.roc.
- **Status:** Producer-complete and statically audited (`compiled_by_producer: false`).
