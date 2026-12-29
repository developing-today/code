# RetroDECK 0.9–0.10.10b (2025–2026): Layered Flatpak Component Sub-Sandboxes, ES-DE, PortMaster, and Appliance Packaging for ROC Arcade

- **Category**: Games & Engines — Retro & Modern Arcade Appliance Packaging
- **Last Verified**: 2026-12-27
- **Primary Upstream**: [RetroDECK (`retrodeck.net`)](https://retrodeck.net/), [`RetroDECK/RetroDECK` Releases](https://github.com/RetroDECK/RetroDECK/releases), [RetroDECK `0.10.0b` Release Notes](https://newreleases.io/project/github/RetroDECK/RetroDECK/release/0.10.0b), [RetroDECK CLI Guide](https://retrodeck.readthedocs.io/en/latest/wiki_development/general/cli-guide/)
- **Related Program**: ROC Arcade Catalog (`#28437`), Research Library (`#20785`)
- **Companion Catalog Entries**:
  - [Batocera Linux v43–v44: Wayland/labwc, Lightguns, and Cabinet Appliance Architecture for ROC Arcade](./batocera-linux-v43-glasswing-to-v44-malachite-wayland-labwc-lightguns-and-cabinet-appliance-architecture-for-roc-arcade-2026.md)
  - [ES-DE 3.3–3.5.0: Multi-System Frontend, `gamelist.xml`, Dual-Screen Companion, and Android Licensing](./es-de-33-to-350-multi-system-frontend-gamelist-xml-dual-screen-companion-and-android-licensing-for-roc-arcade-2026.md)
  - [Linux Handheld CFW (2026): muOS Andromeda, KNULLI Scarab, ROCKNIX, and PortMaster Packaging](./linux-handheld-cfw-2026-muos-andromeda-knulli-scarab-rocknix-and-portmaster-packaging.md)
  - [Azahar 2127–2128-alpha: 3DS Emulation, Bit-Perfect DSP HLE, ADPF Android, and Shader Stutter](./azahar-2127-to-2128-alpha-3ds-emulation-bit-perfect-dsp-hle-adpf-android-shader-stutter-and-roc-arcade-2026.md)
  - [OpenBOR v4.0 (Build 7533–8025): BSD 2D Beat-'Em-Up Engine, PAK ABI Drift, and Multi-Engine Dispatch](./openbor-v40-build-7533-to-8025-and-fartsbor-2026-bsd-2d-beatemup-engine-pak-abi-drift-multi-engine-libretro-dispatch-and-roc-arcade-2026.md)
  - [UZDoom 5.0 (GZDoom Fork): ZScript, MBF21, ID24, Security Fixes, and GPLv3 Governance](./uzdoom-50-gzdoom-fork-zscript-mbf21-id24-security-fixes-and-gplv3-governance-for-roc-arcade-2026.md)
  - [Valve Gamescope 3.16–3.17.1: DRM/KMS Direct Scanout, VRR/HDR LUTs, and Cabinet Failure Modes](./valve-gamescope-316-to-3171-2025-2026-drm-kms-direct-scanout-async-vulkan-compute-vrr-hdr-luts-and-cabinet-appliance-failure-modes-for-roc-arcade-2026.md)

## Executive Summary

**RetroDECK** (`net.retrodeck.retrodeck`) is an all-in-one Linux retro gaming and emulation appliance distributed as a single Flathub Flatpak targeting Steam Deck, Linux desktops, HTPCs, and console-style Linux builds ([`retrodeck.net`](https://retrodeck.net/)). Between `0.9.0b` (2025) and `0.10.10b` (Oct 2, 2026; with `0.10.11b` and `0.11.0` Cooker pre-releases active in Dec 2026), RetroDECK executed a major architectural rewrite—internally nicknamed the **"Fatpak"**—that turns a monolithic emulator bundle into a **layered, component-based Flatpak** where every emulator, game engine, client, and utility runs inside its own isolated sub-sandbox while sharing deduplicated runtime libraries ([`0.10.0b` Release Notes](https://newreleases.io/project/github/RetroDECK/RetroDECK/release/0.10.0b), [RetroDECK Blog](https://retrodeck.readthedocs.io/en/latest/blog/)).

For **ROC Arcade (`#28437`)**, RetroDECK provides a concrete Linux desktop/handheld middle ground between full-OS cabinet images (Batocera) and host-mutating installer scripts (EmuDeck): one reproducible container, unified user-facing data directories, per-component reset/upgrade CLI hooks, and strict sub-sandbox isolation between heterogeneous runtimes.

## Release Timeline (2025 – Dec 2026)

| Release                              | Period            | Key Verified Changes                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| :----------------------------------- | :---------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`0.9.0b`–`0.9.4b`**                | 2025              | PortMaster integration, Steam ROM Manager (SRM) integration, Godot Configurator work, Ryujinx moved to Legacy status after upstream shutdown ([Blog](https://retrodeck.readthedocs.io/en/latest/blog/), [Releases](https://github.com/RetroDECK/RetroDECK/releases)).                                                                                                                                                                                                                                                                                                                                                          |
| **`0.10.0b`** (_Dastardly Dansband_) | Early–Mid 2026    | Complete rebuild into modular component-based Flatpak with isolated sub-sandboxes per emulator/engine/client; upgraded runtime to `org.kde.Platform 6.10`; author-reported **~800 MB** application size reduction via decoupled/shared libraries; added **Azahar** (default 3DS), **Ryubing** (Switch), **XRoar**, **OpenBOR** (`.bor`/`.openbor` launcher), **Flips** (IPS/BPS patcher); added `retrodeck/storage`, Steam Sync first-run prompt, and Flatpak Steam support in SRM; **broke Ponzu** external injection ([`0.10.0b` Release Notes](https://newreleases.io/project/github/RetroDECK/RetroDECK/release/0.10.0b)). |
| **`0.10.10b`**                       | 2026-10-02        | Latest stable `0.10.x` Flathub release ([Releases](https://github.com/RetroDECK/RetroDECK/releases)).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| **`0.10.11b` / `0.11.0` Cooker**     | 2026-11 – 2026-12 | Active Cooker pre-releases (`cooker-0.10.11b-DaedalusJill`, `branch-0_11_0` builds) testing next-cycle updates ([Cooker Releases](https://github.com/XargonWan/RetroDECK-cooker/releases)).                                                                                                                                                                                                                                                                                                                                                                                                                                    |

## Architectural Deep Dive

### 1. Layered Flatpak Sub-Sandboxes ("Fatpak") & Deduplication

Unlike script-based managers that install dozens of independent host packages or separate Flatpaks with divergent library stacks, RetroDECK `0.10.x` ships a unified Flatpak (`net.retrodeck.retrodeck`) built atop `org.kde.Platform 6.10` with decoupled internal components:

- **Per-Component Sub-Sandboxing**: Each emulator (RetroArch, MAME, Azahar, PPSSPP, XRoar, Ryubing), game engine (UZDoom/GZDoom, OpenBOR), port runtime (PortMaster), client (Mudlet), and utility (Steam ROM Manager, Flips) executes in its own isolated sub-sandbox inside the RetroDECK environment ([`0.10.0b` Release Notes](https://newreleases.io/project/github/RetroDECK/RetroDECK/release/0.10.0b), [`retrodeck.net`](https://retrodeck.net/)).
- **Storage Efficiency**: Deduplicating shared libraries across bundled components cut the overall application footprint by roughly **800 MB** in `0.10.0b` (project-reported figure).
- **Hard Isolation Trade-Off (Ponzu Break)**: Because `0.10.0b` enforces the layered Flatpak boundary, unofficial external emulator injection via **Ponzu** stopped working—illustrating the classic tension between reproducible sandboxing and ad-hoc user binary injection.

### 2. Unified User-Facing Directory Contract & Wrappers

RetroDECK abstracts away each emulator's idiosyncratic config/save paths behind a single user-visible `retrodeck/` directory tree: `BIOS`, `Borders`, `Cheats`, `Logs`, `Mods`, `ROMs`, `Saves`, `Screenshots`, `Shaders`, `States`, `Storage`, `Texture Packs`, and `Videos` ([`retrodeck.net`](https://retrodeck.net/)). Engine-specific launchers—such as the custom OpenBOR launcher (`.bor`/`.openbor`) and `.doom` wrapper (supporting spaces, symlinks, and IWADs)—normalize mod and content launching inside ES-DE.

### 3. Configurator, Steam Integration & Deterministic Reset CLI

- **RetroDECK Configurator**: Launched from ES-DE's main menu for BIOS validation, file compression, presets, Flips IPS/BPS patching, and component tuning.
- **Steam & Controller Layer**: Built-in Steam ROM Manager (including Flatpak Steam support in `0.10.0b`), optional first-run Steam Sync, and pre-built Steam Input controller layouts for Steam Deck and external controllers.
- **CLI Lifecycle & Upgrade Testing**: Exposes scriptable recovery and migration hooks via `flatpak run net.retrodeck.retrodeck`, including `--reset-component`, `--reset-retrodeck` / `--reset-all`, and `--test-upgrade <version>` to replay version-migration scripts deterministically ([CLI Guide](https://retrodeck.readthedocs.io/en/latest/wiki_development/general/cli-guide/)).

## Arcade Appliance Packaging Comparison for `developing-today/code`

| Dimension                      | RetroDECK `0.10.x` (Flatpak)                                                       | Batocera Linux `v43`–`v44`                            | Handheld CFW (muOS / KNULLI / ROCKNIX)                               |
| :----------------------------- | :--------------------------------------------------------------------------------- | :---------------------------------------------------- | :------------------------------------------------------------------- |
| **Delivery Unit**              | Single layered Flatpak (`net.retrodeck.retrodeck`)                                 | Immutable full Linux OS image                         | Device-specific immutable OS image + PortMaster                      |
| **Host OS Impact**             | Zero host package mutation; runs on SteamOS/desktop Linux                          | Replaces host OS (dedicated cabinet/HTPC)             | Replaces handheld OS (ARM SoCs)                                      |
| **Component Isolation**        | Per-component sub-sandboxes inside Flatpak                                         | OS-level packaged emulators + `labwc`/Wayland         | Shared squashfs/overlay + PortMaster runtimes                        |
| **Upgrade & Rollback**         | Flathub atomic update + `--reset-component` / `--test-upgrade`                     | A/B boot image upgrade                                | Image flash / OTA + SD card separation                               |
| **Best Lesson for ROC Arcade** | Single-package Linux/Steam Deck shell with per-component reset & unified data tree | Dedicated KMS/Gamescope cabinet boot & lightgun stack | Minimalist ARM handheld packaging & PortMaster cartridge conventions |

## Actionable Recommendations for `developing-today/code` (`#28437`)

1. **Adopt RetroDECK's Unified User-Data Tree for `roc-arcade`**: Keep all user-visible state (`roms`/`cartridges`, `saves`, `states`, `shaders`, `logs`, `mods`, `storage`) under one predictable root directory so cartridges, hosts, and desktop/Steam Deck shells never scatter hidden dotfiles across `$HOME`.
2. **Ship First-Class `--reset-component` and `--test-upgrade <version>` CLI Hooks**: Any ROC Arcade shell or multi-host launcher should include idempotent component-reset and migration-replay CLI flags modeled on RetroDECK's CLI guide so upgrades can be regression-tested in CI.
3. **Target Flathub / Layered Flatpak (Alongside Nix) for SteamOS & Linux Desktops**: For Steam Deck and immutable Linux desktops (Bazzite, SteamOS, Fedora Silverblue), distributing the ROC Arcade host + shell as a self-contained Flatpak avoids host-library drift while preserving Steam Input integration.

## Primary Sources

- [RetroDECK Official Site (`retrodeck.net`)](https://retrodeck.net/) — Unified directory contract, ES-DE/SRM/PortMaster/RetroAchievements/Steam Input integration, built-in components (Azahar, PPSSPP, UZDoom, OpenBOR, RetroArch, MAME, Flips, Mudlet).
- [`RetroDECK/RetroDECK` GitHub Releases](https://github.com/RetroDECK/RetroDECK/releases) — `0.9.4b` through `0.10.10b` (Oct 2, 2026) release cadence.
- [RetroDECK `0.10.0b` (_Dastardly Dansband_) Release Notes](https://newreleases.io/project/github/RetroDECK/RetroDECK/release/0.10.0b) — Modular component sub-sandboxes, `org.kde.Platform 6.10`, ~800 MB footprint reduction, Azahar/Ryubing/XRoar/OpenBOR/Flips additions, Flatpak Steam SRM support, and Ponzu incompatibility.
- [RetroDECK CLI Guide](https://retrodeck.readthedocs.io/en/latest/wiki_development/general/cli-guide/) — `flatpak run net.retrodeck.retrodeck` flags (`--reset-component`, `--reset-retrodeck`, `--reset-all`, `--test-upgrade <version>`).
- [RetroDECK Blog & Cooker Releases](https://retrodeck.readthedocs.io/en/latest/blog/) & [`RetroDECK-cooker` Releases](https://github.com/XargonWan/RetroDECK-cooker/releases) — "Fatpak" architecture evolution, `0.9.0b` Ryujinx legacy transition, and Dec 2026 `0.10.11b` / `0.11.0` Cooker builds.
