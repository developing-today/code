# GNU SFrame Compact Stack Trace Format (`.sframe`)

- **Slug**: `gnu-sframe-compact-stack-trace-format`
- **Category**: `protocols-standards`
- **Lane**: `lane-3` (`languages-apps-runtimes`)
- **Status**: `r2` (promoted deep research; expanded from `r1` starter draft)
- **Last Researched**: `2026-12-25`
- **Next Refresh**: `2027-03-25`
- **Tracking Refs**: `#20785`
- **Related Items**:
  - [SFrame, ORC & Frame-Pointer Stack Unwinding for Low-Overhead Linux/Rust/Zig Profiling](../topics-concepts/sframe-orc-frame-pointer-stack-unwinding-profiling.md)
  - [Latency Ladder & Tail Latency](../crosscutting/latency-ladder.md)

## 1. Executive Summary

The **GNU SFrame** ELF format (`.sframe`, section type `SHT_GNU_SFRAME`, program header `PT_GNU_SFRAME`) is a user-space stack-trace metadata format modeled after the Linux kernel's **ORC** unwinder. Its goal is to let the Linux kernel, `perf`, and eBPF profilers unwind user-space call stacks reliably **without** dedicating a frame-pointer register (`-fno-omit-frame-pointer`) and **without** running a stateful DWARF bytecode interpreter inside kernel NMI context ([Sourceware Binutils SFrame Wiki](https://sourceware.org/binutils/wiki/sframe), [LWN 1029189](https://lwn.net/Articles/1029189/)).

