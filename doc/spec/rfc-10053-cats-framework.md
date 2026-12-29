# RFC 10053: A Framework for Computing-Aware Traffic Steering (CATS)

- **RFC Number:** 10053
- **Title:** A Framework for Computing-Aware Traffic Steering (CATS)
- **Status:** Informational (IETF Stream)
- **Published:** October 2026
- **Authors:** C. Li (Ed.), Z. Du, M. Boucadair (Ed.), L. M. Contreras, J. Drake
- **Working Group / Area:** Computing-Aware Traffic Steering (CATS) / Routing Area (RTG)
- **DOI:** `https://doi.org/10.17487/RFC10053`
- **Canonical URL:** `https://www.rfc-editor.org/info/rfc10053/`
- **Companion Document:** RFC 10054 (CATS Problem Statement, Use Cases, and Requirements)

## 1. Architectural Scope

RFC 10053 defines a single-service-provider **overlay architectural framework** for Computing-Aware Traffic Steering (CATS). Instead of dispatching client requests statically to the topologically nearest service site, CATS jointly evaluates **dynamic computing resource metrics** (compute, storage, load) and **underlay network metrics** (latency, congestion, topology) to steer service-specific flows across an overlay of encapsulated paths between **Ingress** and **Egress CATS-Forwarders**.

Key scope boundaries:

- Applies strictly to a **single administrative service provider** hosting CATS functional elements inside the provider network (client co-location and multi-provider federation are out of scope).
- Underlay IP/MPLS core nodes (P routers per RFC 4026) do not need to be CATS-aware.
- Specific path selection algorithms, protocol encodings, and service orchestration internals are intentionally left deployment-specific.

## 2. Core Identifiers and Domain Model

| Concept / Identifier                             | Definition and Semantics                                                                                                                                                                                                                                   |
| ------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **CATS Service ID (`CS-ID`)**                    | Service-level identifier used by clients to invoke a service regardless of which site or replica serves it. Must be unambiguous within the CATS domain (not necessarily globally unique); may be resolved via DNS (RFC 1034) or another resolution system. |
| **CATS Service Contact Instance ID (`CSCI-ID`)** | Identifier of a specific client-facing **service contact instance** (e.g., a unicast IP address). Structure is unconstrained by the framework.                                                                                                             |
| **Service Site**                                 | A physical or logical location hosting one or more service instances.                                                                                                                                                                                      |
| **Service Instance**                             | Orchestrated compute/storage resources realizing service logic; hidden from clients and CATS components behind a service contact instance.                                                                                                                 |
| **Service Contact Instance**                     | Client-facing function (such as a local load balancer or gateway) reachable via at least one Egress CATS-Forwarder; hides internal multi-instance dispatching.                                                                                             |
| **Flow**                                         | Logical packet grouping over a time interval (typically 5-tuple, or header fields covering non-initial fragments / ESP RFC 4303, or composite multi-tuple such as RTP audio + video).                                                                      |

## 3. Three-Plane Architecture and Functional Components

RFC 10053 partitions CATS into three planes:

- **CATS Management Plane:** Configures, monitors, and supervises CATS network devices.
- **CATS Control Plane:** Collects compute and network metrics, schedules services, computes paths, and programs steering decisions into the data plane.
- **CATS Data Plane:** Classifies client packets, enforces flow affinity, encapsulates/decapsulates overlay traffic, and forwards packets to selected service contact instances.

### 3.1 Functional Entities

1. **CATS Service Metric Agent (`C-SMA`):** Collects service capabilities, site/server resource status, and service-specific metrics (e.g., active client counts), binding them to `CS-ID` (and optionally `CSCI-ID`) and advertising them to `C-PS` instances. May be co-located with a service contact instance or hosted on/adjacent to an Egress CATS-Forwarder.
2. **CATS Network Metric Agent (`C-NMA`):** Collects underlay network state and performance metrics, leveraging existing IGP/BGP-LS mechanisms (RFC 7471 OSPF TE, RFC 8570 IS-IS TE, RFC 8571 BGP-LS) or measurement protocols, and distributes them to `C-PS`.
3. **CATS Path Selector (`C-PS`):** Combines `C-SMA` compute metrics and `C-NMA` network metrics to select the target Egress CATS-Forwarder (and optionally specific `CSCI-ID`) and underlay tunnel/path. Can be integrated into Ingress CATS-Forwarders or logically centralized (e.g., PCE RFC 4655 or SDN controller RFC 7149 / RFC 7426).
4. **CATS Traffic Classifier (`C-TC`):** Associates incoming client packets with service requests (`CS-ID` or resolved locators) and binds packets of an active flow to the selected service contact instance. Because TLS Encrypted Client Hello (RFC 9849) hides TLS SNI (RFC 6066), RFC 10053 encourages explicit, non-volatile path signals (RFC 8558). Typically hosted in Ingress CATS-Forwarders.
5. **Ingress and Egress CATS-Forwarders:** Ingress forwarders encapsulate classified packets onto `C-PS`-selected overlay paths (carrying `CS-ID` and optionally `CSCI-ID`). Egress forwarders strip outer overlay headers and deliver packets to the selected service contact instance (selecting an instance locally if only `CS-ID` was marked, while preserving per-request consistency).
6. **Underlay Infrastructure:** Standard IP/MPLS transport routers unaware of CATS state.

