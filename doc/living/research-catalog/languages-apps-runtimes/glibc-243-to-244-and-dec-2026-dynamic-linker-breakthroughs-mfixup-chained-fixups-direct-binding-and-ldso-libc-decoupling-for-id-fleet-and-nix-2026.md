# `glibc` (`2.43`–`2.44`, 2026) and December 2026 Linux Dynamic Linker Breakthroughs: `mfixup` Page-In Linking, Chained Fixups, Direct Binding, and `__ldso_*` Loader-Libc Decoupling for `id`, `Fleet`, `Roc`, and Nix

- **Catalog Lane**: Lane 3 — Languages, Apps & Runtimes (`doc/living/research-catalog/languages-apps-runtimes/`)
- **Status**: Active Reference Deep-Dive (Verified December 26, 2026)
- **Tracking**: `Refs #20785`
- **Baseline Versions**: **`glibc 2.43`** (released Jan 23–24, 2026), **`glibc 2.44`** (released Jul 25, 2026; `2.45` scheduled ~Feb 1, 2027), plus companion December 2026 prototypes on **Linux 7.2 + `glibc 2.44` + `mold 3.0`**.

## Executive Summary

Dynamic linking on Linux sits directly on the critical path for cold-start latency, private dirty RSS, plugin isolation, and ABI portability across `id`, `Fleet`, `Roc` native/DLL hosts, and Nix-packaged toolchains. In 2026, two parallel tracks reshaped the Linux ELF loader landscape:

