# Power Cost

[Open Power Cost](https://id-launchpad.developing-today.workers.dev/try/#power-cost) or enter `power 1500 4 30 16.5`. An appliance averaging 1,500 watts for four hours a day uses 6 kWh per day. Over 30 days that is 180 kWh, costing $29.70 at 16.5 cents per kWh.

Enter average watts while running (0.1–99999.9), decimal hours per day (0–24, up to two decimal places), whole days (1–366) and cents per kWh (0–999.999). Enter 1.5 hours for 90 minutes. The app rounds displayed energy to thousandths of a kWh and costs to cents after multiplying the full unrounded energy by a flat rate. Fixed charges and taxes are separate.

Use `example` for the sample or `reset` to clear it. Saved inputs restore the last valid calculation. The same local Roc program runs in the browser, world and line hosts.

Workspace commands (powered by `id-utility-kit`): `preset save <name>`, `preset load <name>`, `preset del <name>`, `presets`, `history`, `history clear`, `pin a`, `pin b`, `compare`, `undo`, `redo`, and `export csv|md|json|graph`.

## Platforms and build

`app.toml` (`id = "power-cost"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, web route `/power-cost`) declares `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` with `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, and `wasm_bundle = "web/power-cost-web.wasm"`. In `core/App.roc`, `wants = |_model| "{}"` (no runtime capability subscriptions or requests) and defines 30 `expect` checks.

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
