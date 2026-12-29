# ROM Bank Budgeting & Deterministic Log-Diff Testing for ROC Arcade (Starter Draft)

- **Slug**: `rom-bank-budgeting-and-log-diff-testing-for-roc-arcade-starter`
- **Category**: Constrained Authoring & Determinism Testing
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [GBDK-2020 4.4 (SDCC + Linux ARM) & Modern Game Boy Homebrew Toolchains (RGBDS, hUGETracker, romusage) vs. GB Studio (2026)](./gbdk-2020-44-sdcc-rgbds-and-gb-studio-homebrew-toolchains-2026.md)
- **Tracking**: `Refs #20785`, `Refs #28437`

## Seed Scope

Bring proven Game Boy homebrew discipline to ROC Arcade cartridges:

1. **Bundle Budget Reporter**: Build a `romusage`-inspired CI check reporting code, sprite, and audio byte budgets per ROC Arcade title.
2. **Golden Log-Diff Verification**: Apply Game Boy Doctor-style deterministic tick-log diffing across native, Wasm, and Android runs.
