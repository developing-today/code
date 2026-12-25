# Sale Price

[Open Sale Price](https://id-launchpad.developing-today.workers.dev/try/#sale-price) to estimate a checkout total. Enter an original price, the percentage off, and the applicable sales tax percentage. You can use zero for either rate.

On a line-based host, try `sale 80 25 5.5`. A 25% discount saves $20.00 on an $80.00 item. A 5.5% tax adds $3.30 to the discounted price, bringing the total to $63.30.

Use a dollar price from 0 to 999999.99 and percentages from 0 to 100, each with up to two decimal places. The app rounds the discount and tax separately to cents, with half cents rounded up. Local tax and store rules may differ.

Use `example` to try the sample or `reset` to clear the calculation. A saved copy stores the last valid inputs and recomputes the result on open. All calculations are local.

## Workspace Commands

- `preset save <name>` / `preset load <name>` / `preset del <name>` / `presets`
- `history` (newest first) / `history clear`
- `pin a` / `pin b` / `compare`
- `undo` / `redo`
- `export csv` / `export md` / `export json` / `export graph`

## Platforms and build

Declared in `app.toml` (`id = "sale-price"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/sale-price"`):

- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/sale-price-web.wasm"`).
- **Purity & wants:** `purity = "pure"`, `permissions = []` (`core/App.roc` returns `wants = |_model| "{}"`).
- **Build & test:** From `pkgs/id/apps/sale-price/` inside `nix develop ./pkgs/id`:

```sh
roc test core/main.roc  # 21 inline expect checks in core/App.roc
bash program/build.sh   # outputs program/sale-price.wasm
bash web/build.sh       # outputs web/sale-price-web.wasm
bash stdio/build.sh     # outputs stdio/sale-price-stdio
node test-web.mjs
```
