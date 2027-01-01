# Set Daily (set-daily)

A daily-style Set puzzle for `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (`default_surface = "semantic"` via `Ui.render_json`, #26202).

The app is pure: it reads no clock and no random source. A seed from 1 to 1000000 picks one of ten bank deals, each found by search to hold exactly six sets. The seed then renames the forms of each feature, which keeps every set a set, and shuffles the cards. Every deal therefore holds exactly six sets. The same seed and guesses give the same game on every platform.

## Rules

**GOAL: find all 6 sets among cards A–L before your strikes run out.**

1. Each of the twelve cards, `A` to `L`, has four features with three forms each: a count (one, two or three), a colour (red, green or purple), a shading (solid, striped or open) and a shape (diamond, oval or squiggle).
2. A set is three cards where each feature is the same on all three or different on all three.
3. The puzzle is solved when all six sets are found. A wrong set claim is a **strike** (the notice says which feature breaks the rule, e.g. `ERROR: not_a_set A B D: the counts are neither all the same nor all different - strike 1 of 6`); running out of strikes loses the puzzle. With one strike left every view carries a `DANGER: one strike left` notice. Malformed guesses (wrong card count, unknown or repeated card, a set already found) are refused with a reason and cost no strike.
4. `hint` names a card in a set not yet found. Hints are capped per puzzle and each costs more score than the last (25, then 50, then 75), as does each strike (10, then 20, then 30, …), so probing and hint-spamming cannot be farmed at a zero score floor.
5. Solving banks the puzzle score into a running **total**, once per seed: rematching or revisiting a solved puzzle never banks it twice. `next` after a solve raises the **level** — sets pay more (100 + 25 per level above 1, solve bonus 300 + 50 per level) but strikes allowed shrink (6/5/4/3 at levels 1/2/3/4+) and hints allowed shrink (3, then 2 from level 3). Skipping or losing keeps the level.
6. Endings are terminal but never dead ends: after a solve or a loss, `next` moves on and `rematch` retries the same puzzle at the same level with the total preserved. `restart` and `reset` likewise restart the same puzzle without dropping level, total or banked seeds. `undo` takes back the last set found (hints and strikes stay spent, so undo-and-refind cannot farm score) but cannot undo an ending. `giveup` concedes the puzzle as a loss.

Live score is shown in the status line with level, hints/strikes used and left, and total; solving also earns a grade (S/A/B/C by hints + strikes).

## Commands

Commands are case-insensitive word aliases, normalized before anything is recorded, so the journal and snapshots stay canonical. The declared button row —

`Buttons: [Set] [Hint] [Undo] [Next] [New] [Rematch] [Restart] [Reset] [Help] [Quit]`

— works verbatim as typed commands (in any case) from the text box or the terminal, driving the same commands as the semantic-UI actions.

| Command                      | Effect                                                       |
| ---------------------------- | ------------------------------------------------------------ |
| `set <three cards>`          | Claim a set; `s`, `claim` and `guess` are aliases            |
| `hint`                       | Name a card in a set not yet found (capped, escalating cost) |
| `undo`                       | Take back the last set found                                 |
| `next` (`skip`)              | Next puzzle; after a solve this raises the level             |
| `new [seed]`                 | Puzzle 1 to 1000000 (level/total preserved), or the next one |
| `rematch` (`again`, `retry`) | Retry the same puzzle, level/total preserved                 |
| `restart`, `reset`           | Restart the same puzzle, level/total preserved               |
| `giveup` (`concede`)         | Concede the puzzle as a loss                                 |
| `help` (`?`), `usage`        | Show the commands                                            |
| `quit` (`q`, `exit`)         | End the session                                              |

Cards can be named in either case, with spaces or commas or neither: `set A C F`, `set A,C,F` and `s acf` are the same guess. Empty input, unknown commands, stray arguments and invalid seeds/cards all answer with an `ERROR:` notice and change nothing else.

## Records and saves

Records carry the puzzle number, the cards in words, the sets found so far, hint/strike counts and allowances, level, total, the journal and an `app_result` whose outcome is `solved`, `lost` or `in_progress`. Records never list the sets still to find.

A snapshot holds the seed, the sets found, hint/strike counts and the journal under the original `SETDAILY1` keys, plus additive `level`, `total`, `banked` and `lost` keys. A restore deals the seed again and refuses found sets that are not sets of that deal, or that repeat, and starts puzzle 1 instead. A legacy snapshot without the additive keys restores at level 1, with total/banked derived if it was already solved so it cannot be banked again.

## Host ABI & Platform Contracts

Declared in `app.toml` and `core/App.roc`:

- **App metadata:** `id = "set-daily"`, `name = "Set Daily"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`
- **Program & web adapter:** `[program]` `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/set-daily"`
- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/set-daily-web.wasm"`)
- **Source & WANTS contract:** `purity = "pure"`, `permissions = []`; `core/App.roc` (21 inline `expect` tests) implements `wants = |_model| "{}"` at `core/App.roc:227`, conforming to the [`roc-world` ABI](../../examples/roc-world/ABI.md), [`roc-web-wasm` ABI](../../examples/roc-web-wasm/ABI.md), and [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md).
- **Host adapters:**
  - `program/main.roc` (`roc-world`): binds `App.program`
  - `web/main.roc` (`roc-web-wasm`, bundle `web/set-daily-web.wasm`): binds `App.program`
  - `stdio/main.roc` (`roc-stdio`): binds `App.stdio_program`

## Build and test

