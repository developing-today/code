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

Type `play` for a 6-round arcade conversion challenge; the converter above is unchanged whenever no game is running, and is paused while a game is in progress. The view declares its controls in a state-aware `Buttons:` row — only controls valid right now are shown (idle: `[Play] [Reset]`, plus `[Undo]` when the workspace can undo; playing: `[Guess] [Hint] [Quit] [Reset]`, with `[Hint]` dropped once hints are spent and `[Undo]` shown only when it would step back a correct guess; won/lost: `[Next] [Play] [Reset]`) — and every label works verbatim as a typed command (verbs are case-insensitive; guess answers and converted text keep their exact case). `reset`/`help`/`example` reject extra arguments in any capitalisation.

- Each round asks you to convert a phrase into a named format (slug, `snake_case`, `camelCase`, `PascalCase`, `SCREAMING_SNAKE`, then a final slug). Answer with `guess <answer>` — exact case and separators matter, so `Hello-World-App` does not count as a slug. There are twelve phrase sets on the same format ladder (three original sets, then nine generated from word banks with four-word phrases in rounds 5-6): the app seed picks the first set, and each fresh game after a quit, win, or loss rotates to the next set instead of repeating the memorised one, so cycling quit/next does not return to a known set after three games. The view states the goal (`GOAL: clear 6/6 rounds; 2100+ earns grade S`).
- You have 3 tries per round and 3 lives. A wrong guess costs a try; running out of tries costs a life and retries the same round; running out of lives ends the game, reveals the answer, and reports rounds cleared. The view warns `DANGER` on your last life and last try.
- Scoring: 100 points per round level, plus a streak bonus for consecutive correct answers, minus 25 per wrong guess that round (capped at two, and kept across a lost life so failing a round cannot erase the penalty) and 15 per hint. A clean run scores 2200 and grade S; grades span the reachable winning range (cheapest possible win 1620), so S/A/B/C/D thresholds are 2100/1950/1850/1750.
- `hint` (or `clue`) gives up to two hints per round: first the format rule, then the answer's first three characters and its length.
- `undo` while playing only steps back a correct guess that just advanced a round (its score rolls back too); it never refunds tries, hints, or lives, and refuses otherwise. With no game running it is the usual workspace undo. `score` reports the current state, `quit` abandons the game and returns to the converter, and `next`/`again` (or `play`) starts a fresh game after a win or loss — they refuse while a game is already in progress. Game verbs reject extra arguments without changing state. `reset` abandons the game and clears its score but keeps the converter setup (input, saved entries, workspace) and rotates to a new phrase set if one was seen, so reset-convert-replay cannot oracle the abandoned round.
- While a game is playing, the converter's result lines are hidden (a conversion made before `play` would otherwise display the answer forms); the underlying input, saved entries, and workspace are preserved and reappear after quit/win/lose.
- Game state (including phrase set and wrong-guess count) is included in snapshots, so a game in progress survives save/restore; snapshots taken with no game on phrase set 1 are byte-identical to the plain converter's. Legacy snapshots (including the earlier 16-column game row and pre-expansion set-3-to-set-1 rotation rows) still restore, and game rows that live play cannot reach — extra lives/tries/hints, impossible score/streak, mismatched status, tries refunded against the mistake count, a streak kept through a mistake, score below the cheapest-clear floor, a remembered previous state that is not one live transition away, duplicate singleton rows, absurd workspace caps — are rejected whole rather than restored.

## Manifest, Build, and Test

- **App ID, Genres & Route:** `case-slug-convert` (`name = "Text Case & Slug Converter"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/case-slug-convert"`, `wasm_bundle = "web/case-slug-convert-web.wasm"`).
- **Supported Platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`).
- **Purity, Wants, Records & Snapshots:** `purity = "pure"`, `permissions = []` (`core/App.roc` returns `wants = |_model| "{}"`, `records = |model| Panel.records(panel(model))`, and `ws1` workspace snapshots via `snapshot`/`restore`).
- **Tests & Build:** `roc test core/main.roc` (63 inline `expect` tests in `core/App.roc`), `bash program/build.sh`, `bash web/build.sh`, and `bash stdio/build.sh` (from `pkgs/id/apps/case-slug-convert/`).
