# Valve Steam Audio (`4.6.0`–`4.8.1`, 2025–2026): Apache-2.0 `phonon` C API, Raw Impulse-Response Reconstruction, Android 16 KB & Emscripten Wasm, and `audionimbus` vs. Firewheel, Miniaudio, and LÖVR for ROC Arcade

- **Status**: `r2` (Deep Dive)
- **Lane**: `games-and-engines` (Lane 1)
- **Last Researched**: `2026-12-28`
- **Next Refresh**: `2027-03-28`
- **Parent Epics**: `Refs #20785`, `Refs #28437`
- **Related**:
  - [lovr-018-to-0191-2025-2026-mit-vulkan-openxr-jolt-physics-luau-tasks-raytracing-steam-audio-and-wasm-mobile-gaps-vs-love-12-and-godot-xr-for-roc-arcade-2026.md](./lovr-018-to-0191-2025-2026-mit-vulkan-openxr-jolt-physics-luau-tasks-raytracing-steam-audio-and-wasm-mobile-gaps-vs-love-12-and-godot-xr-for-roc-arcade-2026.md)
  - [firewheel-015-and-bevy-seedling-2025-2026-realtime-safe-rust-audio-graph-cpal-webaudio-wasm-sample-accurate-scheduling-and-vs-kira-miniaudio-and-sdl3-mixer-for-roc-arcade-2026.md](./firewheel-015-and-bevy-seedling-2025-2026-realtime-safe-rust-audio-graph-cpal-webaudio-wasm-sample-accurate-scheduling-and-vs-kira-miniaudio-and-sdl3-mixer-for-roc-arcade-2026.md)
  - [miniaudio-01122-to-01126-split-c-header-aaudio-audioworklet-and-ring-buffer-safety-2026.md](./miniaudio-01122-to-01126-split-c-header-aaudio-audioworklet-and-ring-buffer-safety-2026.md)
  - [sdl3-mixer-326-audio-graph-tracks-and-memory-buffer-mixing-2026.md](./sdl3-mixer-326-audio-graph-tracks-and-memory-buffer-mixing-2026.md)
  - [kira-rust-expressive-game-audio-clocks-tweens-mixer-and-wasm-limits-2026.md](./kira-rust-expressive-game-audio-clocks-tweens-mixer-and-wasm-limits-2026.md)
  - [openxr-spatial-containers-android-xr-xreal-aura-godot-48-vendors-52-vs-apple-godotrealitykit-for-roc-arcade-2026.md](./openxr-spatial-containers-android-xr-xreal-aura-godot-48-vendors-52-vs-apple-godotrealitykit-for-roc-arcade-2026.md)

## 1. Executive Summary

