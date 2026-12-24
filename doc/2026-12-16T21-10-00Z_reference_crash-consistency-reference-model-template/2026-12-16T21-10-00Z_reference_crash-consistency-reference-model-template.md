# Reference — crash-consistency reference-model template for local storage engines (#26411)

- Date: 2026-12-16 (lane 4)
- Issue: developing-today/code#26411 — "Crash-consistency reference-model
  template from ShardStore three-lens decomposition".
- Source: Bornholt et al., _Using Lightweight Formal Methods to Validate a
  Key-Value Storage Node in Amazon S3_ (SOSP 2021). The paper checks
  ShardStore against an executable reference model through three lenses:
  sequential equivalence, crash consistency (persistence and forward
  progress), and concurrency (linearizability, checked with the Shuttle
  and Loom model checkers).
- Refs #21513, #18437, #20785.

## Intent

Give every first-party local storage engine in this repo one checklist
for showing it is correct. The checklist states what must be checked
under each of the three lenses and what evidence counts. It is then
applied to the id event store (`pkgs/id/crates/id-events/src/event_store/`),
which already has most of the crash lens, so the gaps are specific.

## The template

An engine is **covered** when each numbered check below either has
evidence (a named test, gate or invariant) or a written reason it does
not apply. Copy this section into the engine's design record and fill in
the right-hand side.

### The reference model (shared by all three lenses)

- **M-1 An executable model exists.** A small, obviously-correct
  in-memory implementation of the engine's public operations, such as a
  `BTreeMap`. It is written as code, lives in the same crate or test
  tree, and models observable behaviour only: return values and reads,
  never internal layout. _Evidence:_ the model's path.
- **M-2 The model is the specification.** When the engine and the model
  disagree, the fix goes in whichever is wrong, and the model's
  behaviour is what reviewers read. A doc comment on the model says so.
  _Evidence:_ the comment, and every behaviour change PR touching both.
- **M-3 Operations are enumerable.** A generator produces random
  sequences of the engine's public operations with biased arguments:
  repeated keys, boundary sizes, empty values, and the engine's own
  edge cases. _Evidence:_ the generator's path.

### Lens 1 — sequential equivalence

- **S-1 Conformance.** For random operation sequences, every return
  value of the engine equals the model's, and a full read after the
  sequence matches. Run with property-based testing (`proptest` is
  already a dev-dependency of the id crates) and shrink failures.
  _Evidence:_ the property test and its case count.
- **S-2 Invariant oracle after every step.** The engine exposes an
  internal-consistency check (indexes agree with primary rows, counters
  match contents), and the conformance test calls it after each
  operation, not only at the end. _Evidence:_ the check's name and the
  test that calls it.
- **S-3 Alternate paths agree.** Where the engine has two routes to the
  same state (a batch path and a per-item path, two backends, a cache
  and a cold read), a differential test runs both on the same sequence
  and compares results and state. _Evidence:_ each differential test.
- **S-4 Failures are clean.** Injected I/O errors (a failed write, a
  failed sync) either leave the state the model has before the operation
  or surface an error the caller must handle. They never produce a state
  the model cannot reach. _Evidence:_ a fault-injecting backend test.
- **S-5 Format round-trips.** Every serialized record round-trips, and
  the decoder fuzzes clean (no panic and no silent acceptance of corrupt
  bytes). _Evidence:_ round-trip tests and a fuzz or corpus target.

### Lens 2 — crash consistency

Crash states are produced by a simulated disk that, at a cut, keeps any
subset of unsynced writes allowed by the device model: drop all, keep
all, random subsets, reordered writes, and torn writes at byte and sector
granularity. Directory operations since the last directory sync are
pending, so every subset of them is a possible disk.

- **C-1 Persistence.** An operation the engine acknowledged as durable
  (it returned success after its commit or sync) is present after any
  crash at any later point. _Evidence:_ a crash sweep whose oracle is
  "the reopened state is the model after every acknowledged operation,
  optionally plus the one in flight".
- **C-2 Atomicity.** The reopened state equals the model at some prefix
  of the operation sequence (acknowledged prefix, or that plus the
  in-flight operation). A state matching no prefix, such as half a batch,
  fails. _Evidence:_ the sweep's verdict classes.
