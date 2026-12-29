# Emscripten (4.0–5.0.6) & .NET 10 LTS / .NET 11 NativeAOT (2025–2026): `emdawnwebgpu`, Wasm64, JSPI, CoreCLR Mobile & C-ABI Boundaries for `id` and Roc

- **Catalog Lane**: Research Library Lane 3 — Languages, Apps & Runtimes (`languages-apps-runtimes`)
- **Series Slug**: `research-library-lane3-b130-v1`
- **Status**: Completed (`2026-12-28`)
- **Next Refresh**: `2027-04-01` (CoreCLR-on-WebAssembly productionization in `.NET 12` previews, `.NET 11` Android R8/NativeAOT GC bridge fixes, and Emscripten `5.x` `wasm2js` removal)
- **Tracking Refs**: `Refs #20785`

## Executive Summary

Across 2025–2026, **Emscripten (`4.0.10` → `5.0.6`)** and **Microsoft `.NET 10` LTS / `.NET 11` (November 10, 2026)** underwent major architectural shifts across WebAssembly compilation, C-ABI native interop, and mobile runtime consolidation:

- **Emscripten `4.0.10+` → `5.0.6` (2025–2026)**:
  - **WebGPU C-ABI Transition (`--use-port=emdawnwebgpu`)**: Deprecated the built-in `-sUSE_WEBGPU` bindings in favor of Dawn's remote port **`emdawnwebgpu`** (requiring Emscripten `4.0.10+`), implementing the **`webgpu.h` C API** stabilized in September 2025 ([Emscripten emdawnwebgpu port](https://github.com/emscripten-core/emscripten/blob/main/tools/ports/emdawnwebgpu.py), [Khronos SIGGRAPH Jul 2026](https://www.khronos.org/assets/uploads/developers/presentations/WebGL%2BWebGPU_-_SIGGRAPH_Jul26.pdf)). Major C++ ecosystems (including Dear ImGui `#9281` in March 2026) dropped support for Emscripten `< 4.0.10`.
  - **JSPI, Wasm64 & Legacy JS Retirement**: Paired WebGPU and C++ async workloads with **JSPI (`WebAssembly.promising`)** and **Wasm64 (`MEMORY64`)** while formally tracking deprecation/removal of `wasm2js` (`-sWASM=2`, `emscripten#27608`, Aug 2026) after Rust dropped `asmjs-unknown-emscripten` in February 2026.
