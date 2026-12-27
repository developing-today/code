# Arcade ROM Encryption, Suicide Batteries & Hardware Preservation

- **Slug**: `arcade-rom-encryption-suicide-batteries-preservation`
- **Category**: `topics-concepts`
- **Lane**: `lane-1` (`games-and-engines`)
- **Status**: `starter-draft` (`r1`)
- **Last Researched**: `2026-12-21`
- **Next Refresh**: `2027-01-21`
- **Tracking Refs**: `#20785`, `#28437`
- **Related Items**:
  - [CPS-1 / CPS-2 & Neo Geo MVS Arcade Hardware Architecture](./retro-arcade-hardware-cps1-cps2-neogeo-mvs-architecture.md)
  - [Signed Validators & Offline Audit](./signed-validators-offline-audit.md)

## Overview

From the late 1980s through the 1990s, arcade manufacturers combated bootleg PCBs by encrypting program ROMs and storing decryption keys in battery-backed volatile SRAM inside custom CPU modules—including **Capcom's CPS-2** (DL-1525 encrypted 68000) and **Sega's System 16 / System 24** (Hitachi FD1089 / FD1094 encrypted 68000). When the coin-cell lithium battery inevitably depleted after 5–15 years, the key vanished ("suicide") and the original board became permanently unbootable without hardware intervention.

## Initial Takeaways & Open Questions

- **Clean Restoration Milestone**: In April 2016, Eduardo Cruz, Artemio Urbina, and Ian Court reverse-engineered Capcom's CPS-2 security programming interface ([CP System II](https://capcom.fandom.com/wiki/CP_System_II)), enabling original B-boards to be reprogrammed with factory keys or converted to battery-free operation without destructive hardware mods.
- **Anti-Pattern for Modern Preservation**: Hardware-bound ephemeral keys destroy cultural artifacts; `developing-today/code` and **ROC Arcade Catalog (`#28437`)** rely on open, content-addressed bundles verified by public-key signatures (see [Signed Validators & Offline Audit](./signed-validators-offline-audit.md)) rather than obscurity or volatile DRM.
- **Next Deep-Research Questions**:
  1. Compare CPS-2 XOR/Feistel key schedules against Sega FD1089/FD1094 and CPS-3 SH-2 CD-ROM encryption.
  2. Document how MAME's ROM-set verification (`romcmp` / SHA-1 / CRC32) models encrypted vs. decrypted preservation sets.
  3. Extract lessons for long-term (30+ year) offline playability of signed Launchpad game packages.
