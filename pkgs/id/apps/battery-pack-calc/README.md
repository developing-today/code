# Battery Pack Calculator

Enter `pack 3.7 3.0 4 2` to size a 4S2P pack built from 3.7 V, 3.0 Ah cells: 8 cells giving 14.8 V, 6.0 Ah and 88.8 Wh. Add a fifth number for the cells' discharge rate, such as `pack 3.7 3.0 4 2 10`, to see the maximum continuous current (60.0 A at 10 C for that pack).

Cell voltage runs from 0.10 to 99.99 volts and capacity from 0.01 to 999.99 amp-hours, each with at most two decimal places. Series and parallel counts run from 1 to 99, and the optional discharge rate from 0.1 to 50.0 C. All arithmetic is exact integer arithmetic on hundredths, so pack energy never drifts. Invalid entries leave the previous pack intact, and packs with more than one cell carry the matched-cell warning: the weakest cell in a series or parallel group limits the whole pack, so cells should come from the same batch with the same age and state of charge.

## Manifest & Capabilities (`app.toml`)

- **App ID / Version:** `battery-pack-calc` (`0.1.0`)
- **Program:** `kind = "roc-world"`, `source = "program/"`
- **Web interface:** `mode = "adapter"`, `route = "/battery-pack-calc"`
- **WASM bundle:** `web/battery-pack-calc-web.wasm`
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface / input:** `default_surface = "semantic"`, `line_mode = true`
- **Purity & permissions:** `purity = "pure"`, `permissions = []`
- **Runtime `wants` (`core/App.roc`):** emits `{}`.

## Commands, Records & Snapshots

Inputs are single-line commands capped at `160` UTF-8 bytes (`Commands.read(raw, 160)`):

- `pack <cell_v> <cell_ah> <series> <parallel> [crate]`: compute pack totals (and optional continuous current limit).
- `example`: load the worked `pack 3.7 3.0 4 2` example.
- `help`: show command usage and parameter order.
- `reset`: clear the current pack back to `init(0)`.

- **`records`:** exported via `Panel.records(panel(model))`.
- **`snapshot` / `restore`:** `snapshot` returns `""` when no pack is set (`series == 0`), or the canonical plain-text `pack <cell_v> <cell_ah> <series> <parallel>[ <crate>]` command string. `restore` replays any string starting with `"pack "` through `update(init(0), 1, text)` and falls back to `init(0)` otherwise.

## Hosts and checks

`core/App.roc` includes 13 `expect` tests covering the 4S2P worked example, C-rate current, typed error preservation, and snapshot/restore round-trips.

Run these commands from the repository root (or omit the prefix when already inside `pkgs/id/apps/battery-pack-calc/`):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/battery-pack-calc/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/battery-pack-calc/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/battery-pack-calc/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/battery-pack-calc/stdio/build.sh
```

## Manifest metadata

`app.toml` declares `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` at route `/battery-pack-calc` with `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, and `wasm_bundle = "web/battery-pack-calc-web.wasm"`.
