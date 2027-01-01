# Embedded Lua Runtimes in Rust (`mlua 0.12.3`, Lua `5.5.1`, Luau `0.747`, LuaJIT `2.1`, 2025–2026): Sandboxing, Native Codegen, C/FFI ABI Boundaries, `wasm32-unknown-unknown`, Android, and Trade-Offs vs. QuickJS-NG & Wasmtime for `id`, `Roc`, and `Launchpad`

- **Catalog Lane**: Research Library Lane 3 — Languages, Apps & Runtimes (`doc/living/research-catalog/languages-apps-runtimes/`)
- **Tracking Reference**: `Refs #20785`
- **Research Date**: `2026-12-30`
- **Scope**: `mlua` `0.11.6`–`0.12.3` (Rust 2024 edition, `#[derive(UserData)]`, `MaybeSync`, `wasm32-unknown-unknown` builds, panic/abort FFI boundaries); **Lua `5.5.0`–`5.5.1`** (Dec 2025 – Aug 2026: explicit `global` declarations, read-only `for` counters, incremental major GC, ~60% more compact arrays, static fixed binary chunks); **Roblox Luau `0.672`–`0.747`/`0.748`** (`LuauSolverV2` default type solver, Native Code Generation specialization, 16-byte userdata alignment, `lua_newuserdatataggedwithmetatable`, stackless yieldable `pcall`/`xpcall`, `Luau.Require`, `vector`/`buffer` fast-calls); **LuaJIT `2.1` rolling** (`v2.1.1787165859`); architectural comparison against QuickJS-NG/Boa and Wasmtime/Extism for `id`, `Super`, `Roc` arcade plugins, and `Launchpad`.

---

## 1. Executive Assessment

When embedding a lightweight scripting runtime inside a Rust host (`id`, `Super`, `Roc` arcade game hosts, or `Launchpad` CLI/automation), teams in late 2026 face a three-way choice: embedded JavaScript ([QuickJS-NG / Boa / Hermes v1](./embedded-js-runtimes-2025-2026-quickjs-ng-rquickjs-rustsec-2026-0709-vs-boa-022-brimstone-and-hermes-v1-for-id-launchpad-and-android-2026.md)), WebAssembly components ([Extism & Wasmtime 48 LTS](./extism-v112-to-wasmtime-48-lts-2025-2026-wasm-plugin-pool-fuel-helm4-and-component-model-tradeoffs-2026.md)), or the **Lua family via Rust's `mlua` (`0.12.3`)**. Between late 2025 and December 2026, all three Lua backends inside `mlua` underwent major milestones that sharply separate their operational niches:

