# Zero-dependency Pig dice game rules and text renderer for id.
# ABI boundary: zero-dependency pure Roc package manifest; defines no host FFI
# exports, ABI shims, or platform bindings. Audited against
# `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
# `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`,
# and `pkgs/id/examples/roc-stdio/platform.roc` (zero FFI/binding drift).
package [Pig, PigText] {}
