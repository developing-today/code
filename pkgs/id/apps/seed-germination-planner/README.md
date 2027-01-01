# Seed Germination Planner

A pure Roc utility that plans indoor sowing from the last-frost date and estimates the expected seedling count from the packet's current viability.

## Command

```text
plan LAST-FROST WEEKS GERMINATION-DAYS MATURITY-DAYS SEEDS VIABILITY-PERCENT SEED-AGE-YEARS
```

Worked example:

```text
plan 2026-04-15 8 7 65 50 85 2
```

The planner reports an indoor sow date of **2026-02-18**, expected germination on **2026-02-25**, and approximate maturity on **2026-06-19**. Fifty seeds at 85% current viability round to **43 expected seedlings**. Viability is entered as the gardener's current packet estimate; seed age is recorded with the plan because longevity varies by species and storage conditions.

Dates use the proleptic Gregorian calendar. Input is validated; malformed dates and out-of-range values leave the last valid plan unchanged. Snapshot/restore uses the same canonical `plan` command.

## Interactive Commands & Input Limits

Alongside `plan`, the app accepts `example` (loads the worked example above), `help` (prints usage), and `reset` (forfeits any challenge run but **keeps the current plan** and any penalty debt; resetting a live run at score 0 adds 10 points of debt per move already spent this round, so wasted moves and hint information cannot be laundered into a full-price retry, while a run holding a banked score forfeits that score instead). Tray buttons adjust the current plan: `more-seeds` (+50 seeds), `fresh` (+5% viability, packet a year younger), `earlier` (sow 2 weeks earlier), and `hasten` (maturity 5 days sooner). Verbs are case-insensitive, with aliases `start`/`play` (challenge), `bank` (next), `clue` (hint), `more` (more-seeds), and `sow` (plan). Commands must be single-line and at most 160 UTF-8 bytes; unknown commands, wrong argument counts (including extra arguments to arg-less verbs), and out-of-range values explain themselves and leave state (and the challenge move count) unchanged. The view declares a verbatim, state-aware `Buttons:` row whose labels are exact arg-less typed commands for the current phase only — e.g. `Buttons: [challenge] [example] [help]` when idle with no plan, `Buttons: [example] [hint] [next] [help] [reset]` on a fresh challenge tray, the full tray row during a round, and `Buttons: [challenge] [example] [help] [reset]` after a finished run — so the button deck, text box, and terminal all accept the same commands and no button is dead in its phase: a tray button at its cap or over the round seed budget, a `hint`/`next` refused at the debt cap, and every move button once the sixth move has met the target (leaving `Buttons: [next] [help] [reset]`) are omitted rather than listed dead.

## Challenge

Type `challenge` for a 3-round goal loop with live score, `GOAL:`, and `DANGER:` lines in the view. The host seed picks the goal variant: seed 0 (and every multiple of 3) is the legacy set below, seed 1 needs 10 indoor weeks in round 1, and seed 2 needs 90% viability in round 1, maturity 55–60 days in round 2, and 12 indoor weeks in round 3 — so a memorised sequence is not enough, though every variant is button-winnable by reading the goal/status lines. Starting clears the tray, so a plan loaded beforehand can never be banked without playing. Each round allows **6 moves**; `plan`, `example`, the tray buttons, and `hint` each spend one, a premature `next` costs 10 points and a move, and running out of moves with the goal unmet loses the run on the spot. `hint` costs 15 points plus its move and only explains which buttons move which clause, never an exact winning sequence. Penalties the score cannot pay are **not floored away**: they become debt (capped at 90; `hint` and premature `next` are both refused once debt reaches 60 until a bank repays it, so the cap cannot be farmed for free penalties), repaid from the next bank and kept across `reset`, retry, and snapshot/restore. `next` banks 100/150/200 points minus 10 per extra move (minimum 25, before debt repayment) and advances to a harder round with the tray carried over. Editing the tray after a finished run clears that run (debt kept), so a final score can never be snapshotted over a tray that did not earn it. Seed budgets and real-packet floors stop max-number plans from winning by brute force:

1. **Round 1 (100 pts):** 40+ expected seedlings, 80%+ viability, 6+ weeks indoors, at most 60 seeds.
2. **Round 2 (150 pts):** 90+ seedlings, 90%+ viability, germination 5–7 days, maturity 55–70 days, at most 110 seeds.
3. **Round 3 (200 pts):** 180+ seedlings, 95%+ viability, 10+ weeks indoors, maturity 55–60 days, packet age 1 year or less, at most 220 seeds.

