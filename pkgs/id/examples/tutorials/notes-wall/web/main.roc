## Notes wall — `roc-web-wasm` browser platform shim.
##
## Binds the shared 8-callback `core.App.program` (`../core/App.roc`) to
## `../../../roc-web-wasm/platform.roc`, exporting linear `memory` and the
## 14 `web_*` symbols documented in `../../../roc-web-wasm/ABI.md`
## (`web_abi_version() -> 1`, shared `web_out_len` output slot, and UTF-8
## `web_snapshot`/`web_restore`).
app [program] {
    pf: platform "../../../roc-web-wasm/platform.roc",
    core: "../core/main.roc",
}

import core.App

Model : App.State

program = App.program
