# Research Supplement: Google Borg (EuroSys 2015) -- Borgmaster, Borglet, Score Caching & Preemption

- **Batch**: `21513-b128` (`offset-producer-seat`)
- **Track / Cells**: Track A (`A169`-`A171`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the cluster-management architecture, polling control loop, scheduling scalability optimizations, and priority/preemption policies from [Large-scale cluster management at Google with Borg (Verma et al., EuroSys 2015)](https://research.google/pubs/large-scale-cluster-management-at-google-with-borg/) and the [Borg EuroSys 2015 Paper PDF](https://daiwk.github.io/assets/Borg.pdf).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Borgmaster, Borglet & Master-Outage Resilience

- **Centralized Replicated Control Plane**: Each Borg cell is managed by a logically centralized, Paxos-replicated **Borgmaster** (handling client RPCs, state persistence, and a decoupled scheduler process) overseeing thousands of machines, each running a local **Borglet** agent.
- **Master-Driven Polling (No Recovery Storms)**: Rather than having thousands of agents push heartbeats to the master, the elected Borgmaster **polls each Borglet every few seconds** to gather machine state and dispatch requests. Polling gives Borgmaster direct rate control, removes explicit flow-control machinery, and prevents thundering-herd recovery storms after failovers.
- **Autonomous Data-Plane Survival**: If a Borglet loses contact with Borgmaster -- or even if all Borgmaster replicas fail simultaneously -- already-running tasks and services continue executing uninterrupted on the local host.

### 2.2 Scheduler Scalability, Priority Bands & Fauxmaster

- **Three Scalability Optimizations**: To schedule large cells without evaluating every task against every machine from scratch, Borg combines: (1) **score caching** (reusing feasibility and E-PVM placement scores until a machine's or task's properties change, ignoring tiny resource deltas to limit invalidations), (2) **equivalence classes** (computing feasibility/scoring once per group of identical tasks in a job), and (3) **relaxed randomization** (examining machines in random order until enough feasible candidates are found).
- **Priority Bands, Preemption & Simulation**: Workloads are partitioned into priority bands (monitoring, production, batch, best-effort) backed by quota and admission control; higher-priority tasks can preempt lower-priority tasks locally, while production tasks are protected from preempting each other. **Fauxmaster**, a high-fidelity simulator running the real Borgmaster code against production checkpoints, validates policy changes and capacity plans before rollout.

## 3. Architecture & Operational Guardrails

| Hazard                                               | Root Cause                                                                                        | Guardrail                                                                                                                              |
| ---------------------------------------------------- | ------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------- |
| Control-plane thundering herd after master failover  | Thousands of node agents pushing simultaneous reconnect/state-sync RPCs to a newly elected master | Use master-paced polling or jittered pull-based reconciliation so the control plane dictates ingest rate                               |
| Scheduler latency collapse at high cluster scale     | Re-scoring every machine for every identical replica in a large job on every scheduling pass      | Group identical pending workloads into equivalence classes, cache machine scores with delta thresholds, and sample feasible candidates |
| Unintended regressions from scheduler policy changes | Deploying new packing/preemption heuristics directly to production clusters                       | Replay captured cluster checkpoints through a high-fidelity simulator (Fauxmaster pattern) prior to rollout                            |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Large-scale cluster management at Google with Borg (Verma et al., EuroSys 2015) -- Google Research](https://research.google/pubs/large-scale-cluster-management-at-google-with-borg/)
- [Large-scale cluster management at Google with Borg (Full Paper PDF)](https://daiwk.github.io/assets/Borg.pdf)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Control-plane thundering herd after master failover | Thousands of node agents pushing simultaneous reconnect/state-sync RPCs to a newly elected master | Use master-paced polling or jittered pull-based reconciliation so the control plane dictates ingest rate |
  | Scheduler latency collapse at high cluster scale | Re-scoring every machine for every identical replica in a large job on every scheduling pass | Group identical pending workloads into equivalence classes, cache machine scores with delta thresholds, and sample feasible candidates |
  | Unintended regressions from scheduler policy changes | Deploying new packing/preemption heuristics directly to production clusters | Replay captured cluster checkpoints through a high-fidelity simulator (Fauxmaster pattern) prior to rollout |
