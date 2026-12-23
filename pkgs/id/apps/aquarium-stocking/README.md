# Aquarium Stocking & Water-Change Calculator

This first slice estimates the replacement-water volume needed for a nitrate reduction. For example, `change 75 40 20` means a 75 L tank at 40 ppm, targeting 20 ppm; with 0 ppm replacement water, the estimate is a 50% change (37.50 L).

The calculation assumes complete mixing and replacement water at 0 ppm nitrate. It is a calculation aid only, not veterinary advice or a husbandry recommendation. Check source-water readings and consult an aquatic veterinarian or qualified aquarist for animal-care decisions.

Enter `change <tank-liters> <current-ppm> <target-ppm>`. The command accepts tank volume to two decimal places (`0.01` to `1000000.00` L) and whole-number nitrate values (`current-ppm` from `1` to `1000000`, `target-ppm` from `0` to `current-ppm`). `example` runs `change 75 40 20`; `help` displays usage; `reset` clears the result.

## Bounds, Snapshot & Manifest (`app.toml`)

- **Input limits & rounding (`core/App.roc`):** Single-line inputs up to 160 UTF-8 bytes (`TooLong` and `Multiline` inputs fail closed with `ok: false`). Both the percentage reduction and replacement volume use integer half-up rounding (`(changed * 100 + current / 2) / current` and `(tank_cL * changed + current / 2) / current`).
- **Snapshot / Restore (`core/App.roc`):** `snapshot` returns `""` before a valid calculation, or `"change <tank-liters> <current-ppm> <target-ppm>"` (two decimal places on volume). `restore` replays any string starting with `"change "` via `update(init(0), 1, text)` and falls back to `init(0)` otherwise.
- **`wants` (`core/App.roc`):** Always returns `"{}"`.
- **Manifest (`app.toml`):** `id = "aquarium-stocking"`, `version = "0.1.0"`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/aquarium-stocking"`, `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/aquarium-stocking-web.wasm"`, `purity = "pure"`, `permissions = []`.
- **Inline checks:** `1` `expect` check in `core/App.roc`.
