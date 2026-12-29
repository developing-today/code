# LLVM Propeller & Integrated Distributed ThinLTO (`DTLTO`) vs. LLVM BOLT & AutoFDO (2026)

- **Slug**: `llvm-propeller-and-dtlto-distributed-thinlto-vs-bolt-2026`
- **Category**: Compiler Optimization, Post-Link Layout & Distributed LTO
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r2` (complete)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [LLVM `DTLTO` & Propeller CI Build Pipeline for `fleet` and `id` Starter](./llvm-dtlto-and-propeller-ci-pipeline-for-fleet-and-id-starter.md)
  - [LLVM BOLT Stripped-ELF PLO, Bray Tracing, Parallel DWARF & ARM64 BTI (2026)](./llvm-bolt-stripped-elf-plo-bray-tracing-parallel-dwarf-and-arm64-bti-2026.md)
  - [`cargo-pgo` & LLVM BOLT for Rust (2025–2026)](./cargo-pgo-and-llvm-bolt-for-rust-2025-2026-profile-guided-post-link-optimization-and-ci-tradeoffs-2026.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

By **late 2026**, LLVM's high-end build and runtime optimization pipeline has bifurcated into two complementary tracks: **Integrated Distributed ThinLTO (`DTLTO`)** inside **ELF and COFF LLD** to scale ThinLTO backend codegen across build farms without orchestrating manual 5-step `--thinlto-index-only` build graphs ([LLVM DTLTO Docs](https://llvm.org/docs/DTLTO.html), [LLD DTLTO Docs](https://lld.llvm.org/DTLTO.html)), and **Google's Propeller** basic-block post-link optimizer—proposed for upstream LLVM mainline integration to deliver **5%–10%** speedups on large binaries when paired with **AutoFDO**, without BOLT's monolithic post-link binary-rewriting RAM spike ([Phoronix — Google Propeller Upstream Proposal](https://www.phoronix.com/news/Google-Wants-Up-LLVM-Propeller), [BigGo Finance](https://finance.biggo.com/news/hSX9WZsBU6SAbxhZYX0t)). Meanwhile, **Linux 7.4** disabled LLVM's **Profi** profile-inference pass in **November 2026** due to pathological build times and performance regressions, underscoring why profile-driven optimizations must be gated by CI compile-time budgets ([Phoronix PGO Index](https://www.phoronix.com/search/PGO)).

## 2. Architecture: DTLTO vs. Propeller vs. BOLT

| Mechanism                                                                 | Pipeline Stage                         | How It Works                                                                                                                                                                                                                                          | Key 2026 Constraints                                                                                                                        |
| ------------------------------------------------------------------------- | -------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------- |
| **Integrated `DTLTO`** (`--thinlto-distributor` / `/thinlto-distributor`) | Link time inside **ELF & COFF LLD**    | LLD runs thin-link, emits a JSON job spec (`common.args`, per-job `[bitcode, thinlto.bc]` inputs & object outputs), invokes a distributor binary/script, and links returned `.o` files transparently ([LLVM DTLTO](https://llvm.org/docs/DTLTO.html)) | ELF & COFF only; **basic block sections not yet supported**; no cache sharing with in-process ThinLTO; requires matching Clang/LLD versions |
| **Parallel FullLTO Caching** (`llvm/llvm-project#212203`, Jul 2026)       | Post-`splitModule` in `LTOBackend.cpp` | Hashes split FullLTO partitions via `StructuralHash` (`DetailedHash=true`) to reuse `FileCache` entries across builds ([LLVM Discourse RFC #88317](https://discourse.llvm.org/t/rfc-use-a-cache-for-parallel-fulllto-codegen/88317))                  | RFC/PR stage; separate cache namespace debate vs. ThinLTO cache                                                                             |
| **LLVM Propeller** (`-fbasic-block-sections` + LLD `-lto-basic-block-*`)  | Relink / ThinLTO backend               | Uses sampling profiles (AutoFDO) to split hot/cold basic blocks during backend codegen and reorder them at link time; **5%–10%** speedup on large binaries ([BigGo](https://finance.biggo.com/news/hSX9WZsBU6SAbxhZYX0t))                             | Currently incompatible with `DTLTO` (basic-block sections unsupported in DTLTO); upstream mainline merger targeted for 2026                 |
| **LLVM BOLT**                                                             | Post-link binary rewrite               | Disassembles and rewrites an already-linked binary (`--emit-relocs`) using `perf` / LBR / Bray traces                                                                                                                                                 | Works today on Rust (`cargo-pgo`) and stripped ELF, but requires high post-link RAM and cannot distribute per-module                        |

## 3. Operational Details & Failure Modes

- **DTLTO Thin Archives & Remote Inputs**: Bitcode objects inside standard `.a` static archives are temporarily extracted by LLD for distribution; switching to **thin archives** avoids extraction overhead entirely ([LLVM DTLTO](https://llvm.org/docs/DTLTO.html)). However, passing remote-compiler flags that reference extra sidecar files (beyond `--lto-sample-profile=<file>`, which LLD explicitly supports) can cause silent miscompilation if the distributor does not sync those sidecars ([LLD DTLTO](https://lld.llvm.org/DTLTO.html)).
- **Silent Option Acceptance**: LLD's DTLTO documentation warns that some LTO options are _silently accepted_ without taking effect in distributed mode—release pipelines must verify generated assembly/symbols rather than assuming flag parity.
- **Profile-Inference Pathologies (`Profi`)**: Linux 7.4's November 2026 disabling of LLVM `Profi` demonstrates that heuristic profile-inference passes can explode compile times on large CFGs; keep build-time regression alarms alongside runtime benchmarks.

## 4. Concrete Relevance to `developing-today/code`

- **Rust & C/C++ Release Pipelines (`fleet`, `super`, `id`)**: Today, **ThinLTO + `cargo-pgo` + LLVM BOLT** remains the only turnkey Rust pipeline because `rustc` does not yet drive LLD's `DTLTO` JSON distributor interface or Propeller's basic-block section lists out of the box.
- **C/C++ & Nix Build Farms**: For C/C++ components (e.g., native codecs, SQLite/crypto bindings, or LLVM-based toolchains built across homelab/Nix builders), **DTLTO** eliminates custom Bazel/Ninja thin-link orchestration by plugging a lightweight Python/Rust distributor directly into `lld` (`-Xthinlto-distributor=...`).
- **Verification Status**: DTLTO CLI flags, JSON schema reserved entries, and basic-block-section limitations are primary-source verified from `llvm.org` and `lld.llvm.org`; Propeller's 5%–10% Linux-kernel gain is attributed to Google's upstream RFC via Phoronix/BigGo.

## 5. Primary Citations

- [DTLTO — Integrated Distributed ThinLTO Documentation (LLVM.org)](https://llvm.org/docs/DTLTO.html)
- [Integrated Distributed ThinLTO (DTLTO) — LLD Documentation](https://lld.llvm.org/DTLTO.html)
- [Google Looks To Upstream Its Propeller Tool To LLVM (Phoronix)](https://www.phoronix.com/news/Google-Wants-Up-LLVM-Propeller)
- [Google Proposes Merging Propeller into LLVM Mainline (BigGo Finance)](https://finance.biggo.com/news/hSX9WZsBU6SAbxhZYX0t)
- [RFC: Use a Cache for Parallel FullLTO CodeGen (LLVM Discourse #88317)](https://discourse.llvm.org/t/rfc-use-a-cache-for-parallel-fulllto-codegen/88317)
- [PGO & Linux 7.4 Profi News Index (Phoronix)](https://www.phoronix.com/search/PGO)
