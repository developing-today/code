# `MesenCE` `2.2.1` Step-Back Debugger & AccuracyCoin Test Harness for ROC Arcade Determinism (2026)

- **Lane**: Lane 1 — Games & Engines (`games-and-engines`)
- **Stage**: `r2` (Deep Dive)
- **Batch**: `research-library-lane1-b045-v1`
- **Last Verified**: `2026-12-26`
- **Next Refresh**: `2027-06-26`
- **Issue References**: `Refs #20785`, `Refs #28437`

## 1. Executive Summary

Paired with [Mesen2 -> `MesenCE` (`2.1.0`–`2.2.1`, 2025–2026)](./mesen2-to-mesence-210-to-221-2025-2026-community-fork-cycle-accurate-multi-system-debugger-and-gb-link-cable-2026.md), this deep dive translates `MesenCE`'s three highest-leverage verification and developer-experience primitives into an actionable determinism architecture for the **ROC Arcade (`#28437`)** host and CLI:

1. **Step-Back Tick/Scanline Debugger** (keyframe snapshot ring buffer + micro-replay, hardened in `MesenCE 2.2.0`/`2.2.1` with step-back crash and execution-behavior fixes) ([MesenCE Releases](https://github.com/nesdev-org/MesenCE/releases)).
2. **History Viewer & Deterministic Input-Movie Replay** (compact frame-input log + periodic BLAKE3 state-hash checkpoints, informed by `MesenCE 2.2.0`'s History Viewer input-movie sync fixes).
3. **`AccuracyCoin` + `MesenTests` Automated Conformance Cartridge Suite** (modeled on `100thCoin/AccuracyCoin`'s 147 single-NROM edge-case tests and `nesdev-org/MesenTests` CI regression harness) ([AccuracyCoin](https://github.com/100thCoin/AccuracyCoin), [MesenTests](https://github.com/nesdev-org/MesenTests/activity)).

## 2. Upstream Primitives & Evolution (`2.1.0` → `2.2.1`)

- **Community Transition (`2026-06`)**: Following `SourMesen/Mesen2` `2.1.0` (which introduced step-back single scanline/frame, forbid breakpoints, and undo ROM/RAM edits) and `2.1.1`, `SourMesen/Mesen2` was archived on June 4, 2026 and development moved to **`nesdev-org/MesenCE`**. `MesenCE 2.2.0` (June 3, 2026, ~150 changes) and `2.2.1` (June 5, 2026, iNES ROM hotfix) specifically fixed a **step-back crash**, fixed **step-back changing execution behavior**, fixed **History Viewer input-movie synchronization**, and passed **+11 additional AccuracyCoin NES tests** ([MesenCE Releases](https://github.com/nesdev-org/MesenCE/releases), [Planet Emulation — Mesen v2.2.0](https://www.planetemu.net/en/news/04-06-2026-mesen-v2-2-0)).
- **Why `AccuracyCoin` Matters**: `100thCoin/AccuracyCoin` packs **147** targeted NTSC `RP2A03G` CPU / `RP2C02G` PPU edge-case tests onto a single NROM cartridge—intentionally skipping trivial checks to stress dummy write cycles, PPU open bus, zero-page/absolute/indirect indexed wraparound, and cycle-exact interrupt flag latency (`CLI`/`SEI`/`RTI`/`PLP` polling before cycle 2). Every test emits `PASS` or `FAIL` plus a numeric error code, allows pressing `B` to skip crashing tests while still rendering a full result table on `Start`, and highlights multiple hardware-valid behaviors in light blue ([AccuracyCoin](https://github.com/100thCoin/AccuracyCoin)).

## 3. Architecture: Adapting MesenCE Primitives to ROC Arcade

### 3.1 Deterministic Input-Movie Format (`.rocmov`)

To support both interactive History Viewer scrubbing and headless CI replay (and align directly with [GGRS BLAKE3 Checksum Desync Harness](./ggrs-blake3-checksum-desync-harness-for-roc-arcade.md)), a ROC Arcade input movie separates immutable header metadata from per-tick input frames and sparse state hashes:

| Segment                | Proposed Structure                                                                                           | Size / Cadence                           | Purpose                                                                                  |
| :--------------------- | :----------------------------------------------------------------------------------------------------------- | :--------------------------------------- | :--------------------------------------------------------------------------------------- |
| **Header**             | `magic`, `schema_v1`, `cartridge_blake3`, `host_abi_version`, `fixed_hz` (`60`), `prng_seed`, `player_count` | ~96 bytes                                | Rejects mismatched cartridge or host ABI before replay                                   |
| **Input Stream**       | Run-length or bit-packed per-tick input bitmasks (`u16`/`u32` per player)                                    | ~2–8 bytes/tick (~14–28 KB/min at 60 Hz) | Complete deterministic replay from tick 0                                                |
| **BLAKE3 Checkpoints** | `(tick_index: u64, state_blake3: [u8; 32])` every `K` ticks (default `K = 60`, i.e., 1 Hz)                   | 40 bytes/sec (~2.4 KB/min)               | Pinpoints first divergence window within 1 second across Linux, macOS, Android, and Wasm |
| **Event Markers**      | Optional tagged annotations (`reset`, `save_roundtrip`, `level_load`)                                        | Variable (few bytes)                     | Lets History Viewer jump directly to repro boundaries                                    |

### 3.2 Step-Back Tick Ring Buffer & Reverse-Step Sizing

Hardware emulators and deterministic game hosts implement 1-tick reverse stepping without bidirectional execution by combining a **keyframe snapshot ring buffer** with **deterministic forward micro-replay** from the nearest prior keyframe `k <= target_tick - 1`:

- **Keyframe Cadence (`N`)**: Capturing a serialized `MatchState` snapshot every `N = 30` ticks (0.5 s at 60 Hz) bounds worst-case step-back replay to `29` headless simulation ticks (sub-millisecond for pure-Roc arcade logic with rendering/audio suppressed).
- **Memory Budget Calculation**:
  - For a typical 2D ROC Arcade cartridge with `64 KB` uncompressed `MatchState` (or ~12–20 KB LZ4-compressed), storing **240 keyframes** (2 full minutes of rewind at 2 keyframes/sec) consumes **~15.4 MB** uncompressed or **~3–5 MB** compressed—well within desktop, Android, and browser Wasm memory budgets.
  - For heavier cartridges (`256 KB` `MatchState`), dropping keyframe cadence to `N = 60` ticks (1 Hz) holds 2 minutes of History Viewer scrubbing in **~30.7 MB** uncompressed (~6–10 MB LZ4), with worst-case 59-tick micro-replay.
- **Invariant Against Observer Drift**: `MesenCE 2.2.0`'s bugfix _"Fixed step-back changing execution behavior"_ highlights the critical failure mode of rewind debuggers: if stepping back mutates host-side caches (e.g., audio phase accumulators, edge-triggered input latches, or PRNG state outside the serialized `MatchState`), forward execution after a step-back diverges from live play. ROC Arcade must enforce a **single-struct pure state boundary** where `step(state, input) -> (state', render_cmds, audio_cmds)` has zero hidden host state.

### 3.3 AccuracyCoin-Style ROC Arcade Host Conformance Cartridge

Instead of relying solely on unit tests inside the Rust host, ROC Arcade should ship a self-verifying **Host Conformance Cartridge** (compiled in Roc and executed across Linux, macOS, Android, and Wasm in CI, analogous to `AccuracyCoin` + `MesenTests`):

| Conformance Test Group                | What It Verifies Across All Hosts                                                                  | Failure Mode Caught                                                   |
| :------------------------------------ | :------------------------------------------------------------------------------------------------- | :-------------------------------------------------------------------- |
| **Fixed-Point & Integer Edge Cases**  | Saturation, wrapping, division/modulo rounding, shift bounds, deterministic trigonometry LUTs      | Arch-specific float/NaN or UB drift between x86_64, ARM64, and Wasm32 |
| **Input Polling & Edge Latches**      | Press/hold/release transitions, simultaneous opposing D-pad sanitization, multi-player order       | Off-by-one frame input latency or platform polling jitter             |
| **Audio Tick Alignment**              | Sample-accurate command queue emission per 60 Hz tick; deterministic silence during micro-replay   | Audio desync or duplicate SFX bursts during step-back/rollback        |
| **Save-State & Step-Back Round-Trip** | Serialize → deserialize → step `N` ticks vs. continuous `N`-tick run; BLAKE3 equality check        | Unserialized transient fields causing step-back divergence            |
| **Resource & Sandbox Limits**         | Max sprite/tile command submission, bounded allocation ceilings, deterministic panic/trap handling | Host-specific OOM or silent draw-call truncation                      |

Mirroring `AccuracyCoin`, each test should output a compact machine-readable `PASS` / `FAIL <err_code>` / `SKIP` summary table so headless CI (`roc-arcade-cli --conformance`) and interactive on-device QA share the exact same oracle.

## 4. Trade-Offs, Failure Modes & Cross-Platform Implications

- **Determinism vs. Ergonomics**: Pure functional Roc state transitions make snapshot serialization trivial compared to C++/mutable-heap engines, _provided_ cartridges avoid raw IEEE-754 non-deterministic transcendental functions (`sin`/`cos`/`pow` libm differences across glibc, musl, macOS, Android Bionic, and Wasm).
- **Wasm & Android Constraints**: On Wasm32 and mobile Android, main-thread `Sync` pauses during snapshot compression can cause frame drops; keeping `MatchState` flat/POD (copyable via `memcpy` in `< 50 µs` for 64 KB) and deferring LZ4 compression off-frame avoids stutter.
- **Licensing Boundary**: `MesenCE` is **GPL-3.0** and desktop-only (Windows, Linux, macOS, SteamOS; no official Android or Wasm frontend). ROC Arcade must adopt these **architectural patterns** clean-room rather than linking GPL-3.0 `MesenCE` code into MIT/Apache host targets.

## 5. Epistemic Verification Notes

- **Verified Facts**:
  - `MesenCE 2.2.0` (June 3, 2026) and `2.2.1` (June 5, 2026) succeeded archived `SourMesen/Mesen2`, shipping ~150 changes including step-back crash/behavior fixes, History Viewer input-movie sync fixes, GB/GBC Link Cable, and +11 AccuracyCoin NES tests ([MesenCE Releases](https://github.com/nesdev-org/MesenCE/releases), [Planet Emulation](https://www.planetemu.net/en/news/04-06-2026-mesen-v2-2-0)).
  - `100thCoin/AccuracyCoin` currently contains **147 tests** on a single NROM cartridge targeting NTSC `RP2A03G`/`RP2C02G`, outputting `PASS`/`FAIL` + error codes, `B` to skip, `Start` for full-suite table, and light-blue markers for multi-acceptable behaviors ([AccuracyCoin](https://github.com/100thCoin/AccuracyCoin)).
  - `nesdev-org/MesenTests` hosts automated test ROMs for verifying `MesenCE` behavior ([MesenTests](https://github.com/nesdev-org/MesenTests/activity)).
- **Vendor / Community Claims**:
  - Community notes on `r/EmuDev` emphasize that AccuracyCoin intentionally skips easy tests to isolate hard hardware edge cases where an emulator can score `0/125` (at initial release) yet still boot many commercial games ([r/EmuDev AccuracyCoin thread](https://www.reddit.com/r/EmuDev/comments/1nbbekt/accuracycoin_a_large_collection_of_nes_accuracy/)).
- **Speculation / Design Proposals**:
  - The `.rocmov` binary layout, `64 KB`/`256 KB` `MatchState` ring-buffer sizing estimates, and the 5-group ROC Arcade Host Conformance Cartridge specification are **engineering proposals** for `developing-today/code`, not yet implemented or benchmarked in-repo.

## 6. Concrete Relevance to `developing-today/code` (`id`, Roc, Launchpad, Super, Fleet)

- **ROC Arcade (`#28437`) & Roc**: Pure-value Roc `Model` transitions are uniquely suited to zero-drift step-back debugging and `AccuracyCoin`-style conformance cartridges—turning cross-host determinism (Linux/macOS/Android/Wasm) into a single CI gate.
- **`id` (Content-Addressed Blobs & Sync)**: `.rocmov` replay logs and golden BLAKE3 checkpoint manifests store naturally as immutable `id` blobs, allowing bug reports and desync repros to be shared as single content-addressed hashes.
- **`Launchpad`, `Super` & `Fleet`**: `Launchpad` CI pipelines can execute the ROC Arcade conformance cartridge across host targets on every PR; `Super` can embed a browser History Viewer timeline for replay sharing; and `Fleet` workers can run nightly corpus replay sweeps (paralleling [Ruffle Scanner Corpus Testing](./ruffle-scanner-corpus-testing-and-tracy-harness-for-roc-arcade.md)).

## 7. Cross-Links & Primary Citations

- **Parent `r2` Deep Dive**: [Mesen2 -> `MesenCE` (`2.1.0`–`2.2.1`, 2025–2026)](./mesen2-to-mesence-210-to-221-2025-2026-community-fork-cycle-accurate-multi-system-debugger-and-gb-link-cable-2026.md)
- **Related Lane 1 Notes**:
  - [GGRS BLAKE3 Checksum Desync Harness for ROC Arcade](./ggrs-blake3-checksum-desync-harness-for-roc-arcade.md)
  - [Ruffle Scanner Corpus Testing & Tracy Harness for ROC Arcade](./ruffle-scanner-corpus-testing-and-tracy-harness-for-roc-arcade.md)
  - [ares Multi-System Preservation Emulator (2026)](./ares-multi-system-preservation-emulator-2026.md)
  - [RetroArch/libretro Run-Ahead, Preemptive Frames & Frame-Delay Architecture (2026)](./retroarch-libretro-run-ahead-preemptive-frames-and-frame-delay-latency-architecture-2026.md)
- **Primary Sources**:
  - [GitHub — `nesdev-org/MesenCE` Releases (`2.2.0` / `2.2.1`)](https://github.com/nesdev-org/MesenCE/releases)
  - [GitHub — `nesdev-org/MesenTests`](https://github.com/nesdev-org/MesenTests/activity)
  - [GitHub — `100thCoin/AccuracyCoin`](https://github.com/100thCoin/AccuracyCoin)
  - [Planet Emulation — Mesen v2.2.0 Release Notes (June 4, 2026)](https://www.planetemu.net/en/news/04-06-2026-mesen-v2-2-0)
  - [r/EmuDev — AccuracyCoin Announcement & Edge-Case Discussion](https://www.reddit.com/r/EmuDev/comments/1nbbekt/accuracycoin_a_large_collection_of_nes_accuracy/)
