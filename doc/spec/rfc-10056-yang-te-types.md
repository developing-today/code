# RFC 10056: Common YANG Data Types for Traffic Engineering

- **Source**: [RFC 10056](https://www.rfc-editor.org/info/rfc10056/) (DOI: `https://doi.org/10.17487/RFC10056`)
- **Status**: Proposed Standard (IETF TEAS Working Group, Routing Area)
- **Published**: November 2026
- **Authors**: I. Busi, A. Guo, X. Liu, T. Saad, I. Bryskin
- **Obsoletes**: RFC 8776
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Scope and Module Architecture

RFC 10056 defines reusable YANG 1.1 data types, identities, and groupings for Traffic Engineering (TE) models, obsoleting RFC 8776 to align with newer IETF TE, PCEP, and YANG Push conventions. It ships two standalone modules, both carrying revision date `2026-11-17`:

| Module                 | XML Namespace                                      | Prefix            | Primary Role                                                      |
| :--------------------- | :------------------------------------------------- | :---------------- | :---------------------------------------------------------------- |
| `ietf-te-types`        | `urn:ietf:params:xml:ns:yang:ietf-te-types`        | `te-types`        | Technology-agnostic TE identities, typedefs, and groupings        |
| `ietf-te-packet-types` | `urn:ietf:params:xml:ns:yang:ietf-te-packet-types` | `te-packet-types` | Packet-specific bandwidth profiles, delay, loss, and IPPM metrics |

`ietf-te-types` imports `ietf-inet-types`, `ietf-yang-types` (RFC 9911), `ietf-routing-types` (RFC 8294), and `ietf-network` / `ietf-network-topology` (RFC 8345). Neither module defines top-level data nodes; both are consumed by TE tunnel, topology, and service models such as `ietf-te` (RFC 10057).

## 2. Core Additions and Delta vs. RFC 8776

### 2.1 Technology-Agnostic Identities (`ietf-te-types`)

1. **Provisioning and Path Computation Diagnostics**:
   - `lsp-provisioning-error-reason` for signaling/provisioning failure attribution.
   - `path-computation-error-reason` and derived identities mapping PCEP `NO-PATH-VECTOR` bits 19-22 and 24-31, plus YANG-only error identities `no-topology` and `no-dependent-server` for controller-level computation failures that have no wire-level PCEP equivalent.
2. **Association, Admin State, and Restoration**:
   - `association-type-diversity` (aligned with RFC 8800).
   - `tunnel-admin-state-auto` for controller-driven automatic administrative transitions.
   - `lsp-restoration-restore-none` and `restoration-scheme-rerouting` to separate no-restoration from dynamic rerouting behavior.
3. **Metrics, Optimization, and SVEC**:
   - `path-metric-optimization-type`, `link-path-metric-type`, and `link-metric-type` (with derived metric identities) to cleanly distinguish link-level metrics from end-to-end path metrics.
   - `svec-objective-function-type` and `svec-metric-type` for Synchronized Vector (SVEC) multi-path computation requests.
4. **Protocol Origin**:
   - `protocol-origin-type` with concrete identities `protocol-origin-api`, `protocol-origin-pcep`, and `protocol-origin-bgp`.

### 2.2 Typedefs and Groupings (`ietf-te-types`)

- `path-type` typedef enumerating `primary-path`, `secondary-path`, `primary-reverse-path`, and `secondary-reverse-path`.
- `explicit-route-hop-with-srlg` grouping extending explicit route hops with Shared Risk Link Group (SRLG) constraints.
- `encoding-and-switching-type` grouping packaging GMPLS/TE LSP encoding and switching capability fields.
- `te-generic-node-id` grouping supporting uniform TE node identification across dotted-quad and topology-scoped identifiers.

### 2.3 Packet-Specific Extensions (`ietf-te-packet-types`)

- `bandwidth-profile-type` supporting MEF 10.3, RFC 2697 (single-rate three-color marker), and RFC 2698 (two-rate three-color marker).
- `bandwidth-profile-parameters` grouping modeling `CIR`, `CBS`, `EIR`, `EBS`, `PIR`, and `PBS`.
- `te-packet-path-bandwidth` and `te-packet-link-bandwidth` for packet bandwidth accounting.
- Performance metrics: `link-metric-delay-variation`, `path-metric-delay-variation`, `link-metric-loss`, and `path-metric-loss` (loss encoded in `0.000003%` increments), plus IPPM `gauge64`-based performance groupings.

### 2.4 Deprecations and Obsoleted Nodes

- **Deprecated**: `tiebreakers` container in favor of the streamlined `tiebreaker` leaf.
- **Obsoleted**: `of-minimize-agg-bandwidth-consumption`, `of-minimize-load-most-loaded-link`, `of-minimize-cost-path-set`, `lsp-protection-reroute-extra`, and `lsp-protection-reroute`.

## 3. Data Validation and Invariants

- All `ietf-te-types` and `ietf-te-packet-types` definitions MUST compile cleanly under YANG 1.1 (`yang-version 1.1`).
- Loss metric encodings MUST preserve the `0.000003%` step resolution so YANG values map losslessly to IGP-TE and BGP-LS telemetry encodings.
- Implementations migrating from RFC 8776 MUST stop emitting obsoleted objective-function and reroute identities and migrate consumers from the deprecated `tiebreakers` container to `tiebreaker`.
- Path computation servers returning YANG-only errors (`no-topology`, `no-dependent-server`) MUST NOT attempt to map them onto unassigned PCEP `NO-PATH-VECTOR` bits.

## 4. Security and Operational Considerations

RFC 10056 follows the RFC 9907 YANG security considerations template:

- **Transport and Access Control**: Modules importing `ietf-te-types` or `ietf-te-packet-types` are expected to be accessed via NETCONF or RESTCONF over authenticated, encrypted transports (SSH, TLS 1.3 per RFC 9846, or QUIC) with mutual authentication and Network Configuration Access Control Model (NACM, RFC 8341) enforcement.
- **Topology Sensitivity**: Because the modules define only reusable types and groupings, they expose no direct writable or readable data nodes on their own. However, importing modules MUST document sensitivity for topology-revealing groupings including `explicit-route-hop`, `record-route-state`, and `te-topology-identifier`, whose unauthorized disclosure reveals internal network layout and traffic engineering policies.

## 5. Verification Checklist for Consumers

- Validate YANG module revision pinning (`2026-11-17`) and namespace URIs when referencing `te-types` or `te-packet-types`.
- Confirm enum/identity mappings cover both PCEP `NO-PATH-VECTOR` bits (19-22, 24-31) and YANG-only computation error identities.
- Verify MEF 10.3 / RFC 2697 / RFC 2698 bandwidth profile parameter validation (`CIR`/`CBS`/`EIR`/`EBS`/`PIR`/`PBS`) rejects negative or inconsistent bounds.
