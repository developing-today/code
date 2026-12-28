# Lexicon Ledger

A _Chants of Sennaar_-inspired multi-chapter conlang glyph-decoding adventure written in pure Roc and built on the shared puzzle core:

- `pkgs/id/packages/id-lexicon-ledger/` (`Ledger`) — 4-glyph fictional language puzzle supporting **Garden** and **Observatory** editions, one-to-one mapping validation, non-leaking whole-board submission, and inner `LL1:G:...` / `LL1:O:...` checkpoints.

## Multi-Host BBS Fit

Pure, zero-I/O, escape-free (`0x1B`-free, <= 78 cols) line-mode design supporting all 8 platforms:

`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`

- `program/main.roc` — `roc-world` platform entrypoint (`Game.program`).
- `web/main.roc` + `web/build.sh` — `roc-web-wasm` browser bundle entrypoint (`Game.program`).
- `stdio/main.roc` — `roc-stdio` line-oriented native host entrypoint (`Game.stdio_program`, with `"records"` toggle for raw JSON export).
- Zero ANSI escape bytes (`0x1B`) and max line width `<= 78` columns across all views, verified by `expect` test #33.
- Every view (board, clues, notes, help, graph, and the program `records` view) ends with state-aware `Buttons:` rows whose bracketed labels are exactly the commands valid in that state — including every legal `guess <g> <word>` / `clear <g>` on the board, so the game is fully playable from buttons alone. Bracketed text appears nowhere else in a view (glyph badges and clue refs use parentheses; user note text is bracket-sanitized for display). The text box / Quake terminal accepts the same commands plus `note`/`seed` and word aliases. `records()` itself stays pure JSON (the stdio host emits it bare).

## Chapters

| Chapter | Title                            | Glyphs                                       | Vocabulary                                        | Seed Editions                                                |
| ------- | -------------------------------- | -------------------------------------------- | ------------------------------------------------- | ------------------------------------------------------------ |
| 1       | Cloister of Garden / Observatory | 4 (`aln`, `brk`, `cyr`, `drn`)               | `seed`, `sun`, `water`, `grow`                    | Wraps `id-lexicon-ledger` (`Garden` even, `Observatory` odd) |
| 2       | The Tide Arch                    | 5 (`kai`, `mor`, `ven`, `tar`, `lir`)        | `anchor`, `harbor`, `tide`, `beacon`, `voyage`    | Harbor (even), Lighthouse (odd)                              |
| 3       | The Foundry Choir                | 6 (`ash`, `ren`, `dol`, `vex`, `cor`, `zin`) | `ember`, `anvil`, `bell`, `echo`, `iron`, `forge` | Smelter (even), Belfry (odd)                                 |

Every chapter provides tablet marks, multi-glyph inscriptions, and witness observations, plus a personal hypothesis journal (`note <g> <text>`).

**Goal:** decode all 15 glyphs across the 3 chapters (4, then 5, then 6 glyphs — escalating dialects). At rank 0 you have **6 strikes**: each rejected wave costs one strike (plus a growing score penalty), and running out seals the ledger — a loss (`outcome: "lost"`), after which only viewing and restarting are allowed. Every view's header shows `GOAL:`, `DANGER:` (strikes left and the price of the next wrong wave), `SCORE:` and `GRADE:` (S–F; projected from penalties while open, final on a win by score or on a loss by glyphs confirmed, so losses grade D/E/F), plus wave readiness (`drafted/needed`) and a live score breakdown on the board.

**Rank, variant, hint debt (anti-farming):** seeds 0/1 keep the legacy variant-0 key; every other seed deals a rotated/reflected glyph permutation (solution and clue references move together, so clues stay exact) and the key is not memorisable. Every restart (`again`/`reset`/`new`/`seed`) shuffles the variant again, so answers revealed by hints or wave-oracle probing never transfer, and spent hints carry forward as **hint debt** against the hint cap — resetting cannot refill hints or launder a perfect bonus. Restarting after a win banks **rank +1 (escalates**: down to 3 strikes / 1 hint at rank 5); restarting after a loss banks **rank −1 (eases**: up to 8 strikes / 5 hints at rank −2); mid-ledger and repeated restarts change neither rank nor debt.

## Confirmation Waves

