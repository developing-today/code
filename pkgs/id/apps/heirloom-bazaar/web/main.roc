# ABI drift audit note (Refs #20792, Refs #20785): binds the standalone
# `roc-web-wasm` ABI v1 platform (`pkgs/id/examples/roc-web-wasm/platform.roc`,
# `pkgs/id/examples/roc-web-wasm/ABI.md`: `web_abi_version() -> u32 == 1` and
# 14 `web_*` exports) by exporting `Model : Game.State` and `program = Game.program`
# from `pkgs/id/apps/heirloom-bazaar/game/main.roc` (`init`, `update`, `view`,
# `layout`, `records`, `wants`, `snapshot`, `restore`), with zero platform-binding
# or ABI drift.

app [program] {
    pf: platform "../../../examples/roc-web-wasm/platform.roc",
    game: "../game/main.roc",
}

import game.Game

Model : Game.State

program = Game.program
