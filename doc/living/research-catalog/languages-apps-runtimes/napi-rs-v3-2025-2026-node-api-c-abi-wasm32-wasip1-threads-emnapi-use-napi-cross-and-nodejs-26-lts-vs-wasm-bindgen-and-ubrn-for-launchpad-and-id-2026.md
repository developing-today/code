# `napi-rs` v3 (2025–2026) & Node.js 24–26 LTS: Node-API C-ABI Stability, `wasm32-wasip1-threads` / `emnapi` WASI Builds, `--use-napi-cross`, and Trade-Offs vs. `wasm-bindgen`, `ubrn`, and `Neon` for `launchpad` and `id` (2026)

- **Catalog Lane**: Languages, Apps & Runtimes (`doc/living/research-catalog/languages-apps-runtimes/`)
- **Research Date**: 2026-12-27
- **Status**: Living Research Reference (`Refs #20785`)
- **Primary Targets**: `launchpad` (Node/Bun/Deno developer tooling, CLI, native addon & bundler plugins), `id` (local-first Rust core exposed to JS/TS desktop/server/browser runtimes)
- **Related Catalog Reports**:
  - [Rolldown 1.0, Oxc, Oxlint, tsrs & Vite 8 (2025–2026)](./rolldown-10-oxc-oxlint-tsrs-and-vite-8-2025-2026-rust-bundler-napi-hook-filters-type-aware-linting-wasm-build-and-biome-tradeoffs-for-id-and-launchpad-2026.md)
  - [Deno 2.0–2.9 & Oct 2026 Cloudflare Acquisition vs. Bun 1.4 & Node.js](./deno-20-to-29-and-oct-2026-cloudflare-acquisition-celld-self-hosted-workerd-runtime-sunset-jsr-migration-and-vs-bun-14-nodejs-for-launchpad-id-and-fleet-2026.md)
  - [Bun 1.3.14–1.4 (Aug 2026) Zig-to-Rust Runtime Rewrite](./bun-1314-to-14-aug-2026-zig-to-rust-runtime-rewrite-memory-safety-raii-leak-fixes-native-web-streams-and-lto-attribution-for-id-launchpad-and-roc-2026.md)
  - [Cloudflare `workers-rs` 0.8–0.9 & `wasm-bindgen` (2026)](./cloudflare-workers-rs-08-to-09-and-wasm-bindgen-2026-panic-unwind-abort-recovery-emscripten-and-workerd-abi-2026.md)
  - [`cargo-zigbuild` 0.20–0.25: GLIBC Pinning & macOS Universal2 (2026)](./cargo-zigbuild-020-to-025-rust-cross-compilation-glibc-pinning-zig-015-016-and-macos-universal2-2026.md)
  - [Rust Wasm Component Targets (`wasm32-none-component` & `wasm32-webp2`) vs. `wasm-bindgen` (2026)](./rust-wasm-component-targets-wasm32-none-component-and-wasm32-webp2-vs-wasm-bindgen-for-id-and-roc-2026.md)

## 1. Executive Summary & Architectural Decision Matrix

Between July 2025 and December 2026, **`napi-rs` v3** matured from a Node-only native addon bridge into a multi-runtime Rust-to-JavaScript C-ABI and WebAssembly/WASI distribution layer (`napi-v3.16.2`, Dec 7, 2026 release `3aec61f`, `@napi-rs/cli@3.10.9`). Simultaneously, **Node.js 26** shipped in May 2026 and entered **LTS in October 2026**—introducing a V8 ABI bump that breaks legacy V8/NAN native addons while leaving Node-API (`napi-rs`) binaries ABI-compatible across Node.js 24 LTS, Node.js 26 LTS, Deno, and Bun.

For `developing-today/code`, the core decision is no longer "native addon vs. Wasm" in the abstract, but which ABI boundary minimizes maintenance across `launchpad` (Node/Bun/Deno developer tooling), `id` (shared Rust core), and Cloudflare Workers / browser targets:

