# Rolldown `1.0`, Oxc (`oxlint` / `tsgolint` / `tsrs` / `oxfmt`), and Vite `8` (2025–2026): Unified Rust Bundler, NAPI-RS Hook Filters, Wasm Portability, Type-Aware Linting, and Biome Trade-Offs for `id` and `launchpad`

- **Catalog lane**: Languages, Apps & Runtimes (Research Library Lane 3)
- **Last verified**: 2026-12-26
- **Status**: Active living reference (Rolldown `1.0 RC` Jan 2026 → Vite `8` Mar 2026 → Rolldown `1.0` Stable May 2026)
- **Related issues**: `Refs #20785`
- **Primary targets**: `pkgs/id` web/Wasm assets, `launchpad`, `super`, and `developing-today/code` CI (`biome.json` & TypeScript tooling)

## 1. Executive Summary

Between May 2025 and May 2026, VoidZero's Rust JavaScript/TypeScript compiler stack — **Oxc** (parser, transformer, minifier, `oxlint`, `oxfmt`) and **Rolldown** — reached production stability and replaced Vite's long-standing two-bundler (`esbuild` for dev + `Rollup` for prod) architecture:

1. **Vite `8` (March 2026) & Rolldown `1.0` (May 2026)**: Rolldown `1.0` locked its `^1.0.0` public API (option names, types, and Rollup-compatible plugin hook signatures) after passing 900+ Rollup tests and 670+ esbuild tests in its January 2026 RC ([VoidZero: Announcing Rolldown 1.0 RC](https://voidzero.dev/posts/announcing-rolldown-rc); [Rolldown 1.0 Stable](https://trade-assistance.com/blog/rolldown-1-0-stable-vite-bundler-2026/); [NexGismo Vite 8 Migration Guide](https://www.nexgismo.com/blog/vite-8-rolldown-migration-guide-2026)).
2. **esbuild-class speed with Rollup plugin compatibility**: On Rolldown's 19k-module benchmark (10k React JSX + 9k iconify JS with minification and source maps), Rolldown completes in **`1.61s`** vs. `esbuild` (`1.70s`), `Rspack` (`4.07s`), and `Rollup + esbuild` (`40.10s`) ([Rolldown](https://rolldown.rs/)). Production Vite 8 migrations report 50–87% build-time drops (e.g., Linear cutting 46s to 6s) ([NexGismo](https://www.nexgismo.com/blog/vite-8-rolldown-migration-guide-2026)).
3. **Type-aware Rust linting (`oxlint` + `tsgolint` / `tsrs`)**: `oxlint` now ships 885+ rules (50–100x faster than ESLint) and supports **60 of 62** `typescript-eslint` type-aware rules via two interchangeable TypeScript-compiler backends — **`tsgolint`** (Go, TypeScript 7.0) and **`tsrs`** (Rust port based on TypeScript 7.1) — contrasting with Biome's custom type-inference approach ([Oxc Oxlint Docs](https://oxc.rs/docs/guide/usage/linter.html); [Oxc Type-Aware Linting](https://oxc.rs/docs/guide/usage/linter/type-aware.html)).

For **`developing-today/code`** (which currently standardizes formatting/linting on `biome.json` while building TypeScript/Wasm frontends for `id` and `launchpad`), Rolldown `1.0` / Vite `8` is a clear build-pipeline win, while `oxlint --type-aware` (`tsrs` / `tsgolint`) fills the exact type-checked lint gap (`no-floating-promises`, unsafe assignments) that Biome's non-compiler type inference still trails.

## 2. Architecture & Milestone Progression (2025–2026)

| Milestone | Date | Core Architectural Shift | Operational Impact |
| :--- | :--- | :--- | :--- |
| **`rolldown-vite` preview** | May 2025 | Drop-in Vite 7 package swap running Rolldown beneath the Vite 7 API | Enabled low-risk two-step migrations isolating bundler issues from Vite 8 config renames ([Rolldown 1.0 Stable](https://trade-assistance.com/blog/rolldown-1-0-stable-vite-bundler-2026/); [NexGismo](https://www.nexgismo.com/blog/vite-8-rolldown-migration-guide-2026)) |
| **`oxlint --type-aware` preview** | Aug 17, 2025 | Rust `oxlint` CLI frontend delegating typed rules to Go `tsgolint` (shimming `typescript-go` internals) | Cut 1-minute `typescript-eslint` runs to <10s; later gained `tsrs` (Rust TS 7.1 port) ([Oxc Type-Aware Preview](https://oxc.rs/blog/2025-08-17-oxlint-type-aware.html); [Oxc Oxlint Docs](https://oxc.rs/docs/guide/usage/linter.html)) |
| **Rolldown `1.0 RC`** | Jan 21, 2026 | Public API freeze; Oxc-powered TS/JSX transforms, native CJS/ESM interop, built-in Node resolution, `output.codeSplitting`, 109 perf commits (SIMD JSON escaping, parallel chunk gen), `checks.pluginTimings` | Eliminated `@rollup/plugin-commonjs` and `@rollup/plugin-node-resolve`; passed 900+ Rollup and 670+ esbuild tests ([VoidZero](https://voidzero.dev/posts/announcing-rolldown-rc)) |
| **Vite `8.0`** | Mar 2026 | Replaced `esbuild + Rollup` with unified Rolldown + Oxc transforms + Lightning CSS | Single bundler across dev and prod; eliminated dev/prod transform drift ([NexGismo](https://www.nexgismo.com/blog/vite-8-rolldown-migration-guide-2026)) |
| **Rolldown `1.0` Stable** | May 2026 | Locked `^1.0.0` semver contract; experimental **Vite full bundle mode** (3x faster dev startup, 40% faster reloads, 10x fewer HTTP requests in VoidZero early measurements) and **lazy barrel optimization** | Safe production baseline; note that chunk sizes/boundaries may still evolve across minor versions ([Rolldown 1.0 Stable](https://trade-assistance.com/blog/rolldown-1-0-stable-vite-bundler-2026/)) |

## 3. Native Rust ↔ JS ABI Boundary: NAPI-RS Hook Filters & Wasm Fallback

A central performance engineering lesson in Rolldown is managing the **Rust ↔ Node.js FFI boundary**:

- **NAPI-RS crossing cost & plugin hook filters**: Calling back from Rust into JavaScript Rollup plugin hooks for every module in a 19k-file graph erases native Rust speedups. Rolldown addresses this by porting core Vite internal plugins to Rust and exposing **`id`**, **`code`**, and **`moduleType` hook filters** so Rust filters non-matching modules before ever crossing the NAPI-RS boundary, alongside `checks.pluginTimings` diagnostics to expose slow JS hooks ([VoidZero](https://voidzero.dev/posts/announcing-rolldown-rc); [Rolldown 1.0 Stable](https://trade-assistance.com/blog/rolldown-1-0-stable-vite-bundler-2026/)).
- **Wasm portability (`@napi-rs/wasm-runtime` + `emnapi`)**: Alongside platform-specific native NAPI-RS binaries, Rolldown publishes a **Wasm build** using `@napi-rs/wasm-runtime` and `emnapi` so constrained or non-standard hosts (WebContainers, unsupported OS/arch triples, Nix sandboxes without prebuilt binaries) can still execute Rolldown cleanly ([VoidZero](https://voidzero.dev/posts/announcing-rolldown-rc); [npm `rolldown`](https://www.npmjs.com/package/rolldown?activeTab=dependencies)).
- **Native resolver constraint (Yarn PnP)**: Because Rolldown's module resolver runs in native Rust rather than Node's JS runtime, it **cannot** be monkey-patched the way Yarn Plug'n'Play intercepts Node's `require`. Projects on `nodeLinker: pnp` are blocked until first-class PnP support lands and must use `node-modules` ([NexGismo](https://www.nexgismo.com/blog/vite-8-rolldown-migration-guide-2026)).

## 4. Bundler & Linter Comparison Matrix (2026)

### 4.1 Rust Bundlers

| Bundler | Benchmark / Perf Signal | Ecosystem & API | Best Fit |
| :--- | :--- | :--- | :--- |
| **Rolldown `1.0` + Vite `8`** | `1.61s` on 19k modules (10–30x faster than Rollup; 50–87% real-world drops) ([Rolldown](https://rolldown.rs/); [NexGismo](https://www.nexgismo.com/blog/vite-8-rolldown-migration-guide-2026)) | Rollup-compatible plugin API + esbuild transforms + `output.codeSplitting` + Wasm build | Framework-agnostic SPAs, Wasm web frontends (`id`, `launchpad`), libraries |
| **Rspack `1.x`** | `4.07s` on Rolldown's 19k benchmark (<4s on large apps) ([Rolldown](https://rolldown.rs/); [NexGismo](https://www.nexgismo.com/blog/vite-8-rolldown-migration-guide-2026)) | Webpack API & plugin compatibility | Legacy Webpack monorepo migrations |
| **Turbopack** | Fast incremental dev/prod; default in Next.js 16 ([NexGismo](https://www.nexgismo.com/blog/vite-8-rolldown-migration-guide-2026)) | Next.js-only lock-in | Next.js apps exclusively |

### 4.2 Rust Linters: `oxlint` (`tsgolint` / `tsrs`) vs. Biome

| Dimension | `oxlint` (Oxc) | Biome (currently in `developing-today/code` `biome.json`) |
| :--- | :--- | :--- |
| **Rule breadth** | 885+ built-in rules (ESLint core, TS, React, Jest, Vitest, Import, Unicorn, jsx-a11y) + ESLint-compatible JS plugins ([Oxc Oxlint Docs](https://oxc.rs/docs/guide/usage/linter.html)) | Unified formatter + linter; narrower ESLint plugin parity |
| **Type-aware linting** | **60 of 62** `typescript-eslint` typed rules backed by real TypeScript compiler semantics (`tsgolint` on TS 7.0 Go or `tsrs` on TS 7.1 Rust) ([Oxc Type-Aware Docs](https://oxc.rs/docs/guide/usage/linter/type-aware.html)) | Custom in-house type inference rather than running the TypeScript compiler ([Oxc Oxlint Docs](https://oxc.rs/docs/guide/usage/linter.html)) |
| **Multi-file graph** | First-class project-wide module graph sharing parsing & resolution (`import/no-cycle` without ESLint's perf cliff) ([Oxc Oxlint Docs](https://oxc.rs/docs/guide/usage/linter.html)) | File-centric with expanding cross-file inference |
| **Known caveats** | Very large codebases may see high memory usage under `--type-aware`; `--type-check` skips ignored files (still run `tsc`/`tsgo --noEmit` for whole-project checks) ([Oxc Type-Aware Docs](https://oxc.rs/docs/guide/usage/linter/type-aware.html)) | Simpler single-binary formatter+linter footprint when typed TS rules aren't required |

## 5. Migration Gotchas & Failure Modes

1. **Exact bundle-byte CI gates will drift**: Rolldown `1.0` guarantees public API stability, **not** byte-identical chunk boundaries across minor versions — CI checks must assert budget thresholds rather than exact byte counts ([Rolldown 1.0 Stable](https://trade-assistance.com/blog/rolldown-1-0-stable-vite-bundler-2026/)).
2. **CommonJS default-import interop**: The #1 real-world Vite 8 upgrade failure (`does not provide an export named 'default'`); `legacy.inconsistentCjsInterop: true` provides a temporary escape hatch while updating offending dependencies ([NexGismo](https://www.nexgismo.com/blog/vite-8-rolldown-migration-guide-2026)).
3. **Config renames**: `build.rollupOptions` → `build.rolldownOptions` and deprecated `manualChunks` → `output.codeSplitting.groups` ([NexGismo](https://www.nexgismo.com/blog/vite-8-rolldown-migration-guide-2026)).
4. **Type-aware backend internals**: `tsgolint` shims internal `typescript-go` APIs rather than consuming a stable public Go API, and `--type-aware` can exhibit high memory consumption on very large repositories — profile with `oxlint --type-aware --debug timings` and `OXC_LOG=debug` ([Oxc Type-Aware Preview](https://oxc.rs/blog/2025-08-17-oxlint-type-aware.html); [Oxc Type-Aware Docs](https://oxc.rs/docs/guide/usage/linter/type-aware.html)).

## 6. Actionable Takeaways for `id`, `launchpad`, `super`, & `developing-today/code`

1. **Standardize Vite `8` + Rolldown `1.0` for `id` web and `launchpad` frontends**: Use the two-step upgrade (`rolldown-vite` first if upgrading an existing Vite 7 app, then Vite 8) and migrate any `manualChunks` rules to `output.codeSplitting.groups` so Wasm-heavy chunks stay cleanly separated without HTTP/2 waterfall bloat.
2. **Keep `biome.json` for formatting while evaluating `oxlint --type-aware` (`tsrs`) in CI**: Running `oxlint --type-aware` (especially `typescript/no-floating-promises` and unsafe assignment checks) alongside `biome` catches async/Promise bugs in TypeScript web clients at native speed without reintroducing ESLint.
3. **Apply Rolldown's declarative hook-filter pattern to `id` / Roc plugin ABIs**: Requiring plugins to declare coarse matchers (`id` / `moduleType` / event filters) on the host side before crossing an FFI/Wasm/NAPI boundary is a reusable performance invariant across all our host-plugin runtimes.
4. **Budget-based rather than byte-exact Wasm/JS bundle CI checks**: Combine Rolldown `1.0` bundle size budgets with `wasm-opt` (Binaryen) rather than brittle exact-size assertions.

## 7. Related Catalog Entries

- [TypeScript 7 Native Go Compiler & 7.1 Beta API](./typescript-7-native-go-compiler-and-71-beta-api-2026.md) — Underlying Go compiler (`tsgo`) powering `tsgolint` and mirrored by `tsrs`.
- [TypeScript 7 & 7.1 ContentMappers Migration for `id` Web (Starter)](./typescript-7-and-71-contentmappers-migration-for-id-web-starter.md) — Direct `id` web migration plan paired with Vite 8 / `oxlint`.
- [Bun `1.3.14` → `1.4.0` (Aug 2026): Zig-to-Rust Runtime Rewrite](./bun-1314-to-14-aug-2026-zig-to-rust-runtime-rewrite-memory-safety-raii-leak-fixes-native-web-streams-and-lto-attribution-for-id-launchpad-and-roc-2026.md) — Parallel convergence of JS/TS infrastructure onto Rust.
- [Cloudflare `workers-rs 0.8`–`0.9` & `wasm-bindgen`](./cloudflare-workers-rs-08-to-09-and-wasm-bindgen-2026-panic-unwind-abort-recovery-emscripten-and-workerd-abi-2026.md) — Edge Wasm runtime boundary pairing with Rolldown-bundled frontends.
- [Binaryen `wasm-opt` `125`–`134a`: Wasm 3.0, FP16 SIMD & `wasm-split`](./binaryen-wasm-opt-version-125-to-134a-wasm-30-stack-switching-wide-arithmetic-fp16-simd-and-wasm-split-2026.md) — Post-bundling Wasm optimization pipeline.
- [Leptos `0.8`–`0.9-rc2`: Signals, Islands & Wasm SSR](./leptos-08-to-09-rc2-2025-2026-stable-deref-signals-islands-xss-hardening-and-wasm-ssr-vs-dioxus-gpui-and-slint-for-id-and-launchpad-2026.md) — Pure-Rust Wasm frontend alternative to Vite 8 / TS bundles.
- [Dioxus `0.7`–`0.8-alpha`: Subsecond Hot-Patching & Wasm Split](./dioxus-07-to-08-alpha-2025-2026-subsecond-rust-hot-patching-blitz-wgpu-native-wasm-split-and-android-16kb-2026.md) — Contrasts Rust-native UI hot-patching with Vite 8 full bundle mode.
