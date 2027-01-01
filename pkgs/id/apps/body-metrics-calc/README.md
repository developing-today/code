# Body Metrics Calculator

Enter `bmi 70 175` for weight in kilograms and height in centimetres: 70 / 1.75^2 = 22.857, displayed as BMI 22.9, in the healthy range (18.5 to 24.9). Enter `bmr m 70 175 30` for a Mifflin-St Jeor basal metabolic rate: for a 30-year-old man at 70 kg and 175 cm the steps are 10 x 70 + 6.25 x 175 - 5 x 30 + 5 = 1648.75, displayed 1649 kcal/day; the women's constant (-161 instead of +5) gives 1482.75, displayed 1483. Enter `tdee m 70 175 30 moderate` to multiply the BMR by an activity factor (sedentary 1.2, light 1.375, moderate 1.55, active 1.725, athlete 1.9): 1648.75 x 1.55 = 2555.6, displayed 2556 kcal/day.

Every result carries the caveat in plain language: these are population estimates, not medical advice. All arithmetic is exact integer arithmetic (tenths of a kilogram, hundredths of a kilocalorie), rounded once at display. Invalid entries leave the previous result intact — including combinations inside the per-field ranges whose Mifflin-St Jeor result would not be positive (for example `bmr f 0.1 50 120`), which are refused rather than underflowing. Commands, sex (`m`/`f`, also `male`/`female`) and activity level are case-insensitive and are stored in canonical lowercase form.

## Challenge mode

The panel always shows a `GOAL:` line. Type `play` (or `start` / `begin`) for a 6-round estimation arcade: two BMI rounds, two BMR rounds, then two TDEE rounds, with shrinking tolerance (within 2 BMI points, then about 10%, 5%, 5% and 3% of the kcal answer at tier 1). The rounds are a fixed, deterministic curriculum — the seed does not vary them. Campaigns run at tiers 1-3: winning and typing `next` banks the campaign score into a persistent banked total and raises the tier (tolerance shrinks to three quarters at tier 2 and half at tier 3, minimum 1, while awards scale x1.25 / x1.5 — flawless runs score 2200, 2749 and 3300); losing and typing `next` retries the same tier with the bank kept, so losing cannot farm banked points. Guess a whole number from 1 to 10000 with `guess 23` or just `23` (implausible guesses use no try). You have 3 lives and 3 tries per round; a wrong guess says whether to aim higher or lower, running out of tries costs a life, and losing all 3 lives ends the game and reveals the answer. The panel and `score` show `DANGER` on the last life and/or last try, and round 6 is announced as the final round. A correct guess awards 100 points per round level plus a streak bonus of 10 per consecutive clear beyond the first, minus 15 per hint, scaled by tier; a flawless tier-1 run scores 100 + 200 + 310 + 420 + 530 + 640 = 2200. The win/lose screens show a score grade (S/A/B/C/D/F against the tier's flawless maximum). `hint` (or `clue`) gives up to 2 hints per round — first the formula, then a range — at 15 points each charged against the round award, so a hint is never free even at score 0, and never refunded (the charge survives losing a life). `undo` only takes back a correct guess that advanced a round: wrong guesses and hints reveal information, so undoing them would refund tries/hints for knowledge already seen (and allow guess-undo-guess probing), and undo never resurrects a won, lost or quit campaign after an answer has been revealed. There is no `skip`/`pass` — skipping would reveal the answer for free, so it is refused with an explanation. `score` (or `status`) shows your standing. `quit` (or `stop` / `exit` / `leave` / `give up`) mid-round is two-step: the first `quit` warns that campaign progress will be lost, any other command cancels, and a second consecutive `quit` leaves (the score line stays up); quitting after a loss is immediate, while quitting (or `play` / `reset`) after a win is refused with a notice so the unbanked score cannot be forfeited by accident — `next` banks it first. `next` (or `again`) banks a win into the harder tier or retries a loss at the same tier, and is refused mid-round and before any campaign finishes. `reset` clears the campaign but keeps the setup: calculator result, banked score and tier all survive. The panel always ends with the verbatim row `Buttons: [play] [guess] [hint] [undo] [score] [next] [quit] [reset] [example] [help]` (same in the semantic view and the terminal/text view, alongside the host's default example/reset/help controls); every label is the exact command, commands and aliases work in any case (truly case-insensitive, e.g. `pLaY`, `GiVe Up`), and a bare `guess` prompts for the number.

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
- **Runtime `wants` (`core/App.roc:33`):** `wants = |_model| "{}"`, conforming to [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md).

## Commands, Bounds & Snapshots

Inputs are single-line commands capped at `400` UTF-8 bytes (`Commands.read(raw, 400)`):

- `bmi <kg> <cm>`: weight `0.1`–`1000.0 kg` (up to 1 decimal place), height `50`–`300 cm` (whole numbers).
- `bmr <m|f> <kg> <cm> <age>`: adds sex (`m` or `f`) and whole-year age `1`–`120`.
- `tdee <m|f> <kg> <cm> <age> <activity>`: adds `sedentary`, `light`, `moderate`, `active`, or `athlete`.
- `example`: loads `bmi 70 175` (refused while a challenge round is running).
- `play` / `start` / `begin`: starts the 6-round challenge at the current tier (refused mid-round, and after a win/loss — use `next`). `next` / `again`: after a win, banks the score and starts the harder tier; after a loss, retries the same tier with the bank kept; refused otherwise.
- `guess <whole number 1-10000>` (or a bare whole number while playing; bare `guess` prompts for the number): estimates the current round's answer.
- `hint` / `clue`: up to 2 hints per round, 15 points each, never refunded. `undo`: takes back only a correct guess that advanced a round. `skip` / `pass`: refused (no free reveal).
- `score` / `status`: shows challenge standing, including `DANGER` warnings. `quit` (twice mid-round; also `stop` / `exit` / `leave` / `give up`): leaves the challenge and re-enables the calculator; refused after a win until `next` banks the score.
- `help` / `reset`: shows command usage, or clears the campaign while keeping the calculator setup, banked score and tier (refused after a win until `next` banks the score).
- Single-word commands reject extra words (`hint please` uses no hint) instead of acting silently.

