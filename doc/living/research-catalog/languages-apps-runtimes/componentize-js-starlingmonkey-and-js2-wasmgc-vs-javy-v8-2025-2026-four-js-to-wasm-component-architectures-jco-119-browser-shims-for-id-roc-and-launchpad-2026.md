# `ComponentizeJS` & `StarlingMonkey` vs. `Javy v8` and `js²` WasmGC (2025–2026): Four JavaScript-to-Wasm Component Architectures, `jco 1.19` Browser Shims & Trade-Offs for `id`, `Roc`, and `Launchpad`

- **Catalog lane**: Languages, Apps & Runtimes (Lane 3)
- **Batch**: `research-library-lane3-b198-v1`
- **Status**: `r2` deep-dive reference (verified against Bytecode Alliance `ComponentizeJS` / `StarlingMonkey` / `jco 1.19.0`, `WASI 0.3.2` Oct 2026 status, and Loopdive's `js²` WasmGC whitepaper May 2026 as of December 2026)
- **Scope**: **Bytecode Alliance `ComponentizeJS` & `StarlingMonkey`** (SpiderMonkey + Wizer JS-to-Wasm Component runtime), **`@bytecodealliance/jco` (`1.19.0`, Apr 2026)** browser transpilation, and **`js²` (May 2026)** direct AOT JS-to-WasmGC compilation — contrasted against [Bytecode Alliance `wasmtime-wizer 50` & `Javy v8`](./bytecode-alliance-wasmtime-wizer-50-and-javy-v8-2025-2026-component-model-preinitialization-quickjs-bytecode-snapshots-and-cold-start-tradeoffs-for-id-roc-and-workerd-2026.md), [Wasmtime Component Model, WASI 0.3 Async & `jco`](./wasmtime-component-model-wasi-03-async-and-jco-2026-refresh.md), [Rust Wasm Component Targets](./rust-wasm-component-targets-wasm32-none-component-and-wasm32-webp2-vs-wasm-bindgen-for-id-and-roc-2026.md), and [Embedded JS Runtimes (`quickjs-ng`, `rquickjs`, Boa, Hermes)](./embedded-js-runtimes-2025-2026-quickjs-ng-rquickjs-rustsec-2026-0709-vs-boa-022-brimstone-and-hermes-v1-for-id-launchpad-and-android-2026.md) for **`id`**, **`Roc`**, and **`Launchpad`**.

---

## 1. Executive Summary & Architectural Verdict

As **WASI `0.3.2`** (tagged **October 13, 2026**, adding native Component Model async/futures/streams) matured alongside **Wasm 3.0** (which shipped without native browser Component Model instantiation), JavaScript's role in the WebAssembly Component Model split into two distinct directions ([Medium/WASI 0.3.2 Analysis](https://medium.com/@QuarkAndCode/rust-webassembly-and-web-components-build-fast-reusable-ui-with-the-wasm-component-model-7929640c5ed1); [LibHunt `jco` / Wasm 3.0 Notes, 2025–2026](https://www.libhunt.com/compare-jco-vs-teavm?ref=compare)):

1. **Consuming Wasm Components from JS/Browsers → `@bytecodealliance/jco` (`1.19.0`, Apr 22, 2026)**: Transpiles WIT-typed Wasm Components into standard ES modules + core `.wasm` files so browsers and Node.js can run Rust/Roc components today ([Wasmtime `#14794`](https://github.com/bytecodealliance/wasmtime/issues/14794)).
2. **Authoring Wasm Components _in_ JS/TS**: Four competing architectures now exist—**`ComponentizeJS` / `StarlingMonkey`** (bundled SpiderMonkey + Wizer), **`Javy v8`** (bundled QuickJS + Wizer), **subset compilers**, and **`js²`** (May 2026 direct AOT JS-to-WasmGC compiler hitting **88.1% Test262** without bundling a JS engine) ([Loopdive `js²` Whitepaper, May 2026](https://js2.loopdive.com/docs/whitepaper.html)).

For **`id`**, **`Roc`**, and **`Launchpad`**:

- **Keep native Rust/Roc as the primary authoring language for Wasm Components**, and use **`jco transpile`** as the browser/Web-Component bridge (leaving DOM updates in JS while Rust/Roc computes compact outputs across a coarse WIT boundary).
- **Use `ComponentizeJS` (`StarlingMonkey`) over `Javy v8`** when a server/edge Wasmtime host specifically needs full-spec JS/TS Wasm Components (e.g., React SSR or standard Web APIs via WASI `0.2`/`0.3` WIT worlds), accepting its larger SpiderMonkey binary footprint.
- **Track `js²` WasmGC as an experimental watch item—do NOT adopt for production yet**: Zero-engine WasmGC modules are architecturally compelling for tiny plugins, but `88.1%` Test262 conformance and WasmGC runtime requirements mean it is not yet a drop-in npm target.

---

## 2. Four JavaScript-to-Wasm Architectures (2026 Taxonomy)

| Architecture                                | Representative Project                  | Engine / Compilation Strategy                                                 | Strengths                                                                                                                                                                  | Limitations & Failure Modes                                                                                                                                                                                                                                                |
| :------------------------------------------ | :-------------------------------------- | :---------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **1. Bundled SpiderMonkey + Wizer**         | **`ComponentizeJS` / `StarlingMonkey`** | Embeds Mozilla SpiderMonkey compiled to Wasm + Wizer pre-init + WIT bindings  | High ECMAScript & Web API fidelity; ~`314 µs` hello-world / `13 ms` React SSR on Wasmtime ([LibHunt Benchmarks](https://www.libhunt.com/compare-jco-vs-teavm?ref=compare)) | Multi-MB binary footprint per standalone component; no Wasm JIT                                                                                                                                                                                                            |
| **2. Bundled QuickJS + Wizer**              | **`Javy v8.1+`**                        | Embeds `rquickjs` bytecode interpreter + Wizer snapshot                       | Smaller runtime than SpiderMonkey; customizable via `javy-plugin-api`                                                                                                      | Slower than SpiderMonkey; QuickJS bytecode breaks across `rquickjs` upgrades ([sibling](./bytecode-alliance-wasmtime-wizer-50-and-javy-v8-2025-2026-component-model-preinitialization-quickjs-bytecode-snapshots-and-cold-start-tradeoffs-for-id-roc-and-workerd-2026.md)) |
| **3. Direct AOT to WasmGC**                 | **`js²` (Loopdive, May 2026)**          | Compiles JS directly to WasmGC structs/arrays without bundling an interpreter | Orders-of-magnitude smaller modules; eliminates interpreter overhead on hot paths                                                                                          | **88.1% Test262** standalone compliance; requires WasmGC-capable runtime; not drop-in for arbitrary npm packages ([`js²` Whitepaper](https://js2.loopdive.com/docs/whitepaper.html))                                                                                       |
| **4. Native Rust / Roc Components + `jco`** | **`cargo-component` / `jco 1.19`**      | Compiles Rust/Roc AOT to core Wasm + WIT; `jco` shims for browsers            | Tiny binaries, near-native compute, full capability sandboxing                                                                                                             | Requires coarse WIT boundary (avoid fine-grained per-DOM-node Wasm↔JS chatter)                                                                                                                                                                                             |

---

## 3. Browser & Edge Design Rules (`jco` + Web Components)

- **Web Component Shell + Wasm Component Engine**: Present-day browsers execute core Wasm modules, not native Component Model binaries; `jco transpile` bridges this gap by emitting ES module wrappers around core `.wasm` files ([Medium/WASI 0.3.2 Guide](https://medium.com/@QuarkAndCode/rust-webassembly-and-web-components-build-fast-reusable-ui-with-the-wasm-component-model-7929640c5ed1)).
- **Coarse-Grained Boundary Discipline**: Never cross the Wasm↔JS boundary for individual DOM mutations. Pass batched inputs into the Rust/Roc Wasm Component and return a single computed artifact (SVG path, draw command buffer, or packed pixel slice) for JS to commit in one step.
- **Zero-WASI Pure Compute in the Browser**: Browser-side compute components (parsers, validators, chart/layout engines, arcade logic) should export pure WIT functions with zero WASI filesystem/network/clock imports—simplifying security review and deterministic unit testing.

---

## 4. Sources & References

1. [GitHub — `bytecodealliance/wasmtime#14794` (`@bytecodealliance/jco 1.19.0`)](https://github.com/bytecodealliance/wasmtime/issues/14794) — Verified `@bytecodealliance/jco 1.19.0` (released April 22, 2026) and WASI Preview 1 adapter interactions.
2. [Medium — Rust, WebAssembly, and Web Components with the Wasm Component Model](https://medium.com/@QuarkAndCode/rust-webassembly-and-web-components-build-fast-reusable-ui-with-the-wasm-component-model-7929640c5ed1) — Verified WASI `0.3.2` (Oct 13, 2026), browser core-Wasm limitation, `jco` transpilation workflow, and coarse-grained Web Component shell architecture.
3. [LibHunt — `jco` / `ComponentizeJS` / `StarlingMonkey` & Wasm 3.0 Notes (2025–2026)](https://www.libhunt.com/compare-jco-vs-teavm?ref=compare) — Verified `StarlingMonkey` + `ComponentizeJS` + `jco` triad, `314 µs` / `13 ms` Wasmtime benchmark references, and Wasm 3.0 Component Model separation.
4. [Loopdive — `js²` Whitepaper: Squaring the Circle (May 2026)](https://js2.loopdive.com/docs/whitepaper.html) — Verified 4-way JS-to-Wasm taxonomy, direct AOT-to-WasmGC design, `88.1%` Test262 standalone compliance, and WasmGC runtime constraints.

### Related Sibling Catalog References

- [Bytecode Alliance `wasmtime-wizer` (`49`–`50.0.1`) & `Javy` (`v5`–`v8.1.1+`)](./bytecode-alliance-wasmtime-wizer-50-and-javy-v8-2025-2026-component-model-preinitialization-quickjs-bytecode-snapshots-and-cold-start-tradeoffs-for-id-roc-and-workerd-2026.md)
- [Wasmtime Component Model, WASI `0.3` Async & `jco` (2026 Refresh)](./wasmtime-component-model-wasi-03-async-and-jco-2026-refresh.md)
- [Rust Wasm Component Targets (`wasm32-none-component`, `wasm32-webp2`) vs. `wasm-bindgen`](./rust-wasm-component-targets-wasm32-none-component-and-wasm32-webp2-vs-wasm-bindgen-for-id-and-roc-2026.md)
- [Embedded JS Runtimes (2025–2026): `quickjs-ng`, `rquickjs`, Boa `0.22`, Brimstone & Hermes v1](./embedded-js-runtimes-2025-2026-quickjs-ng-rquickjs-rustsec-2026-0709-vs-boa-022-brimstone-and-hermes-v1-for-id-launchpad-and-android-2026.md)
