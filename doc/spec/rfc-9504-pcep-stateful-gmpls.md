# RFC 9504: PCEP Extensions for Stateful PCE Usage in GMPLS-Controlled Networks

- **RFC**: [RFC 9504](https://www.rfc-editor.org/info/rfc9504/)
- **Title**: Path Computation Element Communication Protocol (PCEP) Extensions for Stateful PCE Usage in GMPLS-Controlled Networks
- **Published**: December 2023
- **Status**: Proposed Standard (Updated by RFC 9756)
- **Stream / Working Group**: IETF / PCE Working Group (Routing Area)
- **Authors**: Y. Lee, H. Zheng, O. Gonzalez de Dios, V. Lopez, Z. Ali
- **DOI**: `10.17487/RFC9504`

## 1. Scope and Applicability

RFC 9504 specifies Path Computation Element Communication Protocol (PCEP) extensions that enable stateful PCE operation -- including passive stateful reporting, active stateful delegation and update (RFC 8231), and PCE-initiated LSP setup and teardown (RFC 8281) -- in Generalized Multiprotocol Label Switching (GMPLS) networks. It builds on the stateless GMPLS PCEP extensions defined in RFC 8779 and supports non-packet optical and TDM technologies including Wavelength Switched Optical Networks (WSON), Optical Transport Networks (OTN), SONET/SDH, Time-Division Multiplexing (TDM), Layer-2 Switch Capable (L2SC), and Lambda Switch Capable (LSC) networks, as well as Explicit Label Control (ELC) and GMPLS end-to-end recovery/protection (RFC 4872, RFC 4873).

## 2. Capability Advertisement (`GMPLS-CAPABILITY` TLV)

RFC 9504 extends the `GMPLS-CAPABILITY` TLV (Type 45, carried in the `OPEN` object) with three new stateful GMPLS capability flags. Both the PCC and the PCE MUST advertise matching flags for a given stateful GMPLS operation to be active on a PCEP session:

| Bit | Flag | Name                           | Meaning                                                            |
| --- | ---- | ------------------------------ | ------------------------------------------------------------------ |
| 31  | `R`  | `LSP-REPORT-CAPABILITY`        | Peer supports stateful GMPLS LSP state reporting (`PCRpt`)         |
| 30  | `U`  | `LSP-UPDATE-CAPABILITY`        | Peer supports stateful GMPLS LSP updates (`PCUpd`)                 |
| 29  | `I`  | `LSP-INSTANTIATION-CAPABILITY` | Peer supports PCE-initiated GMPLS LSP instantiation (`PCInitiate`) |

If a peer receives a stateful GMPLS message (`PCRpt`, `PCUpd`, or `PCInitiate`) without the corresponding capability bit negotiated in `OPEN`, it MUST reject the message with the corresponding `PCEP-ERROR` code (Error-Type 19, Error-values 25, 26, or 27).

## 3. Stateful GMPLS Message and Object Extensions

### 3.1 `LSP-EXTENDED-FLAG` TLV Extensions

RFC 9504 defines GMPLS-specific flags inside the `LSP-EXTENDED-FLAG` TLV (RFC 9357) carried within the `LSP` object:

| Bits | Flag | Semantics                                                                    |
| ---- | ---- | ---------------------------------------------------------------------------- |
| 0    | `G`  | GMPLS LSP flag: set to `1` to indicate a GMPLS-controlled LSP                |
| 1    | `B`  | Directionality: `0` = unidirectional LSP, `1` = bidirectional co-routed LSP  |
| 2-3  | `RG` | Routing Granularity: `00` = reserved, `01` = node, `10` = link, `11` = label |

### 3.2 Generalized `END-POINTS` Object in Stateful Messages

When the `G` flag is set in `LSP-EXTENDED-FLAG`, stateful PCEP messages (`PCRpt`, `PCUpd`, and `PCInitiate`) MUST carry the `END-POINTS` object using the Generalized Endpoint object type (RFC 8779):

- The Generalized `END-POINTS` object MUST carry the `LABEL-REQUEST` TLV to convey GMPLS switching type, encoding type, and G-PID.
- Only `LABEL-REQUEST` is permitted in this context; `LABEL-SET` MUST NOT be carried in the Generalized `END-POINTS` object of stateful messages.
- For unnumbered interfaces, the `UNNUMBERED-ENDPOINT` TLV MUST be included alongside `LABEL-REQUEST`.
- If a Generalized `END-POINTS` object is received for a non-GMPLS LSP (where `G` is not set), the receiver MUST respond with Error-Type 19, Error-value 28.
- If `LABEL-REQUEST` is absent when required, the receiver MUST respond with Error-Type 6, Error-value 20.

### 3.3 Route Exclusion: LSP Exclusion XRO Subobject

To allow path computation and reoptimization to exclude routes already traversed by another stateful LSP, RFC 9504 defines a new Exclude Route Object (`XRO`) subobject:

- **Subobject Name**: LSP Exclusion Subobject
- **XRO Subobject Type**: `11`
- **`X`-bit**: `0` = mandatory exclusion, `1` = desired (best-effort) exclusion
- **Fields**: `X` (1 bit), `Type = 11` (7 bits), `Length` (8 bits), `Reserved = 0` (8 bits), `Flags` (8 bits, unassigned, Standards Action IANA registry), followed by a variable-length printable ASCII `Symbolic Path Name` without a NULL terminator.
- **Uniqueness**: The `Symbolic Path Name` uniquely identifies an LSP within the scope of the PCC / headnode. If the PCE cannot locate LSP state for the referenced symbolic name during exclusion processing, it returns Error-Type 19, Error-value 24.

```text
 0                   1                   2                   3
 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|X|  Type = 11  |     Length    |   Reserved    |     Flags     |
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|                                                               |
//                Symbolic Path Name (variable)                //
|                                                               |
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
```

## 4. Operational Procedures

1. **LSP State Synchronization and Reporting (`PCRpt`)**: PCCs report GMPLS LSP attributes including `END-POINTS` (Generalized), `BANDWIDTH` (Generalized), `LSPA`, `ERO`/`RRO` with explicit labels (ELC), and GMPLS `PROTECTION` attributes (RFC 4872/4873).
2. **Delegation and Active Update (`PCUpd`)**: Once delegated, the PCE issues `PCUpd` carrying updated GMPLS `ERO`, generalized bandwidth, and protection/routing-granularity parameters. If state required for reoptimization is unavailable, the PCE signals Error-Type 19, Error-value 23.
3. **PCE-Initiated Instantiation (`PCInitiate`)**: When `I` is negotiated, the PCE initiates or removes GMPLS LSPs using `PCInitiate` containing the `LSP` object (`G=1`, `B`, `RG`), Generalized `END-POINTS` (`LABEL-REQUEST` and optional `UNNUMBERED-ENDPOINT`), and GMPLS path/label constraints.

## 5. Error Handling (`PCEP-ERROR` Assignments)

| Error-Type | Error-value | Meaning                                                               |
| ---------- | ----------- | --------------------------------------------------------------------- |
| 6          | 20          | `LABEL-REQUEST` TLV missing                                           |
| 19         | 23          | LSP state info unavailable for reoptimization                         |
| 19         | 24          | LSP state info for route exclusion not found                          |
| 19         | 25          | `PCUpd` received for GMPLS LSP without `U` capability advertised      |
| 19         | 26          | `PCRpt` received for GMPLS LSP without `R` capability advertised      |
| 19         | 27          | `PCInitiate` received for GMPLS LSP without `I` capability advertised |
| 19         | 28          | Use of the Generalized Endpoint object type for non-GMPLS LSPs        |

## 6. IANA Considerations

IANA registered the following code points under the PCEP Numbers registry:

- `GMPLS-CAPABILITY` TLV Flag Field: bits 29 (`I`), 30 (`U`), and 31 (`R`).
- `LSP-EXTENDED-FLAG` TLV Flag Field: bit 0 (`G`), bit 1 (`B`), and bits 2-3 (`RG`).
- `XRO` Subobjects: Type `11` (LSP Exclusion Subobject) and its new 8-bit `LSP Exclusion Subobject Flag Field` sub-registry (Standards Action).
- `PCEP-ERROR` Object Error Types and Values: Error-Type 6 value 20 and Error-Type 19 values 23 through 28.

## 7. Security Considerations

RFC 9504 inherits the security requirements and threat models of base PCEP (RFC 5440), GMPLS PCEP (RFC 7025, RFC 8779), and stateful/PCE-initiated PCEP (RFC 8231, RFC 8281). Because stateful GMPLS messages can directly provision, reroute, or tear down high-capacity optical and TDM circuits, deployments SHOULD protect PCEP sessions with Transport Layer Security (PCEPS over TLS, RFC 8253) to provide mutual authentication, integrity, and confidentiality, and enforce strict policy bounds on delegation and instantiation.

## 8. References

- [RFC 9504](https://www.rfc-editor.org/info/rfc9504/): PCEP Extensions for Stateful PCE Usage in GMPLS-Controlled Networks
- RFC 4872 / RFC 4873: RSVP-TE Extensions in Support of End-to-End GMPLS Recovery and Segment Recovery
- RFC 5440: Path Computation Element (PCE) Communication Protocol (PCEP)
- RFC 7025: Guidelines for GMPLS Security
- RFC 8231: PCEP Extensions for Stateful PCE
- RFC 8253: PCEPS: Usage of TLS to Provide a Secure Transport for PCEP
- RFC 8281: PCEP Extensions for PCE-Initiated LSP Setup in a Stateful PCE Model
- RFC 8779: PCEP Extensions for GMPLS
- RFC 9357: Label Switched Path (LSP) Object Flag Extension in PCEP
