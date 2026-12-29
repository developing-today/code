# Shared core package exposing `App.program` (8-callback ABI in ../../roc-world/ABI.md
# and ../../roc-web-wasm/ABI.md) and `App.stdio_program` (../../roc-stdio/platform.roc).
package [App] {
    live: "../../../packages/id-live/package.roc",
    foundation: "../../../packages/id-foundation/package.roc",
    world: "../../../examples/roc-world/package.roc",
}
