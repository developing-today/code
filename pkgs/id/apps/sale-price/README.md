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

`app.toml` declares `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` with `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, and `wasm_bundle = "web/sale-price-web.wasm"`.

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
node test-web.mjs
```
