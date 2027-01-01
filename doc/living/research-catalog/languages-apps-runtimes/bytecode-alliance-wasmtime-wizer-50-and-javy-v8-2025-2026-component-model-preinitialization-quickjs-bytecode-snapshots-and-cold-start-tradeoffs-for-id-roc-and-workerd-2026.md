# Bytecode Alliance `wasmtime-wizer` (`49`–`50.0.1`) & `Javy` (`v5`–`v8.1.1+`, 2025–2026): Component-Model Wasm Pre-Initialization, QuickJS Bytecode Snapshots & Cold-Start Trade-Offs for `id`, `Roc`, and `workerd`

- **Catalog lane**: Languages, Apps & Runtimes (Lane 3)
- **Batch**: `research-library-lane3-b197-v1`
- **Status**: `r2` deep-dive reference (verified against `docs.rs/wasmtime-wizer` `49.0.2`–`50.0.1`, `bytecodealliance/wasmtime` CI/audits, and `bytecodealliance/javy` `v5.0.3`–`v8.1.1+` releases as of December 2026)
- **Scope**: **`wasmtime-wizer` (`49`–`50.0.1`)** (Wizer merged into the Wasmtime monorepo with `component-model` pre-initialization) and **`Javy` (`v5` → `v8.1.1+`, July 2026)** (JS-to-Wasm toolchain pairing `rquickjs` + Wizer + `wit-component` + `javy-profiler`) — contrasted against [Extism & Wasmtime `48` LTS](./extism-v112-to-wasmtime-48-lts-2025-2026-wasm-plugin-pool-fuel-helm4-and-component-model-tradeoffs-2026.md), [Embedded JS Runtimes (`quickjs-ng`, `rquickjs`, Boa, Hermes)](./embedded-js-runtimes-2025-2026-quickjs-ng-rquickjs-rustsec-2026-0709-vs-boa-022-brimstone-and-hermes-v1-for-id-launchpad-and-android-2026.md), [Rust Wasm Component Targets](./rust-wasm-component-targets-wasm32-none-component-and-wasm32-webp2-vs-wasm-bindgen-for-id-and-roc-2026.md), and [Cloudflare `workers-rs` / `workerd`](./cloudflare-workers-rs-08-to-09-and-wasm-bindgen-2026-panic-unwind-abort-recovery-emscripten-and-workerd-abi-2026.md) for **`id`**, **`Roc`**, **`Launchpad`**, and **`fleet`**.

---

## 1. Executive Summary & Architectural Verdict

