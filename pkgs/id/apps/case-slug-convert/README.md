# Text Case & Slug Converter

Converts text into Sentence, Title, camelCase, PascalCase, snake_case, kebab-case, SCREAMING_SNAKE, and URL slug forms using `id-text-tools` (`AsciiWords`). Built on `id-utility-kit` for presets, undo/redo, bounded history, pinned A/B comparison, exports (`csv`, `md`, `json`, `graph`), and escape-free ASCII views (`<= 78` columns, no `0x1B` bytes).

## Commands

- `convert <text>` — convert text into all case styles and URL slug.
- `save` — keep the current text in the saved-entries list (deduplicated).
- `preview <max-bytes> <text>` — whole-word hyphenated slug preview via `AsciiWords.slug_preview`.
- `check <text>` — check whether text is a valid ASCII identifier and count words.
- `join <sep> <text>` — join tokenized ASCII words with a custom separator.
- `dot <text>` — render `dot.case` form.
- `preset <1-4|name>` — load built-in domain preset (`greeting`, `http`, `snake`, `api`) or a saved preset.
- `preset save <name>`, `preset load <name>`, `preset del <name>`, `presets` — manage saved presets.
- `history [clear]` — inspect or clear the bounded conversion history ring.
- `pin [a|b|clear]` / `compare` — pin two conversions and compare slugs side by side.
- `undo` / `redo` — step backward or forward across active snapshots.
- `export csv|md|json|graph` — export workspace state.
- `example`, `reset`, `help` — standard actions.

## Case Challenge

Type `play` for a 6-round arcade conversion challenge; the converter above is unchanged whenever no game is running, and is paused while a game is in progress. The view declares its controls in a state-aware `Buttons:` row of exact lowercase command strings — only controls valid right now are shown (idle: `[play] [score] [help] [reset]`, plus `[undo]`/`[next]` when those would do something; playing: `[guess] [hint] [score] [help] [quit] [reset]`, with `[hint]` dropped once hints or the hint-debt cap are spent and `[undo]` shown only when it would step back a correct guess; won/lost: `[next] [play] [score] [help] [reset]`) — and every label works verbatim as a typed command (verbs are case-insensitive; guess answers and converted text keep their exact case). Every state shows `GOAL:`, `SCORE:`, and `DANGER:` lines. Junk, empty, unknown, and wrong-arity input is a loud `ERROR: ... - nothing changed` with zero state change.

- Each round asks you to convert a phrase into a named format (slug, `snake_case`, `camelCase`, `PascalCase`, `SCREAMING_SNAKE`, then a final slug). Answer with `guess <answer>` — exact case and separators matter, so `Hello-World-App` does not count as a slug. There are twelve phrase sets on the same format ladder (three original sets, then nine generated from word banks with four-word phrases in rounds 5-6): the app seed picks the first set (seed 0 is the original), and each fresh game after a quit, win, or loss rotates to the next set instead of repeating the memorised one, so cycling quit/next does not return to a known set after three games.
- Campaign tier: winning escalates the next game (cap tier 5: +25 points a round, the grade bar rises 150 a tier, hints cost more, and from tier 2 only one hint a round); losing eases the tier back down. Quit and reset keep the tier, so neither farms an easier replay of a revealed set.
- You have 3 tries per round and 3 lives. A wrong guess costs a try; running out of tries costs a life and retries the same round; running out of lives ends the game, reveals the answer, grades **F** however many rounds were cleared, and reports rounds cleared. The `DANGER:` line warns on your last life and last try.
- Scoring: 100 points per round level plus 25 a tier, plus a streak bonus for consecutive correct answers, minus 25 per wrong guess that round (capped at two, and kept across a lost life so failing a round cannot erase the penalty) and the round's hint cost. A clean tier-0 run scores 2200 and grade S; grades span the reachable winning range (cheapest possible tier-0 win 1530), so S/A/B/C/D thresholds are 2100/1950/1850/1750 at tier 0, each +150 a tier. A loss is always grade F.
- `hint` (or `clue`) gives up to two hints per round (one from tier 2): first the format rule, then the answer's first three characters and its length. Hint costs escalate — 15 then 30 at tier 0, +10 a tier each — and unpaid hint cost becomes **hint debt**: it is deducted from the next correct award(s) and survives quit, reset, loss-restart, undo, and snapshot restore, capped at 200 (further hints refuse at the cap), so abandoning a game cannot erase it or farm free hints.
- `undo` while playing only steps back a correct guess that just advanced a round (its score and debt payment roll back too); it never refunds tries, hints, or lives, and refuses otherwise. With no game running it is the usual workspace undo. `score` reports the current state including tier and debt, `quit` abandons the game and returns to the converter, and `next`/`again` (or `play`) starts a fresh game after a win or loss — they refuse while a game is already in progress. Game verbs reject extra arguments without changing state. `reset` abandons the game and clears its score but keeps the converter setup (input, saved entries, workspace), the tier (escalated/eased if the game was won/lost), and the hint debt, and rotates to a new phrase set if one was seen, so reset-convert-replay cannot oracle the abandoned round.
- While a game is playing, the converter's result lines are hidden (a conversion made before `play` would otherwise display the answer forms); the underlying input, saved entries, and workspace are preserved and reappear after quit/win/lose.
- Game state (including phrase set, wrong-guess count, tier, and hint debt) is included in snapshots, so a game in progress survives save/restore; snapshots taken with no game on phrase set 1 at tier 0 with no debt are byte-identical to the plain converter's, and the tier/debt suffix is additive (omitted when all zero). Legacy snapshots (including the earlier 16- and 20-column game rows and pre-expansion set-3-to-set-1 rotation rows) still restore, and game rows that live play cannot reach — extra lives/tries/hints, impossible score/streak/tier/debt, mismatched status, tries refunded against the mistake count, a streak kept through a mistake, score below the cheapest-clear floor, a remembered previous state that is not one live transition away (tier/debt relations included), duplicate singleton rows, absurd workspace caps, history/undo/redo rows beyond their caps — are rejected whole rather than restored.