From the repository root (remote CI is the supported verification path; `core/App.roc` contains 21 inline `expect` tests):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/set-daily/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/set-daily/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/set-daily/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/set-daily/stdio/build.sh
```

Build pipelines:

- `program/build.sh` builds `program/set-daily.wasm` (`--target=wasm32 --wasm-memory=8454144`), runs `wasm-opt -Os --all-features`, `wasm-tools strip`, and `wasm-tools validate`.
- `web/build.sh` builds `web/set-daily-web.wasm` (`--target=wasm32 --wasm-memory=8454144`), runs `wasm-opt -Os --all-features`, `wasm-tools strip`, `wasm-tools validate`, and enforces `wasm_size_budget set-daily set-daily-web.wasm` via `../../../examples/wasm-size-budget.sh`.
- `stdio/build.sh` builds `stdio/set-daily-stdio` (`--target=x64musl`).

## Manifest Drift Audit

Line-by-line audit of [`app.toml`](app.toml) against [`core/App.roc`](core/App.roc) (996 lines), platform entrypoints (`program/main.roc`, `web/main.roc`, `stdio/main.roc`), and build scripts (`program/build.sh`, `web/build.sh`, `stdio/build.sh`) at base commit `c2e4bce883b8` confirms **zero manifest/source drift**:

- **Identity & routing:** `id = "set-daily"`, `name = "Set Daily"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/set-daily"`.
- **Platforms & bundle:** `supported` matches all 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface = "semantic"`, `line_mode = true`, and `wasm_bundle = "web/set-daily-web.wasm"` matches `web/build.sh`.
- **Purity, capabilities & source anchors:** `purity = "pure"` and `permissions = []` match `wants = |_model| "{}"` (`core/App.roc:226-227`), with `App.program` (`53-59`), `App.stdio_program` (`66`), `layout` (`553-554`), `records` (`601-633`, emitting `"app_id": "set-daily"`), `snapshot` (`641-655`), `restore` (`659-708`), and `21` inline `expect` checks (`740-984`).
- **Census verification:** Run `python3 -I pkgs/id/scripts/roc_app_census.py --check --app set-daily` alongside the `roc test` and build commands above.

### Records JSON Schema & Checkpoint Anchors

Verified against `records : Model -> Str` (`core/App.roc:601-633`), `snapshot : Model -> Str` (`core/App.roc:641-655`), and `restore : Str -> Model` (`core/App.roc:659-708`) in [`core/App.roc`](core/App.roc):

| JSON path                | Type       | Description / Source                                                                                 |
| ------------------------ | ---------- | ---------------------------------------------------------------------------------------------------- |
| `app_id`                 | `string`   | Constant `"set-daily"` (`core/App.roc:603`).                                                         |
| `puzzle`                 | `number`   | Active deal seed (`1..1000000`, `model.seed`).                                                       |
| `cards`                  | `string[]` | Twelve dealt card descriptions (`card_lines(model)`).                                                |
| `found`                  | `string[]` | Found set triples formatted via `triple_text`.                                                       |
| `sets_total`             | `number`   | Constant `6` (`set_count`).                                                                          |
| `hints`                  | `number`   | Hints spent on the current puzzle (`model.hints`).                                                   |
| `misses`                 | `number`   | Wrong set claims (strikes) on the current puzzle (`model.misses`).                                   |
| `score`                  | `number`   | Current puzzle score (`score(model)`).                                                               |
| `solved`                 | `boolean`  | Whether all 6 sets are found (`solved(model)`).                                                      |
| `journal`                | `string[]` | Canonicalized command history (`model.journal`).                                                     |
| `steps`                  | `number`   | Command step counter (`model.steps`).                                                                |
| `last_msg`               | `string`   | Latest status or `ERROR:` message (`model.last_msg`).                                                |
| `level`                  | `number`   | Current difficulty level (`model.level`).                                                            |
| `total`                  | `number`   | Cumulative banked score across solved seeds (`model.total`).                                         |
| `strikes_left`           | `number`   | Remaining strikes before loss (`strikes_left(model)`).                                               |
| `hints_left`             | `number`   | Remaining hints for this puzzle (`hints_left(model)`).                                               |
| `lost`                   | `boolean`  | Whether the puzzle ended in a loss (`model.lost`).                                                   |
| `app_result.app_id`      | `string`   | Constant `"set-daily"` (`core/App.roc:623`).                                                         |
| `app_result.result_kind` | `string`   | Constant `"score"` (`core/App.roc:624`).                                                             |
| `app_result.players`     | `string[]` | Constant `["p1"]` (`core/App.roc:625`).                                                              |
| `app_result.score`       | `number`   | Mirrors `score(model)`.                                                                              |
| `app_result.total`       | `number`   | Mirrors `model.total`.                                                                               |
| `app_result.level`       | `number`   | Mirrors `model.level`.                                                                               |
| `app_result.outcome`     | `string`   | `"solved"`, `"lost"`, or `"in_progress"`.                                                            |
| `app_result.summary`     | `string`   | `"<found> of 6 sets found with <hints> hints and <misses> strikes at level <level>, total <total>"`. |

- **Checkpoints (`SETDAILY1` JSON)**: `snapshot` (`core/App.roc:641-655`) encodes 12 keys (`v`, `seed`, `found`, `hints`, `misses`, `journal`, `steps`, `last_msg`, `level`, `total`, `banked`, `lost`); `restore` (`core/App.roc:659-708`) re-deals the seed, validates distinct legal sets, and upgrades legacy snapshots without additive keys.
