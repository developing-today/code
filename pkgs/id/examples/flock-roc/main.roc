app [program] {
    pf: platform "../roc-stdio/platform.roc",
    core: "core/main.roc",
}

import core.Flight

Model : Flight.State

program = { init: Flight.start, update: Flight.advance, view: Flight.render }
