# Concrete & Gravel Volume

Work out how much concrete a slab, a strip footing or a set of post holes needs, how many bags that is, and how much gravel covers an area. A 4 m by 3 m slab 100 mm deep holds 1.2 m³ (1200 L) of concrete, which is 60 bags if each bag makes 20 L.

## Commands

Single-line commands are capped at 160 UTF-8 bytes; multiline input is rejected.

| Command                 | What it does                                                                                                                           |
| ----------------------- | -------------------------------------------------------------------------------------------------------------------------------------- |
| `slab 4 3 100 20`       | A slab's length and width in metres, depth in millimetres, and an optional bag yield in litres.                                        |
| `footing 12 400 300 20` | A strip footing's length in metres, width and depth in millimetres, and an optional bag yield in litres.                               |
| `post 300 600 6 10`     | Round post holes: diameter and depth in millimetres, number of holes, and an optional bag yield in litres.                             |
| `gravel 20 75 1600`     | Gravel over an area in square metres at a depth in millimetres, with an optional density in kg per cubic metre (default `1600` kg/m³). |
| `example`, `help`, `reset` | Run the worked example (`slab 4 3 100 20`), show command usage, or clear the current calculation.                                   |

The bag yield is optional on `slab`, `footing`, and `post`. Without it you get the volume alone, because a bag's yield depends on the product: read the litres of mixed concrete it makes from its label. Gravel weight uses `1600` kg/m³ unless you give another figure; that is a common estimating figure for loose gravel, and your supplier's figure is better. Invalid inputs keep the previous result intact and explain what to fix.

## Input bounds and precision

- Slab lengths/widths and footing lengths: `0.001` to `999.999` m (up to 3 decimal places).
- Footing widths and all depths: `1` to `3000` whole mm.
- Post-hole diameters: `1` to `1000` whole mm; post-hole counts: `1` to `500` whole holes.
- Bag yields: `0.1` to `1000` L (up to 1 decimal place).
- Gravel areas: `0.01` to `100000` m² (up to 2 decimal places); densities: `500` to `5000` whole kg/m³.

## Arithmetic, snapshots, and hosts

All arithmetic uses whole numbers: volumes are computed in cubic millimetres (post-hole cylinders use π to six decimals, `3.141593`, rounded half-up to cubic millimetres), displayed volumes round half-up once to the litre, bag counts round up directly from exact cubic millimetres so you never run short, and gravel tonnes round half-up to `0.01` t. None of the figures include spare for spillage, spreading, uneven ground or settling, so order a little extra.

`snapshot` saves the last valid command string; `restore` replays commands prefixed with `slab `, `footing `, `post `, or `gravel ` and falls back to a fresh session for anything else. Declared in `app.toml`: web route `/concrete-gravel-calc`, semantic default surface (`line_mode = true`), supported hosts `roc-world`, `roc-web-wasm`, and `roc-stdio`, `purity = "pure"`, and `permissions = []` (no network requests).
