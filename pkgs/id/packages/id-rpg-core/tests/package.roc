package [Consumer] { rpg: "../package.roc" }
# ABI boundary note (Refs #20792, #20785):
# Pure platform-agnostic Roc test package header referencing `../package.roc`.
# Exposes no FFI exports or Wasm32 guest ABI bindings
# (`pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
# `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`,
# `pkgs/id/examples/roc-stdio/platform.roc`).
