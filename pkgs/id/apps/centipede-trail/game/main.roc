# ABI drift-audit note: platform-agnostic Roc package manifest importing
# `pkgs/id/examples/roc-world/package.roc`, `pkgs/id/packages/id-rng/package.roc`,
# and `pkgs/id/packages/id-midway-kit/package.roc` with zero host FFI bindings.
# Authoritative Roc/WASM host ABI contracts live in `pkgs/id/examples/roc-world/ABI.md`,
# `pkgs/id/examples/roc-world/platform.roc`, `pkgs/id/examples/roc-web-wasm/ABI.md`,
# `pkgs/id/examples/roc-web-wasm/platform.roc`, and `pkgs/id/examples/roc-stdio/platform.roc`
# (Refs #20792, Refs #20785).
package [Game] {
    lib: "../../../examples/roc-world/package.roc",
    rng: "../../../packages/id-rng/package.roc",
    kit: "../../../packages/id-midway-kit/package.roc",
    primitives: "../../../packages/id-app-primitives/package.roc",
}
