# Google B4 (SIGCOMM 2013): Globally Deployed Software-Defined Inter-Datacenter WAN

- **Story / Programme**: `developing-today/code#21513` (Refs `#18437`, `#20785`)
- **Batch / Track**: `21513-b212` / Track A (`A280`-`A282`)
- **Primary Reference**: Jain et al., _B4: Experience with a Globally-Deployed Software Defined WAN_, ACM SIGCOMM 2013, pp. 3-14 (`https://conferences.sigcomm.org/sigcomm/2013/papers/sigcomm/p3.pdf`).

## 1. Scope and System Context

Google operates two separate wide-area networks: an external user-facing peering WAN and **B4**, a private WAN interconnecting datacenters worldwide. B4 carries elastic bulk data synchronization traffic (such as index pushes and cross-datacenter storage replication) whose throughput demands can be paced and shifted across multiple paths rather than relying solely on shortest-path IP routing.

## 2. Switch Hardware and Control Stack

1. **Commodity Merchant Switch Silicon**: B4 switches are constructed from merchant switch silicon rather than monolithic chassis routers. This design trades deep packet buffers, large hardware forwarding tables, and built-in chassis fault tolerance for higher port density, lower cost, and software-defined control over forwarding state via OpenFlow.
2. **Site-Local Control Plane**: Each B4 site hosts **Network Control Servers (NCS)** running **OpenFlow Controllers (OFCs)** and **Network Control Applications (NCAs)**, replicated across servers for availability.
3. **Routing Application Proxy (`RAP` / `RAPd`)**: To reuse battle-tested routing protocol implementations while keeping switches simple, B4 pairs modified **Quagga** instances with a **Routing Application Proxy (`RAP` / `RAPd`)**. Physical switch ports are exposed as Linux `netdev` virtual interfaces; `RAPd` translates Quagga RIB entries into OpenFlow flow table rules and ECMP hash groups on the switches.

## 3. Centralized Traffic Engineering (TE)

- **Near-100% Link Utilization**: Conventional shortest-path WANs typically run inter-site links at 30-40% average utilization to preserve headroom for bursts and link failures. B4's logically centralized TE server computes global bandwidth allocations across competing tunnel groups, driving inter-datacenter links toward ~100% utilization.
- **Greedy Quantized Split Allocation**: The TE optimization algorithm allocates bandwidth to application tunnel groups using greedy fair-share steps and quantizes split ratios (for example, to multiples of 0.5 or discrete hash-table bucket weights) so flow splits fit cleanly into limited hardware ECMP group tables without overflowing switch memory.
- **Deterministic Failure Convergence**: Because topology and tunnel-group allocations are computed centrally with explicit priority tiers, B4 degrades gracefully under link or switch outages while preserving baseline connectivity via the underlying Quagga/BGP routing layer if the centralized TE server is unreachable.

## 4. Architectural Trade-Offs and Spec-Gen Implications

- **Loss of Fate Sharing**: Separating switch forwarding hardware from external control servers enables rapid software iteration and horizontal replication, but breaks hardware/software fate sharing -- requiring explicit health checks, reconciliation loops, and safe fallback forwarding when control channels partition.
- **Design Rules for Distributed Control Specs**:
  - Keep a minimal, self-stabilizing baseline routing or state-recovery plane independent of the global optimizer.
  - Model hardware table budgets (ECMP group sizes, quantization granularity) explicitly in optimization invariants rather than assuming continuous real-valued weights.
  - Bound blast radius with site-local control clusters (NCS/OFC) beneath the global TE plane.
- **Primary Reference**: Jain et al., *B4: Experience with a Globally-Deployed Software Defined WAN*, ACM SIGCOMM 2013, pp. 3-14 (`https://conferences.sigcomm.org/sigcomm/2013/papers/sigcomm/p3.pdf`).
