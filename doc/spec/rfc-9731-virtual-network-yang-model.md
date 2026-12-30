# RFC 9731 -- A YANG Data Model for Virtual Network (VN) Operations

- **RFC**: 9731
- **Title**: A YANG Data Model for Virtual Network (VN) Operations
- **Authors**: Y. Lee (Ed., Samsung), D. Dhody (Ed., Huawei), D. Ceccarelli (Cisco), I. Bryskin, B. Yoon (ETRI)
- **Published**: March 2025
- **Category**: Standards Track (Proposed Standard)
- **Working Group / Area**: IETF TEAS Working Group / Routing Area (RTG)
- **DOI**: https://doi.org/10.17487/RFC9731
- **Canonical URL**: https://www.rfc-editor.org/info/rfc9731/
- **Related Specifications**: RFC 7950 (YANG 1.1), RFC 8342 (NMDA), RFC 8345 (Network Topologies YANG), RFC 8453 (ACTN Framework), RFC 8454 (ACTN Information Model), RFC 8776 (TE Common YANG Types), RFC 8795 (TE Topology YANG), RFC 8341 (NACM)

## 1. Purpose and Scope

RFC 9731 defines an NMDA-compliant (RFC 8342) YANG 1.1 module (`ietf-vn@2025-03-27.yang`) for customer-driven Virtual Network (VN) instantiation, pre-instantiation computation, and lifecycle management. While generally applicable to any VN mode, its primary deployment context is the Customer Network Controller to Multi-Domain Service Coordinator Interface (CMI) in the ACTN architecture (RFC 8453), complementing L3SM (RFC 8299), L2SM (RFC 8466), and TE Topology (RFC 8795).

## 2. Module Identity, Imports, Features, and Identities

- **Module Name**: `ietf-vn` (revision `2025-03-27`)
- **Namespace**: `urn:ietf:params:xml:ns:yang:ietf-vn`
- **Prefix**: `vn`
- **Imported Modules**:
  - `ietf-yang-types` (`yang`, RFC 6991)
  - `ietf-network` (`nw`, RFC 8345) and `ietf-network-topology` (`nt`, RFC 8345)
  - `ietf-te-types` (`te-types`, RFC 8776)
  - `ietf-te-topology` (`tet`, RFC 8795)
- **Feature**: `multi-src-dest` -- enables selecting one optimal source or destination among multiple candidate endpoints.
- **Typedefs**: `vn-id`, `ap-id`, `vnm-id` (non-empty strings), and `vn-compute-status` (`te-types:te-common-status`).
- **Computation Error Identities** (derived from `vn-computation-error-reason`):
  - `vn-computation-error-not-ready` (MDSC not ready)
  - `vn-computation-error-no-cnc` (dependent CNC unavailable)
  - `vn-computation-error-no-resource` (no available resources in one or more domains)
  - `vn-computation-error-path-not-found` (no feasible path found)
  - `vn-computation-ap-unknown` (unknown source or destination Access Point)

## 3. VN Types and Core Data Model

The YANG schema is identical for both ACTN VN types; the type is inferred from the referenced TE Topology connectivity matrix:

- **Type 1 VN**: Customer models the VN as edge-to-edge abstract links (`vn-member` entries) mapped onto a single abstract TE node's connectivity matrix without specifying underlay paths.
- **Type 2 VN**: Customer additionally specifies intended explicit underlay paths in the referenced abstract TE topology's connectivity matrix (Native/White or Grey underlay topology).

### 3.1 `access-point` Container

- `ap* [id]`: Customer Access Points with optional `pe` (Provider Edge `te-node-id` leafref, allowing AP creation before full customer access details are known), `max-bandwidth`, and `avl-bandwidth`.
- `vn-ap* [id]`: Virtual Network Access Points partitioning an AP across multiple VNs, referencing `vn`, `abstract-node` (constrained via `must` to be TE-enabled), `ltp` (Link Termination Point in the abstract node), and read-only `max-bandwidth`.

### 3.2 `virtual-network` Container

- `vn* [id]`: Each VN carries `te-topology-identifier`, `abstract-node` leafref, `admin-status` (default `up`), read-only `oper-status`, and `vn-level-diversity` (`te-types:te-path-disjointness` across all VN members).
- `vn-member* [id]`: Edge-to-edge link with `src` (`ap`, `vn-ap-id`, optional `multi-src`), `dest` (`ap`, `vn-ap-id`, optional `multi-dest`), `connectivity-matrix-id` leafref, empty extensible `underlay` container (for future augmentations such as SR Policy, RFC 9256), read-only `oper-status`, and read-only `if-selected` boolean (`multi-src-dest`).

### 3.3 `vn-compute` RPC (Pre-Instantiation Mode)

- Computes a full VN as a single entity without instantiating or reserving resources.
- **Input**: Optional `te-topology-identifier` and `abstract-node`, VN-level `path-constraints`, `cos` (`te-types:te-ds-class`, RFC 4124), `optimizations`, `vn-level-diversity`, and `vn-member-list* [id]` (whose per-member constraints/optimizations override VN-level and TE-topology defaults).
- **Output**: Reference to single-node abstract topology (`te-topology-identifier`, `abstract-node`) and per-member `connectivity-matrix-id`, `if-selected`, `compute-status`, and `error-info` (`error-description`, `error-timestamp`, `error-reason`).

## 4. IANA and Security Considerations

- **IANA Registrations**:
  - XML Registry URI: `urn:ietf:params:xml:ns:yang:ietf-vn`.
  - YANG Module Names Registry: `ietf-vn` (prefix `vn`).
- **Security**:
  - Require NETCONF over SSH (RFC 6242) or RESTCONF over TLS 1.3 (RFC 8446) and enforce NACM (RFC 8341).
  - Writable nodes (`ap`, `vn-ap`, `vn`, `vn-member`) can disrupt or hijack customer connectivity; readable state (`oper-status`, `if-selected`) and the `vn-compute` RPC expose tenant topology and service selection.
