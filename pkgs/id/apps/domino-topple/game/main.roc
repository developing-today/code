# ABI boundary note: pure Roc game package manifest wiring `Game` to
# `pkgs/id/examples/roc-world/package.roc`, `pkgs/id/packages/id-rng/package.roc`,
# and `pkgs/id/packages/id-midway-kit/package.roc`. Defines no host FFI
# exports or platform bindings; host ABI contracts live in
# `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-web-wasm/ABI.md`,
# and `pkgs/id/examples/roc-stdio/platform.roc`.

package [Game] {
    lib: "../../../examples/roc-world/package.roc",
    rng: "../../../packages/id-rng/package.roc",
    kit: "../../../packages/id-midway-kit/package.roc",
    primitives: "../../../packages/id-app-primitives/package.roc",
}
