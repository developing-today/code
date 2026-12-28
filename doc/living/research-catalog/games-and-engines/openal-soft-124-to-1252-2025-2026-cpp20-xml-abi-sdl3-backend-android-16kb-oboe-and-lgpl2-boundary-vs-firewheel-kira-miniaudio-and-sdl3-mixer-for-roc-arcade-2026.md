# OpenAL Soft `1.24.0`–`1.25.2` (2024–2026) — C++20 Modernization, XML-Generated Multi-Language ABI, SDL3 & Android 16 KB / Oboe Backends, and LGPL-2.0+ Boundary vs. Firewheel, Kira, miniaudio & `SDL3_mixer` for ROC Arcade

- **Category:** Games & Engines (`research-library-lane1`)
- **Primary Sources:** [`kcat/openal-soft` Releases (`1.24.0`–`1.25.2`)](https://github.com/kcat/openal-soft/releases), [`kcat/openal-soft` Release `1.25.2` (`b2c48f7`)](https://github.com/kcat/openal-soft/actions/runs/25711094402), [vcpkg `openal-soft` `1.25.2` & `oboe` `1.10.0` Port Metadata](https://vcpkg.link/browse/all/38), [Ubuntu `openal-tools` `1.25.2-1` Changelog](https://ubuntu.pkgs.org/26.10/ubuntu-universe-amd64/openal-tools_1.25.2-1_amd64.deb.html), [Apple iOS 13 OpenAL Deprecation Notice (via Cocos2d-x #20151)](https://github.com/cocos2d/cocos2d-x/issues/20151)
- **Last Verified:** 2026-12-28
- **Tracking:** `Refs #20785`, `Refs #28437`

## Executive Summary

**OpenAL Soft** (`kcat/openal-soft`), the de facto open-source software implementation of the OpenAL 3D spatial audio API, underwent a major modernization cycle across **`1.24.0` (Nov 2024) → `1.24.3` (Mar 2025) → `1.25.0`–`1.25.2` (late 2025–2026)**. Key engineering milestones include migrating the codebase from C++17 to **C++20**, moving public headers to **XML specifications** that generate headers, optional C++20 modules, and scripts for non-C language bindings, adding **capture and device hot-plug events to the SDL3 backend**, adding **Android 16 KB page-size support** alongside Oboe fixes, lowering the default mixing period to **512 sample frames**, and enabling production **STL hardening** by default.

For **ROC Arcade (#28437)**, OpenAL Soft's spatial audio quality (4th-order ambisonics, `bsinc48` resamplers, HRTF, EAX/convolution reverb) is unmatched among lightweight C/C++ libraries—but its **LGPL-2.0-or-later** license requires dynamic linking (`.so`/`.dll`/`.dylib`/dynamic framework) for permissive or closed-source distribution, which clashes with single-binary Wasm/static builds and adds distribution friction compared to MIT/Apache-2.0/zlib alternatives (`firewheel`, `kira`, `miniaudio`, `SDL3_mixer`).

## Release Evolution (`1.24.0` → `1.25.2`, 2024–2026)

| Version | Key Changes | Relevance to Game & Arcade Hosts |
| --- | --- | --- |
| **`1.24.0`** (Nov 16, 2024) | C++17 upgrade; `ALC_SOFT_system_events`, `AL_EXT_debug`, `AL_EXT_direct_context`; CoreAudio speaker/headphone detection; Oboe playback-stop crash fix; convolution reverb & ring-modulator improvements; PipeWire real-time mixing disabled by default; `noexcept` C++ headers. | Direct-context extension (`AL_EXT_direct_context`) removes thread-local context-switching overhead; Oboe crash fix stabilizes Android shutdown paths. |
| **`1.24.1`–`1.24.2`** (Nov 2024–Jan 2025) | WASAPI exclusive-mode playback option; directional reverb gain fix; MSVC `noexcept` & UWP/vcpkg fixes; C++20 header compatibility. | Exclusive-mode WASAPI lowers Windows cabinet audio latency when bypassing the OS mixer. |
| **`1.24.3`** (Mar 29, 2025) | **Android 16 KB page-size support**; new `bsinc48` and `fast_bsinc48` resamplers; improved `bsinc` cutoff frequencies & reduced cubic-spline aliasing; NFC filters for UHJ output; dynamic WASAPI enumeration fixes. | Mandatory for Google Play Android 15+ 16 KB ELF alignment compliance; higher-order `bsinc48` improves pitch-shifted retro SFX quality. |
| **`1.25.0`–`1.25.2`** (Dec 2025–2026) | **C++20 codebase upgrade**; **XML-driven header & C++20 module generation**; **SDL3 backend capture + device added/removed events**; 4th-order ambisonics; default period size **512 sample frames**; production **STL hardening** enabled by default; removed `protected` ELF symbol visibility (switched to `default`); `AL_PANNING_ENABLED_SOFT` toggleable on playing sources; PipeWire older-header crash fix & reverb STL assertion fix. | XML API specs simplify binding generation (Rust/Zig/Roc FFI); SDL3 backend aligns with SDL3 hosts; removing `protected` visibility avoids Linux ELF copy-relocation/interposition bugs; 512-frame default period (~10.7 ms at 48 kHz) improves baseline latency. |

## Architecture, Trade-Offs & Failure Modes

### Spatial 3D Mixing vs. Deterministic 2D Arcade Needs

- **Strengths:** OpenAL Soft provides a mature software DSP pipeline (3D attenuation, Doppler, HRTF, EAX occlusion/obstruction/exclusion, convolution reverb, 4th-order ambisonics, `bsinc48` resampling) and broad OS backend coverage (PipeWire, PulseAudio, ALSA, JACK, WASAPI, CoreAudio, Oboe/OpenSL ES, SDL3).
- **Direct-Context Dispatch (`AL_EXT_direct_context`):** Historically, OpenAL's global/thread-local `alcMakeContextCurrent` model caused contention and FFI boilerplate in multi-instance engines. `AL_EXT_direct_context` (added in `1.24.0`) lets callers pass the context handle directly, which maps far more cleanly to Rust/Roc host structs.
- **Deterministic Rewind / Rollback Mismatch:** Like `SDL3_mixer` and `kira`, OpenAL Soft runs an asynchronous OS-driven mixing thread without an out-of-the-box serializable DSP state snapshot for GGPO/GGRS rollback or RetroArch run-ahead. For deterministic arcade rollback, the host must either synthesize audio in-band from deterministic game state or treat OpenAL Soft strictly as a non-deterministic presentation sink driven by frame events.

### Failure Modes & Operational Gotchas

1. **LGPL-2.0-or-Later Linking Boundary:** OpenAL Soft's core is **LGPL-2.0-or-later** (with BSD-3-Clause/MIT component notices). Static linking into a single binary (e.g., WebAssembly cartridge, iOS static binary, or single-file Nix/Rust executable) triggers LGPL relinking obligations unless distributed as a replaceable dynamic library (`.so`/`.dll`/`.dylib`/iOS dynamic framework).
2. **Apple System OpenAL Deprecation:** Apple deprecated its system OpenAL framework starting in iOS 13/macOS in favor of `AVAudioEngine`, so cross-platform engines targeting Apple Silicon must ship OpenAL Soft dynamically rather than relying on the OS framework.
3. **PipeWire & Linux RT Scheduling:** `1.24.0` disabled real-time mixing by default for PipeWire playback to avoid permission/RTKit failures in sandboxed Linux containers and Flatpaks; cabinet appliances wanting RT priority must configure PipeWire/RTKit explicitly.
4. **STL Hardening Assertions:** Enabling production STL hardening by default in `1.25.x` improves memory safety (catching out-of-bounds bugs early), though `1.25.2` specifically had to patch a false-positive/edge-case STL hardening assertion inside the reverb effect—reinforcing the value of pinning `1.25.2+`.

## Comparison Against ROC Arcade Audio Alternatives

| Dimension | OpenAL Soft `1.25.2` | `firewheel` `0.1.5` (Rust) | `kira` (Rust) | `miniaudio` `0.11.26` (C) | `SDL3_mixer` `3.2.6` (C) |
| --- | --- | --- | --- | --- | --- |
| License | **LGPL-2.0-or-later** (dynamic link boundary) | MIT / Apache-2.0 | MIT / Apache-2.0 | MIT-0 / Public Domain | zlib |
| Language & ABI | C++20 impl, C ABI (XML-generated headers + C++20 modules) | Pure Rust | Pure Rust | Single/split C header | C (SDL3 ecosystem) |
| 3D Spatial / Ambisonics / Reverb | **Best-in-class** (HRTF, 4th-order ambisonics, EAX, convolution reverb) | Modular DSP graph (basic spatial) | Expressive clocks/tweens (2D/music focus) | Basic spatialization + custom node graph | Track mixer + spatial/effects |
| Android 16 KB & Oboe/AAudio | Yes (`1.24.3+` 16 KB pages, Oboe backend) | Via `cpal` (AAudio) | Via `cpal` | Native AAudio | Via SDL3 audio |
| Wasm / WebAudio Story | Indirect (Emscripten ships JS WebAudio shim, not full C++ mixer) | Native WebAudio backend | WebAudio (with limits) | AudioWorklet support | Emscripten / SDL3 |
| Fit for ROC Arcade (`#28437`) | Optional **3D spatial host plugin** (dynamically linked); not core 2D cartridge runtime | Strongest pure-Rust real-time-safe audio graph | Strong for rhythm/tweened music cues | Strongest lightweight C/Zig host mixer | Strongest when host already uses SDL3 |

## Concrete Relevance to `developing-today/code` & ROC Arcade (`#28437`)

1. **Keep Core ROC Arcade Audio Permissive (`firewheel` / `miniaudio` / `SDL3_mixer`):** Do not make LGPL-2.0-or-later OpenAL Soft a mandatory static dependency of the core ROC Arcade host or Wasm cartridge runtime; permissive MIT/Apache-2.0/zlib engines avoid dynamic-library relinking obligations on Wasm, Android, and single-binary Nix builds.
2. **Reuse OpenAL Soft's XML-Driven ABI Pattern:** OpenAL Soft `1.25`'s move to generating C headers, C++20 modules, and foreign-language bindings from a single XML API definition is a clean template for generating synchronized Roc/Rust/Zig host ABI headers for ROC Arcade.
3. **Target OpenAL Soft `1.25.2+` Only for 3D Spatial / Retro-Port Hosts:** If a 3D ROC Arcade title or retro port requires HRTF, 4th-order ambisonics, or EAX/convolution reverb, link `libopenal` dynamically (`1.25.2+` for Android 16 KB alignment, SDL3 hotplug, and the reverb STL-hardening fix) and use `AL_EXT_direct_context` to avoid thread-local context switching.

## Related Catalog Entries

- [Firewheel `0.1.5` & Bevy Seedling: Real-Time-Safe Rust Audio Graph vs. Kira, miniaudio & `SDL3_mixer` for ROC Arcade (2026)](./firewheel-015-and-bevy-seedling-2025-2026-realtime-safe-rust-audio-graph-cpal-webaudio-wasm-sample-accurate-scheduling-and-vs-kira-miniaudio-and-sdl3-mixer-for-roc-arcade-2026.md)
- [Kira: Rust Expressive Game Audio, Clocks, Tweens, Mixer & Wasm Limits (2026)](./kira-rust-expressive-game-audio-clocks-tweens-mixer-and-wasm-limits-2026.md)
- [miniaudio `0.11.22`–`0.11.26`: Split C Header, AAudio, AudioWorklet & Ring-Buffer Safety (2026)](./miniaudio-01122-to-01126-split-c-header-aaudio-audioworklet-and-ring-buffer-safety-2026.md)
- [`SDL3_mixer` `3.2.6`: Audio Graph, Tracks & Memory Buffer Mixing (2026)](./sdl3-mixer-326-audio-graph-tracks-and-memory-buffer-mixing-2026.md)
- [FamiStudio `4.4`–`4.5.5`: NES Chiptune DAW, Sound Engine, DPCM & Android 16 KB (2026)](./famistudio-44-to-455-2025-2026-nes-chiptune-daw-sound-engine-dpcm-bank-switching-vgm-and-android-16kb-2026.md)
- [Furnace Tracker `0.6.8`–`0.7`: Multi-System Arcade Sound Chips, VGM & Command-Stream Audio (2026)](./furnace-tracker-068-to-07-2025-2026-multi-system-arcade-sound-chips-vgm-and-command-stream-audio-pipeline-2026.md)
- [ROC Arcade Fixed-Point Determinism & Audio Rewind Contract](./roc-arcade-fixed-point-determinism-and-audio-rewind-contract.md)
