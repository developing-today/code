app [program] {
    pf: platform "../../roc-web-wasm/platform.roc",
    core: "../core/main.roc",
}

import core.Flight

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
