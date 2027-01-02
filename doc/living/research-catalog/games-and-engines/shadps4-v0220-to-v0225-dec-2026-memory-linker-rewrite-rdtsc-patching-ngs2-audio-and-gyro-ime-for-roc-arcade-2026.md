# `shadPS4 v0.22.0` ("My Name Is Bread") to `v0.22.5` ("Metr1kZone", Dec 2026): Memory/Linker Rewrites, `RDTSC` Patching, NGS2 Audio & Gyro IME

- **Catalog Lane:** Games & Engines (`lane1-b243`)
- **Status:** Living research reference (late-December 2026 release refresh following `v0.8`–`v0.21`)
- **Tracking:** `Refs #20785`, `Refs #28437` (ROC Arcade Catalog)
- **Scope:** Late-December 2026 architectural audit of [shadps4-emu/shadPS4](https://github.com/shadps4-emu/shadPS4) **`v0.22.0`** (*My Name Is Bread*, Dec 23, 2026) and **`v0.22.5`** (*Metr1kZone*, Dec 30, 2026) ([GitHub Releases](https://github.com/shadps4-emu/shadPS4/releases), [v0.22.5 Release Mirror](https://newreleases.io/project/github/shadps4-emu/shadPS4/release/v.0.22.5)), extracting memory-isolation, dynamic-module unloading, deterministic timing, audio-graph, save-atomicity, and cabinet/handheld IME lessons for the **ROC Arcade** host runtime and `developing-today/code`.

## Executive Summary

Between December 23 and December 30, 2026, `shadPS4` shipped its deepest core-runtime overhaul since its split from the launcher UI, followed one week later by a targeted stabilization release:

1. **Full Memory-Manager & Dynamic-Linker/HLE Rewrites (`v0.22.0`, Dec 23, 2026):** `shadPS4 v0.22.0` rewrote both its virtual memory manager and its dynamic linker / HLE library loader, adding proper stub-module tracking, real module unloading, non-blocking game initialization off the main thread, and crash fixes when titles restart into an update executable ([shadPS4 Releases](https://github.com/shadps4-emu/shadPS4/releases), [v0.22.0 Release Notes](https://github.com/shadps4-emu/shadPS4/releases/tag/v.0.22.0)). It also bumped reported system software to **`14.05`**, aligned `pthread` struct layouts with the console, forced UTF-8 code pages on Windows, and added **`cpu_patches` guest TSC scaling + inline `RDTSC` patching** for host-independent timing.
2. **NGS2 Audio Graph, FFmpeg AJM Decoding & Save-Data Crash Resilience:** `v0.22.0` implemented **NGS2** sampler, submixer, and mastering voices with **ATRAC9/VAG** decoding, expanded `ajm` with FFmpeg decoding (**AC3, MP2, Vorbis, FLAC, Opus, AAC**), added `libSceAudiodec` (MP3/AAC), and hardened `save_data` so save metadata survives unclean exits with backups stored **outside** the mounted save directory ([v0.22.0 Release Notes](https://github.com/shadps4-emu/shadPS4/releases/tag/v.0.22.0)).
3. **Rapid Regression Triage & Gyro/Mouse IME (`v0.22.5`, Dec 30, 2026):** Seven days later, `v0.22.5` (*Metr1kZone*) patched the major regressions introduced by the `v0.22.0` rewrites—fixing an NGS2 audio crash, rejecting out-of-range AJM batch/instance IDs (e.g., `CUSA02764`), fixing an audio-context destruction hang, restoring `np_score` module naming for online leaderboards and *Bloodborne* online features, correcting swapped large/small rumble motors, raising the shader recompiler sampler limit from **16 to 32**, and adding **gyro and mouse aiming with word predictions** to the overhauled 35-layout / 31-language on-screen keyboard ([v0.22.5 Release Notes](https://newreleases.io/project/github/shadps4-emu/shadPS4/release/v.0.22.5)).

## Release Delta Matrix (`v0.22.0` vs. `v0.22.5`)

| Subsystem | `v0.22.0` (*My Name Is Bread*, Dec 23, 2026) | `v0.22.5` (*Metr1kZone*, Dec 30, 2026) | Architectural Lesson for ROC Arcade |
| :--- | :--- | :--- | :--- |
| **Core, Memory & Linker** | Rewrote memory manager & dynamic linker / HLE system; proper module unloading & stub tracking; non-blocking init; update-executable restart fix; UTF-8 Windows code pages; `pthread` layout parity; guest TSC scaling + inline `RDTSC` patching | Stabilized post-rewrite lifecycle & dynamic USB storage directory mounting (`usbstorage`) | Cartridge/plugin hosts that hot-reload or chain-load modules must treat **unloading + stub-table tracking** as first-class invariants, and never expose raw host `RDTSC` to deterministic guests |
| **Audio (`ngs2`, `ajm`, `audiodec`)** | NGS2 sampler, submixer, and mastering voices + ATRAC9/VAG; AJM FFmpeg decode (AC3, MP2, Vorbis, FLAC, Opus, AAC); `libSceAudiodec` (MP3/AAC); controller speaker mastering | Fixed NGS2 crash introduced in `0.22.0`; rejected out-of-range AJM batch/instance IDs (`CUSA02764`); fixed hang on audio-context teardown | Explicit voice-graph bounds checks (batch/instance IDs) and deterministic teardown barriers prevent hard hangs during cartridge switch or reset |
| **Video Core & Shader Recompiler** | Hardware-accurate load/store swizzles; texture GC download race fix; single wait for pending image downloads; `CLEAR_STATE` defaults; `UbnormNz`/`Ubnorm` formats; per-game `submit_draw_interval`; `V_MOVREL` lowering; shared-memory rework; *Dreams* `append`/`mbcnt` patterns | Raised shader recompiler sampler limit **16 → 32**; cleared unused bits in shared-memory flags | Separate host frame pacing (`submit_draw_interval`, default vblank) from guest draw bursts, and sanitize unused flag bits before shader-key hashing |
| **Input, UI & Saves** | Overhauled IME on-screen keyboard (**35 layouts, 31 languages** incl. CJK); redesigned trophy/toast notifications with custom assets/sounds; `save_data` crash-safe backups outside mounted save dir | Added **gyro & mouse aiming** + word predictions to OSK (R3 recenter, D-pad fallback); fixed IME Done/Close reopen bug; fixed swapped large/small rumble motors | Store atomic save backups outside the guest-mounted save tree so a crashed cartridge cannot corrupt its own recovery snapshot; support gyro/D-pad OSK on handheld/cabinet builds |
| **Network & Entitlements** | `libSceNpEntitlementAccess`, WebApi2 push events, per-game HTTP host overrides, matchmaking/P2P broadcast fixes | Fixed `np_score` module name (restoring online leaderboards & *Bloodborne* online features) and `np_entitlement` add-on listing/keys | Automated smoke tests for module-name tables catch silent symbol-resolution regressions after HLE linker rewrites |

## Deep Technical Audit

### 1. Memory Manager, Dynamic Linker & Inline `RDTSC` Patching

Because `shadPS4` executes PS4 x86-64 binaries directly on x86-64 hosts (and via Rosetta 2 on Apple Silicon) rather than through a full CPU interpreter, three failure modes dominate compatibility:

- **Address-Space & Module Unloading Hygiene:** Games that reload dynamic modules or chain-boot into a patched/update executable crash if stub tables leak stale function pointers or if POSIX/Windows memory-region splits lose page protections. Rewriting the memory manager and HLE linker together in `v0.22.0`—and moving game initialization off the main UI thread—eliminated blocking startup freezes and update-executable crashes ([shadPS4 Releases](https://github.com/shadps4-emu/shadPS4/releases)).
- **Deterministic Clock Virtualization (`RDTSC`):** Direct-execution guests that execute inline `RDTSC` instructions read raw host CPU cycle counters, breaking physics, audio sync, and frame pacing across differing host frequencies. `v0.22.0`'s `cpu_patches` pass patches inline `RDTSC` instructions and scales the guest Time Stamp Counter to console cadence—a textbook pattern for any native or JIT-accelerated runtime enforcing fixed-cadence determinism.
- **Why `v0.22.5` Followed in 7 Days:** Shipping a simultaneous memory-manager, linker, and audio-graph rewrite predictably surfaced boundary regressions (NGS2 crashes, an `np_score` module-name mismatch breaking leaderboards, and swapped rumble actuators). `shadPS4`'s rapid `v0.22.5` point release shows the value of separating structural rewrites from targeted regression patches backed by a public game-compatibility tracker ([shadps4-game-compatibility](https://github.com/shadps4-compatibility/shadps4-game-compatibility)).

### 2. Cross-Platform, Wasm & Android Implications

- **Desktop Multi-OS Footprint:** Official `v0.22.5` SDL builds target **Windows x64, Linux, and macOS** (with FreeBSD source support and a separate QtLauncher option) ([shadPS4 Releases](https://github.com/shadps4-emu/shadPS4/releases), [SourceForge Mirror](https://sourceforge.net/projects/shadps4.mirror/files/)).
- **Wasm & Android Boundary:** `shadPS4` is not viable on WebAssembly or Android ARM64 without heavy x86-64 binary translation and desktop-class Vulkan extensions (32+ samplers, GCN compute/shared-memory semantics). However, its **subsystem contracts**—externalized atomic save backups, per-game `submit_draw_interval` throttling, and multi-language gyro/D-pad OSK—translate directly to cross-platform Rust/Wasm/Android arcade hosts.

### 3. Verified Facts vs. Speculation

- **Verified Facts:** Release tags, codenames, dates (`v0.22.0` Dec 23, 2026; `v0.22.5` Dec 30, 2026), subsystem rewrites, `14.05` reported firmware, 35-layout/31-language OSK, sampler limit increase (16→32), AJM/NGS2 codec lists, `RDTSC` patching, and `v0.22.5` bug fixes are directly verified from `shadps4-emu/shadPS4` GitHub releases and release mirrors.
- **Open / Unverified:** End-to-end game compatibility percentage gains specifically attributable to `v0.22.5` (versus `v0.21.0`) and performance delta numbers from the new memory manager are not published as standardized benchmarks in the release notes.

## Concrete Relevance to ROC Arcade (`#28437`) & `developing-today/code`

1. **Out-of-Band Atomic Save Backups:** Adopt `shadPS4 v0.22.0`'s `save_data` invariant in the ROC Arcade host: keep rolling recovery backups **outside** the cartridge-mounted save directory so an unclean exit or guest write error cannot corrupt both live state and backup state.
2. **No Raw Host Timers in Cartridges:** Enforce ROC Arcade's virtual monotonic clock boundary (analogous to `shadPS4`'s inline `RDTSC` patching) so replays, leaderboards, and rollback netplay never depend on host CPU frequency.
3. **Cabinet / Handheld On-Screen Keyboard (OSK):** For high-score entry and search on gamepad-only ROC Arcade cabinets or handhelds, borrow `v0.22.5`'s dual-mode IME UX (D-pad grid navigation with optional gyro/mouse pointer + R3 recenter, and explicit Close-button debounce so dismissing the OSK cannot immediately re-trigger it).

## Related Catalog Entries

- [`shadPS4 v0.8`–`v0.21` PS4 Direct-Exec & Vulkan Architecture](./shadps4-v08-to-v021-2025-2026-ps4-x86-direct-exec-gcn-vulkan-scenet-p2p-and-rosetta2-2026.md)
- [`shadPS4` Core/Launcher Split, `.zar` Archives & Shader Recompiler Lessons](./shadps4-core-launcher-split-zar-archives-and-shader-recompiler-lessons-for-roc-arcade-2026.md)
- [`RPCS3` 2025–2026 & Namco System 357/369 Architecture](./rpcs3-2025-2026-80pct-playable-namco-system-357-369-arcade-rsx-rearchitecture-and-arm64-atomics-2026.md)
- [`PCSX2 2.4`–`2.8` & Namco System 246 Emulation](./pcsx2-24-to-28-qt6-wayland-gs-shaders-namco-system-246-and-failure-modes-2026.md)
- [`Flycast v2.5`–`v2.7` Dreamcast & NAOMI Multiscreen](./flycast-v25-to-v27-2025-2026-dreamcast-naomi-multiscreen-ggpo-battle-cable-and-dcnet-2026.md)
- [`Xenia Canary` 2025–2026 Vulkan/D3D12 & Netplay v6](./xenia-canary-2025-2026-xbox-360-vulkan-d3d12-shader-accuracy-apu-pacing-and-netplay-v6-2026.md)

## Newly Encountered Queue Candidates

- **Ebitengine 2026 Year-in-Review & AI-Agent Headless VM Roadmap** ([ebitengine.org/en/blog/2026.html](https://ebitengine.org/en/blog/2026.html), Dec 6, 2026): Refresh candidate examining PureGo desktop milestones, v2.10 headless VM usage for AI-assisted game debugging/capture, and 2027 2D engine scope discipline.

## Primary Citations

1. `shadps4-emu/shadPS4`, [GitHub Releases (`v0.22.0` & `v0.22.5`)](https://github.com/shadps4-emu/shadPS4/releases) (Dec 23 & Dec 30, 2026).
2. `shadps4-emu/shadPS4`, [Release `v.0.22.0` — codename My Name Is Bread](https://github.com/shadps4-emu/shadPS4/releases/tag/v.0.22.0) (Dec 23, 2026).
3. NewReleases.io GitHub Release Archive, [`shadps4-emu/shadPS4 v.0.22.5` — codename Metr1kZone](https://newreleases.io/project/github/shadps4-emu/shadPS4/release/v.0.22.5) (Dec 30, 2026).
4. `shadps4-compatibility`, [shadPS4 Game Compatibility Tracker](https://github.com/shadps4-compatibility/shadps4-game-compatibility).
5. SourceForge Official Mirror, [`shadPS4` SDL Release Archives (`v0.22.0` / `v0.22.5`)](https://sourceforge.net/projects/shadps4.mirror/files/).
