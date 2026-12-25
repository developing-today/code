# Decks (Markdown Slide Viewer)

Pure multi-platform Markdown slide deck viewer built on `Ui`, `Line`, and
`RocJson`. Compiles to `roc-world` (`program/decks.wasm`), `roc-web-wasm`
(`web/decks-web.wasm`), and `roc-stdio` (`stdio/decks-stdio`), and declares
all 8 supported platforms in `app.toml` (`roc-world`, `roc-web-wasm`,
`roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and
`roc-ssh`; route `/decks`, `default_surface = "semantic"`, `line_mode = true`,
`purity = "pure"`, `permissions = []`) with zero WASM host imports and zero
`0x1B` escape bytes on stdio.

## Features

- Built-in 4-slide Markdown deck split on `---` delimiters with `# Title`,
  slide body items, and speaker notes (`Note: ...`).
- Safe total index clamping (`goto -5` -> `0`, `goto 999` -> `total_slides - 1`)
  that never renders out-of-range errors.
- Toggleable speaker notes (`notes`) and overview/outline grid mode
  (`overview` / `outline`).
- Dynamic Markdown deck loading (`load <md>`).
- Arcade challenge mode (`challenge`): 5 escalating rounds of deterministic
  questions about the built-in deck (slide count, body items per slide,
  speaker-note and title word/character counts), with every answer computed
  in code from the parsed built-in deck, so `load` never changes the quiz.
  The view and stdio surface show a `[Challenge] [Hint] [Next] [Help]` button
  row and a goal/score/banked/round/tries/streak HUD.

## Commands

- `prev` / `p` and `n` — step back or advance one slide (clamped safely; `next` below)
- `goto <int>` — jump to a 0-based slide index (negative/overflow safely clamped)
- `notes` / `notes on` / `notes off` — toggle or set speaker notes visibility
- `overview` / `outline` — toggle overview grid mode listing all slides
- `load <md>` — load a new Markdown deck separated by `---` lines (supports `\n`)
- `challenge` — start (or restart) a 5-round arcade set about the built-in deck
- `answer <n>` or a bare number — guess the current round's count (3 tries
  per round; correct answers score 100/60/30 by try plus a streak bonus of
  10 per consecutive correct round, capped at 40; the last try raises
  `DANGER`)
- `hint` — a range plus a first step for the current round, −25 points, once
  per round
- `next` — before any challenge, advance a slide as before; while a set is
  in play it waits, and once a set is finished it banks the score and starts
  a harder set (`n` always advances a slide). Reaching 300 points by the end
  of round 5 is a WIN, otherwise LOSE, with an S/A/B/C/D grade either way
- `status` / `quit` — inspect state or exit session

Challenge state rides in snapshots only after a challenge starts (additive
`challenge_*` keys); pre-challenge snapshots are byte-identical to the legacy
form and legacy snapshots restore with challenge defaults.

## Platforms and build

Declared in `app.toml` (`id = "decks"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/decks"`):

- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/decks-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`core/App.roc` defines `wants = |_model| "{}"`)
- **Tests:** 12 inline `expect` tests in `core/App.roc` (`roc test core/main.roc`)

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
