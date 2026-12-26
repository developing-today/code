# `xemu` v0.8.x & Sega Chihiro Arcade Fork: QEMU v10.2 LLE, NV2A Vulkan, JVS Media-Board Firmware Contracts & Lessons for `roc-arcade` (2026)

- **Status:** Active Reference (Dec 2026)
- **Lane:** Research Library Lane 1 — Games & Engines
- **Primary Sources:**
  - Upstream Repository (Dec 2026) — [`xemu-project/xemu`](https://github.com/xemu-project/xemu) (`v0.8.141`, QEMU v10.2.0 base, GPL-2.0 / LGPL-2.1)
  - RetroBIOS Technical Profile (Nov 2026) — [`xemu Chihiro` BIOS & Hardware Profile](https://abdess.github.io/retrobios/emulators/xemu-chihiro/) (profiling [`Tovarichtch/xemu`](https://github.com/Tovarichtch/xemu) `perf-experimental` branch)
  - Downstream Chihiro Fork — [`tattoohanz/XPSemu-Chihiro`](https://github.com/tattoohanz/XPSemu-Chihiro)
  - Compatibility & Testing Trackers — [xemu Compatibility Priority List](https://xemu.app/testing_priority)
  - Android Port & GPL Governance Coverage (Mar 2026) — [Time Extension: New Android Xbox Emulator Comes Under Fire From Xemu Developer](https://www.timeextension.com/news/2026/03/grifters-will-grift-new-android-xbox-emulator-comes-under-fire-from-xemu-developer)

## Executive Summary

**`xemu`** (`v0.8.141` as of December 2026, led by Matt Borgerson) is the primary open-source low-level emulator (LLE) for the original Microsoft Xbox (2001), built directly atop **QEMU v10.2.0** and reporting ~80% of the retail library as Playable. Equally important for arcade preservation, **`Tovarichtch/xemu`** (`perf-experimental` branch, shipped by both **RetroBat** and **Batocera** and extended by forks like `XPSemu-Chihiro`) layers a complete **Sega Chihiro** arcade machine onto `xemu`—emulating the Chihiro Media Board, Cypress AN2131 / 8051 microcontroller, JVS cabinet I/O, drive boards, card readers, and DIMM network board.

For `developing-today/code` and **`roc-arcade`**, `xemu` + `xemu-chihiro` provide three concrete engineering references:

1. **Strict Machine-Boot & Firmware Validation Contracts:** `xemu-chihiro` validates exact file sizes, SHA-1 hashes, and internal firmware markers (`MBDT` at `0xFFE00`, `FIRM_VERSION is here!`) before unpausing the VM—a clean blueprint for fail-closed `roc-arcade` cartridge/BIOS manifest checks.
2. **Whole-Machine LLE & `qcow2` Snapshot Stores vs. HLE:** Inheriting QEMU's block/migration stack gives `xemu` deterministic full-machine snapshots (`chihiro_snapshots.qcow2`), GDB stub debugging, and real System Link / Insignia networking, at the cost of heavy GPU/NV2A emulation overhead and Vulkan/resolution-scaling edge cases.
3. **GPL-2.0 Packaging & Mobile Governance Lessons:** The March 2026 unofficial paid Android port controversy illustrates how copyleft emulators face ecosystem fragmentation when official mobile ports lag behind handheld demand.

---

## Upstream `xemu` v0.8.x Architecture (QEMU v10.2.0 LLE)

Unlike HLE approaches (such as Cxbx-Reloaded, which translates Xbox kernel calls directly onto Windows APIs), `xemu` emulates the full Xbox hardware platform inside QEMU:

- **QEMU v10.2.0 Core & Cross-Architecture TCG:** Rebased onto QEMU v10.2.0 in early 2026 (`target/i386` guest CPU translated via QEMU TCG onto x86_64 and AArch64 hosts; FreeBSD 15+, Linux, Windows, and signed macOS builds via `xemu.entitlements`).
- **NV2A GPU (OpenGL + Vulkan Backends):** Emulates NVIDIA's custom NV2A fixed-function/programmable pipeline with both OpenGL and Vulkan renderers. Late-2026 upstream commits focus on hardware-accurate timing (`nv2a: Update Conexant field counter on vblank`), GPU selection parity (`nv2a/vk: Select physical device that GL context was created with`), point-size state regression tests (`tests/nv2a`), and bumping `SPIRV-Reflect` to `vulkan-sdk-1.4.370.0`.
- **MCPX APU & DSP56300 Audio:** Emulates the NVIDIA nForce MCPX audio processor and Motorola DSP56300 subproject (notably disabling the legacy SDL2 audio backend in 2026 during SDL/audio cleanup).
- **Networking & Preservation:** Supports real Ethernet/System Link play between `xemu` instances or physical Xbox consoles, plus **Insignia** (Xbox Live 1.0 replacement).
- **Zero-Bundled-Firmware Policy:** Requires user-dumped MCPX boot ROM, Xbox flash BIOS, EEPROM, and HDD image (`qcow2`), keeping the repository strictly GPL-2.0 / LGPL-2.1 clean.

---

## Sega Chihiro Arcade Extension (`Tovarichtch/xemu`)

The **Sega Chihiro** (2002) pairs an Xbox-derived x86/NV2A baseboard (expanded to 128 MB RAM) with Sega's **Media Board** (GD-ROM / NetDIMM storage, SH-4/security PIC/AN2131 USB bridge, JVS cabinet I/O, and network board) powering arcade classics such as _OutRun 2 / OutRun 2 SP_, _Virtua Cop 3_, _The House of the Dead 3_, and _Crazy Taxi: High Roller_.

`Tovarichtch/xemu` (`v0.8.134-406-g0d44d803b2` / `v0.8.134-410-g98fbd75` on `perf-experimental`) implements the Chihiro machine directly in `hw/xbox/chihiro/chihiro.c` and `chihiro-netboard.c`:

### Hardware Subsystems Emulated

- **Media Board & AN2131 / 8051 Firmware:** Emulates the media board ASIC and Cypress AN2131 USB microcontroller firmware.
- **JVS I/O, Drive Boards & Card Readers:** Connects standard JVS arcade cabinet controls, force-feedback drive boards, and magnetic/IC card readers (saving per-game saves, DIMM system areas, and card images automatically).
- **DIMM Network Board (`chihiro-netboard.c`):** Enables linked multi-cabinet arcade play when supplied with DIMM network firmware.

### Fail-Closed 9-File Firmware & State Contract (Profiled Nov 2026)

| File                                                                        | Role                                     | Required?                           | Validation & Behavior                                                                                                  |
| :-------------------------------------------------------------------------- | :--------------------------------------- | :---------------------------------- | :--------------------------------------------------------------------------------------------------------------------- |
| `chihiro_xbox_bios.bin`                                                     | Chihiro MCPX X2 BIOS (embedded boot ROM) | **Yes**                             | Exact 512 KiB + SHA-1 `b700b0041af8f84835e45d1d1250247bf7077188`; never falls back to retail Xbox BIOS                 |
| `fpr21042_m29w160et.bin` _(or `fpr-23887_29lv160te.ic4` / `fpr-23887.bin`)_ | Media board flash ROM (`SEGABOOT`)       | **Yes**                             | Up to 4 MiB; parses `SEGABOOT` version from 2nd MiB and `MBDT` board serial at `0xFFE00`                               |
| `ic10_g24lc64.bin`                                                          | Base board QC EEPROM                     | **Yes**                             | Exact 8 KiB; missing or wrong size keeps VM paused                                                                     |
| `pc20_g24lc64.bin`                                                          | Base board SC EEPROM                     | **Yes**                             | Exact 8 KiB; missing or wrong size keeps VM paused                                                                     |
| `ic11_24lc024.bin`                                                          | Base board config EEPROM                 | **Yes**                             | Exact 128 B; missing or wrong size keeps VM paused                                                                     |
| `chihiro_eeprom.bin`                                                        | Chihiro Xbox EEPROM                      | Optional (auto-generated)           | Must be 256 B; retail-keyed files are renamed aside and replaced with a debug-keyed EEPROM                             |
| `chihiro_snapshots.qcow2`                                                   | QEMU VM snapshot store                   | Optional (auto-created)             | Configured via `chihiro.roms.snapshot_store_path`; unreadable store disables snapshots                                 |
| `ver1305.bin`                                                               | DIMM network firmware (13.05)            | Optional (required for linked play) | Parsed via `FIRM_VERSION is here!` marker; absent → reports `3.17`, failing version checks in _OutRun 2 SP_ & _Gundam_ |

---

## Trade-Offs, Failure Modes & Ecosystem Risks

1. **Vulkan Renderer & Resolution Scaling Regressions:** Community compatibility reports through late 2026 still flag Vulkan-specific artifacts and performance regressions compared to OpenGL on specific NV2A edge cases (e.g., shadow/bloom scaling artifacts, `Same color & zeta surface offset` warnings, and `[Assertion] segment_offset != 0` crashes in _Splinter Cell: Double Agent_ and slower Vulkan throughput in _Breakdown_ and _Just Cause_).
2. **Fork Divergence (`Tovarichtch/xemu` vs. Upstream `xemu`):** The Chihiro machine lives ~410 commits off `v0.8.134` in a community fork (`perf-experimental`) rather than upstream `v0.8.141`, creating rebase drag for RetroBat, Batocera, and downstream forks like `XPSemu-Chihiro`.
3. **Copyleft Licensing vs. Paid Mobile Ports:** In March 2026, an unofficial paid Android port of `xemu` triggered public pushback from Matt Borgerson (who noted an official free Android release is planned). While GPL-2.0 legally permits commercial distribution provided full modified source is released under GPL-2.0, uncoordinated forks fracture bug reports and user trust.
4. **Heavy Host Footprint for Wasm/Mobile:** Because `xemu` embeds full QEMU TCG + NV2A shader translation, it is far heavier than single-system 2D/3D emulators—making desktop/x86_64 and high-end ARM64 Linux/Android handhelds realistic targets, while browser Wasm remains impractical despite QEMU 10.2's `os-wasm.c` stubs.

---

## Concrete Relevance to `roc-arcade` & `developing-today/code`

1. **Adopt `xemu-chihiro`'s Fail-Closed Manifest Validation for `roc-arcade` Cartridges & Host Assets:** Verify exact byte size + cryptographic hash (BLAKE3/SHA-256) and header magic/version markers _before_ starting the game loop, pausing with an explicit diagnostic naming the missing or mismatched asset rather than crashing mid-boot.
2. **Separate Immutable Read-Only ROMs from Mutable Per-Game / Cabinet State:** `xemu-chihiro` cleanly separates read-only BIOS/flash dumps from auto-created mutable artifacts (`chihiro_eeprom.bin`, `chihiro_snapshots.qcow2`, per-game saves, and card images) in a dedicated data directory—a pattern `roc-arcade` should mirror for immutable `.roc`/Wasm cartridges vs. writable save/high-score/snapshot stores.
3. **Cabinet Network-Version Handshaking:** The `ver1305.bin` vs. `3.17` failure mode in linked Chihiro cabinets (_OutRun 2 SP_) is a direct reminder for `roc-arcade` rollback/LAN netplay: surface protocol/host-ABI version mismatches explicitly during lobby handshake before entering gameplay.

---

## Related Research Catalog Entries

- [exA-Arcadia & JVS/JAMMA Arcade Hardware Standards (2025–2026): 1-Frame I/O, 4-Slot Cartridges & 60 Hz Cabinet Contracts](./exa-arcadia-and-jvs-jamma-arcade-hardware-standards-2025-2026-1-frame-io-4-slot-cartridges-and-60hz-cabinet-contracts-2026.md)
- [Sega Model 2, Model 3 & NAOMI 3D Arcade Hardware (2026)](./sega-model-2-model-3-and-naomi-3d-arcade-hardware-2026.md)
- [Batocera Linux v43 Glasswing to v44 Malachite: Wayland `labwc`, Lightguns & Cabinet Appliance Architecture for `roc-arcade`](./batocera-linux-v43-glasswing-to-v44-malachite-wayland-labwc-lightguns-and-cabinet-appliance-architecture-for-roc-arcade-2026.md)
- [Xenia Canary (2025–2026): Xbox 360 Vulkan/D3D12 Shader Accuracy, APU Pacing & Netplay v6](./xenia-canary-2025-2026-xbox-360-vulkan-d3d12-shader-accuracy-apu-pacing-and-netplay-v6-2026.md)
- [shadPS4 v0.8 to v0.21 (2025–2026): PS4 x86 Direct Execution, GCN→Vulkan, `sceNet` P2P & Rosetta 2](./shadps4-v08-to-v021-2025-2026-ps4-x86-direct-exec-gcn-vulkan-scenet-p2p-and-rosetta2-2026.md)
