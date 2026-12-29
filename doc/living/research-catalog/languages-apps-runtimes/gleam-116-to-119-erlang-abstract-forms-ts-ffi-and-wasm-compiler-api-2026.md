# Gleam 1.16–1.19 (2026): Erlang Abstract Forms, TypeScript Variant FFI & Wasm Compiler API

- **Slug**: `gleam-116-to-119-erlang-abstract-forms-ts-ffi-and-wasm-compiler-api-2026`
- **Category**: Functional Languages, BEAM/JS Compilers & Wasm Toolchains
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r2` (researched)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [Gleam 1.19 TS Variant FFI & Wasm Formatter Patterns for Roc Starter](./gleam-119-ts-variant-ffi-and-wasm-formatter-patterns-for-roc-starter.md)
  - [Roc New Zig Compiler: ReleaseSafe & Erased-Callable Host ABI (2026)](./roc-new-zig-compiler-releasesafe-and-erased-callable-host-abi-2026.md)
  - [TypeScript 7.0 Native Go Compiler & 7.1 Beta API (2026)](./typescript-7-native-go-compiler-and-71-beta-api-2026.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

Across four 2026 releases—**`v1.16`** (April), **`v1.17`** (June), **`v1.18`** (July 29), and **`v1.19`** (October 2026)—the Rust-implemented **Gleam** compiler matured both its **BEAM (Erlang)** and **JavaScript/TypeScript** backends while expanding fault-tolerant compilation, LSP refactoring, and in-browser Wasm compiler tooling ([Gleam Roadmap](https://gleam.run/roadmap/), [Gleam v1.18 Release](https://gleam.run/news/a-field-day-for-gleams-language-server/)). The headline **`v1.19`** milestone compiles directly to **Erlang abstract forms** (speeding up BEAM builds), emits **type-safe variant-checking FFI functions for TypeScript**, compacts JS `case`/small-list codegen, and exposes a **formatter method directly in the compiler's Wasm API**.

## 2. Release Progression (`v1.16` -> `v1.19`, 2026)

| Release     | Date         | Compiler & Backend Highlights                                                                                                                                | DX, Packaging & LSP Highlights                                                                                                                         |
| ----------- | ------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **`v1.16`** | Apr 2026     | JS source map generation; JS string-prefix perf; oversized int warnings on JS; package-level fault tolerance                                                 | `.mts`/`.cts`/`.jsx`/`.tsx` external files; Hex ownership transfer; invalid confusable-char diagnostics                                                |
| **`v1.17`** | Jun 2026     | `gleam export escript`; further JS pattern-matching optimization; fault-tolerant list-prepend & record-update parsing                                        | `todo` in constants; `gleam deps outdated` counts; LSP highlight references, remove redundant record update, create unknown module                     |
| **`v1.18`** | Jul 29, 2026 | JS singleton value optimization; faster formatter                                                                                                            | LSP record-field go-to-definition, find references & rename; auto-import updates on module rename; `HEXPM_READ_API_KEY`; git dependency subdirectories |
| **`v1.19`** | Oct 2026     | **Direct compilation to Erlang abstract forms** (faster BEAM builds); compact JS `case` & small list literals; **TypeScript variant-checking FFI functions** | `gleam compile-package --no-dev` & app file generation; LSP record & argument label support; **formatter method in compiler Wasm API**                 |

## 3. Architectural Trade-Offs & Design Lessons

- **Bypassing Intermediate Text Emit (`v1.19` Abstract Forms)**: Compiling directly to Erlang abstract forms instead of generating intermediate `.erl` source text eliminates an entire parse/lex pass in the Erlang compiler—a classic compiler-pipeline win for incremental rebuild latency.
- **Fault-Tolerant Compilation (`v1.16`–`v1.17`)**: Package-level fault tolerance and resilient parsing of incomplete list-prepend/record-update expressions keep LSP diagnostics, hover, and code actions responsive even when a file is mid-edit.
- **Ergonomic TypeScript Interop**: Generating type-safe variant-checking helper functions for TypeScript FFI solves a major friction point for ML-family languages targeting JS/TS hosts, where algebraic data types otherwise require fragile runtime `instanceof` or tag checks.
- **Limitations**: Gleam still has no native AOT machine-code backend (targeting BEAM and JS/TS only), so compute-heavy systems or zero-GC embedded/arcade loops remain better served by Rust, Zig, or Roc.

## 4. Cross-Platform, Wasm & Android Implications

- **Compiler-as-Wasm (`v1.19`)**: Shipping the Rust-built Gleam compiler + formatter as a Wasm module powers zero-install web playgrounds, browser IDEs, and docs without server-side compilation sandboxes.
- **Edge / Cloudflare Workers**: Compact JS `case` codegen, small-list optimizations, singleton values, and JS source maps make Gleam increasingly clean for Cloudflare Workers and browser bundles.

## 5. Concrete Relevance to `developing-today/code` (Roc & ROC Arcade)

- **Compiler Wasm API Blueprint for Roc**: Gleam `v1.19`'s Wasm compiler + formatter API is a direct reference for **Roc's Zig-based Wasm playground** and any browser-hosted ROC Arcade cartridge editor (format + type-check + emit entirely client-side).
- **Fault-Tolerant AST & Generated TS FFI**: Roc's host/web bridges benefit directly from Gleam's pattern of generating typed TypeScript variant-checker wrappers for tagged unions crossing the Wasm/JS boundary.

## 6. Verification & Epistemic Notes

- **Verified Facts**: All release months (`v1.16` Apr 2026, `v1.17` Jun 2026, `v1.18` Jul 29 2026, `v1.19` Oct 2026) and feature lists (Erlang abstract forms, TypeScript variant-checking FFI, compiler Wasm formatter API, JS source maps, `HEXPM_READ_API_KEY`, git subdirectories) are verified directly from `gleam.run/roadmap/` and the official `v1.18` release announcement.
