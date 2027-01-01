# Shared VM ABI v1 Contract

This document defines the shared portable contract implemented by cartridge
machine and VM emulator adapters under `pkgs/id-explorer/platforms/`
(Epic #31813, M1 pilot; runtime taxonomy clarified in #32083).

## 0. Runtime Taxonomy: Cartridge Machines vs ID/Roc App Platforms (#32083)

`system-registry.mjs` classifies every target under
`id.runtime-classification/v1` into three distinct categories:

1. **`id-roc-platform` (`rocAppPlatform: true`) — Actual ID/Roc App Execution
   Platform:** Runs a measured strict majority (`runnableCount * 2 >
eligibleCount`) of ordinary eligible ID/Roc catalog apps via the general
   Plaza ABI v1 guest/presenter/host contract (`init`/`update`/`view` plus
   supported `records`/`wants`/`layout`/`snapshot`/`restore` and capabilities).
   Promotion is gated **solely** through **#21467** (`id-platform-conformance`:
   `pkgs/id/crates/id-caps/src/conformance_kit.rs`,
   `pkgs/id/crates/id-caps/tests/platform_conformance_kit.rs`, and
   `scripts/platform_conformance_shortfall.py`) via `rocPlatformConformance`
   evidence with explicit numerator/denominator and grouped exclusion counts.
2. **`cartridge-machine` (`rocAppPlatform: false`) — Cartridge Machine Profile /
   VM Emulator Runtime:** Covers all 25 registered Contract #3 systems
   (`wasm4`, `chip8`, `superchip`, `xochip`, `tic80`, `uxn`, `zmachine`,
   `glulx`, `pico8`, `microw8`, `pyxel`, `vircon32`, `liko12`, `zzt`,
   `makecode-arcade`, `lowres-nx`, `nes`, `gb`, `gbc`, `gba`, `dos`,
   `snes`, `genesis`, `psx`, `n64`, backed by 22 modules under `adapters/`). Each runs its
   own supported cartridge, story, or ROM format inside bounded host sandboxes.
   They are **not** ID/Roc app platforms and are never auto-promoted.
3. **`fixture-subset` (`rocAppPlatform: false`) — Fixture / Preview / Subset:**
   Exposes `compatibility: { upstreamName, tier, guestFormat, scope }` so
   upstream proper names stay separate from honest guest API/ISA compatibility
   tiers (`cartridge-runtime`, `clean-room-subset`, `homebrew-subset`,
   `fixture-preview`, `id-roc-catalog`).

_Cross-layer mapping:_ JS `runtimeKind = "id-roc-platform"` corresponds to TOML
`kind = "roc-app-platform"` in `pkgs/id/platforms/fantasy-console/`
(`"cartridge-machine"` and `"fixture-subset"` use identical names in both layers).

## 1. Relationship to Plaza ABI v1

Native ID world/app guests (`pkgs/id/examples/roc-world/ABI.md`) expose:

- Required: `memory`, `plaza_alloc`, `plaza_free`, `plaza_init`, `plaza_update`,
  `plaza_view`, `plaza_out_len`
- Optional: `plaza_abi_version`, `plaza_compiler_dialect_version`,
  `plaza_state_codec_version`, `plaza_layout`, `plaza_records`, `plaza_wants`,
  `plaza_snapshot`, `plaza_restore`, `plaza_error_ptr`, `plaza_error_len`

Contract #3 cartridge machine adapters (such as `adapters/wasm4.mjs`,
`adapters/chip8.mjs`, and the other 23 registered systems) sit **beside** Plaza
ABI v1 as uniform cartridge-machine host runtimes conforming to
`adapter-contract.mjs` (which exports `REQUIRED_ADAPTER_METHODS`, `ALLOWED_DIAGNOSTIC_KEYS`, `validateDiagnostics`, and `assertAdapterContract`) — **not** as ID/Roc app execution platforms. They
translate machine-specific cartridge memory/framebuffer/audio/storage semantics
into bounded host interfaces without widening host capabilities or claiming
ordinary Roc catalog compatibility.

## 2. Bounded Framebuffer & Dirty Regions

- Framebuffers are exposed as compact typed arrays (`Uint8Array` RGBA pixels,
  `width * height * 4` bytes) — **never** per-pixel JSON arrays or base64
  strings per frame.
