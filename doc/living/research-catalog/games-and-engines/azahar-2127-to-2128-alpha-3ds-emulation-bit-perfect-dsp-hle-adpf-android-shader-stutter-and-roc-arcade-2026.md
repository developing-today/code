# Azahar 2127.0 to 2128.0 Alpha 1 (December 2026): Bit-Perfect DSP HLE, 90% Shader Pipeline Reduction, Android ADPF, Savestate Memory Hygiene, and Lessons for ROC Arcade

- **Lane**: Research Library Lane 1 — Games & Engines
- **Status**: Living Research Entry (Audited 2026-12-25)
- **Target Releases**: `Azahar 2127.1.1` (stable, December 13–14, 2026) and `Azahar 2128.0 Alpha 1` (pre-release, December 2026)
- **Primary Sources**:
  - [GitHub Releases: `azahar-emu/azahar` (`2127.0.1`, `2127.1`, `2127.1.1`, `2128.0-alpha1`)](https://github.com/azahar-emu/azahar/releases)
  - [HeldGames: Azahar Setup Guide — 3DS Emulation on Handhelds in 2026 (updated 2026-12-21)](https://heldgames.com/guides/azahar-3ds-setup-guide)
  - [Bezel: Latest Emulator Versions (December 2026)](https://retrobezel.com/retro-news/emulators/)
- **Related Research**:
  - [PPSSPP 1.19 to 2.0.2: XMB LLE, IR JIT, SDL3, Metal, Oboe, Android 17 & Ad-Hoc Relay](./ppsspp-119-to-202-2025-2026-xmb-lle-ir-jit-sdl3-metal-oboe-android-17-and-ad-hoc-relay-2026.md)
  - [Dolphin 2603 to 2609: Triforce Arcade Mainline, Android Vulkan & Buildbot Security](./dolphin-2603-to-2609-2026-triforce-arcade-mainline-android-vulkan-and-buildbot-security-2026.md)
  - [ES-DE 3.3 to 3.5.0: Multi-System Frontend, Dual-Screen Companion & Android Licensing](./es-de-33-to-350-multi-system-frontend-gamelist-xml-dual-screen-companion-and-android-licensing-for-roc-arcade-2026.md)
  - [Gopher64 (Rust, Slint, SDL3, paraLLEl-RDP, Rollback Netplay & Android) vs. Ares](./gopher64-rust-slint-sdl3-parallel-rdp-rollback-netplay-and-android-vs-ares-for-roc-arcade-2026.md)
  - [Batocera.linux v43 Glasswing to v44 Malachite: Wayland `labwc`, Lightguns & Cabinet Appliance Architecture](./batocera-linux-v43-glasswing-to-v44-malachite-wayland-labwc-lightguns-and-cabinet-appliance-architecture-for-roc-arcade-2026.md)

---

## Executive Summary

**Azahar** has emerged in 2025–2026 as the primary community-maintained Nintendo 3DS emulator succeeding Citra across Windows, Linux, macOS, Android, iOS/tvOS (via `libretro`), and dual-screen handhelds. Its late-2026 **`2127.1.1`** stable release (December 13–14, 2026) and **`2128.0 Alpha 1`** preview (December 2026) deliver five engineering milestones with direct design transfer to **ROC Arcade (`#28437`)** and Android/handheld game hosts:

1. **Up to 90% Fewer GPU Shader/Pipeline Compilations + Half-Precision Fragment Math**: `2128.0 Alpha 1` restructures PICA200 GPU state handling (`#2918`, `#2923`, `#2948`) to cut required pipeline compilations by up to 90% on some titles—sharply reducing first-run shader stutter and RAM footprint—and adds half-precision fragment shader arithmetic (`#2890`, reporting +5% at 1x and +30% at 5x resolution scale on Adreno).
2. **Bit-Perfect DSP HLE & x86 JIT for DSP LLE**: Refactored DSP audio sources, accurate delay/reverb, polyphase interpolation, and surround mode (`#2578`, `#2978`, `#2982`, `#2984`, `#2990`) make DSP HLE bit-perfect to real 3DS hardware (excluding timing and AAC processing), while a new x86 JIT for DSP LLE (`#2888`) brings low-level audio emulation to 100% speed on mid-range x86 machines.
3. **Android Power, Performance & Distribution Hygiene**: Adds **ADPF (Android Dynamic Performance Framework)** CPU work-burst hinting (`#2706`, +15% observed on Mali), pauses audio sinks when emulation is paused or screen-locked (`#2931`, fixing severe idle battery drain), fixes savestate peak memory (previously holding up to **3 copies** in RAM simultaneously, `#3007`), and ships split `googleplay` vs. `vanilla` Android APKs/AABs alongside official multi-platform `libretro` cores.
4. **Immutable Supply-Chain Provenance**: Every GitHub release is marked **immutable**, signed with GPG (`B5690EEEBB952194` on `2127.1.1`), and ships a JSON **Release attestation** alongside SHA-256 digests for all 26 release assets—contrasting sharply with the May 2026 Cemu release-hijack failure mode.
5. **Clear Upstream Governance Boundary**: Upstream Azahar deliberately omits built-in game decryption (requiring user-dumped console system files); when a handheld vendor (Anbernic) advertised an upcoming dual-screen device (RG DDS) with the unofficial `AzaharPlus` fork, upstream declined to disable the hardware but formally withdrew vendor-device bug-triage support.

---

## Architecture & Technical Deep Dive

### 1. Graphics Pipeline, Shader Stutter & Desktop Rasterizer Debugging

| Change                                       | Release / PR                                         | Verified Technical Impact                                                                                                                                                        |
| :------------------------------------------- | :--------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **PICA200 GPU state deduplication**          | `2128.0-alpha1` (`#2918`, `#2923`, `#2948`)          | Reduces required shader/pipeline compilations by **up to 90%** on some titles, cutting both runtime hitching and pipeline-cache RAM. Invalidates prior shader caches on upgrade. |
| **Half-precision (`fp16`) fragment shaders** | `2128.0-alpha1` (`#2890`)                            | Reported **+5% at 1x** and **+30% at 5x** resolution scale on Adreno mobile GPUs.                                                                                                |
| **Vulkan 1.1 floor & blacklist reset**       | `2128.0-alpha1` (`#2879`)                            | Declares Vulkan 1.1 minimum in manifest and clears legacy driver feature blacklists to re-audit Samsung and AYN drivers.                                                         |
| **Rewritten Disable Right Eye Rendering**    | `2127.1.1` (`#2994`)                                 | Fixes a `2127.0` regression where disabling stereoscopic right-eye rendering broke or regressed performance; full rewrite improves per-game stability.                           |
| **PICA200 accuracy & 800px homebrew**        | `2128.0-alpha1` (`#2924`, `#2930`, `#2976`, `#2977`) | Fixes 800px wide-mode homebrew rendering, PICA200 viewport wrap, 16-bit color truncation/reinterpretation, shadow-rendering checks, and LCD fill crashes with 3GX plugins.       |
| **Desktop Surface Viewer & Debugger**        | `2128.0-alpha1` (`#2905`)                            | Live inspection of rasterizer cache state and operations, plus real-time upscaled texture-pack swapping and saving.                                                              |

- **2127.1 Stability Fixes**: Restored Anime4K texture filtering on Vulkan (`#2893`), fixed an OpenGL surface-recycling regression introduced in `2126.1` (`#2889`), resolved a Vulkan Skip Duplicate Frames regression (`#2850`), and fixed libretro core unload (`#2805`), OpenGL shader cache (`#2914`), and unenabled Vulkan feature UB (`#2849`).

### 2. Audio Stack: Bit-Perfect DSP HLE, DSP LLE x86 JIT & Mobile Power

- **Bit-Perfect DSP HLE**: By combining an accurate DSP audio source refactor (`#2978`), reverb and fixed delay effects (`#2578`), polyphase interpolation (`#2984`), surround mode with/without simulated headphones (`#2982`), and backend optimizations (`#2990`), Azahar achieves bit-perfect parity with original 3DS DSP output (excluding cycle timing and AAC decoding).
  - **Compute trade-off**: Surround mode costs roughly **4x** the audio CPU budget of stereo—an explicit knob users on low-power handhelds must leave off when thermal-limited.
- **DSP LLE x86 JIT (`#2888`)**: Adds an x86 JIT compiler for the low-level DSP core, bringing accurate LLE audio to 100% speed on mid-range x86 systems without forcing HLE fallbacks.
- **Paused Audio Sink Battery Fix (`#2931`)**: Leaving an emulator paused or locking an Android screen with an active audio sink spinning keeps the audio HAL and CPU wake-locked. Pausing sinks on emulation pause eliminates this hidden battery drain—a mandatory host rule for mobile game runtimes (compare [PPSSPP 2.0 Oboe/Android 17 audio handling](./ppsspp-119-to-202-2025-2026-xmb-lle-ir-jit-sdl3-metal-oboe-android-17-and-ad-hoc-relay-2026.md)).

### 3. Android Architecture, Savestate Memory & Packaging

- **ADPF CPU Work-Burst Hinting (`#2706`)**: Integrates Android's Dynamic Performance Framework to hint upcoming frame CPU bursts to the OS scheduler, yielding a **15% observed speedup on Mali** GPUs/SoCs where aggressive DVFS frequency scaling otherwise causes frame pacing misses.
- **Savestate Peak RAM Fix (`#3007`)**: Previously, Azahar's savestate pipeline could retain up to **3 full copies** of a savestate in memory concurrently during serialization/compression, triggering OOM kills on 4–6 GB handhelds. Streaming or single-buffer serialization is essential whenever savestates are used for rewind or rollback.
- **Play Store vs. Vanilla Storage Split**:
  - `azahar-android-googleplay-2127.1.1.{apk,aab}` (~48.9 MB APK / 78.6 MB AAB) complies with Play Store Scoped Storage (SAF).
  - `azahar-android-vanilla-2127.1.1.{apk,aab}` uses direct file access (slightly faster I/O, tracked via GitHub Releases / Obtainium).
- **Multi-Platform `libretro` Cores**: Official `2127.1.1` builds cover Android arm64-v8a (11.4 MB), iOS arm64 (6.32 MB), tvOS arm64 (6.32 MB), Linux x86_64 (14.3 MB), macOS arm64 (7.16 MB), and macOS x86_64 (8.06 MB), integrating cleanly with frontends like [ES-DE 3.5.0 dual-screen companion](./es-de-33-to-350-multi-system-frontend-gamelist-xml-dual-screen-companion-and-android-licensing-for-roc-arcade-2026.md) and [Batocera v44](./batocera-linux-v43-glasswing-to-v44-malachite-wayland-labwc-lightguns-and-cabinet-appliance-architecture-for-roc-arcade-2026.md).
- **Android UX Polish**: Per-application configuration (`#1856`, `#2698`), relaxed custom GPU driver checks on non-Adreno devices (`#2767`), corrected fresh-install touch-overlay viewport bounds (`#2878`), background/resume crash fix (`#2880`), and secondary-display crash fix (`#2751`).

---

## Failure Modes & Operational Trade-Offs

1. **Shader Cache Invalidation Across Minor/Major Bumps**: Both `2127.0` and `2128.0 Alpha 1` invalidate prior shader caches, causing temporary frame-time spikes on first replay even though `2128.0` reduces long-term pipeline count by up to 90%.
2. **Driver Blacklist Resets**: Removing Vulkan feature blacklists in `2128.0 Alpha 1` intentionally surfaces latent driver bugs on Samsung (Xclipse/Mali) and AYN devices in exchange for recovering performance on fixed newer drivers.
3. **Single-Screen Touch Ergonomics**: Dual-screen 3DS titles degrade when mapped onto non-touch single-screen handhelds (right-stick pointer emulation feels sluggish or imprecise compared to direct touch or dual-screen devices).
4. **Fork / Vendor Fragmentation**: Unofficial forks adding decryption (`AzaharPlus`) create support-burden collisions when hardware vendors pre-advertise them; upstream's explicit support boundary preserves legal hygiene without DRM-blocking hardware.

---

## Concrete Lessons for ROC Arcade (`#28437`) & `id` Hosts

| Pattern from Azahar                                 | Application to ROC Arcade / `id`                                                                                                                                                                                                                                                                                                  |
| :-------------------------------------------------- | :-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **ADPF Work-Burst Hinting (`#2706`)**               | Wire Android `APerformanceHintManager` / ADPF into the ROC Arcade Android host loop so fixed-60Hz cartridges don't drop frames under Mali/Snapdragon DVFS downclocking.                                                                                                                                                           |
| **Pause Audio Sinks on Background/Pause (`#2931`)** | Enforce a strict host invariant: pausing a ROC Arcade cartridge or backgrounding the Android activity must immediately pause/drain the audio sink to prevent idle wake-lock battery drain.                                                                                                                                        |
| **Single-Buffer Savestate Serialization (`#3007`)** | Keep ROC Arcade deterministic snapshot/rollback ring buffers strictly in-place (avoiding 2x–3x transient copy spikes) so mobile/Wasm hosts stay within tight memory budgets (compare [Gopher64 rollback & Android lessons](./gopher64-rust-slint-sdl3-parallel-rdp-rollback-netplay-and-android-vs-ares-for-roc-arcade-2026.md)). |
| **Pipeline State Minimization (`#2918`)**           | Keep the ROC Arcade GPU host (`wgpu` / SDL3 GPU) pipeline-key space small and pre-warmed at cartridge boot so games never suffer mid-frame shader compilation hitches.                                                                                                                                                            |
| **Immutable Releases + Attestations**               | Adopt GitHub immutable releases, JSON provenance attestations, and SHA-256 manifests for all ROC Arcade host binaries and catalog releases (aligning with [Dolphin buildbot security](./dolphin-2603-to-2609-2026-triforce-arcade-mainline-android-vulkan-and-buildbot-security-2026.md)).                                        |
