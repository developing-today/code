# ABI.md drift-audit note (Run 135, 2026-12-27T20:22:22Z, Refs #20792, Refs #20785).
# Audited against pkgs/id/examples/roc-world/ABI.md, pkgs/id/examples/roc-web-wasm/ABI.md,
# and Roc platform bindings (roc-world, roc-web-wasm, roc-stdio).
# Scope: pure Roc app [program] entry point targeting examples/roc-world/platform.roc;
# zero low-level FFI exports and zero Roc host ABI shims defined in this module.
# Drift status: none observed at base commit de2fe9d0e2baec41c3eb0ad25f7ccebbfe318c02.
app [program] {
    pf: platform "../../../examples/roc-world/platform.roc",
    game: "../game/main.roc",
}

import game.Game

Model : Game.State

program = Game.program
