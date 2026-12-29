# `blazesym` (`0.2.4`–`0.2.8`), `getsentry/symbolic` (`13.9.0`), `rust-minidump`, and `LLVM GSYM` (2025–2026): Stripped Release Symbolization & Crash Dump Pipelines for `id`, `Launchpad`, `Super`, and `Fleet`

- **Category**: Languages, Apps & Runtimes (Lane 3)
- **Last Researched**: 2026-12-25
- **Next Refresh**: 2027-06-25
- **Tracking**: Refs #20785
- **Relevance**: High — `id` (Rust native binaries, Android NDK JNI `.so`, Wasm/web), `Launchpad` (Android native crash tombstones & Build-ID symbolication), `Super` / `Fleet` (Linux eBPF/perf continuous profiling & container/namespace symbolization), Cloudflare R2 / Nix binary-cache debuginfo archival

## 1. Executive Summary

Shipping stripped release binaries (`strip = "symbols"` or split DWARF) keeps download sizes, container layers, and Android APK/AAB payloads small, but turns production stack traces, `perf` / eBPF profiles, and crash dumps into opaque hex addresses unless an offline symbolization pipeline reconstructs function names, inline frames, and file/line mappings by ELF Build-ID or Mach-O/PDB UUID.

Across 2025–2026, three mature Rust ecosystems converged into clean, complementary roles rather than a single winner:

