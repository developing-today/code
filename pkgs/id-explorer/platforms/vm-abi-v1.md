# Shared VM ABI v1 Contract

This document defines the shared portable contract implemented by console and VM
adapters under `pkgs/id-explorer/platforms/` (Epic #31813, M1 pilot).

## 1. Relationship to Plaza ABI v1

Native ID world/app guests (`pkgs/id/examples/roc-world/ABI.md`) expose:

- Required: `memory`, `plaza_alloc`, `plaza_free`, `plaza_init`, `plaza_update`,
  `plaza_view`, `plaza_out_len`
- Optional: `plaza_abi_version`, `plaza_compiler_dialect_version`,
  `plaza_state_codec_version`, `plaza_layout`, `plaza_records`, `plaza_wants`,
  `plaza_snapshot`, `plaza_restore`, `plaza_error_ptr`, `plaza_error_len`

Console adapters (such as `adapters/wasm4.mjs`) sit beside Plaza ABI v1 as
uniform host presenters conforming to **Contract #3** (`adapter-contract.mjs`).
They translate guest memory/framebuffer/audio/storage semantics into the same
bounded host interfaces without widening host capabilities.

## 2. Bounded Framebuffer & Dirty Regions

- Framebuffers are exposed as compact typed arrays (`Uint8Array` RGBA pixels,
  `width * height * 4` bytes) — **never** per-pixel JSON arrays or base64
  strings per frame.
- Adapters track whether frame content changed since the prior frame
  (`frameDirty: boolean`) and may expose dirty-region rectangles
  (`dirtyRects: Array<{ x, y, w, h }>`) so renderers skip unchanged uploads.
- For WASM-4 (`160 × 160` 2bpp packed at `0x00A0..0x199F`), the raw framebuffer
  is 6,400 bytes and decoded RGBA output is 102,400 bytes.

## 3. Bounded Audio Ring Buffer

- Audio events emitted during guest execution (e.g. WASM-4 `tone()`) are
  appended to a **bounded ring buffer** (rolling 256-event buffer across frames for WASM-4).
- Audio playback is optional and **muted-safe**: adapters execute identically in
  headless Node, CI, and browser environments with no audio device.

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
