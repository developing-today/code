# Linux Retro Handheld CFW Ecosystem (2026): MustardOS `2606.0 Andromeda`, KNULLI `Scarab`, ROCKNIX `20261202` & PortMaster `.squashfs` Packaging

- **Slug**: `linux-handheld-cfw-2026-muos-andromeda-knulli-scarab-rocknix-and-portmaster-packaging`
- **Lane**: `games-and-engines` (`lane1-b066`, single-file additive patch)
- **Status**: `r2` (complete)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related**:
  - [RomM 5.3–5.5.0 Self-Hosted Retro Library & Save Sync (Late 2026)](./romm-2026-self-hosted-retro-library-save-sync-oidc-and-zaparoo-integration.md)
  - [Zaparoo Core v2.25 Stateful NFC Tokens, ZapScript & Handhelds (2026)](./zaparoo-core-v225-stateful-nfc-tokens-zapscript-and-handhelds-2026.md)
  - [TIC-80 & Playdate Constrained Fantasy & Handheld Arcade Contracts (2026)](./tic-80-and-playdate-constrained-fantasy-and-handheld-arcade-contracts-2026.md)
  - [WASM-4 & Firefly Zero WebAssembly Fantasy Consoles (2026)](./wasm-4-and-firefly-zero-2025-2026-webassembly-fantasy-consoles-64kb-roms-wasmi-handhelds-and-built-in-rollback-netplay-2026.md)
  - [STATUS-lane1-b064](../STATUS-lane1-b064.md)

## Executive Summary

By late 2026, Linux custom firmware (CFW) for ARM retro handhelds has consolidated around three distinct distribution architectures—**MustardOS (muOS) `2606.0 Andromeda`**, **KNULLI `Scarab` (`20260511`)**, and **ROCKNIX `20261202`**—unified by a shared application/runtime layer (**PortMaster** `.squashfs` runtimes), self-hosted library clients (**RomM** `.muxapp` / PortMaster / Grout), and physical token launchers (**Zaparoo Core `v2.23+`**).

For the **ROC Arcade Catalog (`#28437`)**, **Launchpad**, `id`, and homelab arcade appliances, this ecosystem is a live production testbed for shipping native and WebAssembly/fantasy-console games onto constrained Linux hardware (512 MB–2 GB RAM, dual microSD storage, gamepad-only UI, intermittent Wi-Fi):

