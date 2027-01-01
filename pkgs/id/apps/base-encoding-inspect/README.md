# Base Encoding Inspector

Turn a line of text or some bytes into hex, base32, base58, base64 and base64url, decode any of them back, and find out where encoded text goes wrong. `encode hello` gives `aGVsbG8=` in base64 and `NBSWY3DP` in base32, as RFC 4648 defines them, and `Cn8eVZg` in base58 with the Bitcoin alphabet.

Commands:

- `encode <text>` shows the UTF-8 bytes of the text in every encoding.
- `hex`, `base32`, `base58`, `base64` or `base64url` and encoded text decodes it, then shows the bytes in every encoding and as text when they are printable UTF-8. Hex may be split by spaces, like `hex 68 65 6c`.
- `detect <text>` tries every decoder and says which accept the text and why the others refuse it.
- `example`, `help` and `reset` work across hosts. Commands must be single-line and at most 1024 UTF-8 bytes (`limit = 1024` via `Commands.read(canonical_command(raw), limit)` in `core/App.roc`).

Invalid input is named by its first bad character and its position, counted from 1, and the previous result stays on screen. Hex and base32 accept either case. `=` padding is optional when decoding but must fill out the last block when present, and unused bits in the last character must be zero, so each byte string has exactly one accepted encoding. Base58 writes each leading zero byte as `1` and leaves out `0`, `O`, `I` and `l`.

The encodings come from the pure Roc package [id-encoding](../../packages/id-encoding/README.md), checked against the RFC 4648 and Bitcoin Core test vectors; `test-web.mjs` checks the app against Node's own hex and base64 and independent base32 and base58 encoders. It makes no network requests.

The issue's fixture lists `StV1DL6CwTryKyV` as base58 for `hello`; that string is the base58 of `hello world`, and `base58 StV1DL6CwTryKyV` decodes to it.

## Decode challenge

`play` (also `start`, `begin`, `next`, `again` or `restart`) starts the arcade game. The panel carries a `GOAL: clear all 6 decode rounds` line before, during and after a game, and always ends with the verbatim button row `Buttons: [play] [guess] [hint] [undo] [next] [quit] [reset]`, whose labels are exact commands the parser accepts (the text box and Quake terminal take the same commands, in any case: `PLAY`, `Guess cat` and `[hint]` all work). Each round shows one encoded word — hex, base64, base32, base58, a longer base64, then a longer hex — and `guess <word>`, or just the word on its own, answers it; guesses ignore case. The init seed picks one of three word sets with the same encodings and word lengths, and each new game after the first advances to the next set, so replaying does not repeat the same answers. You have 3 lives with 3 tries each in the first cycle; a wrong guess spends a try, running out of tries spends a life and resets the tries on the same round, and running out of lives ends the game and reveals the word. The panel and the score report carry a `DANGER` warning on the last try or last life. A correct guess scores 100 points a round times the round number, plus a streak bonus from the third straight correct guess on, less 25 for each try spent and 15 for each hint taken, so a clean run scores 2200 and the worst winning run 1620. The finished cycle is graded on its own score — A at 2100, B at 1900, C at 1700, D at 1000, otherwise F — in the win/lose panel, message and `score` report. `next` after a win banks the cycle score into the displayed total and starts a harder cycle with one fewer starting life (2, then 1) on the next word set; `next` after a loss or `play` after quitting keeps the bank but discards the unfinished cycle's score. `hint` (or `clue`) gives up to 2 hints a round — first a tip about the encoding, then the first letter and length — at 15 points each, deducted from the round's award or, if you quit or lose first, from the cycle score and then the bank, so a hint is never free; taken hints stay visible in the panel. `undo` takes back a correct guess only (the round advance, or the win): a wrong guess, a hint and a loss cannot be undone, so tries, hint points and lives already spent are never refunded. There is no `skip` or `reveal`; asking is refused and spends no try. `score` (or `status`) reports the total, bank, cycle, round, lives, tries, streak and hints, and `quit` (or `give up`) ends the game early without revealing the word. A guess must be one word, and trailing junk after a no-argument command is refused; neither spends a try, and every refusal says why.

While a game is running the inspector commands (`encode`, `hex`, `base32`, `base58`, `base64`, `base64url`, `detect`, and `example`) are paused and the previous inspector result is hidden from the panel, so the tool cannot decode the round for you — not even via an earlier `example`, which encodes a round answer — and `reset` is paused too, so it cannot wipe a game in progress; `help` still works. With no game running, `reset` clears the finished game and the bank but keeps the inspector result and command, advancing the word set after a played game so it cannot farm a bank or replay known answers. With no game running the inspector otherwise behaves exactly as before, and old snapshots (the inspector command alone) still restore; a game is saved after the command as a `|game` suffix (with the word-set variant as an extra field when it is not the first set, and bank and cycle as two further fields only once a cycle has been banked, so every older snapshot core is byte-identical) followed by a `|msg` suffix carrying the panel message and its ok flag, so a hint, a wrong guess or a paused-tool refusal restores exactly. Snapshots written before the `|msg` suffix still restore, with the message their fields imply. Restore refuses game fields no real play can reach — scores above what a clean run earns, a bank larger than the cycles won could have banked, more lives than the cycle starts with, impossible round/lives/tries shapes, and undo states that are not one legal step from the current fields.

## Platforms and build

`app.toml` (`id = "base-encoding-inspect"`, `name = "Base Encoding Inspector"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/base-encoding-inspect"`) declares `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` with `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []` (`wants = |_model| "{}"` in `core/App.roc`), and `wasm_bundle = "web/base-encoding-inspect-web.wasm"`.

