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

Alongside `plan`, the app accepts `example` (loads the worked example above), `help` (prints usage), and `reset` (clears the current plan). Commands must be single-line and at most 160 UTF-8 bytes.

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
