# RFC 9903: A YANG Data Model for OSPF Segment Routing over the MPLS Data Plane

- **Source:** [RFC 9903](https://www.rfc-editor.org/info/rfc9903/) (DOI: `10.17487/RFC9903`)
- **Status:** Proposed Standard (December 2025, LSR Working Group, RTG Area)
- **Authors:** Y. Qu, A. Lindem, J. Zhang, I. Chen
- **Scope:** YANG 1.1 configuration and operational state data model (`ietf-ospf-sr-mpls`) for OSPFv2 (RFC 8665) and OSPFv3 (RFC 8666) Segment Routing over MPLS.

## 1. Module Identity and Dependencies

| Attribute          | Value                                           |
| :----------------- | :---------------------------------------------- |
| Module Name        | `ietf-ospf-sr-mpls`                             |
| Revision           | `2025-12-09`                                    |
| XML Namespace      | `urn:ietf:params:xml:ns:yang:ietf-ospf-sr-mpls` |
| Prefix             | `ospf-sr-mpls`                                  |
| Maintained by IANA | No (`N`)                                        |

The module augments `ietf-ospf` (RFC 9129) and `ietf-ospfv3-extended-lsa` (RFC 9587), and imports common SR groupings from `ietf-segment-routing-common` and `ietf-segment-routing-mpls` (RFC 9020).

## 2. Optional YANG Features

1. **`remote-lfa-sr`** (RFC 8102): Adds `use-segment-routing-path` under OSPF interface `remote-lfa` configuration.
2. **`ti-lfa`** (RFC 9855): Enables TI-LFA configuration under OSPF interface fast-reroute with `selection-tie-breakers` (`node-protection` and `srlg-disjoint`, each defaulting to `priority` `128`).

## 3. Configuration Augmentations

- **OSPF Instance:**
  - `sr-mpls:sr-control-plane`: Control-plane enablement and mapping server bindings. Semantic validation requires that prefixes advertised across binding policies MUST NOT overlap.
  - `protocol-srgb`: Protocol-specific SRGB override.
- **OSPF Area:**
  - Presence container `segment-routing` to activate SR-MPLS within a specific area when instance-level SR is enabled.
- **OSPF Interface:**
  - `sr-mpls:igp-interface`: Interface SR-MPLS settings including `neighbor-id` (`inet:ip-address`) on `broadcast` and `non-broadcast` interfaces.
  - Interface FRR `ti-lfa` and `remote-lfa` augmentations.

## 4. Identities and Operational State

### Flag Identities

- **Prefix-SID Flags:** `np-flag`, `m-flag`, `e-flag`, `v-flag`, `l-flag`.
- **Extended Prefix Range Flag (OSPFv2 only):** `ia-flag`.
- **Adj-SID Flags:** `b-flag`, `vi-flag`, `lg-flag`, `g-flag`, `p-flag`.

### Neighbor and LSDB Augmentations

1. **Neighbor Operational State:** `adjacency-sid` carrying `value`, `weight`, and `protection-requested`.
2. **OSPFv2 Opaque LSAs:**
   - **Type 10 (Area) and Type 11 (AS) Extended Prefix Opaque LSAs:** `extended-prefix-range-tlvs` and `prefix-sid-sub-tlvs` (including `mt-id` `0..127`).
   - **Type 10 Extended Link Opaque LSA:** `adj-sid-sub-tlvs` and `lan-adj-sid-sub-tlvs`.
   - **Type 10/11 Router Information Opaque LSAs:** `sr-algorithm-tlv`, `sid-range-tlvs`, `local-block-tlvs`, and `srms-preference-tlv`.
3. **OSPFv3 Extended LSAs:**
   - **Router Information LSA (Area/AS):** SR algorithm, SID/Label range, SRLB, and SRMS preference TLVs.
   - **E-Intra-Area-Prefix, E-Inter-Area-Prefix, E-AS-External, and E-NSSA LSAs:** `ospfv3-extended-prefix-range-tlvs` and `prefix-sid-sub-tlvs`.
   - **E-Link LSA:** `prefix-sid-sub-tlvs`.
   - **E-Router LSA:** `adj-sid-sub-tlvs` and `lan-adj-sid-sub-tlvs`.

## 5. Security and IANA Considerations (Sections 4-5)

- **Transport & Access Control:** NETCONF over SSH/TLS/QUIC or RESTCONF over HTTPS with mutual authentication and NACM (RFC 8341) MUST protect writable SR-MPLS configuration and sensitive LSDB operational telemetry.
- **IANA:** Registers XML namespace `urn:ietf:params:xml:ns:yang:ietf-ospf-sr-mpls` in the IETF XML Registry and module `ietf-ospf-sr-mpls` in the YANG Module Names Registry (`Maintained by IANA?: N`).
