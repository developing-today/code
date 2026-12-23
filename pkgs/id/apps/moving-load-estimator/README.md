# Moving Load Estimator

List what each room holds and get the volume of the move, the van or truck size that carries it, and a packing checklist. Every command works the same on the web, in stdio and as a program.

- `add bedroom medium 6` adds six medium boxes to the bedroom. Items are box sizes (`small`, `medium`, `large`, `wardrobe-box`), furniture by name (enter `items` for the list of 23 catalogue entries: 4 box sizes and 19 furniture pieces), or any piece written as its size in whole centimetres, such as `200x90x85` or `200x90x85cm`, from 1 to 300 a side. The count defaults to 1.
- `remove bedroom medium 2` takes two away, and `remove bedroom` drops the room.
- `room bedroom` lists one room line by line; `load` (or its alias `estimate`) goes back to the whole move.
- `units ft` shows cubic feet first, `units m` cubic metres. `clear` empties the list and keeps the units. `example`, `help` and `reset` work across hosts.

## Worked example

`example` lists two rooms:

| Room | Items | Volume |
| --- | --- | --- |
| bedroom | double bed 140×200×50, wardrobe 100×60×200, dresser 120×50×80, 6 medium boxes 50×40×40, 4 small boxes 40×30×30 | 1.4 + 1.2 + 0.48 + 0.48 + 0.144 = 3.704 m³ |
| kitchen | fridge 60×65×180, washer 60×60×85, dining table 160×90×75, 4 chairs 45×50×90, 8 medium boxes, 6 small boxes | 0.702 + 0.306 + 1.08 + 0.81 + 0.64 + 0.216 = 3.754 m³ |

That is 7.458 m³, shown as 7.46 m³ or 263.4 ft³, in 24 boxes and 10 pieces. With a quarter in hand it needs 9.3225 m³: more than a medium van's 7 m³ and within a large van's 12 m³, so the estimate recommends a large van. The checklist asks for 10 small and 14 medium boxes, 3 rolls of tape and wrapping for 10 pieces.

## How it estimates

Each item's volume is its outer width × depth × height. Furniture sizes are typical outer sizes and boxes are common moving box sizes; measure anything unusual and add it by size. Loads never pack perfectly, so the recommendation is the smallest class whose load space holds the total with 25% to spare, filling at most four fifths of it:

| Class | Load space |
| --- | --- |
| small van | 4 m³ |
| medium van | 7 m³ |
| large van | 12 m³ |
| luton van | 20 m³ |
| 7.5-tonne truck | 35 m³ |

Past 28 m³ it gives the number of 7.5-tonne truck loads. Load spaces vary by model, so check the hire company's figure before booking. The checklist counts one roll of tape per 8 boxes.

All arithmetic is in whole cubic centimetres. Cubic metres are shown to two decimals and cubic feet to one, each rounded half up from the exact figure; a cubic foot is 28316.846592 cm³. Room names accept 1 to 20 ASCII letters, digits, or hyphens (lowercased on entry); single-line commands are capped at 160 UTF-8 bytes; and up to 12 rooms, 40 different items, and 999 of any item in a room keep the panel readable. Invalid or multi-line input explains itself and leaves the list as it was.

## Platform contract and snapshots

`app.toml` registers `moving-load-estimator` on `/moving-load-estimator` (`mode = "adapter"`) for `roc-world`, `roc-web-wasm` (`wasm_bundle = "web/moving-load-estimator-web.wasm"`), and `roc-stdio` with `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, and `permissions = []`. `wants` returns `"{}"` (no network or host permissions), and `records` emits `Panel.records` for the current panel.

`snapshot` encodes non-default state as `mle1 <units> <mode> <focus or -> <room>/<item>/<count> ...` (or `""` for a fresh default estimate). `restore` replays the entries, units, and view through the same command pipeline and falls back to `init(0)` unless every step succeeds and re-encodes to the exact snapshot string.

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/moving-load-estimator/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/moving-load-estimator/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/moving-load-estimator/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/moving-load-estimator/stdio/build.sh
node pkgs/id/apps/moving-load-estimator/test-web.mjs
```

`core/App.roc` includes 47 inline `expect` tests. The build scripts emit `program/moving-load-estimator.wasm`, `web/moving-load-estimator-web.wasm`, and `stdio/moving-load-estimator-stdio`; `test-web.mjs` checks the web WASM build against an independent BigInt oracle.
