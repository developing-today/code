# UPS Runtime

Estimate how long a UPS or battery bank keeps a load running. A 1000 Wh battery feeding a 200 W load through an 85% efficient inverter, discharged to 80% depth, runs about 3 h 24 min (3.4 hours): 1000 × 0.85 × 0.80 = 680 Wh usable, divided by 200 W. The panel also shows the usable energy and the runtime at half, one and a half, double and triple the load.

Enter `runtime 1000 200 85 80` on the line-based host. Efficiency and depth of discharge are optional and default to 85 and 80 percent, so `runtime 1000 200` gives the same answer. The `example`, `help` and `reset` commands work across hosts.

Enter battery capacity in watt-hours (volts times amp-hours) from 0.1 to 999999.9, the load in watts from 0.01 to 999999.99, and efficiency and depth of discharge above 0 and up to 100 percent with one decimal. All arithmetic is in integers and each runtime is rounded once, half up, to the minute. The estimate assumes a steady load; real batteries deliver less under heavy loads, in the cold and as they age. It makes no network requests. Commands are single-line and capped at 160 UTF-8 bytes (`core/App.roc`).

## Platforms, build, and test

Per `app.toml`, this pure, permission-free app (`purity = "pure"`, `permissions = []`, `default_surface = "semantic"`, `line_mode = true`, web adapter route `/ups-runtime`) targets `roc-world`, `roc-web-wasm`, and `roc-stdio` from the shared `core/App.roc` package:

```sh
roc test core/main.roc        # 30 in-source expect checks in core/App.roc
bash program/build.sh         # builds program/ups-runtime.wasm (roc-world)
bash web/build.sh             # builds web/ups-runtime-web.wasm (roc-web-wasm)
bash stdio/build.sh           # builds stdio/ups-runtime-stdio (roc-stdio)
node test-web.mjs             # BigInt differential oracle against web/ups-runtime-web.wasm
```
