# Batocera.linux v43 "Glasswing" to v44 "Malachite" (May–Nov 2026): Wayland/LabWC, DRM-Master Latency Traps, Light-Guns & Cabinet Appliance Architecture for `roc-arcade`

- **Slug**: `batocera-linux-v43-glasswing-to-v44-malachite-wayland-labwc-lightguns-and-cabinet-appliance-architecture-for-roc-arcade-2026`
- **Lane**: Research Library Lane 1 — Games & Engines
- **Status**: Completed
- **Last Researched**: `2026-12-25`
- **Next Refresh**: `2027-03-25`
- **Related Issues**: `Refs #20785`, `Refs #28437`
- **Related Catalog Articles**:
  - [Linux Handheld CFW (2026): muOS Andromeda, KNULLI Scarab, ROCKNIX & PortMaster Packaging](./linux-handheld-cfw-2026-muos-andromeda-knulli-scarab-rocknix-and-portmaster-packaging.md)
  - [muOS 2612 Supernova: Pickles Libretro Host, Offline Cheevo Cache & Performance Tiers (2026)](./muos-2612-supernova-pickles-libretro-host-offline-cheevo-cache-and-performance-tiers-2026.md)
  - [RomM 5.5.1 Late-2026 Refresh: Five Browser Runtimes, Webstation Streaming & Gamelist Export](./romm-551-late-2026-refresh-five-browser-runtimes-webstation-streaming-hasheous-hash-sync-and-gamelist-export-2026.md)
  - [Zaparoo Core v2.2.5: Stateful NFC Tokens, ZapScript & Handhelds (2026)](./zaparoo-core-v225-stateful-nfc-tokens-zapscript-and-handhelds-2026.md)
  - [SuperStation One & MiSTer Pi (2026): Cyclone V FPGA Cost Curve & Dual-Output Arcade](./superstation-one-and-mister-pi-2026-cyclone-v-fpga-hardware-cost-curve-and-dual-output-arcade-2026.md)

---

## Executive Summary

**Batocera.linux** shipped two major 2026 releases—**v43 "Glasswing"** (`2026-05-08`, stabilized by **v43.1** on `2026-05-30`) and **v44 "Malachite"** (`2026-11-17`, 481 listed changes)—solidifying its architecture as a controller-first, immutable-root Linux arcade and living-room appliance built around EmulationStation, Wayland + **LabWC**, declarative service/launch plugins, and Rust/native cabinet tooling (including `dmd-play-rust` for dot-matrix displays).

For the **ROC Arcade Program (`#28437`)**, Batocera 43–44 provides both a blueprint and a critical cautionary tale:

1. **What to adopt**: Its **Control Center** (`[hotkey]+[east]`), unified global/in-game hotkey registry (`batocera-hotkeys` / `batocera-joysticks-hotkeys`), structured **`batocera-launch` plugin hooks** (replacing ad-hoc `custom.sh` scripts for TDP/governor/display setup), clean power-button teardown saving gamelists, and compressed read-only game archives (`.squashfs`, `.zar`).
2. **What to guard against**: A documented **Wayland/LabWC DRM-master regression (`batocera.linux#15836`)** on Raspberry Pi 5 (`vc4-kms-v3d`), where `labwc` owning DRM master forced `Moonlight-Qt` off direct `kmsdrm` NV12 planes (~10 ms/frame at 4K@60) onto an OpenGL fallback (~22–24 ms/frame, capped at ~37 FPS with worse controller input latency). Any `roc-arcade` Linux appliance host must preserve a **direct KMS/DRM exclusive handoff** (or explicit compositor lease/teardown) for latency-sensitive game loops and 4K streaming.

---

## 1. Release Timeline & Evolution (2026)

