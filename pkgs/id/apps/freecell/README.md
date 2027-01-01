# FreeCell (freecell)

FreeCell solitaire for `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (#26271).

The app is pure: it reads no clock and no random source. Deal N comes from the classic numbered-deal generator, so deal 1 starts `JD 2D 9H JC 5D 7H 7C 5H` here and in other FreeCell programs that number their deals the same way. The same commands give the same game on every platform.

## Rules

1. All 52 cards are dealt face up into eight columns: seven cards in the first four and six in the rest.
2. Four free cells each hold one card. Four home piles build each suit up from the ace to the king.
3. A column takes a card one rank lower and of the other colour. An empty column takes any card.
4. Only the top card of a column or a free cell moves, but a run in order can move as one supermove. A supermove carries up to (free cells + 1) × 2^(empty columns) cards, not counting the column it moves to.
5. The deal is won when every home pile reaches its king, and lost (stuck) when no legal move remains; both are announced at once with a grade (S/A/B/C for a win by effective moves — moves plus hint/undo/restart weight — D/E/F for a loss by cards home), and `undo`, `restart` or `next` is the way out of a dead end. Reaching 13, 26 or 39 cards home is announced with the score. The table always shows a GOAL line, a DANGER line (free cells, low-move and grade-cap warnings; no exact legal-move oracle) and a state-aware `Buttons:` row.

A refused move, empty input, an unknown command or stray extra words changes nothing at all (not even the step count) and says why loudly, for example `ERROR: does_not_fit 5H on 6H` or `ERROR: empty_command - try help`. Only state-changing commands advance `steps`.

## Commands

| Command                         | Effect                                                                                                                                                               |
| ------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `move <from> <to> [count]`      | Move cards; `m` is short for `move`                                                                                                                                  |
| `move <from><to>`, `<from><to>` | The same, written as one word: `move 3a`, `1h`                                                                                                                       |
| `auto` (`a`)                    | Send home every card that no card still out could need                                                                                                               |
| `undo` (`u`)                    | Reverse the last move (one card of an `auto` run); costs 10 score, never refunded                                                                                    |
| `hint` (`tip`)                  | Name a legal move: home first, then a fitting column; limited (3/2/1 by level), costs 25 × level, never refunded                                                     |
| `score` (`status`)              | Show score, level, hints left, restarts and grade: 100/card home + 500 won − 2/move − hint/undo/restart costs                                                        |
| `next`                          | After a win: next deal, level up, penalties clear. After a loss: next deal, level eases (floor 1), penalties clear. Mid-deal: abandon, same level, penalties carried |
| `new <deal>` / `next <deal>`    | Pick deal 1 to 1000000 by seed; level and penalties carry (no seed-replay reset), replaying the same played deal charges a restart                                   |
| `restart` (`reset`)             | Deal the same number again, keeping level and penalties; costs 50 once the deal has been played/hinted/undone                                                        |
| `help` (`rules`), `quit`        | Show the commands, or end the session                                                                                                                                |

Commands are case-insensitive and aliases (`mv`, `status`, `reset`, `rules`, `exit`, plus the legacy capitalised labels) drive the same commands. The `Buttons:` row and the default-controls deck buttons are the exact lowercase commands available right now — e.g. `Buttons: auto | undo | hint | score | next | restart | help | quit` — omitting dead ones (no `undo` before a move, no `hint` when spent, no `auto`/`hint` once won or stuck), so a tap, a text-box entry and a terminal line run the identical command. Stray extra words and an explicit move count of 0 are refused with a usage error.

Places are columns `1` to `8`, free cells `a` to `d` and home `h`. Between columns, a move with no count carries the run whose lowest card fits the column it lands on, or, onto an empty column, the longest run the supermove capacity allows. Give a count, as in `move 2 5 3`, to move a shorter run onto an empty column.

`auto` sends a card home when it fits there and both home piles of the other colour already hold the rank below it. Aces and twos always go.

## Records and saves

Records carry the deal number, level, hints/undos/restarts used, grade, the columns, the free cells, the home piles, the move count, the journal and an `app_result` whose outcome is `won`, `stuck` or `in_progress`.

A snapshot holds the same table plus additive `level`, `hints_used`, `undos_used`, `restarts_used` and `check` fields; a legacy snapshot without them restores at level 1 with no penalties. A restore refuses a snapshot that does not hold each of the 52 cards exactly once (counting the cards each home pile stands for), a checked snapshot whose `check` does not match its table and counters (a tampered near-win), or oversized journal entries/messages, and starts deal 1 instead; absurd move/step/penalty counts are clamped.

## Manifest metadata (`app.toml`)

- **App ID / Route:** `freecell` (`name = "FreeCell"`, `version = "0.1.0"`, `primary_genre = "card"`, `genres = ["card", "tabletop"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/freecell"`)
- **Supported platforms (8):** `["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`
- **Surface & bundle:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/freecell-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (matches `wants = |_model| "{}"` at `core/App.roc:143` and 27 inline `expect` tests in `core/App.roc`)

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/freecell/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/freecell/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/freecell/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/freecell/stdio/build.sh
```

The layout follows the other card games here: the game lives in `core/App.roc`, and the `program/`, `web/` and `stdio/` adapters each wrap it.

## Host ABI & Platform Contracts

- **Core entrypoint & purity:** [`core/App.roc`](core/App.roc) exports the 8-field `App.program` record (lines 75–85: `init`, `update`, `view`, `layout`, `records`, `wants`, `snapshot`, `restore`) and `App.stdio_program` (lines 87–92) with `wants = |_model| "{}"` (`core/App.roc:143`, per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)), matching [`app.toml`](app.toml) (`purity = "pure"`, `permissions = []`).
- **Host adapters:** [`program/main.roc`](program/main.roc) ([`roc-world/platform.roc`](../../examples/roc-world/platform.roc), [`roc-world/ABI.md`](../../examples/roc-world/ABI.md)) and [`web/main.roc`](web/main.roc) ([`roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc), [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md), bundle `web/freecell-web.wasm`) bind `App.program`; [`stdio/main.roc`](stdio/main.roc) ([`roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc), [`roc-stdio/README.md`](../../examples/roc-stdio/README.md), [`stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)) binds `App.stdio_program` directly.
- **Web & text-protocol routing:** `[interfaces.web]` declares `mode = "adapter"` at `route = "/freecell"`, and the remaining declared adapters (`roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) share the same deterministic `semantic` surface (`line_mode = true`).

## Scheduled Checks & Fleet Registry

Recurring CI verification covering the `freecell` Roc Plaza solitaire app (`pkgs/id/apps/freecell`) is cataloged in the [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md):

- [ID Roc Game Checks](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *` UTC daily)
- [ID Workspace Checks](../../../../.github/workflows/id-check.yml) (`41 8 * * *` UTC daily)

## Manifest Drift Audit

- **Audit timestamp:** `2027-01-01T18:23:27Z` (`2027-01-01T12:23:27-06:00`)
- **Base commit:** `c3437956318d2691962e25240f32fc2e5fdd1e0f`
- **Executor model:** `Gemini` (runtime exposes only the generic model name `Gemini`)
- **Selection seed:** `Gemini|2027-01-01T18:23:27Z|2027-01-01T12:23:27-06:00`
- **Manifest status:** 0 code/manifest drift across `app.toml`, `core/App.roc`, and this `README.md`.
- **Verified manifest fields:** `id = "freecell"`, `version = "0.1.0"`, `primary_genre = "card"`, `genres = ["card", "tabletop"]`, `[program]` `kind = "roc-world"` (`source = "program/"`), `[interfaces.web]` `mode = "adapter"` (`route = "/freecell"`), `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/freecell-web.wasm"`, `purity = "pure"`, `permissions = []`.
- **Static source verification:** 27 inline `expect` declarations in `core/App.roc`; `wants` at lines `143` matches `wants = |_model| "{}"`. Not compiled by producer (`compiled_by_producer: false`).
