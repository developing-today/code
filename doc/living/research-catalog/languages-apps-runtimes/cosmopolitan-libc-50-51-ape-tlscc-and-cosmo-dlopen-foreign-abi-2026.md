# Cosmopolitan Libc (`v5.0.0` & `v5.1.0`, Dec 2026): Actually Portable Executables, `tlscc` ABI & `cosmo_dlopen` Foreign Dynamic Linking

- **Slug**: `cosmopolitan-libc-50-51-ape-tlscc-and-cosmo-dlopen-foreign-abi-2026`
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r2` (Deep Dive)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-03-23`
- **Related Items**: [`cosmopolitan-51-cosmo-dlopen-vs-zig-cc-hermetic-binaries-for-fleet.md`](./cosmopolitan-51-cosmo-dlopen-vs-zig-cc-hermetic-binaries-for-fleet.md), [`zig-016-0-2026-io-as-an-interface-io-uring-fibers-new-elf-linker-zig-pkg-llvm-21-and-dll-def-import-libs-2026.md`](./zig-016-0-2026-io-as-an-interface-io-uring-fibers-new-elf-linker-zig-pkg-llvm-21-and-dll-def-import-libs-2026.md)
- **Tracking**: `Refs #20785`

## Executive Summary

Cosmopolitan Libc (`jart/cosmopolitan`) compiles C and C++ into **Actually Portable Executables (APE)**—polyglot fat binaries that run natively on Linux, macOS, Windows, FreeBSD, OpenBSD, and NetBSD across x86-64 and ARM64 without a VM or interpreter ([Cosmopolitan Mirror 5.0.0](https://sourceforge.net/projects/cosmopolitan.mirror/files/5.0.0/), [APE Specification](https://github.com/jart/cosmopolitan/blob/master/ape/specification.md)). December 2026 marked a major architectural inflection point: **`v5.0.0` (December 10, 2026)** upgraded the `cosmocc` toolchain to **GCC 16.2 and LLVM 23**, replaced startup binary self-morphing for TLS with a compiler-rewritten `tlscc` function-call ABI, added restartable-sequence `cosmo_shard()` scalable `malloc()`, true `vfork()` and reliable SQLite-grade `fcntl()` file locking on Windows, and HACL* cryptography ([GitHub Releases](https://github.com/jart/cosmopolitan/releases), [SourceForge 5.0.0](https://sourceforge.net/projects/cosmopolitan.mirror/files/5.0.0/)). Three days later, **`v5.1.0` (December 13, 2026)** delivered a major **`cosmo_dlopen()`** upgrade enabling APE binaries to cooperate with the host OS's native C library rather than conflicting with it ([NewsBreak / v5.1.0](https://www.newsbreak.com/news/5073042494919-cosmopolitan-libc-5-1-0-upgrades-dlopen)).

## Architecture & ABI Mechanics

1. **APE Polyglot Format & Multi-Arch `apelink`**:
   - An APE file begins with a polyglot `MZ` magic sequence that executes validly as a POSIX shell script (assigning binary payload bytes inside a single-quoted string) and as a Windows PE/MS-DOS stub jumping to `_start()`, while embedding ZIP-accessible assets inside the executable itself ([APE Specification](https://github.com/jart/cosmopolitan/blob/master/ape/specification.md)).
   - `apelink` merges x86-64 and AARCH64 builds into a single fat binary, targeting System V AMD64 ABI and standard ARM64 ABI internally (`0x4200000` x86 image base in `v5.0.0`; `0x000800000000` on AARCH64) ([APE Specification](https://github.com/jart/cosmopolitan/blob/master/ape/specification.md), [GitHub Releases](https://github.com/jart/cosmopolitan/releases)).
2. **Thread-Local Storage (`tlscc`) Without Binary Morphing**:
   - Operating systems disagree on TLS segment registers (`%fs` vs. `%gs` on x86-64), and macOS ARM64 reserves `tpidr_el0` exclusively for `sched_getcpu()`.
   - In `v5.0.0`, `cosmocc` eliminated startup binary self-morphing for TLS by introducing a `tlscc` assembly-rewriting pass: GCC/Clang `%fs` instructions (`-mno-tls-direct-seg-refs`) are rewritten into fast libc helper calls (`__get_tls_rax`, etc.) referencing a 64-byte-aligned, 512-byte APE Thread Information Block (TIB) ([APE Specification](https://github.com/jart/cosmopolitan/blob/master/ape/specification.md), [GitHub Releases](https://github.com/jart/cosmopolitan/releases)).
3. **Host Dynamic Linking & Foreign ABI (`cosmo_dlopen` / `cosmo_dltramp`)**:
   - Because APE binaries run System V ABI internally and bundle their own libc, calling host shared libraries (`.so`, `.dylib`, `.dll`)—especially GPU/GUI drivers—has historically been the hardest boundary in Cosmopolitan ([dlopen.c](https://github.com/jart/cosmopolitan/blob/master/libc/dlopen/dlopen.c)).
   - `cosmo_dlopen()` + `cosmo_dltramp()` bridge foreign libraries and generate calling-convention trampolines on Windows (`ms_abi` ↔ System V ABI). On December 12, 2026, `CosmoQt` demonstrated a single-binary Qt GUI app on `v5.0.0` by statically linking X11 SDL for Unix while embedding a prebuilt Windows SDL DLL in the APE ZIP filesystem, extracting it at runtime, and wrapping function pointers with `ms_abi` trampolines ([CosmoQt — Planet KDE](https://planet.kde.org/arno-rehn-2026-12-12-cosmoqt-compile-a-gui-app-once-run-it-everywhere/)).
   - `v5.1.0` (December 13, 2026) substantially upgraded `cosmo_dlopen()` so APE processes cooperate cleanly with the host OS's native libc when loading foreign shared objects ([NewsBreak / v5.1.0](https://www.newsbreak.com/news/5073042494919-cosmopolitan-libc-5-1-0-upgrades-dlopen)).
4. **`v5.0.0` Systems & Allocator Upgrades**:
   - Thread-scalable `malloc()` via `cosmo_shard()` + Linux restartable sequences (`rseq`, targeting `tcmalloc`-class contention scaling) and zero-cost large `realloc()` via `cosmo_mremap()`.
   - Compile-time constant `O_*`, `E*`, and `SIG*` values (simplifying `switch` statements without macro workarounds), C11 threads, `open_memstream()`, radix-trie `kisdangerous()` for scalable `mmap()`, memory-safe syscall wrappers raising `EFAULT`, Windows `fcntl()` locks (fixing SQLite concurrency on Windows), and `-msysv` / `-mtinylinux` flags ([GitHub Releases](https://github.com/jart/cosmopolitan/releases)).

## Design Trade-Offs & Failure Modes

| Dimension             | Cosmopolitan APE (`v5.0`/`v5.1`)                                                                   | Per-Target Static Builds (`zig cc` / Rust musl)             | Trade-Off                                                                                                       |
| :-------------------- | :------------------------------------------------------------------------------------------------- | :---------------------------------------------------------- | :-------------------------------------------------------------------------------------------------------------- |
| Distribution          | 1 fat binary runs on 6 OSes × 2 arches                                                             | 6–12 target artifacts in CI/release matrix                  | Zero platform-picker friction for CLI/edge tools; larger single file                                            |
| Dynamic linking / GPU | `cosmo_dlopen()` + `cosmo_dltramp()` (`v5.1` improved host libc coop)                              | Native OS dynamic linker (`ld.so` / `dyld` / `LoadLibrary`) | Host GPU/Vulkan/Metal drivers remain significantly trickier from APE                                            |
| Linux execution       | May require `binfmt_misc` APE interpreter on some distros                                          | Native ELF executes everywhere directly                     | NixOS/container images need either `sh ./app.com` or `binfmt_misc`                                              |
| Windows quirks        | True `vfork()`, `fcntl()` locks, non-admin symlinks in `v5.0`; `mmap` granularity (`_SC_GRANSIZE`) | Native Win32/MSVC                                           | Self-modifying code is not preserved across Windows `fork()`, and Windows cannot punch holes in `mmap` mappings |

### Key Failure Modes

- **Windows `mmap` Alignment & Hole-Punching**: Callers must align `mmap()` addresses and offsets to `sysconf(_SC_GRANSIZE)` (64 KiB on Windows) and cannot assume Linux-style partial `munmap()` hole carving ([APE Specification](https://github.com/jart/cosmopolitan/blob/master/ape/specification.md)).
- **`binfmt_misc` & Security Policies**: Some Linux distributions (and hardened containers/WSL configs) reject executing APE polyglot headers directly without registering the APE `binfmt_misc` loader; macOS Gatekeeper / notarization also complicates unsigned polyglot binaries.
- **Rust / Zig Toolchain Integration**: `cosmocc` is a GCC 16.2 / LLVM 23 C/C++ toolchain; targeting APE directly from `rustc` or `zig` requires custom target specs or linking static libraries compiled via `cosmocc` rather than turnkey `cargo build`.

## Benchmarks, Verified Facts vs. Claims

- **Verified Facts**:
  - `Cosmopolitan v5.0.0` shipped December 10, 2026 (`cosmocc-5.0.0.zip` is `440.9 MB`), upgrading to GCC 16.2 + LLVM 23, `tlscc` TLS ABI, `cosmo_shard()`/`rseq` `malloc()`, Windows `fcntl()` locks & `vfork()`, and HACL* crypto ([SourceForge 5.0.0](https://sourceforge.net/projects/cosmopolitan.mirror/files/5.0.0/), [GitHub Releases](https://github.com/jart/cosmopolitan/releases)).
  - `Cosmopolitan v5.1.0` shipped December 13, 2026 with upgraded `cosmo_dlopen()` host-libc interoperability ([NewsBreak / v5.1.0](https://www.newsbreak.com/news/5073042494919-cosmopolitan-libc-5-1-0-upgrades-dlopen)).
  - `CosmoQt` (Dec 12, 2026) demonstrated software-rendered Qt running cross-OS via APE + embedded Windows SDL DLL with `ms_abi` wrappers, while noting hardware GPU acceleration remains harder due to host driver `dlopen()` ([CosmoQt — Planet KDE](https://planet.kde.org/arno-rehn-2026-12-12-cosmoqt-compile-a-gui-app-once-run-it-everywhere/)).
- **Project Claims (Verify Locally)**:
  - Release notes describe `rseq`-backed `malloc()` as "fast like `tcmalloc` on Linux" and large `realloc()` as "zero-cost" ([GitHub Releases](https://github.com/jart/cosmopolitan/releases)); validate against `mimalloc v3` / `jemalloc` on our own allocation profiles before choosing APE for high-throughput servers.

## Cross-Platform, Wasm & Android Implications

- **Android & Wasm**: APE targets desktop/server OSes (Linux, macOS, Windows, BSDs), **not** Android APK/16 KB ELF packaging or browser WebAssembly. For `id` mobile and web, standard Android NDK (`16 KB` `PT_LOAD` alignment) and `wasm32` targets remain mandatory.
- **Embedded Assets & Edge CLIs**: APE's built-in ZIP filesystem (`/zip/...`) plus SQLite-safe Windows `fcntl()` locks makes it compelling for self-contained C/C++ operator utilities, local rescue tools, and single-file distribution (e.g., `redbean`, `llamafile`).

## Relevance to `developing-today/code`

- **ABI & Dynamic-Linking Reference**: `cosmo_dlopen()` / `cosmo_dltramp()` (`ms_abi` ↔ System V trampolines) and `tlscc` provide concrete reference designs for cross-OS ABI boundaries when reasoning about Rust/Zig/Roc FFI and DLL loading.
- **Fleet / Operator Tooling**: Worth benchmarking against `zig cc` + Nix cross-builds for portable single-file operator/bootstrap binaries, while keeping Rust/Zig native ELF/Mach-O/PE targets for core `id`, `Fleet`, and `Roc` services.
- **Next Action**: See comparative starter [`cosmopolitan-51-cosmo-dlopen-vs-zig-cc-hermetic-binaries-for-fleet.md`](./cosmopolitan-51-cosmo-dlopen-vs-zig-cc-hermetic-binaries-for-fleet.md).

## Primary Sources

- [Releases · jart/cosmopolitan](https://github.com/jart/cosmopolitan/releases)
- [Cosmopolitan v5.0.0 Release Files & Notes — SourceForge](https://sourceforge.net/projects/cosmopolitan.mirror/files/5.0.0/)
- [Actually Portable Executable (APE) Specification](https://github.com/jart/cosmopolitan/blob/master/ape/specification.md)
- [Cosmopolitan `libc/dlopen/dlopen.c`](https://github.com/jart/cosmopolitan/blob/master/libc/dlopen/dlopen.c)
- [Cosmopolitan Libc 5.1.0 Upgrades `dlopen` (Dec 2026)](https://www.newsbreak.com/news/5073042494919-cosmopolitan-libc-5-1-0-upgrades-dlopen)
- [CosmoQt: Compile a GUI app once, run it everywhere (Dec 12, 2026)](https://planet.kde.org/arno-rehn-2026-12-12-cosmoqt-compile-a-gui-app-once-run-it-everywhere/)
