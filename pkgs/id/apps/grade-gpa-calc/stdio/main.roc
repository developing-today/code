app [program] {
    pf: platform "../../../examples/roc-stdio/platform.roc",
    core: "../core/main.roc",
    midway: "../../../packages/id-midway-kit/package.roc",
}

import core.App
import midway.Inspect

Model : { state : App.State, inspect : U64 }

program = Inspect.stdio_full({
    init: App.program.init,
    update: App.program.update,
    view: App.stdio_program.view,
    records: App.program.records,
    snapshot: App.program.snapshot,
    restore: App.program.restore,
}, "grade-gpa-calc")
