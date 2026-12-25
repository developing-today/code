# RFC 9778 (BCP 57): IANA Considerations for Internet Group Management Protocols

- Batch: `21513-b693` (Track E: `E916-E918`)
- Issues: `Refs #21513`, `Refs #18437`, `Refs #20785`
- Primary Source: [RFC 9778 / BCP 57](https://www.rfc-editor.org/info/rfc9778/) -- _IANA Considerations for Internet Group Management Protocols_ (B. Haberman, Ed., IETF PIM WG, March 2025, Best Current Practice; obsoletes RFC 3228)
- Companion Standards: [RFC 9776 / STD 100](https://www.rfc-editor.org/info/rfc9776/) (IGMPv3) and [RFC 9777 / STD 101](https://www.rfc-editor.org/info/rfc9777/) (MLDv2 for IPv6)

## 1. Scope and Purpose

RFC 9778 unifies IANA allocation governance across IPv4 IGMP (STD 100) and IPv6 MLD (STD 101), obsoleting RFC 3228. Registration policies follow RFC 8126 (BCP 26). By tightening IGMP and IGMP/MLD Flags allocations to Standards Action, BCP 57 ensures high visibility for firewalls, intrusion detection systems, and multicast snooping implementations that parse these header fields.

## 2. Type and Code Field Registries

| Protocol        | Registry                                | Allocation Policy          | Normative Notes                                                                                                |
| --------------- | --------------------------------------- | -------------------------- | -------------------------------------------------------------------------------------------------------------- |
| **IGMP (IPv4)** | `IGMP Type Numbers`                     | **Standards Action**       | Updated from RFC 3228; registry references updated to RFC 9778                                                 |
| **IGMP (IPv4)** | `"Code" Fields` (for existing Types)    | **Standards Action**       | Code values are scoped per Type; any document defining a new IGMP Type MUST specify its Code assignment policy |
| **MLD (IPv6)**  | ICMPv6 Parameters (`icmpv6-parameters`) | **IETF Review** (RFC 4443) | MLD Type and Code fields remain governed by the ICMPv6 Type/Code registries                                    |

## 3. Unified IGMP/MLD Flags Registries

RFC 9778 creates two unified bit-flag registries shared across IGMPv3 (STD 100) and MLDv2 (STD 101), with bit numbering matching the packet diagrams in STD 100 Sections 4.1-4.2 and STD 101 Sections 5.1-5.2:

### 3.1 IGMP/MLD Query Message Flags

- **Registration Policy**: **Standards Action**.
- **Initial Entries**:
  - Bit `0`: `E` (Extension, [RFC 9279](https://www.rfc-editor.org/info/rfc9279/))
  - Bits `1-3`: Unassigned

### 3.2 IGMP/MLD Report Message Flags

- **Registration Policy**: **Standards Action**.
- **Initial Entries**:
  - Bit `0`: `E` (Extension, [RFC 9279](https://www.rfc-editor.org/info/rfc9279/))
  - Bits `1-15`: Unassigned

## 4. Security Rationale and Conformance Invariants

1. **Middlebox & IDS Visibility**: Security analyzers (firewalls, NIDS) depend on unambiguous parsing of IGMP/MLD Type, Code, and Flags fields; unrecognized values can cause either traffic blackholing (fail-closed) or attack bypass (fail-open).
2. **Code Policy Completeness**: Any future specification requesting a new IGMP Type number MUST explicitly define the allocation policy for its associated Code field.
3. **Cross-Protocol Bit Alignment**: Implementations supporting both IGMPv3 and MLDv2 MUST interpret Query Flag bit `0` (`E`) and Report Flag bit `0` (`E`) identically per RFC 9279 and treat unassigned bits (`1-3` in Queries, `1-15` in Reports) strictly per STD 100 / STD 101 rules.
