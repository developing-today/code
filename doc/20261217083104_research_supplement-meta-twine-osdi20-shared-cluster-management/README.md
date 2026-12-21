# Research Supplement: Twine (OSDI 2020) -- Unified Cluster Management for Shared Infrastructure

- **Programme**: `developing-today/code#20785` (Spec-gen producer programme)
- **Workstream**: `developing-today/code#21513` (`Refs #21513`, `Refs #18437`, `Refs #20785`)
- **Batch / Seat / Cells**: `21513-b290` / `code-producer-seat` / Track A (`A385`-`A387`)
- **Primary Sources**:
  - [Twine: A Unified Cluster Management System for Shared Infrastructure - USENIX OSDI '20](https://www.usenix.org/conference/osdi20/presentation/tang)
  - [Building a ubiquitous shared infrastructure using Twine - Engineering at Meta](https://engineering.fb.com/2020/11/11/data-center-engineering/twine-2/)

## 1. Shared Fleet Consolidation and Small-Machine Economics

Presented at USENIX OSDI 2020 (Tang et al., pp. 787-803), **Twine** consolidates heterogeneous compute workloads onto a unified regional shared pool (`twshared`, targeting ~85% of Meta's fleet, with the remaining ~15% in a dedicated shared storage pool) rather than statically binding machines to isolated per-service clusters:

- **Million-Machine Regional Control Plane**: Scales a single Twine control plane to manage up to ~1 million machines per region by slicing horizontally across entitlement clusters and separating concerns (schedulers, allocators, resource agents, health-check services, and host-configuration services each maintain dedicated storage rather than contending on one monolithic store).
- **Uniform Small Machines**: Standardizing on a single small compute machine SKU (1 CPU, 64 GB RAM) rather than diverse high-CPU/high-memory SKUs yielded **18% power savings** and **17% total cost of ownership (TCO) savings** across the fleet.

## 2. Dynamic Host Customization and Collaborative Lifecycle

- **Automated Host-Profile Switching**: Each entitlement binds a workload-specific host configuration (OS/kernel/hardware settings). When Twine dynamically allocates or swaps machines across workloads to relieve network or Main Switchboard (MSB) power hotspots, it automatically reconfigures the machine's host profile without manual intervention or performance degradation.
- **Collaborative Workload Lifecycle Management**: Instead of treating container eviction as unilateral preemption, Twine coordinates planned maintenance, kernel updates, and host drains collaboratively with application-level schedulers (such as Shard Manager) so stateful services can drain primaries gracefully before a host is taken offline.

## 3. Verification Checklist (Integrator / Landing Side)

- Confirm this file is pure ASCII, additive, and contains no code changes.
- Verify both USENIX OSDI '20 and Engineering at Meta URLs resolve and match the metrics and architecture above.
