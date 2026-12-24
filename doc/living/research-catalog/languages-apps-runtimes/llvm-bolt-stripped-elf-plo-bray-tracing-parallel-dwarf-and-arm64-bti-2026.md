# LLVM BOLT Late-2026 RFCs: Stripped ELF PLO (StripCLO), BRay Tracing, Parallel DWARF & ARM64 BTI/PAC-Ret

- **Slug**: `llvm-bolt-stripped-elf-plo-bray-tracing-parallel-dwarf-and-arm64-bti-2026`
- **Category**: Performance Engineering, Binary Optimization & ELF Tooling
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r2` (researched)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [BOLT BRay Tracing & ARM64 BTI Release Audit for Fleet Starter](./bolt-bray-tracing-and-arm64-bti-release-audit-for-fleet-starter.md)
  - [Cargo PGO & LLVM BOLT for Rust (2025–2026)](./cargo-pgo-and-llvm-bolt-for-rust-2025-2026-profile-guided-post-link-optimization-and-ci-tradeoffs-2026.md)
  - [LLVM 22–23 ClangIR, BOLT & Roc/Zig Compiler (Late 2026)](./llvm-22-to-23-clangir-bolt-and-roc-zig-compiler-late-2026.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

Throughout **2026**, LLVM **BOLT** expanded beyond its traditional `--emit-relocs` Linux x86-64 datacenter sweet spot across five active RFC tracks ([LLVM BOLT Discourse](https://discourse.llvm.org/c/subprojects/bolt/68), [BOLT Tagged Topics](https://discourse.llvm.org/tag/bolt/102)):

1. **Stripped ELF Post-Link Optimization (`StripCLO`, Sep–Nov 2026)**: Reconstructs internal references in already-deployed stripped binaries without requiring `--emit-relocs` rebuilds, keeping unmovable regions at original addresses via `.org.text` fallback ([RFC: Stripped ELF BOLT](https://discourse.llvm.org/t/rfc-bolt-enabling-post-link-optimization-for-stripped-elf-binaries/91765)).
2. **BRay Execution Tracing (Oct 2026)**: Extends BOLT's instrumentation pipeline to capture post-link execution traces (`[RFC][BOLT][Tracing] BRay`) ([LLVM BOLT Discourse](https://discourse.llvm.org/c/subprojects/bolt/68)).
3. **Parallel DWARF Processing (May 2026)** & **Full-Binary Rewrite Mode (Oct 2026)**: Targets BOLT's DWARF update latency and `.bolt.org.*` allocatable segment footprint ([BOLT Tagged Topics](https://discourse.llvm.org/tag/bolt/102), [BOLT `.bolt.org.*` Removal Discussion](https://discourse.llvm.org/t/bolt-can-bolt-org-sections-be-removed-after-bolt/85873)).
4. **AArch64 Security & Throughput**: Native support for **BTI (Branch Target Identification)** binaries (Jan 2026), **`pac-ret`** hardening (`OpNegateRAState`), and default **`memcpy` inlining** on AArch64 (Sep 2026) ([LLVM BOLT Discourse](https://discourse.llvm.org/c/subprojects/bolt/68)).

## 2. Architecture & Trade-Offs

| Capability / Mode                              | Mechanism                                                                              | Benefits                                                                   | Key Caveat / Failure Mode                                                                                                                                                                                                                                                                                    |
| ---------------------------------------------- | -------------------------------------------------------------------------------------- | -------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **Standard Relocation Mode (`--emit-relocs`)** | Uses static relocations + symbol table to move functions and rewrite references        | Full function reordering, basic-block layout, highest speedup              | Requires rebuilding/relinking from source with `-Wl,--emit-relocs`                                                                                                                                                                                                                                           |
| **Legacy `--allow-stripped`**                  | In-place rewriting without full reference reconstruction                               | Runs on stripped ELFs                                                      | Cannot reorder functions, skips functions that grow past original slot, and **cannot guarantee correctness** ([RFC: Stripped ELF BOLT](https://discourse.llvm.org/t/rfc-bolt-enabling-post-link-optimization-for-stripped-elf-binaries/91765))                                                               |
| **Proposed `StripCLO` RFC (Sep–Nov 2026)**     | Heuristic reference recovery + `.org.text` fallback for unsafe regions                 | Optimizes third-party/deployed stripped binaries (tested on MySQL/MongoDB) | Reviewers flagged **split functions** in third-party binaries as an open breakage risk ([RFC: Stripped ELF BOLT](https://discourse.llvm.org/t/rfc-bolt-enabling-post-link-optimization-for-stripped-elf-binaries/91765))                                                                                     |
| **`--lite` (default) vs. `--lite=0`**          | `--lite` appends only hot 10–20% code; `--lite=0` / `--use-old-text` rewrites all code | `--lite` cuts BOLT runtime & memory                                        | `.bolt.org.*` sits inside an allocatable ELF segment and cannot be stripped cleanly without breaking segments; 2 MB huge-page code alignment + function splitting inflate binary size ([BOLT `.bolt.org.*` Discussion](https://discourse.llvm.org/t/bolt-can-bolt-org-sections-be-removed-after-bolt/85873)) |
| **AArch64 BTI & `pac-ret`**                    | Emits/preserves BTI landing pads and handles `OpNegateRAState` CFI                     | Enables BOLT on hardened ARM64 Linux/Android servers & devices             | Requires matching BOLT release; mis-rewritten indirect targets fault immediately under hardware BTI enforcement                                                                                                                                                                                              |

## 3. Cross-Platform, Android & ARM64 Implications

- **Hardened ARM64 & Android**: Modern ARM64 Linux distributions and Android builds increasingly enable **BTI** and **Pointer Authentication (`pac-ret`)**. BOLT's 2026 BTI and `OpNegateRAState` RFCs close the gap that previously forced teams to choose between control-flow integrity and post-link code layout optimization.
- **Binary Size vs. Throughput**: On container images and mobile/edge targets, BOLT's 2 MB large-page alignment and retained `.bolt.org.*` sections can noticeably bloat ELF size—making `--lite=0` + size tracking essential before shipping BOLT-optimized binaries to constrained nodes.

## 4. Concrete Relevance to `developing-today/code` (`fleet`, `id` & Nix)

- **Prefer `--emit-relocs` for First-Party Rust/Zig Builds**: Since `developing-today/code` controls its own Nix and Cargo release pipelines, keep building first-party `id` and `fleet` binaries with `-Wl,--emit-relocs` rather than relying on `StripCLO` heuristics (which are meant for third-party stripped binaries without source).
- **BRay & ARM64 Readiness**: Track **BRay** execution tracing for post-link hot-path diagnostics on `fleet` daemons without source recompilation, and verify BOLT BTI/`pac-ret` support before enabling BOLT on ARM64 homelab or Android native targets.

## 5. Verification & Epistemic Notes

- **Verified Facts**: `[RFC][BOLT] Enabling post-link optimization for stripped ELF binaries` (`StripCLO`, Sep 9 – Nov 18, 2026, including `--allow-stripped` limitations and reviewer split-function concern), `[RFC][BOLT][Tracing] BRay` (Oct 1, 2026), `[RFC][BOLT][AArch64] Enabling Inlining Memcpy as Default` (Sep 30, 2026), `[RFC] Enabling BOLT to optimize BTI binaries` (Jan 8, 2026), `OpNegateRAState` (`pac-ret`), `[RFC][BOLT] A New Parallel DWARF Processing Approach` (May 30, 2026), and `--lite` (10–20% hot code) / `.bolt.org.*` segment behavior are verified directly from `discourse.llvm.org`.
- **Open RFC Status**: `StripCLO`, `BRay`, and full-binary rewrite mode are active LLVM Discourse RFCs rather than universally defaulted stable flags; treat them as experimental until merged into a tagged LLVM release.
