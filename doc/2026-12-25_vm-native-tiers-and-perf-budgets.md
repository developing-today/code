# VM Native Tiers, Dirty-Region Binary ABI, and Performance Budgets (#31724)

This document defines the portable execution-tier architecture, proposed compact dirty-region I/O contract, frame/action latency budgets, privacy-safe observability rules, and release gate checklist for Milestone M2 of Epic #31813.

References:

- **#31724** — Performance budgets, deterministic VM benchmark harness, and low-cardinality observability.
- **#31691** — Shared system registry, cartridge manifest schema, and adapter runtime contract.
- **#21467** (`scripts/platform_conformance_shortfall.py`) — Cross-platform conformance shortfall gate; reuse that shortfall/evidence contract rather than maintaining a parallel conformance framework.
- **#28438** — Arcade determinism, replay, and quality bar.

## 1. Licensing Policy

All bundled runtimes, cores, adapters, and original benchmark fixtures follow the authoritative policy from `#31678` and `#31691`: **strictly NO NonCommercial (NC) and NO GPL-family (GPL/AGPL/LGPL)** code or assets. Permissive/weak-copyleft components require exact revision and transitive-dependency audit before bundling.

## 2. WASM-First + Native Execution Tiers

WebAssembly remains the portable baseline. Native tiers are optimizations or fallback presenters that must pass the same deterministic digest and capability-honesty checks as the reference WASM profile.

| Tier (`target.tier`) | Runtime / Path                                                 | Isolation Support      | Expected Role & Constraints                                                                                                            |
| -------------------- | -------------------------------------------------------------- | ---------------------- | -------------------------------------------------------------------------------------------------------------------------------------- |
| `browser-wasm`       | Browser JS/Wasm JIT (and Node V8 Wasm for headless benchmarks) | `isolated`, `physical` | Primary portable web/desktop-browser target; compiles Wasm guest to native code with linear memory isolation.                          |
| `wasmtime-aot`       | Trusted pinned Wasmtime AOT (`id-worlds` sandbox, Cranelift)   | `isolated`, `physical` | Fast native server/desktop host execution for verified pinned modules with fuel metering and pooling allocator.                        |
| `wasmtime-interp`    | Wasmtime interpreter mode                                      | `isolated`, `physical` | Conservative native fallback where AOT compilation is unavailable or disallowed.                                                       |
| `wasmi`              | Wasmi portable interpreter (egui/Iced/Slint native examples)   | `isolated`, `physical` | Simple portable native interpreter; avoids Cranelift dependency but may expose double-interpretation overhead on heavy emulator cores. |
| `native`             | Optional direct native core (e.g., x64musl / arm64)            | `isolated`, `physical` | Opt-in only; **requires** full `#21467` conformance parity and identical final state digests vs the reference WASM guest.              |
| `tui`                | Line-mode / terminal presenter                                 | `isolated`, `physical` | Explicit `degraded` fallback mode with honest `degradedReason` and accessible text output (`renderDiagnosticsText`).                   |
| `android-webview`    | Android WebView WebAssembly/Canvas host                        | `emulated`, `physical` | Mobile deployment target. Emulator measurements must be tagged `emulated` and **never** extrapolated as `physical`.                    |

## 3. Compact Typed I/O & Dirty-Region Binary ABI (v1 Proposal)

### Verified Current Gap (`pkgs/id/examples/roc-web-wasm/ABI.md`)

Today's `roc-web-wasm` ABI v1 is an import-free `wasm32` contract exporting `web_abi_version`, `web_alloc`, `web_free`, `web_init`, `web_update`, `web_view`, `web_layout`, `web_records`, `web_wants`, `web_snapshot`, `web_restore`, `web_out_len`, and optional `web_error_ptr`/`web_error_len`. All projections (`view`, `layout`, `records`, `wants`, `snapshot`) return UTF-8/JSON text through a **single shared `RocStr` output slot** (`web_out_len()`). There are **no framebuffer exports, no dirty-rectangle headers, and no typed audio/input ring exports** in the current ABI.

### Proposed Binary v1 Dirty-Region Contract (Zero JSON/Base64 Per Pixel)