- Adapters track whether frame content changed since the prior frame
  (`frameDirty: boolean`) and may expose dirty-region rectangles
  (`dirtyRects: Array<{ x, y, w, h }>`) so renderers skip unchanged uploads.
- For WASM-4 (`160 × 160` 2bpp packed at `0x00A0..0x199F`), the raw framebuffer
  is 6,400 bytes and decoded RGBA output is 102,400 bytes.

## 3. Bounded Audio Ring Buffer & Audio PCM ABI v1 Extension

### 3.1 Bounded Audio Event Ring Buffer

- Audio events emitted during guest execution (e.g. WASM-4 `tone()`, Uxn Varvara
  Audio0..3, and fantasy-console `sfx()`/`music()`/`PLAY` calls) are appended to
  a **bounded ring buffer** (e.g. rolling 256-event buffer across frames for
  WASM-4) and read via optional `adapter.getAudioEvents()`.
- Audio playback is optional and **muted-safe**: adapters execute identically in
  headless Node, CI, and browser environments with no audio device.

### 3.2 Uniform 44.1 kHz Stereo `i16` PCM Audio ABI v1 Extension

Clean-room hardware APU cores compiled to `wasm32-freestanding` (and guest-WASM
PCM synthesis on MicroW8) implement a backwards-compatible Audio PCM ABI v1
extension alongside `plaza_abi_version() === 1`:

#### Zig WASM Core Exports (Zero Imports, Zero Heap Allocator)

Every PCM-synthesizing Zig WASM core exports three read-only audio accessors
prefixed with `<sys>` (`nes`, `gb`, `gba`, `dos`, `snes`, `genesis`, `psx`,
`n64`, `chip8`):

- **`<sys>_get_audio_ptr() -> u32`**: Byte offset in WASM linear memory of the
  static interleaved stereo `i16` PCM output buffer.
- **`<sys>_get_audio_len() -> u32`**: Number of **stereo frames** synthesized
  during the most recent `<sys>_run_frame()` call. At 44,100 Hz / 60 Hz this is
  **`735` stereo frames** (`1,470` `i16` samples = `2,940` bytes per frame).
  Returns **`0`** when unloaded, paused, reset, or before the first
  `<sys>_run_frame()`.
- **`<sys>_get_audio_sample_rate() -> u32`**: Native output sample rate in Hz
  (**`44100`** across all PCM-capable cores).

#### Buffer Layout & Determinism Invariants

- **Format**: Interleaved stereo signed 16-bit little-endian PCM
  (`[L0, R0, L1, R1, ...]`), 2 channels, `i16` range `[-32768, 32767]`.
- **Memory budget**: Static BSS buffer `< 4 KiB` (`735 * 2 * 2 = 2,940` bytes),
  zero heap allocator, zero WASM imports (`WebAssembly.Module.imports(mod).length === 0`),
  and `plaza_abi_version() === 1`.
- **Save/load state parity**: All APU registers, phase accumulators, envelopes,
  LFSRs, FIFOs, and sound RAM are serialized inside the core's deterministic
  snapshot buffer so `snapshot()` / `restore()` yields bit-exact identical PCM
  across subsequent frames.

#### Adapter Contract (`getAudioPcm()`)

PCM-capable adapters expose an optional synchronous method:

```js
adapter.getAudioPcm();
// -> { sampleRate: 44100, channels: 2, samples: Int16Array } | null
```

- Returns a **defensive copy** (`Int16Array` of length `frames * 2`, typically
  `1,470`) so host callers mutating `samples` cannot corrupt WASM linear memory
  or subsequent `getAudioPcm()` reads on the same frame.
- Returns `null` when no audio frames were generated (unloaded, paused, before
  first `runFrame()`, or MicroW8 cartridges that do not export `snd`).
- **Zero browser/DOM globals**: Adapters never touch `AudioContext`, `window`,
  or `document`; WebAudio playback lives strictly in the host (`/try/system/`).
- Automatically forwarded through `createRecordedAdapter` in `vm-replay.mjs`.

#### PCM-Capable Systems & Hardware APU Architectures