1. **[`libbpf/blazesym`](https://github.com/libbpf/blazesym)** ([`v0.2.4`–`v0.2.8`](https://github.com/libbpf/blazesym/releases), [`blazesym-c` `0.1.8`–`0.1.12`](https://docs.rs/crate/blazesym-c/latest), `BSD-3-Clause`, MSRV `1.88.0`): Meta's production symbolizer powering Strobelight (billions of symbolization requests/day) and Quest VR devices. Best-in-class for Linux & Android ELF/DWARF/GSYM/Breakpad/APK/kernel/BPF symbolization, container mount/PID namespace `perf` map resolution (`v0.2.7`), `zlib-rs` section decompression (`v0.2.5`), and explicit cache eviction (`Symbolizer::evict` in `v0.2.6`), with zero C++ build toolchain dependency.
2. **[`getsentry/symbolic`](https://docs.rs/crate/symbolic/latest)** (`v13.9.0`, Jul 2026, MSRV `1.83.0`): Sentry's multi-platform symbolication library (`symbolic-debuginfo`, `symbolic-symcache`, `symbolic-cfi`, `symbolic-demangle`, `symbolic-sourcemapcache`). Best-in-class when a single server-side pipeline must cover **Windows PE/PDB & Portable PDB, macOS/iOS Mach-O/dSYM, WebAssembly, JavaScript source maps, and Breakpad CFI unwinding** via pre-indexed platform-independent `SymCache` files — at the cost of requiring a C++14 compiler on `PATH` for `symbolic-demangle` (C++/Swift/ObjC) and C++11 for Breakpad minidump bindings.
3. **[`rust-minidump`](https://lib.rs/crates/minidump-processor)** (`minidump-writer v0.15.0` Dec 17, 2026; `minidump-processor v0.28.1` Dec 4, 2026) + **[`EmbarkStudios/crash-handling`](https://github.com/embarkstudios/crash-handling)** (`crash-handler v0.8.1`, `minidumper v0.11.0` Jul 20, 2026, `minidumper-child v0.7.0`, `sadness-generator v0.7.0` Jan 13, 2026): Pure-Rust out-of-process crash capture and minidump stackwalking (`minidump-stackwalk` + stable JSON schema) for desktop/server Linux, macOS, and Windows binaries — though **not** a drop-in replacement for Android's OS-managed `tombstoned` / `ApplicationExitInfo` on restricted `untrusted_app` SELinux domains.

For `developing-today/code`, the highest-leverage architecture is a **Build-ID-indexed release symbol pipeline** that builds Rust release binaries with `debug = "line-tables-only"` + `split-debuginfo` / `strip = "symbols"`, converts retained DWARF debug files into **`mmap`-friendly `.gsym` files via [`llvm-gsymutil`](https://llvm.org/docs/CommandGuide/llvm-gsymutil.html)** (for Linux/Android `blazesym` profiling & crash symbolication) and optionally `SymCache` (if Windows/macOS/JS source maps are unified under one backend), and archives them by Build-ID outside the shipped binary/APK.

## 2. Architecture & Format Trade-Offs

### 2.1 Debug & Symbolication Format Comparison

| Format / Tool                   | Primary Producer                                                                    | Inline Frames | File & Line |      `mmap` Direct Lookup       | Cross-Platform Scope                | Main Trade-Off                                                                                         |
| :------------------------------ | :---------------------------------------------------------------------------------- | :-----------: | :---------: | :-----------------------------: | :---------------------------------- | :----------------------------------------------------------------------------------------------------- |
| **ELF `.symtab` / `.dynsym`**   | Linker (`ld`/`lld`/`mold`)                                                          |      No       |     No      |               Yes               | Linux / Android ELF                 | Tiny, but no inline frames or source lines; stripped in release                                        |
| **DWARF (`.debug_*` / `.dwp`)** | `rustc` / `clang` / `zig`                                                           |      Yes      |     Yes     | Partial (expensive index build) | ELF, Mach-O, Wasm                   | Authoritative, but huge on disk and high RAM/CPU to parse cold                                         |
| **LLVM GSYM (`.gsym`)**         | [`llvm-gsymutil --convert`](https://llvm.org/docs/CommandGuide/llvm-gsymutil.html)  |      Yes      |     Yes     |   Yes (sorted address table)    | ELF & Mach-O (read by `blazesym`)   | Compact, `mmap`-able, supports ICF merged-function disambiguation; requires conversion step from DWARF |
| **Sentry `SymCache`**           | [`symbolic-symcache`](https://docs.rs/symbolic/latest/symbolic/symcache/index.html) |      Yes      |     Yes     |   Yes (zero-copy `ByteView`)    | ELF, Mach-O, PE/PDB, Breakpad, Wasm | Unified cross-OS lookup cache; Sentry-specific format, no Linux kernel/eBPF normalization              |
| **Breakpad `.sym`**             | `dump_syms` / `symbolic`                                                            |      Yes      |     Yes     |      No (ASCII text parse)      | Linux, macOS, Windows, Android      | Carries `STACK CFI` unwind rules for `minidump-processor`, but verbose ASCII                           |

### 2.2 Inside LLVM GSYM & 2025–2026 ICF Merged-Function Support

As documented in [LLVM Phabricator D53379](https://reviews.llvm.org/D53379) and the [`llvm-gsymutil` Command Guide](https://llvm.org/docs/CommandGuide/llvm-gsymutil.html), a standalone GSYM file lays out six sequential tables specifically designed to be `mmap`-ed into one or more symbolizer processes without upfront full-file deserialization:

1. **Header** (magic, version `1` or `2`, UUID/Build-ID, string table location)
2. **Address Table** (sorted relative address offsets for binary search)
3. **Address Data Offsets Table**
4. **File Table** (path split into directory + filename string offsets to deduplicate common directories)
5. **String Table**
6. **Address Data** (extensible `InfoType`-tagged records for function info, line tables, inline call trees, and callsite info)

Recent LLVM work ([2025 LLVM Developers' Meeting — Advances in Function Merging and Symbolication](https://llvm.org/devmtg/2025-04/slides/technical_talk/lee_function_merging.pdf) and [LLVM Discourse RFC on `--icf=safe_thunks` and GSYM merged functions](https://discourse.llvm.org/t/rfc-add-icf-safe-thunks-in-elf-like-macho/84584)) added `--merged-functions`, `--dwarf-callsites`, and `--merged-functions-filter=<regex>` to `llvm-gsymutil`. When Identical Code Folding (ICF) folds multiple identical Rust monomorphizations onto a single `.text` address, standard DWARF/GSYM lookups arbitrarily return one function; `--merged-functions` + `--dwarf-callsites` preserves all folded candidates so call-stack symbolizers can disambiguate the caller.

## 3. Deep Dive: `blazesym` (`v0.2.4`–`v0.2.8` & `blazesym-c` `0.1.12`)

### 3.1 Verified Capabilities & 2026 Release Trajectory

According to [`crates.io/crates/blazesym`](https://crates.io/crates/blazesym) ([version history](https://crates.io/crates/blazesym/versions)) and [GitHub `libbpf/blazesym` releases](https://github.com/libbpf/blazesym/releases):

- **Production scale (verified vendor claim)**: At the core of Meta's Strobelight continuous profiler handling billions of symbolization requests per day, plus crash dump backtrace symbolization across Quest VR devices.
- **Format matrix**: Supports ELF (symbol sizes), DWARF (sizes, source locations, inline frames), GSYM (sizes, source locations, inline frames), Breakpad (sizes, source locations, inline frames), Ksym, BPF programs (source locations), and Android APKs/ZIPs (`apk` feature flag per [Lib.rs feature flags](https://lib.rs/crates/blazesym/features)).
- **2026 release milestones**:
  - **`v0.2.4` / `capi-v0.1.8` (May 2026)**: Added relocatable ELF/DWARF support, kernel module DWARF symbolization, ELF & GSYM lookup speedups, `kallsyms` fallback when `/proc/kcore` is inaccessible, `blaze_symbolizer_opts::process_dispatch`, and MSRV bump to Rust `1.88.0` (maintaining an "N - 5" minor release policy).
  - **`v0.2.5` / `capi-v0.1.9` (Jun 2026)**: Replaced `miniz_oxide` with `zlib-rs` for faster ELF section decompression, accelerated `.gnu_debuglink` CRC verification, and added `_stext` KASLR offset inference fallback for kernel symbolization.
  - **`v0.2.6` / `capi-v0.1.10` (Jul 2026)**: Restricted sizeless `.dynsym` matches to exact address equality (preventing misleading nearest-symbol attribution in stripped shared libraries) and added `symbolize::Symbolizer::evict` for bounding long-lived daemon RSS.
  - **`v0.2.7` / `capi-v0.1.11` (Oct 28, 2026)**: Fixed discovery of zstd-compressed kernel modules (`.zst` vs `.zstd`) and fixed `perf` map lookup for processes running under different root directories, mount namespaces, or PID namespaces — directly relevant to Kubernetes/Talos Linux profiling in `Fleet` and `Super`.
  - **`v0.2.8` / `capi-v0.1.12` (late 2026)**: Improved `_stext` KASLR offset inference for `vmlinux` with debug info, fixed symbolization failing for addresses inside compilation units with unparsable DWARF line number programs, and fixed a potential panic when DWARF line info references an invalid file index.

### 3.2 Failure Modes & Platform Boundaries

- **OS asymmetry**: Linux is the primary target (live process symbolization, kernel symbolization, standalone address normalization across `/proc/<pid>/maps` and namespaces). On macOS and Windows, `blazesym` supports **file-based symbolization only** (Breakpad, ELF, GSYM); live process/kernel symbolization and standalone address normalization are not supported.
- **Cache memory growth in long-running profilers**: Without calling `Symbolizer::evict` (`v0.2.6+`) or bounding cached DWARF/ELF handles, continuous profilers indexing churned container binaries can accumulate unbounded mmap/parse caches. Converting hot binaries to GSYM and periodically evicting stale handles avoids RSS creep.
- **Unstripped `.dynsym` false positives**: Prior to `v0.2.6`, sizeless `.dynsym` entries could swallow arbitrary nearby offsets in stripped `.so` files; pinning `>= 0.2.8` eliminates that hazard along with the malformed DWARF file-index panic.

## 4. Deep Dive: `getsentry/symbolic` (`v13.9.0`)

Per [Docs.rs `symbolic 13.9.0`](https://docs.rs/crate/symbolic/latest), [Docs.rs `symbolic-debuginfo`](https://docs.rs/symbolic-debuginfo), and [`crates.io/crates/symbolic-common`](https://crates.io/crates/symbolic-common) (Jul 2026, MSRV `1.83.0`):

- **Modular workspace**: Split into `symbolic-common` (`ByteView`, `SelfCell`, `InstructionInfo`), `symbolic-debuginfo` (`Object`/`Archive` across ELF, Mach-O, PE, PDB, Portable PDB, Breakpad, DWARF, Wasm, JS, SourceBundle), `symbolic-symcache`, `symbolic-cfi`, `symbolic-demangle`, `symbolic-sourcemapcache`, `symbolic-il2cpp`, and `symbolic-unreal`.
- **Why `symbolic-debuginfo` exists alongside `object`**: Unlike the general-purpose `object` crate, `symbolic-debuginfo` optimizes specifically for debug metadata extraction, includes first-class PDB and Breakpad parsers alongside ELF/Mach-O/Wasm, and provides a lifetime-free `Archive` abstraction for fat/universal binaries.
- **Build-system caveat**: Enabling `demangle` requires a **C++14 compiler on `PATH`** (for C++/Swift/ObjC demangling), and enabling `minidump` requires a **C++11 compiler on `PATH`** (for Breakpad C++ bindings). In pure-Rust or Nix cross-compilation environments where only Rust/C demangling is needed, keeping `symbolic` server-side (or using `blazesym` + `rustc-demangle` on Linux) avoids C++ cross-toolchain friction.

## 5. Deep Dive: `rust-minidump` & `EmbarkStudios/crash-handling`

### 5.1 Out-of-Process Crash Capture Architecture

Capturing a crash dump reliably from a process whose heap, allocator locks, or stack may already be corrupted cannot safely run arbitrary Rust code in-process. [`EmbarkStudios/crash-handling`](https://github.com/embarkstudios/crash-handling) and [`rust-minidump`](https://lib.rs/crates/minidump-processor) split the lifecycle across two processes:

1. **In-process signal/exception trap (`crash-handler v0.8.1` + `crash-context`)**: Registers minimal OS crash hooks (POSIX signals on Linux/macOS, SEH/VEH on Windows) and notifies an out-of-process monitor over IPC ([`minidumper v0.11.0`](https://crates.io/crates/minidumper), Jul 20, 2026, MIT/Apache-2.0; [`minidumper-child v0.7.0`](https://docs.rs/minidumper-child/latest/src/minidumper_child/lib.rs.html)).
2. **Out-of-process dump writer ([`minidump-writer v0.15.0`](https://lib.rs/crates/minidump-writer), Dec 17, 2026, Rust 2024 edition)**: Attaches to the frozen crashing process, reads thread contexts, memory regions, and module Build-IDs, and writes a standard `.dmp` minidump file.
3. **Offline stackwalker ([`minidump-processor v0.28.1`](https://lib.rs/crates/minidump-processor), Dec 4, 2026, MIT, `30K SLoC`)**: Unwinds stacks using Breakpad `.sym` CFI rules or frame pointers, symbolizes frames, and emits a stable JSON schema (also exposed via the `minidump-stackwalk` CLI).
4. **Fault-injection testing ([`sadness-generator v0.7.0`](https://lib.rs/crates/sadness-generator), Jan 13, 2026, Rust 2024)**: Deterministically triggers `SIGSEGV`, `SIGABRT`, `SIGILL`, stack overflow, and pure-virtual/exception crashes in CI to verify the crash pipeline end-to-end.

### 5.2 Linux, Container & Android Failure Modes

- **Yama LSM `ptrace_scope`**: On hardened Linux hosts (`kernel.yama.ptrace_scope = 1`), the out-of-process `minidumper` server cannot `ptrace` the crashing client unless the client explicitly calls `handler.set_ptracer(Some(server.id()))` (`PR_SET_PTRACER`), as shown in [`minidumper/examples/diskwrite.rs`](https://github.com/EmbarkStudios/crash-handling/blob/main/minidumper/examples/diskwrite.rs). Under `ptrace_scope = 2` or `seccomp` profiles that block `ptrace` (common in hardened Kubernetes/Talos pods), out-of-process `minidumper` fails silently unless `CAP_SYS_PTRACE` is scoped or crashes are captured via systemd-coredump / kernel core patterns instead.
- **Android SELinux & `tombstoned`**: Android `untrusted_app` domains restrict arbitrary `ptrace` and background helper processes. Moreover, Android already generates native tombstones via `tombstoned` and exposes them via `ActivityManager.getHistoricalProcessExitReasons()` (`ApplicationExitInfo.REASON_CRASH_NATIVE`), which can be symbolized offline using `ndk-stack` or `blazesym` (`apk` / Build-ID ELF/GSYM lookup) without shipping a custom `minidumper` daemon inside the APK.

## 6. Cargo Release Profiles & Build-ID Pipeline for `developing-today/code`

Per [The Cargo Book — Profiles](https://doc.rust-lang.org/cargo/reference/profiles.html), release builds do not have to choose between unstripped bloat and blind stack traces:

- **`debug = "line-tables-only"` (or `debug = 1`)**: Emits file/line and inline-frame tables without full local-variable DWARF DIEs, cutting debuginfo size and link time significantly while preserving everything `blazesym` and `llvm-gsymutil` need for stack symbolization.
- **`split-debuginfo = "packed"` (macOS `.dSYM`, Windows `.pdb`, Linux `.dwp` where supported) or post-build `llvm-objcopy --only-keep-debug` + `strip = "symbols"`**: Produces a tiny stripped runtime artifact whose `.note.gnu.build-id` matches the archived debuginfo 1-to-1.
- **Build-ID → GSYM archival**: Running `llvm-gsymutil --convert=<unstripped-or-debug.elf> --verify -o <build-id>.gsym` in release CI produces a compact, `mmap`-able symbol artifact that can live in Cloudflare R2 (or a Nix `separateDebugInfo` output) and be consumed directly by `blazesym` (`0.2.8+`) for both `Fleet`/`Super` eBPF profiles and `Launchpad`/`id` Android native crash tombstones.

## 7. Concrete Recommendations for `developing-today/code`

1. **`Super` & `Fleet` (Linux / Talos / eBPF profiling)**: Standardize on **`blazesym >= 0.2.8`** with `zlib-rs` (default in `0.2.5+`), GSYM symbol lookup, container mount/PID namespace `perf` map resolution (`0.2.7+`), and bounded cache eviction (`Symbolizer::evict` in `0.2.6+`).
2. **`id` & `Launchpad` (Android native `.so` & desktop binaries)**:
   - On **Android**, rely on OS `tombstoned` / `ApplicationExitInfo` (`REASON_CRASH_NATIVE`) rather than an in-APK `minidumper` `ptrace` sidecar; archive Build-ID-indexed `.so` debuginfo (and `.gsym` conversions) per release build so `blazesym` or `ndk-stack` can symbolize field tombstones offline.
   - On **Linux/macOS/Windows desktop `id` binaries**, evaluate `crash-handler` + `minidumper` (`v0.11.0`) + `minidump-writer` (`v0.15.0`) + `sadness-generator` (`v0.7.0`) CI smoke tests, paired with `minidump-processor` (`v0.28.1`) or `getsentry/symbolic` (`v13.9.0`) if unified Windows PDB + macOS dSYM + Wasm/JS sourcemap symbolication is needed.
3. **CI / Nix release hygiene**: Keep runtime artifacts stripped (`strip = "symbols"`), retain Build-ID-keyed `debug = "line-tables-only"` debuginfo converted to `.gsym`, and verify `--merged-functions` compatibility whenever LLD/Mold ICF is enabled.

## 8. Related Research Catalog Articles

- [Samply and Bytehound Rust CPU & Memory Profiling vs. `perf` (2026)](./samply-and-bytehound-rust-cpu-memory-profiling-vs-perf-2026.md)
- [Perfetto v59 Agent Mode, Callstack Flamecharts, Reboot Traces & OTel Profiling (2026)](./perfetto-v59-agent-mode-callstack-flamecharts-reboot-traces-and-otel-profiling-2026.md)
- [Tracy 0.13.1 & `tracy-client` Security Boundaries vs. Perfetto and Samply (2026)](./tracy-0131-and-rust-tracy-client-tracing-tracy-feature-flags-security-boundaries-vs-perfetto-and-samply-2026.md)
- [Android NDK r29 to r31-beta1, API 37, `ndk-stack`, and LLDB APK Fixes (2026)](./android-ndk-r29-to-r31-beta1-api37-clang-r574158c-ndk-stack-and-lldb-apk-fixes-2026.md)
- [Android NDK r30, API 37 & Build-ID Symbolication for `id` (Starter)](./android-ndk-r30-api37-and-build-id-symbolication-for-id-starter.md)
- [Mold 3.0.0 Rust Rewrite, SFrame v3, Android APS2 & Wild Comparison (2026)](./mold-300-rust-rewrite-sframe-v3-android-aps2-asplos27-and-wild-oct-2026-comparison-2026.md)
- [LLVM BOLT Stripped ELF PLO, Parallel DWARF & ARM64 BTI (2026)](./llvm-bolt-stripped-elf-plo-bray-tracing-parallel-dwarf-and-arm64-bti-2026.md)

## 9. Primary Sources

- [GitHub — `libbpf/blazesym`](https://github.com/libbpf/blazesym) & [`libbpf/blazesym` Releases (`v0.2.4`–`v0.2.8`, `capi-v0.1.8`–`v0.1.12`)](https://github.com/libbpf/blazesym/releases)
- [Crates.io — `blazesym`](https://crates.io/crates/blazesym) ([version history](https://crates.io/crates/blazesym/versions)) & [Docs.rs — `blazesym-c`](https://docs.rs/crate/blazesym-c/latest)
- [LLVM Command Guide — `llvm-gsymutil`](https://llvm.org/docs/CommandGuide/llvm-gsymutil.html) & [LLVM Phabricator D53379 (GSYM Format)](https://reviews.llvm.org/D53379)
- [2025 LLVM Developers' Meeting — Advances in Function Merging and Symbolication](https://llvm.org/devmtg/2025-04/slides/technical_talk/lee_function_merging.pdf) & [LLVM Discourse RFC — `--icf=safe_thunks` and GSYM Merged Functions](https://discourse.llvm.org/t/rfc-add-icf-safe-thunks-in-elf-like-macho/84584)
- [Docs.rs — `symbolic 13.9.0`](https://docs.rs/crate/symbolic/latest), [`symbolic-debuginfo`](https://docs.rs/symbolic-debuginfo), [`symbolic::symcache`](https://docs.rs/symbolic/latest/symbolic/symcache/index.html), & [Crates.io — `symbolic-common`](https://crates.io/crates/symbolic-common)
- [Lib.rs — `minidump-writer v0.15.0`](https://lib.rs/crates/minidump-writer) & [`minidump-processor v0.28.1`](https://lib.rs/crates/minidump-processor)
- [GitHub — `EmbarkStudios/crash-handling`](https://github.com/embarkstudios/crash-handling), [Crates.io — `minidumper v0.11.0`](https://crates.io/crates/minidumper), [Lib.rs — `sadness-generator v0.7.0`](https://lib.rs/crates/sadness-generator), & [`minidumper/examples/diskwrite.rs`](https://github.com/EmbarkStudios/crash-handling/blob/main/minidumper/examples/diskwrite.rs)
- [The Cargo Book — Profiles (`debug`, `split-debuginfo`, `strip`)](https://doc.rust-lang.org/cargo/reference/profiles.html)
