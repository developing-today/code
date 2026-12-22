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
## Hosts and checks

Supports all eight declared platforms in `app.toml`: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`, using `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/seed-germination-planner-web.wasm"`, `purity = "pure"`, and `permissions = []`.

From `pkgs/id/apps/seed-germination-planner` inside the pinned ID build environment on a Fleet runner:

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
