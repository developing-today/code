# Shoe & Clothing Size Converter

Enter `shoe men 9` to convert a US men's shoe size: US men's 9 is UK 8.5, EU 42.5 and JP 27.0 cm. Enter `shoe women 8` for women's sizes: US women's 8 is UK 6.0, EU 39.0 and JP 24.5 cm. Enter `clothing M` for letter sizes: M is US M, UK M, EU 48 and JP L.

The conversions use the standard published table anchors, exact in tenths of a size: men's UK = US − 0.5, EU = US + 33.5, JP = US + 18.0 cm; women's UK = US − 2.0, EU = US + 31.0, JP = US + 16.5 cm. This app carries apparel size tables only; physical-unit conversion with dimension checking lives in `calc-units-fx`.

## Validation & limits

Each command must be a single line of at most 400 UTF-8 bytes. Invalid entries leave the previous result intact.

- `shoe men <us>`: US sizes `5` to `16` in `0.5` steps.
- `shoe women <us>`: US sizes `4` to `13` in `0.5` steps.
- `clothing <letter>`: exact uppercase `S`, `M`, `L`, `XL`, or `XXL` (EU 46/48/50/52/54; JP M/L/XL/XXL/3XL).

## Charts and workspace commands

In addition to `shoe`, `clothing`, `example`, `help`, and `reset`, `core/App.roc` implements reference charts and `Workspace` commands:

| Command                                                         | Effect                                                                                             |
| --------------------------------------------------------------- | -------------------------------------------------------------------------------------------------- |
| `chart shoe men` / `chart shoe women` / `chart clothing`        | Show the full men's shoe, women's shoe, or clothing conversion chart                               |
| `preset save\|load\|del <name>` / `preset defaults` / `presets` | Manage saved presets or load the 4 featured presets (`men-9`, `women-8`, `men-10.5`, `clothing-m`) |
| `history` / `history clear`                                     | View or clear recent conversion history                                                            |
| `pin a\|b [seq]` / `pin clear` / `compare`                      | Pin the current or sequenced entry to slot A/B and compare side by side                            |
| `undo` / `redo`                                                 | Step backward or forward through workspace state                                                   |
| `export csv\|md\|json\|graph`                                   | Export workspace history in CSV, Markdown, JSON, or graph format                                   |

`core/App.roc` includes 25 inline `expect` tests covering conversions, validation, charts, snapshots, and workspace commands.

## Hosts and checks

Use `example` (runs `shoe men 9`), `help`, or `reset` to start over. A host can save the snapshot string, which stores the last accepted `shoe` or `clothing` command in plain text (`restore` replays valid prefixed commands and falls back to the initial state otherwise).

- **Identity & program:** `id = "shoe-size-convert"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program]` `kind = "roc-world"` / `source = "program/"`
- **Route:** `/shoe-size-convert` (`[interfaces.web] mode = "adapter"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & input:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/shoe-size-convert-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`wants` emits `{}`)

Run these commands in the pinned ID build environment on a Fleet runner, starting in this app's directory.

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
