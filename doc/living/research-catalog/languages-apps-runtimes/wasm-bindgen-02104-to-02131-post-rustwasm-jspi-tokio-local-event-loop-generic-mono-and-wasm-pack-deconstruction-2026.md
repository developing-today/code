# `wasm-bindgen` `0.2.104`–`0.2.131` (2025–2026): Post-`rustwasm` Governance, JSPI, Tokio `1.55` `LocalEventLoop`, `experimental_generic_mono`, `--split-debug-info`, and `wasm-pack` Deconstruction

- **Slug**: `wasm-bindgen-02104-to-02131-post-rustwasm-jspi-tokio-local-event-loop-generic-mono-and-wasm-pack-deconstruction-2026`
- **Category**: Languages, Apps & Runtimes (`research-library-lane3`)
- **Status**: Completed
- **Last Researched**: `2026-12-29`
- **Next Refresh**: `2027-03-29`
- **Tracking / Refs**: `Refs #20785`
- **Related Catalog Articles**:
  - [`cloudflare-workers-rs-08-to-09-and-wasm-bindgen-2026-panic-unwind-abort-recovery-emscripten-and-workerd-abi-2026.md`](./cloudflare-workers-rs-08-to-09-and-wasm-bindgen-2026-panic-unwind-abort-recovery-emscripten-and-workerd-abi-2026.md)
  - [`rust-wasm-component-targets-wasm32-none-component-and-wasm32-webp2-vs-wasm-bindgen-for-id-and-roc-2026.md`](./rust-wasm-component-targets-wasm32-none-component-and-wasm32-webp2-vs-wasm-bindgen-for-id-and-roc-2026.md)
  - [`binaryen-wasm-opt-version-125-to-134a-wasm-30-stack-switching-wide-arithmetic-fp16-simd-and-wasm-split-2026.md`](./binaryen-wasm-opt-version-125-to-134a-wasm-30-stack-switching-wide-arithmetic-fp16-simd-and-wasm-split-2026.md)
  - [`napi-rs-v3-2025-2026-node-api-c-abi-wasm32-wasip1-threads-emnapi-use-napi-cross-and-nodejs-26-lts-vs-wasm-bindgen-and-ubrn-for-launchpad-and-id-2026.md`](./napi-rs-v3-2025-2026-node-api-c-abi-wasm32-wasip1-threads-emnapi-use-napi-cross-and-nodejs-26-lts-vs-wasm-bindgen-and-ubrn-for-launchpad-and-id-2026.md)
  - [`tokio-148-to-1550-2025-2026-localruntime-wasm32-wasip2-io-uring-lifo-revert-waker-panic-hardening-and-lts-policy-for-id-and-fleet-2026.md`](./tokio-148-to-1550-2025-2026-localruntime-wasm32-wasip2-io-uring-lifo-revert-waker-panic-hardening-and-lts-policy-for-id-and-fleet-2026.md)
  - [`blazesym-027-split-dwarf-dwp-limits-gsym-and-nix-debuginfod-symbolication-for-rust-android-and-fleet-2026.md`](./blazesym-027-split-dwarf-dwp-limits-gsym-and-nix-debuginfod-symbolication-for-rust-android-and-fleet-2026.md)
  - [`emscripten-4x-and-dotnet-10-11-nativeaot-2025-2026-emdawnwebgpu-wasm64-jspi-coreclr-mobile-c-abi-and-wasm-tradeoffs-for-id-and-roc-2026.md`](./emscripten-4x-and-dotnet-10-11-nativeaot-2025-2026-emdawnwebgpu-wasm64-jspi-coreclr-mobile-c-abi-and-wasm-tradeoffs-for-id-and-roc-2026.md)
  - [`crane-021-to-0240-2025-2026-nix-incremental-rust-builds-builddepsonly-use-zstd-cross-toolchain-and-hakari-r2-cache-for-developing-today-code-2026.md`](./crane-021-to-0240-2025-2026-nix-incremental-rust-builds-builddepsonly-use-zstd-cross-toolchain-and-hakari-r2-cache-for-developing-today-code-2026.md)

## Executive Summary

