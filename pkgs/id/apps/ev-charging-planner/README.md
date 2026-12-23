# EV Charging Time & Cost Planner

Enter `charge 60 20 80 7.4 30 5` for a 60 kWh battery charged from 20% to 80% on a 7.4 kW charger at 30 cents per kWh in a car using 5 km per kWh. The session needs 36.0 kWh, takes 36 / 7.4 = 4.86 hours at full power (displayed `4.9 h`, `4 h 52 min`), and costs 36 x 30 = 1080 cents (`$10.80`). Per 100 km the car uses 20.0 kWh, costing `$6.00`. Sessions ending at or above 80% carry the taper note: most chargers slow down near full, so real time may be longer.

This app is distinct from `power-cost`, which prices a household appliance over a billing period and models no battery or state-of-charge window.

## Commands and input bounds

Single-line commands are capped at 400 UTF-8 bytes; multiline input is rejected. Invalid entries leave the previous result intact.

- `charge <battery-kWh> <from-%> <to-%> <charger-kW> <tariff-cents> <km-per-kWh>` — compute session energy, time, cost, and per-100-km figures.
  - `battery-kWh`: above `0` and at most `1000` kWh (up to 1 decimal place).
  - `from-%`, `to-%`: whole numbers from `0` to `100`, with `from-% < to-%`.
  - `charger-kW`: above `0` kW (up to 1 decimal place).
  - `tariff-cents`: whole cents from `0` to `10000` per kWh.
  - `km-per-kWh`: above `0` km/kWh (up to 1 decimal place).
- `example` — run `charge 60 20 80 7.4 30 5`.
- `help` — show command usage.
- `reset` — clear the current plan.

## Arithmetic and snapshots

All calculations use integer arithmetic (tenths of a kWh, tenths of a kW, tenths of a km/kWh, and whole cents): `energy_tenths` (`battery * (to - from) / 100`) and `per100_tenths` (`10000 / efficiency`) use truncating integer division, while minutes, displayed hours (in tenths), session cost (cents), and cost per 100 km (cents) round half-up.

`snapshot` saves the last valid `charge ...` command in plain text; `restore` replays commands starting with `charge ` and falls back to a fresh session otherwise.

## Hosts and checks

Declared in `app.toml`: web route `/ev-charging-planner`, semantic default surface (`line_mode = true`), `purity = "pure"`, `permissions = []`, and supported hosts `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`.

Run these commands in the pinned ID build environment on a Fleet runner, starting in this app's directory.

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
