---
title: "LLVM MemPGO Static Data Partitioning & LLD RELRO Benchmark for `Fleet`"
lane: "languages-apps-runtimes"
batch: "lane3-b062"
status: "r2"
date: "2026-12-29"
refs:
  - "#20785"
---

# LLVM MemPGO Static Data Partitioning & LLD RELRO Benchmark for `Fleet`

> **Status**: `r2` promoted research article (expanded from `r1` starter draft seeded by [LLVM MemPGO (MemProf), TCMalloc & Static Data Partitioning (2026)](./llvm-mempgo-memprof-tcmalloc-and-static-data-partitioning-2026.md) and [`snmalloc` 0.7.0–0.7.6](./snmalloc-070-to-076-and-snmalloc-rs-2025-2026-message-passing-allocator-pac-hardening-gwp-asan-and-vs-mimalloc-jemalloc-2026.md)).

## Executive Assessment

**LLVM MemPGO Static Data Partitioning** (`-fpartition-static-data-sections` + LLD `-Wl,-z,keep-data-section-prefix`) can be adopted in `Fleet`'s Linux C++/Rust-FFI builds **independently of TCMalloc**, because static data partitioning relies only on LLD and standard PGO/MemProf profiles to separate hot and cold globals/constants/jump tables while preserving a **single `PT_GNU_RELRO` segment** compatible with `glibc`. By contrast, MemPGO's **heap hot/cold hinting** (`__hot_cold_t` / `-supports-hot-cold-new`) currently requires an allocator exposing TCMalloc's 8-bit hotness `operator new` ABI—meaning `Fleet`'s baseline `mimalloc` / `snmalloc` allocators will not benefit from heap hints unless TCMalloc is adopted for specific memory-bound C++ services.

---

## 1. Verified Primary-Source Facts

### 1.1 LLVM MemPGO Instrumentation, Thresholds, and Heap Hints