`core/App.roc` wraps `program` with `Panel.keep_status`, renders `layout` via `Panel.with_help(panel(model), "Try an example")`, emits `records = |model| Panel.records(panel(model))`, and exports `stdio_program` for line-oriented hosts. `snapshot` returns `model.command` when no game is active or `<snapshot_core> |msg <0|1> <message>` (carrying `|game ...` fields) otherwise; `restore` tries `restore_game` first and falls back to `legacy_restore` requiring `snapshot(restored) == text`.

From the repository root inside the pinned `pkgs/id` Nix development shell:

```sh
nix develop ./pkgs/id --command roc check pkgs/id/apps/base-encoding-inspect/core/App.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/base-encoding-inspect/core/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/base-encoding-inspect/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/base-encoding-inspect/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/base-encoding-inspect/stdio/main.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/base-encoding-inspect/core/main.roc  # 51 inline expect checks in core/App.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/base-encoding-inspect/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/base-encoding-inspect/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/base-encoding-inspect/stdio/build.sh
nix develop ./pkgs/id --command node pkgs/id/apps/base-encoding-inspect/test-web.mjs
nix develop ./pkgs/id --command python3 -I pkgs/id/scripts/roc_app_census.py --check --app base-encoding-inspect
```

## Host ABI & Platform Contracts

`base-encoding-inspect` targets three Roc platform bindings (`program/main.roc`, `web/main.roc`, `stdio/main.roc`) alongside multi-protocol adapter delivery declared in `app.toml` (`supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`, `[interfaces.web] mode = "adapter"`, `route = "/base-encoding-inspect"`, `wasm_bundle = "web/base-encoding-inspect-web.wasm"`):

- **`roc-world`** (`program/main.roc` -> `App.program` at `core/App.roc:21` via `Panel.keep_status`): Binds [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) implementing the [`roc-world` Host ABI](../../examples/roc-world/ABI.md) for host execution and semantic/text protocol adapters (`roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).
- **`roc-web-wasm`** (`web/main.roc` -> `App.program` at `core/App.roc:21`): Binds [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) implementing the [`roc-web-wasm` Host ABI](../../examples/roc-web-wasm/ABI.md) for browser WASM adapter delivery at `/base-encoding-inspect`.
- **`roc-stdio`** (`stdio/main.roc` -> `App.stdio_program` at `core/App.roc:28`): Binds [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) targeting [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig) (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)) for line-mode stdio execution.

### Capabilities & Wants Contract

- **Manifest declaration (`app.toml`)**: `purity = "pure"`, `permissions = []`.
- **Runtime `wants` (`core/App.roc:78-79`)**: `wants = |_model| "{}"` emits an empty capability request object on every state per [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol).
- **Audit status**: Pure manifest declaration and empty `wants` contract match across `app.toml` and Roc bindings with zero runtime ABI drift observed.

## Scheduled CI & Fleet Registry

Recurring `pkgs/id` verification schedules are tracked in the repository
[fleet schedule registry](../../../../doc/fleet-schedule-registry.md):

- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml): scheduled daily at `17 7 * * *` (UTC).
- [id-check.yml](../../../../.github/workflows/id-check.yml): scheduled daily at `41 8 * * *` (UTC).
- [Patch Series Exchange Contract](../../../../doc/living/patch-series-exchange.md): flat `r3` Drive patch-series publication and verification protocol.

## Manifest (`app.toml`) Audit

Line-by-line audit of `app.toml` against `core/App.roc`, `program/main.roc`, `web/main.roc`, `stdio/main.roc`, and `web/build.sh` at `54eb23d203afb11c34ea711ae79a85d5a04699fc` (`2027-01-01T06:10:07Z`): **zero drift**.

| Manifest Field                              | Declared Value                                                                                                        | Source Verification                                                                                             | Status |
| ------------------------------------------- | --------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------- | ------ |
| `[app].id` / `name` / `version`             | `"base-encoding-inspect"` / `"Base Encoding Inspector"` / `"0.1.0"`                                                   | `core/App.roc:71` defines `app_id = "base-encoding-inspect"`                                                    | Match  |
| `[app].primary_genre` / `genres`            | `"productivity"` / `["productivity", "dev-tool"]`                                                                     | Matches encoding/decoding inspector and challenge mode in `core/App.roc`                                        | Match  |
| `[program].kind` / `source`                 | `"roc-world"` / `"program/"`                                                                                          | `program/main.roc:10` binds `App.program` (`core/App.roc:11`, `L21` via `Panel.keep_status`)                    | Match  |
| `[interfaces.web].mode` / `route`           | `"adapter"` / `"/base-encoding-inspect"`                                                                              | `web/main.roc:10` binds `App.program`; route matches `app.id`                                                   | Match  |
| `[platforms].supported`                     | 8 targets (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) | `program/main.roc:10`, `web/main.roc:10`, `stdio/main.roc:10` (`App.stdio_program` at `core/App.roc:23`, `L28`) | Match  |
| `[platforms].default_surface` / `line_mode` | `"semantic"` / `true`                                                                                                 | Semantic panel layout and line commands in `core/App.roc` (1,474 lines, 51 `expect` tests)                      | Match  |
| `[platforms].wasm_bundle`                   | `"web/base-encoding-inspect-web.wasm"`                                                                                | `web/build.sh:16` builds `--output=base-encoding-inspect-web.wasm` in `web/`                                    | Match  |
| `[platforms].purity` / `permissions`        | `"pure"` / `[]`                                                                                                       | `core/App.roc:78-79` `wants` returns `"{}"` (no host capabilities requested)                                    | Match  |
