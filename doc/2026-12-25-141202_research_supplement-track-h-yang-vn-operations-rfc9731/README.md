# Track H Research Supplement (H901-H903): A YANG Data Model for Virtual Network (VN) Operations (RFC 9731)

- **Batch**: `21513-b682` (`offset-producer-seat`)
- **Track / Items**: Track H (`H901`, `H902`, `H903`)
- **Issue Links**: Refs #21513, Refs #18437, Refs #20785
- **Primary Source**: [RFC 9731 - A YANG Data Model for Virtual Network (VN) Operations](https://www.rfc-editor.org/info/rfc9731/) (March 2025, Proposed Standard, TEAS WG / RTG Area, Authors: Y. Lee (Ed.), D. Dhody (Ed.), D. Ceccarelli, I. Bryskin, B. Yoon, DOI: https://doi.org/10.17487/RFC9731)

## 1. H901: ACTN Customer Service Model and VN Type 1 vs. Type 2 Abstractions

RFC 9731 defines the NMDA-compliant (RFC 8342) YANG 1.1 module **`ietf-vn`** (prefix `vn`, revision `2025-03-27`) for customer-driven Virtual Network (VN) lifecycle operations over the ACTN CNC-MDSC Interface (CMI, RFC 8453), interoperable with L3SM (RFC 8299) and L2SM (RFC 8466).

### Core Modeling Abstractions (Sections 1-3)

- **Access Points (`access-point/ap`) and VNAPs (`vn-ap`)**: An AP represents a shared logical CE-PE access link (or PE-only reference when CE details are deferred) with `max-bandwidth` and `avl-bandwidth`. Each AP partitions into per-VN `vn-ap` entries referencing an `abstract-node` and its abstract-layer Link Termination Point (`ltp`).
- **Virtual Networks (`virtual-network/vn`)**: Groups edge-to-edge `vn-member` links under a single customer-facing entity referencing an abstract TE node and its `connectivity-matrix-id` in the TE Topology model (`ietf-te-topology`, RFC 8795).
- **Type 1 vs. Type 2 VN**: Both types use the **exact same `ietf-vn` schema**. Type 1 models the VN as edge-to-edge links across one abstract node; Type 2 augments the referenced TE Topology connectivity matrix with explicit underlay paths over a White/Grey underlay topology (either created by CNC first in Case 1, or auto-populated by MDSC in Case 2).

## 2. H902: Pre-Instantiation `vn-compute` RPC and Multi-Source/Destination Selection

### `vn-compute` RPC (Section 4.3.1 & Section 6)

The `vn-compute` RPC allows a CNC to pre-evaluate an entire VN without instantiating or reserving network resources:

- Reuses `te-types:generic-path-constraints`, `te-types:generic-path-optimization` (RFC 8776), Diffserv Class-Type `cos` (RFC 4124), and `vn-level-diversity` (`te-path-disjointness`).
- Supports overrides at both VN level and individual `vn-member-list` level (member-level constraints override VN-level and referenced TE topology constraints).
- Returns `compute-status` (`vn-compute-status`) and structured `error-info` backed by five derived `vn-computation-error-reason` identities: `vn-computation-error-not-ready`, `vn-computation-error-no-cnc`, `vn-computation-error-no-resource`, `vn-computation-error-path-not-found`, and `vn-computation-ap-unknown`.

### Feature `multi-src-dest` and Underlay Extensibility

- Under the optional `multi-src-dest` YANG feature, VN members can flag `multi-src` and/or `multi-dest` pools; the MDSC selects the optimal endpoint pair and reports it via read-only `if-selected` booleans.
- Each `vn-member` includes an empty `underlay` container designed for augmentation by non-RFC 8795 technologies such as Segment Routing Policy (RFC 9256).

## 3. H903: Security Model and IANA Registrations

### Access Control and Sensitive Nodes (Section 7)

- Accessed via NETCONF over SSH (RFC 6241 / RFC 6242) or RESTCONF over HTTPS/TLS 1.3 (RFC 8040 / RFC 8446), restricted using NACM (RFC 8341).
- Sensitive writable subtrees include `ap`, `vn-ap`, `vn`, and `vn-member` (unauthorized edits can hijack endpoints or connectivity matrices); sensitive readable leaves (`oper-status`, `if-selected`) and the `vn-compute` RPC can disclose topology and placement state.

### IANA Registrations (Section 8)

| Registry                     | Registered Entry                                                                                     |
| :--------------------------- | :--------------------------------------------------------------------------------------------------- |
| **IETF XML Registry (`ns`)** | `urn:ietf:params:xml:ns:yang:ietf-vn` (RFC 3688)                                                     |
| **YANG Module Names**        | Name: `ietf-vn`, Namespace: `urn:ietf:params:xml:ns:yang:ietf-vn`, Prefix: `vn`, Reference: RFC 9731 |
