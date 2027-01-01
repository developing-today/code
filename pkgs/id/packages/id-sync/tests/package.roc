package [Consumer, ConvergenceModel, SyncFlow2009z] { sync: "../package.roc" }
# ABI boundary note (Refs #20792, Refs #20785): Pure Roc test package manifest
# consuming `pkgs/id/packages/id-sync/package.roc` strictly above the guest ABI
# boundaries in `pkgs/id/examples/roc-world/ABI.md` (`pkgs/id/examples/roc-world/platform.roc`),
# `pkgs/id/examples/roc-web-wasm/ABI.md` (`pkgs/id/examples/roc-web-wasm/platform.roc`),
# and `pkgs/id/examples/roc-stdio/platform.roc`; defines no direct C/WASM FFI shims.
