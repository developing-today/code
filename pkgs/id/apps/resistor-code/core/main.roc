package [App] {
    kit: "../../../packages/id-app-kit/package.roc",
    lib: "../../../examples/roc-world/package.roc",
    primitives: "../../../packages/id-app-primitives/package.roc",
}
# ABI.md Boundary Note (2026-12-31, Run 214):
# - Audited against `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
#   `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`,
#   and `pkgs/id/examples/roc-stdio/platform.roc`.
# - Pure Roc package header (`package [App]`) referencing `roc-world/package.roc`;
#   declares no host FFI exports or direct platform bindings (zero ABI drift).
# - Refs #20792, Refs #20785.
