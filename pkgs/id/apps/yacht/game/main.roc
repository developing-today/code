## Platform-agnostic Yacht game package.
##
## Depends only on the pure shared library package (`roc-world/package.roc`),
## never on any specific platform. `../program/main.roc` (for `id` /
## `roc-world`) compiles against this implementation, and other platform
## entrypoints can share it the way tic-tac-toe's do.
package [Game] {
    lib: "../../../examples/roc-world/package.roc",
    rng: "../../../packages/id-rng/package.roc",
    dice: "../../../packages/id-dice-scorecard/package.roc",
    primitives: "../../../packages/id-app-primitives/package.roc",
}
