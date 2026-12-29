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

`adapter-contract.mjs` enforces these rules programmatically:

- `REQUIRED_ADAPTER_METHODS` freezes the 18 required Contract #3 adapter methods (`describe`, `validate`, `load`, `runFrame`, `step`, `tickTimer`, `setInput`, `keyDown`, `keyUp`, `sendText`, `getFrame`, `pause`, `resume`, `resetSameRom`, `eject`, `snapshot`, `restore`, `getDiagnostics`).
- `ALLOWED_DIAGNOSTIC_KEYS` freezes the 27 allowlisted keys above; `validateDiagnostics(diag)` requires a plain object with at most 256 own keys, no symbol or prototype-pollution keys (`__proto__`, `constructor`, `prototype`), finite numbers, strings `<= 64` chars, and non-null values for the 7 required keys (`systemId`, `profileId`, `executionTier`, `frameCount`, `paused`, `loaded`, `stepMode`).
- `assertAdapterContract(adapter)` verifies all 18 methods, validates `describe()` via `validateSystemDescriptor` (requiring `compatibility` metadata and `(runtimeKind === "id-roc-platform") === rocAppPlatform`), validates `getDiagnostics()`, and enforces `systemId`/`profileId`/`stepMode` parity and `instructionStep !== true` for `frame`/`turn` adapters.
