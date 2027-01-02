# ABI.md drift-audit note (2027-01-02): binds `app [program]` to
# `pkgs/id/examples/roc-web-wasm/platform.roc` (`Model : App.State`,
# `program = App.program`), matching the 8-callback `roc-web-wasm/ABI.md`
# contract without declaring custom `web_*` or `plaza_*` FFI exports.
app [program] {
    pf: platform "../../../examples/roc-web-wasm/platform.roc",
    core: "../core/main.roc",
}

import core.App

Model : App.State

program = App.program
