# Starter Draft: Roc `-safe` Compiler CI & Six-Argument Erased-Callable Host ABI Gate

- **Slug**: `roc-safe-compiler-ci-and-erased-callable-host-abi-starter`
- **Category**: Compilers, Languages & Host ABIs
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r1` (starter draft)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Parent Article**: [Roc New Zig Compiler Nightlies (`-safe`) & Erased-Callable Host ABI (2026)](./roc-new-zig-compiler-releasesafe-and-erased-callable-host-abi-2026.md)
- **Tracking**: `Refs #20785`

## Scope & Action Plan

1. **Untrusted Cartridge Compilation (`-safe`)**: Wire `roc-lang/nightlies` `ReleaseSafe` (`-safe`) binaries into CI/Launchpad pipelines that compile third-party pure Roc code, keeping `ReleaseFast` for local developer loops.
2. **Host ABI Smoke Test**: Add a `wasm32 --opt=size` + native Zig `0.17.0` host test validating the six-argument erased-callable ABI (including non-null `out_desc` storage and `roc_crashed` trap propagation) on every nightly bump.
