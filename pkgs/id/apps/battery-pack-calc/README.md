# Battery Pack Calculator

Enter `pack 3.7 3.0 4 2` to size a 4S2P pack built from 3.7 V, 3.0 Ah cells: 8 cells giving 14.8 V, 6.0 Ah and 88.8 Wh. Add a fifth number for the cells' discharge rate, such as `pack 3.7 3.0 4 2 10`, to see the maximum continuous current (60.0 A at 10 C for that pack).

Cell voltage runs from 0.10 to 99.99 volts and capacity from 0.01 to 999.99 amp-hours, each with at most two decimal places. Series and parallel counts run from 1 to 99, and the optional discharge rate from 0.1 to 50.0 C. All arithmetic is exact integer arithmetic on hundredths, so pack energy never drifts. Invalid entries leave the previous pack intact, and packs with more than one cell carry the matched-cell warning: the weakest cell in a series or parallel group limits the whole pack, so cells should come from the same batch with the same age and state of charge.

## Hosts and checks

Use `example` to try it and `reset` to start over. Each host uses the same pure Roc program and requests no permissions. A host can save the snapshot string, which contains the original inputs in plain text.

Run these commands in the pinned ID build environment on a Fleet runner, starting in this app's directory.

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

## Manifest metadata

`app.toml` declares `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` at route `/battery-pack-calc` with `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, and `wasm_bundle = "web/battery-pack-calc-web.wasm"`.