1. **Shared read-only `.squashfs` runtimes** (PortMaster's 51 `aarch64` runtimes totaling 1,971.8 MB, or 12 popular runtimes at 614.5 MB) decouple thin game payloads from heavy engine binaries—mirroring how ROC Arcade can ship tiny cartridges against a shared host runtime.
2. **Direct Libretro hosting without RetroArch UI bloat** (MustardOS `Pickles`) demonstrates clean scoped-settings inheritance (`Content > Directory > Core > Defaults`) and non-destructive `.ips`/`.bps`/`.ups` softpatching, while exposing the **RetroAchievements Hardcore verification** trade-off.
3. **Distribution & integrity divergence** across CFWs (ROCKNIX's monthly signed releases with `.sha256` sidecars and DDR3/DDR4 board splits vs. KNULLI's breaking SD1 partition-table migration and GitHub-only asset digests vs. MustardOS's `.muxapp` archive installer) highlights concrete packaging and update-safety invariants needed for Launchpad/Fleet.

## Architecture & Evolution of the 2026 Linux Handheld CFWs

### 1. MustardOS (muOS) `2606.0 Andromeda`

MustardOS (rebranded in docs from muOS) targets fast cold boot and minimal overhead on Allwinner H700 and peer handhelds, with `2606.0 Andromeda` as the current 2026 stable release (`2601.0 Jacaranda` and `2601.1 Funky Jacaranda` archived; `2612 Supernova` in development as of November 2026) ([MustardOS Current Releases](https://muos.dev/release/current), [Void Desk muOS Compatibility Matrix](https://github.com/SilverCrow2323/Void-Desk-Project/blob/main/docs/MUOS_FIRMWARE_COMPATIBILITY.md)):

- **Pickles (Direct Libretro Player)**: Introduced in `2606.0 Andromeda` as the default player alongside RetroArch and standalone emulators. Pickles loads Libretro cores directly and renders controls through MustardOS's active theme—supporting save states, SRAM, input mapping, macros, netplay, RetroAchievements, shaders/overlays, and non-destructive `.ips`/`.bps`/`.ups` softpatching (both `<name>.ips` auto-apply and `<name>.<ext>/` directory stacking) ([MustardOS Pickles & Wasabi](https://muos.dev/docs/infrastructure/players)).
- **Scoped settings without schema migrations**: Leaving a Pickles or Wasabi settings screen prompts for persistence scope (_This Content_, _This Core_, _This Directory_, _This Session Only_, or _Discard_). Precedence is `Content > Directory > Defaults`, and missing/invalid keys fall back to defaults so config files never require migration scripts.
- **Wasabi (`muxmedia`)**: Static FFmpeg media player with deterministic one-backend-per-extension routing (`SDL_mixer` for MIDI + soundfonts, `Game Music Emu` for console chiptunes, `libsidplayfp` for C64 SID, `vgmstream` for console audio streams, `FFmpeg` + `libopenmpt` for tracker modules and remaining formats).
- **`.muxapp` packaging & Web Services**: Third-party apps (such as `RomM.muOS.0.6.2.muxapp` and `MuOS-35XX-USBHID`) distribute as `.muxapp` archives copied into `SD1/ARCHIVE/` and installed via Archive Manager ([RomM muOS App Releases](https://github.com/rommapp/muos-app/releases), [GitHub `mustardos` Topic](https://github.com/topics/mustardos)). Built-in services include a **Web Dashboard + Web Dashboard API**, Local DNS Resolver, SSH, SFTP, Virtual Terminal, Syncthing, Kiosk mode, and a user-scriptable **Task Toolkit**.
- **First-class Fantasy Consoles**: Ships dedicated system categories for **LowRes NX, PICO-8, TIC-80, Vircon32, and WASM-4** out of the box ([MustardOS Current Releases](https://muos.dev/release/current)).

### 2. KNULLI `Scarab` (`20260511`)

KNULLI is a Batocera fork focused on handhelds lacking open-source kernels or U-Boot sources. In May 2026, development moved from `knulli-cfw/distribution` (ending at `Gladiator II`, `20250813`) to `knulli-cfw/knulli-linux` for **`KNULLI Scarab` (`20260511`, commit `c1c7de4`)** ([KNULLI Releases (`knulli-linux`)](https://github.com/knulli-cfw/knulli-linux/releases), [KNULLI Legacy Releases](https://github.com/knulli-cfw/distribution/releases)):

- **Hardware & Emulator Stack**: Supports revised Anbernic H700 models (`RG28XX`, `RG34XX`, `RG34XX-SP`, `RG35XX` Plus/H/SP/Pro, `RG40XX` H/V, `RGCubeXX`), Allwinner A133 (`TrimUI Smart Pro`, `TrimUI Brick/Hammer`, `Powkiddy V90S/V20`), Rockchip `RK3128` (split `.7z.001`/`.002` images), `RK3326` (`R36S`, `BATLEXP G350`, `GKD Pixel 2`, `MagicX Mini M`), plus `Miyoo Flip`, `Powkiddy X55`, `Retroid Pocket 5`, and `Flip 2`. Bundles **RetroArch `1.22.2`**, standalone **Yabasanshiro** (Sega Saturn), **BatteryPlus**, **Silky RGB**, exFAT default userdata, USB MTP access, and direct PortMaster installation from Device Settings ([KNULLI Wiki](https://knulli.org/)).
- **Automated Syncthing on Game Exit**: `Scarab` upgrades Syncthing integration to trigger syncs manually or **automatically on game exit** with on-screen transfer notifications—closing the loop between handheld sessions and homelab save stores.
- **Image footprint & breaking SD1 migration**: Compressed H700/A133 images run `1.83–1.86 GB` (`.img.gz`). `Scarab` altered the SD1 partition table and renamed system config paths, forcing a clean re-flash of SD1 while offering automatic legacy userdata migration on SD2.

### 3. ROCKNIX `20260601` -> `20261202`

After a 12-month gap following `20250517`, **ROCKNIX** shipped `20260601` (1,400+ changelog lines, ~66 devices, +35% stable hardware coverage) and transitioned to a **monthly automated release cadence** (`20260601` through **`20261202`**, commit `1f45841`, signed via GitHub verified signature) ([ROCKNIX Releases](https://github.com/ROCKNIX/distribution/releases), [Retro Handhelds ROCKNIX 20260601 Coverage](https://retrohandhelds.gg/rocknix-releases-first-new-stable-build-in-over-a-year/)):

- **Wide SoC Span (Budget ARM to Flagship Snapdragon)**: `20261202` publishes **68 release assets** covering Allwinner `H700` (explicitly split into **`DDR3`** and **`DDR4`** images starting `20260701`, ~`1.19 GB` `.img.gz`), Rockchip `RK3326` (`a`/`b`), `RK3399`, `RK3566` (`Generic`/`Specific` including dual-screen Anbernic RG DS/DS Plus), `RK3576` (Anbernic RG Vita Pro), `RK3588` (CM5/Gameforce Ace), Amlogic `S922X`, and Qualcomm Snapdragon `SDM845`, `SM4450`, `SM6115`, `SM6450`, `SM8250` (Retroid Pocket 5/Flip 2/Mini), `SM8550` (AYN Odin 2/Thor, AYANEO Pocket ACE/DMG/EVO/DS/S, Retroid Pocket 6), `SM8650` (AYANEO Pocket S2, KONKR Pocket FIT), and `SM8750` (AYN Odin 3, KONKR Pocket FIT Elite).
- **OTA `.tar` + `.sha256` Discipline & License Shift**: Every `.img.gz` and OTA `.tar` ships with a dedicated `.sha256` sidecar file (`ROCKNIX-H700.aarch64-20261201.tar.sha256`) and supports online or network-share reboot updates. Between `20250118` and `20250517+`, ROCKNIX relicensed its distribution software from **GPL-2.0** to **Apache-2.0** (branding remains CC BY-NC-SA 4.0; bundled third-party emulators retain individual non-commercial licenses).

### Side-by-Side Comparison

| Dimension                             | MustardOS `2606.0 Andromeda`                                     | KNULLI `Scarab` (`20260511`)                                                         | ROCKNIX `20261202`                                                    |
| ------------------------------------- | ---------------------------------------------------------------- | ------------------------------------------------------------------------------------ | --------------------------------------------------------------------- |
| **Base / Lineage**                    | Custom lightweight Linux                                         | Batocera fork (EmulationStation)                                                     | Mainline-oriented Linux (rebased Batocera ES)                         |
| **Release Cadence (2026)**            | Named milestones (`2601` -> `2606` -> `2612` WIP)                | Major named drops (`Gladiator II` -> `Scarab`)                                       | Monthly automated stable (`20260601`–`20261202`)                      |
| **Hardware Scope**                    | Budget ARM (H700 focus + peers)                                  | Closed-kernel/vendor-uboot handhelds (H700, A133, RK3326, RP5)                       | 17+ SoC families (H700 DDR3/DDR4 through Snapdragon SM8750)           |
| **Default Libretro Host**             | **Pickles** (direct Libretro, theme-native) + optional RetroArch | RetroArch `1.22.2`                                                                   | RetroArch + standalone (`Azahar`, `Cemu`, `Dolphin`, `RPCS3`, `Xemu`) |
| **Sync / Remote Services**            | Web Dashboard + API, Syncthing, SSH/SFTP, `.muxapp` RomM         | Syncthing auto-on-exit, Samba `\\KNULLI\share`, MTP, SSH                             | Cloud Sync, VPN, Samba, OTA `.tar` via update share                   |
| **Integrity Artifacts**               | Per-model images + `.muxapp` SHA-256 (third-party)               | GitHub asset SHA-256 only (no standalone `.sha256` sidecars)                         | Dedicated `.sha256` sidecars for every `.img.gz` & `.tar`             |
| **PortMaster `autoinstall` / `libs`** | `/ports/autoinstall` / `/MUOS/PortMaster/libs`                   | `/userdata/roms/ports/autoinstall` / `/userdata/system/.local/share/PortMaster/libs` | `/roms/ports/autoinstall` / `/roms/ports/PortMaster/libs/`            |

## PortMaster, Zaparoo & Cross-CFW Packaging Architecture

### 1. PortMaster `.squashfs` Shared Runtimes & Self-Contained Ports

**PortMaster** (~1,800 native Linux game ports across muOS, KNULLI, ROCKNIX, ArkOS, AmberELEC, and UnofficialOS) solves the dependency explosion problem on constrained flash storage with three clean primitives ([PortMaster Runtimes Wiki](https://portmaster.games/installation/runtimes/), [PortMaster FAQ](https://portmaster.games/faq/)):

- **Shared `.squashfs` runtime images**: Heavy engines are mounted read-only from each CFW's `libs` directory instead of duplicated per game. As of November 2026, `aarch64` offers **51 runtimes** (`All Runtimes.zip`, `1,971.8 MB`, updated `2026-11-24`; `Popular Runtimes.zip`, 12 runtimes, `614.5 MB`), including `Godot 4.7.1` (`23.6 MB`), `Godot 4.6.3` (`23.2 MB`), `GMToolkit` (`115.2 MB`), `Westonpack 0.2` (`52.8 MB`), `Mesapack 0.1` (`55.3 MB`), `DotNet 9.0.22` (`30.5 MB`), `Mono 6.12.0.122` (`249.9 MB`), `Pyxel 2.9.5` (`69.3 MB`), `Ren'Py 8.3.4` (`25.0 MB`), `Qt6/EGLFS 6.6.3` (`38.6 MB`), `PMJS v1` (`50.7 MB`), and `Solarus 1.6.5` (`1.8 MB`).
- **Thin game payloads + `gptokeyb` input shims**: Godot/engine games ship only a `.pck` data pack plus a `.sh` launcher that invokes the shared ARM runtime and maps handheld D-pad/face buttons via **`gptokeyb`** ([r/R36S PortMaster Godot Workflow](https://www.reddit.com/r/R36S/comments/1wvpo87/is_there_any_way_to_play_my_games_exported_to/)).
- **RTR vs. BYO-assets & per-port save redirection**: Legal compliance splits into **Ready to Run (RTR)** (open-source/freeware/permitted titles) and **BYO-assets** (port installs engine + folder structure; user supplies owned game files). Every port redirects saves/configs into its own directory so updating a port preserves saves and backing up a game is a single folder copy.
- **Offline `autoinstall` drop-in**: Air-gapped handhelds ingest `.zip` port or runtime bundles copied into the CFW-specific `autoinstall` directory on next PortMaster launch.

### 2. Zaparoo Core `v2.23.0`–`v2.24.0` + RomM Convergence (Nov 2026)

In **Zaparoo Core `v2.23.0`** (Nov 20, 2026, followed by `v2.23.1` on Nov 22 and `v2.24.0` on Nov 26), Zaparoo added experimental builds and install guides for **nine Linux/handheld systems**: **KNULLI, ROCKNIX, AmberELEC, ArkOS, muOS, Lakka, RetroPie, Recalbox, and Armada** ([Zaparoo Blog](https://zaparoo.org/blog/)). Crucially, `v2.23.0` also added direct server linking to **RomM**, Plex, and Jellyfin—enabling a physical NFC token to download a game on demand from a self-hosted RomM server and launch it immediately on the handheld.

### 3. Android Crossover (`Starboard` via `proot`)

PortMaster natively targets Linux handhelds, leaving Android devices (Retroid Pocket 6, AYN Odin 3) outside the catalog. In 2026, **Starboard** (by JeodC and team) bridged this by running an unrooted **Debian `proot` container** inside an Android APK with SDL1/SDL2, OpenGL/GLES, GameMaker, and Xash3D runtimes ([HeldGames Starboard Guide](https://heldgames.com/guides/starboard-portmaster-android)). **Verified caveat**: Starboard is **closed-source** (requiring trust in a binary container builder, unlike open-source PortMaster) and carries compatibility/storage overhead compared to native Linux CFWs—dual-booting ROCKNIX on Snapdragon handhelds (`SM8250`/`SM8550`/`SM8650`/`SM8750`) remains the cleaner path when native Linux execution is desired.

## Failure Modes, Benchmarks & Design Trade-Offs

1. **Silent Hardware Revisions & RAM Shrinkage**: Vendors ship identical model names with differing RAM chips or capacities—ROCKNIX had to split `H700` builds into **`DDR3`** vs. **`DDR4`** images, and late-2026 community reports flag budget handheld batches shipping with **512 MB** or **1 GB** RAM instead of 2 GB, breaking heavier PortMaster titles unless **ZRAM (`lz4`)** is enabled ([r/SBCGaming Late-2026 PortMaster RAM Thread](https://www.reddit.com/r/SBCGaming/comments/1wwkd3y/as_of_late_2026_best_smallpocketable_device_that/)).
2. **Breaking Partition & Path Migrations**: KNULLI's `Gladiator II` -> `Scarab` transition changed the SD1 partition table and renamed system config paths, forcing full SD1 re-flashes and making dual-SD isolation (`SD1 = immutable OS`, `SD2 = portable userdata/ROMs`) the only reliable rollback strategy ([Fun-Esports KNULLI Scarab Guide](https://fun-esports.com/en/blogs/consoles-portables-retro/installer-knulli-guide-complet)).
3. **RetroAchievements Hardcore Lockout on New Players**: MustardOS's Pickles player is cleaner and faster than RetroArch's XMB/Ozone UI, but because Pickles is not yet a verified RetroAchievements client, it is restricted to **softcore mode**—forcing Hardcore players to switch cores back to RetroArch ([r/SBCGaming Andromeda Release Discussion](https://www.reddit.com/r/SBCGaming/comments/1xfhcqy/mustardos_andromeda_released_bluetooth_network/)).
4. **Checksum & Supply-Chain Hygiene**: ROCKNIX ships verified commits plus `.sha256` sidecars per asset; KNULLI relies on GitHub's UI-level asset SHA-256 digests without downloadable `.sha256` files; and third-party Android/handheld APK mirrors are an active spoofing vector in 2026 ([HeldGames Starboard Guide](https://heldgames.com/guides/starboard-portmaster-android)).
5. **Dual-Player Backup Traps**: On MustardOS Andromeda, users mixing Pickles and RetroArch must explicitly select **both** ordinary Save Data and Pickles Data in `Configuration -> Backup` to avoid partial backups ([ArcadeSystems muOS Andromeda Setup Guide](https://arcadesystems.co.uk/blog/post/muos-anbernic-setup-games-saves)).

## Verified Facts vs. Community Reports vs. Speculation

- **Verified primary facts**: ROCKNIX `20261202` release date, 17+ SoC targets, H700 DDR3/DDR4 split, Apache-2.0 software license, and `.sha256` sidecar assets (`github.com/ROCKNIX/distribution/releases`); KNULLI `Scarab` (`20260511`) repo move to `knulli-cfw/knulli-linux`, RetroArch `1.22.2`, Syncthing auto-on-exit, SD1 partition-table break, and `1.83–1.86 GB` image sizes (`github.com/knulli-cfw/knulli-linux/releases`); MustardOS `2606.0 Andromeda` Pickles/Wasabi architecture, 5-scope settings precedence, softpatching, and first-class WASM-4/TIC-80/PICO-8 categories (`muos.dev`); PortMaster's 51 `aarch64` `.squashfs` runtimes (`1,971.8 MB`) and CFW path matrix (`portmaster.games`); Zaparoo Core `v2.23.0` adding 9 Linux/handheld builds and RomM linking (`zaparoo.org/blog/`).
- **Community-reported operational caveats**: 512 MB vs. 1 GB/2 GB hardware batch variance on budget handhelds and KNULLI ZRAM `lz4` mitigation (`r/SBCGaming`); Pickles RetroAchievements softcore-only limitation (`r/SBCGaming`); Starboard closed-source `proot` trade-offs and fake-mirror spoofing risk (`heldgames.com`).
- **Design inference / forward-looking**: Applicability of PortMaster `.squashfs` shared runtimes and MustardOS's 5-scope config fallback to ROC Arcade (`#28437`) and Launchpad packaging.

## Concrete Relevance to `developing-today/code` (ROC Arcade `#28437`, Launchpad, `id`, Fleet)

1. **ROC Arcade (`#28437`) Shared Runtime + Thin Cartridge Packaging**: Mirror PortMaster's `.squashfs` runtime + thin `.pck`/cartridge model—publish one shared `roc-arcade-host` runtime package for `aarch64` (targetable as a PortMaster runtime or `.muxapp` on MustardOS/KNULLI/ROCKNIX) so every ROC Arcade game ships as a tiny, offline-installable cartridge bundle with per-game save redirection and `gptokeyb`-compatible gamepad defaults.
2. **1 GB RAM / 512 MB Floor Budget for Handheld Targets**: Pin ROC Arcade handheld host memory budgets under **256 MB resident** so games run comfortably on 512 MB–1 GB Allwinner H700 / RK3326 devices without relying on ZRAM thrashing.
3. **Zero-Migration Scoped Config Inheritance (`Pickles` Pattern)**: Adopt MustardOS Pickles' strict `Content > Directory > Core/Runtime > Built-in Defaults` layering with silent fallback on missing/unknown keys for ROC Arcade host configs—eliminating brittle schema migrations across OS upgrades.
4. **Immutable OS / Portable Userdata Split & `.sha256` Sidecars (Fleet / Launchpad)**: Follow ROCKNIX's release hygiene (signed tags + `.sha256` sidecars for every image and OTA tarball) and dual-partition/dual-SD isolation so OS upgrades never clobber user saves or Launchpad identity keys.
5. **RomM + Zaparoo Core `v2.23+` Integration Hook**: Expose a RomM-compatible or Zaparoo ZapScript launch URI in `roc-arcade-host` so NFC tokens on MustardOS, KNULLI, and ROCKNIX handhelds can fetch and boot ROC Arcade cartridges directly from a homelab server.

## Primary Sources & Citations

1. [KNULLI Scarab (`20260511`) Releases — `knulli-cfw/knulli-linux`](https://github.com/knulli-cfw/knulli-linux/releases)
2. [KNULLI Legacy Releases (`Gladiator II` and earlier) — `knulli-cfw/distribution`](https://github.com/knulli-cfw/distribution/releases)
3. [KNULLI Official Wiki](https://knulli.org/)
4. [ROCKNIX Monthly Releases (`20260601`–`20261202`) — `ROCKNIX/distribution`](https://github.com/ROCKNIX/distribution/releases)
5. [ROCKNIX `20260601` Stable Release Coverage — Retro Handhelds (June 2, 2026)](https://retrohandhelds.gg/rocknix-releases-first-new-stable-build-in-over-a-year/)
6. [MustardOS Current Releases (`2606.0 Andromeda`) — `muos.dev`](https://muos.dev/release/current)
7. [MustardOS Pickles & Wasabi Architecture — `muos.dev` (Oct 24, 2026)](https://muos.dev/docs/infrastructure/players)
8. [PortMaster Runtimes Wiki (`aarch64`/`armhf`/`x86_64` `.squashfs` & CFW Paths)](https://portmaster.games/installation/runtimes/)
9. [PortMaster FAQ (RTR vs. BYO-Assets, Offline Autoinstall, Per-Port Saves)](https://portmaster.games/faq/)
10. [Zaparoo Blog — Core `v2.23.0` (9 Handheld CFW Builds + RomM Linking) & `v2.24.0` (Nov 2026)](https://zaparoo.org/blog/)
11. [RomM muOS / PortMaster Client Releases (`0.6.2`) — `rommapp/muos-app`](https://github.com/rommapp/muos-app/releases)
12. [Starboard Setup Guide: PortMaster on Android via `proot` — HeldGames (July 27, 2026)](https://heldgames.com/guides/starboard-portmaster-android)
13. [muOS Andromeda Setup & Backup Guide — ArcadeSystems (Dec 4, 2026)](https://arcadesystems.co.uk/blog/post/muos-anbernic-setup-games-saves)
14. [KNULLI Scarab Step-by-Step Installation & Security Notes — Fun-Esports (Aug 30, 2026)](https://fun-esports.com/en/blogs/consoles-portables-retro/installer-knulli-guide-complet)
