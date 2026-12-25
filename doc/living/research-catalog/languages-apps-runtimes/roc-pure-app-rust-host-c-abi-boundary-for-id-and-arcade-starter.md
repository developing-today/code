# Roc Pure-App + Rust-Host C-ABI Boundary Prototype for `id` & Arcade (Starter Draft)

- **Slug**: `roc-pure-app-rust-host-c-abi-boundary-for-id-and-arcade-starter`
- **Category**: Roc Platform ABI & Dual Native/Wasm CI
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [Roc Zig Compiler Rewrite (2026 Refresh)](./roc-zig-compiler-codegen-10x-shrink-and-rust-host-c-abi-2026.md)
  - [Roc New Zig Compiler `ReleaseSafe` & Erased-Callable Host ABI (2026)](./roc-new-zig-compiler-releasesafe-and-erased-callable-host-abi-2026.md)
- **Tracking**: `Refs #20785`

## Working Hypothesis

Isolating pure protocol/parser/game-rule modules in Roc behind a minimal Rust C-ABI host (`roc_app_main`)—verified on every PR by a dual native + Wasm differential test matrix—captures Roc's sub-5s release compile speed while insulating `id` and ROC Arcade from pre-`0.1` compiler churn.

## Open Questions & Prototype Plan

1. Pin a Nix flake input to a known-good Roc Zig-compiler nightly and verify both native Linux/macOS and Wasm host builds.
2. Add a loop-carried-value differential test (modeled on `roc-lang/roc#10317`) to the CI gate.
3. Track builtins completion (`#9596`) and DWARF debug-info milestones before expanding Roc surface area.
