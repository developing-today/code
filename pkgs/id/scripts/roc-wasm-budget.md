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
