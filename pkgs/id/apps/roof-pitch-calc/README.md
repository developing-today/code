# Roof Pitch & Rafter Length Calculator

Enter `pitch 6 12` for a rise over a run: a 6:12 pitch is 26.57 degrees and a 50.0% grade. The angle is computed by integer CORDIC vectoring in microdegrees — no floating point anywhere — and matches published pitch tables (12:12 is exactly 45.00 degrees).

Enter `rafter 6 12 2` to add a horizontal overhang: the slope length per unit run is sqrt(6^2 + 12^2) = 13.4164 (integer Newton square root), so the rafter covering run 12 plus overhang 2 is 14 * 13.4164 / 12 = 15.65. Enter `area 15.65 10 10` for material area: a 15.65 slope length over a 10 building length is 156.50 square units, and with 10% waste, 172.15. All arithmetic is exact integer arithmetic, rounded once at display.

## Validation & limits

Each command must be a single line of at most 400 UTF-8 bytes. Invalid entries leave the previous result intact.

- `pitch <rise> <run>`: whole numbers only — `rise` 0–10,000, `run` 1–10,000.
- `rafter <rise> <run> <overhang>`: whole numbers only — `rise` 0–1,000, `run` 1–1,000, `overhang` 0–1,000.
- `area <slope> <length> <waste>`: `slope` > 0 (up to 2 decimals), `length` > 0 (up to 1 decimal), whole `waste` 0–100%.

## Hosts and checks

Use `example` (runs `pitch 6 12`), `help`, or `reset` to start over. A host can save the snapshot string, which stores the last accepted `pitch`, `rafter`, or `area` command in plain text (`restore` replays valid prefixed commands and falls back to the initial state otherwise).

- **Route:** `/roof-pitch-calc` (`[interfaces.web] mode = "adapter"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & input:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/roof-pitch-calc-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`wants` emits `{}`)

Run these commands in the pinned ID build environment on a Fleet runner, starting in this app's directory.

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
