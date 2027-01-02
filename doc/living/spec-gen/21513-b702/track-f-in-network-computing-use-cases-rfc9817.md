# Track F (F928-F930): Use Cases for In-Network Computing (RFC 9817)

- **Batch**: `21513-b702`
- **Track / Cells**: Track F (`F928-F930`)
- **Primary Source**: [RFC 9817](https://www.rfc-editor.org/info/rfc9817/) -- _Use Cases for In-Network Computing_ (Informational, August 2025, IRTF Computing in the Network Research Group (COINRG); I. Kunze, K. Wehrle, D. Trossen, M-J. Montpetit, X. de Foy, D. Griffin, M. Rio; DOI `10.17487/RFC9817`)
- **Status Note**: IRTF Research Group consensus document; not an IETF Internet Standard.
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Scope and Terminology

RFC 9817 catalogs application domains where joint computation and communication across Programmable Network Devices (PNDs) and distributed execution environments improve latency, bandwidth efficiency, resilience, or control responsiveness over best-effort store-and-forward networking (Section 1).

Core terms defined in RFC 9817 Section 2:

- **Programmable Network Device (PND)**: A programmable switch, NIC, or network element (e.g., programmed in P4).
- **COIN Execution Environment**: A target runtime class for executing COIN functions (e.g., JVM bytecode or switch data-plane runtime).
- **COIN System**: Interconnected PNDs, end systems, execution environments, and links jointly providing COIN capabilities across one or more providers.
- **COIN Program / Instance**: A monolithic functional unit composable into services, and a running instantiation addressed via service identifiers.

## 2. Four-Dimension Use-Case Taxonomy

| Dimension                       | RFC 9817 Section | Representative Use Cases                                                                                      | Core Latency / Throughput Driver                                                        |
| ------------------------------- | ---------------- | ------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------- |
| New COIN Experiences            | Section 3        | Mobile app offloading (DPR), XR/immersive media, interactive performing arts                                  | Sub-frame redirection (ms), <= 20 ms XR RTT, ~100s ms live audience feedback            |
| New COIN Systems                | Section 4        | Industrial feedback control, multi-Gbit/s sensor filtering, human-robot safety                                | Single-digit ms deterministic jitter; on-path bandwidth reduction and safety interlocks |
| Improving Existing Capabilities | Section 5        | CDNs (L2 multicast/ASIC LB), Compute-Fabric-as-a-Service (CFaaS), virtual network programming (P4 over 5GLAN) | Dynamic constraint-based service routing, tenant isolation, unified P4 control          |
| Enabling New Capabilities       | Section 6        | Distributed and federated AI training                                                                         | Network-assisted collective primitives (all-to-all, scatter-gather, Reduce)             |

### 2.1 Experience and Media Workloads (Section 3)

- **Mobile Application Offloading (Section 3.1)**: Partitioning applications into Display (D), Process (P), and Receive (R) COIN programs allows dynamic relocation to local servers or PNDs via in-band service routing with affinity, avoiding ETSI MEC's static DNS indirection and heavy container/VM footprint.
- **Extended Reality (Section 3.2)**: Collaborative XR requires <= 20 ms RTT, multistream aggregation, edge precaching, and fog/edge/cloud functional decomposition.
- **Interactive Performing Arts (Section 3.3)**: On-path personalization (viewpoint interpolation, accessibility filters, subtitles) avoids central cloud path-stretch and requires cross-stream synchronization (RFC 7272 IDMS, RFC 8039 multipath time sync).

### 2.2 Industrial Control, Large-Volume Telemetry, and Safety (Section 4)

- **Coupled Multi-Tier Control (Section 4.1)**: PNDs typically operate with integer precision rather than floating point. RFC 9817 highlights coupled control where fast, approximate on-path PND controllers handle tight single-digit millisecond loops while higher-latency cloud controllers retain override authority; COIN functions must expose predicted delay and accuracy to the global controller.
- **Large-Volume Sensor Filtering (Section 4.2)**: Multi-Gbit/s industrial streams can be reduced on-premise via statistical sampling, packet sub-sampling, or semantic value-range filtering. End hosts must be explicitly signaled about intentional filtering so they do not confuse dropped packets with network loss.
- **Industrial Safety (Section 4.3)**: On-path COIN surveillance can fuse multi-sensor positions to halt unsafe robot motion or intercept buggy control commands before actuation.

### 2.3 Infrastructure Capabilities and Distributed AI (Sections 5-6)

- **CDNs and CFaaS (Sections 5.1-5.2)**: Constraint-based service routing, telemetry aggregation, and L2/L3 multicast reduce unicast fanout and edge storage pressure. CFaaS dynamically matches tenant demand against intermittent compute supply (including user-provided or roadside nodes) under enforced traffic/queue isolation.
- **Virtual Network Programming (Section 5.3)**: Tenants deploy P4 programs over logical switches such as 5GLAN/UPFs, raising requirements for exact-once/at-least-once program splitting, multi-tenant resource fairness, and network awareness.
- **Distributed AI Training (Section 6.1)**: Federated training across sites or standalone nodes benefits from in-network collective communication (Reduce, scatter-gather, all-to-all) over dynamic energy-aware worker sets and support for MPI, RDMA, and gRPC invocation patterns.

## 3. Research-Question Categorization and Security Boundaries

RFC 9817 Section 7 groups its research questions into four layers: **Vision(s)**, **Enabling Technologies**, **Distributed Computing Frameworks and Languages**, and five **Applicability Areas** (Transport, App Design, Data Processing, Routing & Forwarding, and Industrial Control).

RFC 9817 Section 8 emphasizes that COIN intermediaries inherit middlebox security risks:

1. **Encryption boundary**: Early PNDs lack full cryptographic offload, so payload inspection risks exposing user data or trade secrets. Mitigations include least-privilege read/write scoping, SplitTLS/mcTLS, MADTLS (fine-grained industrial bit-level access), searchable encryption, or homomorphic techniques.
2. **Metadata and availability**: Processing timing and packet-size deltas leak process metadata; centralized COIN intermediaries can become DoS amplification or single-point-of-failure targets.
3. **Regulatory governance**: Lawful interception, data localization, and AI compliance policies constrain which nodes may host and invoke specific COIN programs.

## 4. Verification Invariants for `developing-today/code`

For edge relay, capability-scoped compute, and distributed worker design in `developing-today/code` (`id`, `fleet`, `launchpad`, `super`):

1. **Explicit filtering signaling**: Any intermediary that drops, samples, or aggregates telemetry or media frames must emit explicit metadata so downstream consumers distinguish intentional filtering from transport loss.
2. **Hierarchical override and accuracy disclosure**: Fast edge/local approximations must declare bounded latency and accuracy estimates and remain overridable by authoritative controllers.
3. **Least-privilege intermediary scope**: Confine on-path or relay compute workers to the minimum payload fields required, preserving end-to-end confidentiality wherever payload transformation is unnecessary.
4. **Affinity-aware service routing**: Stateful offloaded functions must expose service-instance identity and affinity constraints so mid-session rerouting preserves state consistency.

## 5. Schedule Registry Cross-Reference

Recurring schedule ownership and drift governance are tracked in [`doc/fleet-schedule-registry.md`](../../../fleet-schedule-registry.md) (verified at `ba0a28095dcd`; Surface 4 lists 98 entries across 99 scheduled workflows in `.github/workflows/`):

- [`drift-census.yml`](../../../../.github/workflows/drift-census.yml) (`name: drift census`): scheduled at `17 8 * * *` (UTC) with `workflow_dispatch`.
- [`code-book-docs.yml`](../../../../.github/workflows/code-book-docs.yml) (`name: code book docs`): triggered on `push` to `main`, scheduled at `17 7 * * *` (UTC), and `workflow_dispatch`.
- [`fleet-docs.yml`](../../../../.github/workflows/fleet-docs.yml) (`name: fleet docs`): scheduled at `17 7 * * *` (UTC) with `workflow_dispatch`.
