# ABI boundary note: pure Roc test package manifest wiring `Consumer` to
# `pkgs/id/packages/id-replay-overlay/package.roc`. Defines no host FFI
# exports or platform bindings; host ABI contracts live in
# `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-web-wasm/ABI.md`,
# and `pkgs/id/examples/roc-stdio/platform.roc`.

package [Consumer, OverlayControl0225z] { replay: "../package.roc" }
