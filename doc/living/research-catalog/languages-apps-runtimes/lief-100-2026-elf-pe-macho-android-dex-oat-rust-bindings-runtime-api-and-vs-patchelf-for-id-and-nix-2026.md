# LIEF 1.0.0 (2026): ELF/PE/Mach-O & Android DEX/OAT Binary Instrumentation, Direct `cxx` Rust Bindings, Cross-Platform Runtime API & `lief-patchelf` vs. NixOS `patchelf`

- **Slug**: `lief-100-2026-elf-pe-macho-android-dex-oat-rust-bindings-runtime-api-and-vs-patchelf-for-id-and-nix-2026`
- **Category**: `languages-apps-runtimes` (DLL/Dynamic Linking, Binary Formats, Android & Nix Tooling)
- **Lane**: `research-library-lane3` (`lane3-b136`)
- **Status**: `r2` (Deep Research Complete)
- **Last Researched**: `2026-12-28`
- **Next Refresh**: `2027-06-28`
- **Tracking**: `Refs #20785`
- **Related Articles**:
  - [`patchelf` 0.19 to 0.19.3 (Jun–Oct 2026): `ldcache`, `PT_LOAD`, `DT_VERDEF` & Nix ELF Linking](./patchelf-019-to-0193-jun-to-oct-2026-ldcache-note-pt-load-dt-verdef-and-nix-elf-linking-2026.md)
  - [`patchelf` 0.19.3 `ldcache` & Android 16 KB ELF Hygiene for Nix and `id`](./patchelf-0193-ldcache-and-android-16kb-elf-hygiene-for-nix-and-id-2026.md)
  - [`abi-cafe` & `libabigail` (`abidiff`): Cross-Compiler C-ABI Verification for Rust, Zig & Roc DLL Boundaries](./abi-cafe-and-libabigail-abidiff-cross-compiler-c-abi-verification-for-rust-zig-and-roc-dll-boundaries-2026.md)
  - [Android 16 KB Page Size Enforcement (2025–2027): NDK r28+, ELF `PT_LOAD`/`RELRO` Alignment & Rust/Zig `.so` Packaging](./android-16kb-page-size-enforcement-2025-2027-ndk-r28-elf-pt-load-relro-alignment-and-rust-zig-so-packaging-2026.md)
  - [Rust–C++ FFI (2025–2026): Google Crubit, `dtolnay/cxx` & `autocxx` Archival Continuation](./rust-cpp-ffi-2025-2026-google-crubit-dtolnay-cxx-and-autocxx-031-archival-continuation-vs-diplomat-uniffi-and-bindgen-for-id-fleet-and-roc-2026.md)
  - [`glibc` 2.43–2.44 & Dec 2026 Dynamic Linker Breakthroughs: `mfixup`, Chained Fixups & Direct Binding](./glibc-243-to-244-and-dec-2026-dynamic-linker-breakthroughs-mfixup-chained-fixups-direct-binding-and-ldso-libc-decoupling-for-id-fleet-and-nix-2026.md)

## 1. Executive Summary