- **C-3 Forward progress.** After a crash and reopen, the engine accepts
  new operations, those operations survive a clean reopen, and the
  invariant oracle (S-2) passes. A recovered engine that opens but cannot
  commit fails. _Evidence:_ the post-recovery step of the sweep.
- **C-4 Creation is crash-safe.** First creation, before any
  acknowledged operation, never leaves a file the engine refuses to open
  forever. Build under a temporary name, sync, rename, and sync the
  directory. _Evidence:_ a sweep over creation's own storage calls.
- **C-5 The oracle can fail.** A control run with a deliberately broken
  durability primitive (a sync that lies, or creation in place) must fail
  the sweep. Without it, a green sweep proves nothing. _Evidence:_ the
  control test.
- **C-6 Coverage is exhaustive somewhere.** A sampled sweep runs on
  every test run. A full sweep (every storage call times every survival
  policy) runs in a named gate, and failures found by it are kept as a
  replayed corpus. _Evidence:_ the gate's name and the corpus path.

### Lens 3 — concurrency

- **L-1 State the concurrency contract.** Name what may run at once
  (shared readers, exclusive writer, interior caches mutated under a
  shared borrow, background compaction) and what each guarantees.
  _Evidence:_ a module doc paragraph.
- **L-2 Linearizability against the model.** A harness runs concurrent
  operations, records each call's invocation and response, and checks
  that some sequential order consistent with real time produces those
  responses on the model. Drive the schedule with a randomized model
  checker (Shuttle-style PCT, or Loom for small primitives) so failures
  replay from a seed. _Evidence:_ the harness and the seeds checked.
- **L-3 Interior mutability is covered.** Every `Mutex`, `RwLock`,
  atomic or cache reached through a shared reference is exercised by
  L-2, or has a written argument for why a single lock makes it
  trivially linearizable. _Evidence:_ the list, ticked.
- **L-4 Poisoning and cancellation.** A panic or cancelled task while a
  lock is held leaves the engine either usable with model-consistent
  state or reporting a typed error. It never leaves silently wrong
  state. _Evidence:_ a test that panics inside the lock.

## Applied: the id event store

The event store keeps verified events, applied chain state, fork proofs,
the waiting pool and indexes in one redb file
(`pkgs/id/crates/id-events/src/event_store/mod.rs`). Runtime access goes
through `SharedEventStore` (`pkgs/id/crates/id-store/src/store_traits.rs`):
an `Arc<RwLock<EventStore>>`, with readers under the read lock and ingest
under the write lock. `EventStore` itself holds two interior
`Mutex` caches: `roster_cache` and `stored_event_cache`.

