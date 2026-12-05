# REL-09 — Last-activity gates, duplicate webhook, post-completion policy

- Created: 2026-11-30 · Lane: 0607-I (charlie ADVANCE) · Issue: developing-today/code#9519
- Design parent: #9209 (lease/outbox/completion scope) · Status: V3 proposal — design only, not an authorization to implement.
- Requirement IDs (allocated by #9519): C-R005, C-R007, C-R009, C-R107, C-R108, C-R110, C-R140, C-R141, C-R143, C-R144, C-R145, C-R146, C-R147, C-R148, C-R150, H-R001, H-R015, H-R016, H-R017, H-R024, H-R031, O-R023, O-R025, O-R027, O-R032, O-R034, O-R035, O-R050, O-R052, P-R001, P-R007, P-R009, P-R011, P-R021, P-R022, P-R023, P-R025, P-R027, P-R029, P-R033, P-R036, P-R038, P-R040. Full per-occurrence trace: `census/requirements-crosswalk.jsonl` in the #9209 design directory (PR #9225).

## 1. Problem

The pm-orchestration reconciler merges observed state into desired state. Three
edge behaviours decide whether that merge is safe:

1. **Last-activity gates** — a completion/lease decision taken from a stale
   snapshot can close work that is still active.
2. **Duplicate webhook delivery** — GitHub (and every other producer) delivers
   at-least-once; the same event can arrive twice, out of order, or after the
   entity it describes has completed.
3. **Post-completion policy** — events and mutations that arrive after an item
   reaches a terminal state must neither resurrect it silently nor be dropped
   silently.

## 2. Definitions

- **Activity watermark** `W(entity)`: the greatest `(source_ts, source_seq)`
  pair the reconciler has _applied_ for an entity, where `source_ts` is the
  producer's event timestamp and `source_seq` is a per-producer monotonic
  sequence when one exists (delivery GUID order is not a sequence; see §4).
- **Invalidating activity**: any applied event that changes an entity's
  decision-relevant fields after a gate snapshot was taken. Classes:
  - A1 state transitions (open/close/reopen, label/assignee changes that alter routing),
  - A2 lease events (acquire, heartbeat, release, expiry),
  - A3 content mutations (body/comment edits that change acceptance criteria or blockers),
  - A4 external signals (webhook redeliveries with a _newer_ payload hash).
    Pure reads, reactions, and duplicate deliveries with an identical payload
    hash are **not** invalidating.
- **Gate snapshot** `G(entity) = (W, lease_holder, lease_expiry, status)` taken
  atomically from the authority store at decision time.

## 3. Last-activity gate semantics

- A completion or lease-revocation decision MUST re-read `G(entity)`
  immediately before committing and MUST abort if `W` advanced past the
  snapshot's watermark or the lease holder changed. The compare-and-swap is on
  `(entity_id, W, status)`; a failed CAS is a _stale decision_, logged and
  re-queued, never retried blindly.
- **Refresh→merge residual race**: between the final refresh and the merge
  commit there is an irreducible window. The design bounds it rather than
  pretending to eliminate it: the merge commit re-validates the watermark
  inside the same store transaction as the state write, so the window is the
  transaction itself. Any invalidating activity that lands after commit is
  handled by §5 (post-completion policy), not by widening the gate.
- Gate failures are first-class outcomes with a reason code
  (`stale-watermark`, `lease-moved`, `status-moved`), counted separately from
  errors; a rising stale-decision rate is an observability signal, not a fault.

## 4. Duplicate webhook delivery

- **Dedupe key**: `(producer, delivery_id)` when the producer supplies a
  stable delivery id; otherwise `(producer, entity_id, payload_hash)`.
  Payload hash is over the canonicalised event body, not raw bytes.
- **Dedupe store**: the existing authority store (per REL-04's outbox design);
  a delivery is recorded in the same transaction that applies its effects, so
  "applied but not recorded" and "recorded but not applied" are both
  impossible. Retention: dedupe records live at least as long as the
  producer's maximum redelivery window (GitHub: 8 days manual redelivery is
  unbounded in practice — retain 30 days, then compact to payload-hash-only
  tombstones).
- **Out-of-order**: an event whose `(source_ts, source_seq)` is below
  `W(entity)` and whose payload hash differs from the applied event at that
  position is a _conflict_, not a duplicate: it is journalled and surfaced to
  the reconciler as A4 activity; it never overwrites newer applied state.
- Redelivery of an already-applied event is a no-op that returns the original
  application result (idempotent receiver), satisfying C-R140/C-R145-class
  at-least-once requirements without exactly-once transport assumptions.

## 5. Post-completion policy

Terminal states are `completed`, `cancelled`, `superseded`. After an entity
reaches a terminal state:

- **Late duplicates** (dedupe hit): no-op, as §4.
- **Late new activity** (A1–A4 with a newer watermark): does NOT mutate the
  terminal entity. It creates a _post-completion journal entry_ linked to the
  entity, and:
  - A1 reopen-class activity files/follows a reopen proposal (a new issue or a
    status proposal on the existing one) — resurrection is always an explicit,
    attributable act, never a side effect of delivery order.
  - A2 lease events against a terminal entity are rejected with
    `entity-terminal` and journalled (a live lease holder on a completed item
    is a defect signal).
  - A3/A4 are journalled and included in the next reconciliation report.
- **Watermark still advances** for journalled post-completion activity, so a
  later explicit reopen starts from the true last-activity position.
- Nothing post-completion is dropped silently: every late event has exactly
  one of {applied-before-terminal (impossible by construction), dedupe no-op,
  journal entry} as its recorded outcome.

## 6. Invariants (test oracles)

1. _No stale completion_: if invalidating activity is applied between gate
   snapshot and commit, the commit does not land. Oracle: interleaving test
   injecting A1–A4 at each point of the decision path; expected = CAS abort
   with the matching reason code.
2. _Duplicate safety_: applying the same delivery twice yields the same store
   state as applying it once. Oracle: property test over generated event
   streams with duplication/reordering; expected = state equality after
   dedupe, journal equality modulo dedupe no-ops.
3. _Terminal monotonicity_: no delivery sequence moves an entity out of a
   terminal state. Oracle: model-based test over the state machine; expected =
   terminal states absorbing for all A1–A4 inputs, with journal entries for
   each non-duplicate late event.
4. _No silent loss_: every received delivery has exactly one recorded outcome.
   Oracle: delivery/outcome ledger reconciliation count in the property tests
   above.

## 7. Non-goals and open questions

- Not an implementation authorization (per #9519's V3-proposal framing);
  implementation is a separately scoped issue after #9225's prerequisites.
- Open: whether `source_seq` exists for non-GitHub producers; if absent, the
  watermark degrades to `(source_ts, payload_hash)` ordering with conflicts
  journalled per §4 — acceptable for the design, flagged for the
  implementation slice.
- Open: dedupe tombstone compaction interval vs. GitHub manual redelivery —
  30 days proposed; confirm against observed redelivery behaviour.
