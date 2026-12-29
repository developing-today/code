# Research Supplement: Paxos Made Live -- Master Leases, Snapshots & Disk Corruption Recovery

- **Batch**: `21513-b104` (`offset-producer-seat`)
- **Track / Cells**: Track A (`A136`-`A138`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the production consensus engineering lessons from [Chandra, Griesemer & Redstone (PODC 2007): Paxos Made Live -- An Engineering Perspective](https://www.read.seas.harvard.edu/~kohler/class/08w-dsi/chandra07paxos.pdf) and its [Papers We Love summary](https://paperswelove.org/papers/paxos-made-live-an-engineering-perspective-5323e301/), documenting how Google bridged the gap between textbook Paxos and a fault-tolerant replicated database for Chubby.

## 2. Primary Specification & Grounded Mechanics

### 2.1 Master Leases & Epoch Numbers

- **Master Leases**: Serving linearizable reads through full Paxos rounds adds unnecessary quorum latency. By granting the master a time-bounded **master lease** (renewed periodically via Paxos) during which other replicas promise not to elect a new master, the master can serve consistent reads locally without a quorum round-trip.
- **Epoch Numbers**: Every master election increments a monotonically increasing epoch number carried on client/replica messages, preventing stale requests from a deposed master from being misapplied after a leadership transition.

### 2.2 Three-Phase Non-Blocking Snapshots & Group Membership

- **Decoupled Three-Phase Snapshotting**: Freezing a replica's Paxos log while writing a large database snapshot stalls availability. Paxos Made Live splits snapshotting into three phases: (1) the application requests a **snapshot handle** recording the current Paxos instance number and group membership at that point, (2) the application writes its snapshot asynchronously while the log continues advancing, and (3) the replica truncates the log prefix once the snapshot completes.
- **Disk Corruption Recovery**: A replica whose local disk is corrupted can violate Paxos's promise invariant if it restarts with an empty log and votes as a normal member. The paper treats a disk-wiped replica as a **non-voting catch-up learner** until it observes a full consensus instance committed after its restart, proving it cannot contradict prior promises it forgot.

## 3. Architecture & Operational Guardrails

| Hazard                                            | Root Cause                                                                                                  | Guardrail                                                                                                                 |
| ------------------------------------------------- | ----------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------- |
| Corrupted/wiped replica causes split-brain commit | Restarting a replica with an empty local log and immediately allowing it to participate in Phase 1/2 voting | Force disk-wiped replicas into non-voting recovery until they catch up past a newly committed instance                    |
| Tail-latency spikes during log compaction         | Pausing log execution while serializing a full state-machine snapshot to disk                               | Use handle-based asynchronous snapshots (record instance + membership handle, write snapshot concurrently, then truncate) |
| Subtle protocol bugs survive unit tests           | Non-deterministic network/crash schedules hide rare interleavings                                           | Run deterministic simulation and runtime consistency checks (e.g., periodic state checksums across replicas)              |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Paxos Made Live -- An Engineering Perspective (Chandra, Griesemer, Redstone, PODC 2007)](https://www.read.seas.harvard.edu/~kohler/class/08w-dsi/chandra07paxos.pdf)
- [Paxos Made Live -- Papers We Love Overview](https://paperswelove.org/papers/paxos-made-live-an-engineering-perspective-5323e301/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Corrupted/wiped replica causes split-brain commit | Restarting a replica with an empty local log and immediately allowing it to participate in Phase 1/2 voting | Force disk-wiped replicas into non-voting recovery until they catch up past a newly committed instance |
  | Tail-latency spikes during log compaction | Pausing log execution while serializing a full state-machine snapshot to disk | Use handle-based asynchronous snapshots (record instance + membership handle, write snapshot concurrently, then truncate) |
  | Subtle protocol bugs survive unit tests | Non-deterministic network/crash schedules hide rare interleavings | Run deterministic simulation and runtime consistency checks (e.g., periodic state checksums across replicas) |