Per [MemPGO: Profile-Guided Memory Optimization for LLVM](https://llvm.org/docs/MemPGO.html) (updated 2026-12-16; see also [LLVM 23.1.0 MemProf Docs](https://releases.llvm.org/23.1.0/docs/MemProf.html)):

- **Instrumentation build requirements (Linux)**:
  - Compile and link with `-fmemory-profile -fno-omit-frame-pointer -mno-omit-leaf-frame-pointer -fno-optimize-sibling-calls -fdebug-info-for-profiling -gmlt -O2 -Wl,-z,noseparate-code -Wl,--build-id`.
  - Linux explicitly requires `-Wl,-z,noseparate-code` (places the executable segment at offset 0) and `-Wl,--build-id` for compatibility with `llvm-profdata`'s profile reader.
- **Shadow memory runtime (`compiler-rt/lib/memprof`)**:
  - Uses an ASan-like shadow mapping at **64-byte granularity** (1 byte of shadow memory per 64 bytes of application memory).
  - Aggregates per-call-stack statistics in `MemInfoBlock` (MIB): `AllocCount`, `TotalSize`, `TotalLifetime`, `TotalAccessCount`, and `TotalLifetimeAccessDensity`.
  - Raw profiles write to `memprof.profraw.<pid>` (tunable via `MEMPROF_OPTIONS=log_path=...:print_text=true`) and index via `llvm-profdata merge memprof.profraw.* --profiled-binary ./app -o memprof.memprofdata` (with YAML round-trip support via `llvm-profdata merge --memprof-version=4`).
- **Default classification thresholds & TCMalloc 8-bit hints**:
  - **Cold (`cold`)**: lifetime access density `< 0.05` accesses/byte/sec **and** average lifetime `>= 200` seconds (the minimum lifetime prevents short-lived allocations from landing on cold pages).
  - **Hot (`hot`)**: lifetime access density `> 1000` accesses/byte/sec (when hot hinting is enabled).
  - **Not Cold (`notcold`)**: all other profiled contexts (warm default).
  - When linked with TCMalloc (`-ltcmalloc`) and `-Wl,-mllvm,-supports-hot-cold-new`, `SimplifyLibCalls` rewrites annotated `operator new` calls (including aligned, `nothrow`, and size-returning variants) to `__hot_cold_t` overloads passing **`1` (cold)**, **`128` (notcold)**, **`222` (ambiguous)**, and **`254` (hot)**, reserving `0` and `255` for manual hints.

### 1.2 ThinLTO Context Disambiguation Pipeline

Per [LLVM MemPGO Documentation](https://llvm.org/docs/MemPGO.html), resolving shared allocation wrappers across hot and cold callers requires ThinLTO (preferred) or Full LTO (`-flto=thin -fuse-ld=lld -Wl,-mllvm,-memprof-context-disambiguation -Wl,-mllvm,-optimize-hot-cold-new`):

1. **Profile matching & context trimming**: Builds a call-stack trie per static allocation site; unambiguous sites get a single `"memprof"` attribute (no cloning), while ambiguous sites trim stacks to minimal distinguishing prefixes and attach `!memprof` + `!callsite` metadata.
2. **ThinLTO summary serialization**: Serializes `!memprof` and `!callsite` into the lightweight ThinLTO module summary index so whole-program analysis avoids loading cross-module IR.
3. **Calling-context graph construction**: Matches trimmed contexts against the call graph, accounting for prior inlining and recovering tail-call-elided frames.
4. **Upward cloning & merging**: Clones callsites upward to separate conflicting classifications and merges compatible clones per function to limit code-size bloat.
5. **Backend lowering**: Materializes clones, promotes indirect calls where needed, rewires edges, and lowers allocation calls to `__hot_cold_t`.

### 1.3 Static Data Partitioning & Single `PT_GNU_RELRO` Guarantee Under `glibc`

Per [LLVM MemPGO Documentation](https://llvm.org/docs/MemPGO.html) (Static Data Partitioning):

- **Hybrid hotness inference**:
  - **Symbolizable data** (external/local linkage tracked in the symbol table): partitioned using data access profiles from instrumentation or hardware counters (e.g., Intel PEBS `MEM_INST_RETIRED.ALL_LOADS`).
  - **Module-internal unsymbolizable data** (jump tables, constant pools, internal globals): partitioned using standard PGO code execution profiles (handled by `StaticDataSplitter` and `StaticDataAnnotator`). When both `-fprofile-use` and `-fmemory-profile-use` are supplied, hotness takes the **max** of both profiles.
- **LLD RELRO constraint (directly answering Open Design Question #1)**:
  - `-fpartition-static-data-sections` emits `.hot` and `.unlikely` section prefixes (e.g., `.rodata.hot`, `.data.rel.ro.hot`, `.data.rel.ro.unlikely`).
  - **LLD-only flag `-Wl,-z,keep-data-section-prefix`**: LLD normally allows multiple RELRO segments, **which loaders such as `glibc` do not properly support**. Passing `-Wl,-z,keep-data-section-prefix` informs LLD that `.data.rel.ro.hot` and `.data.rel.ro.unlikely` are RELRO sections, preserves their `.hot`/`.unlikely` suffixes instead of collapsing them back into `.data.rel.ro`, and emits a **single `PT_GNU_RELRO` segment** for `glibc` compatibility.

---

## 2. Vendor & Upstream Claims vs. Unverified Benchmarks

- **Upstream claim (LLVM docs)**: Static data partitioning clusters hot globals/constants/jump tables to reduce working-set page count and improve dTLB and cache efficiency, while ThinLTO summary-based context disambiguation avoids full-IR materialization overhead.
- **Unverified / Speculative**: Exact dTLB miss reduction (`perf stat -e dTLB-load-misses,dTLB-store-misses`), ThinLTO incremental/clean compile-time overhead in Nix CI, and binary size delta from context-disambiguation cloning have **not** yet been measured on `Fleet` binaries or compared head-to-head against `mimalloc` / `snmalloc` baselines.

---

## 3. Answering Open Design Questions (Verification & Benchmark Protocol)

### 3.1 Verifying Single `PT_GNU_RELRO` Segment Under `glibc`

Every LLD-linked binary built with `-fpartition-static-data-sections -Wl,-z,keep-data-section-prefix` should pass a deterministic CI ELF check:

```bash
# 1. Confirm exactly one PT_GNU_RELRO program header (glibc compatibility gate)
test "$(readelf -lW ./optimized_app | grep -c 'GNU_RELRO')" -eq 1

# 2. Confirm .hot and .unlikely data sections were preserved (not collapsed)
readelf -SW ./optimized_app | grep -E '\.(rodata|data|data\.rel\.ro)\.(hot|unlikely)'
```

### 3.2 `mimalloc` / `snmalloc` vs. MemPGO + TCMalloc Decision Matrix

| Optimization Tier                      | Allocator Required                      | Required Toolchain                                                                    | Recommended Adoption Path                                                                                       |
| -------------------------------------- | --------------------------------------- | ------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------- |
| Tier 1: PGO + Static Data Partitioning | Any (`mimalloc` / `snmalloc` / `glibc`) | Clang/LLVM + LLD (`-fpartition-static-data-sections -Wl,-z,keep-data-section-prefix`) | **Adopt first** for C++/Rust-FFI `Fleet` daemons; zero allocator migration risk                                 |
| Tier 2: MemPGO Heap Hot/Cold Hinting   | **TCMalloc** (`__hot_cold_t`)           | Clang/LLVM + ThinLTO + LLD + `-fmemory-profile`                                       | **Benchmark selectively** only on long-lived (`>= 200 s`) high-RSS C++ services where cold-page bloat dominates |

**Decision threshold**: Promote Tier 1 static data partitioning to default Nix release builds if `perf stat` shows `>= 5%` dTLB load-miss reduction with `< 15%` ThinLTO CI build-time overhead and `< 3%` binary size growth. Keep `snmalloc` / `mimalloc` for Rust services (where `operator new` rewriting does not apply without allocator ABI hooks).

---

## 4. Concrete Relevance to Platform Architecture

- **`Fleet`**: Long-lived Linux worker daemons and inference/proxy binaries benefit immediately from Tier 1 static data partitioning (better dTLB locality on multi-tenant nodes) while preserving `glibc` `PT_GNU_RELRO` hardening.
- **Launchpad**: Add the `readelf -lW` single-`GNU_RELRO` assertion to Nix build checks (`checkPhase`) and cache ThinLTO + PGO release artifacts in the Cloudflare Nix binary cache so developer machines do not pay profile-use link times.
- **`id` & Super**: Rust-dominant binaries (`id`, `Super` services) should stay on `mimalloc` / `snmalloc` rather than switching to TCMalloc; evaluate LLVM static data partitioning on C/C++ FFI dependencies (e.g., crypto/media/compression libs) linked into Linux releases.
- **Roc**: Keep an eye on LLVM static data partitioning for Roc's LLVM backend (`-fpartition-static-data-sections` equivalents) while Roc's Zig compiler rewrite handles fast dev builds.
