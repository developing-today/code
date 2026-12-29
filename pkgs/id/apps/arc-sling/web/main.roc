# ABI.md drift audit (Run 118, 2026-12-27T03:05:58Z, base_sha c5d3918d0492): verified
# `pf: platform "../../../examples/roc-web-wasm/platform.roc"` binding with
# `Model : Game.State` and 8-callback `Game.program` (`init`, `update`, `view`,
# `layout`, `records`, `wants`, `snapshot`, `restore`) against
# `pkgs/id/apps/arc-sling/game/Game.roc`, `pkgs/id/examples/roc-web-wasm/platform.roc`,
# and `pkgs/id/examples/roc-web-wasm/ABI.md`; zero drift.
# Refs #20792, Refs #20785
app [program] {
    pf: platform "../../../examples/roc-web-wasm/platform.roc",
    game: "../game/main.roc",
}

import game.Game

Model : Game.State

program = Game.program