| System (`systemId`)            | `capabilities.audio`   | Core / Runtime                             | Hardware APU / Synthesis Architecture                                                                                                                                                                                     |
| ------------------------------ | ---------------------- | ------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `nes`                          | `"pcm"`                | `nes_core.zig` (`nes_core.wasm`)           | Ricoh 2A03 5-channel APU (`$4000–$4013`, `$4015`, `$4017`): Pulse 1/2 (duty/sweep/envelope/length), Triangle (32-step + linear counter), 15-bit LFSR Noise, DMC PRG reader; non-linear mixer + DC HPF.                    |
| `gb`, `gbc`                    | `"pcm"`                | `gb_core.zig` (`gb_core.wasm`)             | Sharp SM83 4-channel stereo APU (`$FF10–$FF26` NR10–NR52, `$FF30–$FF3F` Wave RAM): CH1 Pulse+Sweep, CH2 Pulse, CH3 4-bit Wave, CH4 7/15-bit LFSR Noise; 512 Hz frame sequencer; stereo NR51 panning & NR50 master volume. |
| `gba`                          | `"pcm"`                | `gba_core.zig` (`gba_core.wasm`)           | GBA Sound (`0x0400_0060–0x0400_00A7`): 4 GB-compatible PSG channels + 2 DirectSound 8-bit signed PCM FIFOs (`FIFO_A`/`FIFO_B`, 32-byte rings clocked by Timer 0/1 overflow + DMA1/2 sound refill).                        |
| `dos`                          | `"pcm"`                | `dos_core.zig` (`dos_core.wasm`)           | PIT 8253/8254 Channel 2 (`0x42`/`0x43`) + PC Speaker gate (`0x61` bits 0–1 on write, preserving `input_mask` on read) + AdLib / OPL2 YM3812 (`0x388`/`0x389`, 9-channel 2-op FM, 4 waveforms, ADSR).                      |
| `snes`                         | `"pcm"`                | `snes_core.zig` (`snes_core.wasm`)         | APUIO0–3 (`$2140–$2143`) IPL ARAM upload (`$AA/$BB` handshake, 64 KiB ARAM, clean-room SPC700 subset) + 8-voice S-DSP (4-bit BRR ADPCM, 14-bit pitch, ADSR/GAIN, L/R volume, noise), resampled 32 kHz → 44.1 kHz.         |
| `genesis`                      | `"pcm"`                | `genesis_core.zig` (`genesis_core.wasm`)   | SN76489 PSG (`$C00011`, 3 tone + 1 LFSR noise, 4-bit log attenuation) + YM2612 OPN2 FM (`$A04000–$A04003`, 6-channel 4-op FM, 8 algorithms, ADSR, L/R panning, CH6 8-bit DAC).                                            |
| `psx`                          | `"pcm"`                | `psx_core.zig` (`psx_core.wasm`)           | 24-voice PlayStation SPU (`0x1F801C00–0x1F801FFF`, 512 KiB SPU RAM via PIO `0x1F801DA6/DA8`): 4-bit SPU ADPCM (16-byte blocks → 28 samples), 16-bit pitch, ADSR, stereo L/R main & voice volume (native 44.1 kHz).        |
| `n64`                          | `"pcm"`                | `n64_core.zig` (`n64_core.wasm`)           | Audio Interface (AI) DMA (`0x0450_0000–0x0450_0017`: `AI_DRAM_ADDR`, `AI_LEN` 2-entry FIFO, `AI_CONTROL`, `AI_STATUS`, `AI_DACRATE`, `AI_BITRATE`): streams 16-bit big-endian stereo RDRAM PCM resampled to 44.1 kHz.     |
| `chip8`, `superchip`, `xochip` | `"beep"` / `"pattern"` | `chip8_core.zig` (`chip8_core.wasm`)       | Phase-continuous 440 Hz square beep (`chip8`/`superchip`) and XO-CHIP 128-bit `audio_pattern[16]` bit-stream at `4000 * 2^((pitch - 64) / 48)` Hz whenever sound timer `st > 0`.                                          |
| `microw8`                      | `"pcm"`                | Native guest-WASM (`adapters/microw8.mjs`) | Optional guest export `snd(sampleIndex: i32) -> f32` invoked 735 times per 60 Hz frame at 44,100 Hz, clamped `[-1, 1]` to stereo `i16` (`L === R`).                                                                       |

## 4. Resource Limits & Execution Tier Honesty

Every adapter enforces explicit limits from its `SystemDescriptor` (`limits`):