| Dimension                                  | `napi-rs` v3 (Native `.node`)                                     | `napi-rs` v3 WASI (`wasm32-wasip1-threads` + `emnapi`)                                                     | `wasm-bindgen` (`wasm32-unknown-unknown`)                 | `uniffi-bindgen-react-native` (`ubrn` / `@ubjs/node`) | `Neon` (Legacy Node-API) |
| :----------------------------------------- | :---------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------- | :-------------------------------------------------------- | :---------------------------------------------------- | :----------------------- |
| **ABI Stability Across Node 24 -> 26 LTS** | **Immune to V8 ABI churn** (Node-API C-ABI)                       | **Portable Wasm** (Node 14+ WASI/workers)                                                                  | Portable Wasm (JS glue)                                   | JSI / Node-API wrapper                                | Immune to V8 ABI churn   |
| **C/C++ `*-sys` Crate Support**            | Full native linking (`--use-napi-cross` GLIBC 2.17)               | **Yes** (WASI SDK / `emnapi` compiles `libwebp-sys`, `libavif`, etc.)                                      | High friction (no libc/POSIX)                             | Native static/dynamic libs                            | Native linking           |
| **JS Runtime Footprint**                   | Tiny `.node` loader (~few KB)                                     | **`308.7kb` bundled runtime JS** + `.wasm` + `64 MB` default stack                                         | Small JS glue (tens of KB)                                | Native JSI / mobile-first                             | Native `.node`           |
| **Browser / Edge Compatibility**           | Server/desktop only (Node, Bun, Deno)                             | Browser needs **COOP/COEP + `SharedArrayBuffer` + top-level await**; edge isolates often lack WASI/workers | **Best** for browsers & Cloudflare Workers (`workerd`)    | React Native (iOS/Android) primary                    | Node.js only             |
| **Bun / Deno Parity (Late 2026)**          | Native Node-API widely supported                                  | **Known WASI loader gaps (`napi-rs#2965`)**                                                                | Full support                                              | Not designed for Deno/Bun                             | Node-focused             |
| **Best Fit in `developing-today/code`**    | **`launchpad` CLI / bundler plugins / server-side `id` bindings** | **Fallback / browser-isolated `id` builds with C/C++ deps**                                                | **Cloudflare Workers & lightweight browser `id` bundles** | **Mobile React Native (`id` app)**                    | Avoid for new code       |

**Bottom-Line Recommendation**:

1. Standardize server-side and developer-tooling Rust-to-JS bindings in `launchpad` and `id` on **`napi-rs` v3** (`>= 3.16.2`, `@napi-rs/cli >= 3.10.9`) rather than `Neon` or V8-coupled addons.
2. Pair native `.node` prebuilds (cross-compiled via `napi build --use-napi-cross` for GLIBC 2.17 portability without QEMU) with `wasm-bindgen` for Cloudflare Workers and non-COOP/COEP browser surfaces.
3. Reserve `napi-rs` WASI (`wasm32-wasip1-threads`) specifically for **C/C++-backed Rust crates** that must run in StackBlitz/WebContainers or COOP/COEP-isolated browser workers, and account for its `308.7kb` JS runtime overhead, `64 MB` default stack floor, and `napi-rs#2965` Bun/Deno caveats.

## 2. `napi-rs` v3 Architecture & 2025–2026 Release Progression

### 2.1 The v3 Foundation (July 2025)

