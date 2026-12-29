# Gleam 1.19 TS Variant FFI & Wasm Formatter Patterns for Roc

- **Slug**: `gleam-119-ts-variant-ffi-and-wasm-formatter-patterns-for-roc-starter`
- **Category**: Functional Compiler UX & Wasm Tooling
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r2` (researched)
- **Last Researched**: `2026-12-27`
- **Next Refresh**: `2027-06-27`
- **Related Items**:
  - [Gleam 1.16–1.19: Erlang Abstract Forms, TypeScript Variant FFI & Wasm Compiler API (2026)](./gleam-116-to-119-erlang-abstract-forms-ts-ffi-and-wasm-compiler-api-2026.md)
  - [Roc New Zig Compiler: ReleaseSafe & Erased-Callable Host ABI (2026)](./roc-new-zig-compiler-releasesafe-and-erased-callable-host-abi-2026.md)
  - [Roc Zig Compiler Wasm Playground Tracking for ROC Arcade](./roc-zig-compiler-wasm-playground-tracking-for-roc-arcade.md)
  - [Roc Compiler Zig Rewrite (2025–2026): Wasm Playground & Headerless Platform](./roc-compiler-zig-rewrite-2025-2026-89-to-92pct-zig-codebase-roc-playground-wasm-and-headerless-echo-platform-2026.md)
  - [TypeScript 7.0 Native Go Compiler & 7.1 Beta API (2026)](./typescript-7-native-go-compiler-and-71-beta-api-2026.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

Gleam **`v1.19.0`** (released October 5, 2026) ships two deceptively practical compiler-UX patterns that map directly onto **Roc** and **ROC Arcade** web tooling ([Gleam v1.19.0 Release Post](https://gleam.run/news/gleam-doesnt-compile-to-erlang-source-anymore/), [Gleam Roadmap](https://gleam.run/roadmap/)):

1. **In-Browser Wasm Formatting (`format_source`)**: By keeping `compiler-core` pure (zero filesystem or console I/O) and wrapping it in `compiler-wasm`, Gleam `v1.19.0` exposes a `format_source` function directly in its WebAssembly compiler bundle—giving browser playgrounds and interactive tours zero-latency formatting alongside fault-tolerant diagnostics ([Gleam Compiler Architecture](https://github.com/gleam-lang/gleam/blob/main/docs/compiler/README.md)).
2. **Generic-Preserving TypeScript Variant Predicates**: Previously, Gleam's generated `.d.ts` variant guards widened generic parameters to `unknown` (`value: any => value is Full<unknown>`). `v1.19.0` emits **overloaded TypeScript type predicates** (`Box$isFull<I>(value: Box$<I>): value is Full<I>` plus an `any` fallback), preserving full generic narrowing at JS/TS host boundaries without sacrificing untyped JS interop.

## 2. History & Evolution (`v1.16` → `v1.19`, 2026)

Gleam's 2026 cadence demonstrates incremental compiler-UX compounding:

- **`v1.16` (Apr 2026)**: Added JS source maps, package-level fault tolerance, and `.mts`/`.cts`/`.jsx`/`.tsx` external FFI file support ([Gleam Roadmap](https://gleam.run/roadmap/)).
- **`v1.17`–`v1.18` (Jun–Jul 2026)**: Expanded fault-tolerant parsing (`case`, pipelines, list-prepend, record updates), JS singleton value optimization, faster formatting, and LSP record-field rename/go-to-definition.
- **`v1.19.0` (Oct 5, 2026)**: Replaced Erlang source generation with direct **Erlang Abstract Forms** (binary external term format, cutting full-build latency and giving BEAM stacktraces exact Gleam line numbers), flattened JS decision-tree `case` output, optimized short JS list literals (`prepend(...)` instead of `arrayToList([...])`), added **TypeScript variant-checking overloads**, and exposed **`format_source`** in `compiler-wasm` ([Gleam v1.19.0 Release Post](https://gleam.run/news/gleam-doesnt-compile-to-erlang-source-anymore/)).

## 3. Architecture, Mechanics & State Models

### 3.1 Pure-Core / Multi-Shell Compiler Split

Gleam separates its Rust workspace into four cleanly layered crates ([Gleam Compiler Architecture](https://github.com/gleam-lang/gleam/blob/main/docs/compiler/README.md)):

| Crate             | I/O Policy                 | Responsibility                                                                      | Roc / ROC Arcade Parallel                                                                         |
| ----------------- | -------------------------- | ----------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------- |
| `compiler-core`   | **Pure / zero I/O**        | Parsing, fault-tolerant typechecking, exhaustiveness, formatting, JS/Erlang codegen | Roc Zig compiler core (`parse`/`can`/`check`/`fmt`) compiled cleanly for both native and `wasm32` |
| `compiler-cli`    | Filesystem + stdout/stderr | Build tool, Hex deps, `compile-package --no-dev`, `.app` generation                 | `roc` CLI and `id` build orchestration                                                            |
| `language-server` | LSP stdio                  | Incremental IDE hover, label rename, code actions on invalid/incomplete ASTs        | Roc LSP and `Launchpad` in-browser editor diagnostics                                             |
| `compiler-wasm`   | JS/Wasm bridge             | Browser compilation, diagnostics, and `v1.19.0` `format_source`                     | ROC Arcade browser playground Wasm bundle (`compile` + `check` + `format`)                        |

### 3.2 Generic-Preserving TypeScript Variant FFI Overloads

When a functional language compiles algebraic data types (Gleam custom types or Roc tag unions) across a JS/TS host boundary, naive generated type guards erase type parameters during narrowing:

```ts
// Pre-1.19: narrows Box<number> to Full<unknown> (type information lost)
export function Box$isFull(value: any): value is Full<unknown>;

