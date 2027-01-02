# ABI.md drift-audit note (2026-12-27, Refs #20792, Refs #20785):
# Pure Roc package manifest exporting `[App]` and wiring `id-app-kit`,
# `id-portions`, and `id-utility-kit` without host FFI exports or ABI shims.
# Verified zero drift against `pkgs/id/examples/roc-world/ABI.md`,
# `pkgs/id/examples/roc-web-wasm/ABI.md`, and `pkgs/id/examples/roc-stdio/platform.roc`.

package [App] {
    kit: "../../../packages/id-app-kit/package.roc",
    shared: "../../../packages/id-portions/package.roc",
    util: "../../../packages/id-utility-kit/package.roc",
    primitives: "../../../packages/id-app-primitives/package.roc",
}
