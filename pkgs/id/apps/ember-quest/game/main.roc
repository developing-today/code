## Platform-agnostic Ember Quest game package.
##
## Depends only on the pure shared library package (`roc-world/package.roc`)
## and `id-rng/package.roc`, never on a specific platform. Compiled identically
## by `../program/main.roc` (`roc-world`), `../web/main.roc` (`roc-web-wasm`),
## and `../stdio/main.roc` (`roc-stdio`).
package [Game] {
    lib: "../../../examples/roc-world/package.roc",
    rng: "../../../packages/id-rng/package.roc",
    primitives: "../../../packages/id-app-primitives/package.roc",
}
