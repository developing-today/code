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

`play` (also `start`, `begin`, `next`, `again` or `restart`) starts a 6-round arcade game: each round shows one encoded word — hex, base64, base32, base58, a longer base64, then a longer hex — and `guess <word>`, or just the word on its own, answers it. Guesses ignore case, and so do command verbs: `PLAY`, `Guess cat` and the button labels `[Play]`, `[Hint]` and so on all work. The init seed picks one of three word sets with the same encodings and word lengths, and each new game after the first (`next` after a win or loss, or `play` after quitting) advances to the next set, so replaying does not repeat the same answers. You have 3 lives with 3 tries each; a wrong guess spends a try, running out of tries spends a life and resets the tries on the same round, and running out of lives ends the game and reveals the word. The panel and the score report carry a `DANGER` warning on the last try or last life. A correct guess scores 100 points a round, plus a streak bonus from the third straight correct guess on, less 25 for each try spent and 15 for each hint taken, so a clean run scores 2200. `hint` (or `clue`) gives up to 2 hints a round — first a tip about the encoding, then the first letter and length — at 15 points each, and taken hints stay visible in the panel. `undo` takes back a correct guess only (the round advance, or the win): a wrong guess, a hint and a loss cannot be undone, so tries, hint points and lives already spent are never refunded. There is no `skip` or `reveal`; asking is refused and spends no try. `score` (or `status`) reports the state, and `quit` (or `give up`) ends the game early without revealing the word. A guess must be one word, and trailing junk after a no-argument command is refused; neither spends a try.

While a game is running the inspector commands (`encode`, `hex`, `base32`, `base58`, `base64`, `base64url`, `detect`, and `example`) are paused, so the tool cannot decode the round for you, and `reset` is paused too, so it cannot wipe a game in progress or the inspector result behind it; `help` still works. With no game running, `reset` clears the inspector and any finished game as before. The panel always ends with the button row `[Play] [Guess] [Hint] [Undo] [Next] [Quit] [Reset]`. With no game running the inspector behaves exactly as before, and old snapshots (the inspector command alone) still restore; a game is saved after the command as a `|game` suffix (with the word-set variant as an extra field when it is not the first set) followed by a `|msg` suffix carrying the panel message and its ok flag, so a hint, a wrong guess or a paused-tool refusal restores exactly. Snapshots written before the `|msg` suffix still restore, with the message their fields imply. Restore refuses game fields no real play can reach — scores above what a clean run earns, impossible round/lives/tries shapes, and undo states that are not one legal step from the current fields.

## Platforms and build

`app.toml` (`id = "base-encoding-inspect"`, `name = "Base Encoding Inspector"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/base-encoding-inspect"`) declares `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` with `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []` (`wants = |_model| "{}"` in `core/App.roc`), and `wasm_bundle = "web/base-encoding-inspect-web.wasm"`.

`core/App.roc` wraps `program` with `Panel.keep_status`, renders `layout` via `Panel.with_help(panel(model), "Try an example")`, emits `records = |model| Panel.records(panel(model))`, and exports `stdio_program` for line-oriented hosts. `snapshot` returns `model.command` when no game is active or `<snapshot_core> |msg <0|1> <message>` (carrying `|game ...` fields) otherwise; `restore` tries `restore_game` first and falls back to `legacy_restore` requiring `snapshot(restored) == text`.

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test core/main.roc        # 44 inline expect checks in core/App.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
node test-web.mjs
```
