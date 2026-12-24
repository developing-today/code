# Virtual Consensus in Delos (OSDI 2020): VirtualLog, Loglets & Zero-Downtime Upgrades

- **Programme**: Spec-gen producer programme (`#20785`)
- **Story / Cells**: `#21513` -- Track A (`A379`-`A381`), Batch `21513-b286`
- **Primary Source**: https://files.usenix.org/s3fs-public/cdn/osdi20-balakrishnan.pdf
- **Secondary Source**: https://www.usenix.org/conference/osdi20/presentation/balakrishnan

## 1. Motivation: Decoupling Applications from Monolithic Consensus

Monolithic consensus-backed systems (such as ZooKeeper) tightly couple state-machine logic, storage, and consensus protocols, making it prohibitively risky to swap consensus algorithms in production. Delos (Facebook, OSDI 2020 Best Paper) solves this by **virtualizing the shared log abstraction**, allowing running replicated storage systems to switch consensus implementations dynamically without application changes or downtime.

## 2. Core Abstractions: `VirtualLog` and `Loglet`

Delos separates consensus into two layers:

1. **`VirtualLog`**: Exposes a conventional shared-log API to upper-layer database engines/applications, which remain completely oblivious to virtualization. Internally, the `VirtualLog` stitches together an ordered **chain** of independent underlying `Loglet` instances, mapping disjoint segments of the virtual log address space (for example `[0, 100) -> Loglet A`, `[100, 150) -> Loglet B`, `[150, inf) -> Loglet C`).
2. **`Loglet`**: An independent consensus-backed log segment exposing the standard shared-log API plus a **`seal`** command. Individual Loglets can be dramatically simpler than monolithic consensus engines because they do not need to implement full membership reconfiguration or protocol migration -- they only need to support sealing and request a `reconfigExtend` on the `VirtualLog` when failures occur.

### Chain Reconfiguration & Sealing Protocol

- **Stale-chain detection**: Every `Loglet` operation returns not only its tail position, but also a bit indicating whether the `Loglet` has been **sealed**.
- **MetaStore refresh**: When a client encounters a sealed `Loglet`, it knows its cached chain is stale, fetches the updated chain mapping from a lightweight `MetaStore`, and retries against the newly appended `Loglet`.
- **Contiguous vs. sparse positions**: Loglets that handle their own leader election may expose sparse address spaces, while simpler Loglets can omit leader election across slots and delegate failover to `VirtualLog` chain extension.

## 3. Production Upgrades & Performance Scaling

By swapping Loglets behind the `VirtualLog` boundary, Delos dynamically changes its operational envelope at runtime:

- **Zero-downtime protocol upgrade**: Production Delos deployments upgraded online to `NativeLoglet` with zero downtime, achieving a **10x latency improvement**.
- **Disaggregated & striped Loglets**: Switching to a disaggregated Loglet scaled throughput by up to **10x**, while switching to a striped Loglet **doubled the failure threshold** of an instance without sacrificing throughput.

## 4. Operational & Spec-Gen Takeaways

- **Narrow virtualization boundary**: Adding a single `seal` primitive plus a `MetaStore`-backed segment chain is sufficient to make heterogeneous consensus protocols composable and hot-swappable.
- **Fault-handling simplification**: Separating normal-case log replication (inside a Loglet) from reconfiguration/membership change (via sealing + chaining to a new Loglet) dramatically reduces the state-space complexity of each consensus implementation.

## Follow-up

- [SPEC.md](SPEC.md) — sealing and chain-refresh invariants spec (#27155).
