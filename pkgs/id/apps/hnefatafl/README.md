# Hnefatafl

This first slice provides a pure 11×11 `roc-world` rules core. The opening
setup is deterministic, and the active side may move one of its pieces any
clear number of squares horizontally or vertically. Non-king pieces cannot
land on the throne or a corner. King corner escape is the terminal outcome
in this slice; custodial captures, attacker victory, and the web and stdio
adapters are the next slices.

Moves are JSON objects with `kind: "move"`, `from`, and `to` fields. Squares
are row-major indices from 0 to 120, with row 0 at the north edge. The king is
`K`, defenders are `D`, attackers are `A`, and empty squares are `.`.

Run the pure-core oracles with:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/hnefatafl/game/main.roc
```

Manifest metadata (`app.toml`): `supported = ["roc-world"]`, `default_surface = "screen"`, `line_mode = true`, `purity = "pure"`, and `permissions = []`.
