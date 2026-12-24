# Static Recompilation, Wasm & ROC Arcade Host ABI Patterns (Starter Draft)

- **Slug**: `static-recompilation-wasm-and-roc-arcade-host-abi-starter`
- **Category**: ROC Arcade ABI & AOT Preservation
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [Static Binary Recompilation: N64Recomp, XenonRecomp, ReXGlue & Arcade AOT Ports (2026)](./static-binary-recompilation-n64recomp-xenonrecomp-and-arcade-aot-2026.md)
- **Tracking**: `Refs #20785`, `Refs #28437`

## Seed Scope

Extract architectural lessons from `N64Recomp`, `XenonRecomp`/`ReXGlue`, and `VF2-NX-Modern` for ROC Arcade:

1. **JIT-Free Wasm32 & iOS Portability**: Pure AOT compilation (Roc -> native / Wasm32) avoids `W^X` restrictions on browsers, iOS, and locked handhelds.
2. **Configurable Arcade Refresh Rates**: Support fractional arcade tick rates (e.g., `57.52 Hz` Sega Model 2, `59.94 Hz` NTSC, `60.00 Hz`) via a fixed-timestep accumulator decoupled from host display VSync.
3. **Hash-Verified Asset Packs**: Decouple immutable content bundles from runtime binaries with SHA-256 verification at cartridge load.

## Open Questions

- Should ROC Arcade's host tick rate be declared in the cartridge manifest as an exact rational (`numerator / denominator`) to avoid floating-point drift?
