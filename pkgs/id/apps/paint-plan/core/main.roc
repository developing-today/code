# ABI boundary note: pure Roc `package [App]` header depending on
# `pkgs/id/examples/roc-world/package.roc` strictly above the Plaza guest ABI v1
# platform boundary (`pkgs/id/examples/roc-world/ABI.md`, `platform.roc`).
package [App] {
    lib: "../../../examples/roc-world/package.roc",
    kit: "../../../packages/id-app-kit/package.roc",
    shared: "../../../packages/id-portions/package.roc",
    util: "../../../packages/id-utility-kit/package.roc",
    primitives: "../../../packages/id-app-primitives/package.roc",
}
