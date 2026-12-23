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

## Manifest & Adapters (`app.toml`)

- **App ID / Version**: `base-encoding-inspect` (`0.1.0`)
- **Web Interface**: `mode = "adapter"`, `route = "/base-encoding-inspect"`, `wasm_bundle = "web/base-encoding-inspect-web.wasm"`
- **Supported Platforms**: `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Surface & Input**: `default_surface = "semantic"`, `line_mode = true`
- **Purity & Permissions**: `purity = "pure"`, `permissions = []`

The `program/`, `web/`, and `stdio/` adapters wrap `core/App.roc` (`core/main.roc`). From `pkgs/id`, inside `nix develop`:

```sh
roc test apps/base-encoding-inspect/core/main.roc
bash apps/base-encoding-inspect/program/build.sh
bash apps/base-encoding-inspect/web/build.sh
bash apps/base-encoding-inspect/stdio/build.sh
```
