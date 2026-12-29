# BOLT BRay Tracing & ARM64 BTI Release Audit for Fleet

- **Slug**: `bolt-bray-tracing-and-arm64-bti-release-audit-for-fleet-starter`
- **Category**: Performance Engineering & Binary Hardening
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r2` (researched)
- **Last Researched**: `2026-12-27`
- **Next Refresh**: `2027-06-27`
- **Related Items**:
  - [LLVM BOLT Late-2026 RFCs: Stripped ELF PLO (StripCLO), BRay Tracing, Parallel DWARF & ARM64 BTI/PAC-Ret](./llvm-bolt-stripped-elf-plo-bray-tracing-parallel-dwarf-and-arm64-bti-2026.md)
  - [Cargo PGO & LLVM BOLT for Rust (2025–2026)](./cargo-pgo-and-llvm-bolt-for-rust-2025-2026-profile-guided-post-link-optimization-and-ci-tradeoffs-2026.md)
  - [Cargo PGO & BOLT Release Pipeline with Gungraun Gates for id & Fleet](./cargo-pgo-and-bolt-release-pipeline-with-gungraun-gates-for-id-and-fleet-2026.md)
  - [Gungraun CI Instruction-Count Regression Gate for id & Roc](./gungraun-ci-instruction-count-regression-gate-for-id-and-roc.md)
  - [Mold 3.1.0 Rust Linker, ARM64 BTI/PAC/GCS & Wild/LLD Comparison (Dec 2026)](./mold-310-dec-2026-rust-linker-macos-windows-beta-compact-debug-arm64-bti-pac-gcs-mimalloc-372-and-vs-wild-lld-for-developing-today-2026.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

Evaluating **LLVM BOLT** for `fleet` and `id` release pipelines in late 2026 requires auditing three distinct operational axes rather than treating post-link optimization (PLO) as a single linker flag:

1. **ELF Footprint & `--emit-relocs` Discipline**: Retaining `-Wl,--emit-relocs` on first-party Linux binaries remains the cleanest path for deterministic BOLT layout optimization, but default `--lite` mode preserves cold code in `.bolt.org.text` inside an allocatable `PT_LOAD` segment, while `--lite=0` rewrites all code without automatically stripping `.bolt.org.*` ([LLVM BOLT `.bolt.org.*` Discussion](https://discourse.llvm.org/t/bolt-can-bolt-org-sections-be-removed-after-bolt/85873), [LLVM Issue #85796](https://github.com/llvm/llvm-project/issues/85796)).
2. **ARM64 BTI & `pac-ret` Hardening Compatibility**: Optimizing Armv8.5-A **Branch Target Identification (BTI)** binaries forces BOLT to handle indirect control-flow transformations in its Inliner, `LongJmp`, and Instrumentation passes—especially PLT veneer targets where GNU `ld` and LLVM `lld` diverge ([RFC: Enabling BOLT to optimize BTI binaries](https://discourse.llvm.org/t/rfc-enabling-bolt-to-optimize-bti-binaries/88549)). Similarly, `pac-ret` support via `OpNegateRAState` (`#120064`) covered optimization passes before instrumentation ([LLVM Issue #136669](https://github.com/llvm/llvm-project/issues/136669)).
3. **BRay Post-Link Execution Tracing**: The September 2026 **BRay (Binary Ray)** RFC extends `llvm-bolt` (`--instrument=func-entry,func-exit`) to inject XRay-style function probes into ELF executables and DSOs without source or compiler flags, but full-binary instrumentation adds **13.8x** slowdown on a Clang bootstrap, restricting it to selective profiling ([RFC: BRay Post-Link Execution Tracing](https://discourse.llvm.org/t/rfc-bolt-tracing-bray-extending-bolt-instrumentation-for-post-link-execution-tracing/91844)).

## 2. History & Evolution (2024–2026)

LLVM BOLT originally targeted large x86-64 Linux datacenter monoliths linked with `--emit-relocs` and profiled via Intel LBR (`perf`). Between 2024 and late 2026, three pressures pushed BOLT into hardened ARM64 server/edge and multi-DSO environments:

- **2024–2025 (`.bolt.org.*` Footprint & `--use-old-text` Limits)**: Maintainers clarified that `.bolt.org.*` sections cannot be stripped post-hoc with `llvm-strip` or `llvm-objcopy` because they reside in allocatable segments; `--use-old-text --lite=0 --no-huge-pages` attempts in-place emission but frequently overflows original `.text` alignment budgets ([LLVM Issue #85796](https://github.com/llvm/llvm-project/issues/85796), [LLVM BOLT `.bolt.org.*` Discussion](https://discourse.llvm.org/t/bolt-can-bolt-org-sections-be-removed-after-bolt/85873)).
- **April–December 2025 (`pac-ret` & BTI Foundations)**: AArch64 `OpNegateRAState` handling (`#120064`) enabled optimizing `pac-ret`-hardened binaries, while `#161206` added ELF note parsing to detect BTI binaries and the October 2025 BTI RFC mapped PLT/LongJmp/Inliner invariants ([RFC: Enabling BOLT to optimize BTI binaries](https://discourse.llvm.org/t/rfc-enabling-bolt-to-optimize-bti-binaries/88549), [LLVM Issue #136669](https://github.com/llvm/llvm-project/issues/136669)).
- **September–October 2026 (BRay Post-Link Tracing)**: The BRay RFC proposed reusing BOLT's binary rewriting infrastructure for post-link function-entry/exit tracing across mixed-toolchain DSOs where compile-time LLVM XRay is unavailable ([RFC: BRay Post-Link Execution Tracing](https://discourse.llvm.org/t/rfc-bolt-tracing-bray-extending-bolt-instrumentation-for-post-link-execution-tracing/91844)).

## 3. Architecture, Mechanics & State Models

### 3.1 `--lite` vs. `--lite=0` vs. `--use-old-text` ELF Layout

| BOLT Mode                                 | Rewritten Functions                           | `.bolt.org.text` Runtime Status                                          | ELF Size & Alignment Trade-Off                                                                                              | Release Audit Verdict                                                                |
| ----------------------------------------- | --------------------------------------------- | ------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------ |
| `--lite` (default)                        | Profiled hot functions only (~10–20% of code) | **Executed at runtime** for all cold/unprofiled functions                | Adds new aligned hot code segment (2 MB large pages by default) while keeping `.bolt.org.text` intact                       | Safest default for `fleet`/`id` servers where RAM/disk delta of 10–20% is acceptable |
| `--lite=0`                                | All discoverable functions                    | Unused at runtime except skipped functions / ignored AArch64 jump tables | Roughly doubles text footprint on disk because `.bolt.org.*` remains in an allocatable `PT_LOAD` segment                    | Avoid for size-sensitive edge or container images until segment-reclamation lands    |
| `--use-old-text --lite=0 --no-huge-pages` | All functions emitted into original `.text`   | Overwritten in place if new code fits                                    | Frequently fails (`original .text too small to fit the new code using 0x10000 alignment`) due to block reordering/splitting | Fragile in CI; only viable if paired with padding or size-focused flags              |

### 3.2 ARM64 BTI & `pac-ret` Control-Flow Invariants

Armv8.5-A BTI enforces forward-edge CFI using three landing-pad variants (`bti c` for indirect calls `BLR`, `bti j` for indirect jumps `BR xN` excluding `x16`/`x17`, and `bti jc` for both; `paci(a|b)sp` act as implicit `bti c`). The Linux kernel enables BTI page protections from an ELF property note parsed by BOLT (`#161206`). Three BOLT passes can break BTI invariants if unhandled ([RFC: Enabling BOLT to optimize BTI binaries](https://discourse.llvm.org/t/rfc-enabling-bolt-to-optimize-bti-binaries/88549)):

- **Instrumentation Pass**: Uses indirect branches into the instrumentation runtime; the BTI RFC recommends initially disabling BOLT instrumentation on BTI binaries in favor of hardware sampling (`perf`/SPE).
- **Inliner Pass**: Converts indirect tailcalls (`BR`) in the callee into indirect calls (`BLR`), requiring the target basic block to begin with `bti c` or `bti jc`; if the target basic block is unknown, BOLT skips inlining that function.
- **LongJmp Pass & PLT Veneers**: When code layout stretches a direct branch beyond range (outside compact `<128 MB` `.text`), `LongJmp` relaxes direct stubs into short (`adrp` + `add` + `br`) or long (`movk` + `br`) indirect branches. Because BOLT models PLT entries as immutable `PseudoFunctions` without CFGs, relaxing a branch to a PLT entry fails under BTI if the PLT lacks `bti c`. GNU `ld` emits `bti c` on all PLT entries, whereas LLVM `lld` emits `bti c` only on PLTs targeted by indirect calls. Mandating BOLT's `PLTCall` inlining pass as a workaround requires linking with `-znow` (eager binding, no lazy PLT resolution).

### 3.3 BRay Post-Link Tracing Runtime Mechanics

BRay injects entry/exit trampolines via `llvm-bolt main -o main.bray --instrument=func-entry,func-exit` and links a self-contained static runtime (`libbolt_rt_bray.a`) ([RFC: BRay Post-Link Execution Tracing](https://discourse.llvm.org/t/rfc-bolt-tracing-bray-extending-bolt-instrumentation-for-post-link-execution-tracing/91844)):

1. **Zero External Dependencies at Early Startup**: To avoid crashes before `libc`/dynamic-linker initialization completes, `libbolt_rt_bray.a` locates `.dynamic` and `GOT[1]` (`link_map`) directly to resolve `__bolt_probe_enter` and `__bolt_probe_exit`.
2. **Lazy Dispatch Caching**: On first invocation, `__bolt_bray_dispatch` resolves and caches hook addresses supplied either via static linking or an injected shared library, emitting aggregated call trees or Chrome Trace JSON.

## 4. Benchmarks, Trade-Offs & Failure Modes

- **BRay Instrumentation Overhead (Verified Benchmark)**: In the BRay RFC's Clang bootstrap measurement, full function-entry/exit instrumentation increased runtime from **8.59s to 118.74s (`13.8x` slower)** due to register save/restore overhead on small functions. Selective function filtering is mandatory for production or CI tracing.
- **Inlining Blindness & Skipped Functions**: Because BRay operates post-link, already-inlined functions do not appear as trace frames (unless future `DW_TAG_inlined_subroutine` support is added), and functions too small for trampolines or protected by BOLT have their execution time folded into callers.
- **AArch64 Jump-Table & Fixup Pitfalls**: Maintainers noted cases where AArch64 jump tables are skipped during rewriting and where `scanExternalRefs` encountered `fixup_aarch64_pcrel_branch19` with non-zero `TargetOffset` on ARM64 lite-mode binaries ([LLVM BOLT `.bolt.org.*` Discussion](https://discourse.llvm.org/t/bolt-can-bolt-org-sections-be-removed-after-bolt/85873)).
- **Linker Coupling for BTI**: Switching linkers between GNU `ld`, `lld`, and `mold` changes PLT landing-pad emission; release CI must explicitly test `readelf -n` (BTI/PAC notes) and execute smoke tests on BTI-enforced ARM64 hardware/QEMU rather than assuming link-time success implies runtime BTI safety.

## 5. Cross-Platform, Wasm & Android Implications

- **Linux x86-64 & AArch64 (`fleet`, `id`)**: Primary BOLT target. Keep `-Wl,--emit-relocs` and `-Wl,-z,now` on release builds if evaluating BOLT + BTI on ARM64, and pair throughput measurements with deterministic `gungraun` instruction-count gates so layout gains are separated from host noise.
- **Android AArch64**: Android 15+/16+ enforces 16 KiB ELF page alignment (`-z max-page-size=16384`) and increasingly enables BTI/PAC on ARMv8.5+ SoCs. Because BOLT's default 2 MiB huge-page alignment (`--no-huge-pages` required to override) and `.bolt.org.*` duplication inflate APK `.so` size and can disturb 16 KiB `PT_LOAD` alignment, **do not apply BOLT to Android JNI `.so` artifacts**; rely on ThinLTO + PGO at compile time instead.
- **WebAssembly (`wasm32`)**: BOLT is ELF-only and does not apply to Wasm; use `wasm-opt` (`binaryen`) for post-link Wasm optimization.

## 6. Evidence Classification

### Verified Facts

- Under `--lite`, BOLT duplicates only profiled functions (~10–20% of code) into new `.text` and executes cold code from `.bolt.org.text`; `.bolt.org.*` sits in an allocatable ELF segment and cannot be stripped via `llvm-strip`/`llvm-objcopy` ([LLVM BOLT `.bolt.org.*` Discussion](https://discourse.llvm.org/t/bolt-can-bolt-org-sections-be-removed-after-bolt/85873), [LLVM Issue #85796](https://github.com/llvm/llvm-project/issues/85796)).
- Armv8.5-A BTI requires `bti c` for `BLR`, `bti j` for `BR xN` (non-`x16`/`x17`), and `bti jc` for both; BOLT parses the BTI ELF note (`#161206`), GNU `ld` emits `bti c` on all PLT entries while `lld` emits it only on indirectly-targeted PLTs, and BOLT's `PLTCall` workaround requires `-znow` ([RFC: Enabling BOLT to optimize BTI binaries](https://discourse.llvm.org/t/rfc-enabling-bolt-to-optimize-bti-binaries/88549)).
- BRay (`--instrument=func-entry,func-exit`) resolves hooks via `.dynamic`/`GOT[1]`/`link_map` in `libbolt_rt_bray.a` and measured `8.59s` → `118.74s` (`13.8x` slowdown) on a fully instrumented Clang bootstrap ([RFC: BRay Post-Link Execution Tracing](https://discourse.llvm.org/t/rfc-bolt-tracing-bray-extending-bolt-instrumentation-for-post-link-execution-tracing/91844)).

### Vendor / Author Claims

- The BRay RFC authors state that BRay offers a developer experience and performance profile similar to LLVM XRay when used selectively, and suggest future integration with `perf` load sampling for shadow-memory-free post-link MemProf.
- BOLT RFC authors indicate that in-place PLT NOP-hole patching (potentially coordinated with GNU `ld` and `lld`) could eventually eliminate full PLT rewriting for BTI binaries.

### Speculation & Open Questions

- Whether upstream LLVM will merge BRay directly into `llvm-bolt` or decouple it into a standalone tracing binary remains undecided in the RFC discussion.
- Long-term `.bolt.org.*` segment elimination in full-rewrite mode remains experimental; `fleet` release automation should not assume zero size overhead from BOLT before 2027+.

## 7. Concrete Relevance to `id`, `Roc`, `Launchpad`, `Super`, and `Fleet`

- **`Fleet` & `id` Linux Release Pipeline**: Standardize a two-gate BOLT audit before enabling BOLT on production binaries: (1) link with `-Wl,--emit-relocs` and `-Wl,-z,now`, measure `--lite` ELF size delta and `gungraun` instruction/cache-miss impact on x86-64 first; (2) on AArch64 with `-mbranch-protection=standard` (BTI + `pac-ret`), require hardware/QEMU BTI execution tests and sample-based profiling (no BOLT instrumentation).
- **`Super` & `Launchpad` Observability**: Track BRay upstream for selective post-link tracing of third-party C/C++ or assembly DSOs (e.g., storage or media dependencies) where recompiling with XRay or Tracy is impractical; keep first-party Rust tracing on `tracing`/Perfetto.
- **`Roc` Native Host**: Prefer ThinLTO + PGO + `gungraun` gates over BOLT for portable desktop/Android hosts; restrict BOLT evaluation to Linux server/CLI binaries where `.bolt.org.*` size overhead is benign.

## 8. Primary Citations

1. Jinjie Huang et al., _[RFC][BOLT][Tracing] BRay: Extending BOLT Instrumentation for Post-Link Execution Tracing_, LLVM Discussion Forums (Sep 17, 2026): https://discourse.llvm.org/t/rfc-bolt-tracing-bray-extending-bolt-instrumentation-for-post-link-execution-tracing/91844
2. Gergely Balint (`bgergely0`) & Paschalis Mpeis, _[RFC] Enabling BOLT to optimize BTI binaries_, LLVM Discussion Forums (Oct–Dec 2025): https://discourse.llvm.org/t/rfc-enabling-bolt-to-optimize-bti-binaries/88549
3. Maksim Panchenko (`maksfb`) et al., _[BOLT] Can ".bolt.org._" sections be removed after bolt?*, LLVM Discussion Forums (Apr–Aug 2025): https://discourse.llvm.org/t/bolt-can-bolt-org-sections-be-removed-after-bolt/85873
4. LLVM Project, _[BOLT] About optionally emitting the .bolt.org.text segment (#85796)_, GitHub (2024–2025): https://github.com/llvm/llvm-project/issues/85796
5. LLVM Project, _[BOLT][AArch64] Start && "Entry point function not found" (#136669, referencing `OpNegateRAState` #120064)_, GitHub (Apr 2025): https://github.com/llvm/llvm-project/issues/136669