Every failed move names the exact missing goal clauses and moves left; viability under 60% or two moves left raises a `DANGER` warning. Banking round 3 wins at 200+; merely holding 200+ points after running out of moves in round 3 is a loss with a high grade, never a win by score alone. The next run is never an identical replay: a win rotates the goal variant to the next set and a loss eases it one step toward the legacy variant 0, applied exactly once however the finished run is cleared (retry, `reset`, or editing the tray), and deliberate losses still carry their debt. Grades span **S** (400+), **A** (300+), **B** (200+), **C** (125+), **D** (75+), **E** (25+), and **F** (under 25), and every band is reachable in a finished run (banking rounds, then failing, grades lower than banking all three). Both a button-only win and a button-only loss are feasible in every variant: the tray buttons carry a tray up the escalating rounds, while six premature `next` presses lose at 0 points with 60 points of debt kept for the retry.

Snapshots stay backward compatible: idle snapshots are empty and a plain plan snapshots as the legacy canonical `plan …` command, byte-identical to before; challenge state is appended additively as `challenge ROUND SCORE ATTEMPTS ROUND-ATTEMPTS DONE` (or stands alone before any plan is entered), with `DEBT VARIANT` tokens appended only when either is nonzero, so legacy snapshots restore with debt 0 and variant 0. Restore validates that the fields describe a run that could actually have been played (per-round score caps, 5-point score/debt steps, debt only at score 0 and capped, variant 0–2, at most 6 moves in the current round with total attempts fitting the rounds played, a surviving 6-move round must meet its target, a score past 250 must sit on a tray meeting round 3, tray/attempt consistency including a live round 2/3 tray with no moves spent meeting the previous round's target it was carried over from, early finishes only as out-of-moves losses except a finished round 3 with moves to spare sitting on a tray that meets round 3), so forged grades fall back to idle while legacy snapshots still restore.

`core/App.roc` enforces these whole-number bounds:

- `LAST-FROST`: `YYYY-MM-DD` (proleptic Gregorian calendar)
- `WEEKS`: `0–52`
- `GERMINATION-DAYS`: `0–180`
- `MATURITY-DAYS`: `0–365`
- `SEEDS`: `1–100000`
- `VIABILITY-PERCENT`: `0–100`
- `SEED-AGE-YEARS`: `0–50`

## Manifest & Adapters

`app.toml` declares app ID `seed-germination-planner` (`name = "Seed Germination Planner"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`), program `kind = "roc-world"` (`source = "program/"`), web adapter route `/seed-germination-planner` (`mode = "adapter"`, `wasm_bundle = "web/seed-germination-planner-web.wasm"`), `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []` (`core/App.roc` defines `wants = |_model| "{}"` and 206 inline `expect` tests), and supported platforms `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`.

Source layout: `core/` (`App.roc`, `main.roc`), `program/` (`main.roc`, `build.sh`), `stdio/` (`main.roc`, `build.sh`), and `web/` (`main.roc`, `build.sh`).

## Manifest Drift Audit

Line-by-line audit of [`app.toml`](app.toml) against [`core/App.roc`](core/App.roc) (1,282 lines), platform entrypoints (`program/main.roc`, `web/main.roc`, `stdio/main.roc`), and build scripts (`program/build.sh`, `web/build.sh`, `stdio/build.sh`) at base commit `1642f2d48bf5` confirms **zero manifest/source drift**:

- **Identity & routing:** `id = "seed-germination-planner"`, `name = "Seed Germination Planner"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/seed-germination-planner"`.
- **Platforms & bundle:** `supported` matches all 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface = "semantic"`, `line_mode = true`, and `wasm_bundle = "web/seed-germination-planner-web.wasm"` matches `web/build.sh`.
- **Purity, capabilities & source anchors:** `purity = "pure"` and `permissions = []` match `wants = |_model| "{}"` (`core/App.roc:89-90`), with `App.program` (`18`), `App.stdio_program` (`25`), `title` / `app_id` (`59-60`), `layout` (`163-164`), `records` (`173-174`), `snapshot` (`800`), `restore` (`872`), and `206` inline `expect` checks (`893-1276`).
- **Census verification:** Run `python3 -I pkgs/id/scripts/roc_app_census.py --check --app seed-germination-planner` alongside `roc test pkgs/id/apps/seed-germination-planner/core/main.roc`.
