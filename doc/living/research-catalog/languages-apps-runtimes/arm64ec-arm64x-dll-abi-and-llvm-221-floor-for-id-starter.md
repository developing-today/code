# Windows ARM64EC/ARM64X DLL ABI & LLVM 22.1 Floor for `id` (Starter Draft)

- **Slug**: `arm64ec-arm64x-dll-abi-and-llvm-221-floor-for-id-starter`
- **Category**: Windows-on-ARM Hybrid DLL Packaging
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [Windows ARM64EC & ARM64X Hybrid DLL ABI in Rust (`#145154`)](./arm64ec-and-arm64x-rust-dll-abi-fls-and-llvm-221-2026.md)
  - [Windows PE/COFF Fast Linking (`lld-link` vs. `link.exe`), PDB GHASH & ARM64EC (2026)](./windows-pe-coff-fast-linking-lld-link-vs-msvc-link-and-arm64ec-2026.md)
- **Tracking**: `Refs #20785`

## Working Hypothesis

Requiring LLVM `22.1.0+` (`lld-link.exe`) and Rust's FLS thread-local destructor backend (`#148799`)—verified by loading any ARM64X DLL from both ARM64 and x64 test harnesses—prevents `0xc0000096` privileged-instruction crashes on Windows 11 ARM64.

## Open Questions & Prototype Plan

1. Confirm whether `rustc 1.98+` / `1.100+` ships LLVM `22.1+` and `#148799` by default on `arm64ec-pc-windows-msvc`.
2. Add a dual-host (ARM64 + x64) smoke test if `id` or `launchpad` introduces Windows ARM64X plugins.
