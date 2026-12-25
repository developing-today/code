# Starter Draft: `exA-Arcadia` 4-Slot Cartridge & `JVS` Cabinet Lessons for `ROC Arcade`

- **Status**: `r1` (Starter Draft — Queued for Deep Dive)
- **Lane**: `games-and-engines` (Lane 1)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-02-01`
- **Parent Epic**: `Refs #20785`, `Refs #28437`
- **Related**:
  - [exa-arcadia-and-jvs-jamma-arcade-hardware-standards-2025-2026-1-frame-io-4-slot-cartridges-and-60hz-cabinet-contracts-2026.md](./exa-arcadia-and-jvs-jamma-arcade-hardware-standards-2025-2026-1-frame-io-4-slot-cartridges-and-60hz-cabinet-contracts-2026.md)
  - [arcade-input-to-photon-latency-budget-for-roc-arcade.md](./arcade-input-to-photon-latency-budget-for-roc-arcade.md)

## Goal

Translate proven commercial arcade operator contracts from `exA-Arcadia` (`v1.6.1`) and `JVS`/`ModernJVS` into the `ROC Arcade` host specification (`doc/roc-arcade-program/`): separated I/O vs. game-loop latency telemetry, `tate`/`yoko`/`180°` display flags, and offline multi-slot attract mode.

## Open Questions for `r2`

1. How should `ROC Arcade` cartridge manifests declare preferred aspect ratio and `tate`/`yoko` rotation support?
2. What is the cleanest way to expose separated `I/O poll latency` vs. `simulation+render latency` in the host HUD?
3. Should the Linux cabinet target optionally support `ModernJVS` (`libgpiod`) alongside `GP2040-CE` USB HID?
