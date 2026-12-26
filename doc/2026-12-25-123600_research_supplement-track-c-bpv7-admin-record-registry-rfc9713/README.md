# BPv7 Administrative Record Types Registry Supplement (RFC 9713)

- **Batch**: 21513-b679 (Track C: C898-C900)
- **Program Refs**: Refs #21513, Refs #18437, Refs #20785
- **Primary Standard**: RFC 9713, _Bundle Protocol Version 7 Administrative Record Types Registry_ (January 2025, Proposed Standard, DTN WG / INT Area)
- **Author**: B. Sipos
- **Updates**: RFC 9171 (Section 6.1)
- **Source URL**: https://www.rfc-editor.org/info/rfc9713/
- **DOI**: https://doi.org/10.17487/RFC9713

## 1. Background and Problem Statement (C898)

RFC 9171 defines Bundle Protocol Version 7 (BPv7) and references the IANA "Bundle Administrative Record Types" registry originally established for BPv6 (RFC 5050 / RFC 7116). Prior to RFC 9713, that registry lacked explicit Bundle Protocol version annotations and did not reserve code-point ranges for Experimental Use or Private Use under BPv7. Without version disambiguation, implementers risked colliding with legacy BPv6 assignments (such as Custody Signal and CCSDS Aggregate Custody Signal) or misinterpreting unassigned ranges.

## 2. Normative Update to RFC 9171 Section 6.1 (C899)

RFC 9713 updates RFC 9171 Section 6.1 with two operational requirements for BPv7 administrative elements:

1. **Version-Filtered Lookup**: A BPv7 administrative element SHALL determine usable administrative record type codes strictly from entries marked with version `"7"` in the IANA "Bundle Administrative Record Types" registry (`https://www.iana.org/assignments/bundle/`).
2. **Graceful Fault Isolation**: When an administrative element encounters malformed Application Data Units (ADUs) or unsupported administrative record type codes, it SHALL ignore them without disrupting bundle delivery or enveloping-bundle status reporting.

## 3. Updated IANA Registry Structure (C900)

RFC 9713 adds a leftmost `Bundle Protocol Version` column to the IANA "Bundle Administrative Record Types" registry while leaving existing registration procedures unchanged. It also records code point `4` (Aggregate Custody Signal, CCSDS 734.2-B-1 Annex D) to prevent future collisions.

| BP Version | Value       | Description                   | Reference               |
| ---------- | ----------- | ----------------------------- | ----------------------- |
| 6,7        | 0           | Reserved                      | RFC 7116, RFC 9713      |
| 6,7        | 1           | Bundle status report          | RFC 5050, RFC 9171      |
| 6          | 2           | Custody signal                | RFC 5050                |
| (none)     | 3           | Unassigned                    | (none)                  |
| 6          | 4           | Aggregate Custody Signal      | CCSDS 734.2-B-1 Annex D |
| (none)     | 5-15        | Unassigned                    | (none)                  |
| 7          | 16-64383    | Unassigned                    | RFC 9713                |
| 7          | 64384-64511 | Reserved for Experimental Use | RFC 9713                |
| 7          | 64512-65535 | Reserved for Private Use      | RFC 9713                |

## 4. Engineering Takeaways for DTN / BPv7 Implementations

- **Parser Dispatch**: BPv7 administrative record decoders must validate type codes against version-7 assignments rather than sharing a flat BPv6/BPv7 dispatch table; specifically, codes `2` and `4` are BPv6-only and must not be processed as BPv7 custody signals unless explicitly extended.
- **Experimentation Safety**: Internal prototypes and testbeds should draw strictly from `64384-64511` (Experimental Use) or `64512-65535` (Private Use) to avoid clashes with future IANA allocations in `16-64383`.
- **Error Handling**: Unknown or malformed administrative records must fail silently at the administrative element boundary so enveloping bundle forwarding and status reporting remain unaffected.
