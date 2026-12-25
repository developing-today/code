# MustardOS (muOS) 2612 Supernova: Pickles Libretro Host, Offline RetroAchievements Cache & Semantic Performance Tiers

- **Research Lane:** Lane 1 — Games & Engines
- **Batch:** `lane1-b069` (`research-library-lane1-b069-v1`)
- **Verified Date:** 2026-12-24
- **Tracking Issues:** Refs #20785, Refs #28437
- **Primary Sources:**
  - [MustardOS 2612 Supernova Release Progress (In Progress)](https://muos.dev/release/progress/2612)
  - [MustardOS Pickles Menu (`muxretro`)](https://muos.dev/tour/modules/muxretro)
  - [MustardOS Wasabi Menu (`muxmedia`)](https://muos.dev/tour/modules/muxmedia)
  - [MustardOS/frontend GitHub Repository](https://github.com/MustardOS/frontend)

## Executive Summary

**MustardOS (muOS)**—whose current stable release is `2606.0 Andromeda` and whose next release **`2612 Supernova`** is actively in development—has evolved from a thin RetroArch launcher into a tightly integrated Linux handheld arcade OS built around its own bespoke Libretro core host (**Pickles / `muxretro`**) and native media player (**Wasabi / `muxmedia`**) ([2612 Supernova Progress](https://muos.dev/release/progress/2612), [MustardOS/frontend](https://github.com/MustardOS/frontend)).

For the **ROC Arcade Catalog (#28437)** and `doc/roc-arcade-program/`, `2612 Supernova` surfaces five concrete handheld-shell design patterns worth adopting directly:

1. **Bespoke Libretro Host (`muxretro` / Pickles) with Scoped Overrides:** Replaces RetroArch's sprawling UI as the default core player while preserving RetroArch as an opt-in fallback per core/folder/title, exposing a unified themeable menu with Timeline Saves, Network Play, Game Link (Cable mode), and five explicit save scopes (`This Content`, `This Core`, `This Directory`, `This Session Only`, `Discard`) ([Pickles Menu](https://muos.dev/tour/modules/muxretro)).
2. **Offline-Friendly RetroAchievements + CHD Identification:** Adds `libchdr` and CHD disc-image support for RetroAchievements (`cheevo`) game identification alongside a **180-day local lookup cache** so portable handheld sessions do not stall when offline ([2612 Supernova Progress](https://muos.dev/release/progress/2612)).
3. **Semantic Performance Tiers (`mucpu`) Replacing Raw CPU Governors:** Replaces raw Linux governor strings in the UI with seven device-calibrated levels (`Automatic`, `Powersave`, `Efficient`, `Balanced`, `Responsive`, `Turbo`, `Extreme`) computed from each handheld's supported frequency table, while accepting legacy governor names in core manifests ([2612 Supernova Progress](https://muos.dev/release/progress/2612)).
4. **Unified Asset & Splash Pipeline:** Adds WebP, QOI, and TGA overlay support across Pickles, Wasabi, the frontend, and external emulators, plus animated GIF/WebP/APNG and MP4 launch splashes (`1–10s`, `Until Finished`, `Until Button Press`, any-button skip) ([2612 Supernova Progress](https://muos.dev/release/progress/2612)).
5. **First-Class Dev & Sync Ergonomics (`muadb`, `mumtp`, `muweb`, `mutop`, Syncthing):** Ships a custom `muadb` daemon that automatically reopens USB connections after host disconnects, managed `mumtp` matching Secure File Transfer folders, Web Dashboard upload progress with dotfile/permission preservation, and `mutop` (`SUSHI`), a single-C-file zero-dependency terminal monitor ([2612 Supernova Progress](https://muos.dev/release/progress/2612), [MustardOS/frontend](https://github.com/MustardOS/frontend)).

## 1. Architecture: Pickles (`muxretro`) & Wasabi (`muxmedia`)

MustardOS structures its userland around small, single-purpose native binaries (`muxfrontend`, `muxretro`, `muxmedia`, `muxterm`, `muxcharge`, `muswitch`, `muvarctl`, `muweb`, `mutop`) rather than a single monolithic runtime ([MustardOS/frontend](https://github.com/MustardOS/frontend)):

- **Pickles (`muxretro`):** Hosts Libretro cores natively inside MustardOS's active theme. Exiting settings prompts the user to commit changes at an explicit scope (`This Content`, `This Core`, `This Directory`, `This Session Only`, or `Discard`), preventing accidental global config corruption. It also includes **Content Switch** to jump directly between recent Pickles games and Wasabi media without returning to Content Explorer (automatically hidden during Network Play or Game Link), plus two-instance Game Boy swapping (`MENU+A`) ([Pickles Menu](https://muos.dev/tour/modules/muxretro)).
- **Wasabi (`muxmedia`):** Shares the same theme, shader, vignette, colour filter, and overlay/cropping pipeline as Pickles while playing video, audio, chiptune, SID, game music, and live TV/radio ([Wasabi Menu](https://muos.dev/tour/modules/muxmedia)).
- **RetroArch Migration Bridge (`2612 Supernova`):** Because Pickles uses its own save-state format, `2612 Supernova` adds a dedicated `state` conversion tool to unpack and convert existing (including compressed) RetroArch save games and save states to Pickles format, and fixes missing core name/version metadata on imported states ([2612 Supernova Progress](https://muos.dev/release/progress/2612)).

## 2. Key `2612 Supernova` Subsystem Upgrades

| Subsystem                         | Verified `2612 Supernova` Change                                                                                                                                                                                                                                                                              | Release Status / Caveat                                                                 |
| :-------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | :-------------------------------------------------------------------------------------- |
| **RetroAchievements & CHD**       | Integrates `libchdr` for CHD disc-image `cheevo` identification and caches game lookups locally for up to **180 days** for offline handheld play ([2612 Progress](https://muos.dev/release/progress/2612)).                                                                                                   | In progress (unreleased preview; do not target as stable packaging baseline yet).       |
| **Power & Performance (`mucpu`)** | 7 semantic Performance levels (`Automatic` through `Extreme`) mapped per device; sleep-on-charge lowers device freqs and quiesces media, hotkeys, and audio services; Blank screensaver turns backlight off ([2612 Progress](https://muos.dev/release/progress/2612)).                                        | Core manifest legacy governor names remain accepted for backward compatibility.         |
| **Input & Hotkeys**               | Direct hotkeys in Pickles and Wasabi work without holding `MENU`; analog stick directions bindable as hotkey buttons; fixes external controllers hijacking primary input or triggering device hotkeys ([2612 Progress](https://muos.dev/release/progress/2612)).                                              | Note hardware/firmware profile matrix sensitivity across devices (e.g., H700 variants). |
| **Overlays & Launch Splashes**    | WebP, QOI, and TGA overlays supported across Pickles, Wasabi, frontend, and external emulators; global & per-catalogue default overlays/splashes via Web Dashboard; animated GIF/WebP/APNG/MP4 splashes ([2612 Progress](https://muos.dev/release/progress/2612)).                                            | Launch splash enabled by default with debug logging when disabled/missing.              |
| **USB, Storage & Wireless**       | Custom `muadb` (auto-reopens USB on disconnect, loads MustardOS profile) and `mumtp`; TrimUI builtin eMMC secondary-storage danger setting (gated by explicit warning prompt); BT power-on/HCI retries (`7s` timeout) & Realtek Wi-Fi power tuning ([2612 Progress](https://muos.dev/release/progress/2612)). | TrimUI eMMC module is explicitly flagged as a danger setting.                           |

## 3. Fantasy Consoles & ROC Arcade Handheld Deployment Relevance

MustardOS natively categorizes **LowRes NX, PICO-8, TIC-80, Vircon32, and WASM-4** under its first-class **Fantasy Console** system list alongside **PortMaster** and **Syncthing** ([2612 Supernova Progress](https://muos.dev/release/progress/2612)). That makes MustardOS both an architectural reference and a direct physical target for **ROC Arcade (#28437)**:

1. **Adopt Explicit 5-Scope Config Commits in ROC Arcade's Shell:** Pickles's `This Content / This Core / This Directory / This Session Only / Discard` commit dialog prevents handheld players from accidentally breaking global input/video defaults while tuning a single arcade title.
2. **Adopt Semantic Performance Profiles Instead of Raw OS Knobs:** Exposing semantic tiers (`Powersave` -> `Balanced` -> `Turbo`) mapped to device capabilities keeps ROC Arcade cartridge manifests portable across Linux handhelds, Android phones, and desktop cabinets.
3. **Cache Achievement / Catalog Metadata Offline (180-Day TTL) & Support QOI Overlays:** Supporting **QOI** (fast, tiny lossless decoding) alongside WebP for bezel/CRT overlays and caching content-ID lookups locally keeps ROC Arcade's handheld shell instantaneous offline.
4. **Target `2606.0 Andromeda` Stable Today, Track `2612 Supernova` for `muadb` & Pickles:** Keep any PortMaster/WASM-4 packaging tests pinned to `2606.0 Andromeda` until `2612 Supernova` cuts a stable release, while leveraging `muadb` for automated hardware-in-the-loop handheld deployment once `2612` ships.

## Related Catalog Entries

- [Linux Handheld CFW 2026: muOS Andromeda, Knulli Scarab, ROCKNIX & PortMaster Packaging](./linux-handheld-cfw-2026-muos-andromeda-knulli-scarab-rocknix-and-portmaster-packaging.md)
- [WASM-4 & Firefly Zero 2025–2026 WebAssembly Fantasy Consoles](./wasm-4-and-firefly-zero-2025-2026-webassembly-fantasy-consoles-64kb-roms-wasmi-handhelds-and-built-in-rollback-netplay-2026.md)
- [TIC-80 & Playdate Constrained Fantasy and Handheld Arcade Contracts 2026](./tic-80-and-playdate-constrained-fantasy-and-handheld-arcade-contracts-2026.md)
- [Zaparoo Core v2.2.5 Stateful NFC Tokens, ZapScript & Handhelds 2026](./zaparoo-core-v225-stateful-nfc-tokens-zapscript-and-handhelds-2026.md)
- [ares v148 SDL3, CHD & Accuracy-First Preservation Lessons for ROC Arcade](./starter-ares-v148-sdl3-chd-and-accuracy-first-preservation-lessons-for-roc-arcade-2026.md)
