# Quiet March

Pure simultaneous caravan plans with contested bridge bids.

## Manifest Summary (`app.toml`)

- **App ID**: `quiet-march` (`0.1.0`)
- **Program**: `kind = "roc-world"`, `source = "program/"`
- **Supported Platforms**: `roc-world`
- **Default Surface**: `screen`
- **Purity & Permissions**: `purity = "pure"`, `permissions = []`

## Layout

- `game/Game.roc` / `game/main.roc`: Bounded, deterministic simultaneous-plan rules and `Game.program` (`init`, `update`, `view`, `layout`, `records`, `wants`, `snapshot`, `restore`).
- `program/main.roc`: Thin `roc-world` entry point exporting `Game.program`.

## Rules Model (`game/Game.roc`)

- Each side submits a `Plan : { moves : List(U64), bid : U64 }` with exactly 2 destination cells in `0..6`.
- Cell `3` is the central bridge. `resolve : Plan, Plan -> Resolution` adjudicates contention at cell `3` by bid (`"A"` or `"B"`); an equal bid leaves the bridge unoccupied (`""`).
- `Game.roc` includes inline `expect` decision-table checks covering tied bids, asymmetric bids, and invalid plan lengths or out-of-range cells.
