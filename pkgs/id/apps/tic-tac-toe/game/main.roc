## Platform-agnostic Tic-Tac-Toe game package.
##
## Depends only on the pure shared library package (`roc-world/package.roc`),
## never on any specific platform. Both `../program/main.roc` (for `id` /
## `roc-world`) and `../web/main.roc` (for standalone browser `roc-web-wasm`)
## compile against this single implementation.
package [Game] { lib: "../../../examples/roc-world/package.roc",
    primitives: "../../../packages/id-app-primitives/package.roc",
}
