# `rkyv` 0.8 vs `postcard` & `zerocopy` for `id` Snapshots and ROC Arcade State (Starter Draft)

- **Slug**: `rkyv-08-vs-postcard-and-zerocopy-for-id-and-roc-arcade-starter`
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r1` (starter draft — queued for `r2` benchmark)
- **Created**: `2026-12-23`
- **Next Refresh**: `2027-02-01`
- **Parent Epic**: `Refs #20785`
- **Related Articles**:
  - [`rkyv` 0.8.x & `bytecheck` Zero-Copy Deserialization](./rkyv-08-and-bytecheck-2025-2026-zero-copy-deserialization-rancor-alignment-and-wasm-2026.md)
  - [Kani Rust Verifier & Formal Verification](./kani-rust-verifier-ase-2026-cbmc-contracts-loop-invariants-and-std-verification-2026.md)
  - [Google Highway 1.4.0 Portable SIMD & `wasm128`](./google-highway-140-length-agnostic-simd-runtime-dispatch-and-wasm128-2026.md)

## Research Questions for `r2`

1. **Access vs. Decode Latency**: Benchmark `rkyv 0.8.18` (`access` with `bytecheck 0.8.3`) vs. `postcard` vs. `zerocopy 0.8.63` on 10 KB–10 MB `id` index snapshots and ROC Arcade asset banks.
2. **Alignment & Versioning Envelope**: Define a standard 16-byte aligned envelope header for persisted `rkyv` blobs so schema migrations fail safely without panics.
3. **Wasm & Android Footprint**: Measure `.wasm` code-size impact of `rkyv_derive` + `bytecheck` compared to `postcard`.