- **`records`:** exported via `Panel.records(panel(model))`.
- **`snapshot` / `restore`:** with no challenge started (all game fields at their defaults), `snapshot` keeps the legacy format: `""` when empty, or the space-joined validated input tokens (`bmi ...`, `bmr ...`, or `tdee ...`), and `restore` replays any string starting with `"bmi "`, `"bmr "`, or `"tdee "` through `update(init(0), 1, text)`, falling back to `init(0)` otherwise. Any non-default challenge state appends `|game` plus seventeen numbers (level, score, lives, tries, hints, streak, status, the seven undo-mirror fields, the undo flag as 1/0, then banked score and tier — additive: `restore` still accepts the older fifteen-number form as banked 0, tier 1, including the legacy quit-after-win shape); `restore` validates reachable-state consistency (canonical numbers and a valid calculator part; a playing state has a round/life/try, a win is round 6 with tries/hints reset, a loss has no lives/tries/streak, an idle state is untouched or a quit campaign, scores sit between the floor and ceiling the cleared rounds can have awarded at that tier, and a live undo mirror exists only while playing at this round or the one before), rebuilds the calculator part the legacy way, re-shows any already-paid hints, and falls back to `init(0)` on malformed or tampered input. A pending quit confirmation is not snapshotted, so restoring cancels it.

## Hosts and checks

`core/App.roc` includes 73 `expect` tests covering BMI/BMR/TDEE formulas, range and positive-BMR validation, snapshot round-trips (legacy calculator-only, legacy fifteen-number, playing, won, lost, quit, paid-hint, banked/tier), tampered-snapshot rejection, and the challenge mode (a flawless 2200-point tier-1 win banked by `next` into a 2749-point tier-2 win and tier 3; the 9-wrong-guess loss retried by `next`; grades; hint cost at score 0 with no undo refund; no wrong-guess probing or post-loss resurrection via undo; calculator lockout with the prior result hidden; two-step quit; skip refusal; verbatim `Buttons:` row and `GOAL:` line in semantic and terminal views; truly case-insensitive commands/aliases; reset keeping setup/bank/tier; no forfeiting an unbanked win; `DANGER` and final-round escalation).

Run these commands from the repository root (or omit the prefix when already inside `pkgs/id/apps/body-metrics-calc/`):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/body-metrics-calc/core/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/body-metrics-calc/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/body-metrics-calc/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/body-metrics-calc/stdio/main.roc
python3 -I pkgs/id/scripts/roc_app_census.py --check --app body-metrics-calc
nix develop ./pkgs/id --command bash pkgs/id/apps/body-metrics-calc/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/body-metrics-calc/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/body-metrics-calc/stdio/build.sh
```

All three standalone build scripts reject unexpected arguments (`exit 2`) and
emit `program/body-metrics-calc.wasm`, `web/body-metrics-calc-web.wasm`
(`--target=wasm32 --wasm-memory=8454144`, `wasm-opt -Os --all-features`,
`wasm-tools strip`, `wasm-tools validate`, plus `wasm_size_budget` for web),
and `stdio/body-metrics-calc-stdio` (`--target=x64musl`).

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`App.program` via `Panel.keep_status` at `core/App.roc:8-18`) targeting the
  Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1) specified in
  [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`App.program`, bundle `web/body-metrics-calc-web.wasm`) targeting the Web
  Wasm ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`App.stdio_program` at `core/App.roc:20-29`) targeting the native `x64musl`
  3-callback stdio platform (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capabilities (`wants`)**: `core/App.roc:32-33` returns `"{}"` (no live
  subscriptions or capability requests), matching `purity = "pure"` and
  `permissions = []` in [`app.toml`](app.toml) (`app.toml:22-23`) under
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)
  and [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol)
  (73 inline `expect` checks in `core/App.roc`).

## Manifest Drift Audit

- **Audit Anchor:** `767c6aae9474` (`origin/main`)
- **Manifest (`app.toml`):** `id = "body-metrics-calc"`, `name = "Body Metrics Calculator"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres` = [`calculator`, `everyday-tool`], `[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`, `route = "/body-metrics-calc"`), `[platforms]` (all 8 standard targets, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/body-metrics-calc-web.wasm"`, `purity = "pure"`, `permissions = []`).
- **Source Verification:** `core/App.roc` (1153 lines) exports `program` (`Panel.keep_status` at `L18`) and `stdio_program` (`L25`), declares `wants = |_model| "{}"` (`L32-33`), and defines 73 inline `expect` assertions (`L1057-1153`). Entrypoints `program/main.roc:L10` (`App.program`), `web/main.roc:L10` (`App.program`), and `stdio/main.roc:L10` (`App.stdio_program`) match the manifest.
- **Drift Status:** No code-level manifest drift detected (static producer audit; `compiled_by_producer: false`).
