# Body Metrics Calculator

Enter `bmi 70 175` for weight in kilograms and height in centimetres: 70 / 1.75^2 = 22.857, displayed as BMI 22.9, in the healthy range (18.5 to 24.9). Enter `bmr m 70 175 30` for a Mifflin-St Jeor basal metabolic rate: for a 30-year-old man at 70 kg and 175 cm the steps are 10 x 70 + 6.25 x 175 - 5 x 30 + 5 = 1648.75, displayed 1649 kcal/day; the women's constant (-161 instead of +5) gives 1482.75, displayed 1483. Enter `tdee m 70 175 30 moderate` to multiply the BMR by an activity factor (sedentary 1.2, light 1.375, moderate 1.55, active 1.725, athlete 1.9): 1648.75 x 1.55 = 2555.6, displayed 2556 kcal/day.

Every result carries the caveat in plain language: these are population estimates, not medical advice. All arithmetic is exact integer arithmetic (tenths of a kilogram, hundredths of a kilocalorie), rounded once at display. Invalid entries leave the previous result intact — including combinations inside the per-field ranges whose Mifflin-St Jeor result would not be positive (for example `bmr f 0.1 50 120`), which are refused rather than underflowing. Commands, sex (`m`/`f`, also `male`/`female`) and activity level are case-insensitive and are stored in canonical lowercase form.

## Challenge mode

Type `play` (or `start` / `begin`) for a 6-round estimation arcade: two BMI rounds, two BMR rounds, then two TDEE rounds, with shrinking tolerance (within 2 BMI points, then about 10%, 5%, 5% and 3% of the kcal answer). The rounds are a fixed, deterministic curriculum — the seed does not vary them, and the score resets every campaign, so replays cannot farm a persistent total. Guess a whole number from 1 to 10000 with `guess 23` or just `23` (implausible guesses use no try). You have 3 lives and 3 tries per round; a wrong guess says whether to aim higher or lower, running out of tries costs a life, and losing all 3 lives ends the game and reveals the answer. The panel and `score` show `DANGER` on the last life and/or last try, and round 6 is announced as the final round. A correct guess awards 100 points per round level plus a streak bonus of 10 per consecutive clear beyond the first, minus 15 per hint; a flawless run scores 100 + 200 + 310 + 420 + 530 + 640 = 2200. `hint` (or `clue`) gives up to 2 hints per round — first the formula, then a range — at 15 points each, never refunded. `undo` only takes back a correct guess that advanced a round: wrong guesses and hints reveal information, so undoing them would refund tries/hints for knowledge already seen (and allow guess-undo-guess probing), and undo never resurrects a won, lost or quit campaign after an answer has been revealed. There is no `skip`/`pass` — skipping would reveal the answer for free, so it is refused with an explanation. `score` (or `status`) shows your standing. `quit` (or `stop` / `exit` / `leave` / `give up`) mid-round is two-step: the first `quit` warns that campaign progress will be lost, any other command cancels, and a second consecutive `quit` leaves (the score line stays up); quitting after a win or loss is immediate. `next` (or `again`) starts a fresh campaign after a win or loss and is refused mid-round. The panel always ends with the button row `[Play] [Guess] [Hint] [Undo] [Next] [Quit] [Reset]`; the capitalised button labels and typed commands work in any case, and a bare `Guess` prompts for the number.

While a round is running the calculator is paused and its previous result is hidden from the panel (it is kept in the model/snapshot and reappears afterwards): `bmi`, `bmr`, `tdee` and `example` are refused so you cannot compute — or simply read off — the answer with the tool. When no challenge is running the calculator behaves exactly as before. Challenge figures are population estimates only, not medical advice.

## Manifest & Capabilities (`app.toml`)

- **App ID / Version:** `body-metrics-calc` (`name = "Body Metrics Calculator"`, `version = "0.1.0"`)
- **Genres:** `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`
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
- `guess <whole number 1-10000>` (or a bare whole number while playing; bare `guess` prompts for the number): estimates the current round's answer.
- `hint` / `clue`: up to 2 hints per round, 15 points each, never refunded. `undo`: takes back only a correct guess that advanced a round. `skip` / `pass`: refused (no free reveal).
- `score` / `status`: shows challenge standing, including `DANGER` warnings. `quit` (twice mid-round; also `stop` / `exit` / `leave` / `give up`): leaves the challenge and re-enables the calculator.
- `help` / `reset`: shows command usage or clears back to `init(0)` — reset clears both the calculator result and any challenge, so use `quit` to leave a challenge while keeping the calculator result.
- Single-word commands reject extra words (`hint please` uses no hint) instead of acting silently.

- **`records`:** exported via `Panel.records(panel(model))`.
- **`snapshot` / `restore`:** with no challenge started (all game fields at their defaults), `snapshot` keeps the legacy format: `""` when empty, or the space-joined validated input tokens (`bmi ...`, `bmr ...`, or `tdee ...`), and `restore` replays any string starting with `"bmi "`, `"bmr "`, or `"tdee "` through `update(init(0), 1, text)`, falling back to `init(0)` otherwise. Any non-default challenge state appends ` |game ` plus fifteen numbers (level, score, lives, tries, hints, streak, status, the seven undo-mirror fields, and the undo flag as 1/0); `restore` validates reachable-state consistency (a playing state has a round/life/try, a win is round 6 with tries/hints reset, a loss has no lives/tries/streak, scores are capped at what the cleared rounds can have awarded, and a live undo mirror is the playing state at this round or the one before), rebuilds the calculator part the legacy way, re-shows any already-paid hints, and falls back to `init(0)` on malformed or tampered input. A pending quit confirmation is not snapshotted, so restoring cancels it.

## Hosts and checks

`core/App.roc` includes 61 `expect` tests covering BMI/BMR/TDEE formulas, range and positive-BMR validation, snapshot round-trips (legacy, playing, won, lost, quit, paid-hint), tampered-snapshot rejection, and the challenge mode (a flawless 2200-point win and the 9-wrong-guess loss, both followed by `next`; hint cost with no undo refund; no wrong-guess probing or post-loss resurrection via undo; calculator lockout with the prior result hidden; two-step quit; skip refusal; case-insensitive buttons/aliases; `DANGER` and final-round escalation).

Run these commands from the repository root (or omit the prefix when already inside `pkgs/id/apps/body-metrics-calc/`):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/body-metrics-calc/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/body-metrics-calc/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/body-metrics-calc/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/body-metrics-calc/stdio/build.sh
```

## Manifest metadata

`app.toml` declares `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` at route `/body-metrics-calc` with `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, and `wasm_bundle = "web/body-metrics-calc-web.wasm"`.

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`App.program`) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`App.program`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`App.stdio_program`) targeting the native `x64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
