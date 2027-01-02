# Linux `LD_AUDIT` (`rtld-audit`) Dynamic Linker Auditing, Namespace Isolation & Cross-Libc Reality (2025–2026)

- **Lane:** Research Library Lane 3 — Languages, Apps & Runtimes (`Refs #20785`)
- **Last Researched:** 2027-01-02 (`BASE_SHA`: `e1cb76351eaa053839b736f4155212ef666e8935`)
- **Next Refresh:** 2027-04-02
- **Primary Targets:** DLL/dynamic linking & ABI boundaries for `id`, `fleet`, `roc` hosts, OpenBLAS/LAPACK symbol auditing, Nix Linux CI

## 1. Architecture & Callback Lifecycle

Originating in Solaris `ld.so.1` and supported in glibc since `2.4` (with formal glibc manual documentation undergoing review in September 2026), **`rtld-audit`** (`LD_AUDIT` environment variable, plus ELF `DT_AUDIT` and advisory `DT_DEPAUDIT` dynamic tags) exposes a first-class dynamic-linker hook API for observing and redirecting shared-object resolution without injecting symbols into the application's own namespace:

- **`dlmopen` Namespace Isolation:** Each auditing shared object is loaded into its own isolated `dlmopen` linkage namespace. Symbols exported by the auditor are invisible to the target binary and other auditors, allowing an auditor written in C/C++/Rust to bring its own private `libc`, `libstdc++`, or allocator without colliding with the target process.
- **Core Callback Sequence:**
  1. `la_version(unsigned int version)` — Mandatory handshake (`LAV_CURRENT`); returning `0` or an unsupported version disables the auditor.
  2. `la_objsearch(name, cookie, flag)` — Fires before every shared-object lookup (`LA_SER_ORIG`, `LA_SER_LIBPATH`, `LA_SER_RUNPATH`, `LA_SER_CONFIG`, `LA_SER_DEFAULT`). Returning a modified path redirects loading; returning `NULL` skips that candidate.
  3. `la_activity(cookie, flag)` — Signals link-map mutations (`LA_ACT_ADD`, `LA_ACT_DELETE`, `LA_ACT_CONSISTENT`).
  4. `la_objopen(map, lmid, cookie)` — Fires when each DSO is mapped. Returns a bitmask of `LA_FLG_BINDTO` and/or `LA_FLG_BINDFROM` (or `0` to skip symbol auditing for that object) and lets the auditor attach a private per-object `cookie`. _(Note: per the Sep 2026 glibc manual review, auditors observe newly allocated numeric `Lmid_t` IDs rather than the `LM_ID_NEWLM` request sentinel despite man-page wording.)_
  5. `la_preinit(cookie)` — Fires once initial startup objects are loaded, before `main()`.
  6. `la_symbind64` / `la_symbind32` — Intercepts symbol bindings and may substitute an alternate target address.
  7. `la_pltenter` / `la_pltexit` (arch-specific, e.g., `la_x86_64_gnu_pltenter`, `la_aarch64_gnu_pltenter`) — Intercepts PLT call entry and return with architecture-specific register snapshots.
  8. `la_objclose(cookie)` — Fires on `dlclose` / unload.

## 2. `LD_AUDIT` vs. `LD_PRELOAD`, GOT Rewriting & Dynamic Instrumentation

