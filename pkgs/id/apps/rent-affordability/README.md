# Rent Affordability & Deposit Planner

[Open Rent Affordability](https://id-launchpad.developing-today.workers.dev/try/#rent-affordability) or enter `rent 60000 30 1 200 400`. A $60,000 yearly income at the 30% rule gives a $1,500.00 monthly rent ceiling ($60,000 x 30% / 12). The move-in total for that rent with a 1-month deposit and $200 of fees is $3,200.00 (first month + deposit + fees), and saving $400 a month reaches it in 8 months.

Enter yearly income in dollars (0.01-999999.99), a whole rent-rule percentage (1-100), a deposit in whole months of rent (0-12), fees in dollars (0-999999.99), and a monthly saving in dollars (0.01-999999.99). The ceiling rounds down to the cent; the savings timeline rounds up to whole months. Add extra deposit months if your lease also prepays the last month.

Use `example` for the sample or `reset` to clear it. Saved inputs restore the last valid calculation. The same local Roc program runs in the browser, world and line hosts.

Workspace commands (powered by `id-utility-kit`): `preset save <name>`, `preset load <name>`, `preset del <name>`, `presets`, `history`, `history clear`, `pin a`, `pin b`, `compare`, `undo`, `redo`, and `export csv|md|json|graph`.

## Platforms & build

`app.toml` declares all eight supported platforms: `roc-world`, `roc-web-wasm`,
`roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`
(`default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/rent-affordability-web.wasm"`,
`purity = "pure"`, `permissions = []`).

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
