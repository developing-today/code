# Roof Pitch & Rafter Length Calculator

Enter `pitch 6 12` for a rise over a run: a 6:12 pitch is 26.57 degrees and a 50.0% grade. The angle is computed by integer CORDIC vectoring in microdegrees — no floating point anywhere — and matches published pitch tables (12:12 is exactly 45.00 degrees).

Enter `rafter 6 12 2` to add a horizontal overhang: the slope length per unit run is sqrt(6^2 + 12^2) = 13.4164 (integer Newton square root), so the rafter covering run 12 plus overhang 2 is 14 * 13.4164 / 12 = 15.65. Enter `area 15.65 10 10` for material area: a 15.65 slope length over a 10 building length is 156.50 square units, and with 10% waste, 172.15. All arithmetic is exact integer arithmetic, rounded once at display. Invalid entries leave the previous result intact.

## Hosts and checks

Use `example` to try it and `reset` to start over. Each host uses the same pure Roc program (`id = "roof-pitch-calc"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program]` `kind = "roc-world"` / `source = "program/"`, `purity = "pure"`, `permissions = []`, `wants = |_model| "{}"`) across all eight declared platforms in `app.toml`: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`, with `default_surface = "semantic"`, `line_mode = true`, web adapter route `/roof-pitch-calc` (`mode = "adapter"`), and `wasm_bundle = "web/roof-pitch-calc-web.wasm"`. A host can save the snapshot string, which contains the original inputs in plain text.

Run these commands in the pinned ID build environment on a Fleet runner, starting in this app's directory.

```sh
roc test core/main.roc        # 13 expect checks in core/App.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
