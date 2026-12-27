# melonDS `1.0`–`1.1`, `melonDS DS` Libretro, and `melonDS-android` `2.0` (2025–2026): Multi-Instance Core, OpenGL Compute Renderer, DSi DSP HLE, and Dual-Screen Lessons for `ROC Arcade`

- **Category:** Games & Engines (`Research Library Lane 1`)
- **Status:** Deep-dive reference (verified December 2026)
- **Tracking:** `Refs #20785`, `Refs #28437` (`ROC Arcade Catalog`)
- **Target Systems:** `ROC Arcade` (`doc/roc-arcade-program/` multi-instance host, audio resampling, dual-screen/handheld layouts, and Android packaging)
- **Related Catalog Entries:**
  - [Azahar `2127`–`2128-alpha` (3DS Emulation): Bit-Perfect DSP HLE, ADPF Android Shader Stutter, and `ROC Arcade`](./azahar-2127-to-2128-alpha-3ds-emulation-bit-perfect-dsp-hle-adpf-android-shader-stutter-and-roc-arcade-2026.md)
  - [mGBA `0.10.5`–`0.11` (2025–2026): GBA/GB Accuracy, Savestate-in-PNG, Lua Scripting, GDB Stub, and Bus-Factor Lessons](./mgba-0105-to-011-2025-2026-gba-gb-accuracy-savestate-in-png-lua-scripting-gdb-stub-and-bus-factor-lessons-2026.md)
  - [libretro and RetroArch Core ABI (2025–2026): `retro_serialize` Quirks, Run-Ahead Latency, and Arcade Frontend Patterns](./libretro-and-retroarch-core-abi-2025-2026-retro-serialize-serialization-quirks-run-ahead-latency-and-arcade-frontend-patterns-2026.md)
  - [RetroAchievements and `rcheevos` (2025–2026): Declarative Memory Triggers, Array VM, Hardcore Mode, and Custom Hosts](./retroachievements-and-rcheevos-2025-2026-declarative-memory-triggers-array-vm-hardcore-mode-and-custom-hosts-2026.md)
  - [ES-DE `3.3`–`3.5.0` Multi-System Frontend: `gamelist.xml`, Dual-Screen Companion, and Android Licensing for `ROC Arcade`](./es-de-33-to-350-multi-system-frontend-gamelist-xml-dual-screen-companion-and-android-licensing-for-roc-arcade-2026.md)
  - [GGRS and Wasm Deterministic Rollback Netcode (2025–2026): Safe Rust GGPO, Checksums, and Byte-Diff Desync Debugging](./ggrs-and-wasm-deterministic-rollback-netcode-2025-2026-safe-rust-ggpo-state-checksums-and-byte-diff-desync-debugging-2026.md)

## 1. Executive Summary

