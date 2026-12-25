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

Alongside `plan`, the app accepts `example` (loads the worked example above), `help` (prints usage), and `reset` (forfeits any challenge run but **keeps the current plan**). Tray buttons adjust the current plan: `more-seeds` (+50 seeds), `fresh` (+5% viability, packet a year younger), `earlier` (sow 2 weeks earlier), and `hasten` (maturity 5 days sooner). Verbs are case-insensitive, with aliases `start`/`play` (challenge), `bank` (next), `clue` (hint), `more` (more-seeds), and `sow` (plan). Commands must be single-line and at most 160 UTF-8 bytes; unknown commands, wrong argument counts, and out-of-range values explain themselves and leave state (and the challenge move count) unchanged. The view declares a verbatim button row, `Buttons: [challenge] [example] [more-seeds] [fresh] [earlier] [hasten] [hint] [next] [help] [reset]`, whose labels are exact arg-less typed commands.

## Challenge

Type `challenge` for a deterministic 3-round goal loop with a live score in the view. Starting clears the tray, so a plan loaded beforehand can never be banked without playing. Each round allows **6 moves**; `plan`, `example`, the tray buttons, and `hint` each spend one, a premature `next` costs 10 points and a move, and running out of moves with the goal unmet loses the run on the spot. `hint` costs 15 points plus its move, so it never refunds itself. `next` banks 100/150/200 points minus 10 per extra move (minimum 25) and advances to a harder round with the tray carried over. Seed budgets and real-packet floors stop max-number plans from winning by brute force:

1. **Round 1 (100 pts):** 40+ expected seedlings, 80%+ viability, 6+ weeks indoors, at most 60 seeds.
2. **Round 2 (150 pts):** 90+ seedlings, 90%+ viability, germination 5–7 days, maturity 55–70 days, at most 110 seeds.
3. **Round 3 (200 pts):** 180+ seedlings, 95%+ viability, 10+ weeks indoors, maturity 55–60 days, packet age 1 year or less, at most 220 seeds.

Every failed move names the exact missing goal clauses and moves left; viability under 60% or two moves left raises a `DANGER` warning. Finishing round 3 wins at 200+ with a grade: **S** (400+), **A** (300+), **B** (200+), or **C** (under 200, a loss — type `challenge` to retry). A button-only winning run is `challenge`, `example`, `next`, `more-seeds`, `fresh`, `next`, `more-seeds`, `more-seeds`, `fresh`, `earlier`, `hasten`, `next` for 400 points and grade S; the typed known-good run is the worked example, then `plan 2026-04-15 8 7 65 100 90 2`, then `plan 2026-04-15 10 7 60 200 95 1`, typing `next` after each, for 450 points and grade S. Six premature `next` presses lose at 0 points.

Snapshots stay backward compatible: idle snapshots are empty and a plain plan snapshots as the legacy canonical `plan …` command, byte-identical to before; challenge state is appended additively as `challenge ROUND SCORE ATTEMPTS ROUND-ATTEMPTS DONE` (or stands alone before any plan is entered). Restore validates that the fields describe a run that could actually have been played (per-round score caps, 5-point score steps, tray/attempt consistency, early finishes only as out-of-moves losses), so forged grades fall back to idle while legacy snapshots still restore.

`core/App.roc` enforces these whole-number bounds:

- `LAST-FROST`: `YYYY-MM-DD` (proleptic Gregorian calendar)
- `WEEKS`: `0–52`
- `GERMINATION-DAYS`: `0–180`
- `MATURITY-DAYS`: `0–365`
- `SEEDS`: `1–100000`
- `VIABILITY-PERCENT`: `0–100`
- `SEED-AGE-YEARS`: `0–50`

## Manifest & Adapters

`app.toml` declares app ID `seed-germination-planner` (`version = "0.1.0"`), program `kind = "roc-world"` (`source = "program/"`), web adapter route `/seed-germination-planner` (`mode = "adapter"`, `wasm_bundle = "web/seed-germination-planner-web.wasm"`), `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, and supported platforms `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`.

Source layout: `core/` (`App.roc`, `main.roc`), `program/` (`main.roc`, `build.sh`), `stdio/` (`main.roc`, `build.sh`), and `web/` (`main.roc`, `build.sh`).
