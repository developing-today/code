# Frida (`17.0` – `17.32.3`, 2025–2026): Decoupled `frida-java-bridge`, `frida-strace`, Shared Stalker Disk Cache, `CFabric`, Rust `frida-barebone-agent` & `frida-gum` Crate for Android 16/17 JNI & Native ABI Debugging on `id`

- **Catalog Lane**: Research Library Lane 3 — Languages, Apps & Runtimes (`doc/living/research-catalog/languages-apps-runtimes/`)
- **Tracking Reference**: `Refs #20785`
- **Research Date**: `2026-12-30`
- **Scope**: **Frida `17.0`** (May 2025) through **`17.32.3`** (December 23, 2026); removal of built-in Java/ObjC bridges from GumJS and migration to bundled `frida-java-bridge 7.0.1` + `frida-compile` pattern libraries; November 2025 Android 16 ART update impact; **`frida-strace`** (`17.8.0`) & in-process `frida-helper.dex` execution; **`17.32.0`–`17.32.3`** shared cross-thread Stalker codegen with on-disk caching, `CModule` → `CFabric` migration, and x86_64 relocation fixes; **Rust-based `frida-barebone-agent`** (kernel/BTF & GDB-stub bare-metal instrumentation with `RustModule`); **`frida-rust` / `frida-gum` / `frida-build 0.17.2`** Rust bindings (`wxWindows` license); non-production ABI/JNI/security verification workflows vs. Tracy, Perfetto, and ARM MTE sanitizers for `id`, `fleet`, and `Roc`.

---

## 1. Executive Assessment

