# ABI scope: pure Roc game package exposing `[Game]` and importing
# `../../../examples/roc-world/package.roc`. Defines no platform
# `provides` entrypoints or FFI/Wasm32 exports itself; host bindings for
# `../../../examples/roc-world/ABI.md` (`plaza_*`),
# `../../../examples/roc-web-wasm/ABI.md` (`web_*`), and
# `../../../examples/roc-stdio/platform.roc` live in sibling platform
# entrypoint modules.
#
# ABI drift-audit cross-references (Refs #20792, Refs #20785): canonical
# platform definitions live in `pkgs/id/examples/roc-world/platform.roc`,
# `pkgs/id/examples/roc-web-wasm/platform.roc`, and
# `pkgs/id/examples/roc-stdio/platform.roc` alongside
# `pkgs/id/examples/roc-world/ABI.md` and `pkgs/id/examples/roc-web-wasm/ABI.md`;
# sibling platform entrypoints are `pkgs/id/apps/paper-comet/program/main.roc`,
# `pkgs/id/apps/paper-comet/web/main.roc`, and
# `pkgs/id/apps/paper-comet/stdio/main.roc`.

package [Game] { lib: "../../../examples/roc-world/package.roc",
    primitives: "../../../packages/id-app-primitives/package.roc",
}
