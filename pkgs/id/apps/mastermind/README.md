# Mastermind (mastermind)

Mastermind, the code-breaking game, declaring all eight platforms in `app.toml` (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) with `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, and `permissions = []` (#26143).

The app is pure: it reads no clock and no random source. A seed from 1 to 1000000 sets the secret code, so code 3 is always `PGGY`. The same seed and guesses give the same game on every platform.

## Rules

1. The secret is four pegs, each one of six colours: `R` red, `O` orange, `Y` yellow, `G` green, `B` blue and `P` purple. A colour may repeat.
2. Each guess is four colours. It gets a black key peg for each guess peg of the right colour in the right place, and a white key peg for each other guess peg whose colour is still in the secret. A colour never scores more often than it appears in the secret, so `RRRR` against `RRGB` scores 2 black and no white.
3. Four black pegs win. Ten guesses without them lose, and so does `resign`. Either way the secret is shown.
4. The secret stays out of the view and the records until the game ends.

A refused command changes nothing and says why, for example `ERROR: wrong_length 3 need 4`, `ERROR: unknown_colour use R O Y G B P` or `ERROR: game_over won`.

## Commands

| Command                | Effect                                    |
| ---------------------- | ----------------------------------------- |
| `guess <four colours>` | Score a guess; `g` is short for `guess`   |
| `resign`               | Give up and see the secret                |
| `new [seed]`           | Start code 1 to 1000000, or the next code |
| `restart`              | Start the same code again                 |
| `help`, `quit`         | Show the commands, or end the session     |

Colours can be written as letters in either case or as the digits 1 to 6, with or without spaces: `guess RGBY`, `g r g b y` and `g 1 4 5 3` are the same guess.

## Records and saves

Records carry the code number, the secret as `????` until the game ends, the guesses with their black and white scores, the rows left, the journal and an `app_result` whose outcome is `won`, `lost` or `in_progress`.

A snapshot holds the seed, the guesses, whether the player resigned and the journal. A restore deals the seed again and replays the guesses, so the scores are worked out again rather than read. It refuses a snapshot with a guess that is not four known colours, more than ten guesses or a guess after a win, and starts code 1 instead.

## Build and test

From `pkgs/id`, inside `nix develop`:

```sh
roc test apps/mastermind/core/main.roc
bash apps/mastermind/program/build.sh
bash apps/mastermind/web/build.sh
bash apps/mastermind/stdio/build.sh
```

The layout follows the other games here: the game lives in `core/App.roc`, and the `program/`, `web/` and `stdio/` adapters each wrap it.

## Manifest & Platforms

- **Manifest:** `pkgs/id/apps/mastermind/app.toml` (`id = "mastermind"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`, `route = "/mastermind"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/mastermind-web.wasm"`)
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`core/App.roc` `wants = |_model| "{}"`)
- **Entrypoints & tests:** `program/`, `web/`, `stdio/`, and `core/App.roc` (24 `expect` checks via `roc test pkgs/id/apps/mastermind/core/main.roc`)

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
