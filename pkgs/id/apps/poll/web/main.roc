# ABI.md drift audit (2027-01-02T14:14:33Z, base 0126da795ae2): Roc web-wasm app binding
# app [program] to ../../../examples/roc-web-wasm/platform.roc (Model : App.State).
# Declares zero custom FFI exports and conforms to roc-web-wasm/ABI.md;
# no ABI.md drift detected. Refs #20792
app [program] {
    pf: platform "../../../examples/roc-web-wasm/platform.roc",
    core: "../core/main.roc",
}

import core.App

Model : App.State

program = App.program
