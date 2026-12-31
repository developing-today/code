package [Game] {
    lib: "../../../examples/roc-world/package.roc",
    rng: "../../../packages/id-rng/package.roc",
    kit: "../../../packages/id-midway-kit/package.roc",
    primitives: "../../../packages/id-app-primitives/package.roc",
}
# ABI boundary note (Refs #20792, Refs #20785): Pure Roc library package
# (`package [Game]`) consuming `pkgs/id/examples/roc-world/package.roc`,
# `pkgs/id/packages/id-rng/package.roc`, and `pkgs/id/packages/id-midway-kit/package.roc`
# strictly above the guest ABI boundaries in `pkgs/id/examples/roc-world/ABI.md`
# (`pkgs/id/examples/roc-world/platform.roc`), `pkgs/id/examples/roc-web-wasm/ABI.md`
# (`pkgs/id/examples/roc-web-wasm/platform.roc`), and `pkgs/id/examples/roc-stdio/platform.roc`;
# defines no direct C/WASM FFI shims.
