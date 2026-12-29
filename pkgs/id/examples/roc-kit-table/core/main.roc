# Shared core package exposing `App.program` (8-callback ABI in ../../roc-world/ABI.md
# and ../../roc-web-wasm/ABI.md) and `App.stdio_program` (../../roc-stdio/platform.roc).
package [App] {
    lib: "../../../examples/roc-world/package.roc",
    kit: "../../../packages/id-app-kit/package.roc",
    cards: "../../../packages/id-cards/package.roc",
    hash: "../../../packages/id-hash/package.roc",
    rng: "../../../packages/id-rng/package.roc",
}