1. **Upstream `glibc 2.43`–`2.44` platform hardening & observability**: Shipped **`--enable-sframe`** (compact SFrame stack unwinding for `backtrace`, requiring binutils `>= 2.45`), opt-in **AArch64 Guarded Control Stack (`glibc.cpu.aarch64_gcs`, Linux `>= 6.13`)**, ISO C23 `memset_explicit` / `memalignment`, faster small-size `tcache`, dynamic linker **`--preload`**, and pre-built `ld.so.cache` installation via `ldconfig` ([GNU C Library Sourceware](https://sourceware.org/glibc/); [glibc NEWS](https://github.com/bminor/glibc/blob/master/NEWS); [man7.org Linux and glibc API changes](https://man7.org/tlpi/api_changes/)).
2. **December 2026 companion dynamic-linker papers by Rui Ueyama & Takahiro Shinagawa (University of Tokyo)**:
   - **_Faster Program Loading on Linux_ (`arXiv:2612.23814`, Dec 15, 2026)**: Demonstrates in ~3,400 lines across **Linux 7.2, `glibc 2.44`'s `ld.so`, and `mold 3.0`** that combining Solaris-style **direct binding**, **chained fixups** applied lazily per-page by a new unprivileged **`mfixup` syscall**, and a **3–4 thread parallel loader** cuts startup time **2.7x–11x** across 12 large binaries (FFmpeg `104 ms -> 20 ms`, Blender `317 ms -> 64 ms`) and cuts private dirty memory at exit by **26%–76%** while preserving ASLR, eager binding, and backward compatibility with unmodified `glibc` ([alphaXiv — arXiv:2612.23814](https://www.alphaxiv.org/abs/2612.23814); [Sparse Notes — Faster Program Loading on Linux, Dec 19, 2026](https://sparsenotes.com/posts/2026/12/papers/faster-program-loading-linux-ueyama/)).
   - **_Decoupling the Unix Dynamic Linker from the C Library_ (`arXiv:2612.23815v1`, Dec 16, 2026)**: Reorganizes **glibc, musl, and FreeBSD `libc`** behind an explicit **`__ldso_*`** loader-libc boundary without changing their public ABIs—eliminating private `_rtld_global_ro` and thread-list entanglement so dynamic linkers and C libraries can evolve independently ([arXiv:2612.23815v1](https://arxiv.org/html/2612.23815v1)).

## 1. Upstream `glibc 2.43` & `2.44` (2026): ABI, Unwinding & Security Hygiene

| Release                       | Release Date          | Key Dynamic Linker, ABI & Runtime Additions                                                                                                                                                                                                                                                                                                                                                                                               |
| ----------------------------- | --------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`glibc 2.43`**              | Jan 23–24, 2026       | `--enable-sframe` for SFrame stack traces in `backtrace` (binutils `>= 2.45`); dynamic linker `--preload` option; faster small-size `tcache`; ISO C23 `memset_explicit` and `memalignment`; AArch64 Guarded Control Stack (`glibc.cpu.aarch64_gcs`, opt-in, Linux `>= 6.13`, backward-compatible with non-GCS binaries) ([glibc NEWS](https://github.com/bminor/glibc/blob/master/NEWS); [man7.org](https://man7.org/tlpi/api_changes/)). |
| **`glibc 2.44`**              | Jul 25, 2026          | Pre-built `ld.so.cache` installation via `ldconfig`; LoongArch32 support; Power10 `memchr` re-added; current stable baseline for Linux distros and the Dec 2026 `mfixup` / `__ldso_*` prototypes ([Sourceware glibc](https://sourceware.org/glibc/); [kraj/glibc NEWS](https://github.com/kraj/glibc/blob/master/NEWS)).                                                                                                                  |
| **`glibc 2.45`** _(upcoming)_ | Expected ~Feb 1, 2027 | Active development branch on Sourceware ([glibc wiki](https://sourceware.org/glibc/wiki/HomePage)).                                                                                                                                                                                                                                                                                                                                       |

### Late-2026 `glibc 2.44` Security & Container Scanner Notes

- **`CVE-2026-19499` & OSV feed lag**: Wolfi/Chainguard patched `CVE-2026-19499` in `glibc-2.44-r4`, yet Grype/OSV feed lag left fail-closed container pipelines quarantining already-patched `2.44-r5`/`r6` builds until the advisory range was closed ([wolfi-dev/os #78744, Sep 20, 2026](https://github.com/wolfi-dev/os/issues/78744)).
- **`CVE-2026-115819` (wide `scanf` into narrow `char` array)**: Disclosed Nov 11, 2026 (published Nov 29, 2026), affecting all `glibc` architectures/ABIs prior to distro patch `2.44-r20` (narrow `scanf`, `%ls`/`%l[` into `wchar_t`, and `a`/`m` modifiers unaffected) ([Snyk — CVE-2026-115819](https://security.snyk.io/vuln/SNYK-CHAINGUARDLATEST-GLIBC244-23050865)).
- **Debugger tooling drift**: Major `glibc` allocator/metadata changes continue to break external heap inspectors—for example, `pwndbg`'s `heap` command broke on `glibc 2.44` shortly after release ([pwndbg/pwndbg #4076, Aug 13, 2026](https://github.com/pwndbg/pwndbg/issues/4076)).

## 2. _Faster Program Loading on Linux_ (`arXiv:2612.23814`, Dec 2026)

On a stock Fedora system with every ELF binary and `.so` already warm in the page cache, **FFmpeg takes 104 ms** and **Blender takes 317 ms** just to reach `main()`—330 million to ~1 billion CPU cycles burned before application logic executes ([Sparse Notes](https://sparsenotes.com/posts/2026/12/papers/faster-program-loading-linux-ueyama/)). Ueyama and Shinagawa isolate three root causes and eliminate them across **~3,400 LOC** spanning Linux 7.2, `glibc 2.44`'s loader, and `mold 3.0`:

| Bottleneck in Stock ELF Loading                                                  | Proposed Mechanism (`arXiv:2612.23814`)                                                            | Measured / Architectural Impact                                                                                                                                                        |
| -------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Linear symbol lookup** across every loaded DSO (`O(N * M)`)                    | **Direct binding / two-level namespace** (reusing Solaris's direct-binding ELF metadata unchanged) | Linker records which `.so` defines each imported symbol, eliminating linear scans.                                                                                                     |
| **Eager relocation CoW storm** faulting every writable data page before `main()` | **Chained fixups + unprivileged `mfixup` syscall**                                                 | `mold 3.0` encodes relocation chains inside the target words; `mfixup` hands chains to Linux 7.2, which patches each page lazily on first fault—keeping ASLR & eager semantics intact. |
| **Single-threaded DSO mapping** (~9 syscalls per `.so`) and resolution           | **Parallel loader** (3–4 worker threads in `ld.so`)                                                | Overlaps `mmap`/metadata parsing and remaining symbol resolution across cores.                                                                                                         |

### Verified Benchmarks & Compatibility Claims

- **Startup speedup**: **2.7x to 11x** faster across 12 large Linux programs; **FFmpeg drops from 104 ms to 20 ms** (~5.2x) and **Blender from 317 ms to 64 ms** (~5.0x) ([Sparse Notes](https://sparsenotes.com/posts/2026/12/papers/faster-program-loading-linux-ueyama/)).
- **Memory savings**: **Private dirty memory at process exit drops 26% to 76%**, because untouched relocated data pages are never CoW-faulted at startup.
- **Backward compatibility**: Binaries remain runnable on unmodified `glibc` loaders, and both ASLR and eager binding remain enabled. _(Status note: this is a Dec 2026 research prototype on Linux 7.2 / `glibc 2.44` / `mold 3.0`—not yet merged into mainline Linux or upstream `glibc 2.44`.)_

## 3. _Decoupling the Unix Dynamic Linker from the C Library_ (`arXiv:2612.23815v1`, Dec 2026)

Historically, `ld.so` and `libc.so` have been tightly intertwined: `glibc` shares private structs like `_rtld_global_ro` and thread lists across both binaries, while `musl` compiles the dynamic linker and C library into a single binary. In the companion paper ([arXiv:2612.23815v1](https://arxiv.org/html/2612.23815v1)), the authors define a narrow **`__ldso_*`** ABI contract and refactor **glibc, musl, and FreeBSD `libc`** to communicate exclusively through it, passing all three unmodified test suites:

- **Dynamic loading moved cleanly into `ld.so`**: `dlsym`, `dladdr`, `dlinfo`, and `dlopen`/`dlmopen` become thin wrappers in `libc.so` forwarding to `__ldso_dlsym`, `__ldso_dladdr`, `__ldso_dlinfo`, and `__ldso_dlmopen`.
- **Self-contained loader runtime**: `ld.so` carries its own internal memory allocator, locks, and thread list (updated via `__ldso_tls_init` / `__ldso_tls_fini`), removing the circular dependency where `dlopen` loading a static-TLS `.so` had to walk `libc`'s private thread list.
- **Standardized TLS reservation**: `ld.so` reserves a fixed **4 KiB** region for `libc` thread metadata (above the Thread Pointer on x86-64, below TP on ARM64; `glibc`'s thread metadata is ~2.3 KiB on x86-64), and runtime thread creation queries `__ldso_get_tls_size` for loader TLS size and alignment.
- **IFUNC CPU-feature decoupling**: Instead of `libc` IFUNC resolvers reading `ld.so`'s private `_rtld_global_ro`, `libc` detects CPU features itself when its first IFUNC resolver runs.

## 4. Cross-Platform, Nix, Wasm & Android Implications

- **Nix & `developing-today/code` toolchains**: In Nix store layouts where binaries link dozens of isolated `/nix/store/.../*.so` paths, linear symbol lookup and eager CoW relocations amplify CLI cold-start latency. `glibc 2.43`–`2.44`'s `--enable-sframe` pairs directly with `mold 3.0`'s SFrame v3 support for low-overhead continuous profiling without frame pointers, while `ldconfig`'s pre-built `ld.so.cache` support improves immutable container/appliance startup.
- **Rust / Zig / Roc DLL plugin boundaries**: For `id`, `Fleet`, and `Roc` native hosts using `dlopen`/`dlmopen` plugins, static TLS exhaustion and `libc`/`ld.so` coupling remain real failure modes. Static-musl or single-binary Rust builds (`cargo-zigbuild`, `musl` + `mimalloc`) completely bypass dynamic loader startup cost for small CLI/daemon binaries, while large multi-DSO hosts (GUI/GPU apps, Python/FFmpeg/OpenBLAS stacks) stand to gain the most if `mfixup` and direct binding land upstream.
- **Android & Wasm contrast**: Android Bionic already uses packed relocations (`RELR` / APS2) and linker namespaces, and WebAssembly uses static/component linking—meaning `mfixup` + direct binding brings Linux ELF startup closer to macOS `dyld` chained fixups rather than changing Android/Wasm ABIs.

## 5. Concrete Relevance & Recommendations for `developing-today/code`

1. **Enable SFrame (`--enable-sframe` + `mold 3.0`) on Linux profiling/CI builds**: Combine `glibc 2.43+` SFrame support with `mold 3.0` and `binutils >= 2.45` so `Fleet` and `id` crash/perf symbolization works cleanly without sacrificing frame-pointer registers.
2. **Track `glibc 2.44` patch floors (`>= 2.44-r20`) and OSV feed drift**: For container images running `glibc 2.44`, enforce `CVE-2026-19499` and `CVE-2026-115819` remediation while documenting feed-lag waiver procedures so fail-closed Trivy/Grype gates do not stall on stale OSV metadata.
3. **Prefer static linking for `Fleet`/`id` CLIs; reserve dynamic linking for plugin/GPU hosts**: Until `mfixup` / direct binding reaches mainline Linux and `glibc`, avoid gratuitous shared-library fan-out in short-lived Nix CLIs—measure `LD_DEBUG=statistics` startup cost whenever adding dynamic dependencies like OpenBLAS or FFmpeg.
4. **Watch upstream Linux & `glibc 2.45+` for `mfixup` / `__ldso_*` RFCs**: Track whether `mfixup` and `__ldso_*` are proposed on LKML and `libc-alpha` in 2027, as decoupled loaders could simplify mixed-`libc` or hermetic `Roc`/Zig plugin hosts on Linux.

## Related Catalog Entries

- [`mold 3.0.0` (Rust Rewrite), SFrame v3, Android APS2, ASPLOS '27, and `wild` Oct 2026 Comparison](./mold-300-rust-rewrite-sframe-v3-android-aps2-asplos27-and-wild-oct-2026-comparison-2026.md)
- [ELF `DT_VERDEF` Symbol Versioning and `dlmopen` Plugin Isolation (2026)](./elf-dt-verdef-symbol-versioning-and-dlmopen-plugin-isolation-2026.md)
- [`patchelf` (`0.19`–`0.19.3`, Jun–Oct 2026): `ld.so.cache`, `PT_NOTE`/`PT_LOAD`, `DT_VERDEF`, and Nix ELF Linking](./patchelf-019-to-0193-jun-to-oct-2026-ldcache-note-pt-load-dt-verdef-and-nix-elf-linking-2026.md)
- [Cosmopolitan Libc (`5.0`–`5.1`): APE, `tlscc`, and `cosmo_dlopen` Foreign ABI (2026)](./cosmopolitan-libc-50-51-ape-tlscc-and-cosmo-dlopen-foreign-abi-2026.md)
- [`cargo-zigbuild` (`0.20`–`0.25`): Rust Cross-Compilation, `glibc` Pinning, Zig `0.15`/`0.16`, and macOS `universal2` (2026)](./cargo-zigbuild-020-to-025-rust-cross-compilation-glibc-pinning-zig-015-016-and-macos-universal2-2026.md)
- [Rust `musl` Static Linking, `mimalloc` Allocator, and `cargo-auditable` Supply-Chain Builds (2026)](./rust-musl-static-linking-mimalloc-allocator-and-cargo-auditable-supply-chain-builds-2026.md)
