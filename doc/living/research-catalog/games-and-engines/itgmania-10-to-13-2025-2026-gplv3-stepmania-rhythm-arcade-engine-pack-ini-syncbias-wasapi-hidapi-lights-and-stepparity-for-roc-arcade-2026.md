---
title: "ITGmania v1.0.0–v1.3.0 (2025–2026): GPLv3 StepMania Rhythm Arcade Engine, Pack.ini SyncBias, WASAPI Audio Clock, hidapi Cabinet Lights, and StepParity for ROC Arcade"
category: "games-and-engines"
lane: "research-library-lane1"
batch: "research-library-lane1-b090-v1"
status: "active"
last_verified: "2026-12-25"
refs:
  - "#20785"
  - "#28437"
---

# ITGmania `v1.0.0`–`v1.3.0` (2025–2026): GPLv3 StepMania Rhythm Arcade Engine, `Pack.ini` `SyncBias`, WASAPI Audio Clock, `hidapi` Cabinet Lights, and `StepParity` for ROC Arcade

## Executive Summary

[ITGmania](https://github.com/itgmania/itgmania) is an actively maintained C++ (`88.9%`) and Lua (`4.6%`) fork of StepMania 5.1 (37,508 commits, 151 contributors) focused on four-panel dance arcade cabinets, tournament play, and high-precision timing. Between `v1.0.0` (March 12, 2025) and `v1.3.0` (June 30, 2026), ITGmania executed a major architectural cleanup: relicensing the engine and bundled Simply Love theme to **GPL-3.0-or-later**, codifying pack-level timing metadata in **`Pack.ini`** (`SyncOffset` / `SyncBias` `NULL` vs. `ITG` 9ms), discovering and mitigating OS audio-clock drift via **`SoundPreferredSampleRate`** and a new **WASAPI** Windows backend, moving **StepParity** chart tech analysis and `.sm`/`.ssc` parsing out of Lua into C++, adding native **`hidapi`** arcade cabinet I/O and reactive threaded lights, and replacing legacy `libpng`/`libjpeg` submodules with **`stb`** ([ITGmania Releases](https://github.com/itgmania/itgmania/releases)).

For **ROC Arcade (`#28437`)**, ITGmania is a high-value **specification and systems-engineering reference**, not a code dependency. Its **GPLv3** copyleft license creates a strict clean-room boundary for permissive (MIT/Apache-2.0) ROC Arcade hosts, but its hard-won operational lessons—declaratively encoding historical timing bias per content pack, locking audio output sample rates to hardware clocks, separating high-frequency cabinet I/O and LED/lights threads from frame rendering, and moving static chart/level analysis out of user-facing scripting runtimes—translate directly into ROC Arcade platform contracts.

---

## Licensing & Clean-Room Boundary for ROC Arcade

In `v1.0.0` (March 12, 2025), ITGmania relicensed the engine and its bundled **Simply Love** theme under **GPL-3.0-or-later** (`LICENSE` switched to GPL-3.0, with MAD and FFmpeg codecs also under GPL) ([ITGmania Releases](https://github.com/itgmania/itgmania/releases); [ITGmania Repository](https://github.com/itgmania/itgmania)). Bundled content carries distinct terms: the included `StepMania 5` songs are Creative Commons Non-Commercial (`CC-NC`), while the `Club Fantastic` songs retain their original copyright with a free grant for personal, public, tournament, and broadcast play.

- **ROC Arcade boundary**: Do **not** vendor, statically link, or copy C++/Lua source from ITGmania into MIT/Apache-2.0 ROC Arcade host binaries or themes.
- **What ROC Arcade can adopt cleanly**: Data-format conventions (`Pack.ini` schema concepts, declarative `.sm`/`.ssc` chart/timing metadata), audio-clock synchronization invariants, HID cabinet I/O isolation patterns, and early-hit judgment window semantics.

---

## Release Arc (`v0.7.0` → `v1.3.0`, 2023–2026)

| Release               | Date              | Headline Engine, Audio, I/O, and Tooling Changes                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| :-------------------- | :---------------- | :-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`v0.7.0`**          | 2023              | Early trigger window mechanics: early Decent/Way-Off hits deduct life immediately while keeping the arrow hittable for score until a Great+ hit or finalization, preventing cascading "way-off towers" (similar to IIDX Early Poor).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| **`v1.0.0`–`v1.0.2`** | Mar 2025          | Relicensed engine + Simply Love to **GPLv3+**; introduced **`Pack.ini`** (`Version=1`, case-sensitive) with **`SyncOffset` / `SyncBias`** (`NULL` vs. `ITG` 9ms), `SortTitle`, `Series`, `Year`, and `Banner` (including video banners); moved `.sm`/`.ssc` parsing and **StepParity** tech analysis from Lua into C++; added P1+P2 Practice Mode; offloaded video rendering to a dedicated thread; embedded `libusb` on Linux with deterministic `InputDeviceOrder` + hotplugging; shifted Windows audio default advice from `WaveOut` to `DirectSound-sw`; added cabinet bookkeeping screen, per-player cabinet light disable, `SextetStream` Windows fix, and experimental `MaxNps` + `GroovestatsHash` caching.                                                                                                                                                                                                                                                                     |
| **`v1.1.0`**          | Jun 23, 2025      | Stamina RPG 9 release; major sync discovery—explicitly setting **`SoundPreferredSampleRate`** (e.g., `48,000 Hz` on modern Windows audio hardware) to match the OS device rate eliminates most music drift/lag; added **`hidapi`** support for cross-platform arcade hardware drivers; began `RString` → `std::string` C++ modernization.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| **`v1.2.0`–`v1.2.1`** | Mar 19 & 27, 2026 | **Parallel song loading** for large libraries; **HTTP/WebSocket worker threads** (with WebSocket queue throttling in `v1.2.1`) for experimental Online Lobbies & Twitch chat; built-in **Lua debugger server**; `NoteSkin` `variants/` subfolder; native HID drivers (**Pump LXIO, STAC2, Fusion, Game Pad Board, Minimaid HID lights, Threaded Lights**); macOS **`NSEvent`** keyboard input driver (removing macOS Input Monitoring permission requirement), VSync fix, single-bundle `ITGmania.app`, and unified `~/Library/Application Support/ITGmania` path; timing tag precision upgraded from **3 digits to 6 digits**; fixed `#FAKES` in `StepParity` with bitmask/graph optimization; fixed thread-safety races in `SetCheckpoint`, `ImageCache`, `FilenameDB`, `RageSurfaceUtils`, and `SongCacheIndex`; removed `RageSoundDriver_WDMKS`; AArch64 Unix crash backtraces; completed `RString` → `std::string` + CI `clang-format`; `v1.2.1` fixed broken USB profile loading. |
| **`v1.3.0`**          | Jun 30, 2026      | Stamina RPG 10 release (commit `8a3bf88`); engine-level **Couples/Routine** support; **`Pack.ini` `Version=2`** with `SeriesBanner` and `SORT_SERIES` parent-section music wheel grouping; **WASAPI** Windows audio driver; **`TickHolds`** metric (5/10-panel modes); exposed note annotation data to Lua + `ScrollSong` Lua command; removed `RageSoundPosMap`; replaced `libpng`/`libjpeg` submodules with **`stb`**; removed dead VSync code; human-readable local profile folder names; unsigned Linux, macOS (Intel/M1, requiring `xattr -dr com.apple.quarantine`), and Windows builds (~130–158 MB `no-songs`, ~426–454 MB with bundled songs).                                                                                                                                                                                                                                                                                                                                 |

Source: [ITGmania Releases (`v0.7.0`–`v1.3.0`)](https://github.com/itgmania/itgmania/releases).

---

## Key Technical Deep Dives

### 1. Declarative Timing Bias Metadata (`Pack.ini` `SyncBias` & 6-Digit Timing Precision)

A classic pitfall in rhythm arcade ecosystems is implicit content bias: legacy _In The Groove_ (ITG) cabinets exhibited a ~9ms audio/visual sync bias, causing two decades of community stepcharts to be authored with baked-in offsets that conflicted with zero-offset (`NULL`) charts. Rather than forcing chart authors to rewrite files or players to retune global offsets between songs, ITGmania `v1.0.0` introduced a case-sensitive pack manifest (`Pack.ini`, `Version=1`, bumped to `Version=2` in `v1.3.0` for `SeriesBanner` and `SORT_SERIES` wheel grouping) carrying explicit `SyncOffset` / `SyncBias` (`NULL` vs. `ITG`) metadata ([ITGmania Releases](https://github.com/itgmania/itgmania/releases)). In `v1.2.0`, ITGmania also expanded timing tag precision from **3 digits to 6 digits**, eliminating cumulative drift on long marathon/stamina charts.

- **ROC Arcade takeaway**: Any ROC Arcade cartridge or content-pack manifest that carries timed audio/chart assets should declare an explicit timing-origin/bias enum and store beat/timing anchors at microsecond or fixed-point precision (at least 6 decimal places if serialized in text) so legacy and modern packs coexist without manual global-offset toggling.

### 2. Audio Clock Drift Mitigation (`SoundPreferredSampleRate`, WASAPI, and Removing `RageSoundPosMap`)

ITGmania's `v1.0.0` → `v1.3.0` audio trajectory highlights how host audio resampling breaks rhythm-game determinism:

1. In `v1.0.0`, ITGmania steered Windows operators away from `WaveOut` toward `DirectSound-sw`.
2. In `v1.1.0`, contributors identified that matching **`SoundPreferredSampleRate`** directly to the OS audio endpoint (typically `48,000 Hz` on modern Windows hardware) eliminates most music-to-chart drift caused by implicit OS sample-rate conversion.
3. In `v1.2.0`, legacy `RageSoundDriver_WDMKS` was removed.
4. In `v1.3.0`, ITGmania shipped a **WASAPI** audio driver for lower Windows latency and deleted `RageSoundPosMap`, simplifying playback-position tracking ([ITGmania Releases](https://github.com/itgmania/itgmania/releases)).

This complements ROC Arcade's existing audio-clock and low-latency backend research in [Kira Rust Audio Clocks](./kira-rust-expressive-game-audio-clocks-tweens-mixer-and-wasm-limits-2026.md) and [miniaudio AAudio/AudioWorklet Ring-Buffer Safety](./miniaudio-01122-to-01126-split-c-header-aaudio-audioworklet-and-ring-buffer-safety-2026.md).

### 3. Cross-Platform Arcade Hardware I/O (`hidapi`, `libusb`, `NSEvent`, and Threaded Lights)

Arcade cabinets combine high-polling-rate pad/button inputs with reactive cabinet LEDs and marquee lights. ITGmania's `v1.0.0`–`v1.2.0` I/O architecture evolved toward deterministic, permission-friendly, threaded hardware access:

- **Linux USB determinism (`v1.0.0`)**: Embedded `libusb` with explicit `InputDeviceOrder` and USB hotplugging so pad assignments do not shuffle across reboots.
- **Cross-platform HID (`v1.1.0`–`v1.2.0`)**: Adopted `hidapi` and added native drivers for **Pump LXIO, STAC2, Fusion, Game Pad Board, and Minimaid HID lights**, alongside **Threaded Lights** so menu/gameplay lighting updates never stall the render loop.
- **macOS input hygiene (`v1.2.0`)**: Replaced legacy keyboard capture with an **`NSEvent`** driver that no longer requires macOS Input Monitoring privacy permissions, and consolidated macOS distribution into a single `ITGmania.app` bundle using `~/Library/Application Support/ITGmania`.

For ROC Arcade's 1-frame cabinet I/O contract—compare [exA-Arcadia & JVS/JAMMA 1-Frame I/O Standards](./exa-arcadia-and-jvs-jamma-arcade-hardware-standards-2025-2026-1-frame-io-4-slot-cartridges-and-60hz-cabinet-contracts-2026.md) and [Arcade Input-to-Photon Latency Budget for ROC Arcade](./arcade-input-to-photon-latency-budget-for-roc-arcade.md)—separating non-blocking cabinet lighting output onto a dedicated worker thread while keeping input polling deterministic by hardware device path is a direct architectural pattern to standardize.

### 4. Engine-Side Static Analysis (`StepParity`), Parallel Loading, and Thread-Safety Hardening

Historically, StepMania themes like Simply Love ran expensive `.sm`/`.ssc` parsing and foot-parity/tech analysis inside Lua, causing UI hitches when browsing large song libraries. ITGmania moved both chart parsing and **StepParity** graph/bitmask tech analysis into C++ (`v1.0.0`, optimized with `#FAKES` fixes in `v1.2.0`, and exposed as read-only note annotations to Lua in `v1.3.0`; see the [Step Annotation writeup](https://mjvotaw.github.io/posts/step-annotation/step-annotations/) linked from `v1.0.0`) ([ITGmania Releases](https://github.com/itgmania/itgmania/releases)).

In parallel, `v1.2.0` introduced **parallel song loading** and **HTTP/WebSocket worker threads** (with queue throttling in `v1.2.1`), which surfaced latent thread-safety bugs in `SetCheckpoint`, `ImageCache`, `FilenameDB`, `RageSurfaceUtils`, and `SongCacheIndex`. Removing `libpng`/`libjpeg` submodules in favor of `stb` (`v1.3.0`) and migrating `RString` → `std::string` (`v1.1.0`–`v1.2.0`) further shrank build complexity and C++ technical debt.

- **ROC Arcade takeaway**: Keep pure-Roc game modules focused on gameplay state transitions and rendering commands, while hosting heavy asset indexing, chart/level graph analysis, video decoding, and WebSocket/lobby I/O on bounded host worker threads—mirroring the clean host/script split analyzed for fighting engines in [IKEMEN GO v1.0.0 for ROC Arcade](./ikemen-go-v10-2026-mit-fighting-arcade-engine-zss-lua-vulkan-rollback-netplay-and-android-for-roc-arcade-2026.md).

### 5. Early-Trigger Judgment Windows & Stamina/Tournament UX

ITGmania `v0.7.0` refined early judgment handling so early Decent/Way-Off inputs deduct life immediately without consuming the target arrow for scoring until a Great+ hit or window finalization, eliminating cascading "way-off towers" during fast streams. Combined with `v1.0.0` P1+P2 Practice Mode, `v1.3.0` engine-level Couples/Routine support, `TickHolds` (5/10-panel), and `GroovestatsHash` + `MaxNps` caching, ITGmania demonstrates that **deterministic chart hashing** and **reproducible practice/tournament modes** are first-class engine primitives rather than theme afterthoughts.

---

## Actionable Recommendations for ROC Arcade (`#28437`)

1. **Standardize a Rhythm & Audio-Clock Host Contract**: Require ROC Arcade audio hosts (Windows WASAPI, Linux ALSA/PipeWire, macOS CoreAudio, Android AAudio) to expose the active hardware sample rate and buffer period to games, avoiding implicit OS resampling drift and allowing per-pack declarative `sync_bias_ms` metadata.
2. **Isolate Cabinet Lights / Haptics on a Bounded Output Thread**: Model cabinet LED/marquee/haptic outputs as a decoupled, droppable-frame state channel (analogous to ITGmania's `Threaded Lights` + `hidapi` drivers) so slow USB HID writes can never block the 60Hz/120Hz simulation or input poll loop.
3. **Adopt Deterministic Content Hashing & Host-Side Static Analysis**: Provide a host-level content hash (e.g., BLAKE3 over normalized chart/level data) and optional pre-computed metadata cache so ROC Arcade cartridges can verify leaderboard/replay integrity without running heavy parsers in per-frame game code.
4. **Preserve Strict License Hygiene**: Keep all ROC Arcade rhythm-engine prototypes MIT/Apache-2.0 clean-room implementations informed only by public file format specifications (`.sm`/`.ssc`, `Pack.ini`) and timing/audio principles—never copying GPLv3 ITGmania source.

---

## Related Research Catalog Entries

- [Arcade Input-to-Photon Latency Budget for ROC Arcade](./arcade-input-to-photon-latency-budget-for-roc-arcade.md)
- [exA-Arcadia and JVS/JAMMA Arcade Hardware Standards (2025–2026)](./exa-arcadia-and-jvs-jamma-arcade-hardware-standards-2025-2026-1-frame-io-4-slot-cartridges-and-60hz-cabinet-contracts-2026.md)
- [Kira: Rust Expressive Game Audio Clocks, Tweens, Mixer, and WASM Limits (2026)](./kira-rust-expressive-game-audio-clocks-tweens-mixer-and-wasm-limits-2026.md)
- [miniaudio 0.11.22 to 0.11.26: Split C Header, AAudio/AudioWorklet, and Ring-Buffer Safety (2026)](./miniaudio-01122-to-01126-split-c-header-aaudio-audioworklet-and-ring-buffer-safety-2026.md)
- [IKEMEN GO v1.0.0 (2026): MIT Fighting Arcade Engine, ZSS/Lua, Vulkan, Rollback Netplay, and Android for ROC Arcade](./ikemen-go-v10-2026-mit-fighting-arcade-engine-zss-lua-vulkan-rollback-netplay-and-android-for-roc-arcade-2026.md)

## Primary Sources

- [ITGmania GitHub Repository (`itgmania/itgmania`)](https://github.com/itgmania/itgmania)
- [ITGmania GitHub Releases (`v0.7.0`–`v1.3.0`)](https://github.com/itgmania/itgmania/releases)
- [Step Annotation / StepParity Technical Writeup (linked from `v1.0.0` release notes)](https://mjvotaw.github.io/posts/step-annotation/step-annotations/)
