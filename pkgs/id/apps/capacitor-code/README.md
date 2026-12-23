# Capacitor and Inductor Code Decoder

Enter `cap 104K` to decode a three-digit capacitor code: the first two digits are the mantissa and the third is the power-of-ten multiplier in picofarads, so 104 is 10 x 10^4 pF = 100 nF, and the trailing letter is the EIA tolerance (`K` = +/-10%, `J` = +/-5%, `F` = +/-1%, `G` = +/-2%, `M` = +/-20%, `Z` = +80%/-20%). Enter `ind 221` to decode an inductor code the same way in microhenries: 221 is 22 x 10^1 = 220 uH.

Codes are exactly three digits plus one optional uppercase EIA tolerance letter (`F`, `G`, `J`, `K`, `M`, or `Z`). Capacitor values format as `uF` when divisible by `1,000,000 pF`, `nF` when divisible by `1,000 pF`, or `pF` otherwise; inductor values format as `mH` when divisible by `1,000 uH` or `uH` otherwise. Invalid entries leave the previous decoding intact.

## Manifest & Capabilities (`app.toml`)

- **App ID / Version:** `capacitor-code` (`0.1.0`)
- **Program:** `kind = "roc-world"`, `source = "program/"`
- **Web interface:** `mode = "adapter"`, `route = "/capacitor-code"`
- **WASM bundle:** `web/capacitor-code-web.wasm`
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface / input:** `default_surface = "semantic"`, `line_mode = true`
- **Purity & permissions:** `purity = "pure"`, `permissions = []`
- **Runtime `wants` (`core/App.roc`):** emits `{}`.

## Commands, Records & Snapshots

Inputs are single-line commands capped at `160` UTF-8 bytes (`Commands.read(raw, 160)`):

- `cap <3-digits>[<F|G|J|K|M|Z>]`: decode a capacitor code in `pF`/`nF`/`uF`.
- `ind <3-digits>[<F|G|J|K|M|Z>]`: decode an inductor code in `uH`/`mH`.
- `example`: loads `cap 104K`.
- `help` / `reset`: shows command usage or clears back to `init(0)`.

- **`records`:** exported via `Panel.records(panel(model))`.
- **`snapshot` / `restore`:** `snapshot` returns `""` when no value is decoded, or `"cap <code>"` / `"ind <code>"`. `restore` replays any string starting with `"cap "` or `"ind "` through `update(init(0), 1, text)` and falls back to `init(0)` otherwise.

## Hosts and checks

`core/App.roc` includes 16 `expect` tests covering capacitor/inductor decoding, EIA tolerances, typed error preservation, and snapshot round-trips.

Run these commands from the repository root (or omit the prefix when already inside `pkgs/id/apps/capacitor-code/`):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/capacitor-code/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/capacitor-code/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/capacitor-code/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/capacitor-code/stdio/build.sh
```
