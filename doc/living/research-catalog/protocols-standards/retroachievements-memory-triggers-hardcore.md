---
created: 2026-12-21
last-modified: 2026-12-21
revision: 1
---

# RetroAchievements (`rcheevos`) Memory-Watch Trigger Logic & Hardcore Mode Integrity

- **Status:** `Starter Draft — Pending Dedicated Research Run`
- **Category:** `protocol-standard`
- **Lane:** `lane-1 (games-and-engines)`
- **Tracking Issue(s):** `#20785`, `#28437`, `#28444`
- **Related Entries:** [`procedural-generation-wfc-seeded-prng-deep.md`](../topics-concepts/procedural-generation-wfc-seeded-prng-deep.md), [`zkvm-lockstep-replay-formats.md`](../topics-concepts/zkvm-lockstep-replay-formats.md), [`signed-validators-offline-audit.md`](../topics-concepts/signed-validators-offline-audit.md)
- **Last Updated:** `2026-12-21`
- **Next Refresh:** `2027-03-21`

## 1. Overview

**RetroAchievements** (`rcheevos`) evaluates declarative, memory-watch boolean trigger expressions (delta comparisons, hit counts, `PauseIf`/`ResetIf` guards) against emulator RAM every frame to award achievements and leaderboards, enforcing **Hardcore Mode** by disabling save-state loads, rewind, and cheats on approved emulator versions.

## 2. Key Questions for Dedicated Research Run

- Adapting `rcheevos`-style declarative trigger conditions to inspect pure `id` / ROC Arcade state structs without coupling achievement logic into game source code.
- Contrasting client-enforced Hardcore Mode (emulator allowlisting, save-state lockout) with server-replayed `id.run/v1` signed validators (`#28444`).

## 3. Primary Sources

- RetroArch `rcheevos` Hardcore Mode Policy & Issue Tracking: https://github.com/libretro/RetroArch/issues/16529
