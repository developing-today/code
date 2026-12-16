# Budget for optimized Roc Wasm

The opt-in gate measures the final raw Wasm bytes **after** `wasm-opt`,
strip and full Wasm validation. It does not measure gzip, HTML, assets
or load time. It checks the artifact header, not its internal validity.

From `pkgs/id` on a Fleet runner with the pinned tools:

```sh
bash apps/asteroids/web/build.sh &&
  python3 -B scripts/roc_wasm_budget.py apps/asteroids/web/asteroids-web.wasm --app asteroids/web
```

The default means strictly less than **400,000 bytes** (400 decimal KB);
400,000 itself fails. The result names the app, observed bytes and
ceiling. A smaller budget needs no reason. A higher ceiling must be
supplied with a nonempty `--override-reason` based on the measured build
and why it cannot meet the normal bound. No overrides are set here.
Exit 1 means budget failure; exit 2 means the size could not be checked
or the arguments were invalid. This helper does not replace outputs or
enable any build or deployment by default.

## Measure a named batch

After building and validating each artifact on Fleet, produce one JSON report:

```sh
python3 -B scripts/roc_wasm_budget_report.py \
  --item asteroids/web apps/asteroids/web/asteroids-web.wasm \
  --item backgammon/web apps/backgammon/web/backgammon-web.wasm
```

The report includes exactly the requested app/surface pairs, in sorted order.
It is not a complete app census or proof the artifacts came from a particular
revision; save it with the exact Fleet run. The fixed default ceiling is
exclusive, and this baseline deliberately accepts no overrides. Every input
gets a row even if another input fails. Exit 0 means all requested artifacts
fit, 1 means at least one is at or above the ceiling, and 2 means invalid
arguments or at least one unmeasurable artifact.
