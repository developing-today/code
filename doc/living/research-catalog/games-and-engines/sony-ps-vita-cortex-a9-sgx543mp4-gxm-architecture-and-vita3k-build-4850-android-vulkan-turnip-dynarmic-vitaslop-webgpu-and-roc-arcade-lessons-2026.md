# Sony PlayStation Vita (Cortex-A9 / SGX543MP4+ / GXM) & Vita3K (Build 4850, Android Vulkan/Turnip, Dynarmic & WebGPU Alternatives, 2025–2026)

- **Lane:** Research Library Lane 1 — Games & Engines (`Refs #20785`, `Refs #28437`)
- **Last Researched:** 2027-01-02 (`BASE_SHA`: `9df66427dadceeab27c46f2a9cf855878029fa39`)
- **Next Refresh:** 2027-04-02
- **Primary Targets:** ROC Arcade Catalog (`#28437`), `doc/roc-arcade-program/`, `id` (Android/Wasm/desktop host architecture)

## 1. Hardware Architecture & Evolution (2011–2019)

Sony's PlayStation Vita (`PCH-1000` OLED launched Dec 17, 2011 JP / Feb 15, 2012 NA; `PCH-2000` LCD; discontinued Mar 1, 2019) replaced the PSP's MIPS Allegrex/GE stack with a modern mobile-class ARM + PowerVR architecture while retaining dedicated PSP silicon for official backwards compatibility:

- **CPU:** Quad-core **ARM Cortex-A9 MPCore** clocked at 333 MHz (boostable to 499 MHz when overclocked), with **1 core reserved for the OS** and 3 cores available to games.
- **GPU & Media Coprocessor:** Quad-core **PowerVR SGX543MP4+** tile-based deferred renderer (166 MHz, rated up to ~133 million polygons/sec) programmed through **SCE GXM** and USSE/USSE2 shaders, paired with the custom **Venezia** sound and image coprocessor.
- **Memory & Display:** **512 MB main RAM** plus **128 MB dedicated VRAM** driving a `960×544` (`544p`, 16:9) display, front capacitive touchscreen, rear multi-touch pad, motion sensors, and dual cameras.
- **PlayStation TV (2013–2016):** Microconsole variant running the same SoC with HDMI upscaling (`480p`/`720p`/`1080i` from `960×544`) and **PS TV Mode**, which unlocks `L2`/`R2`/`L3`/`R3` mappings in compatible titles.

## 2. Vita3K Architecture & Current State (Through Jan 1, 2027)

**Vita3K** (`GPL-2.0`, C++) is the primary open-source PS Vita emulator across Windows, macOS (`13.3+`), Linux (`x86_64` and `ARM64` AppImage with XDG and portable-folder modes), and Android (`7.0+`, `AArch64`, Vulkan `1.0+`). Historically, **RPCS3** prototyped Vita support in 2014 before removing it in February 2018, with contributors such as `frangarcj` joining Vita3K.

- **Unified Rolling CI Builds:** While the standalone Android repository stopped at tagged release `v12` (Jun 2026), active desktop and Android builds ship continuously via `Vita3K/Vita3K-builds` (reaching **build `4850`**, `vita3k-4850-6d4a0a02f-android.apk`, on Jan 1, 2027; ~27.9 MB Android APK and ~84.3 MB Linux ARM64 AppImage in Nov 2026). There is no Google Play release.
- **CPU & OS Module Emulation:** Uses **Dynarmic** for dynamic ARM recompilation (enabling LLE `libpvf` and stabilizing `libult` without hacks) paired with hybrid HLE/LLE system module loading (`Automatic` mode). Users must install official Sony firmware (`PSVUPDAT.PUP` and font package `PSP2UPDAT.PUP`) and clean dumps (`NoNpDrm`, `FAGDec`, `.pkg`, `VCI`, or decrypted folders — legacy Vitamin/MaiDump rips are discouraged due to corruption).
- **GXM-to-Vulkan/SPIR-V Graphics Pipeline:** Translates SCE GXM command streams and USSE shaders into SPIR-V on **Vulkan 1.0** (recommended default; OpenGL 4.4 fallback). Build `4850` tightened draw validation (`gxm: use precomputed states for every draw, and refuse draws that miss something`). Features include quarter-step internal resolution scaling (`1x` = `960×544`), shader caching, texture replacement, FXAA/SMAA, and Sharp Bilinear / Lanczos / FSR 1 upscaling.
- **Android GPU Driver & Input Stack:** Supports **custom Vulkan driver loading** (notably **Mesa Turnip** on Qualcomm Adreno handhelds, plus `Double Buffer` memory mapping workarounds on ARM Mali) and **SDL3** controllers (DualShock 4 / DualSense recommended, with right-click or in-game menu mapping for the rear touchpad).
- **Compatibility Snapshot (Dec 2026):** Emulation General Wiki (updated Dec 29, 2026) tracks **64.92% playable** (`1,338 / 2,061` reported commercial titles — roughly **68%** excluding 85 dead-server online titles) and **57.14%** homebrew (`144 / 252`), while Vita3K's own FAQ conservatively cites over 50% playable and notes that compatibility reports lag rapid backend changes.

