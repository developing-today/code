# ABI.md drift-audit note (Run 134, 2026-12-27T19:26:23Z, Refs #20792, Refs #20785).
# Audited against pkgs/id/examples/roc-world/ABI.md, pkgs/id/examples/roc-web-wasm/ABI.md,
# and Roc platform bindings (roc-world, roc-web-wasm, roc-stdio).
# Scope: pure Roc package manifest exposing Game (deps: id-midway-kit, id-json,
# roc-world/package.roc, id-roguelike, id-graph); zero FFI exports or host ABI shims.
# Drift status: none observed at base commit 785d29835c8fb0cf03a1455c3336a48926fca181.
package [Game] {
    kit: "../../../packages/id-midway-kit/package.roc",
    json: "../../../packages/id-json/package.roc",
    lib: "../../../examples/roc-world/package.roc",
    roguelike: "../../../packages/id-roguelike/package.roc",
    graph: "../../../packages/id-graph/package.roc",
    primitives: "../../../packages/id-app-primitives/package.roc",
}
