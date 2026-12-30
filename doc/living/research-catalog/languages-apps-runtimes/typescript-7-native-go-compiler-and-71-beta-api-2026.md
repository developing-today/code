# TypeScript 7.0 Native Go Compiler (`tsgo` -> `tsc`) & 7.1 Beta Programmatic API (2026)

- **Slug**: `typescript-7-native-go-compiler-and-71-beta-api-2026`
- **Category**: Compilers, Type Systems & Web Toolchains
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r2` (researched)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [TypeScript 7 & 7.1 `contentMappers` Migration for id Web Starter](./typescript-7-and-71-contentmappers-migration-for-id-web-starter.md)
  - [Gleam 1.16–1.19: Erlang Abstract Forms, TypeScript Variant FFI & Wasm Compiler API (2026)](./gleam-116-to-119-erlang-abstract-forms-ts-ffi-and-wasm-compiler-api-2026.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

In **2026**, Microsoft completed the native Go port of the TypeScript compiler (`typescript-go`, permanently archived in **September 2026** after merging back into `microsoft/TypeScript`) and shipped **TypeScript 7.0** (Beta April 21, 2026; stable `7.0.x` thereafter) alongside **TypeScript 7.1 Beta** (October 20, 2026) ([microsoft/typescript-go](https://github.com/microsoft/typescript-go), [Announcing TypeScript 7.0 Beta](https://devblogs.microsoft.com/typescript/announcing-typescript-7-0-beta/), [RealJS TypeScript 7 Guide Dec 2026](https://realjs.com/typescript-7/)). Replacing the single-threaded JS compiler from TypeScript `1.x–6.0`, TypeScript `7.0` parses, type-checks (defaulting to four type-checking workers), and emits JS/declarations in parallel across CPU cores, speaks native **Language Server Protocol (LSP)** for editors and CLI tools, retains TypeScript `6.0`'s `strict`-by-default behavior (introduced March 23, 2026), and moves the programmatic compiler API into **7.1** (`typescript/sync`, `typescript/async`, `typescript/ast`) with `contentMappers` for framework files.

## 2. Architecture & Ecosystem Transition

- **Parallel Native Go Execution**: TypeScript `7.0` parallelizes scanning/parsing, project-reference builds, declaration/JS emit, and type-checking (4 workers by default), with a `--singleThreaded` escape hatch for deterministic debugging or constrained CI containers ([Announcing TS 7.0 Beta](https://devblogs.microsoft.com/typescript/announcing-typescript-7-0-beta/)). Command naming moved from `@typescript/native-preview` (`tsgo`) to standard `tsc` from 7.0 RC onward ([typescript-go](https://github.com/microsoft/typescript-go)).
- **Diagnostic Parity & Strict Defaults**: TypeScript `6.0` (March 23, 2026) flipped `strict: true` on by default, and `7.0.2` matches `6.0.3` error reporting on core checks while intentionally tightening JS/JSDoc analysis (e.g., disallowing values in type positions without `typeof`) and dropping legacy ES5 emit targets ([RealJS Dec 2026](https://realjs.com/typescript-7/)).
- **LSP-Native Editor Backend**: The editor experience runs on the same Go compiler foundation over standard LSP, simplifying integration beyond VS Code (Neovim, Helix, Zed, Copilot CLI).
- **TypeScript 7.1 Beta API & `contentMappers` (Oct–Dec 2026)**: Because `7.0` shipped without a stable programmatic JS compiler API, tools like `ts-morph`, `typescript-eslint`, and Vue/Svelte/Astro checkers waited for **7.1 Beta** (October 20, 2026), which splits the API into `typescript/sync`, `typescript/async`, and `typescript/ast` and introduces `tsconfig.json` `contentMappers` (requiring `tsc --runExternalCode`). `typescript-eslint 8.73.0` added an experimental opt-in 7.1 backend on November 16, 2026; as of December 2026, 7.1 remains in beta with no stable release date yet ([RealJS Dec 2026](https://realjs.com/typescript-7/)).

## 3. Trade-Offs, Failure Modes & Migration Risks

- **Tooling Ecosystem Lag**: Plain `tsc` builds and Vite/esbuild/SWC pipelines can upgrade to `7.0.x` immediately, but monorepos relying on custom AST transforms, `ts-morph`, or typed `typescript-eslint` rules must either stay on `6.0.x` or run dual `6.0` + `7.0` checks until `7.1` stabilizes.
- **Removed `tsconfig` Options & ES5 Drop**: Legacy ES5 targets require staying on `6.0` or post-transpiling via Babel; JS files with loose JSDoc patterns may need `typeof` annotations.
- **External Code Execution Security (`--runExternalCode`)**: `contentMappers` execute third-party mapper code during type-checking, requiring explicit opt-in and lockfile/Nix pinning in CI.

## 4. Cross-Platform, Wasm & Android Implications

- **Zero Node.js Runtime Bottleneck in CI/Nix**: Native Go binaries eliminate V8 heap limits and GC pauses during large monorepo type-checks in Nix sandboxes and Linux/macOS/Windows CI runners.
- **Browser / Wasm Trade-Off**: While Go can target Wasm, in-browser playgrounds and web editors still weigh native Go binary/Wasm sizes against lightweight JS/Rust checkers.

## 5. Concrete Relevance to `developing-today/code` (`id`, `launchpad` & Nix)

- **Fast CI Type-Checking**: Any TypeScript web/Cloudflare Workers frontend in `developing-today/code` (e.g., `id` web UI, Launchpad dashboards) can adopt `tsc` `7.0.x` immediately for plain type-checking in Nix CI while keeping `typescript-eslint` on its supported matrix until `7.1` GA.
- **Compiler Architecture Benchmark**: TypeScript's Go rewrite reinforces the same engineering lesson we track in Roc's Zig rewrite—parallel native frontends + native LSP cut iteration latency by an order of magnitude compared to GC-heavy JS/scripting hosts.

## 6. Verification & Epistemic Notes

- **Verified Facts**: April 21, 2026 TS 7.0 Beta (`--singleThreaded`, parallel workers, LSP), September 2026 archival of `microsoft/typescript-go`, March 23, 2026 TS 6.0 `strict` default, October 20, 2026 TS 7.1 Beta (`typescript/sync`, `typescript/async`, `typescript/ast`, `contentMappers`, `--runExternalCode`), and November 16, 2026 `typescript-eslint 8.73.0` experimental 7.1 backend are verified directly from Microsoft's TypeScript blog, GitHub, and December 2026 release tracking.
