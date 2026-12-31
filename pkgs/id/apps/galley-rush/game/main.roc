## Platform-agnostic Galley Rush game package.
##
## The ID world, browser WASM and line host all compile this same pure state
## machine. No host clock is subscribed to: each player action is one manual
## game step, which makes a replay exactly reproducible.
package [Game] { lib: "../../../examples/roc-world/package.roc",
    primitives: "../../../packages/id-app-primitives/package.roc",
}
