# Roc Screen Example

A minimal example demonstrating the `id` portable screen presentation protocol (`../roc-world/Screen.roc`, imported as `pf.Screen`) and terminal key parsing (`../roc-world/Key.roc`, imported as `pf.Key`) via `../roc-world/platform.roc`.

The program maintains an `I64` counter (`count`, initialized to `0`) and exports the full eight-callback `roc-world` program record (`init`, `update`, `view`, `layout`, `records`, `wants`, `snapshot`, `restore`):

- **`update`** ignores participant IDs (`_pid`) and parses incoming events with `Key.parse(ev)`, incrementing `count` once for every `Char("+")` key event present in `ev` and ignoring other keys.
- **`view`** renders a `20x3` bordered box titled `"counter"` via `Screen.boxed` / `Screen.render_json`, placing `"count=<n>"` at `(2, 1)` (`fg: 0`, `bg: 0`, `bold: Bool.False`).
- **`layout`** reflows the same box to width `30` when `width >= 30` (otherwise `20`) while keeping height `3` (`h = if height >= 4 3 else 3`).
- **`records`** emits `{"count":<n>}` and **`wants`** returns `{}`.
- **`snapshot` / `restore`** serialize `count` as its decimal string (`model.count.to_str()`) and parse it back with `I64.from_str`, falling back to `{ count: 0 }` on invalid input.

Adapters (SSH ANSI presenter, browser DOM presenter) render the structured screen contract natively without executing arbitrary markup.

## Build

```bash
./build.sh
```

`build.sh` sources `../roc-toolchain.sh` (pinned Roc `nightly-2026-10-04-130536d`), rebuilds `../roc-world/build-host.sh`, compiles `main.roc` with `--target=wasm32 --wasm-memory=8454144`, optimizes with `wasm-opt -Os --all-features`, strips DWARF/custom sections while keeping the name section, and validates `roc-screen.wasm` with `wasm-tools validate` as an import-free Wasm module.

## Run

From `pkgs/id/`:

```bash
id serve --data-dir ./data --world --world-admin-token "$ADMIN" \
  --world-module "$PWD/examples/roc-screen/roc-screen.wasm" \
  --world-ssh-port 2223 --web --port 8787
```

Join with SSH or web to see the styled box counter, and send `+` to increment.