- **Chapter 1** delegates directly to `Ledger.submit_for`: all 4 glyphs must be drafted and verified together with no per-glyph hint leak.
- **Chapters 2 & 3** use _Chants of Sennaar_-style batch confirmation waves: draft at least **3 unconfirmed glyphs** (or all remaining unconfirmed glyphs) and run `wave`. If every glyph in the wave matches, the entire batch locks in as confirmed; otherwise the wave rejects with no per-glyph leak.

## Controls

| Command                                       | Effect                                                                                                                                                                          |
| --------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `guess <g> <word>` / `g` / `assign` / `draft` | Draft a glyph meaning (glyph by index `0..N-1`, `g<idx>`, or 3-letter code; word by text or index)                                                                              |
| `clear <g>` / `c`                             | Clear an unconfirmed glyph draft, freeing its word                                                                                                                              |
| `note <g> <text>`                             | Save a sanitized hypothesis journal note for glyph `<g>`                                                                                                                        |
| `wave` / `submit` / `confirm` / `verify`      | Verify the current batch of hypotheses                                                                                                                                          |
| `undo` / `u`                                  | Revert the last draft, clear, or note edit (never reverts confirmed glyphs)                                                                                                     |
| `hint` / `h`                                  | Reveal one unconfirmed glyph (`-40 pts`, capped by rank incl. hint debt, reveal-only — you draft it; target rotates by hints spent, so there is no free "already right" oracle) |
| `clues` / `tablets` / `witness`               | View all observations for the active chapter                                                                                                                                    |
| `notes` / `journal`                           | Toggle the hypothesis journal view                                                                                                                                              |
| `chapter <1\|2\|3>` / `ch` / `next`           | Switch chapters; `next` from a finished chapter jumps to the next unsolved one                                                                                                  |
| `seed <n>`                                    | Restart at seed `n` (mod `1_000_000`); shuffles variant, keeps rank + hint debt, banks a terminal result                                                                        |
| `again` / `retry` / `restart` / `reset`       | Restart the same seed (also the post-win/loss button); same banking/shuffle/debt rules                                                                                          |
| `new`                                         | Fresh ledger at the next seed (flips Garden/Observatory edition); same banking/shuffle/debt rules                                                                               |
| `graph`                                       | Toggle `id.lexicon-ledger/v1:...` graph triples view                                                                                                                            |
| `records`                                     | Toggle raw JSON export (`view` and `stdio_program`)                                                                                                                             |
| `help` / `?` / `look`                         | Show help, or return to the glyph board from a panel                                                                                                                            |

Junk or invalid input (unknown verb, wrong arguments — `wave junk` does not become `wave` — unknown glyph/word, a wave that is not ready, a hint with none left, switching to the current chapter, …) is a loud `ERROR: …` notice with **zero state change**: no command-log step, no panel change, no counters. Only `tick` is a silent no-op (host heartbeat).

## Scoring

- `+50` per confirmed glyph (`15` total = `750` pts)
- Chapter solve bonuses: `+200` (Ch 1), `+250` (Ch 2), `+300` (Ch 3)
- Perfect campaign bonus (all 3 solved, 0 wrong waves, 0 hints): `+250` pts (perfect total: `1750` pts)
- Penalties: `-15 × wrong_waves²` (next wrong wave costs `15 × (2·wrong_waves + 1)`, shown live), `-40` per hint used this ledger (clamped at `0`); hint debt from earlier ledgers also kills the perfect bonus
- Strikes by rank: 8/7/**6**/5/4/3/3/3 for rank −2…5; hint cap by rank: 5/4/**3**/3/2/2/1/1 (rank 0 bold = legacy). The board warns at 2 strikes left
- Grades: win S ≥1750, A ≥1600, B ≥1400, C ≥1200, D ≥1000, E ≥800, else F; loss D ≥12 glyphs, E ≥7, else F; open ledger projects S–F from penalties (incl. hint debt)

## Export & Save Schemas

### `records` JSON

Emits a single valid JSON object with:

- `app_id`: `"lexicon-ledger"`
- `seed`, `edition`, `active_chapter`, `chapters_solved`, `confirmed_glyphs`, `total_glyphs`, `waves_passed`, `wrong_waves`, `strikes_left`, `hints_used`, `hint_debt`, `hints_left`, `variant`, `rank`, `strikes_allowed`, `grade`, `undo_count`, `score`
- `ledger_snapshot`: inner `id-lexicon-ledger` `LL1:G:...` or `LL1:O:...` token
- `graph_records`: array of `{ "subject", "predicate", "object" }` triples using `id.lexicon-ledger/v1:ledger`, `id.lexicon-ledger/v1:chapter:<1|2|3>`, and `id.lexicon-ledger/v1:glyph:ch<c>:<code>`
- `app_result`: standard completion record (`app_id`, `result_kind: "completion"`, `players: ["p1"]`, `score`, `outcome`, `summary`)

