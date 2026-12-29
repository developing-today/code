# ABI drift audit (2026-12-27): thin `roc-stdio` app entrypoint binding `Model : App.State`
# and `program = App.stdio_program` against `pkgs/id/examples/roc-stdio/platform.roc`
# (`requires { [Model : model] for program : { init : U64 -> model, update : model, Str -> model, view : model -> Str } }`).
# Checked against `pkgs/id/examples/roc-stdio/platform.roc`, `pkgs/id/examples/roc-world/ABI.md`,
# and `pkgs/id/examples/roc-web-wasm/ABI.md`; zero ABI drift observed (Refs #20792, Refs #20785).
app [program] {
    pf: platform "../../../examples/roc-stdio/platform.roc",
    core: "../core/main.roc",
}

import core.App

# Thin `roc-stdio` line-oriented entrypoint for `image-viewer` (zero 0x1B bytes).

Model : App.State

program = App.stdio_program
