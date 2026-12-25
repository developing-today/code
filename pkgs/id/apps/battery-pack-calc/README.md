# Battery Pack Calculator

Enter `pack 3.7 3.0 4 2` to size a 4S2P pack built from 3.7 V, 3.0 Ah cells: 8 cells giving 14.8 V, 6.0 Ah and 88.8 Wh. Add a fifth number for the cells' discharge rate, such as `pack 3.7 3.0 4 2 10`, to see the maximum continuous current (60.0 A at 10 C for that pack).

Cell voltage runs from 0.10 to 99.99 volts and capacity from 0.01 to 999.99 amp-hours, each with at most two decimal places. Series and parallel counts run from 1 to 99, and the optional discharge rate from 0.1 to 50.0 C. All arithmetic is exact integer arithmetic on hundredths, so pack energy never drifts. Invalid entries leave the previous pack intact, and packs with more than one cell carry the matched-cell warning: the weakest cell in a series or parallel group limits the whole pack, so cells should come from the same batch with the same age and state of charge.

## Challenge rounds

The calculator doubles as a design challenge. Every view opens with a goal line, a live score line and a warning line, and closes with the button row `[Hint] [Next] [Status] [Reset] [Example] [Help]` (47 columns, so it fits the default-controls deck, the auto text box and the Quake terminal alike):

```text
Goal R1/12: >=14.8 V, >=6.0 Ah, 3.7 V/3.0 Ah cells, <=8 cells
Score: 0/100 Grade: - Best: 0 Solved: 0 Hints: 0
Warning: no pack yet - both targets are unmet.
[Hint] [Next] [Status] [Reset] [Example] [Help]
```

Each of the 12 rounds fixes the cell you must use and asks for a minimum pack voltage and capacity within a maximum cell budget. The budget is exactly the minimum cell count that can meet both targets, so the only perfect pack is the exact series/parallel fit — overbuilding meets the targets but wastes cells, and entering one giant custom cell is flagged `DANGER: wrong cell` instead of solving the round. Rounds escalate: 14.8 V/6.0 Ah in 8 cells, then 22.2 V/9.0 Ah in 18, a 12.8 V/10.0 Ah LiFePO4-style round, 37.0 V/13.0 Ah in 50, a 9.6 V/6.0 Ah NiMH-style round, 43.2 V/20.4 Ah in 72, and rounds 7–12 keep growing both counts on 3.6 V/3.4 Ah cells up to 64.8 V/40.8 Ah in 216 cells. Solving round 12 wraps back to round 1 for another lap, keeping the solved total and best score.

Scoring is live out of 100: 45 points for voltage and 45 for capacity (each proportional while under target), plus 10 for staying within the cell budget (scaled down while over). A wrong-cell pack is capped at 49. Grades run S (100, the exact fit only), A (90+), B (80+), C (70+), D (50+) and F below that. The warning line names the problem — `UNDER` voltage or capacity, `OVER` budget, a series/parallel imbalance to shift, or the wrong cell — and turns into an exact-fit confirmation when the round is solved.

- `hint` escalates over three presses: the idea (series adds volts, parallel adds amp-hours), then the minimum series/parallel counts, then the exact `pack …` command.
- `next` is locked until the current round is solved; advancing clears the pack and hint count but keeps the solved total and best score.
- `status` repeats the goal, score and warning as a message.
- The calculator itself is unchanged underneath: any `pack …` entry still shows cells, voltage, capacity, energy, optional C-rate current and the matched-cell warning, whether or not it solves the round. `example` still loads the 4S2P worked example (which happens to solve round 1), and `reset` returns to a fresh round 1.

## Manifest & Capabilities (`app.toml`)

- **App ID / Version:** `battery-pack-calc` (`0.1.0`)
- **Program:** `kind = "roc-world"`, `source = "program/"`
- **Web interface:** `mode = "adapter"`, `route = "/battery-pack-calc"`
- **WASM bundle:** `web/battery-pack-calc-web.wasm`
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface / input:** `default_surface = "semantic"`, `line_mode = true`
- **Purity & permissions:** `purity = "pure"`, `permissions = []`
- **Runtime `wants` (`core/App.roc`):** emits `{}`.

## Commands, Records & Snapshots

Inputs are single-line commands capped at `160` UTF-8 bytes (`Commands.read(raw, 160)`). Before dispatch — and therefore before any tape, command-log or snapshot recording — input is canonicalised: ASCII is lowercased, tabs/newlines become spaces, space runs collapse, and the first word is mapped through the alias table (`[Hint]`/`clue`/`tip` → `hint`, `[Next]`/`advance`/`continue`/`n` → `next`, `[Status]`/`score`/`goal`/`challenge` → `status`, `[Reset]`/`restart`/`clear` → `reset`, `[Example]`/`demo` → `example`, `[Help]`/`?` → `help`, `build`/`design`/`calc` → `pack`). Over-cap input passes through untouched so the dispatcher's own cap and feedback still apply.

- `pack <cell_v> <cell_ah> <series> <parallel> [crate]`: compute pack totals (and optional continuous current limit), and score the pack against the current round.
- `hint`: escalating hint for the current round (no arguments).
- `next`: advance to the next round, locked until the current round is solved (no arguments).
- `status`: repeat goal, score and warning (no arguments).
- `example`: load the worked `pack 3.7 3.0 4 2` example.
- `help`: show command usage and parameter order.
- `reset`: clear the pack and challenge progress back to `init(0)`.

Unknown commands, extra arguments to `hint`/`next`/`status`, wrong `pack` arity and out-of-range numbers all fail with a message naming the fix and leave the previous pack and challenge state intact.

- **`records`:** exported via `Panel.records(panel(model))`; the panel lines are the goal, score and warning lines, the calculator lines, then the button row.
- **`snapshot` / `restore`:** `snapshot` returns `""` for a fresh model, the legacy canonical `pack <cell_v> <cell_ah> <series> <parallel>[ <crate>]` command plus an additive ` | challenge <round> <solved> <best> <hints>` suffix when a pack is set, or a bare `challenge <round> <solved> <best> <hints>` line when only challenge progress exists. `restore` accepts all three forms — legacy pack-only snapshots replay exactly as before (round 1, best recomputed from the pack) — clamps corrupt challenge fields back into range, and falls back to `init(0)` for anything else.

## Hosts and checks

`core/App.roc` includes 81 `expect` tests covering the 4S2P worked example, C-rate current, typed error preservation, alias canonicalisation and button commands, goal/score/grade/warning lines, the three hint tiers, locked and successful `next` (including solving rounds 1–2 and wrapping after round 12), illegal-input feedback, and legacy plus additive snapshot/restore round-trips.

Run these commands from the repository root (or omit the prefix when already inside `pkgs/id/apps/battery-pack-calc/`):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/battery-pack-calc/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/battery-pack-calc/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/battery-pack-calc/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/battery-pack-calc/stdio/build.sh
```

## Manifest metadata

`app.toml` declares `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` at route `/battery-pack-calc` with `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, and `wasm_bundle = "web/battery-pack-calc-web.wasm"`.
