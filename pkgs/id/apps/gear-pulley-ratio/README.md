# Gear & Pulley Ratio

Work out the ratio, output speed and torque of a gear pair or a pair of belt pulleys, and the belt length. A 12-tooth gear driving a 36-tooth gear at 900 RPM gives a 3.00:1 reduction: the output turns at 300 RPM with about 3.00 times the torque, before friction losses. A 100 mm pulley driving a 300 mm pulley at 1500 RPM on 500 mm centres turns it at 500 RPM and needs about 1648.3 mm of belt.

Enter `gear 12 36 900` on the line-based host: the driving teeth, the driven teeth and the input RPM. Enter `pulley 100 300 1500 500` for pulleys: the driving and driven diameters in millimetres, the input RPM and, optionally, the centre distance in millimetres for the belt length. The `example`, `help` and `reset` commands work across hosts.

Tooth counts run from 1 to 10000, diameters and centre distances from 0.1 to 9999.9 mm, and speeds from 0.01 to 999999.99 RPM. The centre distance must be more than half of the two diameters added together, or the pulleys would overlap. The belt length uses the open-belt formula 2C + π(D1 + D2)/2 + (D2 − D1)²/4C with π to ten digits, worked as one exact fraction and rounded once to 0.1 mm. Speeds round half up to 0.01 RPM and ratios to two decimals. It makes no network requests.

## Platforms and build

`app.toml` declares all 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) at route `/gear-pulley-ratio` with `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, and `wasm_bundle = "web/gear-pulley-ratio-web.wasm"` (`core/App.roc` returns `wants = |_model| "{}"` and includes 31 inline `expect` tests).

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
node test-web.mjs
```
