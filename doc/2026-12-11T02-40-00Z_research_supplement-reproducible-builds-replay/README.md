# Reproducible Builds, Content-Addressed Caching & Wasm Determinism Precedents

- **Date**: `2026-12-11`
- **Annotates**: `doc/2026-12-02T19-30-00Z_research_track-g-purity-reproducibility-taxonomy/README.md` — §1.2 (External Primary Literature & Systems Crosswalk), §3 (`ID-PCAP-v1` Phase Capture & Deterministic Replay Format), and §5.1 (Content-ID Memoization & Caching Across Levels L1–L6)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Provenance**: All external primary source URLs live-verified HTTP 200 on `2026-12-11`. Frozen Phase 1 track documents are never edited; this supplement adds sourced specification details and concrete ID design annotations (`G1`–`G3`).

## 1. Reproducible Builds & Content-Addressed Early Cutoff (`Nix`, `Bazel REAPI`)

Track G §1.2 and §5.1 build ID's `L1`–`L6` purity lattice and content-ID memoization on top of reproducible-build and content-addressed execution literature:

- **Reproducible Builds definition & `SOURCE_DATE_EPOCH`**: Per the [Reproducible Builds definition](https://reproducible-builds.org/docs/definition/) and [`SOURCE_DATE_EPOCH` specification](https://reproducible-builds.org/docs/source-date-epoch/), a build is reproducible only when independent parties recreating it from the same source, pinned environment, and build instructions produce bit-for-bit identical outputs. Unpinned build timestamps, locale/collation order, and host paths are the most common silent spoilers.
- **Nix purely functional deployment & CA derivations**: Eelco Dolstra's [PhD thesis (_The Purely Functional Software Deployment Model_, 2006)](https://edolstra.github.io/pubs/phd-thesis.pdf) and [Nix RFC 0062 (Content-Addressed Paths)](https://github.com/NixOS/rfcs/blob/master/rfcs/0062-content-addressed-paths.md) distinguish input-addressed outputs (where any upstream comment/timestamp tweak invalidates the entire downstream DAG) from content-addressed outputs, which unlock **early cutoff**: if an upstream phase rebuilds to identical output bytes, all downstream `L1`/`L2` phases keep their cache hits untouched.
- **Bazel Remote Execution API (REAPI v2)**: Per [`bazelbuild/remote-apis`](https://github.com/bazelbuild/remote-apis), an `ActionCache` maps `Digest(Action)` (command, input root Merkle tree, platform properties, salt, `do_not_cache`) to an `ActionResult` referencing CAS blobs. Track G §1.2 highlights a crucial improvement for ID: REAPI embeds wall-clock `timeout` inside the cache key, whereas ID's deterministic Wasm fuel allows any caller with `caller_fuel_limit >= entry.fuel_spent` to reuse the same memoized result safely.

## 2. Provenance Attestation (`SLSA v1.0`) for `ID-PCAP-v1`

Per the [SLSA Provenance v1.0 specification](https://slsa.dev/spec/v1.0/provenance), verifiable execution provenance cleanly separates:

1. **`subject`**: Content-addressed digests of the produced artifacts (`output_bundle_cid` in `ID-PCAP-v1`).
2. **`buildDefinition`**: Explicit `buildType`, untrusted `externalParameters` (inputs supplied by a caller or `L6` gatherer), internal `internalParameters`, and pinned `resolvedDependencies` (`dep_closure_cid`, `module_cid`, `compiler_blake3`, `platform_tree_hash`).
3. **`runDetails.builder`**: Identity of the executing runtime/profile (`runtime_profile.profile_id`, e.g., `id-wasmtime-strict-v1`) and cryptographic signature.

Aligning `ID-PCAP-v1`'s `PhaseRecord` fields with SLSA v1.0's separation of `externalParameters` (untrusted gathered data) from `resolvedDependencies` (certified pure kernels) makes it trivial for offline verifiers to distinguish _"the gatherer fetched untrusted web data"_ from _"the `L1`/`L2` compute kernel deterministically produced this exact output from that frozen capture"_.

## 3. WebAssembly Nondeterminism Traps in Deterministic Replay

Per the [WebAssembly Core Specification — Implementation Limitations & Nondeterminism](https://webassembly.github.io/spec/core/appendix/implementation.html), standard WebAssembly execution is _almost_ deterministic, with well-defined exceptions that break bit-identical replay across CPUs (x86_64 vs. ARM64) if left unguarded:

- **IEEE-754 NaN payload bits**: Floating-point operations producing a NaN may return different quiet-NaN bit patterns across hardware architectures unless NaN canonicalization is enabled in the compiler/JIT (e.g., Wasmtime `cranelift_nan_canonicalization(true)`).
- **Resource exhaustion (`memory.grow` / `table.grow`)**: Host memory limits can cause `memory.grow` to return `-1` on one node and succeed on another unless every purity-certified `L1`/`L2`/`L3` execution pins an explicit deterministic linear-memory ceiling (`max_memory_pages`) inside `runtime_profile`.
- **Threads, atomics, and relaxed SIMD**: Shared-memory threads and relaxed-SIMD instructions introduce hardware-dependent execution results and must remain disabled (`wasm_threads: false`, `relaxed_simd: false`) under `id-wasmtime-strict-v1`.

## 4. Concrete ID Design Annotations (`G1`–`G3`)

- **G1 — Pin `max_memory_pages` and `nan_canonicalization: true` inside `ID-PCAP-v1` `runtime_profile`**: Without a fixed `max_memory_pages` ceiling and NaN canonicalization, an `L1`/`L2` kernel can diverge silently between a 64 GiB workstation and a constrained node on `memory.grow` or float edge cases. Treat any mismatch in `runtime_profile` as a replay-environment incompatibility rather than a silent cache hit.
- **G2 — Preserve SLSA v1.0's `externalParameters` vs. `resolvedDependencies` split in `ID-PCAP-v1`**: Mark every `L6` gatherer-captured input slot with its provenance digest and visibility classification (public vs. redacted) while keeping `kernel` (`module_cid`, `compiler_blake3`, `platform_tree_hash`) strictly separate, so verifiers can audit replay integrity without needing access to redacted secrets.
- **G3 — Apply Nix CA-style early cutoff across `L6` multi-phase pipelines using fuel-monotone cache keys**: Key `L1`/`L2` phase memoization on `(module_cid, input_bundle_cid, dep_closure_cid, runtime_profile_id, salt)` and record `fuel_spent` in the cached value rather than the key, enabling early cutoff whenever a re-run gatherer produces identical `input_bundle_cid` bytes and allowing higher-fuel callers to reuse lower-fuel results.

## 5. Verified Primary Sources

- Reproducible Builds — Definition: <https://reproducible-builds.org/docs/definition/>
- Reproducible Builds — `SOURCE_DATE_EPOCH` Specification: <https://reproducible-builds.org/docs/source-date-epoch/>
- Eelco Dolstra (2006), _The Purely Functional Software Deployment Model_ (PhD Thesis): <https://edolstra.github.io/pubs/phd-thesis.pdf>
- Nix RFC 0062 — Content-Addressed Paths: <https://github.com/NixOS/rfcs/blob/master/rfcs/0062-content-addressed-paths.md>
- Bazel Remote Execution API (`bazelbuild/remote-apis`): <https://github.com/bazelbuild/remote-apis>
- SLSA Provenance v1.0 Specification: <https://slsa.dev/spec/v1.0/provenance>
- WebAssembly Core Specification — Implementation Notes: <https://webassembly.github.io/spec/core/appendix/implementation.html>
