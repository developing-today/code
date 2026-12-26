# Track A Supplement (A91-A93): Two-Phase Commit (2PC), Three-Phase Commit (3PC) & Presumed Abort

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track A (Distributed Systems & Consensus) -- `A91`, `A92`, `A93`
- **Created**: 2026-12-12T16:50:00Z

## 1. Scope & Motivation

Atomic Commit Protocols (ACPs) ensure that a distributed transaction spanning
multiple resource managers either commits at every participant or aborts at
every participant. Classical Two-Phase Commit (2PC) guarantees atomicity across
crash failures, but introduces a coordinator blocking window and synchronous
write-ahead log (WAL) overhead that motivated both Three-Phase Commit (3PC) and
the IBM R* Presumed Abort / Presumed Commit optimizations.

## 2. Two-Phase Commit (2PC) Protocol & Blocking Failure Window (`A91`)

| Phase                                  | Coordinator Action                                                                                                                       | Participant Action & Durability Requirement                                                                                                             |
| -------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Phase 1: Prepare (Voting)**          | Sends `Prepare` to all participants                                                                                                      | Executes local validation, acquires locks, force-writes a `Prepare` record to its WAL, and replies `Vote Yes` (or aborts locally and replies `Vote No`) |
| **Phase 2: Decision (Commit / Abort)** | If all vote `Yes`, force-writes `Commit` to WAL and sends `Commit`; if any votes `No`, decides `Abort` and sends `Abort` to `Yes` voters | Force-writes the decision, releases transaction locks, and returns `Ack` to the coordinator                                                             |

- **The Uncertainty (Blocking) Window**: Once a participant has force-written
  `Prepare` and sent `Vote Yes`, it enters the _in-doubt_ (prepared) state. It
  can neither commit nor abort unilaterally. If the coordinator crashes before
  delivering the decision, every prepared participant must **block** -- holding
  locks indefinitely -- until the coordinator recovers and reads its decision
  log.

## 3. Three-Phase Commit (3PC) & Partition Limitations (`A92`)

- **Adding a Pre-Commit Phase**: 3PC splits Phase 2 into `Pre-Commit` and
  `Do-Commit` and introduces timeouts so that no participant can be in the
  `Commit` state while another participant has not yet heard `Pre-Commit`.
- **Non-Blocking Under Fail-Stop Only**: In a synchronous network with
  crash-only (fail-stop) failures and no network partitions, surviving
  participants can elect a new coordinator and safely terminate without
  blocking.
- **Unsafe Under Network Partitions**: In asynchronous networks where
  partitions are indistinguishable from slow nodes, 3PC loses atomicity: one
  side of a partition can time out and commit after `Pre-Commit` while the
  isolated side aborts. Production systems therefore avoid 3PC and instead
  replicate the 2PC coordinator state via Raft or Paxos.

## 4. Presumed Abort (PrA) vs Presumed Commit (PrC) -- Mohan, Lindsay & Obermarck 1986 (`A93`)

Introduced for the IBM R* distributed database to reduce forced WAL writes and
`Ack` messages in the common path:

- **Presumed Abort (PrA)**:
  - If an in-doubt participant queries the coordinator after a crash and the
    coordinator has **no log record** for the transaction, the coordinator
    replies `Abort` by presumption.
  - Consequence: On the abort path, the coordinator need not force-write an
    `Abort` log record and participants need not send `Ack` for aborts;
    read-only participants can also optimize out Phase 2 entirely.
- **Presumed Commit (PrC)**:
  - Missing coordinator log state is interpreted as `Commit` on inquiry.
  - To prevent a pre-decision crash from being misread as a commit, the
    coordinator must force-write a _collecting_ (commit initiation) record
    before sending `Prepare`, which eliminates the forced `Commit` log write
    and commit `Ack` on the happy path at the cost of an extra forced write on
    every transaction initiation.

## 5. Primary References

- CMU 15-721 (Fall 2024) -- Consensus on Transaction Commit (2PC, PrA, PrC; citing Mohan, Lindsay, Obermarck, ACM TODS 1986):
  https://www.cs.cmu.edu/~15721-f24/slides/12-CommitProtocol.pdf
- ResearchGate -- Two-Phase Commit Protocol Analysis (2PC, 3PC, PrA, PrC):
  https://www.researchgate.net/publication/275155037_Two-Phase_Commit
  | Phase | Coordinator Action | Participant Action & Durability Requirement |
  | --- | --- | --- |
  | **Phase 1: Prepare (Voting)** | Sends `Prepare` to all participants | Executes local validation, acquires locks, force-writes a `Prepare` record to its WAL, and replies `Vote Yes` (or aborts locally and replies `Vote No`) |
  | **Phase 2: Decision (Commit / Abort)** | If all vote `Yes`, force-writes `Commit` to WAL and sends `Commit`; if any votes `No`, decides `Abort` and sends `Abort` to `Yes` voters | Force-writes the decision, releases transaction locks, and returns `Ack` to the coordinator |
  `Prepare` and sent `Vote Yes`, it enters the _in-doubt_ (prepared) state. It
  coordinator must force-write a _collecting_ (commit initiation) record
