## Platform-agnostic Connect Four game package.
##
## Depends only on pure shared packages (`roc-world`, `id-graph`, `id-sim-sdk`),
## never on any specific platform.
package [Game] {
    lib: "../../../examples/roc-world/package.roc",
    graph: "../../../packages/id-graph/package.roc",
    sim: "../../../packages/id-sim-sdk/package.roc",
    primitives: "../../../packages/id-app-primitives/package.roc",
}
