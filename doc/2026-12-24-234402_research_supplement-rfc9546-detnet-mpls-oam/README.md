# Research Supplement: IETF RFC 9546 - OAM for Deterministic Networking (DetNet) with the MPLS Data Plane

- **Batch / Track**: `21513-b653` / Track H (`H862-H864`)
- **Primary Source**: IETF RFC 9546, *Operations, Administration, and Maintenance (OAM) for Deterministic Networking (DetNet) with the MPLS Data Plane* (Proposed Standard, DETNET Working Group, Routing Area, G. Mirsky, M. Chen, B. Varga, February 2024, DOI `10.17487/RFC9546`)
- **Canonical Reference**: `https://www.rfc-editor.org/info/rfc9546/`
- **Programme References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Scope and Problem Statement

Deterministic Networking (DetNet) provides bounded latency, low packet delay variation, and extremely low packet loss for time-sensitive flows over routed packet networks. When DetNet operates over an MPLS data plane (RFC 8964), active Operations, Administration, and Maintenance (OAM) probes must fate-share with monitored DetNet service flows across replication, elimination, and ordering stages as well as Time-Sensitive Networking (TSN) sub-networks. RFC 9546 specifies the active OAM packet format and usage principles for the DetNet service Associated Channel over MPLS.

## 2. Normative Specification Summary

### 2.1 DetNet Service Associated Channel and Fate Sharing

- The DetNet service Associated Channel carries active OAM test packets used to detect DetNet failures and measure performance metrics over the MPLS data plane defined in RFC 8964.
- Active OAM packets traverse the same DetNet service sub-layer as monitored data packets so that fault detection and performance measurement reflect the actual data flow behavior.
- In the **Elimination sub-function** of Packet Replication, Elimination, and Ordering Functions (PREOF), processing always uses the **S-Label** (DetNet Service Label) together with packet sequencing information carried in the **Sequence Number** field of the DetNet Control Word.

### 2.2 Tunneling Model and TSN Sub-Network Interworking

- Under the tunneling model of OAM interworking, a single active OAM protocol is typically used end-to-end; its test packets are tunneled through an intermediate domain alongside the data flow to preserve fate sharing between test and data packets.
- When interworking with an IEEE 802.1 Time-Sensitive Networking (TSN) sub-network:
  - Active OAM test packets MUST be mapped to the **same TSN Stream ID** as the monitored DetNet flow.
  - Active OAM test packets MUST be processed in the TSN domain based on their **S-Label** and **Class of Service marking** (the MPLS Traffic Class field value).
- Stream mapping is performed only at the **edge node** of the TSN sub-network; intermediate TSN nodes do not need to recognize or parse the MPLS S-Label.
- A TSN sub-network edge node implements two components for this mapping:
  1. A **passive Stream identification function**.
  2. An **active Stream identification function**.

## 3. Architectural Relevance to `developing-today/code`

1. **Invariant-Preserving Fault Isolation**: Requiring active OAM packets to share both S-Label and sequence-numbered Control Word handling ensures probes exercise the exact PREOF replication and duplicate-elimination state machines used by live traffic.
2. **Clean Domain Boundaries for TSN Interop**: Confining S-Label-to-TSN-Stream-ID translation to TSN edge nodes keeps core TSN bridges agnostic to MPLS encapsulations while preserving per-class scheduling guarantees.
3. **Telemetry Design Pattern**: Fate-sharing active probes with Traffic Class parity prevents measurement artifacts where OAM packets take lower-latency or un-congested queues relative to monitored workloads.

## 4. Verification Checklist for Downstream Implementers

- Verify active OAM probes carry valid DetNet Control Word sequence numbers so PREOF elimination does not misclassify or drop probes.
- Confirm TSN edge mappings bind active OAM packets to the exact TSN Stream ID and Traffic Class of the monitored DetNet flow.
- Confirm intermediate TSN switches require zero S-Label parsing rules to forward tunneled DetNet OAM traffic.
