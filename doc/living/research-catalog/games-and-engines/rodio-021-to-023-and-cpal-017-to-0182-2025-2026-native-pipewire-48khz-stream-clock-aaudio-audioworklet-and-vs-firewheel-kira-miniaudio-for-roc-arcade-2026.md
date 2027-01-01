# Rodio (`0.21` – `0.23.0`) & CPAL (`0.17` – `0.18.2`, 2025–2026): Native PipeWire/PulseAudio, 48 kHz Default, `StreamTrait::now()` A/V Sync, AAudio & AudioWorklet, and Trade-Offs vs. Firewheel, Kira & miniaudio for ROC Arcade

- **Catalog Lane**: Research Library Lane 1 — Games & Engines (`doc/living/research-catalog/games-and-engines/`)
- **Tracking Reference**: `Refs #20785`, `Refs #28437` (ROC Arcade Catalog)
- **Research Date**: `2026-12-30`
- **Scope**: **Rodio `0.21.1` (Jul 2025) → `0.22.2` (Mar 2026) → `0.23.0` (Oct 11, 2026)** and **CPAL `0.17.0` → `0.18.2` (Jun 2026+)**: native PipeWire & PulseAudio Linux backends, 48 kHz default sample rate, `StreamTrait::now()` external audio clock for A/V sync, explicit `start()`/`pause()`/`stop()` stream lifecycle, `BufferSize::Default` host-quantum adherence, Android AAudio (`minSdkVersion >= 26`), Wasm AudioWorklet & browser input streams, Bevy `0.19` audio baseline, and architectural trade-offs against **Firewheel 0.15**, **Kira `0.12.2`**, **miniaudio**, and **OpenAL Soft** for ROC Arcade (`#28437`) and `id`.

---

## 1. Executive Assessment

**CPAL** (Cross-Platform Audio Library) is the foundational low-level audio I/O abstraction in the Rust ecosystem, and **Rodio** (`#3` audio crate on `lib.rs`, ~1.74M monthly downloads, `MIT/Apache-2.0`, ~11K SLoC) is the default high-level playback layer built atop CPAL and Symphonia—powering Bevy's built-in audio (`bevy_audio` upgraded to `rodio 0.22` + `cpal 0.17` in Bevy 0.19) and hundreds of Rust desktop apps ([lib.rs/crates/rodio](https://lib.rs/crates/rodio), [Bevy 0.18→0.19 Migration](https://bevy.org/learn/migration-guides/0-18-to-0-19/)). Between mid-2025 and October 2026, **CPAL `0.17`–`0.18.2`** and **Rodio `0.21`–`0.23.0`** closed several long-standing Linux, latency, and A/V-sync pain points while clarifying where Rodio ends and real-time game audio engines begin:

