## Platform-agnostic hitori game package.
# ABI drift audit (2026-12-28T20:11:12Z, base a1583d1e9f37): platform-agnostic
# Roc package manifest exposing Game via pkgs/id/examples/roc-world/package.roc
# and pkgs/id/packages/id-rng/package.roc; declares no host FFI shims or direct
# platform exports. Platform bindings live in sibling program/, stdio/, and web/
# entrypoints; zero drift against pkgs/id/examples/roc-world/ABI.md,
# pkgs/id/examples/roc-web-wasm/ABI.md, or pkgs/id/examples/roc-stdio/platform.roc.
# (Refs #20792, Refs #20785)
package [Game] {
    lib: "../../../examples/roc-world/package.roc",
    rng: "../../../packages/id-rng/package.roc",
    primitives: "../../../packages/id-app-primitives/package.roc",
}