## Manifest (`app.toml`), Build, and Test

- **Manifest (`pkgs/id/apps/case-slug-convert/app.toml`):** `id = "case-slug-convert"`, `name = "Text Case & Slug Converter"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program] kind = "roc-world"` (`source = "program/"`), `[interfaces.web] mode = "adapter"` (`route = "/case-slug-convert"`), `wasm_bundle = "web/case-slug-convert-web.wasm"`.
- **Supported Platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`).
- **Purity, Wants, Records & Snapshots:** `purity = "pure"`, `permissions = []` (`core/App.roc:88` returns `wants = |_model| "{}"`, `records = |model| Panel.records(panel(model))`, and `ws1` workspace snapshots via `snapshot`/`restore`).
- **Tests & Build Outputs:** `program/build.sh` emits `program/case-slug-convert.wasm`, `web/build.sh` emits `web/case-slug-convert-web.wasm`, and `stdio/build.sh` emits `stdio/case-slug-convert-stdio`; `core/App.roc` carries 73 inline `expect` checks.

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/case-slug-convert/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/case-slug-convert/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/case-slug-convert/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/case-slug-convert/stdio/build.sh
```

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
- **Capability subscription (`wants`)**: conforms to the
  [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md); `core/App.roc:88`
  declares `wants = |_model| "{}"`, matching `purity = "pure"` and
  `permissions = []` in `app.toml`.

## Manifest Drift Audit

Audited at base `4c92801bac0e77dbef0873ed23f77ad694a6666b` (run `20270101-221528z`, model `Gemini`, `2027-01-01T22:15:28Z` / `2027-01-01T16:15:28-06:00`, seed `Gemini|2027-01-01T22:15:28Z|2027-01-01T16:15:28-06:00`):

- **Manifest:** `app.toml` parses cleanly (`tomllib`).
- **Identity:** `id = "case-slug-convert"`, `name = "Text Case & Slug Converter"`, `version = "0.1.0"`.
- **Classification:** `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`.
- **Program & Interface:** `program.kind = "roc-world"`, `program.source = "program/"`, `interfaces.web.mode = "adapter"`, `interfaces.web.route = "/case-slug-convert"`.
- **Platforms:** 8 declared (`roc-world, roc-web-wasm, roc-stdio, roc-html, roc-gopher, roc-gemini, roc-telnet, roc-ssh`), `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/case-slug-convert-web.wasm"`.
- **Purity & Permissions:** `purity = "pure"`, `permissions = []`.
- **Source Verification (`core/App.roc`):** `wants = |_model| "{}"` (lines 89-89); **73** inline `expect` blocks.
- **Doc Fix:** Updated stale inline `expect` count in `README.md` from `71` to `73`.
- **Drift Result:** **0 code/manifest drift** detected between `app.toml` and `core/App.roc`.