**Steam Audio** (`ValveSoftware/steam-audio`, `4.8.1`, **Apache-2.0**) is Valve's physics-based spatial audio SDK (`libphonon`) covering HRTF binaural rendering, Ambisonics, directivity, occlusion, transmission, real-time and baked reflections/reverb, and sound pathing across Windows (32/64-bit), Linux (32/64-bit), macOS (Intel/Apple Silicon), Android (`armv7`/`arm64`/`x86`/`x64`), and iOS ([ValveSoftware/steam-audio](https://github.com/valvesoftware/steam-audio)). Following Valve's **February 19, 2024** decision to open-source the entire core SDK alongside all engine/middleware plugins under Apache-2.0 ([Steam Audio Announcements](https://steamcommunity.com/app/596420/announcements/)), the **`4.6.0`–`4.8.1`** series (Dec 2024 – 2026) expanded Steam Audio from a middleware plugin into a programmable acoustic DSP toolkit: adding an official **Wwise plugin**, **PFFFT** default FFT on Android, **experimental Emscripten WebAssembly** builds, **Android 16 KB page-size support**, **raw `IPLEnergyField` / `IPLImpulseResponse` / `IPLReconstructor` APIs**, **experimental octave-band filtering**, and multithreaded pathing improvements ([ValveSoftware/steam-audio Releases](https://github.com/ValveSoftware/steam-audio/releases)).

For **ROC Arcade (`#28437`)**, the key architectural distinction is that **Steam Audio is an acoustic DSP and ray-traced propagation library, not an audio device I/O backend or deterministic game-loop mixer**. Deterministic 2D arcade cartridges and rollback-netplay hosts should stay on lock-free, low-overhead mixers (**Firewheel `0.15`**, **Miniaudio**, or **SDL3_mixer**), while Steam Audio (`phonon` C API or the safe Rust wrapper **`audionimbus`**) is best reserved as an **optional, presentation-only 3D/XR spatialization layer** (for OpenXR/Android XR shells or 3D virtual arcade cabinet acoustics) strictly isolated from simulation state and savestate snapshots.

## 2. Architecture & 2024–2026 Release Evolution (`4.5.2` -> `4.8.1`)

### Core Acoustic & DSP Architecture

- **Decoupled Simulation vs. Audio-Thread Rendering**: Steam Audio splits work into a **simulation step** (ray-tracing direct occlusion/transmission, reflections, and pathing on a background thread using built-in Phonon ray tracing, Intel Embree, or GPU OpenCL/Radeon Rays/TrueAudio Next) and a **real-time audio-thread DSP pass** (applying HRTF binaural filtering, Ambisonics encoding/decoding, parametric/convolution reverb, and pathing EQ to PCM buffers) ([ValveSoftware/steam-audio Releases](https://github.com/ValveSoftware/steam-audio/releases)).
- **Pure C ABI (`phonon.h`) & Multi-Engine Integrations**: Ships a flat C API (`IPLContext`, `IPLScene`, `IPLSimulator`, `IPLSource`, `IPLProbeBatch`, effect objects) consumed directly by custom C/C++/Rust/Zig hosts (e.g., **LÖVR `0.19.x`** always-on spatializer, **`audionimbus`** in Rust, **Godot Steam Audio** GDExtension) alongside official Unity (`2017.3+`), Unreal Engine (`4.27+`), FMOD Studio (`2.0+`), and Wwise (`2023.1+`) plugins ([ValveSoftware/steam-audio](https://github.com/valvesoftware/steam-audio), [Are we game yet? — Audio](https://arewegameyet.rs/ecosystem/audio/)).
- **Apache-2.0 Governance**: Unlike LGPL-licensed OpenAL Soft or proprietary spatializers, the entire SDK and plugin suite carries a permissive Apache-2.0 license with zero runtime royalties or source-disclosure obligations for static linking on consoles/mobile ([Steam Audio Announcements](https://steamcommunity.com/app/596420/announcements/)).

### Verified 2024–2026 Milestones

| Release                                | Key Verified Changes                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| :------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`4.5.2`** (Feb 19, 2024)             | First full open-source release of the core Steam Audio SDK under **Apache-2.0**; fixed NaNs emitted by the panning effect for quad/5.1/7.1 speaker layouts when azimuth went negative due to floating-point error (`#300`) ([Steam Audio Announcements](https://steamcommunity.com/app/596420/announcements/), [Releases](https://github.com/ValveSoftware/steam-audio/releases)).                                                                                                                                                                                                                                                                         |
| **`4.6.0`** (Dec 17, 2024)             | Official **Wwise plugin** (`2023.1+`, full HRTF/occlusion/reflections/reverb/pathing across desktop + Android + iOS); **experimental Emscripten WebAssembly** build support; switched Android default FFT from FFTS to **PFFFT**; added audio effect tail-remaining query APIs; CMake static C/C++ runtime option (`#349`); replaced C# reflection in Unity FMOD/Wwise glue with direct API calls to prevent IL2CPP/stripping breakage ([Releases](https://github.com/ValveSoftware/steam-audio/releases)).                                                                                                                                                |
| **`4.7.0`** (2025)                     | Exposed raw acoustic simulation primitives (**`IPLEnergyField`**, **`IPLImpulseResponse`**, **`IPLReconstructor`**) plus direct extraction of baked impulse responses and parametric reverb per probe in `IPLProbeBatch`; **Android 16 KB page-size support (`#435`)**; experimental **octave-band filtering** (`STEAMAUDIO_ENABLE_OCTAVE_BANDS` vs. default 3-band EQ, higher CPU cost, non-production); custom callback-based pathing deviation model + pathing EQ normalization + multithreaded pathing bake/runtime speedups; moved `IPL_OS_*` platform defines into `platform.h` ([Releases](https://github.com/ValveSoftware/steam-audio/releases)). |
| **`4.8.0`–`4.8.1`** (late 2025 – 2026) | `4.8.0`: Fixed `IPLDistanceAttenuationModel` dirty flag (`#473`), Wwise global HRTF disable API (`#455`), Embree async static-mesh crash (`#470`), and dynamic material/static-geometry export during gameplay (`#452`). `4.8.1`: Fixed FMOD effect-tail cutoff on event stop (`#507`) and Linux editor crash (`#385`), Wwise reflections/pathing mix-level assignment (`#522`), Unity scene-wide bake menu (`#510`), and listener-change docs (`#489`) ([Releases](https://github.com/ValveSoftware/steam-audio/releases)).                                                                                                                               |

## 3. Design Trade-Offs, Failure Modes & 2026 Integration Gotchas

### Strengths

1. **Physics-Based Acoustics Without Middleware Lock-In**: Custom engines (including Rust/Zig/C hosts) can call `phonon.h` directly—feeding decoded PCM from Firewheel, Miniaudio, or SDL3_mixer into Steam Audio's HRTF, reflection, and pathing effects without adopting FMOD or Wwise.
2. **Offline Baking + Raw IR Inspection (`4.7.0+`)**: `IPLEnergyField` and `IPLReconstructor` let engines inspect, serialize, or blend baked acoustic impulse responses directly instead of treating reverb as an opaque black box.
3. **Permissive Static-Link Friendly License**: Apache-2.0 simplifies mobile, console, and Nix/CI distribution compared to LGPL/GPL audio libraries.

### Failure Modes & Operational Gotchas

1. **Not Deterministic & Heavy for Rollback Netplay**: Multi-threaded ray-traced reflections (`4096` rays / `4` bounces in LÖVR's default config), background simulation threads, and convolution reverb introduce variable latency and non-deterministic background timing. Never couple Steam Audio simulation output to rollback-verified game logic or savestate hashes.
2. **WebAssembly Build & Link Fragility**: While `4.6.0` added experimental Emscripten WebAssembly support, `wasm32` remains experimental—users reported linking failures against released Wasm libraries on `4.7.0` (`#496`) ([`steam-audio#496`](https://github.com/ValveSoftware/steam-audio/issues/496)), and browser AudioWorklet memory/CPU budgets make full convolution reverb risky on mobile web.
3. **Android 16 KB Page-Size Packaging Drift**: Even though the core SDK added Android 16 KB page-size support in `4.7.0` (`#435`), downstream plugin binaries can lag—e.g., an April 2026 report flagged `libphonon_fmod.so` on Android `arm64` in `4.8.1` (`#548`) ([`steam-audio#548`](https://github.com/valvesoftware/steam-audio/issues/548)). Always verify ELF `LOAD` segment alignment (`16384` bytes) in CI for every native `.so` shipped in Android APKs/AABs.
4. **C API & Build-Flag Regressions**: Watch upstream build/API edge cases when pinning upgrades, including `BUILD_SHARED_LIBS` failures reported on `4.7.0` (`#502`) ([`steam-audio#502`](https://github.com/valvesoftware/steam-audio/issues/502)), a `4.8.0` C API Direct-emulation regression report (`#534`, Feb 2026) ([`steam-audio#534`](https://github.com/ValveSoftware/steam-audio/issues/534)), and FMOD `OVERALLGAIN 0` before first process (`#604`, Nov 2026) ([`steam-audio#604`](https://github.com/ValveSoftware/steam-audio/issues/604)).
5. **Experimental Octave-Band CPU Cost**: Enabling `STEAMAUDIO_ENABLE_OCTAVE_BANDS` (`4.7.0+`) is explicitly marked non-production and significantly increases per-source CPU load over the default 3-band filter.

## 4. Comparison: Steam Audio `4.8.1` vs. Firewheel, Miniaudio, SDL3_mixer, and LÖVR

| Dimension                       | Steam Audio `4.8.1` (`phonon` / `audionimbus`)            | Firewheel `0.15` (Rust)                   | Miniaudio `0.11.x` (C)                                   | SDL3_mixer `3.2.x` (C)                |
| :------------------------------ | :-------------------------------------------------------- | :---------------------------------------- | :------------------------------------------------------- | :------------------------------------ |
| **Primary Role**                | 3D/XR acoustic simulation & HRTF/reverb DSP               | Real-time-safe Rust audio graph & mixer   | Cross-platform device I/O + lightweight mixer            | Track/stream game audio mixer on SDL3 |
| **Device I/O Backend**          | None (caller supplies/consumes PCM buffers)               | `cpal` / WebAudio                         | Built-in (AAudio, WASAPI, CoreAudio, PipeWire, WebAudio) | SDL3 audio stream API                 |
| **Spatial / Acoustic Model**    | HRTF, Ambisonics, ray-traced occlusion/reverb/pathing     | Simple 2D/3D panning & custom DSP nodes   | Basic 3D attenuation/panning                             | Basic track gain/panning              |
| **Deterministic 2D Arcade Fit** | Overkill; presentation-only (isolate from rollback)       | Excellent (lock-free, sample-accurate)    | Excellent (small C footprint, ring buffers)              | Strong for SDL3 hosts                 |
| **Wasm / WebAudio Readiness**   | Experimental Emscripten (`#496` link caveats)             | Production WebAudio target                | Mature (AudioWorklet)                                    | SDL3 Emscripten backend               |
| **Android 16 KB Pages**         | Core SDK `4.7.0+` (`#435`); verify plugin `.so`s (`#548`) | Pure Rust (inherits NDK/linker alignment) | C header (inherits NDK alignment)                        | SDL3 NDK build                        |
| **License**                     | Apache-2.0                                                | MIT / Apache-2.0                          | MIT-0 / Public Domain                                    | zlib                                  |

## 5. Cross-Platform, Wasm & Android Implications

- **Android & Android XR**: Steam Audio `4.7.0+` is well-suited for native Android XR / OpenXR apps (`PFFFT` default since `4.6.0`, 16 KB page support `#435`), especially when paired with AAudio/Oboe via Miniaudio or `cpal`. Enforce a CI `readelf -l` 16 KB alignment check on `libphonon.so` (and any middleware `.so`) before Play Store / Android 15+ packaging.
- **WebAssembly / Browser Hosts**: Do not assume feature parity with native desktop/Android. Because Emscripten builds remain experimental and heavy convolution reverb strains single-threaded/AudioWorklet browser budgets, fall back to WebAudio `PannerNode` (HRTF) or simple stereo mixing in Wasm hosts.
- **Rust / Zig / Roc ABI Integration**: Because `phonon.h` exposes a clean C ABI, Rust hosts can bind via **`audionimbus`** (or thin `bindgen` wrappers), while Roc platforms can keep the cartridge ABI strictly sample/event-based and treat Steam Audio purely as an optional host-side post-processing stage.

## 6. Evidence Discipline (Verified vs. Claims vs. Speculation)

- **Verified Facts**:
  - Apache-2.0 open-source release of core SDK (`4.5.2`, Feb 19, 2024), Wwise plugin + PFFFT Android default + experimental Emscripten Wasm (`4.6.0`, Dec 17, 2024), `IPLEnergyField`/`IPLImpulseResponse`/`IPLReconstructor` + Android 16 KB page sizes `#435` + experimental `STEAMAUDIO_ENABLE_OCTAVE_BANDS` (`4.7.0`), and `4.8.0`–`4.8.1` fixes (`#473`, `#455`, `#470`, `#507`, `#522`) ([Steam Audio Announcements](https://steamcommunity.com/app/596420/announcements/), [ValveSoftware/steam-audio Releases](https://github.com/ValveSoftware/steam-audio/releases)).
  - Upstream issue reports on `wasm32` linking (`#496`), `BUILD_SHARED_LIBS` (`#502`), `4.8.0` C API Direct emulation (`#534`), Android `arm64` 16 KB alignment in `libphonon_fmod.so` (`#548`), and FMOD `OVERALLGAIN 0` (`#604`).
  - Existence of `audionimbus` as a safe Rust wrapper for Steam Audio ([Are we game yet? — Audio](https://arewegameyet.rs/ecosystem/audio/)).
- **Vendor / Community Claims**:
  - Qualitative performance improvements in `4.7.0` pathing bake/runtime and octave-band quality gains are stated in Valve's release notes without standardized cross-CPU benchmark tables.
- **Speculation / Open Questions**:
  - Whether Valve will promote Emscripten WebAssembly support from experimental to first-class CI-verified release artifacts in a future `4.9.x` release.
  - Exact CPU overhead of `audionimbus` + `libphonon` (3-band direct + HRTF only, without convolution reverb) on Android XR / Snapdragon XR2+ vs. `Firewheel` stereo mixing.

## 7. Concrete Relevance to ROC Arcade (`#28437`) & `id`

- **Keep Cartridge Audio ABI Engine-Agnostic**: ROC Arcade cartridges should emit deterministic logical sound/PCM events; **never** expose Steam Audio's ray-tracer or impulse-response state inside the cartridge ABI or rollback snapshot.
- **Host-Layer Acoustic Optionality**:
  - **2D Arcade & Rollback Hosts**: Use **Firewheel `0.15`** (Rust) or **Miniaudio / SDL3_mixer** (C/Zig) with zero Steam Audio dependency.
  - **3D / OpenXR / Virtual Arcade Room Shells**: Embed **Steam Audio `4.8.1`** (via `audionimbus` in Rust or `phonon.h` in C/Zig) as an optional host spatializer for virtual cabinet speakers, room ambience, and XR spatial containers—starting with HRTF + simple occlusion only before enabling ray-traced convolution reverb.
- **Follow-Up Queue & Research Links**:
  - Prototype a minimal Rust `audionimbus` + `Firewheel` / `cpal` host node benchmark on Linux `x86_64` and Android `arm64` (verifying 16 KB ELF alignment and direct-emulation behavior against `#534`).
  - Research **Adventure Game Studio (`AGS 3.6.x`–`4.0`)** and **Exult (`1.12.1` / `1.13` SDL3 snapshots)** for point-and-click / classic RPG bytecode VM preservation patterns in Lane 1.