## 3. Emerging Ecosystem Alternatives (2026)

| Project       | License    | Platforms                                              | Execution / Graphics Approach                                         | Maturity & Caveats (Late 2026)                                                                                                            |
| ------------- | ---------- | ------------------------------------------------------ | --------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------- |
| **Vita3K**    | `GPL-2.0`  | Windows, macOS, Linux (`x86_64`/`ARM64`), Android      | `Dynarmic` JIT + hybrid HLE/LLE + GXM-to-SPIR-V (Vulkan / OpenGL 4.4) | Only recommended desktop & Android emulator (`64.92%` tracked playable); no save states, rewind, or RetroAchievements.                    |
| **Manic EMU** | `AGPL-3.0` | iOS, iPadOS, AppleTV (`v2.1.0`)                        | Mobile multi-system Apple-platform Vita support                       | Listed as recommended iOS option on Emulation General Wiki; compatibility table unpublished.                                              |
| **Vitaslop**  | `MIT`      | Web (Chrome on Android/Desktop), Windows, macOS, Linux | **AOT ARM-to-WASM transpiler** + **GXM-to-WebGPU**                    | Very early (`20+` titles tested, heavily AI-assisted development); notable proof-of-concept for browser-native Wasm + WebGPU translation. |
| **ScarletNX** | `GPL-3.0`  | Windows, Linux, macOS, Android, iOS                    | Alternative cross-platform Vita effort                                | Early/experimental; not recommended over Vita3K.                                                                                          |

## 4. Design Trade-Offs & Failure Modes

- **No Save States, Rewind, or Run-Ahead:** Unlike 2D/early-3D emulators (mGBA, DuckStation, PPSSPP), Vita3K lacks save states, rewind, fast-forward, RetroAchievements, and Lua/TAS scripting. Serializing a multi-core ARM OS + hybrid HLE/LLE module heap + Vulkan/GXM resource graph deterministically is drastically harder to retrofit than to design up front.
- **Mobile Vulkan Driver Fragmentation:** Stock Android Adreno and Mali Vulkan drivers exhibit frequent GXM alignment, memory-mapping, and shader compilation bugs, forcing Android users to sideload Mesa Turnip drivers or toggle `Double Buffer` memory mapping.
- **Peripheral & Subsystem Gaps:** LiveArea and Trophies (`SceNpTrophy.cpp`) remain partial/WIP, Ad-Hoc networking (XLink Kai) is WIP, PSOne/PSP backwards-compatibility subsystems are unemulated, and PC multi-touch / PS TV Touch Pointer support remain incomplete.

## 5. Concrete Relevance to ROC Arcade (`#28437`) & `id`

