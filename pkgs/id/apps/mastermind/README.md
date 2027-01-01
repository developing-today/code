# Mastermind (mastermind)

Mastermind, the code-breaking game, declaring all eight platforms in `app.toml` (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) with `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, and `permissions = []` (#26143).

The app is pure: it reads no clock and no random source. A seed from 1 to 1000000 sets the secret code, so code 3 is always `PGGY`. The same seed and guesses give the same game on every platform.

## Rules

1. The secret is four pegs, each one of six colours: `R` red, `O` orange, `Y` yellow, `G` green, `B` blue and `P` purple. A colour may repeat.
2. Each guess is four colours. It gets a black key peg for each guess peg of the right colour in the right place, and a white key peg for each other guess peg whose colour is still in the secret. A colour never scores more often than it appears in the secret, so `RRRR` against `RRGB` scores 2 black and no white.
3. Four black pegs win. Running out of guesses loses, and so does `resign`. Either way the secret is shown. A level-1 game allows ten guesses; winning and taking `next` deals the next code one level harder, with one fewer guess (floor six).
4. The secret stays out of the view and the records until the game ends, apart from a peg revealed by a paid `hint`.
5. The board counts how many of the 1296 codes still fit every score so far (and any hinted peg). That count is the progress meter: it starts at 1296 and reaches one when the code is forced.
6. A repeat guess, or one that contradicts an earlier score or hint, still spends its row but is warned about instead of silently wasting it. The last two rows carry a danger warning (`2 guesses left`, then `DANGER: last guess`).

Scoring: a win banks 1000 plus 100 per level above the first, minus 80 per guess used, 150 per hint and 50 per undo, with a floor of 100. The live score in the status line is what a win on the next guess would pay; a loss banks 0. Wins are graded `S` (three guesses or fewer, unaided), `A` (five or fewer), `B` (seven or fewer) or `C`; a loss grades `F`.

A refused command changes nothing and says why, for example `ERROR: wrong_length 3 need 4`, `ERROR: unknown_colour use R O Y G B P` or `ERROR: game_over won`.

## Commands

| Command                | Effect                                                                 |
| ---------------------- | ---------------------------------------------------------------------- |
| `guess <four colours>` | Score a guess; `g` is short for `guess`                                |
| `suggest` (`s`)        | Name a code that fits every score so far, and count how many still fit |
| `auto`                 | Play the suggested code as this row's guess                            |
| `hint` (`h`)           | Reveal one peg, −150 score, at most twice                              |
| `undo` (`u`)           | Take back the last guess, −50 score; can undo running out of rows      |
| `next`                 | After a win, deal the next code one level harder (one fewer guess)     |
| `resign`               | Give up and see the secret                                             |
| `new [seed]`           | Start code 1 to 1000000, or the next code, back at level 1             |
| `restart`              | Start the same code again at the same level                            |
| `help`, `quit`         | Show the commands, or end the session                                  |

Colours can be written as letters in either case or as the digits 1 to 6, with or without spaces: `guess RGBY`, `g r g b y` and `g 1 4 5 3` are the same guess.

`suggest` and `auto` are worked out from the public board alone — the guesses, their scores and any peg a hint has already revealed — never from the secret, so they cannot leak it. The suggested code is a fitting code with the most distinct colours (the opening suggestion is `ROYG`), earliest in colour order on a tie. The semantic view's button row offers Guess, Suggest, Auto guess, Hint, Undo, Next code, Resign, New code, Restart and Help.

## Records and saves

Records carry the code number, the secret as `????` until the game ends (hinted pegs shown), the guesses with their black and white scores, the rows left, the score, grade, candidate count and danger flag, the level and hint count, the journal and an `app_result` whose outcome is `won`, `lost` or `in_progress`.

A snapshot holds the seed, the guesses, whether the player resigned, the hint and undo counts, the level and the journal. A restore deals the seed again and replays the guesses, so the scores are worked out again rather than read. It refuses a snapshot with a guess that is not four known colours, more guesses than its level allows, an absurd level or undo count, or a guess after a win, and starts code 1 instead. Older snapshots without the hint/undo/level fields still restore at level 1.

## Build and test

From the repository root:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/mastermind/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/mastermind/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/mastermind/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/mastermind/stdio/build.sh
```

The layout follows the other games here: the game lives in `core/App.roc`, and the `program/`, `web/` and `stdio/` adapters each wrap it.

## Manifest & Platforms

- **Manifest:** `pkgs/id/apps/mastermind/app.toml` (`id = "mastermind"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`, `route = "/mastermind"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/mastermind-web.wasm"`)
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`core/App.roc` `wants = |_model| "{}"`)
- **Entrypoints & tests:** `program/`, `web/`, `stdio/`, and `core/App.roc` (30 `expect` checks via `roc test pkgs/id/apps/mastermind/core/main.roc`)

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
- **Wants & Capabilities ([`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), [`roc-world` Capability Protocol](../../examples/roc-world/ABI.md#capability-protocol))**:
  [`core/App.roc`](core/App.roc) (lines 249–250) implements `wants = |_model| "{}"`,
  matching `purity = "pure"` and `permissions = []` in [`app.toml`](app.toml).

## Fleet Schedule & CI References

Automated checks and scheduled runs covering `pkgs/id` components are tracked in the repository's central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (UTC).
- [id-check.yml](../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (UTC).

### Manifest (`app.toml`) Audit

Audited line-by-line against [`app.toml`](app.toml), [`core/App.roc`](core/App.roc), [`program/main.roc`](program/main.roc), [`web/main.roc`](web/main.roc), [`stdio/main.roc`](stdio/main.roc), and host ABI docs on `2027-01-01T03:07:33Z` (`origin/main` `64db582ebc91`, producer `Gemini`, 0 code-level drift):

| Manifest section             | Declared value (`app.toml`)                                                                                                                                                                                            | Verified source / contract alignment                                                                                                                                                                                                |
| ---------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `[app]`                      | `id = "mastermind"`, `name = "Mastermind"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`                                                                                            | Matches `records` `app_id = "mastermind"` (`core/App.roc:595,613`) and directory `pkgs/id/apps/mastermind/`.                                                                                                                        |
| `[program]`                  | `kind = "roc-world"`, `source = "program/"`                                                                                                                                                                            | [`program/main.roc`](program/main.roc) (`L10`) binds `App.program` (`core/App.roc:64`) to [`roc-world`](../../examples/roc-world/platform.roc); standalone [`program/build.sh`](program/build.sh) builds `program/mastermind.wasm`. |
| `[interfaces.web]`           | `mode = "adapter"`, `route = "/mastermind"`                                                                                                                                                                            | [`web/main.roc`](web/main.roc) (`L10`) binds `App.program` to [`roc-web-wasm`](../../examples/roc-web-wasm/platform.roc); standalone [`web/build.sh`](web/build.sh) builds `web/mastermind-web.wasm`.                               |
| `[platforms]` (targets)      | 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/mastermind-web.wasm"` | [`stdio/main.roc`](stdio/main.roc) (`L10`) binds `App.stdio_program` (`core/App.roc:71`); standalone [`stdio/build.sh`](stdio/build.sh) builds `stdio/mastermind-stdio`. `core/App.roc` has 30 inline `expect` checks (`L711-957`). |
| `[platforms]` (capabilities) | `purity = "pure"`, `permissions = []`                                                                                                                                                                                  | `wants = \|_model\| "{}"` (`core/App.roc:249-250`) declares no host subscriptions or capability requests, conforming to [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md).                                              |
