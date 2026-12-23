# Stitch & Row Counter

Track row and stitch counts with buttons or the line commands `row` and `stitch`. Set a repeat size with `counter 8`; each eighth row shows a repeat reminder, and `repeat 3` advances three complete repeats.

Enter a square swatch gauge in millimetres with `gauge <stitches> <rows> <swatch-mm> <panel-width-mm> <panel-height-mm>`. For example, `gauge 20 10 100 500 500` means 20 stitches and 10 rows over a 100 mm swatch. A 500 mm panel needs 100 stitches across and 50 rows high.

Measurements are whole millimetres and counts are whole numbers. Estimated counts round to the nearest stitch or row, with exact half values rounded up. The current gauge and counter are saved together and restore to the same visible result. `example` loads the 20-stitch gauge and completes three 8-row repeats; `reset` clears them.

## Platforms and build

`app.toml` declares `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` at route `/stitch-row-counter` with `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, and `wasm_bundle = "web/stitch-row-counter-web.wasm"`.

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test core/main.roc
bash web/build.sh
bash verify.sh
```
