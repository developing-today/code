# ABI boundary: pure Roc package manifest (`sprite-studio/core`); defines no
# host FFI exports or ABI shims. Delegates platform/world bindings to
# `pkgs/id/examples/roc-world/package.roc` and `pkgs/id/packages/id-sprites/package.roc`.
# Audited against `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
# `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`,
# and `pkgs/id/examples/roc-stdio/platform.roc` (zero FFI/binding drift).
package [App] {
    lib: "../../../examples/roc-world/package.roc",
    sprites: "../../../packages/id-sprites/package.roc",
    primitives: "../../../packages/id-app-primitives/package.roc",
}
