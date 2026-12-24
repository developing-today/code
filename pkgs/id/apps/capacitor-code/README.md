# Capacitor and Inductor Code Decoder

Enter `cap 104K` to decode a three-digit capacitor code: the first two digits are the mantissa and the third is the power-of-ten multiplier in picofarads, so `104` is 10 × 10^4 pF = 100 nF, and the optional trailing uppercase letter is the EIA tolerance (`F` = +/-1%, `G` = +/-2%, `J` = +/-5%, `K` = +/-10%, `M` = +/-20%, `Z` = +80%/-20%). Enter `ind 221` to decode an inductor code the same way in microhenries: `221` is 22 × 10^1 = 220 uH.

Codes are exactly three digits plus one optional uppercase tolerance letter (lowercase tolerance letters are rejected). Capacitors format exact multiples of 1,000,000 pF as `uF` and exact multiples of 1,000 pF as `nF` (otherwise `pF`); inductors format exact multiples of 1,000 uH as `mH` (otherwise `uH`). Inputs are single-line and limited to 160 UTF-8 bytes (multiline input is rejected). Invalid entries leave the previous decoding intact.

## Commands and snapshots

- `cap <code>` — decode a 3-digit capacitor code (with optional uppercase EIA tolerance letter).
- `ind <code>` — decode a 3-digit inductor code (with optional uppercase EIA tolerance letter).
- `example` — load `cap 104K`.
- `reset` — clear the current decoding back to the initial prompt.
- `help` — display usage help and the sample command.

`snapshot` saves `cap <code>` or `ind <code>` in plain text (or an empty string when unset). `restore` replays snapshot strings starting with `cap ` or `ind ` and falls back to the initial empty state otherwise.

## Platforms and manifest

Declared in `app.toml` (`id = "capacitor-code"`, `version = "0.1.0"`, web adapter route `/capacitor-code`):

- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/capacitor-code-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`wants` returns `"{}"`)

## Checks

Run these commands in the pinned ID build environment on a Fleet runner, starting in this app's directory.

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
