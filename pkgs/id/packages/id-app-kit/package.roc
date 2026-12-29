# ABI.md drift audit (2026-12-28T15:10:49Z, base 7204b538e651, Refs #20792, Refs #20785):
# Pure Roc package manifest exporting [Campaign, Commands, Panel, Settings, RunEnvelope]
# and depending on `pkgs/id/examples/roc-world/package.roc` and
# `pkgs/id/packages/id-foundation/package.roc`.
# Contains zero host FFI exports, `roc_fx_*` symbols, or platform ABI shims;
# no drift against `pkgs/id/examples/roc-world/ABI.md` or `pkgs/id/examples/roc-web-wasm/ABI.md`.

package [Campaign, Commands, Panel, Settings, RunEnvelope] {
    lib: "../../examples/roc-world/package.roc",
    foundation: "../id-foundation/package.roc",
}
