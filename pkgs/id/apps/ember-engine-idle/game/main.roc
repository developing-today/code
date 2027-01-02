# ABI scope: pure Roc game package exposing `[Game]` and importing
# `../../../examples/roc-world/package.roc`. Defines no platform
# `provides` entrypoints or FFI/Wasm32 exports itself; host bindings for
# `../../../examples/roc-world/ABI.md` (`plaza_*`),
# `../../../examples/roc-web-wasm/ABI.md` (`web_*`), and
# `../../../examples/roc-stdio/platform.roc` live in sibling platform
# entrypoint modules.

package [Game] {
    json: "../../../packages/id-json/package.roc",
    lib: "../../../examples/roc-world/package.roc",
    ember: "../../../packages/id-ember-engine/package.roc",
    econ: "../../../packages/id-economy/package.roc",
    primitives: "../../../packages/id-app-primitives/package.roc",
}
