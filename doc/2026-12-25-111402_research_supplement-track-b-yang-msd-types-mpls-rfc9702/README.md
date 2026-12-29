# Research Supplement: RFC 9702 -- YANG Data Model for MSD Types and MPLS MSD

- **Track / Cells**: Track B (`B895-B897`)
- **Batch**: `21513-b676` (`offset-producer-seat`)
- **References**: Refs #21513, Refs #18437, Refs #20785
- **Primary Source**: [RFC 9702: YANG Data Model for Maximum Segment Identifier (SID) Depth (MSD) Types and MPLS MSD](https://www.rfc-editor.org/info/rfc9702/) (DOI: [10.17487/RFC9702](https://doi.org/10.17487/RFC9702))
- **Publication Metadata**: January 2025 | Proposed Standard | MPLS WG (RTG Area) | Authors: Y. Qu, A. Lindem, S. Litkowski, J. Tantsura

## 1. Executive Scope

RFC 9702 defines two NMDA-compliant (RFC 8342) YANG 1.1 (RFC 7950) modules to expose router Maximum Segment Identifier (SID) Depth (MSD) hardware capabilities over NETCONF (RFC 6241) and RESTCONF (RFC 8040):

1. **`iana-msd-types`** (`urn:ietf:params:xml:ns:yang:iana-msd-types`, revision `2025-01-10`): An IANA-maintained module mirroring the IANA "IGP MSD-Types" registry across both MPLS and SRv6 data planes.
2. **`ietf-mpls-msd`** (`urn:ietf:params:xml:ns:yang:ietf-mpls-msd`, prefix `mpls-msd`): Augments the IETF MPLS base model (`ietf-mpls`, RFC 8960) and routing RIB model (`ietf-routing`, RFC 8349) with read-only Node MSD and Link MSD operational state as defined in RFC 8476 (OSPF) and RFC 8491 (IS-IS).

## 2. Identity Hierarchy in `iana-msd-types` (Sections 2.1, 4.1, 6.2)

RFC 9702 introduces a `Data Plane` column to the IANA "IGP MSD-Types" registry and organizes identities hierarchically under `msd-base`:

| IGP MSD-Types Value | Registry Name            | Data Plane Base Identity | YANG Identity Name         | Reference                     |
| ------------------- | ------------------------ | ------------------------ | -------------------------- | ----------------------------- |
| 1                   | Base MPLS Imposition MSD | `msd-base-mpls`          | `base-mpls-imposition-msd` | RFC 8491 / 8476 / 8664 / 8814 |
| 2                   | ERLD-MSD                 | `msd-base-mpls`          | `erld-msd`                 | RFC 8662 / RFC 9088           |
| 41                  | SRH Max SL               | `msd-base-srh`           | `srh-max-sl`               | RFC 9352                      |
| 42                  | SRH Max End Pop          | `msd-base-srh`           | `srh-max-end-pop`          | RFC 9352                      |
| 44                  | SRH Max H.encaps         | `msd-base-srh`           | `srh-max-h-encaps`         | RFC 9352                      |
| 45                  | SRH Max End D            | `msd-base-srh`           | `srh-max-end-d`            | RFC 9352                      |

IANA Governance Rule: New MSD types MUST NOT be edited directly into `iana-msd-types`; they are registered first in `IGP MSD-Types`, and IANA derives new identities automatically (`msd-base-<dataplane>` for new data planes, lowercase hyphenated names for MSD types, omitting reserved/unassigned values `0`, `3-40`, `43`, `46-250`, `251-255`).

## 3. Operational State Tree in `ietf-mpls-msd` (Sections 2.2, 3, 4.2)

Both augmentations expose `config false` read-only hardware capability lists keyed by `msd-type` (`identityref` rooted at `iana-msd-types:msd-base-mpls`) with `msd-value` (`uint8`, `0-255`, where `0` denotes inability to support a SID stack of any depth):

- **Node MSD** (`/rt:routing/mpls:mpls/node-msds/node-msd`): Smallest MSD value supported by the node across all of its links for a given `msd-type`.
- **Link MSD** (`/rt:routing/mpls:mpls/mpls:interfaces/mpls:interface/link-msds/link-msd`): Per-interface SID stack depth capability.

## 4. Security Considerations and Architecture Takeaways (Section 5)

- **Transport & Access Control**: Require NETCONF over SSH (RFC 6242) or RESTCONF over TLS 1.3 (RFC 8446), gated by NACM (RFC 8341).
- **DoS Exposure**: Read access to `/rt:routing/mpls:mpls/.../node-msds` and `link-msds` reveals exact router hardware SID-stack limits, which attackers could exploit to craft unprocessable oversized label stacks. Restrict read permissions via NACM to authorized PCE/controller principals.
- **Codegen & Schema Sync**: YANG-based telemetry pipelines should import `iana-msd-types` as an external IANA-synchronized dependency rather than hardcoding MSD enums.