| Mechanism                                                      | Namespace Isolation                                                          | Preserves App `RUNPATH`?                                                      | Per-Call Runtime Overhead                                                                                                   | Linux / Mobile Portability                                                            |
| -------------------------------------------------------------- | ---------------------------------------------------------------------------- | ----------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------- |
| **`LD_AUDIT` (`rtld-audit`)**                                  | **Yes** (`dlmopen` private namespace per auditor)                            | **Yes** (only monitoring strategy that preserves `RUNPATH` semantics cleanly) | Low for object/symbol binding (`la_objopen`/`la_symbind`); **high** if `la_pltenter`/`la_pltexit` enabled on every PLT call | **glibc-only** (absent in musl, Android Bionic, and planned LLVM libc dynamic loader) |
| **`LD_PRELOAD`**                                               | **No** (shares target global symbol scope; allocator/libc collisions common) | Wrapping `dlopen` breaks caller-relative `RUNPATH` resolution                 | Zero unless a symbol is interjected                                                                                         | Wide on Linux (glibc, musl, Android Bionic, LLVM libc RFC)                            |
| **`LD_AUDIT` + GOT Rewriting (e.g., HPCToolkit)**              | **Yes** for loader hooks                                                     | **Yes**                                                                       | Avoids per-call PLT trampoline overhead by rewriting GOT entries directly (tricky; requires opt-out flag)                   | glibc-only                                                                            |
| **`uftrace` (`plthook` / `mcount`) & eBPF (`aya`/`bpftrace`)** | External/kernel or instrumented trampoline                                   | **Yes**                                                                       | Low to moderate (kernel uprobes or patchable entry)                                                                         | Linux kernel / ELF; independent of `rtld-audit`                                       |

## 3. Verified Failure Modes, Security Boundaries & Cross-Libc Gaps

- **Static TLS Exhaustion (`cannot allocate memory in static TLS block`):** Loading auditors into separate `dlmopen` namespaces consumes static TLS blocks per thread. On glibc `2.35+`, HPCToolkit documents raising `GLIBC_TUNABLES=glibc.rtld.optional_static_tls=0x1000000` (16 MiB) to prevent startup crashes on TLS-heavy applications.
- **Pre-glibc `2.35` ARM & `dlmopen` Crashes:** Prior to glibc `2.35`, ARM/AArch64 PLT audit trampolines clobbered indirect-return register `x8` and quad NEON registers (Red Hat Bugzilla `#2003291`), and programs using `dlmopen` crashed under `LD_AUDIT`. Pin glibc `2.35+` as a hard floor for any `LD_AUDIT` tooling.
- **Not a Security Sandbox (`AT_SECURE` Stripping):** Like `LD_PRELOAD`, `ld.so` strips `LD_AUDIT` for `AT_SECURE` (setuid/setgid/capabilities) binaries. Never treat `LD_AUDIT` as an isolation or policy-enforcement boundary.
- **Cross-Libc & Toolchain Non-Portability (2026 Reality):**
  - **musl libc** and **Android Bionic** do **not** implement `rtld-audit` (`LD_AUDIT` is unsupported).
  - **LLVM libc Dynamic Loader RFC (Sep 15, 2026):** Explicitly scopes Linux support to `RELA`/`RELR`, `.gnu.hash`, IFUNC, and `LD_PRELOAD` while keeping `RTLD_AUDIT` out of scope.
  - **Go internal linker (`-linkmode=internal`):** Omits `LD_AUDIT` checkpoints (`golang/go#28909`); requires `-linkmode=external` when auditing Go binaries.

## 4. Concrete Relevance to `developing-today/code`

- **Nix / Linux glibc CI ABI Guardrails (`id`, `fleet`, `roc`, OpenBLAS):** A small Rust/C `LD_AUDIT` library implementing `la_objsearch`, `la_objopen`, and `la_symbind64` (without per-call `la_pltenter` overhead) can audit every DSO loaded by Nix-built Rust/Zig/Roc binaries and verify that OpenBLAS/LAPACK or plugin `cdylib`s never leak host system libraries outside `/nix/store` — without distorting `RUNPATH` or colliding with `mimalloc`/`jemalloc`.
- **Hard Boundary for Cross-Platform Production (`id` Android, musl static builds, Wasm, macOS/Windows):** Because musl, Android Bionic, macOS `dyld4`, Windows PE/COFF, Wasm, and LLVM libc's dynamic loader do not provide `rtld-audit`, never build production plugin sandboxing or runtime features on `LD_AUDIT`. Use explicit versioned C-ABI vtables (`DT_VERDEF`), Wasm Component Model (`Wasmtime`/`WASI 0.3`), or `Perfetto`/`eBPF`/`uftrace` for cross-platform telemetry.

## 5. Sibling Catalog Cross-Links

