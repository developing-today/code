# OpenMPT 1.32 & `libopenmpt` 0.8.0–0.8.11 (2025–2026): BSD-3-Clause Tracker PCM Decoding, Wasm/Android Builds, Security Hardening & Trade-Offs vs. Furnace, FamiStudio, and Kira for ROC Arcade

- **Lane**: Research Library Lane 1 — Games & Engines (`doc/living/research-catalog/games-and-engines/`)
- **Status**: Starter draft (verified against primary OpenMPT / `libopenmpt` releases and security advisories through December 28, 2026)
- **Tracking**: Refs #20785, #28437
- **Last Verified**: 2026-12-28

## Executive Summary

**OpenMPT** (Open ModPlug Tracker) and its shared-codebase decoding library **`libopenmpt`** provide a mature, **BSD-3-Clause** ("New BSD License") authoring and playback stack for classic and extended sample-based tracker modules (`.mod`, `.xm`, `.s3m`, `.it`, `.mptm`, `.mo3`, plus dozens of retro computer/console module formats). Between May 2025 and December 2026, the project shipped **`OpenMPT 1.32.01.00`** through **`1.32.13.00`** (Dec 19, 2026), **`libopenmpt 0.8.0`** through **`0.8.11`** (Dec 20, 2026), and **`libopenmpt-modplug 0.8.9.2-openmpt1`** (Nov 15, 2026).