- **Precomputed Immutable Draw Descriptors:** Vita3K build `4850`'s enforcement of precomputed draw states (refusing incomplete draws) reinforces ROC Arcade's design goal of passing validated, immutable render descriptors across the pure Roc-to-host boundary instead of stateful command-register mutation.
- **First-Class State Serialization:** Vita3K's absence of save states and rollback/run-ahead underscores why ROC Arcade cartridges must keep all game simulation state in explicit, serializable Roc values so snapshots, rewind, and deterministic netplay work universally across every host.
- **Core WebGPU / Vulkan 1.0 Portability:** Both Android Vulkan driver fragmentation (Turnip vs. stock) and `Vitaslop`'s ARM-to-WASM + WebGPU experiment validate targeting a strict, portable `wgpu` / Vulkan 1.0 feature floor in ROC Arcade hosts so Android, desktop, and browser targets behave consistently without custom driver sideloading.
- **Logical Input vs. Surface Geometry:** The Vita's front touch + rear touchpad + gyro + PS TV `L2/R2/L3/R3` split highlights why ROC Arcade's input schema should decouple logical game actions from physical touch/gamepad surfaces.

## 6. Sibling Catalog Cross-Links

- [Sony PSP Allegrex/VFPU/GE Architecture & PPSSPP 1.19–2.0.2](sony-psp-allegrex-vfpu-ge-architecture-and-ppsspp-119-to-202-dec-2026-xmb-lle-ir-jitless-ios-and-roc-arcade-lessons-2026.md)
- [RPCS3 (2025–2026), Namco System 357/369 & RSX Rearchitecture](rpcs3-2025-2026-80pct-playable-namco-system-357-369-arcade-rsx-rearchitecture-and-arm64-atomics-2026.md)
- [Azahar 2127–2128 Alpha 3DS Emulation & Android Shader Stutter](azahar-2127-to-2128-alpha-3ds-emulation-bit-perfect-dsp-hle-adpf-android-shader-stutter-and-roc-arcade-2026.md)
- [Dolphin 2603–2609 Triforce Arcade & Android Vulkan](dolphin-2603-to-2609-2026-triforce-arcade-mainline-android-vulkan-and-buildbot-security-2026.md)
- [melonDS 1.0–1.1 & Dual-Screen Lessons for ROC Arcade](melonds-10-to-11-melonds-ds-libretro-and-melonds-android-20-2025-2026-multi-instance-core-compute-renderer-dsi-dsp-hle-and-dual-screen-lessons-for-roc-arcade-2026.md)
- [PSXRecomp & Wasm-First Static Recompilation](psxrecomp-and-wasm-first-static-recompilation-repsiman-and-ps2recomp-2026.md)

## 7. Primary Sources & Citations

- [PlayStation Vita Emulators — Emulation General Wiki (Updated Dec 29, 2026)](https://emulation.gametechwiki.com/index.php/PlayStation_Vita_emulators) (Verified fact: hardware specs, PS TV mode, `64.92%` / `1,338/2,061` commercial & `57.14%` homebrew compatibility, feature matrix, Manic EMU, Vitaslop, RPCS3 history)
- [Vita3K Continuous Builds (`Vita3K/Vita3K-builds`, Jan 1, 2027)](https://github.com/Vita3K/Vita3K-builds/releases) (Verified fact: build `4850`, `vita3k-4850-6d4a0a02f-android.apk`, precomputed GXM draw-state validation)
- [Vita3K Official FAQ (`vita3k.org/faq`)](https://vita3k.org/faq) (Verified fact: system requirements, SDL3 input, NoNpDrm/FAGDec dumps, portable/XDG paths, >50% playable baseline)
- [Vita3K Progress Report — Dynarmic & SPIR-V Translator](https://vita3k.org/blog/2021-07-31-3-years-Progress-Report) (Verified fact: Dynarmic ARM JIT enabling LLE `libpvf` and SPIR-V shader translation)
- [Sony PlayStation Vita Hardware Summary — The Pocket Museum](https://museum.pocketlab.build/devices/vita/) (Verified fact: Cortex-A9 ×4 333 MHz, 512 MB + 128 MB VRAM, 960×544 OLED, GXM reference)
- [Vita3K Android Setup Guide (Dec 16, 2026)](https://averagetechnerds.com/vita3k-ps-vita-emulator-android-setup-guide/) (Community verification: Android Vulkan 1.0 + Turnip driver loading, `android-latest.apk` CI channel, `ss-delta` native Android port)
- [Vita3K Setup & Release Cadence Overview (2026)](https://shattered.io/vita3k-setup-guide/) (Community reporting: June 2026 `v12` Android tag superseded by rolling nightlies, Nov 2026 APK/AppImage sizes)
