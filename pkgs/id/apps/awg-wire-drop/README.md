# Wire Gauge Ampacity & Voltage-Drop Calculator

Look up a wire size and see what a run of it does at a given current.

```text
wire 12
run 15
current 10
volts 12
```

12 AWG copper is 3.31 mm² and 5.211 mΩ per metre at 20°C. Over a 15 m run at
10 A, one conductor drops 0.782 V, 6.5% of 12 V. Current goes out and back, so
the circuit as a whole drops 1.563 V, 13.0%, and the planner suggests 4 AWG to
stay within 3%.

## Manifest & Capabilities (`app.toml`)

- **App ID / Version:** `awg-wire-drop` (`0.1.0`)
- **Program:** `kind = "roc-world"`, `source = "program/"`
- **Web interface:** `mode = "adapter"`, `route = "/awg-wire-drop"`
- **WASM bundle:** `web/awg-wire-drop-web.wasm`
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Surface / input:** `default_surface = "semantic"`, `line_mode = true`
- **Purity & permissions:** `purity = "pure"`, `permissions = []`
- **Runtime `wants` (`core/App.roc`):** emits `{}`.

## Where the numbers come from

- **Resistance:** from the AWG diameter formula, or the nominal mm² area, with
  copper at 100% IACS (58 MS/m) and aluminium at 61% IACS, at 20°C. Real cable
  runs warmer and a little higher.
- **Ampacity:** NEC Table 310.16 for 30°C ambient and up to three
  current-carrying conductors, at 60°C, 75°C and 90°C insulation. Copper 14, 12
  and 10 AWG and aluminium 12 and 10 AWG also show the NEC 240.4(D) limit on the
  breaker. Metric sizes and 18 and 16 AWG have no 310.16 entry.

Check your local code before you wire anything; this is a planning aid.

## Commands & Bounds

Inputs are single-line commands capped at `512` UTF-8 bytes (`Commands.read(raw, 512)`). Defaults start at `copper`, `volts = 12 V`, `max = 3.0%`.

| Command                      | What it does                                                                                   |
| ---------------------------- | ---------------------------------------------------------------------------------------------- |
| `wire <gauge> [metal]`       | Picks a size: AWG `18` to `4/0` (`12`, `1/0`, `0000`) or metric `0.75` to `120 mm²` (`2.5mm2`). |
| `metal copper \| aluminium`  | Changes the metal (aliases: `cu`, `aluminum`, `al`).                                           |
| `run <metres>` / `run <n>ft` | Sets the one-way length (`0.1` to `300 m`, up to 3 decimal places).                            |
| `current <amps>`             | Sets the load current (`0.001` to `200 A`, up to 3 decimal places; trailing `A`/`a` optional). |
| `volts <supply>`             | Sets the supply voltage (`1` to `1000 V`, up to 3 decimal places; trailing `V`/`v` optional).  |
| `max <percent>`              | Sets the out-and-back drop limit (`0.1` to `50%`, 1 decimal place; trailing `%` optional).     |
| `example`                    | Loads the worked 12 AWG copper, 15 m, 10 A, 12 V example.                                      |
| `help` / `reset`             | Shows usage help or resets to initial defaults (`init(0)`).                                    |

## State, Records & Snapshots

- **`records`:** exported via `Panel.records(panel(model))`.
- **Snapshot (`awg-wire-drop 1`):** 9-line plain-text record (`awg-wire-drop 1`, `wire <label|none>`, `metal <copper|aluminium>`, `run <mm>`, `current <mA>`, `volts <mV>`, `max <tenths>`, `ok <0|1>`, `message <text>`). `restore` validates all fields and ranges and requires canonical round-trip equality (`snapshot(state) == text`), falling back to `init(0)` on any malformed input.

## Build & Test

`core/App.roc` includes 15 `expect` tests covering AWG/metric lookup, NEC ampacity/240.4(D) limits, input validation, and `awg-wire-drop 1` snapshot round-trips.

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/awg-wire-drop/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/awg-wire-drop/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/awg-wire-drop/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/awg-wire-drop/stdio/build.sh
node pkgs/id/apps/awg-wire-drop/test-web.mjs
```
