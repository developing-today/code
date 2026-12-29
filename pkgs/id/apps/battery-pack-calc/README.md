# Battery Pack Calculator

Enter `pack 3.7 3.0 5 2` to size a 5S2P pack built from 3.7 V, 3.0 Ah cells: 10 cells giving 18.5 V, 6.0 Ah and 111.0 Wh. Add a fifth number for the cells' discharge rate, such as `pack 3.7 3.0 5 2 10`, to see the maximum continuous current (60.0 A at 10 C for that pack).

Cell voltage runs from 0.10 to 99.99 volts and capacity from 0.01 to 999.99 amp-hours, each with at most two decimal places. Series and parallel counts run from 1 to 99, and the optional discharge rate from 0.1 to 50.0 C. All arithmetic is exact integer arithmetic on hundredths, so pack energy never drifts. Invalid entries leave the previous pack intact, and packs with more than one cell carry the matched-cell warning: the weakest cell in a series or parallel group limits the whole pack, so cells should come from the same batch with the same age and state of charge.

## Challenge rounds

The calculator doubles as a design challenge. Every view opens with a goal line, a live score line and a warning line, and closes with a declared, state-aware button row — `Buttons: [Hint] [Status] [Reset] [Example] [Help]` in normal play (no dead `[Next]` while it is locked), narrowing to `[Next] [Status] [Reset] [Help]` once solved, `[Hint] [Status] [Reset] [Help]` on a non-fitting demo, `[Status] [Reset] [Help]` on a fitting demo or once hints are spent where the example would reveal the fit, and `[Reset] [Status] [Help]` at game over — only commands that can act right now are ever declared (every row fits the default-controls deck, the auto text box and the Quake terminal alike, and every label typed exactly as shown, in any case, drives the same command):

```text
GOAL R1/12: >=14.8 V, >=6.0 Ah, 3.7 V/3.0 Ah cells, <=8 cells, 6 misses
Score: 0/100 Grade: - Best: 0 Banked: 0 Solved: 0 Hints: 0 Tries: 0/6
Warning: no pack yet - both targets are unmet.
Buttons: [Hint] [Status] [Reset] [Example] [Help]
```

The seed picks one of four target variants (`seed % 4`): variant 0 is exactly the legacy game described here, variant 1 needs +1 series and +1 parallel, variant 2 +2 series, and variant 3 +2 parallel in every round, so memorised pack commands miss on other seeds. Each of the 12 rounds fixes the cell you must use and asks for a minimum pack voltage and capacity within a maximum cell budget. The budget is exactly the minimum cell count that can meet both targets, so the only perfect pack is the exact series/parallel fit — overbuilding meets the targets but wastes cells, and entering one giant custom cell is flagged `DANGER: wrong cell` instead of solving the round. Rounds escalate: 14.8 V/6.0 Ah in 8 cells, then 22.2 V/9.0 Ah in 18, a 12.8 V/10.0 Ah LiFePO4-style round, 37.0 V/13.0 Ah in 50, a 9.6 V/6.0 Ah NiMH-style round, 43.2 V/20.4 Ah in 72, and rounds 7–12 keep growing both counts on 3.6 V/3.4 Ah cells up to 64.8 V/40.8 Ah in 216 cells. Solving round 12 announces WIN, banks its points, and wraps back to round 1 for a harder lap — only 4 misses per round and at most 50 banked points per round from then on, so identical replays cannot farm the first lap's terms — keeping the solved total, banked points and best score. A correct-cell pack that misses the exact fit is an attempt (wrong-cell calculator entries, resubmitting the same pack, and the demo example use none); the sixth miss is GAME OVER for the round — pack, hint, next and example then refuse with feedback until `reset` retries the round. Loss eases instead of hardening: restarting a lost round grants +2 relief misses (capped at +4 per round, cleared by `next`), while tries and hints already spent are kept, so the miss/hint debt still comes off the banked points and losing on purpose refunds nothing. The warning line turns `DANGER` for a wrong cell, on the last attempt, and at game over.