- [glibc 2.43–2.44 Dynamic Linker Breakthroughs & `ld.so` Decoupling](glibc-243-to-244-and-dec-2026-dynamic-linker-breakthroughs-mfixup-chained-fixups-direct-binding-and-ldso-libc-decoupling-for-id-fleet-and-nix-2026.md)
- [ELF `DT_VERDEF` Symbol Versioning & `dlmopen` Plugin Isolation](elf-dt-verdef-symbol-versioning-and-dlmopen-plugin-isolation-2026.md)
- [ELF IFUNC Relocation-Time Execution & `DT_RELR`](elf-ifunc-relocation-time-execution-weird-elf-machines-dt-relr-and-safe-cpu-dispatch-for-id-fleet-and-roc-dll-boundaries-2026.md)
- [musl 1.2.5–1.2.6 vs. glibc 2.44 & `dlopen` Boundaries](musl-125-to-126-2025-2026-cves-rust-193-bundled-sysroot-crt-static-glibc-leak-and-dlopen-boundaries-vs-glibc-244-for-id-and-fleet-2026.md)
- [Heaptrack v1.5.0 & Linux `LD_PRELOAD`/GOT Heap Profiling](heaptrack-v150-and-linux-ld-preload-got-heap-profiling-libunwind-zstd-raw-sysroot-and-rust-zig-allocator-caveats-vs-bytehound-dhat-and-tracy-2026.md)
- [uftrace v0.16–v0.18 `plthook` & Dynamic Patchable Entry](uftrace-v016-to-v018-2024-2026-libmcount-plthook-dynamic-patchable-entry-rust-nightly-mcount-and-qemu-102-plugin-vs-perfetto-tracy-and-bpftrace-2026.md)

## 6. Primary Sources & Citations

- [`ld.so(8)` Linux Manual Page (Updated Dec 13, 2026)](https://man7.org/linux/man-pages/man8/ld.so.8.html) (Verified fact: `LD_AUDIT` since glibc 2.4, `dlmopen` token expansion)
- [`rtld-audit(7)` Dynamic Linker Auditing API Manual](https://manpages.ubuntu.com/manpages/bionic/man7/rtld-audit.7.html) (Verified fact: `la_version`, `la_objsearch`, `la_activity`, `la_objopen`, `LA_FLG_BINDTO`/`LA_FLG_BINDFROM`)
- [glibc Patchwork — Manual: Document Audit Interface (Sep 15, 2026)](https://patchwork.sourceware.org/project/glibc/patch/xnwlsn48zl.fsf@greed.delorie.com/) (Verified fact: per-auditor namespace isolation, `DT_DEPAUDIT` advisory semantics, `Lmid_t` vs. `LM_ID_NEWLM` behavior)
- [HPCToolkit 2025.0.1 — Monitoring Dynamically-Linked Applications with `hpcrun`](https://hpctoolkit.gitlab.io/hpctoolkit/2025.0.1/users/hpcrun/hpcrun.html) (Verified fact: `RUNPATH` preservation, pre-glibc 2.35 ARM/`dlmopen` bugs, `glibc.rtld.optional_static_tls=0x1000000` mitigation, GOT rewriting trade-off)
- [Red Hat Bugzilla `#2003291` — AArch64 `x8` & Quad NEON Register Clobbering in `LD_AUDIT`](https://bugzilla.redhat.com/show_bug.cgi?id=2003291) (Verified fact: ARM64 PLT audit bug)
- [LWN — A Look at Dynamic Linking (Feb 2024)](https://lwn.net/Articles/961117/) (Verified fact: glibc `2.39` dynamic linker & `dlmopen` namespace isolation for `LD_AUDIT`)
- [LLVM Discourse RFC — Requirements for One LLVM `libc` Dynamic Loader for Linux (Sep 15, 2026)](https://discourse.llvm.org/t/rfc-a-set-of-requirements-for-one-llvm-libc-dynamic-loader-for-linux/91826) (Verified fact: `RELA`/`RELR`/IFUNC/`LD_PRELOAD` scope with `RTLD_AUDIT` explicitly omitted)
- [Go Issue `#28909` — Internal Linker vs. `LD_AUDIT` / musl Constructors](https://github.com/golang/go/issues/28909) (Verified fact: `-linkmode=internal` omits `LD_AUDIT` checkpoint)