Released **July 12–13, 2026** after ten years of continuous development (`1,000,000+` monthly installs, Apache-2.0 open-source core sponsored by Quansight and Holepunch), **LIEF `1.0.0`** (_Library to Instrument Executable Formats_) marks a major stability, security, and Rust-ergonomics milestone for cross-platform binary inspection and rewriting across **ELF, PE, Mach-O, COFF, and Android OAT/DEX/VDEX/ART** ([LIEF Homepage](https://lief.re/), [LIEF v1.0.0 Announcement](https://lief.re/blog/2026-07-13-lief-1-0-0/), [LIEF Changelog](https://lief.re/doc/latest/changelog.html)).

For `developing-today/code` (`id`, `roc-arcade`, `launchpad`, `fleet`, and Nix/Cloudflare CI), four changes in the `0.17` -> `1.0.0` arc stand out:

1. **Direct `cxx` Rust Bindings (Dropped `autocxx`)**: LIEF `1.0.0` removed its unmaintained `autocxx` wrapper and rebuilt its Rust bindings directly on `dtolnay/cxx` (MSRV `1.85.0`, crates relocated to `api/rust/crates/`), dramatically cutting Rust compile and iteration times and shipping pre-compiled SDK/Rust packages for **Android (`x86-64`, `ARM64`, `arm-v7a`)** and **Linux RISC-V (`riscv64gc` musl / `riscv64a23` glibc)** ([LIEF v1.0.0 Announcement](https://lief.re/blog/2026-07-13-lief-1-0-0/)).
2. **Segment-Based ELF Rewriter & `lief-patchelf`**: LIEF `1.0.0` overhauled its ELF rewriter to shrink rewritten binary footprint and allow **idempotent re-modification** of already-patched ELFs. Its Rust-built drop-in CLI [`lief-patchelf`](https://lief.re/doc/latest/tools/lief-patchelf/index.html) mirrors NixOS `patchelf` flags while operating on ELF **segments** rather than fragile section layouts, passing **55 of 58** upstream `patchelf 0.18.0` tests (2 skipped, 1 IA-64 failure) ([LIEF patchelf Blog](https://lief.re/blog/2025-07-13-patchelf/)).
3. **Cross-Platform Runtime API**: New `lief.runtime` API (`modules()`, `parse_from_memory()`, `memory_layout()`, `Memory.mmap_hint()`, in-process `assemble()` + `cache_flush()` + `make_rx()`, and `lief::runtime::disassemble`) bridges LIEF's static format parsers with live process memory across Linux, Android, macOS, and Windows (enabled in LIEF Extended or custom source builds) ([LIEF v1.0.0 Announcement](https://lief.re/blog/2026-07-13-lief-1-0-0/), [LIEF Changelog](https://lief.re/doc/latest/changelog.html)).
4. **DWARF/PDB -> C/C++ Struct Layout Recovery (`to_decl`) & Hardened Parsers**: LIEF Extended can now synthesize C/C++ declarations with explicit byte offsets and padding (`DeclOpt.show_field_offsets = True`) from DWARF and PDB debug info, while core parsers received Clang `[[clang::lifetimebound]]` annotations and a Calif security review tightening memory-allocation bounds on malformed inputs ([LIEF v1.0.0 Announcement](https://lief.re/blog/2026-07-13-lief-1-0-0/)).

## 2. Architecture & Evolution

### 2.1 Core vs. Extended Licensing & C++ Boundary (Verified)

| Layer             | License / Availability                                                     | C++ Baseline                                                                         | Capabilities                                                                                                                                                                                                                                                                                                                         |
| :---------------- | :------------------------------------------------------------------------- | :----------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **LIEF Core**     | Apache-2.0 (open source, [GitHub](https://github.com/lief-project/LIEF))   | C++11 compatible public API (requires C++17 compiler to build)                       | Parse, abstract, modify, and rebuild ELF, PE, Mach-O, COFF, and Android OAT/DEX/VDEX/ART; C++, Python (stable-ABI & free-threaded 3.14/3.15+), and Rust (`cxx`, MSRV `1.85.0`) bindings; `lief-patchelf` Rust CLI                                                                                                                    |
| **LIEF Extended** | Commercial / Extended build (Runtime API can also be compiled from source) | C++23 (`Ubuntu 24.04`, `Debian 13`, `macOS 15.0+`, `Windows 11+`, `Android API 30+`) | Cross-platform Runtime API (`parse_from_memory`, `memory_layout`, JIT `assemble`), DWARF editor & PDB support (`to_decl()`), Objective-C metadata, Dyld Shared Cache dylib extraction, multi-arch Disassembler (`AArch64`, `x86/x86-64`, `ARM`, `RISC-V`, `MIPS`, `PowerPC`, `eBPF`) & Assembler (`AArch64`, `x86/x86-64`, `RISC-V`) |

### 2.2 Executable Format Upgrades in `1.0.0` (Verified)

- **ELF Rewriter Overhaul**: Rewritten ELF binaries now carry a smaller memory footprint than pre-1.0 versions, and LIEF can **safely re-modify an ELF binary that LIEF already modified**—eliminating a major failure mode in multi-stage packaging pipelines (e.g., Nix fixup phases followed by Android or wheel auditing).
- **Mach-O Modernization**: Added recent Apple `dyld` load commands (`LC_LAZY_LOAD_DYLIB_INFO`, `LC_FUNCTION_VARIANTS`, `LC_FUNCTION_VARIANT_FIXUPS`), creating universal FAT Mach-O binaries from thin slices, extracting a single architecture from a FAT binary, and writing big-endian Mach-O files ([LIEF v1.0.0 Announcement](https://lief.re/blog/2026-07-13-lief-1-0-0/)).
- **Android Binary Formats**: LIEF core natively parses Android **DEX, VDEX, OAT, and ART** alongside Android ELF `.so` libraries, and `1.0.0` ships pre-compiled Rust/SDK artifacts for Android `x86-64`, `ARM64`, and `arm-v7a` (with Extended supporting Android API 30+ ARM64/x86-64 including Python wheels).
- **Parser Hardening & Lifetime Safety**: Following a Calif security audit (including frontier-model review), parsers enforce stricter allocation limits against malformed inputs; the C++ API is progressively annotated with `[[clang::lifetimebound]]` to catch dangling section/segment pointers at compile time.

### 2.3 Rust `cxx` Bindings & Free-Threaded Python Wheels (Verified)

- **Why dropping `autocxx` matters**: Pre-1.0 Rust bindings relied on `autocxx` (now unmaintained, see our sibling [Rust–C++ FFI study](./rust-cpp-ffi-2025-2026-google-crubit-dtolnay-cxx-and-autocxx-031-archival-continuation-vs-diplomat-uniffi-and-bindgen-for-id-fleet-and-roc-2026.md)). Rebuilding directly on `dtolnay/cxx` cuts build latency and avoids brittle libclang/bindgen expansion layers.
- **Free-Threaded Python (`3.14` / `3.15+`)**: Python wheels now target the CPython stable ABI (`abi3`) plus a dedicated free-threaded (no-GIL) build, backed by thread-safety fixes to static state inside the C++ core.

## 3. `lief-patchelf` vs. NixOS `patchelf`: Segment vs. Section Rewriting

| Dimension                            | NixOS `patchelf` (`0.18`–`0.19.3`)                                                     | `lief-patchelf` (LIEF Core + Rust `clap`)                                                                                                                                    |
| :----------------------------------- | :------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Implementation**                   | Standalone C++ CLI (~3,000 LOC); CLI-only                                              | Rust CLI (`tools/lief-patchelf`) over LIEF `cxx` bindings; same library usable programmatically in Rust/Python/C++                                                           |
| **ELF Mutation Model**               | **Section-layout driven** — can break on stripped ELFs or non-standard section headers | **Segment-driven (`PT_LOAD`)** — matches kernel/dynamic-loader mapping semantics ([LIEF patchelf Blog](https://lief.re/blog/2025-07-13-patchelf/))                           |
| **CLI & Packaging Parity**           | Canonical NixOS tool; `0.19.3` adds `ldcache`/note/`DT_VERDEF` fixes                   | Drop-in CLI flags (`--set-interpreter`, `--add-needed`, `--set-rpath`, `--page-size`, `--print-interpreter`, `--print-os-abi`) + `clap_mangen` man pages & shell completions |
| **Upstream Test Compatibility**      | 100% baseline (`patchelf` test suite)                                                  | **55 / 58** pass on `patchelf 0.18.0` suite (2 skipped, 1 failure on `no-rpath-ia64.sh`; minor error-message diffs)                                                          |
| **Cross-Platform Prebuilt Binaries** | Primarily Linux/Nix                                                                    | Prebuilt archives for Linux (`gnu`/`musl` x86-64, aarch64, i686), macOS (`x86_64`, `arm64`), and Windows (`x86_64`, `arm64`)                                                 |

## 4. Design Trade-Offs & Failure Modes

1. **Core vs. Extended Feature Split**: While ELF/PE/Mach-O/DEX parsing, modification, and `lief-patchelf` are Apache-2.0 open source, the **DWARF/PDB `to_decl()` generator**, **disassembler/assembler**, and **prebuilt Runtime API** live in **LIEF Extended** (though the Runtime API can be compiled from source). Teams must avoid accidentally coupling open-source CI gates to commercial Extended-only APIs unless licensed or built from source with explicit flags.
2. **C++ Core Link/Build Weight vs. Pure-Rust Parsers (`goblin` / `object`)**: Even after dropping `autocxx` for `cxx`, embedding LIEF in a Rust binary still links a C++17 static/shared core. For read-only symbol/section inspection in lightweight Rust CLIs, pure-Rust `object` or `goblin` remains far lighter; LIEF wins specifically when **format-aware binary mutation/rebuilding** or **cross-format ELF+PE+Mach-O+Android DEX/OAT** coverage is needed.
3. **NixOS `patchelf 0.19.x` Drift**: `lief-patchelf`'s published test matrix was benchmarked against `patchelf 0.18.0` (July 2025). Before replacing NixOS `patchelf 0.19.3` in Nix fixup hooks or Android 16 KB ELF alignment checks, teams must verify `--page-size 16384`, `PT_LOAD` `p_align`, and `DT_VERDEF` edge cases against `patchelf 0.19.3`'s newer regressions.
4. **Runtime API Security Boundary**: Capabilities like `lief.runtime.assemble()` + `make_rx()` (W^X flip for in-process JIT execution) will trigger strict SELinux (`execmem`), iOS/macOS Hardened Runtime (`com.apple.security.cs.allow-jit`), and Windows ACG policies—making them appropriate for controlled developer/instrumentation tools, never unguarded production runtimes.

## 5. Epistemic Status Breakdown

- **Verified Primary Facts**:
  - LIEF `1.0.0` released July 12–13, 2026 under Apache-2.0 core; Rust bindings migrated from `autocxx` to `cxx` (MSRV `1.85.0`, `api/rust/crates/`); Python wheels moved to stable ABI + free-threaded `3.14`/`3.15+`; pre-compiled Android (`x86-64`, `ARM64`, `arm-v7a`) and Linux RISC-V (`musl`/`glibc`) SDK/Rust packages added ([LIEF v1.0.0 Announcement](https://lief.re/blog/2026-07-13-lief-1-0-0/), [LIEF Changelog](https://lief.re/doc/latest/changelog.html)).
  - ELF rewriter shrunk rewritten binary footprint and enabled safe re-modification of previously modified ELFs; Mach-O added `LC_LAZY_LOAD_DYLIB_INFO`, `LC_FUNCTION_VARIANTS`, `LC_FUNCTION_VARIANT_FIXUPS`, and universal FAT creation/extraction ([LIEF v1.0.0 Announcement](https://lief.re/blog/2026-07-13-lief-1-0-0/)).
  - `lief-patchelf` is written in Rust (`clap`) on LIEF's segment-based ELF model and passed 55/58 tests on `patchelf 0.18.0` (2 skipped, 1 IA-64 failure) ([LIEF patchelf Blog](https://lief.re/blog/2025-07-13-patchelf/)).
- **Vendor / Author Claims**:
  - "1,000,000+ installs every month" and "dramatically reduces compilation and iteration time" from switching `autocxx` -> `cxx` (no wall-clock compile benchmark table published in the release post).
- **Open Questions / Speculation**:
  - Exact behavior of LIEF `1.0.0`'s reworked ELF rewriter on Android 16 KB `PT_LOAD` (`0x4000`) + `GNU_RELRO` alignment requirements across Rust/Zig `.so` artifacts compared to `patchelf 0.19.3`.
  - Release timeline and breaking changes planned for `LIEF 2.0.0` (currently listed as `2.0.0.dev0` nightly in the changelog).

## 6. Cross-Platform, Wasm & Android Implications

- **Android (`id` & `roc-arcade`)**: LIEF `1.0.0` is uniquely suited as a **single CI verification binary** for Android releases because one Rust crate (`lief`) can audit both native JNI/GDExtension ELF `.so` files (`PT_LOAD` 16 KB `p_align`, `DT_NEEDED` allowlists, `DT_RUNPATH` hygiene, `SONAME`) **and** inspect APK-embedded `DEX`/`VDEX`/`OAT` artifacts—without shelling out to `readelf`, `objdump`, and `dexdump` separately.
- **macOS Universal2 & Windows PE/ARM64**: LIEF `1.0.0`'s new FAT Mach-O creation/slicing API and PE Authenticode/import/export editing allow cross-OS release pipelines (including Linux CI runners) to inspect or assemble multi-arch desktop binaries without needing macOS `lipo` for every check.
- **Wasm Boundary**: LIEF targets native OS executable formats (ELF/PE/Mach-O/COFF/DEX/OAT), not WebAssembly modules—for `.wasm` inspection/mutation, pair LIEF with `wasm-tools` (`wasmparser`/`wasm-encoder`).

## 7. Concrete Relevance to `developing-today/code`

1. **Unified Native-ABI & Android 16 KB CI Gate (`id`, `roc-arcade`, `fleet`)**:
   - Build a small Rust CI verifier crate using Apache-2.0 `lief` (`1.0.0`, `cxx` bindings) to assert invariants across every release artifact: (a) Android `.so` `PT_LOAD` alignment `>= 16384` (ahead of Feb 2027 enforcement), (b) no unintended `DT_NEEDED` glibc/libstdc++ leaks in musl or Android builds, (c) Mach-O universal slice completeness, and (d) Windows PE exported symbol/DLL dependency allowlists.
2. **Evaluating `lief-patchelf` for Non-Standard / Zig / Roc ELFs in Nix**:
   - Zig's self-hosted ELF linker and Roc's compact static/dynamic binaries occasionally produce section layouts that trip section-oriented tools. Benchmarking `lief-patchelf` alongside `patchelf 0.19.3` gives our Nix/Cloudflare R2 packaging pipeline a segment-accurate fallback.
3. **Struct-Offset Verification (`to_decl`) for Rust/Zig/Roc C-ABI Headers**:
   - When debugging C-ABI mismatches across Rust, Zig, and Roc shared libraries, LIEF's `DWARF`/`PDB` `to_decl(show_field_offsets=True)` complements `abi-cafe` and `abidiff` by dumping exact byte offsets and compiler-inserted padding directly from compiled binaries.

## 8. Newly Encountered Related Technologies & Follow-Up Queue

1. **`dlopen2` (`0.9.0`, Rust 2024) vs. `libloading` & `stabby`** — Safe dynamic library loading, `dlerror()` thread-safety caveats on BSD/Linux, and struct-mapped symbol tables for Rust/Roc plugin hosts.
2. **`Bald` Linker (Dec 2026)** — New open-source linker claiming "world's fastest linker" (announced Dec 4, 2026) vs. `wild 0.11.0`, `mold 3.1.0`, and `rust-lld` on Rust workspaces and Linux kernel inode/folio contention (`wild#2670`).
3. **Android 16 KB `PT_LOAD` Alignment Benchmark: `lief-patchelf` (LIEF `1.0.0`) vs. NixOS `patchelf 0.19.3`** — Empirical verification of `p_align`, `GNU_RELRO`, and idempotent re-patching on Rust/Zig Android `.so` libraries.

## 9. Primary Citations & References

- [LIEF Homepage (Library to Instrument Executable Formats)](https://lief.re/) — Project overview, Apache-2.0 core vs. Extended architecture.
- [LIEF v1.0.0 Release Blog](https://lief.re/blog/2026-07-13-lief-1-0-0/) — Romain Thomas, July 13, 2026 (`cxx` Rust bindings, free-threaded Python wheels, Clang lifetime annotations, ELF rewriter overhaul, Mach-O load commands, Runtime API, DWARF/PDB `to_decl()`).
- [LIEF Changelog](https://lief.re/doc/latest/changelog.html) — Detailed `1.0.0` (July 12, 2026) and `2.0.0` dev entries (`MemoryLayout`, `mmap_hint`, `DeclOpt`).
- [LIEF patchelf Blog](https://lief.re/blog/2025-07-13-patchelf/) — Romain Thomas, July 13, 2025 (segment vs. section ELF rewriting, Rust `clap` CLI, `55/58` `patchelf 0.18.0` test suite results).
- [`lief-patchelf` Documentation](https://lief.re/doc/latest/tools/lief-patchelf/index.html) — Build, cross-compilation, man page, and shell completion instructions.
- [LIEF GitHub Repository](https://github.com/lief-project/LIEF) — Source code, Rust/Python/C++ examples, and format coverage.
