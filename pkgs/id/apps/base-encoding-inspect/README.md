# Base Encoding Inspector

Turn a line of text or some bytes into hex, base32, base58, base64 and base64url, decode any of them back, and find out where encoded text goes wrong. `encode hello` gives `aGVsbG8=` in base64 and `NBSWY3DP` in base32, as RFC 4648 defines them, and `Cn8eVZg` in base58 with the Bitcoin alphabet.

Commands:

- `encode <text>` shows the UTF-8 bytes of the text in every encoding.
- `hex`, `base32`, `base58`, `base64` or `base64url` and encoded text decodes it, then shows the bytes in every encoding and as text when they are printable UTF-8. Hex may be split by spaces, like `hex 68 65 6c`.
- `detect <text>` tries every decoder and says which accept the text and why the others refuse it.
- `example`, `help` and `reset` work across hosts.

Invalid input is named by its first bad character and its position, counted from 1, and the previous result stays on screen. Hex and base32 accept either case. `=` padding is optional when decoding but must fill out the last block when present, and unused bits in the last character must be zero, so each byte string has exactly one accepted encoding. Base58 writes each leading zero byte as `1` and leaves out `0`, `O`, `I` and `l`.

The encodings come from the pure Roc package [id-encoding](../../packages/id-encoding/README.md), checked against the RFC 4648 and Bitcoin Core test vectors; `test-web.mjs` checks the app against Node's own hex and base64 and independent base32 and base58 encoders. It makes no network requests.

The issue's fixture lists `StV1DL6CwTryKyV` as base58 for `hello`; that string is the base58 of `hello world`, and `base58 StV1DL6CwTryKyV` decodes to it.

## Decode challenge

`play` (also `start`, `begin`, `next` or `again`) starts a 6-round arcade game: each round shows one encoded word — hex, base64, base32, base58, a longer base64, then a longer hex — and `guess <word>`, or just the word on its own, answers it. Guesses ignore case. You have 3 lives with 3 tries each; a wrong guess spends a try, running out of tries spends a life and resets the tries on the same round, and running out of lives ends the game and reveals the word. A correct guess scores 100 points a round, plus a streak bonus from the third straight correct guess on, less 25 for each try spent and 15 for each hint taken, so a clean run scores 2200. `hint` (or `clue`) gives up to 2 hints a round — first a tip about the encoding, then the first letter and length — at 15 points each. `undo` takes back the last guess or hint, `score` reports the state, and `quit` ends the game early; `next` after a win or loss starts again.

While a game is running the inspector commands (`encode`, `hex`, `base32`, `base58`, `base64`, `base64url`, `detect`, and `example`) are paused, so the tool cannot decode the round for you; `help` and `reset` still work. The panel always ends with the button row `[Play] [Guess] [Hint] [Undo] [Next] [Quit] [Reset]`. With no game running the inspector behaves exactly as before, and old snapshots (the inspector command alone) still restore; a game in progress is saved after the command as a `|game` suffix.

## Platforms and build

`app.toml` (`id = "base-encoding-inspect"`, `version = "0.1.0"`, `[program] kind = "roc-world"`, `source = "program/"`, web adapter route `/base-encoding-inspect`) declares `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` with `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []` (`wants = |_model| "{}"` in `core/App.roc`), and `wasm_bundle = "web/base-encoding-inspect-web.wasm"`.

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test core/main.roc        # 38 inline expect checks in core/App.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
node test-web.mjs
```
