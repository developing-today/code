## Platform-agnostic skyscrapers-puzzle game package.
# ABI scope: pure Roc game package exposing `[Game]` and importing
# `../../../examples/roc-world/package.roc`. Defines no platform
# `provides` entrypoints or FFI/Wasm32 exports itself; host bindings for
# `../../../examples/roc-world/ABI.md` (`plaza_*`),
# `../../../examples/roc-web-wasm/ABI.md` (`web_*`), and
# `../../../examples/roc-stdio/platform.roc` live in sibling platform
# entrypoint modules.
package [Game] {
    midway: "../../../packages/id-midway-kit/package.roc",
    lib: "../../../examples/roc-world/package.roc",
    rng: "../../../packages/id-rng/package.roc",
    primitives: "../../../packages/id-app-primitives/package.roc",
}