| Release                     | Date         | Scale / Headline Architectural Shifts                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| --------------------------- | ------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Batocera 43 "Glasswing"** | `2026-05-08` | 185 changes; **Batocera Control Center** (`[hotkey]+[east]`) + Wayland touchscreen virtual keyboard; Wayland + **LabWC** default on preferred `x86_64-v3` handhelds; global & in-game hotkey UI/CLIs; `custom.sh` deprecated into managed services; closed-source `DraStic` removed; Dolphin-Triforce merged into mainline Dolphin; `dmd-play-rust` default; Sinden light-gun borders for RPCS3/Wine; Anbernic RG XX series support.                                                                                                                                                                                                                                                                           |
| **Batocera 43.1**           | `2026-05-30` | Stabilization point release fixing missing EmulationStation collections, Steam/Flatpak bugs, Microsoft controller detection, storage-manager partition handling, Dolphin options, light-gun regressions, and RPCS3 exit hangs.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| **Batocera 44 "Malachite"** | `2026-11-17` | 481 changes (81 new, 184 updated, 92 fixed); **LabWC** extended to Raspberry Pi 1/Zero/4, Allwinner H3/H5/H6, Rockchip RK3328, Amlogic S812/S905/S9gen4; **Performance CPU/GPU governors** made default on all boards; TDP/power/governor hooks migrated to **`batocera-launch` plugins**; faster boot (removed fixed storage/audio delays); `SM2-Emu` (Sega Model 1 & Model 2), `LinuxLoader` (Lindbergh), `Odin` (Hikaru/Gaelco), Cemu on `aarch64`, RPCS3 on `SM8550`, Steam Controller (2026) on `x86_64`/Zen3; RPCS3 `.squashfs` & ShadPS4 `.zar` toolboxes; EmulationStation OpenGL ES 3 on ARM/RISC-V; power-button clean game exit saving gamelists; Samba wide-symlink & guest-access security fixes. |

---

## 2. Appliance Architecture & Design Trade-Offs

### 2.1 Batocera vs. KNULLI Scarab vs. muOS (2026)

| Dimension                     | Batocera.linux 44 "Malachite"                                                          | KNULLI Scarab (`20260511`)                                           | muOS 2612 Supernova                                 |
| ----------------------------- | -------------------------------------------------------------------------------------- | -------------------------------------------------------------------- | --------------------------------------------------- |
| **Target Hardware**           | x86_64 PCs/cabinets, Steam Deck/handhelds, RPi, open-BSP ARM SBCs                      | Fork of Batocera adding **closed-BSP** low-RAM handhelds             | Ultra-fast lightweight Linux handheld CFW           |
| **Kernel / License Policy**   | Strictly open-source kernels/bootloaders (rejects proprietary BSPs & closed `DraStic`) | Pragmatic fork permitting proprietary vendor BSPs/u-boot             | Device-tailored handheld images                     |
| **Display Stack**             | Wayland + **LabWC** across x86_64 handhelds, RPi 1/Zero/4/5, and ARM SBCs              | Batocera-derived EmulationStation + lightweight ARM stack            | Direct framebuffer/KMS minimal launcher (`Pickles`) |
| **Lifecycle & Extensibility** | Structured services (replacing `custom.sh`) + `batocera-launch` hooks                  | PortMaster installable via Device Settings menu                      | Modular archive packages + offline cheevo cache     |
| **Release Integrity**         | Official versioned images + online updater (`batocera.org`)                            | **No official SHA-256 checksums** published beside images (CRC only) | Versioned releases                                  |

### 2.2 Arcade & Cabinet Subsystem Highlights

- **Light-Gun & Multi-Screen Support**: v43–v44 expanded multi-gun accuracy across MAME standalone (fixing shaders/sliders/bezels offset bugs), PCSX2, Dolphin, DuckStation, Flycast, RPCS3, and Lindbergh crosshairs, added experimental Sinden borders for RPCS3/Wine, and fixed **VPinball multi-screen** placement under Wayland.
- **Rust Native Utilities**: Replacing legacy scripts/players with **`dmd-play-rust`** as the default DMD animation player demonstrates the growing role of small, zero-overhead Rust binaries inside Linux cabinet appliances.
- **Read-Only Archive Packaging**: Supporting RPCS3 PSN titles as `.squashfs` and ShadPS4 titles as `.zar` archives keeps `/userdata` clean, reduces small-file inode churn on SD/NVMe storage, and aligns with immutable cartridge distribution.

---

## 3. Failure Modes, Benchmarks & Empirical Caveats

### 3.1 Verified LabWC DRM-Master Bottleneck (`batocera.linux#15836`)

In a detailed June 5, 2026 reproduction on **Raspberry Pi 5 (`bcm2712`, `vc4-kms-v3d`)** running Batocera v43 (`labwc 0.9.3`, `Moonlight-Qt 6.1.0`, Linux `6.12.62`) streaming 4K@60 HEVC (80 Mbps):

- **Under `labwc` (Wayland compositor owns DRM master)**: `Moonlight-Qt` logs `Direct rendering via DRM is disabled`, falls back to SDL OpenGL on the `v3d` render node (~22–24 ms/frame), caps throughput at **~37 FPS**, increases controller input latency, and exhibits intermittent diagonal shearing artifacts.
- **Direct KMS (`killall emulationstation labwc` + `SDL_VIDEO_DRIVER=kmsdrm`)**: `Moonlight-Qt` acquires the `vc4` display plane directly (NV12 zero-copy, **~10 ms/frame**), hitting full **4K@60** with zero tearing and lower input latency.
- **Takeaway**: Moving a cabinet/handheld OS to a Wayland compositor (`labwc`) unlocks virtual keyboards, multi-screen overlays, and Control Center popups, _but_ breaks direct DRM plane scanout unless applications use explicit DRM leasing or the launcher tears down/suspends the compositor for full-screen exclusive workloads.

