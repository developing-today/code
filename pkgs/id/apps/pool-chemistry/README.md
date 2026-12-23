# Pool Chemistry Calculator

Enter `dose` followed by the pool volume in litres and the current and target free-chlorine levels in tenths of a ppm. For example, `dose 30000 10 30` raises a 30,000 litre pool from 1.0 to 3.0 ppm: the 2.0 ppm rise needs 30,000 × 2 = 60,000 mg = 60 g of pure chlorine, which is 60 × 100 / 65 ≈ 92 g of 65% calcium hypochlorite.

Volume 100 to 1,000,000 litres; chlorine levels 0.0 to 10.0 ppm in tenths. A target at or below the current level needs no dose. Invalid entries leave the previous calculation intact. Always follow the safety ordering note in the results: never mix chlorine products, and add chemicals to water, never water to chemicals.

## Hosts and checks

Use `example` to try it and `reset` to start over. Each host uses the same pure Roc program and requests no permissions. A host can save the snapshot string, which contains the original inputs in plain text.

Run these commands in the pinned ID build environment on a Fleet runner, starting in this app's directory.

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

## Workspace commands

This utility integrates `id-utility-kit` (`util.Workspace`) for presets, history, A/B comparison, undo/redo, and safe exports:

- `preset save <name>` / `preset load <name>` / `preset del <name>` / `presets`
- `history` (newest-first) / `history clear`
- `pin a` / `pin b` / `compare`
- `undo` / `redo`
- `export csv` / `export md` / `export json` / `export graph`

Plain legacy snapshots (for example `dose 30000 10 30`) remain accepted by `restore`, and non-default workspace state serializes cleanly with a `ws1` header (falling back to the initial state on malformed snapshots). Terminal output via `stdio_view` is escape-free ASCII wrapped to at most 78 columns.