Scoring is live out of 100: 45 points for voltage and 45 for capacity (each proportional while under target), plus 10 for staying within the cell budget (scaled down while over). A wrong-cell pack is capped at 49. Grades run S (100, the exact fit only), A (90+), B (80+), C (70+), D (50+) and F below that. The warning line names the problem — `UNDER` voltage or capacity, `OVER` budget, a series/parallel imbalance to shift, or the wrong cell — and turns into an exact-fit confirmation when the round is solved.

- `hint` escalates over three presses: the idea (series adds volts, parallel adds amp-hours), then the minimum series/parallel counts, then the exact `pack …` command. Each hint costs 15 of the points the round will bank, there is no fourth hint (and pressing again does not re-reveal the exact command), and hinting on a solved pack, a fitting demo or a lost round explains itself without burning one.
- `next` is locked until the current round is solved by a typed pack; advancing banks 100 points less 15 per hint and 5 per miss (floored at 10), clears the pack, hints and attempts, and keeps the solved total, banked points and best score.
- `status` repeats the goal, score and warning as a message.
- The calculator itself is unchanged underneath: any `pack …` entry still shows cells, voltage, capacity, energy, optional C-rate current and the matched-cell warning, whether or not it solves the round. `example` loads the worked example as a demo only — it sets no best score, uses no attempt and cannot be banked with `next` even where it fits (type the pack yourself to solve); where the demo is the exact fit it is charged the full hint debt — all three tiers, 45 banked points less any hints already spent, so it is never a cheaper answer key than hinting (and refused once hints are spent), reloading a loaded demo is refused, and it refuses to overwrite a solved pack. A solved pack is likewise locked against further `pack` entries until `next` or `reset`. `reset` restarts the current round keeping round, solved total, banked points, best, and the hints and attempts already spent (so it cannot refund hint costs; a lost round eases by +2 relief misses per loss, cap +4, with its debt kept); only the explicit `reset all` returns to a fresh round 1, and even that keeps the seed variant and any hint debt already spent, so hint-then-reset cannot refund a reveal.

## Host ABI & Platform Contracts

Declared in `pkgs/id/apps/battery-pack-calc/app.toml` and verified against `core/App.roc` and the host adapters (conforms to the [`roc-world` ABI](../../examples/roc-world/ABI.md) and [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md)):

