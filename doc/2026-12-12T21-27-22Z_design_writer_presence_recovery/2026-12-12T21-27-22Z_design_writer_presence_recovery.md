# Durable writer presence recovery (#24393)

Lane: oc-code-08. Scope: the writer-open/replication seam in `id-worlds`.

## Problem and contract

Writer restore synthesizes `players/left` inputs for participants whose sessions
ended with the process. Replica restore intentionally preserves journaled
presence. Previously the writer's synthetic inputs changed its program state
without changing its durable replication cursor.

The candidate repair exposes those synthetic events in
`RestoredWorld::recovery_events`. `world_store::open_world_inner` appends them as
ordinary `JournalEntry::System` entries under a fresh append stamp and syncs
before spawning the writer actor. Replica restore never creates recovery events.
This uses existing journal kinds and existing header bump behavior; no wire format
or signature validation is changed.

## Safety choices

- A recovery append failure refuses startup; the changed program cannot serve at
  the old cursor. Relaxed journal ack modes still sync at this startup boundary.
- The write lease and replay barrier also fence recovery mutations. Those
  checks run before any startup repair append; a fenced writer refuses opening
  rather than leaving an unrelated pending-intent append behind.
- Appended leaves are replayed normally on the next open, so cleanup does not
  repeat. A partially written batch is repaired by the existing journal-open
  logic; only participants still present get new leaves.
- With a pending private function intent, its recovered system input precedes
  presence cleanup, matching program replay order. The private checkpoint cursor
  is captured only after both kinds of startup repair are durable.

## Verified when

The participant-present snapshot/restart/resync regression advances the verified
cursor and contains the leave; a second restart leaves journal bytes unchanged.
The store regression checks recovery is already durable when open returns.
A generated participant-set property checks writer/replica replay equivalence and
idempotency after the reported leaves are journaled.

These checks are not yet executed: the initial Fleet handle
`fp_ed5ffb87eab66ae23ed470614b42da71` is queued without a run ID. The first test
fixture was corrected to subscribe to `players`; an empty program does not emit
presence inputs. Program-record parity with a real installed presence-aware Wasm
module remains an additional acceptance proof, not something established by an
empty-program test.

## References

- [Issue #24393](https://github.com/developing-today/code/issues/24393)
- `crates/id-worlds/src/world/core.rs`: writer and replica restore.
- `crates/id-worlds/src/world_store.rs`: durable writer startup.
- `crates/id-worlds/src/world_replication_net.rs`: restart/resync regression.
