# Body Metrics Calculator

Enter `bmi 70 175` for weight in kilograms and height in centimetres: 70 / 1.75^2 = 22.857, displayed as BMI 22.9, in the healthy range (18.5 to 24.9). Enter `bmr m 70 175 30` for a Mifflin-St Jeor basal metabolic rate: for a 30-year-old man at 70 kg and 175 cm the steps are 10 x 70 + 6.25 x 175 - 5 x 30 + 5 = 1648.75, displayed 1649 kcal/day; the women's constant (-161 instead of +5) gives 1482.75, displayed 1483. Enter `tdee m 70 175 30 moderate` to multiply the BMR by an activity factor (sedentary 1.2, light 1.375, moderate 1.55, active 1.725, athlete 1.9): 1648.75 x 1.55 = 2555.6, displayed 2556 kcal/day.

Every result carries the caveat in plain language: these are population estimates, not medical advice. All arithmetic is exact integer arithmetic (tenths of a kilogram, hundredths of a kilocalorie), rounded once at display. Invalid entries leave the previous result intact.

## Challenge mode

Type `play` (or `start` / `begin`) for a 6-round estimation arcade: two BMI rounds, two BMR rounds, then two TDEE rounds, with shrinking tolerance (within 2 BMI points, then about 10%, 5%, 5% and 3% of the kcal answer). Guess a whole number with `guess 23` or just `23`. You have 3 lives and 3 tries per round; a wrong guess says whether to aim higher or lower, running out of tries costs a life, and losing all 3 lives ends the game and reveals the answer. A correct guess awards 100 points per round level plus a streak bonus of 10 per consecutive clear beyond the first, minus 15 per hint; a flawless run scores 100 + 200 + 310 + 420 + 530 + 640 = 2200. `hint` (or `clue`) gives up to 2 hints per round — first the formula, then a range — at 15 points each. `undo` takes back one guess or hint, `score` shows your standing, `quit` leaves the challenge (the score line stays up), and `next` (or `again`) starts a fresh campaign after a win or loss. The panel always ends with the button row `[Play] [Guess] [Hint] [Undo] [Next] [Quit] [Reset]`.

While a round is running the calculator is paused: `bmi`, `bmr`, `tdee` and `example` are refused so you cannot compute the answer with the tool — guess, hint, undo or quit first. When no challenge is running the calculator behaves exactly as before. Challenge figures are population estimates only, not medical advice.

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
- `example`: loads `bmi 70 175` (refused while a challenge round is running).
- `play` / `start` / `begin` / `next` / `again`: starts the 6-round challenge (refused mid-round).
- `guess <whole number>` (or a bare whole number while playing): estimates the current round's answer.
- `hint` / `clue`: up to 2 hints per round, 15 points each. `undo`: takes back one guess or hint.
- `score`: shows challenge standing. `quit`: leaves the challenge and re-enables the calculator.
- `help` / `reset`: shows command usage or clears back to `init(0)` (reset also clears any challenge).

- **`records`:** exported via `Panel.records(panel(model))`.
- **`snapshot` / `restore`:** with no challenge started, `snapshot` keeps the legacy format: `""` when empty, or the space-joined validated input tokens (`bmi ...`, `bmr ...`, or `tdee ...`), and `restore` replays any string starting with `"bmi "`, `"bmr "`, or `"tdee "` through `update(init(0), 1, text)`, falling back to `init(0)` otherwise. A challenge state appends ` |game ` plus fifteen numbers (level, score, lives, tries, hints, streak, status, the seven undo-mirror fields, and the undo flag as 1/0); `restore` validates their ranges, rebuilds the calculator part the legacy way, and falls back to `init(0)` on malformed input.

## Hosts and checks

`core/App.roc` includes 33 `expect` tests covering BMI/BMR/TDEE formulas, range validation, snapshot round-trips, and the challenge mode (a flawless 2200-point win, hint cost, undo, calculator lockout, quit/next, and the 9-wrong-guess loss).

Run these commands from the repository root (or omit the prefix when already inside `pkgs/id/apps/body-metrics-calc/`):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/body-metrics-calc/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/body-metrics-calc/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/body-metrics-calc/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/body-metrics-calc/stdio/build.sh
```

## Manifest metadata

`app.toml` declares `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` at route `/body-metrics-calc` with `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, and `wasm_bundle = "web/body-metrics-calc-web.wasm"`.