| Check                   | Status  | Evidence or gap                                                                                                                                                                                                                                                                    |
| ----------------------- | ------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| M-1 model               | **Gap** | No independent in-memory model of chains, forks and waiting. Tests compare the engine with itself (S-3) or with `check_invariants`.                                                                                                                                                |
| M-2 spec                | **Gap** | Follows from M-1.                                                                                                                                                                                                                                                                  |
| M-3 generator           | Partial | `scenario(seed)` in `event_store/ingest.rs` generates arrival orders, forks, duplicates and `after` hashes.                                                                                                                                                                        |
| S-1 conformance         | **Gap** | Needs M-1.                                                                                                                                                                                                                                                                         |
| S-2 invariant oracle    | Met     | `EventStore::check_invariants`, called after ingest in the crash sweep (`pkgs/id/tests/crash/store.rs`) and in compaction tests.                                                                                                                                                   |
| S-3 alternate paths     | Met     | Batch vs per-event ingest proptest (`test_a_batch_decides_and_stores_what_per_event_ingest_does`); native redb vs tenant (Turso) backend oracles in `event_store/persistence_tests.rs`.                                                                                            |
| S-4 clean failures      | Met     | `persistence_tests.rs` partial-helper rollback, failed or uncertain commit and baton tests.                                                                                                                                                                                        |
| S-5 format              | Partial | Event decode goes through `chain::decode`. Whether the store's row encodings have a fuzz or corpus target was not checked here.                                                                                                                                                    |
| C-1 persistence         | Met     | `ingest_survives_every_sampled_crash_point`, and the full `ingest_survives_every_crash_point`, in `tests/crash/store.rs`.                                                                                                                                                          |
| C-2 atomicity           | Met     | `harness::Verdict` separates acknowledged, in-flight, older-prefix and no-prefix outcomes (`tests/crash/harness.rs`).                                                                                                                                                              |
| C-3 forward progress    | Met     | The verdict that fails when a commit after recovery fails or a clean reopen loses state.                                                                                                                                                                                           |
| C-4 creation            | Met     | Temp-name, sync, rename, directory-sync creation; its sweep is in `tests/crash/store.rs`.                                                                                                                                                                                          |
| C-5 control             | Met     | Lying-sync control and the in-place creation control (`tests/crash/main.rs`, `store.rs`).                                                                                                                                                                                          |
| C-6 exhaustive gate     | Met     | `just crash-gate` in `pkgs/id/justfile`, split across PR-gate recipes (#551) and guarded by `.github/scripts/check-crash-gate-coverage.sh`; corpus at `tests/crash/corpus.tsv`.                                                                                                    |
| L-1 contract            | Partial | `SharedEventStore` documents read and write locking. The two interior caches have no stated contract.                                                                                                                                                                              |
| L-2 linearizability     | **Gap** | No concurrent-history test. The repo has no Shuttle or Loom dependency today.                                                                                                                                                                                                      |
| L-3 interior mutability | **Gap** | `roster_cache` and `stored_event_cache` are mutated under the read lock by concurrent readers. A short argument (each cache is a pure memo of committed rows, and every writer invalidates it under the write lock) would discharge this. No test or comment currently records it. |
| L-4 poisoning           | Met     | `LocalEvents::read_store` and `write_store` report a poisoned lock as an error.                                                                                                                                                                                                    |

### What the gaps cost and the order to close them

1. **L-3 argument (small).** Write the memo-and-invalidate argument as a
   doc comment on the two caches, and add one test: interleave reads that
   fill the caches with a write that changes a roster, then assert that
   later reads see the write. This needs no new dependency.
2. **M-1 and S-1 (medium).** Add a model of the ingest decision:
   per-author applied prefix, frozen-at-fork, waiting-on-dependency and
   release. Drive it and the store from `scenario(seed)`. This is the
   largest correctness gain, because today a bug that both ingest paths
   share is invisible to S-3.
3. **L-2 (larger).** A linearizability harness would need a
   model-checking dependency added through `pkgs/id/nix-common.nix`
   (pkgs/id `AGENTS.md`). Weigh it after item 1, because with one
   `RwLock` the only non-trivial concurrency is the caches.

### Other local engines this template should be applied to next

These first-party paths make their own durability decisions (they call
`sync_all` or `sync_data` directly). Each should get this table in its
own design record:

- `pkgs/id/crates/id-core/src/durable_write.rs`: atomic small-file
  replacement (C-1 to C-5 only; there are no concurrent writers).
- `pkgs/id/crates/id-events/src/local_claims.rs`.
- `pkgs/id/crates/id-store/src/admission.rs` and `default_home_store.rs`.
- `pkgs/id/crates/id-bevy-presenter/src/journal_store.rs`.
- `pkgs/fleet/crates/fleet-kv/src/working.rs` and `backup.rs`.
- `pkgs/fleet/crates/fleet-secrets/src/reconcile/journal.rs`.

The identity store already has its own crash gate (`tests/crash/identity.rs`,
plan step P1.10).

## Plan

1. Land this template and the event-store table, linked from
   `doc/README.md`.
2. Follow-ups: #26883 (cache contract, L-1/L-3) and #26884 (ingest model,
   M-1/S-1). The L-2 linearizability harness is not filed yet: it waits on
   a decision to add a model-checking dependency, so it stays a recorded
   gap here.

## Verified when

- The issue's three acceptance criteria hold. The template names the
  checks per lens (sequential equivalence, crash persistence and forward
  progress, linearizability) and how each is evidenced. It is applied to
  one in-repo engine, the id event store, with each check marked met,
  partial or gap and tied to a named test or path. Checked by reading
  this file against the issue.
- Each "Met" row names a test, gate or function that exists on main at
  the time of writing. Checked by `git grep` for each name before merge.