Between November 2024 and December 2026, **melonDS** (`1.0` on July 8, 2025; `1.1` on November 18, 2025, GPLv3) cemented its position as the reference open-source Nintendo DS and DSi emulator across desktop, Linux CFW handhelds (KNULLI, muOS), RetroArch (`melonDS DS`), and Android (`melonDS-android 2.0`, especially after closed-source DraStic was removed from Google Play in February 2025) ([melonDS Releases](https://github.com/melonDS-emu/melonDS/releases); [melonDS Android Guide, Dec 2026](https://kasoukuukan.com/en/2026/09/23/nintendo-ds-emulator-android-guide-2026-en/); [HeldGames Guide, Mar 2026](https://heldgames.com/guides/melonds-setup-guide)).

For **`ROC Arcade` (`#28437`)**, melonDS's `1.0`–`1.1` architecture and its two downstream ecosystems (`JesseTG/melonds-ds` and `rafaelvcaetano/melonDS-android`) provide five concrete host-engineering lessons:

1. **Multi-instance single-process core design (`1.0`):** Eliminating global mutable emulator singletons let melonDS run multiple independent DS instances inside a single OS process—removing brittle IPC for local multiplayer and laying the foundation for rollback/netplay ([melonDS 1.0 RC](https://melonds.kuribo64.net/comments.php?id=216)). `ROC Arcade` cartridges must enforce zero-global-state instance handles from day one.
2. **Compute-shader hardware rasterization (`1.0`):** Rather than choosing between accurate 1x CPU software rendering and glitch-prone traditional OpenGL rasterization, melonDS introduced an **OpenGL compute shader renderer** that reproduces DS GPU rasterization rules on the GPU while supporting high-resolution upscaling—though platform shader limits exclude Apple and currently Android ([melonDS 1.0 RC](https://melonds.kuribo64.net/comments.php?id=216); [melonDS DS Releases](https://github.com/JesseTG/melonds-ds/releases)).
3. **Pragmatic HLE-with-LLE-fallback + `blip-buf` 48 kHz audio (`1.1`):** Implementing HLE for the 3 primary DSi DSP microcode classes rescued DSi titles from single-digit framerates while automatically falling back to LLE for unrecognized/homebrew ucodes, and Nadia's **`blip-buf` resampler** normalized awkward 32 kHz / 47 kHz hardware rates to a clean **48 kHz** frontend output ([melonDS 1.1](https://melonds.kuribo64.net/comments.php?id=240)).
4. **Static upstream linking over diverging forks (`melonDS DS`):** `JesseTG/melonds-ds` links standalone `melonDS` as a static dependency instead of maintaining a hard-to-rebase libretro fork, enabling rapid upstream tracking alongside Tracy-instrumented `RelWithDebInfo` builds and graceful software fallback ([JesseTG/melonds-ds](https://github.com/JesseTG/melonds-ds)).
5. **Dual-screen, foldable, and Play Store distribution realities (`melonDS-android 2.0`):** Dual-screen/foldable support (AYANEO/AYN) and hot-swappable layouts (up to 8 layouts + sideways rotation in `melonDS DS`) show how modern handheld frontends handle multi-viewport games, while melonDS's GitHub-only sideloaded APK (~21 MB) highlights Play Store look-alike impersonation risks ([melonDS-android Releases](https://github.com/rafaelvcaetano/melonDS-android/releases)).

## 2. Core Architecture & Evolution (`1.0` -> `1.1`, 2024–2026)

### 2.1 Multi-Instance Single-Process Refactor & LAN Timing Boundary

In `0.9.5`, local multiplayer required running separate melonDS OS processes coordinated over IPC. The **`1.0`** core refactor encapsulated per-console state so multiple DS/DSi instances execute within a single process—reducing local multiplayer latency and complexity while setting up future internet netplay ([melonDS 1.0 RC](https://melonds.kuribo64.net/comments.php?id=216)).

`1.0` also merged **LAN multiplayer**, enabling multi-device local DS wireless play over a local network. However, Arisotura documented a strict protocol boundary: because the Nintendo DS local wireless protocol has tight sub-millisecond timing tolerances, LAN multiplayer requires wired **Ethernet** and explicitly fails over Wi-Fi, VPNs, or internet tunnels ([melonDS 1.0 RC](https://melonds.kuribo64.net/comments.php?id=216)). This underscores why `ROC Arcade` must rely on deterministic rollback netcode (GGRS) rather than emulating lockstep/tight-timing hardware link protocols over WAN.

### 2.2 Three-Tier Renderer Architecture

melonDS now maintains three distinct 3D rendering backends, each illustrating a classic accuracy-vs-portability trade-off:

| Renderer                      | Accuracy                                                                   | Upscaling                             | Platform Availability (Dec 2026)                                    | Key Trade-Off                                                                                     |
| :---------------------------- | :------------------------------------------------------------------------- | :------------------------------------ | :------------------------------------------------------------------ | :------------------------------------------------------------------------------------------------ |
| **Software (CPU)**            | **Highest** (32-bit division fix in `1.1`, pixel-accurate DS edge cases)   | 1x native only                        | Universal (all desktop, Android, iOS, handhelds)                    | Zero GPU driver bugs; safe automatic fallback in `melonDS DS` when OpenGL context fails.          |
| **Classic OpenGL / GLES 3.2** | Medium (prone to polygon-splitting and depth glitches on edge-case titles) | Up to 8x (2x–4x practical on Android) | Desktop + Android (`melonDS-android` v1.10+ requires OpenGL ES 3.2) | Fast upscaling on mobile, but breaks per-game accuracy on tricky DS 3D effects.                   |
| **OpenGL Compute Shader**     | **High** (reproduces DS rasterization algorithms in GPU compute shaders)   | Yes                                   | Windows & Linux (`melonDS 1.0+` & `melonDS DS`)                     | Best accuracy + upscaling, but **unsupported on Android and Apple** due to OpenGL compute limits. |

### 2.3 DSi DSP HLE, `blip-buf` 48 kHz Audio, and On-Demand Mic (`1.1`)

Released **November 18, 2025** ([melonDS 1.1](https://melonds.kuribo64.net/comments.php?id=240); [GitHub Releases](https://github.com/melonDS-emu/melonDS/releases)), `1.1` targeted three longstanding user-facing pain points:

- **DSi DSP HLE with automatic LLE fallback:** DSi titles invoking the system DSP (e.g., camera shutter audio or image downscaling) previously dropped to single-digit framerates under LLE. `1.1` implements HLE for the 3 primary commercial DSP microcode classes (enabled by default) and seamlessly falls back to LLE for unrecognized or homebrew microcodes.
- **`blip-buf` 48 kHz audio resampling:** Hardware DS (32 kHz) and DSi (47 kHz) audio rates previously suffered from artifacts under naive resampling. Replacing it with a **`blip-buf`** resampler eliminated aliasing artifacts and standardized core audio output to **48 kHz** for all frontends.
- **On-demand microphone capture:** Instead of holding the host microphone stream open continuously (which degraded Bluetooth A2DP headphones into hands-free HFP mode), `1.1` opens host mic capture only when the emulated DS/DSi actively requests mic input.
- **Cheat database import & `.mch` format:** Direct `usrcheat.dat` (R4 database) import with descriptions and radio-button exclusive categories (backwards-compatible parser; new `.mch` files are not readable by pre-`1.1` builds).

## 3. Downstream Ecosystem: `melonDS DS` (Libretro) & `melonDS-android` `2.0`

- **`melonDS DS` (`JesseTG/melonds-ds`):** Replaces the outdated legacy `libretro/melonDS` fork by **statically linking upstream standalone `melonDS`** ([GitHub](https://github.com/JesseTG/melonds-ds)). Key host/UX innovations include:
  - Auto DS/DSi Console Mode + region-matched DSi NAND auto-selection.
  - Up to **8 hot-swappable screen layouts** (including sideways rotations for games like _Brain Age_, hybrid 3:1 ratios, and right-handed variants) plus an `L2` "Speedup Pointer" multiplier for fast stylus flicks on analog sticks.
  - **Homebrew DLDI 4 GB virtual SD card** (`dldi_sd_card.bin`) for homebrew saves (note: savestates remain unsupported for homebrew titles).
  - Full Wi-Fi emulation (defaulting to Kaeru WFC), libretro microphone & battery/power state APIs, Slot-2 peripherals (Rumble Pak with strong/weak motor scaling, Memory Expansion Pak, Solar Sensor, Motion Pak), and official **Tracy-instrumented `RelWithDebInfo` CI builds** ([Releases](https://github.com/JesseTG/melonds-ds/releases)).
- **`melonDS-android` `2.0` (`rafaelvcaetano/melonDS-android`):** After DraStic's February 2025 Play Store removal, `melonDS-android` upgraded its core to `melonDS 1.1`, adding **native dual-screen and foldable hardware support** (tested with AYANEO and AYN dual-screen handhelds), RetroAchievements integration, Rumble Pak, direct DSiWare launch, OpenGL ES 3.2 upscaling, and reduced audio latency ([Releases](https://github.com/rafaelvcaetano/melonDS-android/releases)). It is distributed exclusively via GitHub Releases (~21 MB APK, not on Google Play as of Dec 2026) and requires 64-bit Android for its JIT recompiler.

## 4. Failure Modes, Licensing & Portability Caveats

1. **Fragile savestate compatibility:** While raw battery saves (`.sav`) are portable across standalone `melonDS`, `melonDS DS`, and real DS flashcarts, **savestates are strictly tied to the exact emulator/core version** and are not portable between standalone and RetroArch ([HeldGames Guide](https://heldgames.com/guides/melonds-setup-guide)).
2. **GPLv3 / GPLv2 copyleft boundary:** Upstream `melonDS` is **GPLv3** (while legacy `libretro/melonDS` packages are tagged `GPL-2.0-only` on Arch Linux — [Arch Package](https://archlinux.org/packages/extra/x86_64/libretro-melonds/)). `ROC Arcade` hosts must treat `melonDS` strictly as an architectural reference or external standalone process—never statically linking GPL code into MIT/Apache-licensed `developing-today/code` binaries.
3. **OpenGL compute shader dead end on Apple/Android:** Relying on OpenGL compute shaders locks out macOS/iOS and mobile GPUs; for `ROC Arcade`, any GPU-accelerated software-accurate rasterizer or CRT shader pipeline must target **WebGPU / `wgpu` or SDL3 GPU (Vulkan/Metal/D3D12)** instead of OpenGL compute.
4. **Release-pipeline packaging hazard:** Even mature projects hit CI packaging regressions—`melonDS 1.1` required an immediate post-release rebuild notice after initial release binaries shipped with the JIT option greyed out on non-x64-Mac targets ([melonDS 1.1](https://melonds.kuribo64.net/comments.php?id=240)).

## 5. Concrete Relevance to `ROC Arcade` (`#28437`)

- **Zero-global-state cartridge instances:** Mirror `melonDS 1.0`'s single-process multi-instance refactor in `ROC Arcade`'s host ABI so split-screen, attract-mode previews, and headless test runners can instantiate multiple cartridges in one process without IPC.
- **Standardize host audio on 48 kHz + `blip-buf` band-limited synthesis:** Follow `melonDS 1.1`'s migration away from quirky chip sample rates by band-limiting chiptune/PCM output to a uniform **48 kHz** host mixer contract, and only open optional host input streams (mic/camera) on demand to avoid breaking Bluetooth A2DP audio on Android/desktop.
- **Adopt `melonDS DS`'s upstream-linkage & fallback discipline:** Keep `ROC Arcade` frontend shells (desktop, Android, Web) as thin wrappers over a single shared Rust/Zig core library with automatic software-renderer fallback and Tracy-instrumented `RelWithDebInfo` CI builds.
- **Design for dual-screen / foldable & rotatable arcade layouts:** Incorporate `melonDS DS`'s hot-swappable layout presets (horizontal, vertical/TATE, hybrid) and `melonDS-android 2.0`'s foldable/dual-screen APIs into `ROC Arcade`'s viewport spec for vertical shmups and handhelds.

## 6. Primary Sources

- [GitHub — `melonDS-emu/melonDS` Releases (`1.0` Jul 8, 2025; `1.1` Nov 18, 2025)](https://github.com/melonDS-emu/melonDS/releases)
- [melonDS / Kuribo64 — melonDS `1.1` Is Out! (Nov 18, 2025)](https://melonds.kuribo64.net/comments.php?id=240)
- [melonDS / Kuribo64 — melonDS `1.0 RC` Release Notes (Core Refactor, LAN, OpenGL Compute Renderer, Multi-Window)](https://melonds.kuribo64.net/comments.php?id=216)
- [GitHub — `JesseTG/melonds-ds` (Libretro Core Remake & Static Upstream Parity)](https://github.com/JesseTG/melonds-ds)
- [GitHub — `JesseTG/melonds-ds` Releases (Compute Renderer Limits, Tracy Builds, Layout & Input Refactors)](https://github.com/JesseTG/melonds-ds/releases)
- [GitHub — `rafaelvcaetano/melonDS-android` Releases (`2.0.0` melonDS `1.1` Core, Dual-Screen/Foldable Support)](https://github.com/rafaelvcaetano/melonDS-android/releases)
- [Kasoukuukan — Best DS Emulator for Android in 2026: melonDS Setup Guide (Updated Dec 10, 2026)](https://kasoukuukan.com/en/2026/09/23/nintendo-ds-emulator-android-guide-2026-en/)
- [HeldGames — melonDS Setup Guide: Settings, Layouts, and Save Portability (Mar 30, 2026)](https://heldgames.com/guides/melonds-setup-guide)
- [Arch Linux — `libretro-melonds` Package Metadata](https://archlinux.org/packages/extra/x86_64/libretro-melonds/)