- **Manifest & Routing:** `id = "battery-pack-calc"`, `name = "Battery Pack Calculator"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program]` `kind = "roc-world"` (`source = "program/"`), `[interfaces.web]` `mode = "adapter"` (`route = "/battery-pack-calc"`), `wasm_bundle = "web/battery-pack-calc-web.wasm"`.
- **Supported Platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`).
- **Purity & Permissions:** `purity = "pure"`, `permissions = []`, matching `wants = |_model| "{}"` at `core/App.roc:32` (244 inline `expect` tests; `program` exports the 8-field `roc-world` record wrapped with `Panel.keep_status`, and `layout` renders via `Panel.with_help(panel(model), "Try an example")`).
- **Adapter Bindings:** `program/main.roc` and `web/main.roc` export `program = App.program`; `stdio/main.roc` exports `program = App.stdio_program`.

## Commands, Records & Snapshots

Inputs are single-line commands capped at `160` UTF-8 bytes (`Commands.dispatch(model, input, 160, ...)`). Before dispatch — and therefore before any tape, command-log or snapshot recording — input is canonicalised (`canonical` in `core/App.roc`): ASCII is lowercased, tabs become spaces, space runs collapse, and the first word is mapped through the alias table (`[Hint]`/`clue`/`tip` → `hint`, `[Next]`/`advance`/`continue` → `next` (no single-letter alias, so a stray keypress cannot advance), `[Status]`/`score`/`goal`/`challenge` → `status`, `[Reset]`/`restart`/`clear` → `reset`, `[Example]`/`demo` → `example`, `[Help]`/`?` → `help`, `build`/`design`/`calc` → `pack`). Over-cap input passes through untouched so the dispatcher's own cap and feedback still apply, and newlines are preserved so pasted multi-line input is refused ("Enter one command at a time") instead of being joined into one command.

- `pack <cell_v> <cell_ah> <series> <parallel> [crate]`: compute pack totals (and optional continuous current limit), and score the pack against the current round. A correct-cell miss uses one of 6 attempts; the sixth loses the round.
- `hint`: escalating hint for the current round (no arguments, three maximum, -15 banked points each).
- `next`: bank the round and advance, locked until the current round is solved by a typed pack (no arguments).
- `status`: repeat goal, score and warning (no arguments).
- `example`: load the worked example as a demo that cannot solve or bank; charged as a hint where it is the exact fit.
- `help`: show command usage and parameter order.
- `reset`: restart the current round, keeping round, solved total, banked points, best, spent hints and spent attempts (plus relief after a loss). `reset all`: fresh round 1 on the same seed variant, keeping any hint debt.

Unknown commands, extra arguments to `hint`/`next`/`status`/`example`/`help`/`reset`, wrong `pack` arity and out-of-range numbers (including whole parts too long to scale without overflow) all fail with an `ERROR:` message naming the fix and leave the previous pack and challenge state (hints, tries, banked, variant, relief) exactly intact — junk changes only the message.

- **`records`:** exported via `Panel.records(panel(model))`; the panel lines are the goal, score and warning lines, the calculator lines, then the button row.
- **`snapshot` / `restore`:** `snapshot` returns `""` for a fresh model, the legacy canonical `pack <cell_v> <cell_ah> <series> <parallel>[ <crate>]` command plus an additive ` | challenge <round> <solved> <best> <hints> <tries> <banked> <flags> <variant> <relief>` suffix (flags: 1 = demo pack, 2 = game over) when a pack is set, or a bare `challenge …` line when no pack is set (a fresh non-zero-variant game snapshots this way; only fresh variant 0 is `""`), and a final ` | msg <ok> <message>` suffix so hint, refusal, demo and game-over states restore exactly instead of regaining attempts or turning a demo into a typed solve. `restore` accepts that form, older 4- and 7-field challenge suffixes (variant 0, no relief), and legacy pack-only snapshots — those replay exactly as before (round 1, best recomputed from the pack, no attempt charged for the replay) — checks cross-field plausibility (round consistent with the solved total, at most three hints, banked points within the floor/ceiling the solved total could have earned, game over only once the effective miss allowance including relief was spent, variant within 0–3, relief an even 0–4 earned only after the base allowance was spent) so forged snapshots cannot mint progress, and falls back to `init(0)` (legacy variant 0) for implausible, corrupt or non-numeric fields or anything else.

## Hosts and checks

`core/App.roc` includes 244 `expect` tests covering the 4S2P worked example, C-rate current, typed error preservation, alias canonicalisation and button commands, goal/score/grade/warning lines, the three hint tiers and their banked-point cost, locked and successful `next`, a full typed 12-round lap played to the WIN (1200 banked points), the six-miss GAME OVER path and reset preserving banked progress, demo packs that cannot bank (and are hint-charged where they fit), reset preserving spent hints/attempts, harder later laps played to a second WIN, crate-only updates burning no attempt, forged-snapshot refusal, illegal-input feedback (including pasted multi-line input and overflow-length numbers), legacy plus additive snapshot/restore round-trips, seed variants (variant 0 legacy, memorised packs missing on variant 1, variant laps won), dead-button-free rows, full example hint debt, hint debt surviving `reset all` and restore, and loss-relief easing.

Run these commands from the repository root (or omit the prefix when already inside `pkgs/id/apps/battery-pack-calc/`):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/battery-pack-calc/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/battery-pack-calc/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/battery-pack-calc/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/battery-pack-calc/stdio/build.sh
```
