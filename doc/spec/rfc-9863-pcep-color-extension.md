# RFC 9863: Path Computation Element Protocol (PCEP) Extension for Color

- **RFC**: [RFC 9863](https://www.rfc-editor.org/info/rfc9863/) (DOI `10.17487/RFC9863`)
- **Published**: October 2025
- **Authors**: B. Rajagopalan, V. Beeram, S. Peng, M. Koldychev, G. Mishra
- **Stream / Working Group**: IETF / Path Computation Element (PCE), Routing Area (RTG)
- **Category**: Proposed Standard (Internet Standards Track)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785` (Batch `21513-b712`, Track C `C943-C945`)

## 1. Purpose and Scope

Color is a 32-bit unsigned integer attribute associating a Traffic Engineering (TE) tunnel ([RFC 3209](https://www.rfc-editor.org/info/rfc3209)) or Segment Routing (SR) path ([RFC 8664](https://www.rfc-editor.org/info/rfc8664)) with a routing intent or SLA objective (e.g., low latency) for service-to-path steering ([RFC 9012](https://www.rfc-editor.org/info/rfc9012), [RFC 9256](https://www.rfc-editor.org/info/rfc9256)). This color attribute is distinct from MPLS loop-prevention "thread color" ([RFC 3063](https://www.rfc-editor.org/info/rfc3063)) and IGP "resource/link color" ([RFC 3630](https://www.rfc-editor.org/info/rfc3630), [RFC 5305](https://www.rfc-editor.org/info/rfc5305), [RFC 5329](https://www.rfc-editor.org/info/rfc5329), [RFC 7308](https://www.rfc-editor.org/info/rfc7308)).

RFC 9863 defines PCEP extensions to carry color for any TE path under a stateful PCE model ([RFC 8231](https://www.rfc-editor.org/info/rfc8231), [RFC 8281](https://www.rfc-editor.org/info/rfc8281)), including RSVP-TE ([RFC 8408](https://www.rfc-editor.org/info/rfc8408)) and SR paths, with one strict exception: it **MUST NOT** be used for SR paths established with the SR Policy Association (SRPA) extensions of [RFC 9862](https://www.rfc-editor.org/info/rfc9862/), where color is already encoded in the SR Policy Identifier (Section 1 and Section 2).

## 2. Protocol Extensions (Section 3)

### Color Capability Flag (Section 3.1)

- Carried in the `STATEFUL-PCE-CAPABILITY` TLV of the `OPEN` object (RFC 8231 Section 7.1.1).
- **`C-bit` (Bit `20`, `COLOR-CAPABILITY`)**: Set by a PCE or PCC to advertise support for the PCEP color extension.

### `COLOR` TLV Format (Section 3.2)

Carried optionally inside the `LSP` object of `PCRpt`, `PCUpd`, and `PCInitiate` messages:

| Field    | Size / Value               | Semantics                                        |
| -------- | -------------------------- | ------------------------------------------------ |
| `Type`   | 16 bits (`67`)             | IANA PCEP TLV Type Indicator for `Color`         |
| `Length` | 16 bits (`4`)              | Fixed 4-octet value length                       |
| `Color`  | 32 bits (unsigned integer) | Actual color value; `0` is syntactically allowed |

## 3. Normative Protocol Operation and Error Handling (Section 2)

1. **Duplicate TLV Handling**: Only one `COLOR` TLV SHOULD appear in an `LSP` object. If multiple instances are present, only the first occurrence is processed and all subsequent instances MUST be ignored.
2. **Capability Enforcement**: A PCEP speaker that advertised `C-bit` MUST NOT send a `COLOR` TLV to a peer that has not advertised `C-bit`.
3. **Mutual Exclusion and Precedence with RFC 9862**: A speaker advertising both `C-bit` and SRPA ([RFC 9862](https://www.rfc-editor.org/info/rfc9862/)) MUST NOT send `COLOR` TLV for SR Policy paths. If a `COLOR` TLV appears in an `LSP` object alongside an SRPA `ASSOCIATION` object, the `COLOR` TLV is ignored and the SRPA-encoded color takes precedence.
4. **Unsupported / Invalid Color Value**: If a PCC cannot honor a color value received in `PCUpd` or `PCInitiate` (for example, when color `0` is unsupported for a specific path setup type), the PCC MUST reject the message with `PCErr` Error-Type `19` (`Invalid Operation`), Error-value `31` (`Invalid Color`).
5. **Path Protection Association Consistency**: All LSPs belonging to the same TE tunnel within a Path Protection Association Group ([RFC 8745](https://www.rfc-editor.org/info/rfc8745)) are expected to share the same color. Upon detecting inconsistent color across LSPs in the same Path Protection Association Group, a PCEP speaker MUST reject the message with `PCErr` Error-Type `19` (`Invalid Operation`), Error-value `32` (`Inconsistent Color`).

## 4. IANA Considerations (Section 6)

| PCEP Registry                            | Code Point / Bit | Name / Meaning                   | Status                              |
| ---------------------------------------- | ---------------- | -------------------------------- | ----------------------------------- |
| `PCEP TLV Type Indicators`               | `67`             | `Color`                          | Assigned                            |
| `STATEFUL-PCE-CAPABILITY TLV Flag Field` | Bit `20`         | `COLOR-CAPABILITY`               | Assigned                            |
| `PCEP-ERROR Object` (Error-Type `19`)    | Error-value `31` | `Invalid Color`                  | Assigned                            |
| `PCEP-ERROR Object` (Error-Type `19`)    | Error-value `32` | `Inconsistent Color`             | Assigned                            |
| `LSP-ERROR-CODE TLV Error Code Field`    | Value `9`        | `Deprecated (Unsupported Color)` | Deprecated (early draft allocation) |

## 5. Security and Manageability Considerations (Sections 4-5)

- **Security (Section 4)**: Inherits security properties of [RFC 5440](https://www.rfc-editor.org/info/rfc5440), [RFC 8231](https://www.rfc-editor.org/info/rfc8231), and [RFC 8281](https://www.rfc-editor.org/info/rfc8281). An unauthorized PCE could maliciously assign an incorrect color to an LSP and mis-steer service traffic; protect PCEP sessions with TLS ([RFC 8253](https://www.rfc-editor.org/info/rfc8253)) per [RFC 9325](https://www.rfc-editor.org/info/rfc9325).
- **Manageability (Section 5, following [RFC 6123](https://www.rfc-editor.org/info/rfc6123))**: Implementations SHOULD permit operators to toggle PCEP color capability advertisement, configure color assignments, and inspect operational color state via YANG models (`YANG-TE` / `SR-POLICY-YANG`). No new liveness detection ([RFC 5886](https://www.rfc-editor.org/info/rfc5886)) or other-protocol requirements are introduced.

## 6. Primary References

- [RFC 9863](https://www.rfc-editor.org/info/rfc9863/): Path Computation Element Protocol (PCEP) Extension for Color
- [RFC 9862](https://www.rfc-editor.org/info/rfc9862/): Path Computation Element Communication Protocol (PCEP) Extensions for Segment Routing (SR) Policy Candidate Paths
- [RFC 8231](https://www.rfc-editor.org/info/rfc8231): PCEP Extensions for Stateful PCE
- [RFC 8745](https://www.rfc-editor.org/info/rfc8745): PCEP Extensions for Associating Working and Protection LSPs with Stateful PCE
