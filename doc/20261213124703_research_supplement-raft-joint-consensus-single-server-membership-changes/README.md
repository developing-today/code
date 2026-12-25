# Research Supplement: Raft Cluster Membership Changes -- Joint Consensus (`C_old,new`) vs Single-Server Changes

- **Batch**: `21513-b110` (`offset-producer-seat`)
- **Track / Cells**: Track A (`A145`-`A147`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes safe dynamic cluster reconfiguration in Raft -- why direct `C_old -> C_new` switches break safety, how two-phase **Joint Consensus** (`C_old,new`) preserves quorum intersection, and how **Single-Server Membership Changes** simplify reconfiguration -- grounded in [Raft in Practice -- Meridian Space](https://rustycloud.org/distributed_systems_track/module-03-consensus/lesson-03-raft-in-practice.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Why Naive `C_old -> C_new` Reconfiguration Fails

Switching servers directly from an old configuration `C_old` to a new configuration `C_new` is unsafe because nodes switch at different times. During the transition window, two disjoint majorities can form simultaneously -- one majority from `C_old` and an independent majority from `C_new` -- allowing two leaders to be elected in the same term and violating Raft's Election Safety invariant.

### 2.2 Two-Phase Joint Consensus (`C_old,new`)

Joint Consensus transitions through an explicit overlapping configuration `C_old,new`:

1. **Phase 1 (`C_old,new`)**: The leader appends and commits a special log entry for `C_old,new`. While `C_old,new` is active, **every** leader election and log commit requires a majority of `C_old` **AND** a majority of `C_new`. Neither configuration can make unilateral decisions.
2. **Phase 2 (`C_new`)**: Only after `C_old,new` is committed does the leader propose and commit `C_new` alone. Once `C_new` is committed, servers in `C_old` that are absent from `C_new` can safely be shut down and removed.

### 2.3 Single-Server Membership Changes (Simpler Alternative)

Ongaro's subsequent refinement restricts each configuration change to **adding or removing at most one server at a time**:

- Because adding or removing a single node guarantees that any majority of `C_old` overlaps with any majority of `C_new`, single-server changes preserve quorum intersection in a single log entry without an explicit `C_old,new` phase.
- Multi-node replacements are decomposed into a sequence of single-server transitions (each waiting for the previous configuration entry to commit before proposing the next).

## 3. Architecture & Operational Guardrails

| Hazard                                                                   | Root Cause                                                                  | Guardrail                                                                                                                          |
| ------------------------------------------------------------------------ | --------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------- |
| Split-brain dual leaders during cluster resize                           | Applying multi-node membership changes directly without quorum overlap      | Use Joint Consensus (`C_old,new`) or strictly serialize single-server changes, never overlapping uncommitted configuration entries |
| Elevated commit latency or temporary availability dip during `C_old,new` | Joint Consensus requires simultaneous quorums from both `C_old` and `C_new` | Catch up new nodes as non-voting learners before promoting them into voting membership so `C_new` quorum is immediately healthy    |
| Stepping down prematurely on leader removal                              | Leader not present in `C_new` abdicates before `C_new` commits              | Keep the outgoing leader driving replication until `C_new` is committed, then step down                                            |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Raft in Practice -- Meridian Space](https://rustycloud.org/distributed_systems_track/module-03-consensus/lesson-03-raft-in-practice.html)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Split-brain dual leaders during cluster resize | Applying multi-node membership changes directly without quorum overlap | Use Joint Consensus (`C_old,new`) or strictly serialize single-server changes, never overlapping uncommitted configuration entries |
  | Elevated commit latency or temporary availability dip during `C_old,new` | Joint Consensus requires simultaneous quorums from both `C_old` and `C_new` | Catch up new nodes as non-voting learners before promoting them into voting membership so `C_new` quorum is immediately healthy |
  | Stepping down prematurely on leader removal | Leader not present in `C_new` abdicates before `C_new` commits | Keep the outgoing leader driving replication until `C_new` is committed, then step down |