Announced on July 7, 2025 ([NAPI-RS v3 Announcement](https://napi.rs/blog/announce-v3)), `napi-rs` v3 overhauled the crate's safety model, ergonomics, and distribution pipeline. Production adopters across the JavaScript toolchain ecosystem include **Rolldown**, **Oxc**, **SWC**, **Parcel**, **Cursor**, **Hugging Face Tokenizers**, and **TensorZero**, with exploration by **TypeScript-Go**, running across Node.js, Deno, and Bun.

Key architectural shifts introduced in v3:

- **Lifetime-Bound JS Values (`Env` Lifetimes)**: Values borrowed from the JS engine now carry explicit Rust lifetimes tied to `Env`, preventing accidental escape of stack-scoped `napi_value` handles across async boundaries without explicit promotion.
- **Explicit `Reference` API**: Long-lived JS objects retained by Rust structs or async tasks use a first-class `Reference<T>` API rather than ad-hoc raw handle wrappers, making GC root ownership explicit and auditable.
- **Ergonomic `Function` & Typed Callbacks**: Strongly typed `Function<'scope, Args, Return>` and `ThreadsafeFunction` improvements reduce boilerplate when bridging Rust callbacks to JS/TS consumers.
- **`package-template-pnpm`**: First-class workspace/pnpm scaffolding for multi-platform optional-dependency npm packages (`@scope/pkg-linux-x64-gnu`, `@scope/pkg-darwin-arm64`, etc.).

### 2.2 2026 Maturation: `@napi-rs/cli@3.10.9` through `napi-v3.16.2` & Dec 7, 2026 (`3aec61f`)

Through late 2026, `napi-rs` shipped rapid incremental releases ([GitHub Releases](https://github.com/napi-rs/napi-rs/releases), [`@napi-rs/cli` Changelog](https://napi.rs/changelog/napi-cli)):

| Release / Commit          | Date         | Key Changes & Engineering Impact                                                                                                                                                                                                                                                                             |
| :------------------------ | :----------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`@napi-rs/cli@3.10.9`** | Oct 21, 2026 | CLI build, target matrix, TypeScript `.d.ts` emission, and WASI loader polish.                                                                                                                                                                                                                               |
| **`napi-v3.16.2`**        | Nov 10, 2026 | Stabilized v3.16 series runtime/macro APIs across Node-API targets.                                                                                                                                                                                                                                          |
| **Release `7c3a649`**     | Nov 23, 2026 | Nested dotted namespaces at runtime (`#3735`), retained JS values/names in `Property` (`#3726`), deserialized whole numbers outside `i64` as `f64` (`#3705`), and hardened type-definition cache keying, locking, and rollback (`#3725`).                                                                    |
| **Release `3aec61f`**     | Dec 7, 2026  | Added `PathLike` inputs for `PathBuf`/`OsString` (`#3761`), `#[napi(copy)]` for `Copy` classes passed by value (`#3755`), **`#[napi(disposable)]`** (ECMAScript Explicit Resource Management `Symbol.dispose` / `using`), WASI loaders & **`emnapi` beta.5 adoption**, and single-generic `spawn` (`#3744`). |

**Why Dec 2026's `#[napi(disposable)]` and `#[napi(copy)]` Matter for `id` and `launchpad`**:

- **`#[napi(disposable)]`**: Maps Rust RAII cleanup directly to JavaScript/TypeScript `using handle = openStore();` blocks (`Symbol.dispose`), avoiding non-deterministic V8 GC finalizers for file descriptors, SQLite/Turso handles, Iroh endpoints, or mmap regions in `id`.
- **`#[napi(copy)]`**: Eliminates unnecessary heap indirection or clone boilerplate for small value-type structs (hashes, coordinates, fixed-size IDs) crossing the JS/Rust boundary.
- **`PathLike` (`#3761`)**: Accepts Node's `string | Buffer | URL` `PathLike` conventions seamlessly into Rust `PathBuf`/`OsString`, simplifying `launchpad` filesystem plugins.
- **Hardened Type-Def Cache (`#3725`)**: Prevents flaky `.d.ts` generation races during parallel CI/monorepo workspace builds.

## 3. Cross-Compilation Without QEMU: `napi build --use-napi-cross`

Historically, shipping Linux `x86_64-unknown-linux-gnu` and `aarch64-unknown-linux-gnu` `.node` binaries compatible with older enterprise distros required either heavy Docker `manylinux` containers or painfully slow QEMU emulation on GitHub Actions.

`napi-rs` v3 introduced **`napi build --use-napi-cross`** ([NAPI-RS v3 Announcement](https://napi.rs/blog/announce-v3)):

- **Mechanism**: Extracts `manylinux-cross` sysroots and cross-compiler toolchains distributed as npm packages directly into the build environment, targeting **GLIBC 2.17** by default.
- **CI Advantage**: Compiles native Linux GNU targets directly on fast host runners without container orchestration overhead or QEMU instruction translation.
- **Relationship to `cargo-zigbuild`**: As documented in our [cargo-zigbuild 0.20–0.25 report](./cargo-zigbuild-020-to-025-rust-cross-compilation-glibc-pinning-zig-015-016-and-macos-universal2-2026.md), `cargo-zigbuild` excels for pure-Rust CLI binaries and Zig-based GLIBC pinning (`--target x86_64-unknown-linux-gnu.2.17`). However, when a Rust crate wraps complex C/C++ `*-sys` dependencies (e.g., `libwebp-sys`, OpenBLAS, or C++20 libraries) inside a Node-API addon, `--use-napi-cross` provides a battle-tested GNU `manylinux` sysroot integrated directly into `@napi-rs/cli`'s artifact packaging and `.d.ts` workflow.

```bash
# Example CI invocation for GLIBC 2.17 portable Linux x64/arm64 .node prebuilds
npx @napi-rs/cli@3.10.9 build --platform --release   --target x86_64-unknown-linux-gnu   --use-napi-cross
```

## 4. `napi-rs` WebAssembly & WASI (`wasm32-wasip1-threads` + `emnapi`)

A headline capability of `napi-rs` v3 (updated Nov 21, 2026 in the [NAPI-RS WebAssembly Documentation](https://napi.rs/docs/concepts/webassembly), with `emnapi` beta.5 integrated in Dec 2026 commit `3aec61f`) is compiling the **same** `#[napi]` Rust codebase to WebAssembly via `wasm32-wasip1-threads` and `emnapi`.

### 4.1 When It Beats `wasm-bindgen`

- **C/C++ `*-sys` Crates**: `wasm32-unknown-unknown` (`wasm-bindgen`) has no libc/POSIX sysroot, making crates like `libwebp-sys`, `libavif`, or C-backed codecs painful or impossible to compile. `napi-rs` WASI compiles against WASI SDK / `emnapi`, letting C/C++ dependencies build cleanly to `.wasm` from the same `#[napi]` source.
- **Single Binding Surface**: One set of `#[napi]` macros serves both native `.node` prebuilds and a WASI fallback for unsupported platforms (e.g., WebContainers, StackBlitz, exotic CPU architectures).

### 4.2 Memory, Stack, and Loader Mechanics (`napi-build >= 2.7.0`)

Because `wasm32-wasip1-threads` uses shared linear memory and multithreaded worker pools, `napi-rs` enforces explicit memory and stack invariants ([WebAssembly Concepts](https://napi.rs/docs/concepts/webassembly)):

| Parameter              | Default / Constraint                                          | Operational Notes                                                                                                                                                |
| :--------------------- | :------------------------------------------------------------ | :--------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`initialMemory`**    | **`4000` pages** (64 KiB/page = ~250 MiB)                     | Configures initial Wasm linear memory allocation.                                                                                                                |
| **`maximumMemory`**    | **`65536` pages** (4 GiB)                                     | Upper bound for `wasm32` shared `WebAssembly.Memory`.                                                                                                            |
| **`stackSizeBytes`**   | **`64000000` bytes** (~61.04 MiB)                             | Passed via `-zstack-size` with `--stack-first` + `--import-memory`; sets `env.memory` minimum floor (~977 pages). Must be **16-byte aligned** and **`< 4 GiB`**. |
| **Post-Link Audit**    | `__stack_pointer` validation                                  | `@napi-rs/cli` validates `__stack_pointer` after linking to catch misconfigured linker flags early.                                                              |
| **Async Thread Pool**  | `NAPI_RS_ASYNC_WORK_POOL_SIZE` -> `UV_THREADPOOL_SIZE` -> `4` | Controls worker concurrency for `AsyncTask` / `ThreadsafeFunction` in Node WASI.                                                                                 |
| **Bundled Runtime JS** | **`308.7kb`**                                                 | Emitted alongside the `.wasm` binary (`.wasi.cjs` for Node 14+ WASI/workers, plus ESM + module worker browser loaders).                                          |

### 4.3 Hard Constraints & Caveats

1. **Browser Cross-Origin Isolation Required**: Browser execution of `wasm32-wasip1-threads` requires **`SharedArrayBuffer`**, **COOP/COEP headers** (`Cross-Origin-Opener-Policy: same-origin` + `Cross-Origin-Embedder-Policy: require-corp`), and **top-level await**. If an embedded widget or third-party host cannot set COOP/COEP, `napi-rs` WASI will fail to instantiate.
2. **Edge / Serverless Isolates**: Cloudflare Workers (`workerd`), Deno Deploy, and lightweight edge isolates generally lack Node WASI, filesystem, and `worker_threads` APIs. Use `wasm-bindgen` / `workers-rs` (see our [`workers-rs` 0.8–0.9 report](./cloudflare-workers-rs-08-to-09-and-wasm-bindgen-2026-panic-unwind-abort-recovery-emscripten-and-workerd-abi-2026.md)) for edge runtimes.
3. **Bun and Deno WASI Gaps**: While native `.node` addons via Node-API work across Node, Bun, and Deno, **Bun/Deno WASI loader limitations remain tracked in `napi-rs#2965`**. Do not rely on the `.wasi.cjs` fallback as a universal Bun/Deno escape hatch without pinning and testing the exact runtime version.

## 5. Node.js 24 -> 26 LTS (May / October 2026): Why Node-API C-ABI Matters

Node.js 26 shipped on **May 5, 2026** and was promoted to **LTS in October 2026** ([Node.js 24 to 26 LTS Upgrade Checklist](https://blog.codercops.com/blog/upgrade-nodejs-24-to-26-lts-breaking-changes-checklist-2026)). Crucially, **after Node 26, Node.js moves to a single major release per year starting with Node 27, with every major release becoming LTS**—raising the cadence of LTS transitions that native tooling must survive.

### 5.1 Breaking Changes Affecting `launchpad` & JS Tooling

- **Native Addon V8 ABI Bump**: Addons compiled directly against V8 C++ headers or NAN must be recompiled and republished for Node 26 LTS. **Node-API (`napi-rs`) addons are insulated from V8 ABI churn** because they target the versioned C-ABI (`napi_version`), meaning a single `.node` prebuild built for Node 24 LTS continues loading cleanly on Node 26 LTS and Node 27+.
- **Removal of `--experimental-transform-types`**: Native TypeScript **type-stripping** remains built in, but transform-only TypeScript syntax (such as `enum` and `namespace`) is no longer transformed by Node itself and requires `tsc` or a bundler (e.g., Rolldown/Oxc). Generated `.d.ts` and `.js` wrappers from `@napi-rs/cli` already avoid runtime TS transforms, keeping them compatible.
- **Legacy API Removals & Deprecations**:
  - Removed legacy `_stream_*` internals.
  - Removed `http.Server.prototype.writeHeader()`.
  - Runtime deprecation warning on `module.register()`.
  - Crypto `DEP0182` end-of-life.

## 6. Head-to-Head Comparison for `launchpad` and `id`

For teams building Rust-backed JS packages in 2026 ([Rust + NAPI-RS in Node.js 2026](https://rustify.rs/articles/rust-napi-rs-nodejs-2026)):

1. **`napi-rs` v3 vs. `Neon`**: `napi-rs` v3 has won the ecosystem standardization battle (Rolldown, Oxc, SWC, Parcel, Cursor, HF Tokenizers) thanks to zero-config `.d.ts` generation, `--use-napi-cross` GLIBC 2.17 cross-compilation, `#[napi(disposable)]`, and optional WASI fallback. Choose `napi-rs` v3 for all new Node-API crates in `developing-today/code`.
2. **`napi-rs` v3 vs. `wasm-bindgen`**: They are complementary, not mutually exclusive:
   - Use **`napi-rs` v3 native `.node`** for `launchpad` local dev servers, CLI plugins, Rolldown/Oxc hooks, and server-side `id` daemons where multi-threaded native speed, direct OS/filesystem/socket access, and Node 24/26/27 LTS ABI stability matter.
   - Use **`wasm-bindgen`** for Cloudflare Workers (`workerd`) and public web bundles where COOP/COEP headers are unavailable and a `308.7kb` WASI runtime + `64 MB` stack floor is unacceptable.
   - Use **`napi-rs` v3 WASI** only when a C/C++-dependent crate must run inside a COOP/COEP-isolated browser or WebContainer environment.
3. **`napi-rs` v3 vs. `uniffi-bindgen-react-native` (`ubrn`)**: Keep `ubrn` scoped to React Native mobile (iOS/Android JSI) targets where UniFFI already shares bindings with Swift/Kotlin; do not use `@ubjs/node` as a substitute for `napi-rs` in server/CLI toolchains where `napi-rs` offers direct Node-API ergonomics, `#[napi(disposable)]`, and `package-template-pnpm` npm distribution.

## 7. Actionable Adoption Checklist for `developing-today/code`

1. **Pin `napi-rs` v3.16.2+ & `@napi-rs/cli@3.10.9+`** in any new `launchpad` or `id` JS-facing Rust crates; enable `#[napi(disposable)]` for all stateful handles (DBs, stores, network endpoints) and `#[napi(copy)]` for small value structs.
2. **Adopt `napi build --use-napi-cross`** in CI for `x86_64-unknown-linux-gnu` and `aarch64-unknown-linux-gnu` prebuilds so Linux binaries pin GLIBC 2.17 without QEMU slowdown.
3. **Validate Node.js 26 LTS Readiness** across `launchpad` JS scripts: remove any reliance on `--experimental-transform-types`, `_stream_*`, or `http.Server.prototype.writeHeader()`, and verify native `.node` prebuilds load identically on Node 24 LTS and Node 26 LTS.
4. **Gate WASI Builds Strictly**: Only enable `wasm32-wasip1-threads` targets where COOP/COEP is guaranteed and C/C++ dependencies preclude `wasm-bindgen`, and explicitly document `napi-rs#2965` when testing under Bun or Deno.

## 8. Primary References

- [NAPI-RS v3 Announcement (Jul 7, 2025)](https://napi.rs/blog/announce-v3) — Rust lifetimes, `Reference` API, WASI/WebAssembly support, `--use-napi-cross` GLIBC 2.17 toolchains, and ecosystem adopters.
- [NAPI-RS GitHub Releases (`napi-v3.16.2`, `7c3a649`, `3aec61f`)](https://github.com/napi-rs/napi-rs/releases) — Late-2026 features including `PathLike` (`#3761`), `#[napi(copy)]` (`#3755`), `#[napi(disposable)]`, `emnapi` beta.5, and type-def cache hardening (`#3725`).
- [`@napi-rs/cli` Changelog (`3.10.9`)](https://napi.rs/changelog/napi-cli) — CLI release history and build/target updates.
- [NAPI-RS WebAssembly & WASI Concepts (Updated Nov 21, 2026)](https://napi.rs/docs/concepts/webassembly) — `wasm32-wasip1-threads`, `initialMemory`/`maximumMemory`/`stackSizeBytes` (`64000000` bytes), `308.7kb` runtime JS, COOP/COEP, `NAPI_RS_ASYNC_WORK_POOL_SIZE`, and `napi-rs#2965`.
- [Node.js 24 to 26 LTS Breaking Changes Checklist (2026)](https://blog.codercops.com/blog/upgrade-nodejs-24-to-26-lts-breaking-changes-checklist-2026) — May 5, 2026 release, Oct 2026 LTS promotion, annual major-as-LTS shift starting Node 27, V8 ABI bump, and removed legacy APIs.
- [Rust + NAPI-RS in Node.js (2026)](https://rustify.rs/articles/rust-napi-rs-nodejs-2026) — Practical 2026 comparison of Node-API stability and Rust addon workflows.
