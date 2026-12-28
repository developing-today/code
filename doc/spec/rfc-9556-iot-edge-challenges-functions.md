# RFC 9556: Internet of Things (IoT) Edge Challenges and Functions

## Metadata

- **RFC**: 9556
- **Title**: Internet of Things (IoT) Edge Challenges and Functions
- **Published**: April 2024
- **Status**: Informational (IRTF Thing-to-Thing Research Group, T2TRG -- not an IETF standard)
- **Authors**: J. Hong, Y-G. Hong, X. de Foy, M. Kovatsch, E. Schooler, D. Kutscher
- **DOI**: `10.17487/RFC9556`
- **Source**: https://www.rfc-editor.org/info/rfc9556/

## 1. Purpose and Core Drivers (Section 3)

RFC 9556 documents the architectural challenges, use cases, and functional building blocks for pushing computation, storage, and management closer to Internet of Things (IoT) devices at the network edge. Four primary drivers motivate IoT edge computing:

1. **Time Sensitivity**: Industrial control loops and tactile workloads require response latencies ranging from tens of milliseconds down to microseconds, with bounded latency and jitter (referencing deterministic networking use cases in RFC 8578).
2. **Connectivity Cost and Bandwidth**: High-volume sensors (such as industrial laser cutters or autonomous vehicles generating over 1 TB/hour) make continuous cloud backhaul impractical even with 5G or Wi-Fi 6 peak links (10 Gbps); roughly 90% of IoT data is best processed near its source.
3. **Resilience to Intermittent Connectivity**: Edge nodes must maintain autonomous operation during WAN outages or sleep cycles for mobile and remote deployments (drones, vehicles, offshore oil rigs, and battery-constrained sleeping devices).
4. **Privacy and Security**: Local processing reduces exposure of sensitive telemetry such as smart-meter behavioral patterns, industrial trade secrets, and metadata vulnerable to passive traffic analysis.

## 2. Representative Use Cases (Section 2.4)

- **Smart Factory**: Closed-loop machine control paired with local Digital Twins.
- **Smart Grid**: Real-time substation telemetry, load balancing, and fault isolation.
- **Smart Agriculture**: Field sensor aggregation, autonomous machinery, and Extended Reality (XR) assistance.
- **Smart Construction**: Site safety monitoring, equipment tracking, and local coordination.
- **Self-Driving Cars**: On-vehicle inference combined with roadside unit (RSU) compute offload.
- **Digital Twins**: Continuous state synchronization between physical assets and virtual models.
- **Edge AI/ML**: Low-latency local inference and federated model training across distributed edge nodes.

## 3. General System Model (Section 4.2)

IoT edge deployments typically adopt one of three topologies:

- **Single or Hierarchical IoT Gateway**: Dedicated gateway nodes bridging local field networks to cloud platforms.
- **Distributed Compute Nodes**: Computation hosted directly across switches, routers, edge servers, and capable IoT devices.
- **Hybrid Architecture**: Combines gateway aggregation with distributed in-network compute nodes.

### 3.1 System Interfaces

- **Southbound (Device-to-Edge)**: Constrained and industrial protocols including CoAP (RFC 7252), MQTT 5, OPC UA, and DDS.
- **Northbound (Edge-to-Cloud)**: Typically HTTPS and REST/API gateways for upstream telemetry, policy sync, and archival.
- **Service Operator Interface**: Lifecycle orchestration, deployment, and monitoring plane.

## 4. Component Architecture (Sections 4.3-4.5)

### 4.1 OAM Components (Section 4.3)

- **Resource Discovery and Authentication**: Supports both broker-based registries and CoAP multicast discovery, backed by Hardware Security Modules (HSMs) or Trusted Execution Environments (TEEs) capable of maintaining trust during disconnected operation.
- **Edge Organization and Federation**: Dynamic clustering, group communication via multicast (RFC 7390), Fog RAN / 5G integration, and federated AI coordination across administrative boundaries.
- **Multi-Tenancy and Isolation**: Workload separation leveraging frameworks such as ETSI NFV/MEC and LF Edge EVE, Conflict-Free Replicated Data Types (CRDTs) for eventual consistency, and intent-based management.

### 4.2 Functional Components (Section 4.4)

- **In-Network Computation**: Execution runtimes spanning VMs, containers, actor models, unikernels, WebAssembly (Wasm), and rule engines; supports both stateful services and serverless functions with computation placement, service mobility, Quality of Result (QoR), and SLA enforcement.
- **Edge Storage and Caching**: Distributed edge filesystems and object stores (e.g., EdgeFS, Ceph), Information-Centric Networking (ICN) stores (e.g., Chipmunk, Kua), and freshness tracking via Age of Information (AoI).
- **Communication**: North-south and east-west message brokering, protocol translation, payload transcoding, and multipath transport.

### 4.3 Application Components (Section 4.5)

- **IoT Device Management**: Fleet provisioning, configuration, and software update campaigns (e.g., oneM2M device management).
- **Data Management and Analytics**: Local aggregation, homomorphic encryption for privacy-preserving analytics, translation across heterogeneous ontologies, and lightweight or distributed ML inference.

## 5. Simulation, Emulation, Security, and IANA (Sections 4.6, 5, 7)

- **Simulation, Emulation, and Digital Twins (Section 4.6)**: Evaluates edge designs using discrete-event simulators, container-based emulators (Docker/Kubernetes, ETSI MEC Sandbox, AdvantEDGE, EdgeNet), hybrid federated testbeds, and live-synchronized Digital Twins.
- **Security Considerations (Section 5)**: Identifies challenges across large-scale device mobility, trust establishment, Denial-of-Service (DoS) resilience, data leakage, and the non-anonymity of public blockchains; recommends privacy-enhancing local anonymization and aggregation before upstream transmission.
- **IANA Considerations (Section 7)**: This document defines no IANA actions.