To prevent serialization bottlenecks on 60 Hz frame targets, frame-driven VM guests adopt a versioned binary linear-memory layout:

1. **Header (32 bytes, little-endian):**
   - `0x00`: magic `0x49444642` (`"IDFB"`)
   - `0x04`: `u16 abi_version = 1`, `u16 pixel_format` (`1 = RGBA8888`, `2 = Indexed2bpp`, `3 = Mono1bpp`)
   - `0x08`: `u16 width`, `u16 height`, `u32 stride_bytes`
   - `0x10`: `u32 frame_seq`, `u32 dirty_rect_count` (`0` = unchanged frame; `0xFFFFFFFF` = full-frame invalidation)
   - `0x18`: `u32 dirty_table_offset`, `u32 pixel_offset`
2. **Dirty Rect Table (`dirty_rect_count * 8` bytes):**
   - Packed `(u16 x, u16 y, u16 w, u16 h)` rectangles covering mutated scanlines.
   - Host copies only bounded sub-slices inside `[pixel_offset .. pixel_offset + stride_bytes * height]` as `Uint8Array` views — **never** JSON arrays or base64 strings per pixel.
3. **Compact Typed Input Ring:**
   - Fixed-size ring buffer (`u32 head`, `u32 tail`, entries `(u32 frame_seq, u16 event_kind, u16 code, u32 value)`) written by the host before `step`.
4. **Compact Typed Audio Ring (Synthetic Test Tone / PCM):**
   - Single-producer/single-consumer `Float32Array` or `Int16Array` ring with host-visible underrun counter (`audioUnderruns`), strictly bounded with no unbounded allocation.

## 4. Performance Budgets & Alerting Thresholds

Canonical machine-readable configuration lives in [`pkgs/id/benchmarks/vm/alerting-thresholds.json`](../pkgs/id/benchmarks/vm/alerting-thresholds.json).

| Budget Class | Target Full Frame / Action   | Guest CPU p95 Ceiling | Silent Tick Skip                |
| ------------ | ---------------------------- | --------------------- | ------------------------------- |
| `60hz`       | `<= 16.7 ms`                 | `<= 10.0 ms`          | Forbidden (`ticksSkipped == 0`) |
| `30hz`       | `<= 33.3 ms`                 | `<= 20.0 ms`          | Forbidden (`ticksSkipped == 0`) |
| `turn`       | `<= 250.0 ms` action latency | `<= 150.0 ms`         | Forbidden (`ticksSkipped == 0`) |

