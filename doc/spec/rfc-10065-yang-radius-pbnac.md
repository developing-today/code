# RFC 10065: A YANG Data Model and RADIUS Extension for Policy-Based Network Access Control

- **Source**: [RFC 10065](https://www.rfc-editor.org/info/rfc10065/) (DOI: `https://doi.org/10.17487/RFC10065`)
- **Status**: Proposed Standard (IETF OPSAWG, Operations and Management Area)
- **Published**: October 2026
- **Authors**: Q. Ma (Ed.), Q. Wu, M. Boucadair (Ed.), D. King
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Architecture and Problem Space

Traditional IP-address-based Access Control Lists (ACLs) break down in environments with volatile endpoint addressing such as enterprise WLANs, remote-access VPNs, BYOD fleets, live VM migration, IPv6 temporary privacy addresses (RFC 8981), and NAPT (RFC 3022). RFC 10065 decouples access policy from transient IP addresses by introducing abstract **Endpoint Groups** (`user-group`, `device-group`, `application-group`) across a three-tier Policy-Based Network Access Control (PBNAC) architecture:

1. **Service Orchestrator**: authors intent-level group policies.
2. **SDN Controller / Policy Decision Point (PDP)**: pushes group-based ACLs to Policy Enforcement Points (PEPs) via NETCONF/RESTCONF, or translates group IDs into concrete 5-tuple/IP ACLs for legacy PEPs.
3. **PEP + Network Access Server (NAS) + AAA/RADIUS Server**: authenticates endpoints, assigns group identifiers via RADIUS, and enforces group-to-group or mixed-match ACL rules directly on devices (including via packet encapsulations such as NVO3 Group-Based Policy RFC 9638 / VXLAN).

## 2. YANG Data Model (`ietf-ucl-acl`)

RFC 10065 defines the YANG 1.1 module `ietf-ucl-acl`:

- **Namespace**: `urn:ietf:params:xml:ns:yang:ietf-ucl-acl`
- **Prefix**: `ucl`
- **Revision**: `2026-10-07`
- **Key Imports / Augmentations**: augments `ietf-access-control-list` (RFC 8519) and imports `ietf-schedule` (RFC 9922).

### 2.1 Features and Identities

- **Features**: `schedule`, `match-on-group`, `group`, `mixed-ipv4-group`, `mixed-ipv6-group`, `mixed-ipv4-ipv6-group`, `mixed-eth-group`, `mixed-eth-ipv4-group`, `mixed-eth-ipv6-group`, and `mixed-eth-ipv4-ipv6-group`.
- **Identities**:
  - `group-acl-type` plus 7 mixed ACL type identities combining Ethernet, IPv4, and IPv6 matching with endpoint group matching.
  - `endpoint-group-type` with derived identities `user-group`, `device-group`, and `application-group`.

### 2.2 Three RFC 8519 Augmentations

1. **Endpoint Group Registry (`/acl:acls/ucl:endpoint-groups/endpoint-group* [group-id]`)**:
   - `group-id`: string of length `1..64` octets.
   - `group-type`: identityref derived from `endpoint-group-type`.
2. **ACE Group Matching (`/acl:acls/acl:acl/acl:aces/acl:ace/acl:matches/ucl:endpoint-group`)**:
   - `source-group-id` and `destination-group-id` leafrefs pointing to `/acl:acls/ucl:endpoint-groups/endpoint-group/group-id`, enabled when the enclosing ACL type derives from `ucl:group-acl-type`.
3. **Time-Bounded Enforcement (`/acl:acls/acl:acl/acl:aces/acl:ace/ucl:effective-schedule`)**:
   - Choice between `period` (using `schedule:period-of-time`) and `recurrence` (using `schedule:icalendar-recurrence` from RFC 9922).

## 3. RADIUS Extension (`User-Access-Group-ID`)

Sections 6 and 7 register a new RADIUS extended attribute (RFC 6929) to bind authenticated sessions to endpoint group IDs:

| Field          | Specification                                                                 |
| :------------- | :---------------------------------------------------------------------------- |
| Attribute Name | `User-Access-Group-ID`                                                        |
| Type           | `241.12` (Extended-Type-1, RFC 6929)                                          |
| Data Type      | `string` (RFC 8044)                                                           |
| Length         | `4..67` octets (`1` Type + `1` Length + `1` Extended-Type + `1..64` Group ID) |

### 3.1 Packet Type Applicability (Table 4)

| RADIUS Packet Type                                                | Count | Normative Semantics                                                              |
| :---------------------------------------------------------------- | :---- | :------------------------------------------------------------------------------- |
| `Access-Request`                                                  | `0+`  | Optional hint from NAS to RADIUS server only                                     |
| `Access-Accept`                                                   | `0+`  | Authoritative group assignment; multiple instances encode multi-group membership |
| `Accounting-Request`                                              | `0+`  | NAS enforcement acknowledgment / session audit                                   |
| `CoA-Request`                                                     | `0+`  | Dynamic Change-of-Authorization group update                                     |
| `Access-Reject`, `Access-Challenge`, `CoA-ACK`, `CoA-NACK`, other | `0`   | MUST NOT appear                                                                  |

## 4. Security and Operational Considerations

- **YANG Access Control (NACM)**: Both write and read sensitivity apply to `/endpoint-groups`, `/matches/endpoint-group`, and `/effective-schedule`. Unauthorized writes can bypass access control or cause denial of service; unauthorized reads expose organizational user/device/application segmentation and active enforcement windows.
- **RADIUS Transport Protection**: RADIUS exchanges carrying `User-Access-Group-ID` MUST be protected against eavesdropping and spoofing using IPsec or RADIUS over TLS (RadSec, RFC 6614).
- **Clock Synchronization**: Time-scheduled ACEs (`effective-schedule`) require synchronized clocks across PEPs and controllers to avoid unintended policy gaps at schedule boundaries.

## 5. Verification Checklist for Consumers

- Enforce `group-id` octet length bounds `1..64` consistently across both YANG (`ietf-ucl-acl`) and RADIUS (`241.12`, wire length `4..67`).
- Reject `User-Access-Group-ID` attributes appearing in `Access-Reject`, `Access-Challenge`, `CoA-ACK`, or `CoA-NACK` packets.
- Support multiple `User-Access-Group-ID` instances in `Access-Accept` and `CoA-Request` for multi-group endpoints.
