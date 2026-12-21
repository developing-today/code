# Bill Split

Enter `split 42.50 3 18` to share a $42.50 bill among three people with an 18% tip. Two people pay $16.72 each and one pays $16.71. Together they pay exactly $50.15.

Use a dollar amount from 0 to 999999.99, 1–100 people and a whole tip percentage from 0 to 100. Use a period for cents and omit the dollar sign. The tip rounds once to the nearest cent, with half a cent rounded up. The largest and smallest shares differ by at most one cent. Invalid entries leave the previous split intact.

## Workspace commands

This utility integrates `id-utility-kit` (`util.Workspace`) for presets, history, A/B comparison, undo/redo, and safe exports:

- `preset save <name>` / `preset load <name>` / `preset del <name>` / `presets`
- `history` (newest-first) / `history clear`
- `pin a` / `pin b` / `compare`
- `undo` / `redo`
- `export csv` / `export md` / `export json` / `export graph`

Plain legacy snapshots (for example `split 42.50 3 18`) remain accepted by `restore`, and non-default workspace state serializes cleanly with a `ws1` header.

## Hosts and checks

Use `example` to try it and `reset` to start over. Each host uses the same pure Roc program and requests no permissions. A host can save the snapshot string, which contains the original inputs in plain text.

Run these commands in the pinned ID build environment on a Fleet runner, starting in this app's directory.

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

With both Bill Split and Recipe Scaler web bundles built, run `node ../../examples/roc-web-wasm/test/portions.mjs` to exercise the browser ABI.
