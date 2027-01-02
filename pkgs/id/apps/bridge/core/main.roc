## Platform-agnostic Bridge package. Pure: the roc-world library and the shared
## id-cards deck on id-rng, never a platform.
package [App] {
    hash: "../../../packages/id-hash/package.roc",
    lib: "../../../examples/roc-world/package.roc",
    cards: "../../../packages/id-cards/package.roc",
    rng: "../../../packages/id-rng/package.roc",
    hidden: "../../../packages/id-hidden-view/package.roc",
    primitives: "../../../packages/id-app-primitives/package.roc",
}
