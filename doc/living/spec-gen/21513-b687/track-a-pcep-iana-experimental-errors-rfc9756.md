# Track A (A910-A912): PCEP IANA Registration Procedures and Experimental Error Codes (RFC 9756)

- Batch: `21513-b687` (`offset-producer-seat`)
- Continuation Target: `developing-today/code #21513` (`Refs #21513`, `Refs #18437`, `Refs #20785`)
- Primary Source: [RFC 9756: Update to the IANA Path Communication Element Protocol (PCEP) Numbers Registration Procedures and the Allowance of Experimental Error Codes](https://www.rfc-editor.org/info/rfc9756/) (D. Dhody, A. Farrel, IETF PCE WG, March 2025, Proposed Standard; updates RFC 5440 plus 20 PCEP RFCs: 8231, 8233, 8281, 8623, 8664, 8685, 8697, 8733, 8745, 8779, 8780, 8800, 8934, 9050, 9059, 9168, 9357, 9504, 9603, 9604)

## 1. A910: Standards Action to IETF Review Policy Harmonization

RFC 9756 aligns 33 PCEP sub-registries under the IANA `Path Computation Element Protocol (PCEP) Numbers` registry group by changing their registration procedure from **Standards Action** to **IETF Review** (RFC 8126), allowing Experimental and Informational IETF-stream RFCs to request allocations without blocking on Standards Track status.

- **Scope Highlights (Table 1)**: Covers core stateful/SR/GMPLS/PCECC flag and type registries including `LSP Object Flag Field`, `STATEFUL-PCE-CAPABILITY TLV Flag Field`, `LSP-ERROR-CODE TLV Error Code Field`, `SRP Object Flag Field`, `SR-ERO Flag Field`, `SRv6-ERO Flag Field`, `ASSOCIATION Type/Flag Fields`, `Generalized Endpoint Types` (range `0-244`), `PCECC-CAPABILITY sub-TLV`, `CCI Object Flag Field for MPLS Label`, and `TE-PATH-BINDING TLV` fields.
- **Forward Guidance**: Future registries in the `PCEP Numbers` group should prefer `IETF Review` over `Standards Action`; Working Group Last Call and IETF Last Call serve as the guard against frivolous allocations (Appendix A).

## 2. A911: Experimental PCEP Error-Types (252-255)

While RFC 8356 reserved experimental codepoints for PCEP messages, objects, and TLV types, PCEP previously lacked experimental error codes. RFC 9756 updates RFC 5440's `PCEP-ERROR Object Error Types and Values` registry:

- **Range `0-251`**: `IETF Review` (applies to all Error-values `0-255` within each Error-Type).
- **Range `252-255`**: `Experimental Use` (`Reserved for Experimental Use`, covering all subtended Error-values `0-255`).
- **No Experimental Error-Values Under Standard Error-Types (Section 3.1)**: Experiments MUST NOT allocate experimental Error-values under non-experimental Error-Types (`0-251`); all experimental error semantics belong under `252-255`.
- **Documentation & Migration Hygiene**: Experimental numeric Error-Type/Error-value assignments should not be published in IETF/public documents (use symbolic names instead); graduating an experiment to Standards Track requires only swapping numeric constants after IANA assignment.

## 3. A912: Unknown Experimental Error Handling and Security

- **Unknown Error-Type or Error-Value Behavior (Section 3.2)**:
  - A PCEP speaker receiving an unrecognized experimental Error-Type (or an unrecognized Error-value inside a known experimental Error-Type due to misconfiguration, version drift, or overlapping experiments) treats it like any unknown PCEP error: log for diagnostics and normally close the PCEP session per RFC 5440.
- **Security Considerations (Section 5)**: Per RFC 3692, experimental codepoints introduce no new baseline protocol threats, but parsers accepting experimental errors must defensively validate payloads against accidental cross-experiment collisions and apply RFC 6709 extension design principles alongside RFC 5440 / PCEPS security.

## 4. Conformance Checklist

1. Reserve `PCEP-ERROR` `Error-Type` values `252-255` (all `Error-value` `0-255`) for `Experimental Use` in PCEP registries and parsers.
2. Reject or forbid experimental `Error-value` allocations inside standard `Error-Type` range `0-251`.
3. Log unknown experimental `Error-Type`/`Error-value` pairs safely and fall back to RFC 5440 session-close semantics without crashing.
4. Reflect `IETF Review` (instead of `Standards Action`) across all 33 Table 1 PCEP sub-registries in registry-checking tools.