### Canonical Snapshot / Restore

`snapshot` emits the legacy `LL1:<seed>:<command_count>:<semicolon_separated_commands>` for default campaign state (variant 0, rank 0, hint debt 0) — byte-identical to the old encode — and otherwise inserts one additive extras field: `LL1:<seed>:<count>:v<variant>.r<rank>.d<debt>:<tape>`. Tape commands are **canonical**: word aliases typed at the text box (`g`, `assign`, `submit`, `ch`, `h`, …) normalize to the canonical verb, glyphs to their index, and words to their text (e.g. `g aln 2` records as `guess 0 water`), so equal play produces equal snapshots. Only successful commands are taped (ERRORs never record a step).
`restore` strictly validates the `LL1` tag, canonical decimal `seed` (`< 1000000`) and `command_count` (`<= 2000`), and range-bounds the extras to reachable campaign states (variant `< 1000000`, rank −2..5, debt `<= 5`, never all-default), then replays every command from the corresponding start state, accepting each step only when the recorded command is exactly the canonical form of the taped command in that state. Legacy tapes restore with legacy defaults (variant 0 whatever the seed) and byte-identical re-encode — including pre-canonicalization alias tapes and legacy recorded no-op steps that are ERRORs now (accepted as log-only steps) — while malformed or tampered tokens (including raw inner `LL1:G:...` strings, out-of-range extras, and `seed`/`reset`/`again`/`new`/`tick` inside a tape) fall back cleanly to `init(0)`.

## Verification

```bash
export PATH="/home/antigravity/.local/bin:$PATH"
roc test pkgs/id/apps/lexicon-ledger/game/main.roc
roc check pkgs/id/apps/lexicon-ledger/program/main.roc
roc check pkgs/id/apps/lexicon-ledger/web/main.roc
roc check pkgs/id/apps/lexicon-ledger/stdio/main.roc
python3 -I pkgs/id/scripts/roc_app_census.py --check --app lexicon-ledger
```

## Featured Status

Built as a **featured** multi-chapter puzzle entry in the `roc-world` arcade catalog.

## Manifest & Platforms

- **Manifest:** `pkgs/id/apps/lexicon-ledger/app.toml` (`id = "lexicon-ledger"`, `name = "Lexicon Ledger"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "adventure", "language"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/lexicon-ledger"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/lexicon-ledger-web.wasm"`)
- **Purity & permissions:** `purity = "pure"`, `permissions = ["graph", "graph.read"]` (`game/Game.roc` `wants` returns the empty v1 envelope `{"v":1,"subscribe":[],"requests":[]}`; graph triples are emitted passively in `records` JSON)
- **Entrypoints & tests:** `program/`, `web/`, `stdio/`, and `game/Game.roc` (52 `expect` checks via `roc test pkgs/id/apps/lexicon-ledger/game/main.roc`)

## Host ABI & Platform Contracts

- **Host & capability specs:** Conforms to the [`roc-world` ABI](../../examples/roc-world/ABI.md), the [`roc-web-wasm` ABI](../../examples/roc-web-wasm/ABI.md), the [`roc-stdio` README](../../examples/roc-stdio/README.md), and the [`roc-world` Capability Protocol](../../examples/roc-world/ABI.md#capability-protocol).
- **Adapter entrypoints:** `program/main.roc` (`../../../examples/roc-world/platform.roc`) and `web/main.roc` (`../../../examples/roc-web-wasm/platform.roc`) expose `Game.program`; `stdio/main.roc` (`../../../examples/roc-stdio/platform.roc`) exposes `Game.stdio_program`.
- **Capability declarations:** `app.toml` declares `purity = "pure"` and `permissions = ["graph", "graph.read"]`, while `game/Game.roc:1607-1608` implements `wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"` (graph triples are emitted passively in `records` JSON without host capability requests).
- **Build wrapper contract:** `program/build.sh`, `web/build.sh`, and `stdio/build.sh` enforce a zero-argument interface (exiting with status `2` on unexpected arguments) and delegate to `pkgs/id/scripts/build-midway.sh`.
