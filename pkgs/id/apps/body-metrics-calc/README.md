# Body Metrics Calculator

Enter `bmi 70 175` for weight in kilograms and height in centimetres: 70 / 1.75^2 = 22.857, displayed as BMI 22.9, in the healthy range (18.5 to 24.9). Enter `bmr m 70 175 30` for a Mifflin-St Jeor basal metabolic rate: for a 30-year-old man at 70 kg and 175 cm the steps are 10 x 70 + 6.25 x 175 - 5 x 30 + 5 = 1648.75, displayed 1649 kcal/day; the women's constant (-161 instead of +5) gives 1482.75, displayed 1483. Enter `tdee m 70 175 30 moderate` to multiply the BMR by an activity factor (sedentary 1.2, light 1.375, moderate 1.55, active 1.725, athlete 1.9): 1648.75 x 1.55 = 2555.6, displayed 2556 kcal/day.

Every result carries the caveat in plain language: these are population estimates, not medical advice. All arithmetic is exact integer arithmetic (tenths of a kilogram, hundredths of a kilocalorie), rounded once at display. Invalid entries leave the previous result intact.

## Manifest & Capabilities (`app.toml`)

- **App ID / Version:** `body-metrics-calc` (`0.1.0`)
- **Program:** `kind = "roc-world"`, `source = "program/"`
- **Web interface:** `mode = "adapter"`, `route = "/body-metrics-calc"`
- **WASM bundle:** `web/body-metrics-calc-web.wasm`
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface / input:** `default_surface = "semantic"`, `line_mode = true`
- **Purity & permissions:** `purity = "pure"`, `permissions = []`
- **Runtime `wants` (`core/App.roc`):** emits `{}`.

## Commands, Bounds & Snapshots

Inputs are single-line commands capped at `400` UTF-8 bytes (`Commands.read(raw, 400)`):

- `bmi <kg> <cm>`: weight `0.1`–`1000.0 kg` (up to 1 decimal place), height `50`–`300 cm` (whole numbers).
- `bmr <m|f> <kg> <cm> <age>`: adds sex (`m` or `f`) and whole-year age `1`–`120`.
- `tdee <m|f> <kg> <cm> <age> <activity>`: adds `sedentary`, `light`, `moderate`, `active`, or `athlete`.
- `example`: loads `bmi 70 175`.
- `help` / `reset`: shows command usage or clears back to `init(0)`.

- **`records`:** exported via `Panel.records(panel(model))`.
- **`snapshot` / `restore`:** `snapshot` returns `""` when empty, or the space-joined validated input tokens (`bmi ...`, `bmr ...`, or `tdee ...`). `restore` replays any string starting with `"bmi "`, `"bmr "`, or `"tdee "` through `update(init(0), 1, text)` and falls back to `init(0)` otherwise.

## Hosts and checks

`core/App.roc` includes 13 `expect` tests covering BMI/BMR/TDEE formulas, range validation, and snapshot round-trips.

Run these commands from the repository root (or omit the prefix when already inside `pkgs/id/apps/body-metrics-calc/`):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/body-metrics-calc/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/body-metrics-calc/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/body-metrics-calc/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/body-metrics-calc/stdio/build.sh
```

## Manifest metadata

`app.toml` declares `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` at route `/body-metrics-calc` with `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, and `wasm_bundle = "web/body-metrics-calc-web.wasm"`.
