# RFC 9862: PCEP Extensions for Segment Routing (SR) Policy Candidate Paths

- **RFC**: [RFC 9862](https://www.rfc-editor.org/info/rfc9862/) (DOI `10.17487/RFC9862`)
- **Published**: October 2025
- **Authors**: M. Koldychev, S. Sivabalan, S. Sidor, C. Barth, S. Peng, H. Bidgoli
- **Stream / Working Group**: IETF / Path Computation Element (PCE), Routing Area (RTG)
- **Category**: Proposed Standard (Internet Standards Track)
- **Updates**: [RFC 8231](https://www.rfc-editor.org/info/rfc8231) (Section 5.8.2)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785` (Batch `21513-b712`, Track B `B943-B945`)

## 1. Architecture and Mapping to RFC 9256

RFC 9862 extends PCEP ([RFC 5440](https://www.rfc-editor.org/info/rfc5440), [RFC 8664](https://www.rfc-editor.org/info/rfc8664), [RFC 8697](https://www.rfc-editor.org/info/rfc8697), [RFC 9603](https://www.rfc-editor.org/info/rfc9603)) so stateful PCEs and PCCs can signal Segment Routing (SR) Policy Candidate Paths ([RFC 9256](https://www.rfc-editor.org/info/rfc9256)) for both SR-MPLS (Path Setup Type `1`) and SRv6 (Path Setup Type `3`, [RFC 8408](https://www.rfc-editor.org/info/rfc8408)).

- **SR Policy <-> PCEP Association**: Represented by a new Association Type `6` (`SR Policy Association`, SRPA).
- **Candidate Path <-> PCEP LSP**: Each LSP object within an SRPA represents one Candidate Path (encoding a single segment list; multipath is out of scope).
- **Single-SRPA Invariant**: A given LSP MUST belong to at most one SRPA; joining more than one triggers `PCErr` Error-Type `26`, Error-value `7` (`Cannot join the association group`).
- **Mandatory SRPA**: If both peers advertised SRPA Type `6` in `ASSOC-Type-List`, an SRPA MUST be assigned to all SR Policy LSPs; otherwise the receiver sends `PCErr` Error-Type `6`, Error-value `22` (`Missing SR Policy Association`).

## 2. SR Policy Association (SRPA) Encoding (Section 4)

### Association Parameters (Section 4.4)

To eliminate multi-speaker association race conditions, all PCEP speakers derive identical association parameters from `<Headend, Color, Endpoint>`:

- **Association Type**: `6` (`SR Policy Association`).
- **Association Source**: IPv4 or IPv6 Headend address.
- **Association ID (16-bit)**: Always `1`.
- **Extended Association ID TLV (Type `31`, mandatory)**: Length `8` octets (IPv4) or `20` octets (IPv6); carries a non-zero 32-bit `Color` and 4-byte/16-byte `Endpoint` (`0.0.0.0` or `::` for Color-Only steering per RFC 9256 Section 8.8). If neither `END-POINTS` nor `LSP-IDENTIFIERS` TLV is present, the destination is extracted from `Endpoint`.

SR Policy Identifiers (`<Headend, Color, Endpoint>`) and Candidate Path Identifiers (`<Protocol-Origin, Originator, Discriminator>`) MUST NOT change during a PCEP session, and no two Candidate Paths in the same SR Policy may share a Candidate Path Identifier. Violations trigger `PCErr` Error-Type `26`, Error-value `20` or `21`.

### SRPA Association Information TLVs (Section 4.5)

Only one instance of each TLV type is processed per SRPA; duplicates MUST be silently ignored. Missing mandatory TLVs trigger `PCErr` Error-Type `6`, Error-value `21` (`Missing SR Policy Mandatory TLV`).

| TLV Name                    | Type | Requirement | Length / Format                       | Notes                                                                                                                                                                                                                            |
| --------------------------- | ---- | ----------- | ------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `SRPOLICY-POL-NAME`         | `56` | Optional    | Variable (`> 0`, 4-octet zero-padded) | Printable ASCII ([RFC 20](https://www.rfc-editor.org/info/rfc20)), no NULL; recommended max 255 bytes.                                                                                                                           |
| `SRPOLICY-CPATH-ID`         | `57` | Mandatory   | Fixed `28` bytes                      | 8-bit `Proto-Origin` (per [RFC 9857](https://www.rfc-editor.org/info/rfc9857) Section 8.4; `10` in `PCInitiate`), 24-bit Reserved, 32-bit `Originator ASN` (`0` if unset), 128-bit `Originator Address`, 32-bit `Discriminator`. |
| `SRPOLICY-CPATH-NAME`       | `58` | Optional    | Variable (`> 0`, 4-octet zero-padded) | Printable ASCII, no NULL; recommended max 255 bytes.                                                                                                                                                                             |
| `SRPOLICY-CPATH-PREFERENCE` | `59` | Optional    | Fixed `4` bytes                       | 32-bit unsigned `Preference`; defaults to `100` when absent.                                                                                                                                                                     |

## 3. SR Policy Signaling Extensions (Section 5)

### OPEN Object: `SRPOLICY-CAPABILITY` TLV (Type `71`, Length `4`)

Must be exchanged in `OPEN` alongside `ASSOC-Type-List` containing Type `6`. Receiving an SRPA without `SRPOLICY-CAPABILITY` exchanged MUST trigger `PCErr` Error-Type `10`, Error-value `44` (`Missing SRPOLICY-CAPABILITY TLV`) and session closure (Section 5.1).

| Bit (MSB=0) | Flag     | Meaning                                                               |
| ----------- | -------- | --------------------------------------------------------------------- |
| `27`        | `L-flag` | Stateless Operation (`PCReq`/`PCRep` support for SR Policy)           |
| `29`        | `I-flag` | Invalidation (`INVALIDATION` TLV support)                             |
| `30`        | `E-flag` | Explicit NULL Label Policy (`EXPLICIT-NULL-LABEL-POLICY` TLV support) |
| `31`        | `P-flag` | Computation Priority (`COMPUTATION-PRIORITY` TLV support)             |

### LSP Object TLVs (Section 5.2)

- **`COMPUTATION-PRIORITY` (Type `68`, Length `4`)**: 8-bit `Priority` (`0` = highest priority; default `128` when absent and `P-flag=1`) + 24-bit Reserved.
- **`EXPLICIT-NULL-LABEL-POLICY` (Type `69`, Length `4`)**: 8-bit `ENLP` (values in IANA `SR Policy ENLP Values` from [RFC 9830](https://www.rfc-editor.org/info/rfc9830) Section 6.10) + 24-bit Reserved. Applicable only to SR-MPLS; MUST be ignored for SRv6 Policies.
- **`INVALIDATION` (Type `70`, Length `4`)**: 8-bit `Oper` flags (Bit `7` = `D` Dropping; set to `0` by PCE, ignored by PCC), 8-bit `Config` flags (Bit `7` = `D` Drop enabled), 16-bit Reserved. Drop-Upon-Invalid applies to the entire SR Policy whenever any Candidate Path enables it; when all Candidate Paths become invalid, the highest-preference Candidate Path with Drop-Upon-Invalid enabled enters the drop state (`O-flag=UP`, possibly empty `ERO`, `Oper.D=1`, Section 5.2.3.1).

## 4. Update to RFC 8231 (Section 5.3)

Section 5.8.2 of [RFC 8231](https://www.rfc-editor.org/info/rfc8231) is updated so it no longer applies to SR Policy LSPs (Path Setup Types `1` and `3`). A PCC MAY delegate an SR Policy LSP directly via `PCRpt` without first sending `PCReq`/`PCRep`. Peers MUST NOT send `PCReq`/`PCRep` for SR Policy LSPs unless `L-flag=1` in `SRPOLICY-CAPABILITY`. RSVP-TE and other LSP types remain governed by RFC 8231 Section 5.8.2.

## 5. IANA Summary (Section 6)

- **ASSOCIATION Type Field**: `6` (`SR Policy Association`).
- **PCEP TLV Type Indicators**: `56` (`SRPOLICY-POL-NAME`), `57` (`SRPOLICY-CPATH-ID`), `58` (`SRPOLICY-CPATH-NAME`), `59` (`SRPOLICY-CPATH-PREFERENCE`), `68` (`COMPUTATION-PRIORITY`), `69` (`EXPLICIT-NULL-LABEL-POLICY`), `70` (`INVALIDATION`), `71` (`SRPOLICY-CAPABILITY`).
- **PCEP-ERROR Object**: Error-Type `6` values `21` and `22`; Error-Type `10` value `44`; Error-Type `26` values `20` and `21`.
- **TE-PATH-BINDING TLV Flag Field**: Bit `1` marked `Deprecated (Specified-BSID-only)` (BSID conflicts use Error-Type `32`, Error-value `2` per [RFC 9604](https://www.rfc-editor.org/info/rfc9604)).
- **New Flag Registries (IETF Review)**: `SR Policy Invalidation Operational Flags` (Bit `7`: `D`), `SR Policy Invalidation Configuration Flags` (Bit `7`: `D`), and `SR Policy Capability TLV Flag Field` (Bits `27, 29, 30, 31`).

## 6. Security and Manageability Considerations (Sections 7-8)

- SRPA objects and TLVs reveal SR Policy topology and intent to eavesdroppers; activate only over authenticated, encrypted PCEP sessions using TLS (PCEPS, [RFC 8253](https://www.rfc-editor.org/info/rfc8253)) following [RFC 9325](https://www.rfc-editor.org/info/rfc9325).
- Implementations MUST allow operators to inspect SR Policy Identifiers and Candidate Path Identifiers advertised in SRPA objects, and SHOULD expose peer-advertised capabilities and LSPs per SR Policy Identifier (Section 8.4).

## 7. Primary References

- [RFC 9862](https://www.rfc-editor.org/info/rfc9862/): Path Computation Element Communication Protocol (PCEP) Extensions for Segment Routing (SR) Policy Candidate Paths
- [RFC 9256](https://www.rfc-editor.org/info/rfc9256): Segment Routing Policy Architecture
- [RFC 8231](https://www.rfc-editor.org/info/rfc8231): PCEP Extensions for Stateful PCE
- [RFC 8697](https://www.rfc-editor.org/info/rfc8697): PCEP Extensions for Establishing Relationships between Sets of LSPs
