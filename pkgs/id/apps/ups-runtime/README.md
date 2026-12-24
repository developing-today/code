# UPS Runtime

Estimate how long a UPS or battery bank keeps a load running. A 1000 Wh battery feeding a 200 W load through an 85% efficient inverter, discharged to 80% depth, runs about 3 h 24 min (3.4 hours): 1000 × 0.85 × 0.80 = 680 Wh usable, divided by 200 W. The panel also shows the usable energy and the runtime at half, one and a half, double and triple the load.

Enter `runtime 1000 200 85 80` on the line-based host. Efficiency and depth of discharge are optional and default to 85 and 80 percent, so `runtime 1000 200` gives the same answer. The `example`, `help` and `reset` commands work across hosts.

Enter battery capacity in watt-hours (volts times amp-hours) from 0.1 to 999999.9, the load in watts from 0.01 to 999999.99, and efficiency and depth of discharge above 0 and up to 100 percent with one decimal. All arithmetic is in integers and each runtime is rounded once, half up, to the minute. The estimate assumes a steady load; real batteries deliver less under heavy loads, in the cold and as they age. It makes no network requests.

Workspace commands (powered by `id-utility-kit`): `ascii` (escape-free `<= 78`-column runtime curve), `preset save <name>`, `preset load <name>`, `preset del <name>`, `preset defaults` (featured presets: `router-mini`, `workstation`, `rack-2u`), `presets`, `history`, `history clear`, `pin a [seq]`, `pin b [seq]`, `pins clear`, `compare`, `undo`, `redo`, and `export csv|md|json|graph`.

Circuit-model helpers (powered by `id-circuits` `Runtime`): `size <minutes> <load_w> [eff] [dod]` (`Runtime.energy_for`), `maxload <wh> <minutes> [eff] [dod]` (`Runtime.load_for`), and `stage <min:w> [<min:w> ...]` (`Runtime.remaining_after`).

## Platforms, Build, and Test

Declared in `app.toml` (`id = "ups-runtime"`, `version = "0.1.0"`, `kind = "roc-world"`, web adapter route `/ups-runtime`, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/ups-runtime-web.wasm"`, `purity = "pure"`, `permissions = []`):

- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Wants & inline tests:** `core/App.roc` returns `wants = |_model| "{}"` and includes 41 inline `expect` tests.

Run in the pinned ID build environment from `pkgs/id/apps/ups-runtime/`:

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
node test-web.mjs
```
