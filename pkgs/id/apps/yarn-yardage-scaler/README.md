# Yarn Yardage & Substitution Scaler

Calculate whole skeins, purchased yardage, and total project weight for a yarn substitution. A yarn-weight mismatch is called out as a gauge risk; swatch before relying on the substitution.

```text
scale 1000 worsted dk 150 50
```

The command reads required metres, pattern yarn weight, substitute yarn weight, metres per skein, and grams per skein. The worked example needs 7 skeins, buys 1,050 m, and weighs 350 g; it flags DK in place of worsted as a gauge risk. Use `help`, `example`, or `reset` in the Roc host. Weight tokens are `lace`, `fingering`, `sport`, `dk`, `worsted`, `aran`, `bulky`, and `super-bulky`.

Amounts use exact thousandths; the calculator uses integer ceiling division and never rounds a floating-point estimate. Invalid or empty input is reported as an error without replacing the last accepted calculation.

## Hosts and checks

The pure core is shared by the Roc-world, WebAssembly, and stdio adapters. Run the exact in-source calculation, validation, and save/restore oracles from the ID package:

```sh
roc test core/main.roc
```
