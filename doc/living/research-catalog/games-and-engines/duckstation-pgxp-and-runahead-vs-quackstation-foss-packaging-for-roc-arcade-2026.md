# DuckStation PGXP & Runahead vs. QuackStation FOSS Packaging for ROC Arcade

- **Slug**: `duckstation-pgxp-runahead-vs-quackstation-starter`
- **Lane**: Lane 1 — Games & Engines (`games-and-engines`)
- **Batch**: `lane1-b047` (`research-library-lane1-b047-v1`)
- **Status**: `r1` (Starter Synthesis)
- **Last Researched**: 2026-12-23
- **Next Refresh**: 2027-06-23
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Related Catalog Items**:
  - [DuckStation (2024–Dec 2026) Deep Dive](./duckstation-2024-2026-psx-pgxp-multiarch-jit-runahead-and-polyform-cc-licensing-quackstation-fork-2026.md)
  - [mGBA Savestate-in-PNG & Lua/GDB Harness for ROC Arcade](./mgba-savestate-in-png-and-lua-gdb-harness-for-roc-arcade-cartridge-testing-2026.md)

## Synthesis & Trade-Offs

For retro arcade hosts and Nix/Linux packaging pipelines, DuckStation and QuackStation split along **upstream technical velocity vs. FOSS redistributability**:

- **DuckStation (Upstream, Dec 2026)**: Best-in-class PGXP, ROV/FSI blending, runahead/rewind refactoring, GunCon/Justifier lightgun accuracy, and ARM64/RV64 JITs — but **non-FOSS** (CC-BY-NC-ND), blocking derivative builds and Linux repo redistribution.
- **QuackStation (GPLv3 Fork)**: Preserves OSI-approved redistributability for Flathub/Nix/Linux distros from the final pre-Sep-2024 GPLv3 base, at the cost of trailing two years of upstream GPU/PGXP/lightgun fixes and requiring Qt lifecycle upgrades.

## ROC Arcade Takeaways

1. Model ROC Arcade's cartridge state buffer so **1–2 frame runahead** and **rewind** share a compact deterministic snapshot allocator without corrupting renderer caches.
2. Keep every ROC Arcade core/host dependency strictly OSI-licensed (MIT/Apache-2.0/BSD/GPLv3) so Nix flake builds and community distributions never face a Flathub-style deprecation cliff.
