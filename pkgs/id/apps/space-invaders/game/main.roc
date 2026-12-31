## Platform-agnostic space-invaders game package.
##
## Depends only on the pure shared library package (`roc-world/package.roc`),
## never on a specific platform. Both `../program/main.roc` (`roc-world` for
## `id` CLI/server) and `../web/main.roc` (`roc-web-wasm` for standalone
## browser WebAssembly) compile against this single implementation.
package [Game] { lib: "../../../examples/roc-world/package.roc",
    primitives: "../../../packages/id-app-primitives/package.roc",
}