For the **ROC Arcade Catalog (`#28437`)**, `libopenmpt` fills a distinct gap between hardware-chip chiptune trackers (**Furnace Tracker**, **FamiStudio**) and general-purpose streamed audio mixers (**Kira**, **Firewheel**, **miniaudio**, **SDL3_mixer**): it delivers **tens-of-kilobytes soundtrack assets** with pull-based software PCM rendering, permissive **BSD-3-Clause** licensing (avoiding Furnace's GPLv2/GPLv3 copyleft boundary), and first-class **WebAssembly/Emscripten** and **Android `ndk-build`** support. At the same time, its 2025–2026 security cadence (`0.8.2`, `0.8.5`, `0.8.6`, `0.8.9`/`GHSA-fxf7-wc37-p2cx`, `0.8.10`, and `0.8.11`) proves that decoding untrusted community tracker modules requires strict version pinning (`>= 0.8.11`) and format-surface hardening (or Wasm sandboxing) in any ROC Arcade host.

## 1. Architecture & Historical Evolution

OpenMPT descends from Olivier Lapicque's ModPlug Tracker (1997; open-sourced January 2004). Originally GPL-2.0-or-later, OpenMPT relicensed to permissive **BSD-3-Clause** in May 2009 (`v1.17.02.53`). To eliminate the chronic drift that plagued older `libmodplug` forks, **`libopenmpt`** is developed inside the exact same source repository as OpenMPT, sharing the canonical playback engine and exposing both a C ABI (`libopenmpt.h`) and a C++17+ API (`libopenmpt.hpp`).

Key architectural characteristics:

- **Pull-Based Software PCM Decoding**: Hosts feed module bytes into `openmpt_module_create_from_memory2` and pull decoded PCM frames via `openmpt_module_read*` variants (mono, stereo, quad, interleaved float/int16), allowing seamless switching between read variants and direct integration into any host audio callback (`miniaudio`, `SDL3_mixer`, `Firewheel`, `Kira`, or WebAudio `AudioWorklet`).
- **Format Breadth & Channel Ceiling (`0.8.0`)**: `libopenmpt 0.8.0` (May 31, 2025) raised the pattern channel limit from 127 to **192** for supported formats, added MED synthesized/hybrid instrument support, and expanded legacy retro format coverage (`PUMA`, `FTM`, `FC`/`FC13`/`FC14`/`SMOD`, `GMC`, `CBA`, `RTM`, `IMS`, `ChipTracker`, `TCB`, `ETX`, `UNIC`).
- **Accurate Mid-Song Seeking**: `0.8.0` switched `ctl seek.sync_samples` to default to `1`, synchronizing active samples when seeking—critical for arcade loop-point jumps, pause/resume, or replay-scrubbing—and `0.8.10` fixed volume-column portamento effect memory retention across seeks.
- **Drop-In `libmodplug` Replacement**: `libopenmpt-modplug` (`0.8.9.2-openmpt1`, Nov 15, 2026) provides ABI/API compatibility for legacy engines still linked against unmaintained `libmodplug`.

## 2. 2025–2026 Release & Security Cadence (`0.8.0` to `0.8.11`)

Because tracker formats are complex, historically underspecified binary containers, `libopenmpt` maintains five concurrent security-supported branches (`0.8.x`, `0.7.x`, `0.6.x`, `0.5.x`, `0.4.x` plus `0.9` SVN trunk). The 2025–2026 security history directly informs ROC Arcade's untrusted-cartridge threat model:

| Release               | Date            | Security / Stability Highlights                                                                                                                                                                                                          | Relevance to Untrusted Cartridges                                              |
| :-------------------- | :-------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------- |
| **`0.8.0`**           | 2025-05-31      | 192 channels, 11 new retro formats, C++ API enabled by default for Emscripten, `seek.sync_samples=1`, Emscripten `>= 3.1.51` floor                                                                                                       | Baseline for modern Wasm/Android builds                                        |
| **`0.8.2`**           | 2025-07-19      | Fixed out-of-bounds sample read on reverse playback + offset past sample loop (`r23711`); fixed pre-C++20 UB left-shifting negative ints                                                                                                 | Closes OOB read in malformed sample-loop offsets                               |
| **`0.8.5` / `0.8.6`** | 2026-03-22 / 24 | Fixed additional reverse-playback + offset OOB sample read (`r25042`); `0.8.6` fixed incomplete patch regression on short looped ("chip") samples (`r25084`)                                                                             | Demonstrates edge-case fragility on chip-looped samples                        |
| **`0.8.9`**           | 2026-08-19      | **[`GHSA-fxf7-wc37-p2cx`](https://github.com/OpenMPT/openmpt/security/advisories/GHSA-fxf7-wc37-p2cx)**: heap OOB write in SymMOD WAV IMA ADPCM samples (`r25623`/`r25645`) and heap OOB read in MPTM custom tunings (`r25609`/`r25615`) | High-severity memory corruption if loading unvetted SymMOD/MPTM files natively |
| **`0.8.10`**          | 2026-10-31      | SymMOD division-by-zero on 0-frame IMA ADPCM WAV; SymMOD `fact` chunk excessive memory allocation fix; seeking portamento memory fix                                                                                                     | Prevents DoS/OOM from crafted SymMOD headers                                   |
| **`0.8.11`**          | 2026-12-20      | **MO3 security fix**: shared OGG sample headers when built with `libvorbis` could trigger a 1-element vector OOB read                                                                                                                    | **Minimum required version floor** for any native or Nix-packaged host         |

On the authoring side, **`OpenMPT 1.32.13.00`** (Dec 19, 2026) ships unified Windows installers and portable archives for `x86` (SSE2), `amd64`, `ARM`, and `ARM64` (Windows 7 SP1+ or Wine 1.8+), keeping tracker authoring accessible on Linux/macOS dev machines via Wine.

## 3. Cross-Platform, Wasm & Android Implications

- **WebAssembly / Emscripten**: Official releases publish prebuilt WebAssembly/JavaScript developer tarballs (`libopenmpt-0.8.10+release.dev.js.tar.gz` etc.), and `0.8.0` enabled the C++ API by default on Emscripten while dropping Emscripten `< 3.1.51` (`EMSCRIPTEN_PORTS=1` requires `>= 3.1.54`). Running `libopenmpt` inside a Wasm `AudioWorklet` or guest sandbox naturally isolates C++ parser vulnerabilities from the native host process.
- **Android (`ndk-build`)**: Upstream explicitly recommends the `Makefile` / Android `ndk-build` path for Android and Wasm targets, requiring a C++17/20/23 compiler (GCC 7+ or Clang 6+). Because `libopenmpt` has zero OS audio-driver dependencies (pure memory-to-PCM decoding), it avoids Android AAudio/Oboe JNI quirks and 16 KB page-size issues when compiled with a modern NDK.
- **Rust / Zig / Roc FFI**: The flat C ABI (`libopenmpt.h`) wraps cleanly via `bindgen` or Zig `@cImport`, making it straightforward to expose a deterministic `decode_pcm(frames)` host effect or cartridge music stream in Roc Arcade without pulling in GPL code.
- **Deterministic Rollback Caveat**: Like most stateful audio synthesizers, `libopenmpt` does not expose a compact native snapshot/deserialize API for arbitrary rollback frames. For rollback netplay, drive music playback from frame-indexed seek/sync points (leveraging `seek.sync_samples=1`) or keep BGM decoupled from lockstep simulation state as outlined in the ROC Arcade audio rewind contract.

## 4. Comparative Matrix: `libopenmpt` vs. ROC Arcade Audio Peers

| Stack                          | License                  | Synthesis / Asset Model                                                      | Cartridge Size               | Wasm / Android Fit                                                   | Best Fit in `developing-today/code`                                                     |
| :----------------------------- | :----------------------- | :--------------------------------------------------------------------------- | :--------------------------- | :------------------------------------------------------------------- | :-------------------------------------------------------------------------------------- |
| **`libopenmpt` (`0.8.11`)**    | **BSD-3-Clause**         | Sample-based tracker modules (`.mod`/`.xm`/`.s3m`/`.it`/`.mptm`) -> pull PCM | Tiny (10–200 KB)             | Official Emscripten/Wasm + Android `ndk-build`                       | Permissive retro/arcade BGM decoding in native/Wasm ROC Arcade hosts                    |
| **Furnace Tracker**            | GPLv2 / GPLv3            | Hardware sound-chip emulation (FM/PSG/wavetable) + VGM/command streams       | Very small (command streams) | C++ cores; GPL boundary restricts static linking in permissive hosts | Authoring chip-authentic arcade OSTs; export VGM/command streams for clean-room players |
| **FamiStudio (`4.5.5`)**       | MIT (sound engine) / MIT | NES/Famicom 2A03 + expansion audio DAW & native sound engine                 | Tiny                         | C#/Avalonia DAW; lightweight runtime export                          | NES-constrained fantasy cartridges                                                      |
| **Kira / Firewheel**           | MIT / Apache-2.0         | Real-time Rust audio graphs, clocks, tweens, streamed/decoded PCM            | Depends on PCM/Ogg assets    | Firewheel targets `cpal` + WebAudio/Wasm; Kira has Wasm caveats      | Host-side audio mixing & clock layer consuming `libopenmpt` PCM streams                 |
| **`miniaudio` / `SDL3_mixer`** | MIT-0 / zlib             | Low-level OS audio backends & mixer graphs                                   | N/A (mixer layer)            | First-class C ABI across desktop, Android, Wasm                      | Output sink for `libopenmpt`'s pull-based PCM frames                                    |

## 5. Recommendations for `developing-today/code` & ROC Arcade (`#28437`)

1. **Adopt `libopenmpt >= 0.8.11` as the Permissive Module-Music Decoder Option**: Its BSD-3-Clause license and clean C ABI make it an ideal optional BGM decoder paired behind a `miniaudio`, `SDL3_mixer`, or `Firewheel` host audio graph—giving ROC Arcade cartridges 16-bit/Amiga/PC-demoscene music in tens of kilobytes without GPL contamination.
2. **Restrict Accepted Module Formats for Untrusted Cartridges**: Notice that 2026's highest-severity `libopenmpt` bugs (`GHSA-fxf7-wc37-p2cx`, `0.8.10`, `0.8.11`) concentrated in exotic/compressed extensions (`SymMOD` IMA ADPCM WAV, `MPTM` custom tunings, `MO3` OGG headers). For untrusted community cartridges, allowlist core formats (`.mod`, `.xm`, `.s3m`, `.it`), build without `libvorbis`/`mpg123` MO3 codecs if unneeded, or run decoding inside a Wasm sandbox.
3. **Nix Packaging & Supply-Chain Floor**: Pin `libopenmpt >= 0.8.11` in any Nix flake/overlay used by ROC Arcade hosts and CI fuzzing harnesses, and verify upstream release hashes.
4. **Decouple BGM from Rollback Snapshots**: Treat `libopenmpt` playback as presentation-layer audio synchronized via beat/position queries rather than serializing full internal mixer state inside rollback snapshots.

## Related Catalog Entries

- [Furnace Tracker 0.6.8–0.7 (2025–2026): Multi-System Arcade Sound Chips, VGM & Command-Stream Audio Pipeline](./furnace-tracker-068-to-07-2025-2026-multi-system-arcade-sound-chips-vgm-and-command-stream-audio-pipeline-2026.md)
- [FamiStudio 4.4–4.5.5 (2025–2026): NES Chiptune DAW, Sound Engine, DPCM Bank Switching, VGM & Android 16 KB](./famistudio-44-to-455-2025-2026-nes-chiptune-daw-sound-engine-dpcm-bank-switching-vgm-and-android-16kb-2026.md)
- [Firewheel 0.1.5 & `bevy_seedling` (2025–2026): Real-Time-Safe Rust Audio Graph vs. Kira, `miniaudio`, and `SDL3_mixer`](./firewheel-015-and-bevy-seedling-2025-2026-realtime-safe-rust-audio-graph-cpal-webaudio-wasm-sample-accurate-scheduling-and-vs-kira-miniaudio-and-sdl3-mixer-for-roc-arcade-2026.md)
- [Kira (Rust) Expressive Game Audio: Clocks, Tweens, Mixer & Wasm Limits (2026)](./kira-rust-expressive-game-audio-clocks-tweens-mixer-and-wasm-limits-2026.md)
- [`miniaudio` 0.11.22–0.11.26: Split C Header, AAudio, AudioWorklet & Ring-Buffer Safety (2026)](./miniaudio-01122-to-01126-split-c-header-aaudio-audioworklet-and-ring-buffer-safety-2026.md)
- [`SDL3_mixer` 3.2.6: Audio Graph Tracks & Memory-Buffer Mixing (2026)](./sdl3-mixer-326-audio-graph-tracks-and-memory-buffer-mixing-2026.md)
- [ROC Arcade Fixed-Point Determinism & Audio Rewind Contract](./roc-arcade-fixed-point-determinism-and-audio-rewind-contract.md)

## Sources

- [OpenMPT Official Download (`1.32.13.00`, Dec 19, 2026; New BSD License)](https://openmpt.org/download)
- [`libopenmpt` Official News & Release Timeline (`0.8.0`–`0.8.11`, `libopenmpt-modplug 0.8.9.2-openmpt1`)](https://lib.openmpt.org/libopenmpt/news/)
- [`libopenmpt` Changelog (`0.8.0`–`0.8.11`)](https://lib.openmpt.org/doc/changelog.html)
- [`libopenmpt` 0.8.0 Release Notes (May 31, 2025)](https://lib.openmpt.org/libopenmpt/2025/05/31/release-0.8.0/)
- [`libopenmpt` Security Updates `0.8.5` (Mar 22, 2026)](https://lib.openmpt.org/libopenmpt/2026/03/22/security-updates-0.8.5-0.7.18-0.6.27-0.5.41-0.4.53/)
- [`libopenmpt` Security Updates `0.8.9` (`GHSA-fxf7-wc37-p2cx`, Aug 19, 2026)](https://lib.openmpt.org/libopenmpt/2026/08/19/security-updates-0.8.9-0.7.21-0.6.30-0.5.44-0.4.56/)
- [`libopenmpt` Security Updates `0.8.10` (Oct 31, 2026)](https://lib.openmpt.org/libopenmpt/2026/10/31/security-updates-0.8.10-0.7.22-0.6.31/)
- [`libopenmpt` Downloads & Supported Build Systems (`0.8.11`, Dec 20, 2026)](https://lib.openmpt.org/libopenmpt/download/)
- [`libopenmpt` C API Documentation (`openmpt_module_read*`)](https://lib.openmpt.org/doc/group__libopenmpt__c.html)
- [Fedora 44 Advisory `FEDORA-2026-a9cff75bc7` (`libopenmpt 0.8.11`, Dec 20, 2026)](https://bodhi.fedoraproject.org/updates/FEDORA-2026-a9cff75bc7)