Following the Rust Project's July 2025 sunset and August 2025 archival of the legacy `rustwasm` GitHub organization, `wasm-bindgen` transitioned to an independent maintainer organization (`wasm-bindgen/wasm-bindgen`) and entered its fastest technical release cadence in years, shipping 28 releases between `0.2.104` (September 2025) and **`0.2.131` (December 24, 2026)**. Across 2026, `wasm-bindgen` evolved from a synchronous JS-glue generator into a modern WebAssembly 3.0–era ABI bridge supporting:

1. **Production `panic = "unwind"` across the Wasm–JS boundary (`0.2.109`–`0.2.127`)**, including fixes for LLVM 22's `env.__cpp_exception` bare-module import regression (`#4929`/`#4938`) and a critical shadow-stack (`__stack_pointer`) frame leak on unwinding exports (`#5244`).
2. **Experimental JS Promise Integration (JSPI, `0.2.128`, `#5193`)** via `#[wasm_bindgen(jspi)]` and `#[wasm_bindgen(suspending)]`, enabling synchronous Rust call trees to suspend on JS `Promise`s without coloring every intermediate function `async`.
3. **Host-driven Tokio `1.55` `LocalEventLoop` integration (`0.2.131`, `#5466`/`#5467`/`#5485`)**, eliminating custom Tokio/mio forks and exposing `EventLoop::enter` and `EventLoop::spawn` for per-instance host isolation (explicitly targeting patterns like Cloudflare Durable Objects and `ctx.waitUntil`).
4. **Monomorphized generic imports (`#[wasm_bindgen(experimental_generic_mono)]`, `0.2.128`, `#5230`/`#5272`/`#5290`/`#5314`)** and **split DWARF extraction (`--split-debug-info` / `--debug-info-url`, `0.2.128`, `#5279`)**, alongside stabilized `js_sys::Temporal` bindings (`0.2.131`, `#5417`) and `--ts-typed-array-buffers` (`0.2.128`, `#5263`).
5. **Deconstruction of `wasm-pack` in CI and Nix**: while community-maintained `drager/wasm-pack` continued shipping (`0.14.0` in Jan 2026 through `0.15.1` in Nov 2026), production Rust/Wasm teams increasingly replace `wasm-pack` with explicit `cargo build --target wasm32-unknown-unknown` + pinned `wasm-bindgen-cli` + glibc-linked `wasm-opt` to eliminate `wasm-pack`'s musl-allocator `wasm-opt` slowdown (reported at up to ~10× slower on Linux) and serial single-bundle bottleneck.

For `developing-today/code` (`id`, `Launchpad`, `Super`, `Roc` web/playground targets, and Nix/Cloudflare R2 CI), `wasm-bindgen 0.2.131` is the immediate baseline to pin—paired with an explicit Nix-pinned `wasm-bindgen-cli = "0.2.131"` + `binaryen` pipeline rather than `wasm-pack`—while auditing any `#[wasm_bindgen(catch)]` + `strip = true` builds against the `0.2.130` `externref` leak (`#5493`).

---

## 1. History, Governance & MSRV Evolution (2025–2026)

### 1.1 Sunsetting `rustwasm` and the `wasm-bindgen/wasm-bindgen` Transition (Verified)

