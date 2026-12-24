# Wallpaper Rolls

Estimate whole wallpaper rolls for a wall from its dimensions, the roll size, the pattern repeat and the area of doors and windows.

Enter `roll 14 2.4 0.53 10.05 0.53 1.5` in a line-based host: 14 m of wall at 2.4 m high, 0.53 m wide rolls 10.05 m long, one 0.53 m pattern repeat and a 1.5 sq m window. That wall is 33.60 sq m, windows leave 32.10 sq m, and at 5.3265 sq m per roll the area alone needs 7 rolls. Cutting drops is stricter: ceil(14 / 0.53) = 27 drops, each 2.4 + 0.53 = 2.93 m tall to line the pattern up at every seam, so 79.11 m of strip at 10.05 m per roll needs 8 rolls. The plan buys the larger count, 8 rolls, covering 42.61 sq m and leaving 10.51 sq m.

All lengths are metres and the opening area is square metres, each from 0.01 to 9999.99 with at most two decimal places. The pattern repeat is 0 for an unpatterned paper and may be as large as 1000.00. The arithmetic is exact: lengths and areas stay in fixed-point integers, so no step passes through floating point.

The strip reading counts ceil(wall length / roll width) drops, each as tall as the wall plus one pattern repeat, and divides that strip length by the roll length. The area reading divides the deducted wall area by the roll area. Buying the larger count keeps dropped openings from claiming fewer rolls than the strips still need. Coverage displayed is square metres to two decimals.

`example` shows the figures above and `reset` clears the plan. A rejected command leaves the previous plan in place, and a snapshot is the most recent valid command in normalised form. The WebAssembly, world, stdio and line hosts run the same Roc logic, and the app uses no network services.

## Oracle

`apps/wallpaper-rolls/core/App.roc` carries the hand-computed expectations, and `test-web.mjs` recomputes rolls, covered area and leftover with its own reference implementation over the built WASM.

## Platforms and build

`app.toml` (`id = "wallpaper-rolls"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program]` `kind = "roc-world"` / `source = "program/"`, web adapter route `/wallpaper-rolls`) declares `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` with `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, and `wasm_bundle = "web/wallpaper-rolls-web.wasm"` (`core/App.roc` implements `wants = |_model| "{}"` and defines 22 inline `expect` checks).

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
node test-web.mjs
```
