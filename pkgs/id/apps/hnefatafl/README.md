# Hnefatafl

The Viking siege game on the 11 by 11 Fetlar board, for two players on one board. The attackers (`A`, 24 pieces) move first and try to capture the king (`K`). The defenders (`D`, 12 pieces) try to bring the king to one of the four corners. Empty squares are `.`.

Every piece moves like a rook, any clear number of squares along a row or a column. Only the king may stop on the throne (the centre square) or a corner.

- **Captures:** moving a piece so that an enemy soldier sits between it and another piece of its own side, a corner or the empty throne captures that soldier. A piece that moves between two enemies is safe. The king can help the defenders capture.
- **The king:** he is captured when attackers close all four sides, or three sides and the empty throne. He cannot be captured on the board's edge.
- **Winning:** the defenders win when the king reaches a corner, and the attackers win by capturing him. A side left with no legal move loses.

Type a move as two squares, with files `a` to `k` and ranks `1` to `11` counted from the bottom, such as `f10 e10` or `f10-e10`. The board shows the ranks on the left and the files underneath. JSON events of the form `{"kind":"move","from":16,"to":15}` with row-major indices also work, and `reset` starts again. Snapshots are JSON and restore only legal positions.

The game runs on `roc-world`, in the browser (`roc-web-wasm`) and in the terminal (`roc-stdio`, where `records` prints the state). Run the rules oracles and the browser check with:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/hnefatafl/game/main.roc
node pkgs/id/apps/hnefatafl/test-web.mjs   # after bash pkgs/id/apps/hnefatafl/web/build.sh
```

Manifest metadata (`app.toml`): `supported = ["roc-world", "roc-web-wasm", "roc-stdio"]`, `default_surface = "screen"`, `line_mode = true`, `purity = "pure"`, and `permissions = []`.
