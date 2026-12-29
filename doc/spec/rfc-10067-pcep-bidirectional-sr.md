# RFC 10067: PCEP Extensions for Associated Bidirectional Segment Routing (SR) LSPs

- **Source**: [RFC 10067](https://www.rfc-editor.org/info/rfc10067/) (DOI: `https://doi.org/10.17487/RFC10067`)
- **Status**: Proposed Standard (IETF PCE Working Group, Routing Area)
- **Published**: October 2026
- **Authors**: C. Li (Ed.), M. Chen, W. Cheng, R. Gandhi (Ed.), Q. Xiong
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Scope and Applicability

RFC 10067 extends PCEP (RFC 5440, RFC 8231, RFC 8664, RFC 8697, RFC 9059) to group two unidirectional Segment Routing (SR) LSPs -- one in each direction between two endpoints -- into an **associated bidirectional SR LSP**, supporting both co-routed and non-co-routed paths.

- Applies to stateless and stateful PCEs, and to both PCE-initiated (RFC 8281) and PCC-initiated LSPs.
- Specific to SR-TE (`PST = 1`, RFC 8664) and SRv6 (`PST = 3`, RFC 9603) Path Setup Types.
- Uses RFC 10066 (`PATH-ATTRIB` object and `MULTIPATH-OPPDIR-PATH` TLV) to convey reverse-direction SR EROs so ingress PCCs can run directed BFD (RFC 9612) and Performance Measurement (RFC 9503).

## 2. Protocol Extensions and IANA Allocation

### 2.1 Bidirectional SR LSP Association Group

| Registry                                          | Codepoint | Name                               | Reference |
| :------------------------------------------------ | :-------- | :--------------------------------- | :-------- |
| PCEP `ASSOCIATION Type Field` (Object Class `40`) | `8`       | `Bidirectional SR LSP Association` | RFC 10067 |

- **Capability Negotiation**: PCEP speakers MUST advertise Association Type `8` in the `ASSOC-Type-List` TLV (value `35`, RFC 8697) inside the `OPEN` object and receive the same from the peer before using it.
- **Cardinality Invariant**: An SR LSP MUST NOT belong to more than one `Bidirectional SR LSP Association` on a PCE. Upon detecting a violation, the PCE MUST NOT send associated reverse EROs to the ingress PCC, MUST log the error, and MUST raise an alarm.

### 2.2 Bidirectional LSP Association Group TLV (`C` and `R` Flags)

- PCEP messages MAY include the `Bidirectional LSP Association Group` TLV (RFC 9059 Section 4.2) with the **Co-routed (`C`) flag** set to indicate a co-routed bidirectional SR LSP.
- Because no separate reverse SR LSP is instantiated on the ingress node, the **Reverse LSP (`R`) flag** MUST NOT be set for an associated bidirectional SR LSP and MUST be ignored if received; receiving it MUST be logged and alarmed.

### 2.3 Reverse ERO Encoding via RFC 10066

- **`PATH-ATTRIB` Object**: When a PCE informs an ingress PCC of computed reverse SR LSP EROs for an associated bidirectional SR LSP, it MUST include the `PATH-ATTRIB` object with `R`-flag = `1` (RFC 10066).
- **`MULTIPATH-OPPDIR-PATH` TLV**: The PCE MAY include `MULTIPATH-OPPDIR-PATH` carrying `N`-flag (node co-routed) and `L`-flag (link co-routed) properties for the reverse ERO. The PCC MUST detect any mismatch between `MULTIPATH-OPPDIR-PATH` co-routing flags and the `C` flag in `Bidirectional LSP Association Group` TLV, log an error, and raise an alarm.

## 3. Signaling Workflows and PLSP-ID Handling

1. **PCE-Initiated**: Stateful PCE sends `PCInitiate` (`PLSP-ID = 0`) to both endpoints `S` and `D` carrying forward and reverse EROs `(F1, R2)` and `(F2, R1)` bound by the same Association ID. Each PCC assigns its own local `PLSP-ID` (e.g., `100` on `S`, `200` on `D`) and reports via `PCRpt`.
2. **PCC-Initiated**: Both PCCs create their forward SR LSPs with the shared Association ID and report/delegate via `PCRpt`; the Stateful PCE computes/correlates both directions and delivers reverse EROs via `PCUpd`.
3. **PLSP-ID Separation**: Because each endpoint manages its own egress-bound LSP, the PCE tracks two distinct `PLSP-ID`s per associated bidirectional SR LSP.

## 4. Error Handling

- General association error handling from RFC 9059 Section 5.7 applies.
- **Invalid Path Setup Type**: If a PCEP speaker receives a `Bidirectional SR LSP Association` with a PST other than `1` (SR-MPLS, RFC 8664) or `3` (SRv6, RFC 9603), it MUST return a `PCErr` with `Error-Type = 26` (`Association Error`) and `Error-Value = 16` (`Path Setup Type not supported`).

## 5. Security and Operational Considerations

- **Transport Protection**: Securing PCEP sessions with TLS (PCEPS, RFC 8253 / RFC 9916, BCP 195 / RFC 9325) is RECOMMENDED to prevent malicious LSP association injection (RFC 8697).
- **YANG & Monitoring**: No new PCEP MIB objects (RFC 7420) are defined; future augmentations to the PCEP YANG module (RFC 9826) can expose support capability, enable/disable controls, and success/failure association counters. End-to-end bidirectional liveness requires correlating independent per-direction monitoring (directed BFD RFC 9612, STAMP RFC 9503) at the management layer.