- **July 21, 2025**: The Rust Project published _"Sunsetting the rustwasm GitHub org"_ on the Inside Rust blog, archiving the legacy `rustwasm` GitHub organization in August 2025.
- **`wasm-bindgen` stewardship**: The core crates (`wasm-bindgen`, `wasm-bindgen-cli`, `js-sys`, `web-sys`, `wasm-bindgen-futures`, `wasm-bindgen-test`) migrated to [`github.com/wasm-bindgen/wasm-bindgen`](https://github.com/wasm-bindgen/wasm-bindgen) (dual-licensed `MIT OR Apache-2.0`; verified at 9,248 stars, 1,285 forks, and 786,704,220 crates.io downloads as of December 26, 2026).
- **`wasm-pack` stewardship**: `wasm-pack` moved to community maintenance under `drager/wasm-pack`, shipping `0.14.0` (January 2026) and `0.15.x` (`0.15.1` by November 2026) and remaining packaged in Debian, though its upstream recommendation in Rust/Wasm build guides weakened sharply in favor of direct `wasm-bindgen-cli` pipelines.

### 1.2 Rolling Two-Tier MSRV Policy (Verified)

`wasm-bindgen` explicitly splits its MSRV policy into a **2-year rolling window for crates.io libraries** and a **shorter window for CLI/support crates** (driven by `walrus` and Wasm binary-rewriting dependencies), with MSRV bumps permitted in `0.2.x` patch releases:

| Release   | Date         | Library MSRV | CLI MSRV | Notable Driver                      |
| --------- | ------------ | ------------ | -------- | ----------------------------------- |
| `0.2.93`  | `2024-08-13` | `1.57`       | `1.76`   | Pre-transition baseline             |
| `0.2.103` | `2025-09-17` | `1.57`       | `1.82`   | First post-`rustwasm` CLI bump      |
| `0.2.106` | `2025-11-27` | `1.71`       | `1.82`   | Library 2-year MSRV catch-up        |
| `0.2.118` | `2026-04-10` | `1.77`       | `1.86`   | Mid-2026 CLI & macro modernization  |
| `0.2.129` | `2026-09-23` | `1.81`       | `1.86`   | Library bump to Rust 1.81           |
| `0.2.131` | `2026-12-24` | `1.81`       | `1.88`   | `walrus 0.29` requirement (`#5495`) |

---

## 2. Architecture & 2026 Capability Milestones

`wasm-bindgen` operates in two stages: (1) compile-time procedural macros (`#[wasm_bindgen]`) emit custom Wasm descriptor sections (`__wasm_bindgen_unstable`) and thin ABI shims; (2) the post-link `wasm-bindgen` CLI parses the `.wasm` module with `walrus`, rewrites adapter trampolines (using `externref` reference-types tables when available, or JS heap slabs as fallback), strips internal descriptors, runs Wasm GC passes, and emits target-specific JS/TS glue (`bundler`, `web`, `nodejs`, `deno`, `no-modules`).

### 2.1 `panic = "unwind"` Across the Wasm–JS Boundary (`0.2.109`–`0.2.127`, Verified)

- **LLVM 22 `env.__cpp_exception` fix (`0.2.109`, `#4929`/`#4938`)**: When Rust nightly updated to LLVM 22 in February 2026, `panic=unwind` began emitting `(import "env" "__cpp_exception" (tag ...))`, which `wasm-bindgen` previously passed through as a bare ES import (`import * as import7 from "env"`), breaking browsers without import maps. `0.2.109` added CLI handling alongside upstream `rust-lang/rust#152241`.
- **Shadow-stack leak fix (`0.2.127`, `#5244`)**: Previously, when a Rust `panic = "unwind"` exception unwound out of a Wasm export, `__stack_pointer` was not restored, leaking shadow-stack frames on every panic until the shadow stack overflowed with `memory access out of bounds` (Node) or `Module terminated` (poisoned instances). `0.2.127` restores `__stack_pointer` on unwind and sets `PanicError`'s `.name` from a string literal (`#5260`) so it survives JS minification.

### 2.2 Experimental JS Promise Integration (`JSPI`, `0.2.128`, `#5193`, Verified)

- **Standards context**: WebAssembly 3.0 finalized in September 2025 (Memory64, multiple memories, WasmGC, typed references, tail calls, exception handling, relaxed SIMD, JS string builtins), and **JSPI** (letting synchronous Wasm stacks suspend on JS `Promise`s) shipped in Chrome 137 and Firefox 153.
- **`wasm-bindgen` surface (`0.2.128`)**:
  - `#[wasm_bindgen(jspi)]` marks sync or `async` exports as JSPI entry points.
  - `#[wasm_bindgen(suspending)]` marks JS imports whose returned `Promise` suspends the Wasm stack until settled.
  - `js_sys::futures::jspi_block_on_promise` blocks synchronously on any `Promise` inside a sync Rust function; `spawn_local` is context-aware so tasks spawned inside a JSPI context can suspend anywhere in their call tree.
  - Compatible with `catch` (JS rejections become `Err`), `async`, and `panic = "unwind"`. Still emits an experimental compiler warning.

### 2.3 Host-Driven Tokio `1.55` `LocalEventLoop` (`0.2.131`, `#5466`/`#5467`/`#5485`, Verified)

- In `0.2.131` (December 24, 2026), `#[wasm_bindgen(experimental_tokio)]` moved onto **Tokio `1.55`'s host-driven `LocalEventLoop`** (behind `--cfg tokio_unstable`, requiring **Emscripten `6.0.12+`**), removing the earlier custom Tokio/mio forks and `--cfg tokio_unstable_jspi_hooks`.
- Exposes a single hosted type `js_sys::futures::tokio::EventLoop` (re-exported as `wasm_bindgen_futures::tokio::EventLoop`):
  - `EventLoop::current().schedule` / `EventLoop::new().schedule` / `EventLoop::from_builder(&mut builder)?.set_ambient()`.
  - `EventLoop::spawn` keeps an isolated loop alive past its root export—explicitly designed for background work like Cloudflare Workers `ctx.waitUntil`.
  - `EventLoop::enter` roots `experimental_tokio` exports on a host-owned loop—explicitly designed for **one event loop per Durable Object instance**.
- **Safety invariants enforced in `0.2.131`**: A `jspi, experimental_tokio` export rejects re-entrant second invocations while parked; JS exceptions thrown through a tick abort under either panic strategy; dropping a loop inside another loop's tick is permitted; `--cfg wasm_bindgen_unstable_tokio` is a compile-time error when combined with Wasm threads.

### 2.4 Monomorphized Generic Imports (`#[wasm_bindgen(experimental_generic_mono)]`, `0.2.128`, Verified)

- Historically, generic JS imports erased type parameters to `JsValue`, forcing boxing and runtime casts.
- `#5230`, `#5272`, `#5290`, and `#5314` introduced `#[wasm_bindgen(experimental_generic_mono)]` on individual imports or entire `extern "C"` blocks:
  - Emits one descriptor per concrete monomorphization so `u32` crosses as a JS number and `String` as a JS string without boxing.
  - Supports **class-level generic parameters** (`type Holder<T>`), concrete receivers (`this: &Holder<u32>`), constructors (`fn new<T>(value: T) -> Holder<T>`), higher-ranked `where` predicates, associated-type projections, inline lifetime bounds (`<'a: 'b, 'b, T>`), `impl Trait`, `async`, `catch`, and `slice_to_array`.

### 2.5 Split DWARF, TypeScript 5.7+ Buffers, `Temporal`, and Codegen Polish (`0.2.127`–`0.2.131`, Verified)

- **`--split-debug-info` & `--debug-info-url` (`0.2.128`, `#5279`)**: Extracts DWARF debug info out of the shipping `.wasm` into a separate `*_bg.debug.wasm` artifact with a recorded URL, enabling stripped production Wasm payloads with off-device/DevTools symbolication.
- **`--ts-typed-array-buffers` (`0.2.128`, `#5263`)**: Emits `Uint8Array<ArrayBuffer>` (requiring TypeScript 5.7+) for owned typed-array returns (`Vec<u8>`), reflecting that returned buffers are always fresh non-`SharedArrayBuffer` copies.
- **`js_sys::Temporal` stabilized (`0.2.131`, `#5417`)**: `js_sys::Temporal` and `Date::to_temporal_instant` graduated from `js_sys_unstable_apis` (still gated behind the `temporal` Cargo feature) now that TC39 Temporal is Stage 4 and unflagged in Firefox 139, Chrome 144, and Node 26.
- **`js_sys_unstable_apis` ergonomics (`0.2.131`, `#5446`, `#5442`)**: Small built-in string results (`Error::message`, `Date::to_iso_string`, `JSON::stringify`, `Intl` formatters) return `String` / `Option<String>` instead of `JsString`; `From<JsValue>` for `Error` subclasses wraps non-Error throwables into an error with `.cause` instead of performing an unchecked cast; `js_sys::Promise<T, E>` converts rejection reasons via `E: From<JsValue>` rather than `FromWasmAbi`.
- **CLI & runtime speedups**: `0.2.131` skips the second Wasm GC pass when deleted adapters were not the sole users of any Wasm item (`#5480`); `0.2.127` removed redundant copies on `Vec<String>` / `slice_to_array` returns and rejected `&mut` slices in `slice_to_array` at compile time (`#5261`); short ASCII strings bypass `TextDecoder` in generated glue; Emscripten output accesses `wasmExports['__wbindgen_start']` via bracket notation so `emcc -O3`/`-Os` minification no longer breaks glue (`0.2.127`).

---

## 3. Failure Modes, Footguns & Trade-offs

### 3.1 Critical 2026 Footguns (Verified)

1. **`externref` table slot leak on throwing `#[wasm_bindgen(catch)]` imports (`#5493`, surfaced in `0.2.130`)**:
   - In `0.2.130`, `wasm-bindgen` began detecting reference types even when `strip = true` stripped the `target_features` section, silently migrating stripped release builds from the JS heap slab to the `externref` table.
   - Because generated catch wrappers ran `let ret = shim(); take_last_exception()?; Ok(from_abi(ret))`, any throwing JS import returning `JsValue` (including `js_sys::Reflect::get`, `Function::call*`, `Iterator::next`, `JSON::parse`, and `serde-wasm-bindgen`) leaked 1 `externref` table slot per exception (`undefined` left permanently in `__wbindgen_externrefs`). Fixed upstream after `#5493`; **do not stay on `0.2.130` for long-lived browser/Worker sessions**.
2. **Exact CLI-to-crate version lock**:
   - `wasm-bindgen-cli` rejects any `.wasm` built with a differing `wasm-bindgen` crate version in `Cargo.lock`. Unpinned `cargo install wasm-bindgen-cli` in CI breaks silently whenever a patch release lands (28 times between Sep 2025 and Dec 2026).
3. **`js_namespace` symbol hash collision (`< 0.2.127`, `#5250`) & async non-JS-handle corruption (`0.2.109`–`0.2.126`, `#5249`)**:
   - Pre-`0.2.127` builds could silently invoke the wrong JS function when two imports shared a signature across different `js_namespace` values, or return corrupted data from `async fn f() -> u32;` imports. Always enforce `>= 0.2.131`.
4. **Threaded Wasm allocator overlap (`< 0.2.127`, `#5225`) & COOP/COEP headers**:
   - Pre-`0.2.127` reserved `wasm-bindgen`'s internal thread page at `__heap_base`, colliding with allocators that treat `[__heap_base, __heap_end]` as heap space; `0.2.127` moved the thread page after original initial memory. Browser threads still require `Cross-Origin-Opener-Policy` and `Cross-Origin-Embedder-Policy` headers, restricting third-party embeds.
5. **Wasm linear memory growth & typed-array detachment**:
   - Wasm32 memory grows in 64 KiB pages up to 4 GiB and never shrinks; every `memory.grow` detaches live JS `TypedArray` views. Wasm64 (Memory64) shipped in Chrome 133 / Firefox 134, but SpiderMonkey measured 10% to >100% overhead from 64-bit bounds checks—avoid Wasm64 unless >4 GiB is mandatory.

### 3.2 `wasm-pack` Deconstruction vs. Direct Nix/CI Pipeline (Verified + Practitioner Reports)

Practitioner analysis (e.g., Nick Babcock, Sep 2025) documented four structural liabilities in `wasm-pack`:

- **Musl-linked `wasm-opt` slowdown**: `wasm-pack`'s bundled Linux `wasm-opt` uses the default musl allocator, causing reported build-time regressions of up to **~10×** on large Wasm modules compared to glibc-linked or mimalloc-linked `wasm-opt`.
- **Serial pipeline**: `wasm-pack` executes `cargo build` → `wasm-bindgen` → `wasm-opt` serially for one crate at a time, preventing workspace-wide `cargo build` fan-out.
- **Unwanted `package.json` synthesis & lagging Cargo profile support**: Generated `package.json` files rarely match modern monorepo/Vite/Rolldown setups.
- **Recommended replacement**: Drive `cargo build --target wasm32-unknown-unknown --profile <p>`, then invoke Nix-pinned `wasm-bindgen --target web --split-debug-info` and glibc/system `wasm-opt` in parallel per artifact, running browser/Node tests via `CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUNNER=wasm-bindgen-test-runner` or `vitest` browser mode (especially for Web Workers).

### 3.3 `wasm-bindgen` vs. Wasm Component Model (`wit-bindgen` / `jco`) & Raw Exports

- **Use `wasm-bindgen` (`0.2.131`)** when targeting browsers, Cloudflare Workers (`workers-rs`), or Node/Deno JS hosts that need direct DOM/WebGPU/WebTransport (`web-sys`), `js-sys::Temporal`, JSPI, or Tokio `LocalEventLoop`.
- **Use `wit-bindgen` + Component Model (`wasm32-wasip2`/`wasip3`)** for polyglot server/plugin sandboxes (`Wasmtime`, `Fleet`, `Roc` plugins) where host-language independence and capability isolation matter more than direct DOM bindings.
- **Use raw `#[no_mangle] extern "C"` exports** (zero `wasm-bindgen`) only for tiny, self-contained compute kernels (<30 KB) with fixed linear memory and no JS object graph interaction.

---

## 4. Benchmarks, Performance & Verification Posture

- **Verified metrics**:
  - `wasm-bindgen 0.2.131` (Dec 24, 2026): 9,248 GitHub stars, 1,285 forks, 786.7M+ crates.io downloads.
  - Native vs. Wasm32 compute: practitioner benchmarks on pixel/codec hot paths report native Rust ~1.5× faster than Wasm32 at ≥1024px, while Wasm delivers deterministic frame times (e.g., 1.6 ms window vs. 9 ms jitter in JIT-tuned JS).
  - Wasm64 bounds-check tax: SpiderMonkey measured 10% to >100% slower than Wasm32.
- **Upstream/practitioner claims (unverified locally in this repo)**:
  - Skipping the second Wasm GC pass (`#5480`) reduces CLI post-processing latency on large modules.
  - Replacing `wasm-pack`'s musl `wasm-opt` with a pinned glibc/mimalloc `wasm-opt` yielded ~10× faster optimization in reported Linux CI builds.
- **Speculation / watch items**:
  - Stabilization timeline for `experimental_generic_mono`, `jspi`, and `experimental_tokio` (all currently behind experimental attributes/flags and subject to breaking changes in `0.2.132+`).
  - Interaction between `wasm-bindgen`'s `externref`/JSPI codegen and future Wasm Component Model JS transpilation (`jco`) convergence.

---

## 5. Cross-Platform, Wasm & Android Implications

- **Browser & Desktop WebViews (Tauri / Launchpad / `id` web)**: Always pass `--target web` (or `bundler` for Vite/Rolldown) + `--ts-typed-array-buffers` (TS 5.7+) + `--split-debug-info` so production bundles stay small while `*_bg.debug.wasm` can be uploaded to symbolication storage.
- **Cloudflare Workers & Durable Objects**: `0.2.131`'s `EventLoop::enter` (per-Durable Object) and `EventLoop::spawn` (`ctx.waitUntil`) directly unlock idiomatic Tokio `1.55` async Rust inside `workerd` without maintaining patched Tokio forks—though `experimental_tokio` currently requires Emscripten `6.0.12+` and remains unstable.
- **Android**: `wasm-bindgen` is strictly for JS-hosted Wasm (WebViews, PWA/browser targets, or embedded JS runtimes); native Android apps in `id` should continue using `UniFFI` / `Diplomat` / `jni-rs` over 16 KB–aligned native `.so` libraries rather than routing through a WebView Wasm bridge.
- **Roc Web Playground & Wasm Modules**: Roc's Zig compiler Wasm playground and browser host shims benefit from `wasm-bindgen 0.2.131`'s `panic=unwind` shadow-stack fix (`#5244`) and `--split-debug-info` when embedded inside Rust/Wasm web hosts.

---

## 6. Concrete Relevance & Actionable Ideas for `developing-today/code`

1. **Pin `wasm-bindgen = "=0.2.131"` and Nix-matched `wasm-bindgen-cli` across workspace & CI**: Eliminate version-skew failures and bypass the `0.2.130` `externref` catch-leak (`#5493`) and `< 0.2.127` `__stack_pointer` unwind leak (`#5244`) / `js_namespace` collision (`#5250`).
2. **Replace any `wasm-pack` invocations with a Nix/Crane `cargo build` → `wasm-bindgen-cli` → glibc `wasm-opt` pipeline**: Unlocks parallel multi-crate Wasm fan-out, custom Cargo profiles, `--split-debug-info`, and avoids the musl `wasm-opt` 10× Linux slowdown.
3. **Adopt `--ts-typed-array-buffers` + `--split-debug-info` in `id` / `Launchpad` web builds**: Tightens TypeScript 5.7+ type safety on `Vec<u8>` returns and integrates `*_bg.debug.wasm` cleanly with our split-DWARF symbolication strategy.
4. **Track `0.2.131` `EventLoop::enter` / `EventLoop::spawn` + JSPI for Cloudflare Durable Objects & `Super`**: Prototype behind a feature flag on a non-production Worker branch once Emscripten `6.0.12+` / `workers-rs` alignment settles, rather than taking a production dependency while still `experimental_tokio`.
5. **Add a CI regression test for `externref_heap_live_count()`**: For any crate using `#[wasm_bindgen(catch)]` or `serde-wasm-bindgen` with `strip = true`, assert `externref_heap_live_count()` returns to baseline after caught JS exceptions.

---

## 7. Primary Sources & Citations

- `wasm-bindgen/wasm-bindgen` repository, README, MSRV history & Release `0.2.131` (`2026-12-24`, `#5564`): https://github.com/wasm-bindgen/wasm-bindgen
- `wasm-bindgen` GitHub Releases (`0.2.131` Tokio `1.55` `LocalEventLoop`, `Temporal`, `walrus 0.29` CLI MSRV `1.88`, GC pass skip): https://github.com/rustwasm/wasm-bindgen/releases
- `wasm-bindgen` `0.2.128` release notes (`experimental_generic_mono`, JSPI `#5193`, `--split-debug-info` `#5279`, `--ts-typed-array-buffers` `#5263`): https://sourceforge.net/projects/wasm-bindgen.mirror/files/0.2.128/
- `wasm-bindgen` `0.2.127` release notes (`__stack_pointer` unwind leak `#5244`, `js_namespace` hash collision `#5250`, async import descriptor `#5249`, threaded memory layout `#5225`, `slice_to_array` `#5261`): https://sourceforge.net/projects/wasm-bindgen.mirror/files/0.2.127/
- `wasm-bindgen` Issue `#5493` (_Throwing `catch` import that returns a `JsValue` leaks an `externref` slot_): https://github.com/wasm-bindgen/wasm-bindgen/issues/5493
- `wasm-bindgen` Issue `#4929` (_LLVM 22 `panic=unwind` `env` module import for `__cpp_exception`_): https://github.com/wasm-bindgen/wasm-bindgen/issues/4929
- `wasm-bindgen` Issue `#5496` (_`wasm-bindgen-test`: support `minicov 0.3.9` / LLVM 23_): https://github.com/wasm-bindgen/wasm-bindgen/issues/5496
- Inside Rust Blog — _Sunsetting the `rustwasm` GitHub org_ (July 21, 2025): https://blog.rust-lang.org/inside-rust/2025/07/21/sunsetting-the-rustwasm-github-org/
- Nick Babcock — _Life after `wasm-pack`: an opinionated deconstruction_ (September 18, 2025): https://nickb.dev/blog/life-after-wasm-pack-an-opinionated-deconstruction/
- Cyrus Sarkosh — _When WebAssembly is worth it in the browser_ (November 21, 2026): https://csarko.sh/research/when-webassembly-is-worth-it
- XERJ live registry snapshot for `wasm-bindgen 0.2.131` (December 26, 2026): https://xerj.org/rust/wasm-bindgen-rust-javascript-interop
- `wasm-bindgen` Docs.rs release history: https://docs.rs/crate/wasm-bindgen/latest
- Debian Package Tracker — `wasm-pack` `0.14` / `0.15`: https://packages.qa.debian.org/wasm-pack
