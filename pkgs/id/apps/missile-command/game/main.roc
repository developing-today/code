## Platform-agnostic Missile Command package. Pure: the roc-world library and the
## shared id-rng stream, never a platform.
package [Game] {
    kit: "../../../packages/id-midway-kit/package.roc",
    lib: "../../../examples/roc-world/package.roc",
    rng: "../../../packages/id-rng/package.roc",
    primitives: "../../../packages/id-app-primitives/package.roc",
}
