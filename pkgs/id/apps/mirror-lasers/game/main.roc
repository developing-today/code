## The simulation core depends only on portable Roc packages.
package [Game] {
    lib: "../../../examples/roc-world/package.roc",
    sim: "../../../packages/id-sim-sdk/package.roc",
    scene: "../../../packages/id-scene/package.roc",
    primitives: "../../../packages/id-app-primitives/package.roc",
}
