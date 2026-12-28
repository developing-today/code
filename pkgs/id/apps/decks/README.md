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
  The view and stdio surface show a state-aware verbatim `Buttons:` row
  (e.g. `Buttons: [Challenge] [Next] [Prev] [Notes] [Overview] [Help]`
  before a set, `[Hint]` first while one is in play; every label works
  typed exactly as shown, brackets included, as do multi-word toolbar
  labels like `Hide Notes` / `Slide View` and aliases `play`/`clue`/`guess`)
  and a goal/score/banked/round/tries/streak HUD. The init seed rotates
  question order within a set. A set cannot be restarted mid-play or
  before banking (revealed answers cannot be farmed), and
  `reset`/`restart` preserves the loaded deck, notes/overview setup, seed,
  and challenge progress. Empty, unknown, malformed, and extra-argument
  commands are rejected with a notice and change nothing.

## Commands

- `prev` / `p` and `n` — step back or advance one slide (clamped safely; `next` below)
- `goto <int>` — jump to a 0-based slide index (negative/overflow safely clamped)
- `notes` / `notes on` / `notes off` — toggle or set speaker notes visibility
- `overview` / `outline` — toggle overview grid mode listing all slides
- `load <md>` — load a new Markdown deck separated by `---` lines (supports `\n`);
  `load default` restores the built-in deck, bare `load` is rejected
- `challenge` — start (or restart) a 5-round arcade set about the built-in deck
- `answer <n>` or a bare number — guess the current round's count (3 tries
  per round; correct answers score 100/60/30 by try plus a streak bonus of
  10 per consecutive correct round, capped at 40; the last try raises
  `DANGER`)
- `hint` — a range plus a first step for the current round, −25 points, once
  per round
- `next` — before any challenge, advance a slide as before; while a set is
  in play it waits, and once a set is finished it banks the score and starts
  a harder set (`n` always advances a slide): the goal rises 50 points per
  set (300/350/400/450, capped at 500), sets past 3 rotate the question
  banks, and from set 4 there are only 2 tries per round. Reaching the
  goal by the end of round 5 is a WIN, otherwise LOSE, with an S/A/B/C/D
  grade either way; `DANGER` marks the last try, a final round short of
  the goal, and a goal that has become unreachable
- `status` / `quit` — inspect state or exit session

Challenge state rides in snapshots only after a challenge starts (additive
`challenge_*` keys, plus a `seed` key only for a nonzero seed);
pre-challenge seed-0 snapshots are byte-identical to the legacy form and
legacy snapshots restore with challenge defaults. Restored challenge
values clamp to what legitimate play could reach (score by round, banked
by set, set/streak/tries caps), and a forged early "finished" set resumes
play instead of becoming bankable.

## Platforms and build

Declared in `app.toml` (`id = "decks"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/decks"`):

- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/decks-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`core/App.roc` defines `wants = |_model| "{}"`)
- **Tests:** 17 inline `expect` tests in `core/App.roc` (`roc test core/main.roc`)

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

## Host ABI & Platform Contracts

`decks` targets three Roc platform bindings (`program/main.roc`, `web/main.roc`, `stdio/main.roc`) alongside multi-protocol adapter delivery declared in `app.toml` (`supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`, `[interfaces.web] mode = "adapter"`, `route = "/decks"`, `wasm_bundle = "web/decks-web.wasm"`):

- **`roc-world`** (`program/main.roc` -> `App.program`): Implements the [`roc-world` Host ABI](../../examples/roc-world/ABI.md) for native/host execution and semantic/text protocol adapters (`roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).
- **`roc-web-wasm`** (`web/main.roc` -> `App.program`): Implements the [`roc-web-wasm` Host ABI](../../examples/roc-web-wasm/ABI.md) for browser WASM adapter delivery at `/decks`.
- **`roc-stdio`** (`stdio/main.roc` -> `App.stdio_program`): Exposes the line-mode stdio entrypoint directly from `App.stdio_program` (zero `0x1B` escape bytes), driven by [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig) (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).

### Capabilities & Wants Contract

- **Manifest declaration (`app.toml`)**: `purity = "pure"`, `permissions = []`.
- **Runtime `wants` (`core/App.roc:131-132`)**: `wants = |_model| "{}"` emits an empty capability request object on every state (see [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)).
- **Audit status**: Pure manifest declaration and empty `wants` contract match across `app.toml` and Roc bindings with zero runtime ABI drift observed.
