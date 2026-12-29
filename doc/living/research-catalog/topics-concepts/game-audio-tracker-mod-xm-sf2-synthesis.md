---
created: 2026-12-21
last-modified: 2026-12-26
revision: 2
---

# Tracker Music (`MOD`/`XM`/`IT`), SoundFonts (`SF2`) & Deterministic Procedural Foley

- **Status:** `Researched / Deep Dive (r2)`
- **Category:** `topic-concept`
- **Lane:** `lane-1 (games-and-engines)`
- **Tracking Issue(s):** `#20785`, `#28437`
- **Related Entries:** [`playdate-pulp-1bit-handheld-architecture.md`](../software-tools/playdate-pulp-1bit-handheld-architecture.md), [`mml-webaudio-chiptune.md`](../software-tools/mml-webaudio-chiptune.md), [`retro-arcade-sound-chips-ym2612-ym2151-nes-apu-synthesis.md`](retro-arcade-sound-chips-ym2612-ym2151-nes-apu-synthesis.md)
- **Last Updated:** `2026-12-26`
- **Next Refresh:** `2027-06-26`

## 1. Executive Summary

Module tracker formats (`.mod`, `.s3m`, `.xm`, `.it`), compact **SoundFont 2 (`SF2`)** wavetable banks, and parametric **procedural foley** (`sfxr`/`jsfxr` oscillators + noise envelopes) deliver loop-seamless, interactive arcade soundtracks in **10–100 KB** instead of multi-megabyte OGG/MP3 streams—an order-of-magnitude advantage for instant-boot browser/Wasm cartridges and constrained handheld targets ([OpenMPT Wiki — Module Formats](https://wiki.openmpt.org/Manual:_Module_formats)). This deep dive compares the four classic tracker formats, evaluates C++/Wasm (`libopenmpt`) vs. pure-Rust (`xmrs`, `rustysynth`) playback engines inside browser **`AudioWorklet`** pipelines, and defines a deterministic audio architecture for **ROC Arcade (`#28437`)**, `id-audio-mml`, and `LaunchpadAudio`.

## 2. Format Evolution & Technical Mechanics

| Format                              | Origin                                                                    | Channels & Samples                                                                                         | Key Capabilities                                                                                      | Determinism & Quirk Pitfalls                                                                                                                                                    |
| :---------------------------------- | :------------------------------------------------------------------------ | :--------------------------------------------------------------------------------------------------------- | :---------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **ProTracker `.mod`**               | Commodore Amiga (`Ultimate SoundTracker` → `NoiseTracker` → `ProTracker`) | 4 hardware channels default (OpenMPT allows up to 99; few players >32); 8-bit PCM samples `<= 128 KB` each | Ultra-simple pattern table (always 64 rows), minimal effect set, tiny payload                         | No stored playback-quirk header—players must guess Amiga (`C-4`–`B-6`, ProTracker quirks) vs. PC mode on load ([OpenMPT Wiki](https://wiki.openmpt.org/Manual:_Module_formats)) |
| **Scream Tracker 3 `.s3m`**         | PC / DOS                                                                  | Multi-channel PCM + Yamaha OPL2 FM synthesis                                                               | Middle-C sample tuning, dedicated volume column, compressed patterns, initial tempo/speed/panning     | Requires OPL2 FM emulation if FM channels are used ([OpenMPT Wiki](https://wiki.openmpt.org/Manual:_Module_formats))                                                            |
| **FastTracker 2 `.xm`**             | PC / DOS                                                                  | Up to 32 channels; 8/16-bit samples + instrument envelopes                                                 | Volume/panning envelopes, multi-sample instruments, compact delta-encoded patterns                    | Subtle linear vs. Amiga frequency slide quirks across replayers                                                                                                                 |
| **Impulse Tracker `.it`**           | PC / DOS                                                                  | Up to 64 channels; 8/16-bit samples + resonant filters                                                     | New Note Actions (NNA), pitch/filter envelopes, optional sample compression                           | Most expressive tracker format, highest replayer complexity                                                                                                                     |
| **SoundFont 2 (`SF2`) + MIDI/MML**  | E-mu / Creative                                                           | Sampled wavetable bank + separate note-event sequence                                                      | Clean separation of instrument bank (shared across games) and tiny note sequences (1–10 KB per track) | Full General MIDI SF2 banks run 2–30 MB; arcade games must use trimmed custom SF2 banks (`100–500 KB`)                                                                          |
| **Procedural Foley (`sfxr`/synth)** | Indie / Chiptune                                                          | 0 bytes of PCM samples; ~32–64 bytes of synth parameters per SFX                                           | Instantaneous jump/laser/explosion/coin SFX with deterministic PRNG pitch/filter modulation           | Requires fixed-point or deterministic float DSP if SFX state feeds back into rollback/replay checksums                                                                          |

## 3. Playback Engines: `libopenmpt` (Wasm) vs. Pure-Rust (`xmrs`) vs. `AudioWorklet`

### 3.1 `libopenmpt` vs. Pure-Rust `xmrs`

- **`libopenmpt` (C++ compiled to Wasm)**: The gold standard for historical playback fidelity across `.mod`, `.s3m`, `.xm`, `.it`, and `.mptm` (including OPL2 FM emulation and dozens of legacy tracker quirks). Trade-off: larger Wasm binary footprint (~1–2 MB uncompressed before brotli/gzip) and a C++/Emscripten FFI boundary.
- **Pure-Rust `xmrs` (`0.15`)**: Separates a format-agnostic `crate::core` data model (`no_std`-compatible core + chip-synthesis instrument primitives) from `crate::tracker` format importers and explicit `PlaybackQuirks` presets (`default-features = false, features = ["std"]` strips legacy tracker quirks completely for clean builds), and defines its own archival `.xmr` chunked container with CBOR wire types and a `LoadReport` detailing any skipped fields ([Docs.rs — `xmrs`](https://docs.rs/xmrs)). Trade-off: far smaller Rust/Wasm footprint and zero C++ toolchain friction, at the cost of less exhaustive historical `.it`/`.s3m` quirk coverage than `libopenmpt`.

### 3.2 Browser `AudioWorklet` + Rust/Wasm Architecture

Running sample synthesis on the main browser thread causes audible crackles whenever layout or GC spikes. Production browser playback executes inside an **`AudioWorkletProcessor`**:

- **Single-Threaded Synchronous Wasm Worklet**: Instantiating a compact `wasm32-unknown-unknown` DSP module synchronously inside the `AudioWorklet` scope writes directly into Web Audio `Float32Array` render quanta (128 samples/quantum) without requiring `SharedArrayBuffer` or cross-origin isolation headers ([`rust-wasm-audioworklet`](https://github.com/PaulBatchelor/rust-wasm-audioworklet)).
- **Multithreaded `wasm-bindgen` Worklet**: Using Rust threads inside `AudioWorklet` requires nightly Rust with `-C target-feature=+atomics,+bulk-memory,+mutable-globals` and COOP/COEP headers ([`wasm-bindgen` Wasm Audio Worklet Guide](https://rustwasm.github.io/docs/wasm-bindgen/examples/wasm-audio-worklet.html)), adding deployment friction on static/embedded web hosts.

## 4. Trade-Offs, Failure Modes & Determinism Constraints

- **Rollback & Step-Back Audio Glitching**: In deterministic rollback/rewind arcade hosts, re-simulating frames must _not_ trigger duplicate SFX or advance tracker playback position multiple times. Separating simulation-emitted **audio commands** (`PlaySfx(id, seed)`, `SetMusicPattern(idx)`) from the real-time `AudioWorklet` mixer (and suppressing audio command dispatch during micro-replay frames) prevents echo bursts.
- **Format Quirk Drift**: Relying on `.mod` files without explicit playback-mode metadata risks subtle pitch/slide differences between OpenMPT and lightweight Rust replayers. Standardizing ROC Arcade authoring on either **clean-profile `.xmr`/`.xm`** or **MML + procedural synth** eliminates ambiguous Amiga/PC quirk guessing.
- **Mobile & Android 16 KB / Latency**: On Android and mobile Web, small `128`-sample worklet buffers keep SFX latency low (`~2.7 ms` at 48 kHz), while avoiding per-quantum heap allocations inside `process()` prevents audio underruns.

## 5. Epistemic Verification Notes

- **Verified Facts**:
  - `.mod` (4 default channels, 8-bit samples `<= 128 KB`, fixed 64 rows, no stored playback-quirk metadata) and `.s3m` (middle-C tuning, volume column, compressed patterns, simultaneous PCM + OPL2 FM synthesis) specifications are verified from [OpenMPT Wiki — Module Formats](https://wiki.openmpt.org/Manual:_Module_formats).
  - `xmrs 0.15` module layout (`crate::core`, `crate::tracker`, `PlaybackQuirks`, `default-features = false` clean mode, `.xmr` chunked CBOR container + `LoadReport`) is verified from [Docs.rs — `xmrs`](https://docs.rs/xmrs).
  - Rust/Wasm `AudioWorklet` threading requirements (nightly Rust + `-C target-feature=+atomics,+bulk-memory,+mutable-globals`) vs. synchronous single-threaded worklet instantiation are verified from [`wasm-bindgen` Guide](https://rustwasm.github.io/docs/wasm-bindgen/examples/wasm-audio-worklet.html) and [`PaulBatchelor/rust-wasm-audioworklet`](https://github.com/PaulBatchelor/rust-wasm-audioworklet).
- **Vendor / Ecosystem Claims**:
  - The 10–100 KB typical tracker song payload range vs. multi-MB compressed streams is a widely reported tracker/demoscene baseline, though actual sizes depend heavily on PCM sample length and bit depth.
- **Speculation / Open Benchmarks**:
  - Exact gzipped/brotli Wasm bundle size and CPU render-quantum percentage comparing `xmrs 0.15` vs. `libopenmpt` vs. `id-audio-mml` inside a live ROC Arcade cartridge have not yet been benchmarked in-repo.

## 6. Concrete Relevance to `developing-today/code` (`id`, Roc, Launchpad, Super, Fleet)

- **ROC Arcade (`#28437`) & Roc**: Pair **pure-Rust `xmrs` (clean quirk-free profile)** or **`id-audio-mml`** for BGM with **parameterized procedural foley** for SFX inside a single-threaded `AudioWorklet` (no COOP/COEP required), keeping total audio engine + soundtrack budgets under `100 KB` per cartridge.
- **`id` & `id-audio-mml`**: Store shared custom micro-SoundFonts (`SF2`) or tracker instrument packs as immutable content-addressed BLAKE3 blobs referenced by `HashSeq` manifests so multiple cartridges deduplicate instrument samples automatically.
- **`Launchpad` (`LaunchpadAudio`), `Super` & `Fleet`**: `Launchpad` can provide a unified `AudioWorklet` + native audio host shim; `Super` can preview `.xm`/`.xmr`/MML tracks inline in the browser; and `Fleet` edge caches serve tiny sub-100 KB music blobs with near-zero bandwidth cost.

## 7. Primary Citations & Links

- [OpenMPT Wiki — Manual: Module Formats (`.mod`, `.s3m`, `.xm`, `.it`)](https://wiki.openmpt.org/Manual:_Module_formats)
- [Docs.rs — `xmrs` (`0.15`) Pure-Rust Tracker & `.xmr` Crate](https://docs.rs/xmrs)
- [The `wasm-bindgen` Guide — Wasm Audio Worklet](https://rustwasm.github.io/docs/wasm-bindgen/examples/wasm-audio-worklet.html)
- [GitHub — `PaulBatchelor/rust-wasm-audioworklet`](https://github.com/PaulBatchelor/rust-wasm-audioworklet)
