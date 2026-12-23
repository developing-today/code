# Budget for optimized Roc Wasm

The opt-in gate measures the final raw Wasm bytes **after** `wasm-opt`,
strip and full Wasm validation. It does not measure gzip, HTML, assets
or load time. It requires a regular non-symlink file beginning with the
8-byte core Wasm v1 header (`\x00asm\x01\x00\x00\x00`), not full module
validation.

From `pkgs/id` on a Fleet runner with the pinned tools:

```sh
bash apps/asteroids/web/build.sh &&
  python3 -B scripts/roc_wasm_budget.py apps/asteroids/web/asteroids-web.wasm --app asteroids/web
```

The default ceiling is strictly less than **400,000 bytes** (400 decimal KB);
400,000 itself fails. The result names the app, observed bytes and ceiling.
Use `--limit-bytes <N>` to set a custom exclusive ceiling (a positive whole
number matching `[1-9][0-9]{0,9}` and strictly greater than the 8-byte Wasm
header). A smaller budget needs no reason. A ceiling above 400,000 bytes
requires a nonempty `--override-reason` based on the measured build and why
it cannot meet the normal bound. No overrides are set here. Pass `--json` to
emit a single-line JSON object (`app`, `size_bytes`, `limit_bytes`,
`headroom_bytes`, `within_budget`, plus `override_reason` when `limit_bytes`
exceeds 400,000) to stdout when within budget or stderr when over. Exit 1
means budget failure; exit 2 means the size could not be checked or the
arguments were invalid. This helper does not replace outputs or enable any
build or deployment by default.

## Measure a named batch

After building and validating each artifact on Fleet, produce one JSON report:

```sh
python3 -B scripts/roc_wasm_budget_report.py \
  --item asteroids/web apps/asteroids/web/asteroids-web.wasm \
  --item backgammon/web apps/backgammon/web/backgammon-web.wasm
```

Each repeatable `--item APP/SURFACE ARTIFACT` entry must name a unique
`APP/SURFACE` matching `[a-z0-9][a-z0-9-]{0,79}/(?:web|program)` and a
nonempty artifact path. The report emits `"schema": 1`,
`"exclusive_limit_bytes"`, and `"items"` containing exactly the requested
app/surface pairs in sorted order (each with `app`, `bytes`, and `status` in
`within`, `over`, or `unmeasurable`). It is not a complete app census or
proof the artifacts came from a particular revision; save it with the exact
Fleet run.

The default exclusive ceiling is 400,000 bytes and can be adjusted with
`--exclusive-limit-bytes <N>` (a positive integer `> 0`). Pass `--summary`
to add a `"summary"` object with `total`, `within`, `over`, `unmeasurable`,
and `total_bytes`. Every input gets a row even if another input fails. Exit 0
means all requested artifacts fit, 1 means at least one is at or above the
ceiling, and 2 means invalid arguments or at least one unmeasurable artifact.
