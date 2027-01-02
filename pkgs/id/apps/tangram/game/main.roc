# ABI.md Boundary Note:
# Platform-agnostic tangram game package manifest depends only on pure-Roc packages (`id-midway-kit`, `roc-world/package.roc`, `id-rng`) and defines no direct host FFI exports.
# Canonical Roc host ABI specifications and platform bindings live in:
# - `pkgs/id/examples/roc-world/ABI.md` (`pkgs/id/examples/roc-world/platform.roc`)
# - `pkgs/id/examples/roc-web-wasm/ABI.md` (`pkgs/id/examples/roc-web-wasm/platform.roc`)
# - `pkgs/id/examples/roc-stdio/platform.roc`
# Verified zero FFI/binding drift at commit `1108a4e57a6f623c7c4b6a358bbc6f736994f08d` (Refs #20792, Refs #20785).
## Platform-agnostic tangram game package.
package [Game] {
    midway: "../../../packages/id-midway-kit/package.roc",
    lib: "../../../examples/roc-world/package.roc",
    rng: "../../../packages/id-rng/package.roc",
    primitives: "../../../packages/id-app-primitives/package.roc",
}