### 3.2 Additional Operational Caveats

- **Wayland Tooling & Mode Selection**: v44 had to fix video-mode mismatches on both `labwc` and X11, YCbCr 4:2:0-only mode filtering, Raspberry Pi 5 DSI/DPI displays being skipped under `labwc`, and `batocera-resolution`/screenshots failing over SSH without a login session.
- **Upgrade & Security Regressions**: Upgrades prior to v44 could overwrite `boot-custom.sh` and Raspberry Pi `autoboot.txt` (fixed from v44 onward), and v44 patched a Samba security issue where secure mode granted guest access and wide symlinks under `/userdata` broke silently.
- **Fact vs. Community Claim**: Release counts, LabWC board coverage, `batocera-launch` plugins, and the Pi 5 `labwc` vs. `kmsdrm` frame-time numbers (~22–24 ms vs. ~10 ms) are directly verified in official Batocera changelogs and GitHub issue `#15836`. General community praise for v43.1 stability is qualitative and not backed by automated latency benchmarks across x86_64 GPUs.

---

## 4. Cross-Platform, Wasm, Android & Nix Implications

- **Linux Appliance / NixOS Parity**: Batocera's shift from imperative `custom.sh` scripts to declarative services and `batocera-launch` hooks maps directly onto a **NixOS-built `roc-arcade` cabinet image** (systemd services + deterministic launch wrappers for CPU/GPU governors, display modes, and controller profiles).
- **Wasm & Android Boundary**: Batocera itself is a Linux appliance OS (not Android or Wasm), though its EmulationStation metadata (`gamelist.xml`, `sort name` override, hardware-type + release-year sorting) directly matches **RomM 5.5.1's gamelist export** and our ROC Arcade Catalog schema (`#28437`).

---

## 5. Concrete Relevance to `developing-today/code` (`roc-arcade`, `#28437`)

| Pattern from Batocera 43–44                                    | Action for `roc-arcade`                                                                        | Rationale                                                                                                                            |
| -------------------------------------------------------------- | ---------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------ |
| **DRM-Master Exclusive Handoff (`#15836`)**                    | **Design `roc-arcade` Linux cabinet launcher to support direct `kmsdrm` or DRM lease**         | Prevents compositor fallback from doubling frame time (~10 ms -> ~22–24 ms) and adding input lag on SBCs/Pi 5.                       |
| **`batocera-launch` Plugin Hooks & Clean Power-Off**           | **Model `roc-arcade` host lifecycle as pre/post-launch hooks + clean shutdown state flush**    | Keeps TDP/governor/shader/overlay policies declarative and guarantees high-score/gamelist persistence on cabinet power-button press. |
| **Control Center & Unified Hotkey Registry**                   | **Reserve a single `[hotkey]+[east]` overlay chord & CLI-inspectable hotkey map**              | Essential for controller-only cabinets and handhelds without keyboards.                                                              |
| **Immutable Archive Packaging (`.squashfs`/`.zar`) + SHA-256** | **Enforce mandatory SHA-256 manifests (unlike KNULLI) for all `roc-arcade` cartridge bundles** | Combines Batocera's clean single-file archive ergonomics with strict supply-chain provenance.                                        |

---

## 6. Primary Sources

1. Batocera.linux Official Changelog (`v43` Glasswing, `v44` Malachite, updated 2026-11-17): https://batocera.org/changelog
2. Batocera.linux GitHub `batocera-Changelog.md`: https://github.com/batocera-linux/batocera.linux/blob/master/batocera-Changelog.md?plain=1
3. Batocera.linux Issue #15836, _Moonlight-Qt on Pi 5: labwc OpenGL fallback throttles 4K framerate_ (2026-06-05): https://github.com/batocera-linux/batocera.linux/issues/15836
4. Retromart, _Batocera in 2026: What It Is, What's New in v43.1 and What's Coming Next_ (2026-05-30): https://retromart.co.uk/blogs/articles/batocera-43-1-guide-latest-features-2026
5. KNULLI Wiki & Scarab (`20260511`) overview: https://knulli.org/
6. Fun-Esports, _Installing Knulli step by step: the complete guide_ (Scarab `20260511`, checksum gap & PortMaster notes, 2026-08-30): https://fun-esports.com/en/blogs/consoles-portables-retro/installer-knulli-guide-complet
