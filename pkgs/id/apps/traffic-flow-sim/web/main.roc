# ABI.md drift audit (2026-12-26T23:31:37Z, base `6b9baf186025`, Refs #20792, Refs #20785):
# Audited line-by-line against `pkgs/id/examples/roc-web-wasm/platform.roc` and
# `pkgs/id/examples/roc-web-wasm/ABI.md`; `program = Game.program` matches all 8
# required callbacks (`init`, `update`, `view`, `layout`, `records`, `wants`,
# `snapshot`, `restore`) verbatim in `pkgs/id/apps/traffic-flow-sim/game/Game.roc`
# with zero platform-binding or ABI drift.

app [program] {
    pf: platform "../../../examples/roc-web-wasm/platform.roc",
    game: "../game/main.roc",
}

import game.Game
Model : Game.State
program = Game.program
