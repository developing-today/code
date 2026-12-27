# RFC 9902: A YANG Data Model for IS-IS Segment Routing over the MPLS Data Plane

- **Source:** [RFC 9902](https://www.rfc-editor.org/info/rfc9902/) (DOI: `10.17487/RFC9902`)
- **Status:** Proposed Standard (December 2025, LSR Working Group, RTG Area)
- **Authors:** S. Litkowski, Y. Qu, A. Lindem, I. Chen, J. Tantsura
- **Scope:** YANG 1.1 configuration and operational state data model (`ietf-isis-sr-mpls`) for IS-IS Segment Routing over MPLS (RFC 8667).

## 1. Module Identity and Dependencies

| Attribute          | Value                                           |
| :----------------- | :---------------------------------------------- |
| Module Name        | `ietf-isis-sr-mpls`                             |
| Revision           | `2025-12-09`                                    |
| XML Namespace      | `urn:ietf:params:xml:ns:yang:ietf-isis-sr-mpls` |
| Prefix             | `isis-sr-mpls`                                  |
| Maintained by IANA | No (`N`)                                        |

The module augments `ietf-isis` (RFC 9130) and imports common Segment Routing groupings from `ietf-segment-routing-common` and `ietf-segment-routing-mpls` (RFC 9020).

## 2. Optional YANG Features

1. **`remote-lfa-sr`** (RFC 8102): Adds boolean `use-segment-routing-path` under IS-IS `remote-lfa` configuration to compute Remote LFA repair paths using SR-MPLS label stacks.
2. **`ti-lfa`** (RFC 9855): Enables Topology-Independent Loop-Free Alternate (TI-LFA) configuration under `fast-reroute/lfa`, `level-1`, and `level-2`, including `selection-tie-breakers`:
   - `node-protection` (default `priority` `128`, lower value preferred)
   - `srlg-disjoint` (default `priority` `128`, lower value preferred)

## 3. Configuration Augmentations

- **IS-IS Instance (`/isis:isis`):**
  - `sr-mpls:sr-control-plane`: `enabled` flag, `bindings/advertise/policies` (mapping server advertisement policies), and `bindings/receive` (accepting mapping server advertisements).
  - `protocol-srgb`: Optional protocol-specific Segment Routing Global Block (SRGB) overriding the global SRGB.
- **IS-IS Interface (`/isis:interface`):**
  - `sr-mpls:igp-interface`: Per-interface SR-MPLS parameters, including `neighbor-system-id` for Adjacency-SID configuration on `broadcast` interfaces.
  - Interface FRR augmentations for `remote-lfa-sr` and `ti-lfa`.

## 4. Operational State, LSDB, and TLV Encoding

### SID TLV Encoding (`sid-tlv-encoding`)

The `sid-tlv-encoding` choice models the two RFC 8667 wire encodings:

- `label-value`: 20-bit MPLS label (`0..1048575`), used when flags `V=1` and `L=1`.
- `index-value`: 32-bit SID index, used when flags `V=0` and `L=0`.

### Adjacency and LSDB Augmentations

1. **Adjacency Operational State:** `adjacency-sid` entries carrying `value`, `address-family`, `weight`, and `protection-requested`.
2. **Router Capabilities TLV:**
   - `sr-capability`: Flags (`mpls-ipv4`, `mpls-ipv6`) and `global-blocks` (SRGB ranges).
   - `sr-algorithms`: Supported SR algorithms.
   - `local-blocks`: Segment Routing Local Block (SRLB) ranges.
   - `srms-preference`: Segment Routing Mapping Server preference (`0..255`).
3. **Neighbor Sub-TLVs (Extended and MT IS Neighbors):** `adj-sid-sub-tlvs` with flag identities `f-flag`, `b-flag`, `vi-flag`, `lg-flag`, `s-flag`, and `pe-flag`.
4. **Prefix Sub-TLVs (Extended and MT IPv4/IPv6 Reachability):** `prefix-sid-sub-tlvs` with flag identities `r-flag`, `n-flag`, `p-flag`, `e-flag`, `v-flag`, and `l-flag`.
5. **SID/Label Binding TLVs:**
   - `sid-binding-tlvs` (TLV Type `149`)
   - `mt-sid-binding-tlvs` (TLV Type `150`)
   - Binding flag identities: `af-flag`, `m-flag`, `sf-flag`, `d-flag`, `a-flag`.

## 5. Security and IANA Considerations (Sections 4-5)

- **Transport & Access Control:** Management access MUST use secure transports (NETCONF over SSH/TLS/QUIC or RESTCONF over HTTPS) with mutual authentication and NACM (RFC 8341).
- **Sensitive Writable Nodes:** Misconfiguration of `segment-routing`, `protocol-srgb`, interface `segment-routing`, or `ti-lfa` can cause traffic blackholing, routing loops, or label collisions across the MPLS domain.
- **IANA:** Registers the XML namespace `urn:ietf:params:xml:ns:yang:ietf-isis-sr-mpls` in the IETF XML Registry and the `ietf-isis-sr-mpls` module in the YANG Module Names Registry.