**Threshold comparison policy (#31893):** every ceiling above is **inclusive** — a measurement equal to the cap passes and only a strictly greater value fails (`value <= cap` passes, `value > cap` is `budget-exceeded`). This is implemented identically in `workloads.mjs::summarizeIterations` (`>` raises a reason; `frameDeadlineMisses` counts frames `> targetFrameMs`), `check_regression.py` (`--strict-budgets` fails on `>` only), and `id-worlds::vm_observability` (`passed = ... <= ...`). Boundary tests: `run_vm_bench.test.mjs` ("budget bounds are inclusive") and `test_vm_bench.py::test_strict_phase_caps_are_inclusive_at_the_boundary`. The repeated-p95 regression limit is likewise inclusive (exactly `+10%` passes).

Additional alerting & regression gates:

- **Phase thresholds:** `coldLaunchMs <= 500.0`, `validateMs <= 25.0`, `compileMs <= 250.0`, `snapshotMs <= 25.0`, `restoreMs <= 25.0`, `inputToVisibleMs <= 16.7`.
- **Repeated p95 regression gate:** Fails only when **repeated** p95 samples (`minConsecutiveSamples = 3` consecutive entries in `p95SamplesMs`) exceed `max(baseline * 1.10, baseline + 0.05 ms)`. Single-sample spikes and sub-`0.05 ms` jitter do not trigger false failures.
- **Memory & fuel caps:** `maxModuleBytes = 16,777,216` (16 MiB), `maxMemoryBytes = 67,108,864` (64 MiB), `maxFuelPerFrame = 10,000,000`, `maxAudioUnderruns = 0`.
- **Fuel measurement note:** In pure Node V8 `WebAssembly` (without Wasmtime fuel hooks), `fuelUsed` records deterministic guest instruction/iteration counts per frame against `fuelLimit`. Native Wasmtime tiers report real Wasmtime fuel consumption.

## 5. Hosted Phase Breakdown & Observability Rules

Remote execution breaks down wall latency explicitly across five nullable fields: `workerMs`, `doMs`, `d1Ms`, `queueMs`, and `networkMs`.

- **Wall time != CPU time:** `remotePhases.wallEqualsCpuClaimed` is enforced as constant `false` in `vm-result-v1.schema.json`, `check_regression.py`, and `id-worlds::vm_observability::RemotePhaseBreakdown`.
- **Honest unknowns:** Local and offline runs emit `state = "unknown"` with all five remote fields set to `null`. UI panels (`pkgs/id-explorer/platforms/diagnostics-panel.mjs`) render `null`, `undefined`, and empty strings literally as `"unknown"` — never blank and never `0`.
- **Low-cardinality metrics:** `id-worlds::vm_observability::MetricSlug` limits label slugs to `<= 64` bytes of `[a-z0-9-_.]` and rejects privacy-sensitive tokens.

## 6. Privacy Invariants

Benchmark results (`vm-result-v1.schema.json`), Rust telemetry (`id-worlds::vm_observability`), and browser/TUI diagnostic panels (`diagnostics-panel.mjs`) enforce zero collection or emission of:

- ROM bytes or cartridge contents (`romBytes`, `romContents`)
- Input transcripts (`inputTranscript`)
- Save payloads (`savePayload`, `privateSave`)
- Usernames, user IDs, or email addresses (`username`, `userId`, `email`)
- API keys, tokens, secrets, passwords, or auth headers (`apiKey`, `accessToken`, `token`, `secret`, `password`, `authHeader`)
- Unconsented replay data (`replayData`)

`check_regression.py` rejects any payload containing forbidden keys recursively (normalized case-insensitive check across dicts and lists).

## 7. Release Gate Checklist (`#31724`)

### Verified on Devbox (`isolated`, `local`, `2026-12-25`)

Baseline file: [`pkgs/id/benchmarks/vm/baselines.json`](../pkgs/id/benchmarks/vm/baselines.json) (measured on `Intel(R) Xeon(R) CPU @ 2.30GHz`, 4 vCPUs, 16 GiB RAM, `Linux 6.18.65 x64`, `node v22.23.5`).

- [x] `vm-result-v1.schema.json` Draft 2020-12 schema with `additionalProperties: false` on every object.
- [x] `chip8-micro-js` deterministic golden SHA-256 baseline (`isolated`, `local`, 3 reps × 120 frames, `0` skipped ticks).
- [x] `wasm4-micro-wasm` real MVP WebAssembly module (`WebAssembly.validate` + `compile` + `instantiate`, 535 bytes, 160×160 2bpp framebuffer, 3 reps × 120 frames, `0` skipped ticks).
- [x] `check_regression.py` strict `#3352` CLI, stdlib schema check, recursive privacy check, determinism check, and repeated-p95 regression gate.
- [x] `pkgs/id/crates/id-worlds/src/vm_observability.rs` sibling telemetry module (`sandbox.rs` untouched).
- [x] `pkgs/id-explorer/platforms/diagnostics-panel.mjs` accessible text / escaped HTML / safe DOM panel.
- [x] `.github/workflows/vm-bench.yml` nightly (`07:17 UTC`) + manual dispatch workflow, actionlint-clean, SHA-pinned.

### `physical-pending` (NOT Verified — Never Extrapolated)

- [ ] `android-webview-midrange` (`tier: android-webview`, `isolation: physical`, `status: physical-pending`, `measured: null`).
- [ ] `android-webview-lowend` (`tier: android-webview`, `isolation: physical`, `status: physical-pending`, `measured: null`).
- [ ] `desktop-arm64` (`tier: native`, `isolation: physical`, `status: physical-pending`, `measured: null`).
- [ ] Native `wasmtime-aot` vs `wasmtime-interp` vs `wasmi` comparative run on a runner with Wasmtime/Cargo offline cache provisioned.