## 4. End-to-End CATS Workflow

1. **Service Announcement:** Provider allocates `CS-ID` and publishes client-facing reachability (e.g., via DNS).
2. **Metrics Distribution:** `C-SMA` and `C-NMA` distribute compute and network metrics using interval-based, threshold-triggered, policy-based, or normalized updates, applying dampening/PRC-style optimizations (e.g., OSPFv3 PRC RFC 5340) to prevent routing floods.
3. **Service Access Processing:** Client sends service packets (SIP, HTTP, IPv6, SRv6 RFC 8754/8986, RTSP, etc.). `C-TC` classifies the request; Ingress CATS-Forwarder encapsulates and steers it to the `C-PS`-chosen Egress CATS-Forwarder, which decapsulates and delivers it to the service contact instance.
4. **Service Contact Instance Affinity:** All packets of a flow MUST traverse the same path to the same Egress CATS-Forwarder and service contact instance to avoid reordering and context loss. Affinity rules should be application-independent yet configurable per service (flow identification rules, composite tuples, affinity timeouts).

## 5. Deployment Models and Metric Processing

| Model           | Metric Distribution                                                     | Path Selection (`C-PS`)                                    | Primary Trade-off                                                      |
| --------------- | ----------------------------------------------------------------------- | ---------------------------------------------------------- | ---------------------------------------------------------------------- |
| **Distributed** | Distributed protocols directly among CATS-Forwarders.                   | Co-located in Ingress CATS-Forwarder.                      | Low controller dependency; higher control-plane churn if unaggregated. |
| **Centralized** | Collected by a central controller (PCE / SDN).                          | Centralized `C-PS` syncs rules to Ingress CATS-Forwarders. | Global view and reduced flooding; controller sync latency.             |
| **Hybrid**      | Static capabilities distributed; fast-changing utilization centralized. | Central `C-PS`, Ingress `C-PS`, or both per policy.        | Balances scalability and responsiveness.                               |

- **Normalization and Aggregation:** Converting raw metrics into unitless scores (normalization) and summarizing per-instance metrics into per-site metrics (aggregation) improves scalability. RFC 10053 recommends placing **normalization at service contact instances** (to offload constrained forwarder-hosted `C-SMA`s) and **aggregation at `C-SMA` or service contact instances**. All participating multi-vendor components must enable the same standardized normalization and aggregation functions via exposed configuration parameters.
- **Provisioning & OAM:** Incremental PE upgrade is supported. Provisioning (locators, `CS-ID`/`CSCI-ID` bindings, optimization policies, mutual-auth tunnel credentials, classification tables, correlated Ingress/Egress counters) can use NETCONF (RFC 6241), IPFIX (RFC 7011), RESTCONF (RFC 8040), or YANG Notifications (RFC 8639). Implementations must log error events and support path reachability/tracing OAM.

## 6. Security, Privacy, and IANA Considerations

- **Control-Plane Stability:** Rapid spawning/termination of service instances can trigger metric-flooding DoS; CATS solutions must implement aggregation, dampening, and threshold-triggered updates.
- **Authentication & Integrity:** Compute/network metric advertisements expose topology and capacity weak spots and could be spoofed to hijack traffic. Mutual authentication and integrity protection are required between `C-SMA`/`C-NMA` and `C-PS`, between `C-PS` and Ingress CATS-Forwarders, and for services reporting to `C-SMA`.
- **Privacy (RFC 6462 / RFC 6973):** On-path underlay nodes must be prevented from fingerprinting or tracking clients. Where a service request unambiguously correlates to a site/contact instance, the binding and `C-PS`-computed path distribution should be encrypted.
- **IANA Considerations:** RFC 10053 defines no IANA actions.