1. **Luau `0.747` (via `mlua 0.12.3`) is the strongest default for untrusted, sandboxed scripting and game/arcade plugins**: Upstream Luau graduated its new type solver (`LuauSolverV2`) out of experimental to **default** in `0.747`, matured **Native Code Generation (NCG)** with runtime tag/userdata specialization, guaranteed **16-byte userdata alignment**, and paired with `mlua 0.12.3`'s `Lua::set_interrupt_oneshot`, `Lua::set_memory_category`, `Lua::heap_dump`, `Lua::set_jit_options`, and virtual-filesystem `Require` trait ([mlua Releases](https://github.com/mlua-rs/mlua/releases), [Luau Releases](https://github.com/luau-lang/luau/releases), [luau-lsp CHANGELOG](https://github.com/JohnnyMorganz/luau-lsp/blob/main/CHANGELOG.md)).
2. **Lua `5.5.1` (Dec 2025 / Aug 2026) is the cleanest minimal C-runtime embed for trusted config/automation and Wasm**: Five years after Lua 5.4 (`5.4.9` is final), Lua 5.5 added **incremental major garbage collections**, **~60% smaller memory footprints for large arrays**, **static (fixed) binary chunks** that reuse original memory in place, explicit `global` declarations, and read-only `for`-loop variables—all supported in `mlua` under the `lua55` feature flag ([Phoronix Lua 5.5](https://www.phoronix.com/news/Lua-5.5-Released), [Lua 5.5 Changes](https://tisankan.dev/writing/lua-5-5-what-changed)).
3. **LuaJIT `2.1` rolling (`v2.1.1787165859`) remains the raw throughput king for trusted server-side scripts—but is disqualified for Wasm, untrusted sandboxes, and locked-down mobile JIT environments**: LuaJIT stays Lua 5.1-compatible with rolling timestamp snapshots (`luajit-src-rs`) and unmatched trace-JIT speed, yet lacks `wasm32-unknown-unknown` support, faces W^X JIT restrictions on locked-down mobile platforms, and breaks sandboxing if its C `ffi` library is exposed.

**Bottom Line for `developing-today/code`**:

- For **untrusted user/mod scripts** (e.g., `Roc` arcade scripting hooks, `id` client plugins, or `Super` automation rules): prefer **Luau `0.747+` via `mlua 0.12.3`** when you want fast startup, static gradual typing (`luau-lsp`), deterministic one-shot interrupts, and per-category heap dumps without Wasm toolchain friction—or **Wasmtime/Extism** ([Extism vs. Wasmtime WIT](./extism-vs-wasmtime-wit-and-hyperlight-wasm-for-id-fleet-and-roc-plugins-2026.md)) when you need polyglot Rust/Zig/Roc guest compilation and hard linear-memory isolation.
- For **minimal trusted configuration/DSL embedding** (including `wasm32-unknown-unknown` browser/edge builds): use **Lua `5.5.1` via `mlua 0.12.3`** (`lua55` feature).

---

## 2. Backend Evolution Matrix (2025–2026)

| Dimension                              | Roblox Luau (`0.747` / `0.748`)                                                                                                                                              | PUC-Rio Lua (`5.5.1`)                                                                                                                                      | LuaJIT `2.1` Rolling (`v2.1.1787165859`)                                                                                 |
| -------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------ |
| **Release Cadence (2025–2026)**        | Weekly/biweekly upstream (`0.672` → `0.747`/`0.748`) ([Luau Releases](https://github.com/luau-lang/luau/releases), [qsv 30.0.0](https://zenodo.org/records/20264243/latest)) | `5.5.0` (Dec 22, 2025) → `5.5.1` (Aug 3, 2026); `5.4.9` (Aug 25, 2026) is final 5.4 ([Lua 5.5 Changes](https://tisankan.dev/writing/lua-5-5-what-changed)) | Rolling git snapshots (`v2.1.1787165859` in Dec 2026) ([GCP Release Notes](https://docs.cloud.google.com/release-notes)) |
| **Language & Type System**             | Lua 5.1 base + gradual static types (`LuauSolverV2` **default** in `0.747`), `vector` & `buffer` libs, experimental Classes RFC                                              | Explicit `global` declarations, read-only `for` loop vars, named vararg tables (`...args`), `table.create`                                                 | Lua 5.1 upwards-compatible + partial 5.2/5.3 extensions + C `ffi` module                                                 |
| **Execution Engine**                   | Register bytecode VM + **Native Codegen (NCG)** with runtime tag/userdata specialization & `@noinline`                                                                       | Portable ANSI C bytecode VM (no JIT); incremental major GC + ~60% more compact large arrays                                                                | Hand-tuned assembly interpreter + **Trace JIT** (x86_64/ARM64)                                                           |
| **Sandboxing & Resource Limits**       | Built-in sandbox design: `set_interrupt_oneshot`, `set_memory_category`, `heap_dump`, virtual-FS `Require`, no `os`/`io`/`ffi`                                               | Cooperative debug-hook instruction limits + custom allocator memory caps (`luaL_openselectedlibs`)                                                         | Poor for untrusted code (`ffi` bypasses sandbox; trace JIT attack surface)                                               |
| **`wasm32-unknown-unknown` & Android** | Compiles cleanly via C++ (`luau-src-rs`); NCG disabled on Wasm/restricted mobile, fast interpreter fallback                                                                  | Pure C (`lua-src-rs`); smallest binary, clean on `wasm32-unknown-unknown` and Android 16KB-page NDK                                                        | **No Wasm target**; ARM64 Android/iOS subject to W^X JIT constraints                                                     |
| **`mlua 0.12.3` Feature Flag**         | `luau` / `luau-jit` (`luau-src-rs`)                                                                                                                                          | `lua55` (`lua-src-rs`)                                                                                                                                     | `luajit` / `luajit52` (`luajit-src-rs`)                                                                                  |

---

## 3. Deep Dive: `mlua 0.12.x` Architecture, FFI Soundness & ABI Boundaries

`mlua` (`0.11.6` in Jan 2026 → `0.12.0` in Jul 2026 → `0.12.3` on Nov 22, 2026; ~3k GitHub stars, 1.6M+ downloads) is the de facto Rust binding layer spanning Lua 5.1–5.5, LuaJIT, and Luau ([mlua Releases](https://github.com/mlua-rs/mlua/releases), [mlua CHANGELOG](https://docs.rs/crate/mlua/latest/source/CHANGELOG.md), [mlua-rs Org](https://github.com/mlua-rs)):

### 3.1 Ergonomics & Rust 2024 Modernization (`0.12.0`–`0.12.3`)

- **Lifetime-Free Handles & `MaybeSync`**: `mlua` dropped the legacy `'lua` lifetime parameter (storing weak references inside handle types) and introduced the `MaybeSync` trait for userdata types, allowing `Lua` handles to become genuinely `Send + Sync` when the `send` feature flag is enabled.
- **Proc-Macro UserData (`0.12.0`–`0.12.1`)**: Added `#[derive(UserData)]` and `#[mlua::userdata_impl]`, with `0.12.1` lifting the single-module restriction so `#[mlua::userdata_impl]` can live in a separate module from `#[derive(UserData)]` (`#726`).
- **Modular Crate Layout & Async Coroutines**: Reorganized types into explicit submodules (`chunk`, `debug`, `error`, `function`, `table`, `string`, `state`, `thread`, `userdata`, `luau`), added `Lua::yield_with` as an async-friendly `coroutine.yield` replacement, and added thread create/resume/yield lifecycle callbacks across all backends including Luau.
- **Serde & Numeric Soundness (`0.12.2`–`0.12.3`)**: Added a default `recursion_limit` of `128` to `SerializeOptions` and `DeserializeOptions` (preventing stack-overflow DoS on cyclic/deeply nested untrusted tables), rejected fractional Lua floats during Rust integer conversions on Lua 5.3+ and Luau, fixed integer/float comparison precision loss, and added `IntoLua`/`FromLua` for `Wrapping`, `Saturating`, and `NonZero` integer types (`#438`).

### 3.2 Panic & Unwind Hazards Across the C/C++ ABI Boundary

Embedding C/C++ VMs inside Rust requires strict unwind discipline—comparable to the C ABI boundary guarantees tracked in [abi-cafe & libabigail](./abi-cafe-and-libabigail-abidiff-cross-compiler-c-abi-verification-for-rust-zig-and-roc-dll-boundaries-2026.md) and [PyO3 0.28–0.30.1](./pyo3-028-to-0301-2026-windows-raw-dylib-linking-free-threaded-python-315-abi3-soundness-and-rustsec-fixes-2026.md):

- **Abort on `Lua::exec_raw` Panic (`0.12.3`, `#762`)**: Unwinding a Rust panic across a C/C++ Lua frame causes undefined behavior; `0.12.3` explicitly aborts if `Lua::exec_raw` panics.
- **Abort on Luau Userdata Destructor Panic (`0.10.4`+)**: Luau's garbage collector cannot survive exceptions/panics during userdata finalization, so `mlua` triggers a process abort rather than corrupting GC state.
- **Scoped Userdata & Reference Stack Hardening (`0.12.2`)**: Fixed scoped userdata/callbacks outliving their scope during cleanup, hardened callback/destructor error handling against Lua state corruption, and turned reference stack exhaustion into clean `Result::Err` returns.
- **Removed Luau `integer64` (`0.12.3`)**: After briefly introducing experimental Luau `integer64` support earlier in 2026, `mlua 0.12.3` removed `integer64` and deprecated `StdLib::INTEGER` to stay aligned with upstream Luau `0.747+` (where numeric precision uses IEEE-754 doubles plus 52-bit integer semantics and `buffer` byte views).

---

## 4. Deep Dive: Luau `0.747` & Lua `5.5.1` Runtime Internals

### 4.1 Luau `0.747` (Type Solver V2, Native Codegen & 16-Byte Userdata)

- **Type Solver V2 Default**: Upstream Luau removed the experimental gate on `LuauSolverV2`; `luau-lsp analyze` now enables it by default (`--flag:LuauSolverV2=false` opts out), bringing ~9% faster nonstrict disjoint-union checking, better generic bound capture, and `luau-lsp/codeGen` annotated disassembly inspection ([Luau Releases](https://github.com/luau-lang/luau/releases), [luau-lsp CHANGELOG](https://github.com/JohnnyMorganz/luau-lsp/blob/main/CHANGELOG.md)).
- **Native Code Generation (NCG)**: Runtime recompilation now collects tag and userdata type feedback to specialize arithmetic, field access, and `__namecall` dispatch; adds accelerated direct userdata access and frozen metatable cache access; lowers VM-to-native promotion thresholds; and adds `@noinline` to control both compile-time and runtime inlining.
- **Game/Engine C ABI Ergonomics**: `lua_newuserdatataggedwithmetatable` combines tagged userdata allocation and shared metatable assignment into one call (measured **3× faster** for small frequent types like colors or matrices), while guaranteeing **16-byte alignment** for SIMD-friendly structs when paired with a 16-byte-aligned global allocator ([Latest Luau](https://wiki.gideros.rocks/index.php/Latest_Luau)).
- **Coroutine & OOM Resilience**: `pcall`/`xpcall` are now stackless inside yieldable contexts (lifting C call-depth limits), `luaL_callyieldable` enables nested yieldable C functions, and `luau_load` / `lua_checkstack` return clean errors instead of throwing on OOM.

### 4.2 Lua `5.5.1` (Incremental Major GC, Compact Arrays & Fixed Binaries)

- **Memory & Latency Wins**: Major garbage collections now run **incrementally**, curbing tail-latency pauses in long-lived host processes; large arrays consume roughly **60% less memory** via compact internal layout; and **static (fixed) binary chunks** allow Lua to reuse mapped bytecode memory directly without duplicating internal structures ([Phoronix Lua 5.5](https://www.phoronix.com/news/Lua-5.5-Released), [Lua 5.5 Changes](https://tisankan.dev/writing/lua-5-5-what-changed)).
- **Safer Scripting Semantics**: Once `global x` is declared in a scope, misspelled writes to undeclared globals become compile-time errors (`attempt to assign to const variable`); `for`-loop control variables are read-only; and `LUA_COMPAT_GLOBAL` preserves temporary compatibility for scripts that used `global` as an identifier.

---

## 5. Cross-Platform, Wasm & Android Implications

- **WebAssembly (`wasm32-unknown-unknown`)**: `mlua 0.12.3` added explicit `wasm32-unknown-unknown` build documentation ([mlua Releases](https://github.com/mlua-rs/mlua/releases)). Both **Lua 5.5.1** (C) and **Luau 0.747** (C++, interpreter mode) target Wasm cleanly for browser/edge execution in `Launchpad` or Cloudflare Workers—whereas **LuaJIT 2.1 cannot target Wasm**. Note that compiling C/C++ Lua sources to `wasm32-unknown-unknown` requires matching C/C++ sysroot/clang flags in Nix/Cargo builds (similar to the Node-API/Wasm cross-compilation trade-offs in [napi-rs v3](./napi-rs-v3-2025-2026-node-api-c-abi-wasm32-wasip1-threads-emnapi-use-napi-cross-and-nodejs-26-lts-vs-wasm-bindgen-and-ubrn-for-launchpad-and-id-2026.md)).
- **Android 16 KB Page Alignment & NDK r28–r31**: Embedding `mlua` (`luau` or `lua55`) inside a Rust `.so` loaded via JNI (`id` Android app) inherits the host library's ELF alignment and allocator guarantees—ensure `cargo-ndk` passes 16 KB page alignment flags per [Android NDK r28–r29 & cargo-ndk 4.12](./android-ndk-r28-to-r29-and-cargo-ndk-412-2025-2026-feb-2027-16kb-enforcement-allocator-zram-rules-and-rust-jnilibs-2026.md). Disable Luau NCG (or test W^X policy compliance) on Android builds where SELinux `execmem` restrictions block RWX JIT pages; Luau's bytecode interpreter remains fast without JIT.
- **Comparison vs. Embedded JS & Wasm Plugins**:
  - Compared to **QuickJS-NG (`rquickjs`)** ([Embedded JS Runtimes 2025–2026](./embedded-js-runtimes-2025-2026-quickjs-ng-rquickjs-rustsec-2026-0709-vs-boa-022-brimstone-and-hermes-v1-for-id-launchpad-and-android-2026.md)): Luau offers smaller VM memory overhead, built-in `vector` SIMD types, first-class gradual static typing (`luau-lsp`), and zero npm/ESM bundler complexity, though web developers are far more familiar with JS/TS.
  - Compared to **Wasmtime 48 LTS / Extism** ([Extism & Wasmtime 48 LTS](./extism-v112-to-wasmtime-48-lts-2025-2026-wasm-plugin-pool-fuel-helm4-and-component-model-tradeoffs-2026.md)): Wasmtime provides stronger hardware-backed linear-memory isolation and polyglot Rust/Zig/Roc guest support, while `mlua` + Luau eliminates guest compilation pipelines and provides sub-millisecond hot-reload for lightweight game/UI scripts.

---

## 6. Concrete Relevance & Recommendations for `developing-today/code`

1. **`Roc` Arcade & Game Scripting (`doc/roc-arcade-program/`)**: If arcade titles or editor tools need hot-reloadable user scripts or level logic without requiring players to install a Wasm compiler, **Luau `0.747+` via `mlua 0.12.3`** is the top pick—leveraging `vector` fast-calls, 16-byte userdata alignment, `set_interrupt_oneshot` frame-budget guards, and `luau-lsp` editor autocomplete.
2. **`id` (Android & Desktop Rust Core) & `Super`**: For untrusted user rules/extensions where JS ecosystem expectations aren't mandatory, sandboxed **Luau** (`mlua 0.12.3` with `send`, `serialize`, `recursion_limit`, `set_memory_category`, and interpreter-only mode on Android) avoids `rquickjs` advisory churn while keeping binary size tight.
3. **`Launchpad` & Nix/Rust CLI Tooling**: For trusted config/DSL scripts that must also run in `wasm32-unknown-unknown` browser sandboxes, **Lua `5.5.1` (`lua55`)** gives the smallest C footprint, incremental major GC, and compile-time `global` typo catching.
4. **FFI Safety Gate**: In any `mlua` host crate in `developing-today/code`, enforce a CI lint/review rule forbidding panics inside `Lua::exec_raw` and Luau userdata `Drop` impls (since both intentionally abort the host process) and always set explicit `recursion_limit` and memory/interrupt budgets before executing external scripts.

---

## 7. Primary Sources

- [mlua Releases (`v0.11.6` – `v0.12.3`, Jan–Nov 2026)](https://github.com/mlua-rs/mlua/releases)
- [mlua `0.12.3` CHANGELOG on Docs.rs](https://docs.rs/crate/mlua/latest/source/CHANGELOG.md)
- [mlua-rs GitHub Organization (`mlua`, `luau-src-rs`, `lua-src-rs`, `luajit-src-rs`)](https://github.com/mlua-rs)
- [Luau Upstream Releases (`luau-lang/luau`)](https://github.com/luau-lang/luau/releases)
- [luau-lsp CHANGELOG (`Luau 0.747` & `LuauSolverV2` Default)](https://github.com/JohnnyMorganz/luau-lsp/blob/main/CHANGELOG.md)
- [Latest Luau Runtime & C API Summary (Dec 2025: `vector`, `Luau.Require`, 16-byte userdata, stackless `pcall`)](https://wiki.gideros.rocks/index.php/Latest_Luau)
- [Phoronix: Lua 5.5 Released With Declarations For Global Variables, Garbage Collection Improvements (Dec 22, 2025)](https://www.phoronix.com/news/Lua-5.5-Released)
- [Lua 5.5: What Changed from 5.4 and Whether to Upgrade (`5.5.1` Aug 2026, `5.4.9` final)](https://tisankan.dev/writing/lua-5-5-what-changed)
- [Introduction to New Features of Lua 5.5 (Zenn)](https://zenn.dev/nuskey/articles/lua55-catchup?locale=en)
- [Lune Standalone Luau Runtime CHANGELOG](https://github.com/lune-org/lune/blob/main/CHANGELOG.md)
- [qsv 30.0.0 Release Record (Luau 0.748 via `mlua`, Nov 2026)](https://zenodo.org/records/20264243/latest)
- [Google Cloud Release Notes (LuaJIT `v2.1.1787165859`, Dec 2026)](https://docs.cloud.google.com/release-notes)