As of late 2026, SFrame has progressed to **SFrame V3** (GNU Binutils `2.46+`, `--gsframe-3`) alongside merged **Linux kernel deferred user-space unwinding** (`unwind_deferred`) ([LWN 1071382](https://lwn.net/Articles/1071382/), [Sourceware Binutils SFrame Wiki](https://sourceware.org/binutils/wiki/sframe)). However, real-world toolchain benchmarks and upstream LLVM discussions expose major caveats: `.sframe` is **not** consistently smaller than `.eh_frame` (measured ~20% larger on x86-64 `llvm-project` binaries), duplicates on-disk/mapped unwind metadata, lacks upstream LLVM/Clang/`rustc` emission, and now competes with a Dec 2026 minimal DWARF CFI kernel unwinder proposal ([MaskRay Remarks on SFrame](https://maskray.me/blog/remarks-on-sframe), [LLVM RFC #86900](https://discourse.llvm.org/t/rfc-adding-sframe-support-to-llvm/86900?page=2), [LWN 1112296](https://lwn.net/Articles/1112296/)). For `developing-today/code`, **frame pointers (`-C force-frame-pointers=yes`) remain the production baseline** until SFrame V3 kernel + LLVM/Rust support stabilizes.

## 2. Binary Format, ELF Layout & Semantics

SFrame is deliberately a **stack-trace format, not a full exception-unwinding format** ([LLVM RFC #86900](https://discourse.llvm.org/t/rfc-adding-sframe-support-to-llvm/86900?page=2)). It omits C++ personality routines, Language Specific Data Area (LSDA) tables, and general callee-saved register restoration, encoding strictly **three** unwinding quantities per PC sub-range ([MaskRay Remarks on SFrame](https://maskray.me/blog/remarks-on-sframe)):

1. **Canonical Frame Address (CFA)**: Base address for stack frame calculation.
2. **Return Address (RA)**: Offset/location of the caller's instruction pointer.
3. **Frame Pointer (FP)**: Saved frame-pointer offset when required.

### 2.1 Section Structure & Toolchain Pipeline

An allocatable `.sframe` section (`SHF_ALLOC`, mapped in its own `PT_GNU_SFRAME` segment so the kernel can fault it in on demand) consists of four contiguous regions ([Sourceware Binutils SFrame Wiki](https://sourceware.org/binutils/wiki/sframe), [MaskRay Remarks on SFrame](https://maskray.me/blog/remarks-on-sframe)):

- **Header**: Magic, version (V2/V3), ABI/architecture (`x86_64`, `aarch64`, `s390x`), flags (e.g., `SFRAME_F_FUNC_START_ADDR_PCREL`), and FDE/FRE counts and offsets.
- **Auxiliary Header** (optional): Reserved for architecture/future extensions.
- **Function Descriptor Entries (FDEs)**: Sorted array mapping each function's PC range to its slice of FREs (enabling `O(log N)` binary search by PC).
- **Frame Row Entries (FREs)**: Per-PC-subrange offset rows encoding CFA/RA/FP deltas using architecture-adapted compact offsets.

In the GNU toolchain, **GCC itself does not emit SFrame directly**: passing `-Wa,--gsframe` (or `--gsframe-3` in Binutils `2.46+`) instructs the GNU assembler (`gas`) to reinterpret `.cfi_*` directives into `.sframe`, and GNU `ld` merges them via `libsframe` (an internal Binutils library explicitly carrying **no external ABI stability guarantee**) ([Sourceware Binutils SFrame Wiki](https://sourceware.org/binutils/wiki/sframe), [MaskRay Remarks on SFrame](https://maskray.me/blog/remarks-on-sframe)).

## 3. Version Evolution (V2 → V3) & Linux Kernel Deferred Unwinding

| Milestone                                     | Date / Release | Technical Significance                                                                                                                                                                                                                                                                                                   |
| :-------------------------------------------- | :------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **POC Kernel Unwinder**                       | May 2023       | Early proof-of-concept hooking `perf_callchain_user()` / DTrace `ustack()` for statically linked `-Wa,--gsframe` binaries ([LWN 930622](https://lwn.net/Articles/930622/))                                                                                                                                               |
| **Binutils 2.45 (SFrame V2 erratum)**         | 2025           | Added `SFRAME_F_FUNC_START_ADDR_PCREL`, standardized `SHT_GNU_SFRAME`, fixed relocatable link (`ld -r`) bugs ([Sourceware Binutils SFrame Wiki](https://sourceware.org/binutils/wiki/sframe))                                                                                                                            |
| **Ubuntu 25.10 Pre-Release Revert**           | Oct 2025       | Accidental pre-release default SFrame emission in `gcc-15` triggered `lld` linker failures and was reverted in `15.2.0-4ubuntu2` ([LLVM RFC #86900](https://discourse.llvm.org/t/rfc-adding-sframe-support-to-llvm/86900?page=2))                                                                                        |
| **Binutils 2.46+ (SFrame V3)**                | 2026           | Added `--gsframe-3`, improved top-frame/signal-frame handling, removed unaligned fields; **Linux kernel user-space unwinder targets V3+ only**, making distro-wide V2 builds obsolete ([Sourceware Binutils SFrame Wiki](https://sourceware.org/binutils/wiki/sframe), [LWN 1029189](https://lwn.net/Articles/1029189/)) |
| **Kernel `unwind_deferred` + SFrame V3**      | May 2026       | Merged deferred stack-tracing infra + `perf` integration; May 2026 `unwind_deferred` patch set implements SFrame V3 unwinding safely at return-to-userspace boundaries where page faults on `.sframe` are legal ([LWN 1071382](https://lwn.net/Articles/1071382/))                                                       |
| **Competing `unwind_user` Minimal DWARF CFI** | Dec 2026       | Kernel RFC proposing minimal DWARF CFI user-space unwinding directly from existing `.eh_frame` to avoid SFrame's ~2x unwind-metadata duplication ([LWN 1112296](https://lwn.net/Articles/1112296/))                                                                                                                      |

## 4. Trade-Offs, Failure Modes & Benchmarks

1. **Binary Size & Memory Overhead**: Because `.sframe` cannot replace `.eh_frame` (C++/Rust unwinding still needs personality/LSDA/callee-saved registers), shipping both duplicates unwind metadata (~2x on-disk unwind footprint). MaskRay measured `.sframe` as **~20% larger than `.eh_frame`** on x86-64 `llvm-project` executables (and larger than `.eh_frame` on x86-64 `sqlite3`), while `SHF_ALLOC` forces it into the initial read-only mapped segment ([MaskRay Remarks on SFrame](https://maskray.me/blog/remarks-on-sframe), [LLVM RFC #86900](https://discourse.llvm.org/t/rfc-adding-sframe-support-to-llvm/86900?page=2), [LWN 1112296](https://lwn.net/Articles/1112296/)).
2. **ELF COMDAT & Linker Friction**: GNU `as` emits a single `.sframe` section containing relocations to `STB_LOCAL` symbols across multiple COMDAT section groups, violating ELF COMDAT discard rules and complicating `lld`/`mold` support ([MaskRay Remarks on SFrame](https://maskray.me/blog/remarks-on-sframe)).
3. **Deferred Unwinding Breaks Synchronous BPF Deduplication**: Because `.sframe` lives in pageable user memory, NMI/interrupt profilers cannot read it synchronously; deferring unwinding until return-to-userspace breaks traditional in-BPF-program stack-trace deduplication primitives ([MaskRay Remarks on SFrame](https://maskray.me/blog/remarks-on-sframe)).
4. **JIT & Dynamic Code Gaps**: Long-running and short-lived JITs (V8, Wasmtime, JVM) still await a finalized Linux kernel registration syscall and mutable SFrame update API ([Sourceware Binutils SFrame Wiki](https://sourceware.org/binutils/wiki/sframe)).
5. **LLVM / Clang / `rustc` Gap**: Upstream LLVM reviewers pushed back on premature SFrame linker complexity (`RFC #86900`) while the V2 → V3 format churned; consequently, Rust (`rustc` uses LLVM + `lld`) still lacks first-class `--gsframe-3` emission in late 2026 ([LLVM RFC #86900](https://discourse.llvm.org/t/rfc-adding-sframe-support-to-llvm/86900?page=2)).

## 5. Evidence Hygiene: Verified Facts vs. Vendor Claims vs. Speculation

- **Verified Facts**: SFrame ELF layout (`SHT_GNU_SFRAME`, `PT_GNU_SFRAME`, FDE/FRE, CFA/RA/FP-only semantics), `x86_64`/`aarch64`/`s390x` targets, Binutils `2.45` V2 erratum vs. `2.46+` V3 (`--gsframe-3`) kernel requirement, `libsframe` non-ABI-stable status, merged Linux `unwind_deferred` infra + May 2026 SFrame V3 patch set, MaskRay's ~20% larger `.sframe` vs. `.eh_frame` measurement on `llvm-project`, Ubuntu `25.10` `15.2.0-4ubuntu2` revert, and Dec 2026 `unwind_user` minimal DWARF CFI RFC ([Sourceware Binutils SFrame Wiki](https://sourceware.org/binutils/wiki/sframe), [LWN 1071382](https://lwn.net/Articles/1071382/), [MaskRay Remarks on SFrame](https://maskray.me/blog/remarks-on-sframe), [LLVM RFC #86900](https://discourse.llvm.org/t/rfc-adding-sframe-support-to-llvm/86900?page=2), [LWN 1112296](https://lwn.net/Articles/1112296/)).
- **Proponent Claims**: SFrame proponents cite ~0.2% runtime memory overhead and higher-quality continuous profiling stacks (including leaf prologues/epilogues where `-momit-leaf-frame-pointer` drops frames) to feed AutoFDO/PGO ([LLVM RFC #86900](https://discourse.llvm.org/t/rfc-adding-sframe-support-to-llvm/86900?page=2)).
- **Speculation / Open Unknowns**: Whether Linux distros and LLVM/Rust ultimately standardize on SFrame V3+ or pivot to minimal in-kernel DWARF CFI (`unwind_user`)—and exact unwind latency vs. `-C force-frame-pointers=yes` on NixOS-built Rust services—remains unresolved as of December 2026.

## 6. Cross-Platform, Wasm & Android Implications

- **Android (`aarch64`)**: Android's `simpleperf` and NDK rely on `x29` frame pointers (negligible cost with 31 GPRs on ARM64) or `.eh_frame`/`unwindstack`; Android does not ship SFrame.
- **Wasm**: WebAssembly maintains an engine-managed call stack outside linear memory, so `.sframe` is irrelevant to Wasm modules (host JITs like Wasmtime would need the future SFrame-for-JIT kernel syscall to expose Wasm frames to Linux `perf`).

## 7. Concrete Relevance to `id`, Roc, Launchpad, Super, and `Fleet`

- **`Fleet` (NixOS / Bare-Metal Linux Profiling)**: Continue standardizing our `release-profiled` Nix/Cargo profile on **`-C force-frame-pointers=yes` + `-C debuginfo=line-tables-only`** (and propagate `-fno-omit-frame-pointer` to linked C libraries in Nix overlays). Do **not** enable `--gsframe` globally in Nixpkgs overlays yet due to `lld` compatibility and V2 → V3 churn.
- **`id`, `Launchpad` & `Super`**: Rust services deployed on `Fleet` or edge VMs inherit clean `perf`/`samply`/eBPF flamegraphs from frame pointers today; revisit SFrame V3 (or `unwind_user` minimal DWARF CFI) only after LLVM + `lld` + Linux LTS kernels ship stable support.
- **Roc**: Roc's native compiler backend targets x86_64/aarch64; emitting standard frame pointers in Roc's dev/profiling builds is far simpler and more portable than implementing `.sframe` V3 generation.

## 8. Primary Citations

1. [GNU Binutils Wiki — SFrame Specification, `libsframe`, V2/V3 & Kernel Status (Feb 6, 2026)](https://sourceware.org/binutils/wiki/sframe)
2. [LWN.net — `unwind_deferred`: Implement SFrame V3 Handling (May 5, 2026)](https://lwn.net/Articles/1071382/)
3. [LWN.net — SFrame-Based Stack Unwinding for the Kernel (Jul 11, 2025)](https://lwn.net/Articles/1029189/)
4. [LWN.net — Reliable User-Space Stack Traces with SFrame (May 22, 2023)](https://lwn.net/Articles/932209/)
5. [LWN.net — SFrame-Based Stack Tracer POC for User Space in the Kernel (May 1, 2023)](https://lwn.net/Articles/930622/)
6. [LWN.net — `unwind_user`: Minimal DWARF CFI User-Space Unwinding (Dec 7, 2026)](https://lwn.net/Articles/1112296/)
7. [MaskRay — Remarks on SFrame (Sep 28, 2025)](https://maskray.me/blog/remarks-on-sframe)
8. [LLVM Discourse — `[RFC] Adding SFrame support to llvm` (`#86900`)](https://discourse.llvm.org/t/rfc-adding-sframe-support-to-llvm/86900?page=2)
