# ABI drift audit (2026-12-28T22:19:01Z, base e05b7143e314): platform-agnostic
# Roc package manifest exposing App via pkgs/id/examples/roc-world/package.roc,
# pkgs/id/packages/id-app-kit/package.roc, pkgs/id/packages/id-portions/package.roc,
# and pkgs/id/packages/id-utility-kit/package.roc; declares no host FFI shims or
# direct platform bindings. Zero drift against pkgs/id/examples/roc-world/ABI.md,
# pkgs/id/examples/roc-web-wasm/ABI.md, or pkgs/id/examples/roc-stdio/platform.roc. (Refs #20792, Refs #20785)
package [App] {
    lib: "../../../examples/roc-world/package.roc",
    kit: "../../../packages/id-app-kit/package.roc",
    shared: "../../../packages/id-portions/package.roc",
    util: "../../../packages/id-utility-kit/package.roc",
    primitives: "../../../packages/id-app-primitives/package.roc",
}