// Gleam v1.19.0: overloaded predicate preserves generic parameter I
export function Box$isFull<I>(value: Box$<I>): value is Full<I>;
export function Box$isFull(value: any): value is Full<unknown>;
```

This two-overload pattern solves both sides of host interop simultaneously: typed TypeScript callers keep `Full<number>` without manual casts, while untyped JavaScript or dynamic JSON boundary callers still match the `any` overload safely ([Gleam v1.19.0 Release Post](https://gleam.run/news/gleam-doesnt-compile-to-erlang-source-anymore/)).

### 3.3 Fault-Tolerant Diagnostics & JS Codegen Tightening

- **Non-Cascading Diagnostics**: `v1.19.0` isolates invalid type-alias definitions so one broken alias no longer cascades errors across every usage site, adds explicit hints for git merge conflict markers, reversed record updates (`User(score: 10, ..lucy)`), and non-existent procedural operators (`+=`, `*=`), and restricts private-symbol existence hints strictly to same-package modules (avoiding information leakage from dependencies).
- **Flattened JS Decision Trees & Short Lists**: Collapsing nested `if` blocks into conjunctive checks (`if (isWibble(x) && x[0] === 1 && x[1] === 2)`) reduces branch count for JS JITs (even when gzipped bundle size is nearly unchanged), and emitting `prepend(1, prepend(2, prepend(3, empty)))` avoids temporary JS array allocation for short literals while retaining `arrayToList` for long lists.

## 4. Benchmarks, Trade-Offs & Failure Modes

- **Build Speed vs. Bytecode Maintenance**: On an extended `langcompilebench` benchmark (100 modules × 100 `"hello world"` functions, cold build), Gleam `v1.19.0` significantly outperformed `v1.17.0`, with Gleam (JS) and Gleam (Erlang) ranking competitively alongside Go and Erlang. Maintainers explicitly rejected targeting raw BEAM bytecode directly because BEAM bytecode evolves per OTP release, whereas Erlang Abstract Forms (also used by Elixir) provide a stable IR contract ([Gleam v1.19.0 Release Post](https://gleam.run/news/gleam-doesnt-compile-to-erlang-source-anymore/)).
- **Abstract-Form Serialization Bugs (`v1.19.1` Edge Case)**: Skipping Erlang source text removed a human-readable sanity check; in `v1.19.1`, `pub opaque` types referencing a local custom type emitted malformed `debug_info` abstract code that crashed Dialyzer ([Gleam Issue #6410](https://github.com/gleam-lang/gleam/issues/6410)). Any direct-IR or generated-FFI pipeline needs roundtrip validation against downstream consumers (`tsc --noEmit`, Dialyzer, or Roc ABI checks).
- **Overload Resolution & Nominal vs. Structural Tag Unions**: TypeScript overloads work cleanly for nominal custom types (`Box$<I>`), whereas Roc's structural open/closed tag unions require canonicalizing exported host union aliases at the module boundary before emitting `Tag$isVariant<T>` predicates.

## 5. Cross-Platform, Wasm & Android Implications

- **Browser Playgrounds (`wasm32`)**: Bundling `format_source` inside the same `compiler-wasm` artifact as typechecking avoids shipping a second parser/formatter binary (keeping Wasm download size bounded and guaranteeing formatter/parser syntax parity).
- **Web Workers & Shared Host Shells**: Running `compiler-wasm` (`check` + `format_source`) in a dedicated Web Worker keeps browser UI threads at 60–120 fps while users edit Roc arcade scripts in `Launchpad`.
- **Android / Mobile WebView**: Client-side Wasm formatting and diagnostics work offline inside Android WebViews and PWAs with zero server round-trips, matching `id`'s local-first architecture.

## 6. Evidence Classification

### Verified Facts

- Gleam `v1.19.0` (Oct 5, 2026) switched BEAM output from Erlang source to Erlang Abstract Forms, added `format_source` to `compiler-wasm`, flattened JS decision-tree `case` output, optimized short JS list literals via `prepend(...)`, and emitted overloaded TypeScript variant guards (`Box$isFull<I>(value: Box$<I>): value is Full<I>` + `any` fallback) ([Gleam v1.19.0 Release Post](https://gleam.run/news/gleam-doesnt-compile-to-erlang-source-anymore/), [Gleam Roadmap](https://gleam.run/roadmap/)).
- Gleam's workspace splits pure `compiler-core` (zero I/O) from `compiler-cli`, `language-server`, and `compiler-wasm` ([Gleam Compiler Architecture](https://github.com/gleam-lang/gleam/blob/main/docs/compiler/README.md)).
- Gleam `v1.19.1` exhibited a Dialyzer crash on malformed `debug_info` abstract code for `pub opaque` types referencing local custom types ([Gleam Issue #6410](https://github.com/gleam-lang/gleam/issues/6410)).

### Vendor / Author Claims

- Louis Pilfold notes that `langcompilebench` is a contrived benchmark (100×100 `"hello world"` functions) and insufficient alone for broad language conclusions, though indicative of fast cold builds.
- The release post notes that flattened JS `case` conditions yield little-to-no gzipped bundle size reduction while giving JS engines fewer branches to optimize, and that short-list `prepend` showed measurable speedups on Lustre-style workloads (with no gain on longer lists).

### Speculation & Open Questions

- How closely Roc's Zig-based compiler can mirror Gleam's single-artifact `compiler-wasm` (`compile` + `check` + `format_source`) size budget depends on stripping native LLVM/backend code cleanly from the Wasm build.
- Emitting TypeScript variant-guard overloads for Roc's structural tag unions will require defining stable nominal export wrappers in the Roc-to-Wasm/JS host binding generator.

## 7. Concrete Relevance to `id`, `Roc`, `Launchpad`, `Super`, and `Fleet`

- **`Roc` & ROC Arcade Web Tooling**: Expose a `format_source(src) -> Result<String, Diagnostic>` export directly alongside `check`/`compile` in the Roc Zig compiler Wasm bundle so browser playgrounds format Roc code client-side with zero backend calls.
- **`Launchpad` & `id` TypeScript Host Bridges**: Generate Gleam-v1.19-style overloaded TypeScript type predicates (`export function Action$isMove<T>(v: Action<T>): v is Move<T>;` + `any` fallback) for every exported Roc tag union or Rust `serde`/Wasm message enum crossing the JS/TS host boundary, and gate generated `.d.ts` files with `tsc --noEmit` in CI.
- **`Super` & `Fleet`**: Adopt Gleam's pure-core/zero-I/O crate split for shared `id` validation/formatting crates so the exact same parser, formatter, and non-cascading diagnostics run natively in `Fleet` CLIs, inside LSPs, and offline in `Launchpad` browser/Android WebView sessions.

## 8. Primary Citations

1. Louis Pilfold, _Gleam doesn't compile to Erlang source anymore (Gleam v1.19.0 released!)_, gleam.run (Oct 5, 2026): https://gleam.run/news/gleam-doesnt-compile-to-erlang-source-anymore/
2. Gleam Team, _Gleam's Development Roadmap (v1.16–v1.19)_, gleam.run (2026): https://gleam.run/roadmap/
3. Gleam Team, _Gleam Compiler Architecture (`compiler-core`, `compiler-cli`, `language-server`, `compiler-wasm`)_, GitHub: https://github.com/gleam-lang/gleam/blob/main/docs/compiler/README.md
4. Gleam Issue #6410, _Dialyzer crash: opaque type referencing a local custom type emits malformed abstract code in Gleam 1.19.1_, GitHub (Oct 9, 2026): https://github.com/gleam-lang/gleam/issues/6410
