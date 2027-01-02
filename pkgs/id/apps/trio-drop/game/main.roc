## Pure shared packages only. Every host uses the same game and result policy.
package [Game] {
    lib: "../../../examples/roc-world/package.roc",
    kit: "../../../packages/id-app-kit/package.roc",
    rng: "../../../packages/id-rng/package.roc",
    primitives: "../../../packages/id-app-primitives/package.roc",
}
