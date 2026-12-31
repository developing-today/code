## Platform-agnostic chess game package.
##
## Depends only on the pure shared library package (`roc-world/package.roc`),
## never on a specific platform. Both `../program/main.roc` (`roc-world` for
## `id` CLI/server) and `../web/main.roc` (`roc-web-wasm` for standalone
## browser WebAssembly) compile against this single implementation.
# ABI.md drift audit (2026-12-27, base 3155d8d717ff):
# Audited against pkgs/id/examples/roc-world/ABI.md and
# pkgs/id/examples/roc-web-wasm/ABI.md.
# Platform-agnostic Roc package [Game] depending only on
# roc-world/package.roc; zero FFI exports or Roc host ABI shims.
# Status: zero ABI drift (Refs #20792, Refs #20785).
package [Game] { lib: "../../../examples/roc-world/package.roc",
    primitives: "../../../packages/id-app-primitives/package.roc",
}
