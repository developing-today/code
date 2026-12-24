# Research Supplement: Shard Manager (SOSP 2021) -- Geo-Distributed Shard Management

- **Programme**: `developing-today/code#20785` (Spec-gen producer programme)
- **Workstream**: `developing-today/code#21513` (`Refs #21513`, `Refs #18437`, `Refs #20785`)
- **Batch / Seat / Cells**: `21513-b288` / `code-producer-seat` / Track A (`A382`-`A384`)
- **Primary Sources**:
  - [Shard Manager: A Generic Shard Management Framework for Geo-distributed Applications - Meta Research](https://research.facebook.com/publications/shard-manager-a-generic-shard-management-framework-for-geo-distributed-applications/)
  - [SOSP '21 Proceedings Table of Contents - ACM SIGOPS](https://sigops.org/s/conferences/sosp/2021/toc.html)

## 1. Three-Layer Architecture and Sharding Model

Presented at ACM SOSP 2021 (Lee et al., pp. 553-569), **Shard Manager** is Facebook/Meta's generic framework for running stateful and stateless sharded applications across geo-distributed data centers. Its architecture spans three coordinated layers:

1. **Application Clients and Servers**:
   - Application servers embed a Shard Manager library to report server health, register/deregister shard assignments, and handle shard lifecycle callbacks, persisting shard state transitions via ZooKeeper.
   - Application clients route requests through a **Service Router** library that maps an application key (`app-key`) to a shard and polls service discovery for shard placement updates.
   - Empirical usage study in the paper found static sharding roughly 3x more popular than consistent hashing across internal applications, in part because applications requiring prefix scans depend on deterministic key-range locality.
2. **Control Plane**:
   - Computes global shard placements, orchestrates primary/secondary replica state transitions, and enforces availability and load-balance goals.
3. **Cluster Manager Integration (Twine)**:
   - Coordinates directly with the lower-level cluster manager (**Twine**) via a TaskController to anticipate planned container maintenance (hardware repairs, kernel updates, container drains/restarts), which occurs roughly 1,000x more frequently than unplanned failures.

## 2. Graceful Primary Replica Migration and Availability

To prevent dropped write requests during planned container stops, Shard Manager executes an ordered, zero-drop primary handoff between `P_old` and `P_new`:

1. Notify `P_new` to assume the primary role and prepare to accept primary requests forwarded from `P_old`.
2. Instruct `P_old` to forward incoming write requests to `P_new`.
3. Promote `P_new` as the official primary accepting direct client traffic.
4. Notify clients (via service discovery / Service Router updates) of the new primary location.
5. Permit `P_old` to drop the shard cleanly while leaving secondary replicas in place where possible.

## 3. Constrained Optimization Placement Solver (`ReBalancer`)

Rather than hardcoding per-application placement heuristics, Shard Manager exposes a domain-specific specification separating **hard placement constraints** from prioritized **soft goals** (region preference, fault-domain spread, maintenance avoidance, resource utilization, global and regional load balance, and parallel failover readiness). Its **ReBalancer** constraint solver uses local search to compute near-real-time shard moves at global scale without violating hard availability invariants.

## 4. Verification Checklist (Integrator / Landing Side)

- Confirm this file is pure ASCII, additive, and contains no code changes.
- Verify both Meta Research and ACM SIGOPS SOSP '21 URLs resolve.
