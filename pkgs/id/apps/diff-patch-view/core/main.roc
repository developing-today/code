# ABI drift-audit note: platform-agnostic Roc package manifest importing
# `pkgs/id/packages/id-app-kit/package.roc`, `pkgs/id/packages/id-graph/package.roc`,
# `pkgs/id/packages/id-hash/package.roc`, and `pkgs/id/examples/roc-world/package.roc`
# with zero host FFI bindings. Authoritative Roc/WASM host ABI contracts live in
# `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
# `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`,
# and `pkgs/id/examples/roc-stdio/platform.roc` (Refs #20792, Refs #20785).
package [App] {
    kit: "../../../packages/id-app-kit/package.roc",
    graph: "../../../packages/id-graph/package.roc",
    hash: "../../../packages/id-hash/package.roc",
    lib: "../../../examples/roc-world/package.roc",
    primitives: "../../../packages/id-app-primitives/package.roc",
}