**Wizer** (the Bytecode Alliance's WebAssembly pre-initializer) instantiates a Wasm module or Component at _build time_, executes its initialization function, and snapshots the resulting linear memory and global values back into static data segments inside a new `.wasm` binary—cutting runtime cold-start initialization to near zero. In 2025–2026, Wizer graduated directly into the **Wasmtime monorepo as `wasmtime-wizer` (`49.0.2` → `50.0.1`)**, gaining first-class **WebAssembly Component Model** pre-initialization (`Wizer::instrument_component`, `WasmtimeWizerComponent`, `ComponentInstanceState`) ([Docs.rs `wasmtime-wizer 50.0.1`](https://docs.rs/wasmtime-wizer); [Wasmtime `audits.toml`, Dec 2026](https://github.com/bytecodealliance/wasmtime/blob/main/supply-chain/audits.toml)). Built atop Wizer, **`Javy` (`v5` → `v8.1.1+`, Jul 2026)** compiles JavaScript into pre-initialized QuickJS Wasm modules/components using `rquickjs`, `wit-component`, and a new `javy-profiler` ([Javy Releases, Jul 30, 2026](https://github.com/bytecodealliance/javy/releases)).

For **`id`**, **`Roc`**, **`Launchpad`**, and **`fleet`**:

1. **Use `wasmtime-wizer 50.x` in build pipelines for heavy Wasm/Component plugins**: Any `id` plugin, `Roc` Wasm cartridge, or Cloudflare `workerd` module that parses lookup tables, regex automata, or schema graphs at startup can snapshot that work once at Nix/CI build time.
2. **Enforce a strict zero-secret, deterministic pre-init contract**: Any PRNG seed, wall-clock timestamp, or environment variable touched during Wizer execution is **permanently baked into the output `.wasm` data segments**—a classic security and replay-determinism footgun.
3. **Keep native Rust/Roc Wasm Components as our default plugin target, reserving `Javy v8+` strictly for user-authored JS sandboxes**: Because `Javy` embeds QuickJS and breaks bytecode compatibility across `rquickjs` upgrades, it carries heavier binary overhead and tighter plugin-version coupling than compiling Rust or Roc directly to Wasm Components.

---

## 2. `wasmtime-wizer` (`49`–`50.0.1`): Component-Model Pre-Initialization Architecture

- **Monorepo Consolidation**: Previously maintained as standalone `bytecodealliance/wizer`, pre-initialization now lives in `bytecodealliance/wasmtime` as `wasmtime-wizer` (version-locked to Wasmtime `49.0.2` / `50.0.1` and tested in Wasmtime's main CI alongside `component-model-async-bytes`) ([Wasmtime CI](https://github.com/bytecodealliance/wasmtime/actions/runs/24682682664); [Docs.rs `wasmtime-wizer 50.0.1`](https://docs.rs/wasmtime-wizer/latest/src/wasmtime_wizer/parse.rs.html)).
- **Core vs. Component Instrumentation**:
  - **Core Modules**: `ModuleContext` + `WasmtimeWizer` (`InstanceState`) snapshots linear memories and globals after running the initialization export.
  - **Wasm Components (`component-model` feature)**: `Wizer::instrument_component` + `ComponentContext` + `WasmtimeWizerComponent` (`ComponentInstanceState`) enables pre-initializing multi-module Component Model graphs cleanly ([Docs.rs `wasmtime-wizer`](https://docs.rs/wasmtime-wizer)).
- **Explicit Type & Semantic Constraints**:
  - **`SnapshotVal` excludes Wasm reference types**: `funcref`/`externref` values cannot be serialized into snapshots—pre-initialized state must live in linear memory and value-typed globals (`i32`/`i64`/`f32`/`f64`/`v128`).
  - **Binary-Size vs. Cold-Start Trade-Off**: Pre-initializing large heap allocations inflates `.wasm` static data segments (though gzip/brotli compression and sparse zero-page trimming mitigate network transfer size).

---

## 3. `Javy` (`v5.0.3` → `v8.1.1+`, 2025–2026) Evolution & Failure Modes

| Release                | Date                    | Key Changes & Breaking Boundaries                                                                                                                                                                                                                               |
| :--------------------- | :---------------------- | :-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`v6.0.0`**           | Aug 29, 2025            | Breaking `javy-plugin-api` redesign; decoupled config schema API from WASI ([Javy Releases](https://github.com/bytecodealliance/javy/releases))                                                                                                                 |
| **`v7.0.0`–`v7.0.1`**  | Sep–Oct 2025            | Removed legacy `compile` command; added Windows AArch64; updated Wizer/Wasmtime & `swc_core` (`26.4.5`); added `string_normalize` intrinsic                                                                                                                     |
| **`v8.0.0`–`v8.1.1`+** | Nov 2025 – Jul 30, 2026 | Upgraded to `rquickjs v0.11`, `wit-component 0.244`, `wasmparser 0.244`, `swc_core 56`; added **`javy-profiler`** (#1213, #1226); changed default plugin import namespace due to QuickJS bytecode format break; pinned Rust `1.92` workaround for a WASI P2 bug |

### Operational Pitfalls

- **QuickJS Bytecode Coupling**: As demonstrated in Javy's July 2026 release notes, bumping `rquickjs` invalidates previously emitted QuickJS bytecode, requiring a new default-plugin import namespace. Hosts running dynamically linked Javy modules must version-pin their QuickJS provider plugin alongside guest modules.
- **No JIT**: Because QuickJS executes bytecode inside Wasm without a JS JIT, compute-heavy JS workloads run significantly slower than native Rust/Roc Wasm or V8/`workerd` native JS isolates.

---

## 4. Comparison Matrix: Pre-Initialized Wasm & JS Plugin Toolchains (2026)

| Approach                                                | Engine / Mechanism                           | Cold Start            | Peak Compute         | Binary Footprint                      | Fit for `id`, `Roc` & `Launchpad`                                                                                                                                                                                 |
| :------------------------------------------------------ | :------------------------------------------- | :-------------------- | :------------------- | :------------------------------------ | :---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Rust / Roc → Wasm Component + `wasmtime-wizer 50.x`** | AOT Cranelift + build-time memory snapshot   | **Sub-ms**            | **Near-native**      | Small–Medium (data-segment trade-off) | **Default** for `id` plugins & `workerd` compute kernels                                                                                                                                                          |
| **`Javy v8.1+` (QuickJS + Wizer)**                      | Pre-initialized QuickJS bytecode inside Wasm | Fast (parser skipped) | Moderate (no JS JIT) | Larger (QuickJS runtime + bytecode)   | **Optional** strictly for untrusted user JS plugins in Wasmtime                                                                                                                                                   |
| **Cloudflare `workerd` Native JS Isolate**              | V8 isolate snapshots                         | Sub-ms (V8 snapshots) | High (V8 TurboFan)   | Tiny JS bundle                        | **Default** for edge JS/TS workers on Launchpad ([sibling](./cloudflare-workers-rs-08-to-09-and-wasm-bindgen-2026-panic-unwind-abort-recovery-emscripten-and-workerd-abi-2026.md))                                |
| **In-Process `quickjs-ng` / `mlua`**                    | Native C/Rust FFI sandbox                    | Sub-ms                | Moderate             | Tiny                                  | Local host scripting where Wasm overhead isn't needed ([sibling](./embedded-js-runtimes-2025-2026-quickjs-ng-rquickjs-rustsec-2026-0709-vs-boa-022-brimstone-and-hermes-v1-for-id-launchpad-and-android-2026.md)) |

---

## 5. Sources & References

1. [Docs.rs — `wasmtime_wizer` (`49.0.2`–`50.0.1`)](https://docs.rs/wasmtime-wizer) — Verified `Wizer`, `Wizer::instrument_component`, `ComponentContext`, `WasmtimeWizerComponent`, `ComponentInstanceState`, and `SnapshotVal` non-reference-type constraint.
2. [Docs.rs — `wasmtime-wizer 50.0.1` (`parse.rs`)](https://docs.rs/wasmtime-wizer/latest/src/wasmtime_wizer/parse.rs.html) — Verified `50.0.1` monorepo release and core-vs-component parsing boundary.
3. [GitHub — `bytecodealliance/wasmtime` (`supply-chain/audits.toml`)](https://github.com/bytecodealliance/wasmtime/blob/main/supply-chain/audits.toml) — Verified Bytecode Alliance ownership and `wasmtime-wizer` monorepo integration.
4. [GitHub — `bytecodealliance/javy` Releases (`v5.0.3`–`v8.1.1+`, Jul 30, 2026)](https://github.com/bytecodealliance/javy/releases) — Verified `v6.0.0` plugin API break, `v7.0.0` `compile` removal & Windows AArch64, `v8.1.1` `rquickjs v0.11` / `wit-component 0.244` / `swc_core 56`, `javy-profiler`, and QuickJS bytecode namespace break.

### Related Sibling Catalog References

- [Extism `v1.12` to Wasmtime `48` LTS (2025–2026): Plugin Pools, Fuel & Component Model Trade-Offs](./extism-v112-to-wasmtime-48-lts-2025-2026-wasm-plugin-pool-fuel-helm4-and-component-model-tradeoffs-2026.md)
- [Embedded JS Runtimes (2025–2026): `quickjs-ng`, `rquickjs`, Boa `0.22`, Brimstone & Hermes v1](./embedded-js-runtimes-2025-2026-quickjs-ng-rquickjs-rustsec-2026-0709-vs-boa-022-brimstone-and-hermes-v1-for-id-launchpad-and-android-2026.md)
- [Rust Wasm Component Targets (`wasm32-none-component`, `wasm32-webp2`) vs. `wasm-bindgen`](./rust-wasm-component-targets-wasm32-none-component-and-wasm32-webp2-vs-wasm-bindgen-for-id-and-roc-2026.md)
- [Cloudflare `workers-rs` `0.8`–`0.9` & `wasm-bindgen` (2026): Panic Recovery & `workerd` ABI](./cloudflare-workers-rs-08-to-09-and-wasm-bindgen-2026-panic-unwind-abort-recovery-emscripten-and-workerd-abi-2026.md)
