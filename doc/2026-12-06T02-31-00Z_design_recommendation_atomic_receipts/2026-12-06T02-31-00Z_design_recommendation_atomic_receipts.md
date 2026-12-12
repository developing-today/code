# Atomic recommendation mutations and receipts (#20317)

A failed legal-hold release currently changes protection before persisting its retry receipt. The identical retry then sees a stale generation; retention may remove the snapshot despite the error.

## Decision

Require `RecordBackend::transaction` with no sequential fallback. Memory executes on a candidate clone and publishes records plus generation counter only on success. Turso executes the entire callback on one SQL transaction; individual writes join it rather than nesting transactions. An ambiguous commit response may still mean committed: retry/reopen resolves using the atomic receipt, never a success receipt without its mutation.

Wrap hold placement/release, comparison create/release, and explicit snapshot deletion (pages, parent and hold included) together with their receipts. Keep replay, authorization and CAS checks inside the boundary. Retention sweep intentionally retains its existing partial-progress contract. Reject receipt-first ordering and compensation because each can create false successes or fail while undoing an unsafe release.

This is a backend API change: custom adapters must supply genuine atomic isolation and rollback. A borrowed backend forwards the same contract so the store can use its existing validation logic within a transaction without duplicating format decisions.

## Verified when

The three-record capacity regression rejects release while retaining the exact prior hold and generation across retry, reopen and sweep. Write-boundary fault tests must show no mutation and no receipt survives a failed transaction, successful retries return the original result, and conflicting key reuse remains rejected. Durable tests exercise the pipeline adapter against SQLite, including receipt insertion failures. Remote done check: `cargo test --locked --manifest-path pkgs/id/Cargo.toml -p id-store --test recommendation_store --test recommendation_store_turso`.

## Prior work

Atlas public-surface search `RecommendationStore legal hold receipt mutation atomic`, query_id `01a2492c-d5c9-7951-8531-18aca5547a64`, had no shareable matches (context ceiling shareable, caller ceiling personal). Live issue #20317 and backend source establish current behavior. Failing-first commit: `18a8daee4a7`; remote handle `fp_c551ec53e761bb648a9aafc5103bfbd6` was queued when implementation began. No local Cargo build/test was run.

---

## 2026-12-06T03-35-00Z Correction: standalone crate done check

The remote done-check command above is superseded: `id-store` is not a package in the `pkgs/id/Cargo.toml` workspace. Use its standalone manifest instead:

```sh
cargo test --locked --manifest-path pkgs/id/crates/id-store/Cargo.toml --test recommendation_store --test recommendation_store_turso
```

The earlier queued Fleet commands used the incorrect workspace manifest and cannot establish the requested test result. An independent reviewer reported successful compilation using the standalone manifest and is running the compiled test binaries; this worker has not duplicated those local tests. Dispatch the corrected command against the pushed correction commit and report submission separately from terminal results.
