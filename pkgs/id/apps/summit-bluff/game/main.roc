# ABI drift-audit boundary (Refs #20792, Refs #20785): pure Roc game package
# exposing `[Game]` and importing `pkgs/id/packages/id-midway-kit/package.roc`,
# `pkgs/id/examples/roc-world/package.roc`, and `pkgs/id/packages/id-rng/package.roc`.
# Defines no platform `provides` entrypoints or FFI/Wasm32 exports itself;
# host bindings for `pkgs/id/examples/roc-world/ABI.md` (`plaza_*`),
# `pkgs/id/examples/roc-world/platform.roc`,
# `pkgs/id/examples/roc-web-wasm/ABI.md` (`web_*`),
# `pkgs/id/examples/roc-web-wasm/platform.roc`, and
# `pkgs/id/examples/roc-stdio/platform.roc` live in sibling platform entrypoints
# (`pkgs/id/apps/summit-bluff/program/main.roc`,
# `pkgs/id/apps/summit-bluff/web/main.roc`, and
# `pkgs/id/apps/summit-bluff/stdio/main.roc`).
package [Game] {
    kit: "../../../packages/id-midway-kit/package.roc",
    lib: "../../../examples/roc-world/package.roc",
    rng: "../../../packages/id-rng/package.roc",
    primitives: "../../../packages/id-app-primitives/package.roc",
}
