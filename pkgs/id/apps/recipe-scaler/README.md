# Recipe Scaler

Making a recipe for six when the original serves four? Enter each ingredient with its original quantity.

```text
scale 4 6 1.5 cups flour
scale 4 6 2 eggs
servings 4 8
remove cups flour
```

The first two commands show 2.25 cups flour and 3 eggs. The third resizes everything for eight, and the last removes the flour. Reuse a label to correct its quantity. Labels are case-sensitive and include the unit. Each change to serving counts applies to the whole list.

Use whole serving counts from 1 to 1000, up to 32 ingredients, a positive decimal quantity from 0.001 to 999999.999 (up to three decimal places), and a label up to 60 UTF-8 bytes. Commands must be single-line inputs of at most 160 UTF-8 bytes. Units stay exactly as entered. Approximate amounts round to the nearest thousandth, ties up. Derived quantities never replace your originals.

## Workspace commands

This utility integrates `id-utility-kit` (`util.Workspace`) for presets, history, A/B comparison, undo/redo, and safe exports:

- `preset save <name>` / `preset load <name>` / `preset del <name>` / `presets`
- `history` (newest-first) / `history clear`
- `pin a` / `pin b` / `compare`
- `undo` / `redo`
- `export csv` / `export md` / `export json` / `export graph`

Plain legacy snapshots (starting with `servings `) remain accepted by `restore`, and non-default workspace state serializes cleanly with a `ws1` header.

## Hosts and checks

Use `help` for command syntax, `example` to try a sample on an empty recipe, and `reset` to start over. From `app.toml` (`id = "recipe-scaler"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program]` `kind = "roc-world"`, `source = "program/"`) and `core/App.roc` (16 inline `expect` checks):

- **Supported platforms**: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface and bundle**: `default_surface = "semantic"`, `line_mode = true`, `[interfaces.web]` `mode = "adapter"`, `route = "/recipe-scaler"`, `wasm_bundle = "web/recipe-scaler-web.wasm"`
- **Capabilities**: `purity = "pure"`, `permissions = []`, `wants = "{}"`
- **Snapshots**: a host can save the plain-text snapshot string; legacy `servings ` snapshots are capped at 4096 UTF-8 bytes on `restore`.

Run these commands in the pinned ID build environment on a Fleet runner, starting in this app's directory.

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

With both Bill Split and Recipe Scaler web bundles built, run `node ../../examples/roc-web-wasm/test/portions.mjs` to exercise the browser ABI.
