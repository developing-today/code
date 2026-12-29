# NES NMI Dirty-Flag & 9-Byte Entity Table Patterns for ROC Arcade (Starter Draft)

- **Slug**: `nes-nmi-dirty-flag-and-9byte-entity-table-patterns-for-roc-arcade-starter`
- **Category**: ROC Arcade Constrained Design Patterns
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [llvm-mos & Modern 8-Bit NES/6502 Homebrew Toolchains (2026)](./llvm-mos-modern-c-cpp23-6502-and-nes-homebrew-toolchains-2026.md)
- **Tracking**: `Refs #20785`, `Refs #28437`

## Seed Scope

Document concrete 8-bit engineering patterns from `llvm-mos` / NES homebrew for ROC Arcade's reference templates:

1. Logic/render dirty-flag separation (pure `step` emits compact VRAM/tile/palette diffs drained at frame boundary).
2. Compact data-table entity definitions and deterministic dual-LFSR PRNG seeding on first player input frame.
