# Study Cards

Pure local-first flashcards shared by the browser and terminal hosts, with an
Arcade Quarter challenge/quiz mode layered over the same deck. Portable
deck JSON contains card IDs, prompts, and explicitly retained answers; v2 can
also store a reference-only source relation without quote plaintext. Personal
progress JSON contains study day, box, and due day; import and progress restore
validate the entire document before changing state. Quiz play never grades or
mutates the deck or progress.

## Commands

- `challenge` (aliases `quiz`, `start`, `play`) — insert a quarter and start a run.
- `answer <text>` (alias `guess <text>`) — answer the current challenge round;
  matching ignores ASCII case and surrounding spaces, otherwise it is exact.
- `hint` — buy a paid hint for the current round (once per round).
- `reveal` — in a challenge, reveal the answer at the cost of a life; in study
  mode, reveal or hide the selected card's answer (same as `show`).
- `next` — advance to the next challenge round after answering, or in study
  mode select the first card due today. It cannot skip an unanswered round.
- `restart` (alias `reset`) — insert a new quarter: score, streak, correct
  count, lives, and round all reset, so points cannot be kept while replaying.
- `undo` — always rejected (`ERR undo_unavailable_no_farming`); a spent life,
  hint, or answer cannot be taken back.
- `study` — forfeit/close the challenge and return to flashcards.
- `add <front> | <back>` — add a card (use a literal `|` separator).
- `show` — reveal or hide the selected card's answer in study mode; during a
  challenge it behaves like `reveal` and costs a life.
- `remember` / `miss` — grade a revealed card using the deterministic box schedule.
- `day <n>` — move the explicit study day forward; it never moves backward.
- `deck` — inspect the portable deck JSON in records as `deck_export`.
- `import <json>` — atomically replace cards from a portable deck.
- `progress` — inspect the private progress JSON as `progress_export`.
- `restore <json>` — atomically restore personal progress, leaving the deck intact.
- `status` / `help` / `quit` — inspect, list commands, or exit.

## Arcade Quarter challenge

Buttons: challenge, answer, hint, reveal, next, restart, status, help, quit

That row is declared verbatim in the text view on every render, alongside
`GOAL:` and `DANGER:` lines. **Goal:** clear the run's rounds with the needed
number of correct answers before your 3 lives run out. A run uses distinct
retained-answer deck cards when at least three exist (3–5 rounds, needing
rounds − 1 correct); with fewer, a built-in five-card bank (needing 4 correct)
makes the game completable from an empty deck. Reference-only cards are never
used, since their answers are unavailable offline.

Each run starts at 100 points (the quarter credit) and 3 lives. Rounds
escalate: a correct answer in round _r_ awards `100 + (r − 1) × 50` plus a
10-point streak bonus per consecutive correct answer, while a hint costs
`20 + (r − 1) × 10` points, deducted immediately and only once per round —
a hint is never free, and it shows only the answer's initial (for answers
longer than two bytes) and length. **DANGER:** a wrong answer or a reveal
loses a life and breaks the streak; losing all 3 lives loses immediately, and
finishing the rounds short of the needed correct count also loses. Reaching
the needed count by the final round wins. `next` advances after a round is
resolved; after game over, `restart` inserts a new quarter or `study` returns
to flashcards. The best finished score is kept for display only.

Anti-exploit rules: the current answer is absent from the text view, semantic
view, and records until the round is answered or revealed at the cost of a
life; during a live run `deck_export` and typed import/progress text are
redacted in records, and `add`, `day`, `deck`, `import`, `progress`,
`restore`, `remember`, and `miss` are locked (`ERR quiz_locked`) so the deck
cannot be swapped or inspected mid-run and quiz answers never touch Leitner
grades. Invalid moves (answering with no run, empty answer, skipping with
`next`, answering twice, repeating a hint, unknown words) return specific
`ERR …` feedback and change no score, lives, or round. Restart/reset wipes
the run rather than preserving points, and `undo` is rejected outright.

Host snapshots remain session 1: legacy snapshots without quiz fields restore
exactly as before with the challenge idle, and new snapshots add `quiz_*`
fields so a restart resumes score, lives, paid hint, and answered state
exactly instead of refunding them. Portable deck JSON and personal progress
JSON are unchanged.

## Source-linked cards

Deck v2 adds an optional `source_relation` to a card. The relation carries the
exact source ID, immutable revision ID, publication/provenance ID, source
SHA-256 and selector digests. Its `id.study-source-relation.v1` format is a
privacy-reduced relation to `id.atlas-quote.v1`: selector text is represented
by SHA-256 digests, not copied quotation/context plaintext. It is a citation
record only; it does not grant access, permission, or authority. Existing v1
decks still import and are exported as v2.

V2 defaults a source-linked card with no `answer_mode` or `back` to
`reference-only`; exports make that mode explicit. Reference-only cards have no
`back` field, so the quoted answer is not serialized and cannot be revealed
offline. The guest displays “Source unavailable” and preserves the question
and grades. Use Next Due Card to skip to a due card with a saved answer.
A `retained-copy` card must explicitly set `answer_mode` and include
its `back`; that local plaintext is a disclosure and is not silently inferred
from a citation. Invalid or
extra fields are rejected before an import changes the deck. A source-linked
reference uses the same exact revision relation even when another revision
contains identical text.