**Frida** (`frida-core`, `frida-gum`, `frida-gadget`, and `frida-barebone-agent`) is the primary cross-platform dynamic binary instrumentation (DBI) toolkit for hooking live native functions (`Interceptor`), tracing basic blocks (`Stalker`), inspecting syscalls (`frida-strace`), and auditing Android ART/JNI boundaries without rebuilding the target binary ([Frida Official Site](https://frida.re/)). Between May 2025 (`17.0`) and December 23, 2026 (`17.32.3`), Frida underwent its largest architectural overhaul in years ([Frida News](https://frida.re/news/), [Frida Releases](https://frida.re/news/releases/), [frida/frida GitHub Releases](https://github.com/frida/frida/releases)):

1. **Decoupled Language Bridges & Breaking `17.x` API (`frida-java-bridge 7.0.1`)**: Frida 17 removed built-in Java and ObjC bridges from GumJS and tightened module/memory APIs (e.g., `Module.getGlobalExportByName`, updated `Module` accessors), requiring TypeScript/JS agents to bundle `frida-java-bridge` explicitly via `frida-compile` ([HackTricks Frida 17 Guide](https://hacktricks.wiki/en/mobile-pentesting/android-app-pentesting/frida-tutorial/index.html), [Frida_Labs 17+ Migration](https://github.com/FlyPhantomFly/Frida_Labs)). This also intersected with the **November 2025 Android ART update (including Android 16)**, which broke older CLI-baked Java bridges ([Android Hooking Analysis](https://medium.com/@karollismarmokas/what-an-android-app-really-does-when-you-hook-it-59269745eb6a)).
2. **Shared Cross-Thread Stalker Code + On-Disk Cache & `CFabric` (`17.32.0`–`17.32.3`, Dec 2026)**: `17.32.0` (Dec 15, 2026) eliminated per-thread Stalker code duplication so all threads share one translated code cache that persists on disk across process launches; `17.32.1` fixed `Java.use()` regressions where `CModule` migrated to **`CFabric`**; and `17.32.3` (Dec 23, 2026) fixed an x86_64 code-relocation miscomputation in Stalker/Interceptor ([Frida News](https://frida.re/news/)).
3. **In-Process Android Helper & `frida-strace` (`17.8.0`, Mar 9, 2026)**: Added **`frida-strace`** (`frida-tools 14.6.1`) for Android and non-jailbroken iOS syscall tracing, and moved `frida-helper.dex` to load ART/Dalvik **in-process**, eliminating vendor-ROM crashes (e.g., Transsion `Looper.prepareMainLooper()`) ([Frida 17.8.0 Release](https://frida.re/news/2026/03/09/frida-17-8-0-released/)).
4. **Rust-Written `frida-barebone-agent` & Native Rust `frida-gum` Bindings**: Frida's kernel and bare-metal backend (`frida-barebone-agent`, shipping Linux ARM/ARM64/x86/x86_64, Windows, and XNU `arm64e` kext artifacts) is implemented in **Rust** around GumJS, supporting kernel **BTF type queries**, GDB remote stubs, and `RustModule` inline hooks ([Frida Official Site](https://frida.re/), [frida/frida Releases](https://github.com/frida/frida/releases)). Meanwhile, `frida-gum` / `frida-build 0.17.2` (May 2026, ~28.6k monthly downloads) expose `Interceptor` and `Stalker` directly in Rust (`no-std`-capable) without GumJS ([lib.rs/crates/frida-gum](https://lib.rs/crates/frida-gum), [lib.rs/crates/frida-build](https://lib.rs/crates/frida-build)).

**Bottom Line for `developing-today/code`**:

- **Use Frida `17.32.3+` strictly as a non-production dynamic verification, JNI/ABI debugging, and security-testing tool for `id` (Android & Linux)**: Use `frida-gadget` inside debuggable APKs (no root required) and `frida-strace` to verify TLS pinning, JNI symbol resolution, syscall footprints, and native `.so` boundary behavior on Android 16/17.
- **Do NOT use Frida as a production profiler or ship `libfrida-gadget.so` in release builds**: Keep production/CI performance telemetry on [Tracy 0.13.1 / Perfetto / Samply](./tracy-0131-and-rust-tracy-client-tracing-tracy-feature-flags-security-boundaries-vs-perfetto-and-samply-2026.md), static C ABI checks on [abi-cafe & libabigail](./abi-cafe-and-libabigail-abidiff-cross-compiler-c-abi-verification-for-rust-zig-and-roc-dll-boundaries-2026.md), and memory-safety enforcement on [ARM MTE / HWASan / GWP-ASan](./arm-mte-hwasan-gwp-asan-and-cross-language-ffi-sanitizers-2025-2026-rust-zig-and-android-16-17-for-id-fleet-and-roc-2026.md).

---

## 2. 2025–2026 Release Milestones (`17.0` → `17.32.3`)

| Release                   | Date            | Key Changes & Engineering Impact                                                                                                                                                                                                                                                                                                                                |
| ------------------------- | --------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`17.0.0`**              | May 2025        | Decoupled Java/ObjC bridges from GumJS; breaking JS API cleanup (`Module` / `Memory` APIs) requiring bundled `frida-java-bridge` via `frida-compile` ([Frida_Labs](https://github.com/FlyPhantomFly/Frida_Labs), [HackTricks](https://hacktricks.wiki/en/mobile-pentesting/android-app-pentesting/frida-tutorial/index.html)).                                  |
| **`17.8.0`**              | Mar 9, 2026     | Added **`frida-strace`** (`frida-tools 14.6.1`) for Android & non-jailbroken iOS; moved `frida-helper.dex` to run **in-process** in ART/Dalvik (fixing OEM ROM initialization crashes) ([Frida 17.8.0](https://frida.re/news/2026/03/09/frida-17-8-0-released/)).                                                                                               |
| **`17.16.0`**             | Jul 17, 2026    | Bumped Android `frida-java-bridge` to **`7.0.1`** ([Frida Releases](https://frida.re/news/releases/)).                                                                                                                                                                                                                                                          |
| **`17.22.0` – `17.23.0`** | Oct 3–7, 2026   | Patterns elevated to first-class citizens (`frida-compile` builds reusable npm pattern libraries + host preprocessor macros in `17.23.0`); glibc Gum thread-exit stack discard fix (`17.22.1`–`17.22.2`) ([Frida Oct 2026 Releases](https://frida.ivory.cafe/news/releases/)).                                                                                  |
| **`17.32.0` – `17.32.3`** | Dec 15–23, 2026 | **Shared cross-thread Stalker codegen + on-disk cache** (`17.32.0`); `CModule` → **`CFabric`** `Java.use()` fix (`17.32.1`); Windows exit hang & `unix:` address fixes (`17.32.2`); **x86_64 Stalker/Interceptor code-relocation bug fix** (`17.32.3`) ([Frida News](https://frida.re/news/), [frida/frida Releases](https://github.com/frida/frida/releases)). |

---

## 3. Architecture, Injection Modes & Rust Integration

### 3.1 Four Execution Modes

Frida exposes the same GumJS / `Interceptor` / `Stalker` scripting surface across four deployment modes ([Frida Official Site](https://frida.re/)):

1. **`frida-core` / `frida-server` (Injected)**: Attaches to running processes or spawns processes suspended before instruction 1 (requires root/`ptrace` on Android; `frida-portal` fronts multi-device test fleets).
2. **`frida-gadget` (No-Root Library)**: Bundles `libfrida-gadget.so`, `libfrida-gadget.config.so`, and `libfrida-gadget.script.so` under `lib/<abi>/` inside a debuggable APK or test harness—ideal for unrooted Android 16/17 CI devices.
3. **`frida-barebone-agent` (Rust Kernel Agent)**: Loads directly into Linux/Windows/XNU kernels, queries kernel BTF types, injects into user processes from kernel space, and cloaks agent threads/mappings from in-process RASP checks.
4. **GDB Remote Stub (Bare Metal)**: Runs scripts on the host against microcontrollers/bootloaders over a GDB stub, translating memory reads to stub reads and `Interceptor` hooks to breakpoints or `RustModule` inline patches.

### 3.2 GumJS (QuickJS vs. V8) & Native Rust (`frida-gum`)

- **QuickJS vs. V8**: GumJS defaults to QuickJS for low memory footprint and fast agent startup (complementing the embedded JS trade-offs documented in [Embedded JS Runtimes 2025–2026](./embedded-js-runtimes-2025-2026-quickjs-ng-rquickjs-rustsec-2026-0709-vs-boa-022-brimstone-and-hermes-v1-for-id-launchpad-and-android-2026.md)), with V8 available for heavy instrumentation scripts and `CFabric`/`CModule`/`RustModule` for zero-JS-overhead hot-path hooks.
- **`frida-rust` / `frida-gum` (`frida-build 0.17.2`, May 2026)**: Provides direct, `no-std`-capable Rust bindings (`wxWindows` license) to `libfrida-gum.a` (`Gum::obtain()`, `Stalker`, `Transformer`, `Interceptor`), bypassing GumJS entirely—useful for Rust fuzzing harnesses (e.g., coverage-guided binary fuzzing) and custom native ABI test runners ([lib.rs/crates/frida-gum](https://lib.rs/crates/frida-gum), [lib.rs/crates/frida-build](https://lib.rs/crates/frida-build)). Note that `frida-build` links against static Frida devkits matching the exact Frida minor version.

### 3.3 Failure Modes & Android 16/17 Caveats

- **ART Update Breakage**: Major Android ART runtime updates (such as the November 2025 Android 16 ART update) periodically shift internal ART offsets, breaking older `frida-java-bridge` versions until updated (`7.0.1`+ on Frida `17.16`+). Pin `frida-tools`, `frida-gadget`, and `frida-java-bridge` in lockstep.
- **Code Relocation & x86_64/ARM64 Edge Cases**: Inline trampolines (`Interceptor`) and dynamic binary translation (`Stalker`) relocate PC-relative instructions; as `17.32.3` demonstrated on x86_64, subtle relocation bugs can silently miscompute values. Never treat a Frida-instrumented run as a substitute for uninstrumented release testing.
- **Android 16 KB Pages & ARM MTE**: Any `libfrida-gadget.so` bundled into debuggable Android 16/17 test APKs must satisfy 16 KB ELF `LOAD` segment alignment per [Android NDK r28–r29 & cargo-ndk 4.12](./android-ndk-r28-to-r29-and-cargo-ndk-412-2025-2026-feb-2027-16kb-enforcement-allocator-zram-rules-and-rust-jnilibs-2026.md), and HWASan/ARM MTE tagged pointers require matching tag-aware pointer handling when hooking native allocators.

---

## 4. Comparison: Frida `17.32.3` vs. Perfetto/Tracy, ARM MTE/HWASan & `abi-cafe`

| Tool                                   | Primary Role                                                                         | Requires Recompile?                          | Overhead & Production Safety                                           | Best Use in `developing-today/code`                                                                                                                                                                             |
| -------------------------------------- | ------------------------------------------------------------------------------------ | -------------------------------------------- | ---------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Frida `17.32.3`**                    | Dynamic binary hooking, syscall tracing (`frida-strace`), ART/JNI runtime inspection | **No** (live attach or debug `frida-gadget`) | High (`Stalker` improved via `17.32` cache); **never ship in release** | Debuggable `id` Android JNI/TLS/syscall audits, third-party binary/SDK reverse-verification                                                                                                                     |
| **Tracy `0.13.1` / Perfetto / Samply** | Low-overhead frame/CPU/system profiling                                              | Yes (Tracy) / No (Perfetto/Samply)           | Low; designed for performance engineering                              | Frame budgets, Rust/Android CPU & startup profiling ([Tracy vs. Perfetto & Samply](./tracy-0131-and-rust-tracy-client-tracing-tracy-feature-flags-security-boundaries-vs-perfetto-and-samply-2026.md))          |
| **ARM MTE / HWASan / GWP-ASan**        | Hardware/software memory-safety & UAF detection                                      | Yes (HWASan) / OS-level (MTE/GWP-ASan)       | Low (MTE/GWP-ASan) to moderate (HWASan)                                | Catching FFI/JNI memory corruption on Android 16/17 ([ARM MTE & FFI Sanitizers](./arm-mte-hwasan-gwp-asan-and-cross-language-ffi-sanitizers-2025-2026-rust-zig-and-android-16-17-for-id-fleet-and-roc-2026.md)) |
| **`abi-cafe` / `libabigail`**          | Static cross-compiler C ABI layout & symbol diffing                                  | Compile-time harness                         | Zero runtime overhead                                                  | CI ABI gates for Rust/Zig/Roc DLL boundaries ([abi-cafe & libabigail](./abi-cafe-and-libabigail-abidiff-cross-compiler-c-abi-verification-for-rust-zig-and-roc-dll-boundaries-2026.md))                         |

---

## 5. Concrete Recommendations for `developing-today/code` (`id`, `fleet`, `Roc`)

1. **Non-Production `id` Android Verification Harness**: Add an optional debug-only Gradle flavor / script workflow that injects **`frida-gadget` `17.32.3+`** (with bundled `frida-java-bridge 7.0.1+` via `frida-compile`) or runs **`frida-strace`** against debuggable `id` APKs to verify JNI symbol loading, confirm zero unexpected plaintext network calls, and audit third-party Android SDK behavior—paired with a CI check ensuring `libfrida-gadget.so` can never enter release APKs.
2. **Rust-Native `frida-gum` for FFI Fault Injection**: When testing `id` or `Roc` host resilience against failing C/system calls (e.g., disk full, socket reset, JNI OOM), `frida-gum` (`frida-build 0.17.2`) lets Rust integration tests intercept libc/JNI symbols deterministically without maintaining a separate JS agent toolchain.
3. **Stalker Disk Cache for Repeated Test Runs**: When tracing native Rust/Zig libraries with `Stalker` in local Linux/Android security tests, require **`17.32.3+`** to benefit from shared cross-thread Stalker codegen and on-disk caching while avoiding the `17.32.0`–`17.32.2` `CFabric`/`Java.use()` and x86_64 relocation bugs.

---

## 6. Primary Sources

- [Frida Official Site (`frida-core`, `frida-gadget`, `frida-barebone-agent`, `RustModule`)](https://frida.re/)
- [Frida News (`17.32.0` Stalker Shared/Disk Cache, `17.32.1` `CFabric`, `17.32.3` x86_64 Relocation Fix, Dec 15–23, 2026)](https://frida.re/news/)
- [Frida Releases Archive (`17.16.0` `frida-java-bridge 7.0.1`, `17.9.10`)](https://frida.re/news/releases/)
- [Frida `17.8.0` Release Notes (`frida-strace`, In-Process ART/Dalvik `frida-helper.dex`, Mar 9, 2026)](https://frida.re/news/2026/03/09/frida-17-8-0-released/)
- [Frida `17.22.0`–`17.23.0` Release Notes (Pattern Libraries, glibc Stack Discard, Oct 2026)](https://frida.ivory.cafe/news/releases/)
- [frida/frida GitHub Releases (`17.32.3` `frida-barebone-agent` Multi-Platform Assets)](https://github.com/frida/frida/releases)
- [lib.rs: `frida-gum` Rust Bindings (`no-std`, `Interceptor`, `Stalker`)](https://lib.rs/crates/frida-gum)
- [lib.rs: `frida-build` `0.17.2` (May 2026, `wxWindows` License)](https://lib.rs/crates/frida-build)
- [HackTricks: Frida 17+ Android Gadget & Bundled Java Bridge Tutorial](https://hacktricks.wiki/en/mobile-pentesting/android-app-pentesting/frida-tutorial/index.html)
- [Frida_Labs: Frida 17+ JavaScript API Migration Reference](https://github.com/FlyPhantomFly/Frida_Labs)
- [What an Android App Really Does When You Hook It? (Nov 2025 Android 16 ART Update Impact, Aug 2026)](https://medium.com/@karollismarmokas/what-an-android-app-really-does-when-you-hook-it-59269745eb6a)