- `maxRomBytes` — pre-compile binary cap (WASM-4: 65,536 bytes).
- `maxMemoryBytes` — linear memory cap (WASM-4: 65,536 bytes / 1 WASM page).
- `maxFuelPerFrame` — instruction/step budget where the engine supports fuel.
- `targetHz` — nominal cadence (WASM-4: 60 Hz → `budgetMs = 16.67`).

**Execution tier distinction (mandatory honesty):**

- **Server / native Wasmtime tier** (`wasmtime-aot`, `wasmtime-interp`): enforces
  hard fuel metering and deterministic instruction-count preemption.
- **Browser / Node `WebAssembly.instantiate` tier** (`browser-wasm-sync`):
  enforces memory limits (`WebAssembly.Memory({ initial: 1, maximum: 1 })`) and
  strict pre-compile binary/import validation, **but JavaScript cannot preempt a
  tight infinite loop inside `WebAssembly.instantiate` on the same thread**
  without running inside a dedicated Web Worker (terminatable on watchdog
  timeout) or applying compile-time fuel instrumentation.

Adapters MUST report their true `executionTier` and `stepMode`
(`"instruction" | "frame" | "turn"`). A frame-step adapter (`stepMode: "frame"`)
must never report `instructionStep: true`.

## 5. Snapshot Envelope & Save Isolation (`id.vm-save/v1`)

All saves and checkpoints use `save-envelope.mjs`:

- Schema: `"id.vm-save/v1"`
- Storage key: `id:vm:v1:<systemId>:<profileId>:<cartDigestSha256>`
- Fields: `schema`, `systemId`, `profileId`, `cartId`, `sha256`,
  `stateVersion`, `payload`
- Restores validate identity (`systemId`, `profileId`, `sha256`) and payload
  bounds **before** mutating live state. Unknown future `stateVersion` values
  are rejected **without** modifying or deleting the stored save.

## 6. Low-Cardinality Privacy-Safe Diagnostics

`getDiagnostics()` may only emit the allowlisted primitive keys enforced by
`validateDiagnostics()` in `adapter-contract.mjs`:

`runtimeId`, `systemId`, `profileId`, `guestHash`, `executionTier`, `frameCount`,
`loadMs`, `frameMs`, `guestMs`, `abiMs`, `renderMs`, `budgetMs`, `budgetMisses`,
`fuelUsed`, `memBytes`, `cycles`, `pc`, `timers`, `audioUnderruns`, `halted`,
`frameDirty`, `audioEvents`, `paused`, `loaded`, `stepMode`, `instructionStep`,
`lastErrorCode`.

Note on Contract #1–#3 alignments: system descriptors use `capabilities.display`
(`"framebuffer" | "tile-text" | "text-stream"`) and `capabilities.input` (`string[]`);
cartridge manifests use `quirks` as a plain object `{}`; `validate()` returns
`digest` (and `profileId`).

Raw ROM bytes, save blobs, `trace` strings, transcripts, and usernames are
strictly forbidden in diagnostics.

`adapter-contract.mjs` enforces these rules programmatically:

- `REQUIRED_ADAPTER_METHODS` freezes the 18 required Contract #3 adapter methods (`describe`, `validate`, `load`, `runFrame`, `step`, `tickTimer`, `setInput`, `keyDown`, `keyUp`, `sendText`, `getFrame`, `pause`, `resume`, `resetSameRom`, `eject`, `snapshot`, `restore`, `getDiagnostics`).
- `ALLOWED_DIAGNOSTIC_KEYS` freezes the 27 allowlisted keys above; `validateDiagnostics(diag)` requires a plain object with at most 256 own keys, no symbol or prototype-pollution keys (`__proto__`, `constructor`, `prototype`), finite numbers, strings `<= 64` chars, and non-null values for the 7 required keys (`systemId`, `profileId`, `executionTier`, `frameCount`, `paused`, `loaded`, `stepMode`).
- `assertAdapterContract(adapter)` verifies all 18 methods, validates `describe()` via `validateSystemDescriptor` (requiring `compatibility` metadata and `(runtimeKind === "id-roc-platform") === rocAppPlatform`), validates `getDiagnostics()`, and enforces `systemId`/`profileId`/`stepMode` parity and `instructionStep !== true` for `frame`/`turn` adapters.