The schedule is intentionally small and explainable: a miss resets to box 0
and is due the next day. Remembering advances through fixed intervals of
1, 2, 4, 7, and 14 days. This is a predictable practice aid, not a claim about
optimal retention.

## Manifest, platforms, and limits

From `app.toml` and `core/App.roc`:

- **Identity & genres**: `id = "study"`, `name = "Study Cards"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`
- **Program & web interface**: `[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`, `route = "/study"`), `wasm_bundle = "web/study-web.wasm"`
- **Supported platforms**: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`)
- **Capabilities**: `purity = "pure"`, `permissions = []`, `wants = |_model| "{}"` (`core/App.roc:124`)
- **JSON event actions**: `apply_json_event` matches `action_id` or `kind` for `add_card`, `import_deck`, `restore_progress`, and `answer` (with a `guess` value), and matches `action_id` only for `next`, `show`, `remember`, `miss`, `deck`, `progress`, `challenge`, `quiz`, `start`, `play`, `hint`, `reveal`, `restart`, `reset`, `undo`, `status`, and `help`
- **Bounds**: up to `100` cards (`max_cards`), `2048` UTF-8 bytes per `front` or `back` (`max_text_bytes`), study day up to `365000` (`max_day`), Leitner boxes `0`–`5` (`max_box`), and challenge runs of at most `5` rounds (`quiz_max_rounds`) starting at `100` points and `3` lives

From the repository root (remote CI is the supported verification path; `core/App.roc` contains 15 inline `expect` tests):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/study/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/study/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/study/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/study/stdio/build.sh
```

Run the end-to-end model and compiled-host scenario with `bash verify.sh`.
It exercises the same add, reveal, miss, next-day recall, deck export, progress
export, and independent restore flow against both the browser WebAssembly
runtime and native stdio binary. The shared semantic forms support creating cards, importing a deck, and restoring personal progress, and the challenge controls support inserting a quarter, buying a hint, revealing at a life cost, restarting, and submitting an answer.

Note the `verify.test.mjs` divergence from the challenge change: its expected
strings need updating for the new stdio `GOAL:`/`DANGER:`/Buttons lines, the
expanded `help`/`status`/unknown-command messages, the semantic challenge
panel and actions, the added `quiz_*` and `buttons` records fields (with
`deck_export` redacted during a live run), and the extra `quiz_*` snapshot
fields. Legacy session-1 snapshots without those fields still restore.

A [metric-prefix practice deck and Anki Basic text export walkthrough](examples/README.md) show how to transfer authored cards. Session snapshots include both deck and review progress for private host restarts.

After running the web build, serve the ID directory with `python3 -m http.server --directory pkgs/id` from the repository root and open `http://localhost:8000/apps/study/web/`. The browser keeps the full session in local storage. To transfer to another device, export the deck and personal progress separately.

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) (`App.program`, `core/App.roc:69-79`) targeting the Wasm32 8-callback Plaza guest ABI v1 (`plaza_*`, `plaza_abi_version() -> 1`) specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) (`App.program`, `core/App.roc:69-79`, bundle `web/study-web.wasm`) targeting the Web Wasm ABI v1 (`web_*`) specified in [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) (`App.stdio_program`, `core/App.roc:81-86`) targeting the native `x64musl` 3-callback stdio platform (`roc_init`, `roc_update`, `roc_view`), driven by [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig) (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capabilities (`wants`)**: [`core/App.roc`](core/App.roc) lines 123–124 implement `wants = |_model| "{}"` (no host subscriptions or requests under [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol), and [`../../examples/roc-web-wasm/ABI.md#capability-protocol`](../../examples/roc-web-wasm/ABI.md#capability-protocol)), matching `purity = "pure"` and `permissions = []` in [`app.toml`](app.toml) (`app.toml:22-23`; 15 inline `expect` tests in `core/App.roc`).
- **Web & text-protocol routing**: `[interfaces.web]` declares `mode = "adapter"` at `route = "/study"`, and the remaining declared adapters (`roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) share the same deterministic `semantic` surface (`line_mode = true`).

## Manifest Drift Audit

Audited at base `58b2d057cf64432fa8e895a26e384307ca784051` (run `20270101-230000z`, model `Gemini`, `2027-01-01T23:00:00Z` / `2027-01-01T17:00:00-06:00`, seed `Gemini|2027-01-01T23:00:00Z|2027-01-01T17:00:00-06:00`):

- **Manifest:** `app.toml` parses cleanly (`tomllib`).
- **Identity:** `id = "study"`, `name = "Study Cards"`, `version = "0.1.0"`.
- **Classification:** `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`.
- **Program & Interface:** `program.kind = "roc-world"`, `program.source = "program/"`, `interfaces.web.mode = "adapter"`, `interfaces.web.route = "/study"`.
- **Platforms:** 8 declared (`roc-world, roc-web-wasm, roc-stdio, roc-html, roc-gopher, roc-gemini, roc-telnet, roc-ssh`), `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/study-web.wasm"`.
- **Purity & Permissions:** `purity = "pure"`, `permissions = []`.
- **Source Verification (`core/App.roc`):** `wants = |_model| "{}"` (lines 124-124); **15** inline `expect` blocks.
- **Drift Result:** **0 code/manifest drift** detected between `app.toml` and `core/App.roc`.