- **`.NET 10` LTS & `.NET 11` STS (Nov 10, 2026) NativeAOT & Runtime Unification**:
  - **CoreCLR Replaces Mono on Mobile**: Starting in `.NET 11` Preview 4 and finalized in Preview 6 → GA, **CoreCLR is the sole runtime for `.NET MAUI` on Android, iOS, Mac Catalyst, and tvOS**—retiring 15+ years of Mono on mobile and bringing tiered JIT, ReadyToRun (R2R), PGO, and `dotnet-trace`/`dotnet-counters` to mobile while dropping Android `x86` and API `<= 23` ([.NET Blog May 2026](https://devblogs.microsoft.com/dotnet/dotnet-maui-moves-to-coreclr-in-dotnet-11/), [.NET Blog Jul 2026](https://devblogs.microsoft.com/dotnet/coreclr-progress-and-mono-timeline-dotnet-maui/)).
  - **NativeAOT CLI Host & Runtime Async**: `.NET 11` enabled the **NativeAOT CLI host** (`DOTNET_CLI_ENABLEAOT`) and warm **MSBuild Server** by default, shipped **Runtime Async** (tiered JIT + tier-0 tail-await), **C# 15** union types and closed hierarchies, **MSTest + NativeAOT** source-generated testing, and IEEE 754-2019 `Decimal32/64/128` ([Visual Studio Magazine Aug 2026](https://visualstudiomagazine.com/articles/2026/08/19/net-11-preview-7-turns-on-nativeaot-cli-and-msbuild-server-by-default.aspx), [.NET Blog](https://devblogs.microsoft.com/dotnet/page/10/)).
  - **WebAssembly Split & C-ABI Reality**: Blazor WebAssembly remains on **Mono** in `.NET 11`, while **CoreCLR-on-WebAssembly** (with RyuJIT/R2R Wasm, a CoreCLR-WASI host, and `cDAC` stack-walking) reached the milestone of passing the `.NET` libraries test suite end-to-end. However, real NativeAOT/Wasm friction persists (`dotnet/runtime#109338` fixed Wasm `UnmanagedCallersOnly` `> 8` arguments in `.NET 11` only; `dotnet/android#10567` NativeAOT GC bridge flakiness; `dotnet/android#11672` `.NET 11` Android R8 publish crash).
- **Verdict for `developing-today/code` (`id`, Roc, Launchpad, Android)**:
  - **Emscripten `4.0.10+`/`5.x`** is strictly relevant when compiling legacy C/C++ libraries (e.g., OpenBLAS/FFmpeg/C++ game engines) to browser WebGPU via `--use-port=emdawnwebgpu`, **not** as a primary compiler for Rust/Zig/Roc (`wasm32-unknown-unknown` / `wasm32-wasip2` + `wgpu` + `wasm-opt` avoid Emscripten's JS glue and POSIX emulation weight).
  - **`.NET 10` LTS / `.NET 11` NativeAOT** demonstrates production-grade C-ABI shared library export (`[UnmanagedCallersOnly]`) and mobile runtime unification, yet its GC-bridge and trimming/reflection friction confirm why **Rust + Zig + Roc** remain a cleaner, smaller, zero-GC foundation for `id`, `fleet`, and ROC Arcade hosts.

---

## 1. Emscripten `4.0.10+` → `5.0.6`: WebGPU C-ABI, JSPI, Wasm64 & Cleanup

Emscripten (dual-licensed **MIT** and **University of Illinois / NCSA**) compiles C/C++ via LLVM/Clang and Binaryen (`wasm-opt`) into WebAssembly paired with a JavaScript runtime glue layer.

### 1.1 `emdawnwebgpu` Replaces `-sUSE_WEBGPU`

- **Why the break happened**: Emscripten's built-in `-sUSE_WEBGPU` bindings lagged the evolving `webgpu.h` C header and tied WebGPU API churn directly to Emscripten releases ([emscripten#23432](https://github.com/emscripten-core/emscripten/issues/23432)).
- **The `4.0.10+` Remote Port Model**: Dawn now maintains **`emdawnwebgpu`**, and Emscripten `4.0.10+` vendors a remote port (`--use-port=emdawnwebgpu` at both compile and link time) that downloads a pinned Dawn package implementing `<webgpu/webgpu.h>` (stabilized September 2025) and Dawn's `<webgpu/webgpu_cpp.h>` (still unstable) ([emdawnwebgpu.py](https://github.com/emscripten-core/emscripten/blob/main/tools/ports/emdawnwebgpu.py)).
- **Code-Size Mandate**: Dawn's port documentation explicitly warns to enable Closure Compiler (`--closure 1`) in release builds to shrink JS binding glue.
- **Ecosystem Floor**: Dear ImGui's `imgui_impl_wgpu.cpp` migrated to `--use-port=emdawnwebgpu` in October 2025 and removed support for Emscripten `< 4.0.10` on March 9, 2026 (`#9281`) ([Skia/ImGui backend](https://skia.googlesource.com/external/github.com/ocornut/imgui/+/docking/backends/imgui_impl_wgpu.cpp)).

### 1.2 JSPI, Wasm64, `wasm2js` Deprecation & POSIX Edge Cases

- **JSPI (`WebAssembly.promising`)**: Replaces heavy Asyncify whole-program instrumentation for synchronous-looking C++ calls into async WebGPU/browser APIs, though misconfigured builds still hit runtime traps when suspending outside `WebAssembly.promising` ([emscripten#24302](https://github.com/emscripten-core/emscripten/issues/24302)).
- **Wasm64 (`-sMEMORY64=1`)**: Allows C/C++ codebases exceeding 4 GiB linear memory (e.g., scientific/CAD/VTK `9.7` builds — [VTK 9.7 notes](https://docs.vtk.org/en/v9.7.0/release_details/9.7.html)) to target 64-bit pointers, at the cost of larger address instructions and JS `BigInt` boundary conversions.
- **Retiring `wasm2js` (`-sWASM=2`)**: In August 2026 (`emscripten#27608`), Emscripten opened formal deprecation/removal tracking for `wasm2js` after finding near-zero active GitHub CI usage and following Rust's February 2026 removal of `asmjs-unknown-emscripten` ([emscripten#27608](https://github.com/emscripten-core/emscripten/issues/27608)).
- **Emscripten `5.0.x` POSIX Friction**: Even on `emsdk 5.0.6` (April 2026), subtle POSIX emulation mismatches persist—such as `ftruncate` failing on an already-open writable fd when file permission bits lack write access ([emscripten#26709](https://github.com/emscripten-core/emscripten/issues/26709)).

---

## 2. `.NET 10` LTS & `.NET 11` STS (`2025`–`2026`): NativeAOT, CoreCLR Mobile & Wasm

With **`.NET 8` and `.NET 9` reaching End of Support on November 10, 2026**, production `.NET` teams now choose between **`.NET 10` LTS** (3-year support) and **`.NET 11` STS** (released November 10, 2026 with `C# 15`).

### 2.1 Runtime Consolidation: CoreCLR Replaces Mono on Mobile

- **The Shift**: In `.NET 11` Preview 4 → Preview 6 → GA, Microsoft removed the separate Mono runtime path for `.NET MAUI` on **Android, iOS, Mac Catalyst, and tvOS**, unifying mobile onto **CoreCLR** ([.NET MAUI CoreCLR blog](https://devblogs.microsoft.com/dotnet/dotnet-maui-moves-to-coreclr-in-dotnet-11/), [Mono timeline blog](https://devblogs.microsoft.com/dotnet/coreclr-progress-and-mono-timeline-dotnet-maui/)).
- **Performance & Diagnostics**: Microsoft reported iOS/Mac Catalyst generally faster than Mono and Android within ~10% of Mono on startup and app size during preview validation, while unlocking tiered JIT, R2R, PGO, `dotnet-trace`, and `dotnet-counters` on mobile devices.
- **Dropped Legacy Targets**: CoreCLR mobile drops Android `x86` and Android API `23` and lower, and changes GC object lifetimes relative to Mono (triggering real-world migration bugs in frameworks like Uno Platform — [uno#982](https://github.com/unoplatform/uno/issues/982)).

### 2.2 NativeAOT, C-ABI Interop (`[UnmanagedCallersOnly]`) & CoreCLR-WASI

- **NativeAOT CLI & Testing**: `.NET 11` turns on a **NativeAOT `dotnet` CLI host** by default for fast commands (`--version`, `--info`, tool resolution) alongside a warm **MSBuild Server**, and pairs **MSTest source generation** with NativeAOT so tests run under the exact same trimmed AOT binary model as production ([VS Magazine](https://visualstudiomagazine.com/articles/2026/08/19/net-11-preview-7-turns-on-nativeaot-cli-and-msbuild-server-by-default.aspx)).
- **CoreCLR on WebAssembly / WASI**: While Blazor WebAssembly still ships on **Mono** in `.NET 11`, **CoreCLR-on-WebAssembly** (with RyuJIT, R2R codegen, CoreCLR-WASI host, and `cDAC` stack-walking) passed the full `.NET` libraries test suite end-to-end in `.NET 11` Preview 7.
- **NativeAOT C-ABI & Platform Failure Modes**:
  1. **Wasm `UnmanagedCallersOnly` > 8 Args (`dotnet/runtime#109338`)**: Closed July 20, 2026 for `.NET 11` only—projects stuck on `.NET 10` LTS must maintain native C shims for WebGL/WebGPU calls exceeding 8 arguments.
  2. **Android NativeAOT GC Bridge & R8 Regressions**: Uno Platform's live tracker documents `dotnet/android#10567` (NativeAOT GC bridge instability on Android) and `dotnet/android#11672` (R8 publish crash on `.NET 11` Android builds).
  3. **ILC Reverse-Delegate Marshalling (`IL1005`)**: `.NET 11` Preview 7's ILC compiler exhibited `IL1005` rejections when `[UnmanagedCallersOnly]` methods called `Marshal.GetFunctionPointerForDelegate` for `bool`-returning delegates inside assemblies using `DisableRuntimeMarshallingAttribute` ([VS Developer Community](https://developercommunity.visualstudio.com/dotnet?q=skill+location)).

---

## 3. Comparative Matrix: Emscripten `4.x`/`5.x` vs. `.NET 10`/`11` NativeAOT vs. Rust/Zig

| Dimension                        | Emscripten `4.0.10`–`5.0.6`                                | `.NET 10` LTS / `.NET 11` NativeAOT                                      | Rust (`wasm32` / `cargo-ndk`) + Zig                               |
| :------------------------------- | :--------------------------------------------------------- | :----------------------------------------------------------------------- | :---------------------------------------------------------------- |
| **Primary Target**               | C/C++ → Browser Wasm + JS glue                             | C#/F# → Native DLL/EXE, Mobile CoreCLR, Mono/CoreCLR Wasm                | Native + `wasm32-unknown-unknown` / `wasip2` + Android JNI        |
| **WebGPU Story**                 | **`--use-port=emdawnwebgpu`** (`webgpu.h` stable Sep 2025) | Indirect via JS interop or native C shim (`>8` arg fix in `.NET 11`)     | Direct **`wgpu`** (native + WebGPU) with zero JS-port lag         |
| **C-ABI / DLL Export**           | Native C/C++ symbols + Embind/cwrap                        | `[UnmanagedCallersOnly]` static/shared libs (watch `IL1005` / GC bridge) | `extern "C"` zero-GC `.so`/`.dll`/`.dylib` verified by `abi-cafe` |
| **Android Packaging**            | N/A (browser/Node)                                         | CoreCLR replaces Mono in `.NET 11`; NativeAOT GC bridge & R8 caveats     | `cargo-ndk` + NDK `r28`/`r29` (16 KB page alignment ready)        |
| **Wasm Binary / Runtime Weight** | Medium–heavy (JS glue + libc/POSIX + Closure required)     | Heavy (GC + BCL runtime; Mono Wasm in `.NET 11`)                         | Smallest (`wasm-opt`, `no_std`, zero GC, no JS POSIX layer)       |
| **Nix / Hermetic CI**            | Moderate (remote port downloads need Nix pinning)          | Moderate–heavy (NuGet + workload packs + ILC)                            | Strong (`crane`/`naersk`/`zig` hermetic toolchains)               |

---

## 4. Concrete Relevance to `developing-today/code` (`id`, Roc, Launchpad, Android)

1. **WebGPU & Wasm Strategy for `id` and ROC Arcade**:
   - Prefer **Rust `wgpu` (`wasm32-unknown-unknown`) + Binaryen `wasm-opt`** over Emscripten for first-party code. Reserve **Emscripten `4.0.10+` with `--use-port=emdawnwebgpu` + `--closure 1`** strictly for third-party C/C++ libraries (e.g., C++ emulators or legacy physics/audio engines) where porting to Rust/Zig is uneconomical.
   - Because `emdawnwebgpu` is a remote port that fetches archives at build time, **pin the exact `emdawnwebgpu_pkg` zip hash inside Nix** rather than allowing network fetches during `emcc` builds.
2. **C-ABI & Android Boundary Lessons from `.NET 10`/`11`**:
   - `.NET 11`'s `dotnet/runtime#109338` (`> 8` argument Wasm ABI bug) and `dotnet/android#10567` (managed-to-native GC bridge flakiness) reinforce our existing discipline in `developing-today/code`: keep **Roc ↔ Rust ↔ Kotlin/Android** FFI boundaries flat (small POD structs / opaque handles, `<= 6` parameters, explicit arena/release callbacks, zero cross-GC object graphs), and gate ABI drift with `abi-cafe` / `libabigail`.
   - Mirror `.NET 11`'s **MSTest + NativeAOT** lesson: always run integration and smoke tests against the **exact stripped/trimmed/AOT release artifact** (especially Android 16 KB `.so` + R8 full-mode APKs and `wasm-opt -Oz` bundles), not just debug JIT/unstripped builds.
3. **Distinguishing Verified Facts vs. Vendor Claims**:
   - _Verified facts_: Emscripten `4.0.10+` `--use-port=emdawnwebgpu` requirement, Dear ImGui `< 4.0.10` removal (`#9281`), `wasm2js` deprecation (`#27608`), `emsdk 5.0.6` `ftruncate` issue (`#26709`), `.NET 8`/`9` Nov 10, 2026 EOL, `.NET 11` Nov 10, 2026 release, CoreCLR replacing Mono on `.NET MAUI` mobile, NativeAOT CLI + MSBuild Server defaults, `dotnet/runtime#109338`, `dotnet/android#10567`, `dotnet/android#11672`.
   - _Vendor claims_: Microsoft's preview-stage comparison that CoreCLR mobile is "generally faster than Mono" on iOS and "within 10%" on Android startup/size (device- and app-dependent).

---

## 5. Cross-Linked Catalog & Primary Sources

### Related Catalog Entries

- [Binaryen `wasm-opt` 125–134a — Wasm 3.0 Stack Switching, Wide Arithmetic, FP16 SIMD & `wasm-split`](./binaryen-wasm-opt-version-125-to-134a-wasm-30-stack-switching-wide-arithmetic-fp16-simd-and-wasm-split-2026.md)
- [Cloudflare `workers-rs` 0.8–0.9 & `wasm-bindgen` — Panic Unwind/Abort, Emscripten & `workerd` ABI](./cloudflare-workers-rs-08-to-09-and-wasm-bindgen-2026-panic-unwind-abort-recovery-emscripten-and-workerd-abi-2026.md)
- [`abi-cafe` & `libabigail` (`abidiff`) — Cross-Compiler C-ABI Verification for Rust, Zig & Roc DLLs](./abi-cafe-and-libabigail-abidiff-cross-compiler-c-abi-verification-for-rust-zig-and-roc-dll-boundaries-2026.md)
- [Android NDK r28–r29 & `cargo-ndk` 4.12 — Feb 2027 16 KB Enforcement, Allocator/ZRAM & Rust `jniLibs`](./android-ndk-r28-to-r29-and-cargo-ndk-412-2025-2026-feb-2027-16kb-enforcement-allocator-zram-rules-and-rust-jnilibs-2026.md)
- [Compose Multiplatform 1.10–1.13 & Kotlin 2.2.20–2.5.0 — Stable Wasm, Nav3, Hot Reload & Android](./compose-multiplatform-110-to-113-and-kotlin-2220-to-250-stable-wasm-nav3-hot-reload-and-android-2026.md)
- [`cargo-zigbuild` 0.20–0.25 — Rust Cross-Compilation, glibc Pinning, Zig 0.15–0.16 & macOS Universal2](./cargo-zigbuild-020-to-025-rust-cross-compilation-glibc-pinning-zig-015-016-and-macos-universal2-2026.md)

### Primary References

- Emscripten `emdawnwebgpu` Remote Port (`4.0.10+`): https://github.com/emscripten-core/emscripten/blob/main/tools/ports/emdawnwebgpu.py
- Emscripten `webgpu.h` / Dawn Transition Issue (`#23432`): https://github.com/emscripten-core/emscripten/issues/23432
- Emscripten `wasm2js` (`-sWASM=2`) Deprecation & Removal (`#27608`, Aug 2026): https://github.com/emscripten-core/emscripten/issues/27608
- Emscripten `5.0.6` POSIX `ftruncate` Issue (`#26709`, Apr 2026): https://github.com/emscripten-core/emscripten/issues/26709
- Khronos SIGGRAPH Jul 2026 WebGL+WebGPU (`webgpu.h` stability): https://www.khronos.org/assets/uploads/developers/presentations/WebGL%2BWebGPU_-_SIGGRAPH_Jul26.pdf
- Microsoft `.NET` Blog — `.NET 11` Launch, `.NET 8`/`9` EOL & MSTest NativeAOT: https://devblogs.microsoft.com/dotnet/page/10/
- Microsoft `.NET` Blog — `.NET MAUI` Moves to CoreCLR (May & Jul 2026): https://devblogs.microsoft.com/dotnet/dotnet-maui-moves-to-coreclr-in-dotnet-11/ | https://devblogs.microsoft.com/dotnet/coreclr-progress-and-mono-timeline-dotnet-maui/
- `.NET 11` NativeAOT CLI, MSBuild Server & CoreCLR-WASI/Wasm Coverage (Aug 2026): https://visualstudiomagazine.com/articles/2026/08/19/net-11-preview-7-turns-on-nativeaot-cli-and-msbuild-server-by-default.aspx
- Uno Platform `.NET 10`/`11` Upstream Issue Tracker (`#982`): https://github.com/unoplatform/uno/issues/982
