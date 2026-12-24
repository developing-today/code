app [program] {
    pf: platform "../../roc-web-wasm/platform.roc",
    core: "../core/main.roc",
}

import core.Flight

# ABI reference: binds all 8 callbacks against `../../roc-web-wasm/platform.roc`
# (`../../roc-web-wasm/ABI.md`, 14 `web_*` exports + linear `memory`,
# `web_abi_version() -> 1`; peer to `../../roc-world/ABI.md`).

Model : Flight.State

program = {
    init: Flight.start,
    update: |state, participant, command| if participant == 0 { state } else { Flight.advance(state, command) },
    view: Flight.render,
    layout: |state, _width, _height| Flight.render(state),
    records: Flight.as_json,
    wants: |_state| "{}",
    snapshot: Flight.snapshot,
    restore: Flight.restore,
}
