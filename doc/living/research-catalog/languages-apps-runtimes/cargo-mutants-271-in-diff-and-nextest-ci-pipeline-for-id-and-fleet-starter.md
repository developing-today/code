# `cargo-mutants` 27.1 `--in-diff` + `cargo-nextest` CI Pipeline for `id` & `Fleet` (Starter Draft)

- **Slug**: `cargo-mutants-271-in-diff-and-nextest-ci-pipeline-for-id-and-fleet-starter`
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r1` (starter draft — queued for `r2` CI pilot)
- **Created**: `2026-12-23`
- **Next Refresh**: `2027-02-01`
- **Parent Epic**: `Refs #20785`
- **Related Articles**:
  - [`cargo-mutants` 25.3–27.1.0 Deterministic Mutation Testing, `--in-diff` & Reflinks](./cargo-mutants-25-to-27-2025-2026-rust-mutation-testing-in-diff-reflinks-and-sharding-2026.md)
  - [`cargo-nextest` 0.9.150–0.9.152 & `RUSTSEC-2026-0412`](./cargo-nextest-09152-process-isolation-record-replay-perfetto-and-rustsec-2026-0412-2026.md)
  - [Kani Rust Verifier & Formal Verification](./kani-rust-verifier-ase-2026-cbmc-contracts-loop-invariants-and-std-verification-2026.md)

## Research Questions for `r2`

1. **PR Latency Budget**: Measure wall-clock time of `cargo mutants --in-diff --test-tool=nextest` on a typical `id` AuthZ or sync-protocol PR.
2. **Nightly Sharded Sweep**: Design a sliced-sharding (`--sharding=slice`) nightly run on Btrfs/XFS homelab builders leveraging `26.0.0` reflink tree copies.
3. **Skip Policy**: Establish minimal `#[mutants::skip]` guidelines for logging/display boilerplate so missed-mutant alerts stay high-signal.