1. **CPAL `0.18` Overhauled Desktop & Sync Ergonomics (June 2026)**: Added **native PipeWire (with default-device monitoring) and PulseAudio** backends on Linux, switched default configs to **48 kHz** (matching modern OS/hardware mixers without forced resampling), added **`StreamTrait::now()`** to read the audio hardware clock from outside the callback for A/V sync, added WASAPI automatic default-device rerouting, unified error kinds (`e.kind()`), added browser **Wasm input streams**, and normalized transport controls to explicit `start()`/`pause()`/`stop()` (removing implicit auto-start on ALSA/CoreAudio/JACK) ([CPAL 0.18 Announcement](https://www.reddit.com/r/rust/comments/1tzhn42/cpal_018_is_out_native_pipewire_pulseaudio/), [CPAL UPGRADING.md](https://github.com/RustAudio/cpal/blob/master/UPGRADING.md)).
2. **CPAL `0.17` Fixed Latency & Device Identity**: `BufferSize::Default` stopped overriding host/PipeWire quantum settings with hardcoded ALSA 25ms/100ms buffers, `Device::id()`/`description()` separated persistent IDs from display names, `SampleRate` became a `u32` alias, and macOS `Stream` became `Send` (dropping `Clone`) ([CPAL UPGRADING.md](https://github.com/RustAudio/cpal/blob/master/UPGRADING.md)).
3. **Rodio `0.23.0` (Oct 11, 2026) Stays Simple, Pure-Rust, and Non-DSP-Graph**: Rodio maintains a 6-month rolling MSRV, defaults to pure-Rust **Symphonia** decoding (with optional `claxon`/`minimp3`/`lewton`/`hound`), supports headless playback-free decoding (`default-features = false, features = ["symphonia-all"]`), and requires hardware `f32` + ≥32-bit atomics ([lib.rs/crates/rodio](https://lib.rs/crates/rodio)). However, Rodio deliberately omits lock-free node DSP graphs, sample-accurate musical beat clocks, and rollback audio-slip synthesis.

**Bottom Line for ROC Arcade (`#28437`) & `id`**:

- **Use CPAL `0.18+` as the low-level hardware I/O foundation** (either directly or underneath **Firewheel 0.15** / **Kira `0.12.2`**) to get native PipeWire, 48 kHz defaults, `StreamTrait::now()` A/V sync, Android AAudio (`minSdkVersion >= 26`), and Wasm AudioWorklet.
- **Use Rodio `0.23.0` only for simple SFX/UI feedback, tools, or starter arcade prototypes** where zero-ceremony `Sink` playback beats DSP flexibility.
- **Graduate to Firewheel 0.15 (`bevy_seedling`) or Kira `0.12.2`** for flagship ROC Arcade titles needing real-time-safe mixer graphs, dynamic adaptive music, beat-synced cues, or rollback netcode audio-slip recovery ([Firewheel 0.15 & Bevy Seedling](./firewheel-015-and-bevy-seedling-2025-2026-realtime-safe-rust-audio-graph-cpal-webaudio-wasm-sample-accurate-scheduling-and-vs-kira-miniaudio-and-sdl3-mixer-for-roc-arcade-2026.md), [Easel Rollback & Audio Slip](./easel-dec-2026-100pct-incremental-rollback-netcode-exponential-flattening-audio-slip-and-language-level-determinism-vs-ggrs-for-roc-arcade-2026.md)).

---

## 2. 2025–2026 Release Milestones (`cpal 0.17`–`0.18.2` & `rodio 0.21`–`0.23.0`)

| Crate / Version               | Date           | Key Changes & Breaking Migrations                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| ----------------------------- | -------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`rodio 0.21.1`**            | Jul 14, 2025   | Major API modernization with dedicated upgrade guide; Symphonia default decoding ([lib.rs/crates/rodio](https://lib.rs/crates/rodio)).                                                                                                                                                                                                                                                                                                                                                                                                         |
| **`cpal 0.17.0` – `0.17.1`**  | Early–Apr 2026 | `SampleRate` → `u32` alias; `Device::id()`/`description()` replacing `Device::name()`; `Stream: Send` on macOS (not `Clone`); `BufferSize::Default` honors host/PipeWire quantum; `BufferSize::Fixed` uses ALSA `set_buffer_size_near()` & strict JACK match; Android AAudio (`minSdkVersion >= 26`); hybrid ALSA enumeration & `wasm-bindgen` fixes ([CPAL UPGRADING.md](https://github.com/RustAudio/cpal/blob/master/UPGRADING.md), [xue_hua_audio](https://pub.dev/packages/xue_hua_audio/versions/1.0.9/changelog)).                      |
| **`rodio 0.22.1` – `0.22.2`** | Feb–Mar 2026   | Adopted by Bevy `0.19` alongside `cpal 0.17`; headless decoder-only builds (`default-features = false`) ([Bevy 0.19 Migration](https://bevy.org/learn/migration-guides/0-18-to-0-19/)).                                                                                                                                                                                                                                                                                                                                                        |
| **`cpal 0.18.0` – `0.18.2`**  | Jun 2026+      | **Native PipeWire & PulseAudio** backends; **48 kHz default**; **`StreamTrait::now()`** A/V sync clock; explicit `start()`/`pause()`/`stop()` lifecycle (no auto-start on ALSA/CoreAudio/JACK); WASAPI auto-rerouting & `FriendlyName`; unified `e.kind()` errors; `StreamConfig: Copy`; Wasm browser input streams; `custom` backend feature ([CPAL 0.18 Release](https://www.reddit.com/r/rust/comments/1tzhn42/cpal_018_is_out_native_pipewire_pulseaudio/), [cpal 0.18.2 Docs.rs](https://docs.rs/crate/cpal/latest/source/UPGRADING.md)). |
| **`rodio 0.23.0`**            | Oct 11, 2026   | Current stable `rodio` release adopted across late-2026 Rust desktop/TUI apps (`halloy`, `tgt`, `chess-tui`) ([lib.rs/crates/rodio](https://lib.rs/crates/rodio)).                                                                                                                                                                                                                                                                                                                                                                             |

---

## 3. Architecture, Platform Implications & Failure Modes

### 3.1 Cross-Platform, Android & Wasm Behavior

- **Linux (PipeWire vs. ALSA Cross-Compilation)**: Prior to `cpal 0.18`, Linux builds required `libasound2-dev` (`alsa-lib-devel`), making `aarch64` cross-compilation and Nix sandboxing brittle, while hardcoded ALSA buffers clashed with PipeWire's quantum. `cpal 0.17` honored PipeWire's quantum via `BufferSize::Default`, and `cpal 0.18` introduced native PipeWire/PulseAudio backends with default-device hot-swap monitoring.
- **Android (`minSdkVersion >= 26` AAudio)**: `cpal 0.17+` targets Android **AAudio** (`minSdkVersion 26+`), giving lower latency than legacy OpenSL ES without needing a separate C++ Oboe wrapper—though games targeting older Android devices or requiring Oboe's device-quirk workarounds should still compare against [miniaudio 0.11.22–0.11.26](./miniaudio-01122-to-01126-split-c-header-aaudio-audioworklet-and-ring-buffer-safety-2026.md) and [OpenAL Soft 1.24–1.25.2](./openal-soft-124-to-1252-2025-2026-cpp20-xml-abi-sdl3-backend-android-16kb-oboe-and-lgpl2-boundary-vs-firewheel-kira-miniaudio-and-sdl3-mixer-for-roc-arcade-2026.md).
- **WebAssembly (`wasm32-unknown-unknown`)**: CPAL supports WebAudio and `AudioWorklet` (`audioworklet-beep` example) plus browser microphone input in `0.18`, while `rodio` remains subject to browser autoplay gesture policies and single-threaded AudioWorklet memory constraints when decoding compressed formats (prefer pre-decoded PCM or lightweight chiptune synths for Wasm arcade titles).

### 3.2 Failure Modes & Migration Gotchas

1. **Silent Streams After `cpal 0.18` Upgrade**: ALSA, CoreAudio, and JACK previously auto-started streams on creation; forgetting an explicit `stream.start()` (or deprecated `play()`) after upgrading to `0.18` produces silent callbacks with zero error.
2. **Host-Default Underruns (`BufferSize::Default`)**: Because `cpal 0.17+` defers buffer sizing to the host OS, misconfigured Linux/Windows devices can cause underruns or unexpected latency; latency-sensitive arcade titles should explicitly negotiate `BufferSize::Fixed(frames)` (falling back gracefully on JACK, which requires exact server buffer matching).
3. **Real-Time Safety Ceiling in Rodio**: Rodio's convenience `Sink` and dynamic `Source` trait-object composition can allocate or lock on the audio path if misused; avoid Rodio for high-voice-count procedural synthesis or strict zero-allocation DSP loops.

---

## 4. Comparison: Rodio `0.23` + CPAL `0.18` vs. Firewheel `0.15`, Kira `0.12.2` & miniaudio

| Dimension                  | Rodio `0.23.0` (+ CPAL `0.18.2`)                  | Firewheel `0.15` (`bevy_seedling`)                 | Kira `0.12.2` (CPAL backend)                    | miniaudio `0.11.26` (C)                                  |
| -------------------------- | ------------------------------------------------- | -------------------------------------------------- | ----------------------------------------------- | -------------------------------------------------------- |
| **Language & License**     | Pure Rust (`MIT/Apache-2.0`)                      | Pure Rust (`MIT/Apache-2.0`)                       | Pure Rust (`MIT/Apache-2.0`)                    | Single-file/split C (`MIT-0`/Public Domain)              |
| **Audio Architecture**     | Simple `Sink` / `Source` iterator mixer           | Real-time-safe lock-free **DSP node graph**        | Mixer tracks, tweening, **musical beat clocks** | Low-level device I/O + high-level `ma_engine` node graph |
| **A/V & Rhythm Sync**      | `cpal 0.18` `StreamTrait::now()` (raw clock)      | Sample-accurate graph scheduling                   | First-class beat clocks & quantized triggers    | Node-graph clocks & custom callbacks                     |
| **Best Fit in ROC Arcade** | Starter prototypes, UI/tool chimes, simple 2D SFX | **Flagship Bevy/Rust arcade DSP & spatial mixing** | **Rhythm/music-driven & chiptune-hybrid games** | C/Zig/Roc native hosts needing zero-Rust-dep audio       |

Cross-references in this catalog:

- [Firewheel 0.15 & Bevy Seedling vs. Kira, miniaudio & SDL3_mixer](./firewheel-015-and-bevy-seedling-2025-2026-realtime-safe-rust-audio-graph-cpal-webaudio-wasm-sample-accurate-scheduling-and-vs-kira-miniaudio-and-sdl3-mixer-for-roc-arcade-2026.md)
- [miniaudio 0.11.22–0.11.26 (Split C Header, AAudio, AudioWorklet & Ring-Buffer Safety)](./miniaudio-01122-to-01126-split-c-header-aaudio-audioworklet-and-ring-buffer-safety-2026.md)
- [FamiStudio 4.5.5 NES Sound Engine vs. Furnace Tracker & Kira for ROC Arcade Chiptune](./famistudio-455-nes-sound-engine-vs-furnace-tracker-and-kira-for-roc-arcade-chiptune-2026.md)
- [Easel (Dec 2026) 100% Incremental Rollback Netcode & Audio Slip vs. GGRS](./easel-dec-2026-100pct-incremental-rollback-netcode-exponential-flattening-audio-slip-and-language-level-determinism-vs-ggrs-for-roc-arcade-2026.md)
- [OpenAL Soft 1.24–1.25.2 (SDL3 Backend, Android 16 KB Oboe & LGPL-2 Boundary)](./openal-soft-124-to-1252-2025-2026-cpp20-xml-abi-sdl3-backend-android-16kb-oboe-and-lgpl2-boundary-vs-firewheel-kira-miniaudio-and-sdl3-mixer-for-roc-arcade-2026.md)

---

## 5. Concrete Recommendations for ROC Arcade (`#28437`) & `id`

1. **Standardize ROC Arcade Rust Audio Tiers**:
   - **Tier 0 (Prototypes, Launcher UI, CLI Tools)**: **Rodio `0.23.0`** (with `default-features = false` + Symphonia for asset tools, or full `cpal` playback for simple UI chimes).
   - **Tier 1 (Flagship Rust/Bevy Arcade Titles)**: **Firewheel 0.15** or **Kira `0.12.2`** backed by **CPAL `0.18.2+`**, leveraging **48 kHz** default output, native **PipeWire** hot-swap on Linux desktops/cabinets, and **`StreamTrait::now()`** to drive rhythm-game timing and rollback audio-slip alignment.
2. **Android & Wasm Guardrails**: Pin `minSdkVersion >= 26` for Android AAudio via `cpal`, test `BufferSize::Fixed` fallback behavior on Linux/JACK/PipeWire cabinets, and pre-decode short arcade SFX to PCM on Wasm to avoid main-thread/AudioWorklet decode stalls.

---

## 6. Primary Sources

- [lib.rs: Rodio (`0.23.0` Oct 11, 2026, `0.22.2`, `0.21.1`, Symphonia, MSRV & ALSA Cross-Compile)](https://lib.rs/crates/rodio)
- [CPAL Upstream `UPGRADING.md` (`0.16` → `0.17` → `0.18`: `SampleRate`, `Device::id()`, `BufferSize::Default`, `start()`/`stop()`)](https://github.com/RustAudio/cpal/blob/master/UPGRADING.md)
- [CPAL `0.18.2` Docs.rs `UPGRADING.md`](https://docs.rs/crate/cpal/latest/source/UPGRADING.md)
- [CPAL `0.18` Release Announcement (Native PipeWire & PulseAudio, 48 kHz Default, `StreamTrait::now()`, Wasm Input, Jun 7, 2026)](https://www.reddit.com/r/rust/comments/1tzhn42/cpal_018_is_out_native_pipewire_pulseaudio/)
- [lib.rs: CPAL (`audioworklet-beep` & `custom` Backend Feature)](https://lib.rs/crates/cpal)
- [Bevy `0.18` → `0.19` Migration Guide (`rodio 0.22` & `cpal 0.17`)](https://bevy.org/learn/migration-guides/0-18-to-0-19/)
- [lib.rs: `lotus_engine` (`kira 0.12.2` Ecosystem Reference, Aug 2026)](https://lib.rs/crates/lotus_engine)
- [`xue_hua_audio` Changelog (Android `minSdkVersion 26` for `rodio`/`cpal 0.17` AAudio, Sep 2026)](https://pub.dev/packages/xue_hua_audio/versions/1.0.9/changelog)
