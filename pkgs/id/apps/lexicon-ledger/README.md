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

## Chapters

| Chapter | Title                            | Glyphs                                       | Vocabulary                                        | Seed Editions                                                |
| ------- | -------------------------------- | -------------------------------------------- | ------------------------------------------------- | ------------------------------------------------------------ |
| 1       | Cloister of Garden / Observatory | 4 (`aln`, `brk`, `cyr`, `drn`)               | `seed`, `sun`, `water`, `grow`                    | Wraps `id-lexicon-ledger` (`Garden` even, `Observatory` odd) |
| 2       | The Tide Arch                    | 5 (`kai`, `mor`, `ven`, `tar`, `lir`)        | `anchor`, `harbor`, `tide`, `beacon`, `voyage`    | Harbor (even), Lighthouse (odd)                              |
| 3       | The Foundry Choir                | 6 (`ash`, `ren`, `dol`, `vex`, `cor`, `zin`) | `ember`, `anvil`, `bell`, `echo`, `iron`, `forge` | Smelter (even), Belfry (odd)                                 |

Every chapter provides tablet marks, multi-glyph inscriptions, and witness observations, plus a personal hypothesis journal (`note <g> <text>`).

**Goal:** decode all 15 glyphs across the 3 chapters (4, then 5, then 6 glyphs — escalating dialects). You have **6 strikes**: each rejected wave costs one strike (plus a growing score penalty), and the sixth seals the ledger — a loss (`outcome: "lost"`), after which only viewing and restarting are allowed. The board header always shows the goal and strikes left, warns at 2 strikes left, prices the next wrong wave, and shows wave readiness (`drafted/needed`) plus a live score breakdown. A declared button row (`Buttons: [clues] [wave] [hint] [undo] [notes] [next] [help]`, or `[again] [new] ...` after a win/loss) sits above the preserved text box.

## Confirmation Waves

- **Chapter 1** delegates directly to `Ledger.submit_for`: all 4 glyphs must be drafted and verified together with no per-glyph hint leak.
- **Chapters 2 & 3** use _Chants of Sennaar_-style batch confirmation waves: draft at least **3 unconfirmed glyphs** (or all remaining unconfirmed glyphs) and run `wave`. If every glyph in the wave matches, the entire batch locks in as confirmed; otherwise the wave rejects with no per-glyph leak.

## Controls

| Command                                       | Effect                                                                                             |
| --------------------------------------------- | -------------------------------------------------------------------------------------------------- |
| `guess <g> <word>` / `g` / `assign` / `draft` | Draft a glyph meaning (glyph by index `0..N-1`, `g<idx>`, or 3-letter code; word by text or index) |
| `clear <g>` / `c`                             | Clear an unconfirmed glyph draft, freeing its word                                                 |
| `note <g> <text>`                             | Save a sanitized hypothesis journal note for glyph `<g>`                                           |
| `wave` / `submit` / `confirm` / `verify`      | Verify the current batch of hypotheses                                                             |
| `undo` / `u`                                  | Revert the last draft, clear, or note edit (never reverts confirmed glyphs)                        |
| `hint` / `h`                                  | Reveal one unsolved glyph (`-40 pts`, max 3 per ledger, reveal-only — you draft it)                                     |
| `clues` / `tablets` / `witness`               | View all observations for the active chapter                                                       |
| `notes` / `journal`                           | Toggle the hypothesis journal view                                                                 |
| `chapter <1\|2\|3>` / `ch` / `next`           | Switch chapters; `next` from a finished chapter jumps to the next unsolved one                                                                            |
| `seed <n>`                                    | Restart deterministically with seed `n` (mod `1_000_000`)                                          |
| `again` / `retry` / `restart`                 | Restart the same seed (also the post-win/loss button)                                              |
| `new`                                         | Fresh ledger at the next seed (flips Garden/Observatory edition)                                   |
| `graph`                                       | Toggle `id.lexicon-ledger/v1:...` graph triples view                                               |
| `records`                                     | Toggle raw JSON export (`view` and `stdio_program`)                                                |
| `help` / `?` / `look` / `reset`               | Show help, return to glyph board, or reset current seed                                            |

## Scoring

- `+50` per confirmed glyph (`15` total = `750` pts)
- Chapter solve bonuses: `+200` (Ch 1), `+250` (Ch 2), `+300` (Ch 3)
- Perfect campaign bonus (all 3 solved, 0 wrong waves, 0 hints): `+250` pts (perfect total: `1750` pts)
- Penalties: `-15 × wrong_waves²` (next wrong wave costs `15 × (2·wrong_waves + 1)`, shown live), `-40` per hint used (max 3, clamped at `0`)
- Strikes: 6 wrong waves seal the ledger (`lost`); the board warns at 2 strikes left

## Export & Save Schemas

### `records` JSON

Emits a single valid JSON object with:

- `app_id`: `"lexicon-ledger"`
- `seed`, `edition`, `active_chapter`, `chapters_solved`, `confirmed_glyphs`, `total_glyphs`, `waves_passed`, `wrong_waves`, `strikes_left`, `hints_used`, `undo_count`, `score`
- `ledger_snapshot`: inner `id-lexicon-ledger` `LL1:G:...` or `LL1:O:...` token
- `graph_records`: array of `{ "subject", "predicate", "object" }` triples using `id.lexicon-ledger/v1:ledger`, `id.lexicon-ledger/v1:chapter:<1|2|3>`, and `id.lexicon-ledger/v1:glyph:ch<c>:<code>`
- `app_result`: standard completion record (`app_id`, `result_kind: "completion"`, `players: ["p1"]`, `score`, `outcome`, `summary`)

### Canonical Snapshot / Restore

`snapshot` emits `LL1:<seed>:<command_count>:<semicolon_separated_commands>`. Tape commands are **canonical**: word aliases typed at the text box (`g`, `assign`, `submit`, `ch`, `h`, …) normalize to the canonical verb, glyphs to their index, and words to their text (e.g. `g aln 2` records as `guess 0 water`), so equal play produces equal snapshots.
`restore` strictly validates the `LL1` tag, canonical decimal `seed` (`< 1000000`) and `command_count`, then replays every command from `init(seed)`, accepting each step only when the recorded command is exactly the canonical form of the taped command in that state — so pre-canonicalization alias tapes still restore, while malformed or tampered tokens (including raw inner `LL1:G:...` strings, and `seed`/`reset`/`again`/`new` inside a tape) fall back cleanly to `init(0)`.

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

- **Manifest:** `pkgs/id/apps/lexicon-ledger/app.toml` (`id = "lexicon-ledger"`, `version = "0.1.0"`, `route = "/lexicon-ledger"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/lexicon-ledger-web.wasm"`)
- **Purity & permissions:** `purity = "pure"`, `permissions = ["graph", "graph.read"]` (`game/Game.roc` `wants` returns the empty v1 envelope `{"v":1,"subscribe":[],"requests":[]}`; graph triples are emitted passively in `records` JSON)
- **Entrypoints & tests:** `program/`, `web/`, `stdio/`, and `game/Game.roc` (41 `expect` checks via `roc test pkgs/id/apps/lexicon-ledger/game/main.roc`)
