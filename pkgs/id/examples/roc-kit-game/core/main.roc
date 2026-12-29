# Shared core package exposing `App.program` (8-callback ABI in ../../roc-world/ABI.md
# and ../../roc-web-wasm/ABI.md) and `App.stdio_program` (../../roc-stdio/platform.roc).
package [App] {
    kit: "../../../packages/id-app-kit/package.roc",
    midway: "../../../packages/id-midway-kit/package.roc",
    rng: "../../../packages/id-rng/package.roc",
}
