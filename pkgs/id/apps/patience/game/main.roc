## Platform-agnostic Patience game package.
##
## Depends only on pure packages (`roc-world/package.roc` and the shared
## `id-cards` deck on `id-rng`), never on any specific platform.
## `../program/main.roc` (for `id` / `roc-world`) compiles against this
## implementation, and other platform entrypoints can share it the way
## tic-tac-toe's do.
package [Game] {
    lib: "../../../examples/roc-world/package.roc",
    cards: "../../../packages/id-cards/package.roc",
    rng: "../../../packages/id-rng/package.roc",
    primitives: "../../../packages/id-app-primitives/package.roc",
}
