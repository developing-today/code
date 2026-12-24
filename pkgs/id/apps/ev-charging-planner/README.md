# EV Charging Time & Cost Planner

Enter `charge 60 20 80 7.4 30 5` for a 60 kWh battery charged from 20% to 80% on a 7.4 kW charger at 30 cents per kWh in a car using 5 km per kWh. The session needs 36.0 kWh, takes 36 / 7.4 = 4.86 hours at full power (displayed 4.9 h, 4 h 52 min), and costs 36 x 30 = 1080 cents ($10.80). Per 100 km the car uses 20.0 kWh, costing $6.00. Sessions ending at or above 80% carry the taper note: most chargers slow down near full, so real time may be longer.

This app is distinct from power-cost, which prices a household appliance over a billing period and models no battery or state-of-charge window. All arithmetic is exact integer arithmetic (tenths of a kWh and of a kW, whole cents), rounded once at display. Invalid entries leave the previous result intact.

Workspace commands (powered by `id-utility-kit`): `preset save <name>`, `preset load <name>`, `preset del <name>`, `preset defaults` (featured presets: `home-l2`, `garage-11kw`, `dc-fast`), `presets`, `history`, `history clear`, `pin a [seq]`, `pin b [seq]`, `pins clear`, `compare`, `undo`, `redo`, `ascii` (escape-free `<= 78`-column view), and `export csv|md|json|graph`.

Circuit-model helpers (powered by `id-circuits` `Runtime`): `need <minutes> <kw> [eff_pct]` (`Runtime.energy_for`) and `charger <kwh> <minutes> [eff_pct]` (`Runtime.load_for`).

## Hosts and checks

Use `example` to try it and `reset` to start over. Each host uses the same pure Roc program and requests no permissions. A host can save the canonical snapshot string (`charge <kwh> <from> <to> <kw> <tariff> <eff>`); malformed snapshots fall back cleanly to the initial state.

Run these commands in the pinned ID build environment on a Fleet runner, starting in this app's directory.

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

## Manifest Metadata (`app.toml`)

- **App ID & Route:** `ev-charging-planner` (`version = "0.1.0"`, `[program] kind = "roc-world"`, `source = "program/"`, web adapter route `/ev-charging-planner`, `wasm_bundle = "web/ev-charging-planner-web.wasm"`).
- **Supported Platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`).
- **Purity, Wants & Tests:** `purity = "pure"`, `permissions = []` (`core/App.roc` returns `wants = |_model| "{}"` and includes 24 inline `expect` tests).
