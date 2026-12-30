app [program] {
    pf: platform "../roc-stdio/platform.roc",
    core: "core/main.roc",
}

import core.Flight

# ABI reference: binds `init`/`update`/`view` against `../roc-stdio/platform.roc`
# (native `x64musl` 3-callback stdio ABI; peer to `./web/main.roc` and distinct
# from the Wasm Plaza ABI in `../roc-world/ABI.md`).

Model : Flight.State

program = { init: Flight.start, update: Flight.advance, view: Flight.render }
