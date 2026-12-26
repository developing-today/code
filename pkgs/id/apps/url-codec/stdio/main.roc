# ABI boundary note: `roc-stdio` app entrypoint binding `App.stdio_program`
# (`pkgs/id/apps/url-codec/core/main.roc`) to the 3-callback native `x64musl`
# platform (`pkgs/id/examples/roc-stdio/platform.roc`, hosted by
# `pkgs/id/examples/roc-stdio/host/src/stdio_host.zig`), distinct from the
# Wasm contracts in `pkgs/id/examples/roc-world/ABI.md` and
# `pkgs/id/examples/roc-web-wasm/ABI.md`.

app [program] {
    pf: platform "../../../examples/roc-stdio/platform.roc",
    core: "../core/main.roc",
}

import core.App

Model : App.State

program = App.stdio_program
