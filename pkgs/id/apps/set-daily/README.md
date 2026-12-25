# Set Daily (set-daily)

A daily-style Set puzzle for `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (`default_surface = "semantic"` via `Ui.render_json`, #26202).

The app is pure: it reads no clock and no random source. A seed from 1 to 1000000 picks one of ten bank deals, each found by search to hold exactly six sets. The seed then renames the forms of each feature, which keeps every set a set, and shuffles the cards. Every deal therefore holds exactly six sets. The same seed and guesses give the same game on every platform.

## Rules

1. Each of the twelve cards, `A` to `L`, has four features with three forms each: a count (one, two or three), a colour (red, green or purple), a shading (solid, striped or open) and a shape (diamond, oval or squiggle).
2. A set is three cards where each feature is the same on all three or different on all three.
3. The puzzle is solved when all six sets are found.

A guess that is not a set says which feature breaks the rule, for example `ERROR: not_a_set A B D: the counts are neither all the same nor all different`. A guess for a set already found, or any guess after the solve, is refused too. A refused guess changes nothing.

## Commands

| Command             | Effect                                        |
| ------------------- | --------------------------------------------- |
| `set <three cards>` | Claim a set; `s` is short for `set`           |
| `hint`              | Name a card in a set not yet found            |
| `new [seed]`        | Start puzzle 1 to 1000000, or the next puzzle |
| `restart`           | Start the same puzzle again                   |
| `help`, `quit`      | Show the commands, or end the session         |

Cards can be named in either case, with or without spaces: `set A C F` and `s acf` are the same guess.

## Records and saves

Records carry the puzzle number, the cards in words, the sets found so far, the hint count, the journal and an `app_result` whose outcome is `solved` or `in_progress`. Records never list the sets still to find.

A snapshot holds the seed, the sets found, the hint count and the journal. A restore deals the seed again and refuses found sets that are not sets of that deal, or that repeat, and starts puzzle 1 instead.

## Build and test

From `pkgs/id`, inside `nix develop`:

```sh
roc test apps/set-daily/core/main.roc
bash apps/set-daily/program/build.sh
bash apps/set-daily/web/build.sh
bash apps/set-daily/stdio/build.sh
```

The layout follows the other games here: the game lives in `core/App.roc`, and the `program/`, `web/` and `stdio/` adapters each wrap it.

## Manifest contract (`app.toml`)

- **Identity:** `id = "set-daily"`, `name = "Set Daily"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`
- **Program & web adapter:** `[program]` `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/set-daily"`
- **Platforms & surface:** `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/set-daily-web.wasm"`
- **Capabilities & purity:** `purity = "pure"`, `permissions = []` (matches `wants = |_model| "{}"` in `core/App.roc`, covered by 14 inline `expect` tests)
- **Build outputs:** `program/set-daily.wasm`, `web/set-daily-web.wasm`, and `stdio/set-daily-stdio`

Live score (100 per set, +300 solve, -25 per hint, -10 per miss) with a grade on solving, `undo` takes back the last set found, and `next` deals the following puzzle. Button row: `[Hint] [Undo] [Next] [Reset]`.
