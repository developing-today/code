# Guidelines — Byzantine committee sizing (3f + 1) and checkpointing bounds (#24810)

- Date: 2026-12-13 (lane 0637-H, alpha DRIVE)
- Issue: developing-today/code#24810 — "Document Byzantine committee sizing
  (3f + 1) and checkpointing bounds for BFT consensus modules"
- Source: batch 21513-b97, Track A (A127–A129) follow-up suggestion 2, as
  transcribed on the issue. The issue cites a source supplement at
  `doc/20261213060801_research_supplement-pbft-practical-byzantine-fault-tolerance-view-change/README.md`;
  that path does not exist in this repository (verified 2026-12-13, contents
  API 404 and a path search for `pbft` returns no files). These guidelines
  therefore restate the standard PBFT results (Castro & Liskov) for the five
  topics the issue names, in the form a module author in this repo should
  apply them. Refs #21513, #18437, #20785.

## 1. Committee size: N = 3f + 1, quorum 2f + 1

- A committee that must tolerate `f` Byzantine members has **N ≥ 3f + 1**
  members. This is a floor, not a target: below it, two quorums can intersect
  only in Byzantine members and safety is lost.
- A quorum is **2f + 1**. Any two quorums intersect in at least
  `(2f + 1) + (2f + 1) − (3f + 1) = f + 1` members, of which at least one is
  honest — the intersection property every safety argument in a BFT module
  must cite.
- Sizing guidance: pick `f` from the deployment's failure model first, then
  derive N. Common points: f = 1 → N = 4 (minimum viable committee),
  f = 2 → N = 7, f = 3 → N = 10. Committees beyond ~20 members need the
  scaling measures in §2 before they are operable.

## 2. Message amplification is O(N²) — budget for it

- In PBFT's normal case, the primary multicasts PRE-PREPARE (O(N)), then
  every replica multicasts PREPARE and COMMIT: **O(N²) messages per agreed
  request batch**. Doubling committee size roughly quadruples consensus
  traffic.
- Guidelines for modules in this repo:
  - Batch requests; never run one consensus instance per request.
  - Authenticate with MACs on the replica-to-replica fast path where the
    deployment allows it; reserve signatures for client replies,
    checkpoints, and view-change evidence that third parties must verify.
  - Treat measured messages-per-decision as a release metric for any module
    that raises its committee size; an N increase without a batching or
    aggregation change is a performance regression by construction.
  - Prefer threshold/aggregate signatures when a design needs large
    committees, and say so in the module's design record before building.

## 3. Monotonic client timestamps

- Clients timestamp requests; replicas execute a request only when its
  timestamp is newer than the last executed timestamp for that client
  (the low/high water-mark window `h`..`H` bounds accepted timestamps).
- The window advance is tied to checkpoints (§4): when a checkpoint at
  sequence `n` becomes stable, `h` moves to `n` and `H = h + k` for the
  module's chosen window constant. Modules must pick the window from the
  expected request rate, and must reject — not queue — timestamps outside
  the window, so a faulty client's clock cannot stall the committee.

## 4. Checkpoint intervals and bounds

- Every replica emits a checkpoint after every **K** agreed sequence
  numbers (the checkpoint interval). A checkpoint becomes _stable_ when
  **2f + 1** signed checkpoint messages for the same sequence number and
  state digest agree; the stable checkpoint is the proof a lagging or
  recovering replica may trust for state transfer.
- Bounds a module must state explicitly in its design record:
  - **K (interval):** small K bounds recovery work and log retention but
    costs a signed multicast every K requests. PBFT's reference value is
    100; modules here should start at 100 and justify deviations.
  - **Log retention:** keep all messages between the last stable checkpoint
    and `H` (at most the water-mark window, conventionally 2K sequence
    numbers). Nothing older than the stable checkpoint may be required for
    correctness — if it is, the checkpoint is not doing its job.
  - **State-transfer chunking:** a stable checkpoint's state is transferred
    in bounded partitions, each independently digest-checked against the
    checkpoint proof, so a Byzantine sender cannot poison recovery with
    one large undifferentiated blob.

## 5. Proactive recovery windows

- A replica that is merely slow or compromised-but-quiet defeats `f`
  accounting over time, so PBFT pairs checkpoints with **proactive
  recovery**: replicas periodically reboot into a known-good state and
  refresh keys inside a recovery window shorter than the time an adversary
  is assumed to need to compromise `f + 1` replicas.
- Guidelines: the recovery period is a deployment parameter, stated next to
  `f` in the module's design record; recovery reuses the stable-checkpoint
  state-transfer path (§4) — a module must not grow a second, unaudited
  state-sync path for recovery; during its own recovery a replica does not
  vote, and the remaining committee must still field a 2f + 1 quorum of
  non-recovering replicas, which caps how many replicas may recover
  concurrently at any instant (stagger them).

## Applicability

These are defaults for PBFT-style modules in this repo (the ID consensus and
replication work under #18437 / #20785). A module that deviates — different
quorum arithmetic (e.g. flexible or weighted quorums), a non-PBFT protocol
(HotStuff's linear view change changes §2's accounting), or a different
checkpoint cadence — records the deviation and its safety argument in its
own design record, per the documentation protocol.
