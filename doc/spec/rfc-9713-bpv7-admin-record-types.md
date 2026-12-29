# RFC 9713: Bundle Protocol Version 7 Administrative Record Types Registry

## Metadata

- **RFC:** 9713
- **Title:** Bundle Protocol Version 7 Administrative Record Types Registry
- **Published:** January 2025
- **Author:** B. Sipos (The Johns Hopkins University Applied Physics Laboratory)
- **Status:** Proposed Standard (Internet Standards Track)
- **Updates:** RFC 9171 (Bundle Protocol Version 7)
- **Stream / Working Group:** IETF / Delay/Disruption Tolerant Networking (DTN) / Internet Area (INT)
- **DOI:** `https://doi.org/10.17487/RFC9713`
- **Canonical Source:** `https://www.rfc-editor.org/info/rfc9713/`
- **Story / Programme Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Purpose and Scope

RFC 7116 originally defined the IANA "Bundle Administrative Record Types" registry for Bundle Protocol Version 6 (BPv6, RFC 5050). When Bundle Protocol Version 7 (BPv7, RFC 9171) was published, it referenced the IANA registry without explicitly mapping entries to BP versions or distinguishing reserved ranges from unassigned ranges.

RFC 9713 updates RFC 9171 Section 6.1 to:

1. Direct BPv7 administrative elements to determine valid administrative record type codes from the IANA "Bundle Administrative Record Types" registry rather than a static list in RFC 9171 Section 6.1.
2. Add a leftmost **Bundle Protocol Version** column to the IANA registry.
3. Reserve code point `0` consistently across BPv6 and BPv7.
4. Record the previously unrecorded CCSDS Aggregate Custody Signal allocation (value `4`, BPv6) to prevent code point collisions.
5. Designate BPv7 high-valued ranges for Experimental Use and Private Use per RFC 8126.

### 1.1 Out of Scope

RFC 9713 does not define interoperability rules between BPv6 and BPv7 when both versions share a code point, nor does it prescribe whether a given code point carries identical semantics across versions. Each administrative record type specification defines its per-version semantics.

## 2. Normative BPv7 Administrative Element Requirements (Section 2)

1. **Registry Lookup:** Instead of consulting the static type list in RFC 9171 Section 6.1, a BPv7 administrative element SHALL determine usable administrative record type code values by checking for `"7"` in the **Bundle Protocol Version** column of the IANA "Bundle Administrative Record Types" registry (`https://www.iana.org/assignments/bundle/`).
2. **Unknown or Malformed ADU Handling:** If an administrative element receives a not-well-formed application data unit (ADU) or an administrative record type code that the element cannot process, the record SHALL be ignored by the element.
3. **Bundle Delivery Isolation:** Ignoring or failing to process a received administrative record ADU does not affect the fact that the enveloping bundle was delivered to the administrative element, nor does it affect related Bundle Protocol Agent (BPA) processing of the enveloping bundle (such as generating status reports on it).

## 3. IANA Registry Update: Bundle Administrative Record Types (Section 4.1)

Within the IANA "Bundle Protocol" registry group, the "Bundle Administrative Record Types" registry is extended with a leftmost **Bundle Protocol Version** column while keeping registration procedures unchanged:

| Bundle Protocol Version | Value           | Description                   | Reference                 |
| ----------------------- | --------------- | ----------------------------- | ------------------------- |
| `6,7`                   | `0`             | Reserved                      | RFC 7116, RFC 9713        |
| `6,7`                   | `1`             | Bundle status report          | RFC 5050, RFC 9171        |
| `6`                     | `2`             | Custody signal                | RFC 5050                  |
| _(none)_                | `3`             | Unassigned                    | --                        |
| `6`                     | `4`             | Aggregate Custody Signal      | CCSDS 734.2-B-1 (Annex D) |
| _(none)_                | `5 - 15`        | Unassigned                    | --                        |
| `7`                     | `16 - 64383`    | Unassigned                    | --                        |
| `7`                     | `64384 - 64511` | Reserved for Experimental Use | RFC 9713                  |
| `7`                     | `64512 - 65535` | Reserved for Private Use      | RFC 9713                  |

### 3.1 Implementation Invariants

- Code point `0` MUST NOT be assigned or treated as a valid operational administrative record type in BPv7.
- Code point `1` (`Bundle status report`) is the baseline standard BPv7 administrative record type from RFC 9171.
- Code points `2` and `4` are scoped strictly to BPv6; BPv7 agents encountering them without a future BPv7 allocation SHALL ignore the record.
- Experimental (`64384-64511`, 128 values) and Private (`64512-65535`, 1024 values) ranges apply to BPv7 and prevent collision with future IANA assignments in `16-64383`.

## 4. Security Considerations (Section 3)

RFC 9713 introduces no new protocol structures or security requirements beyond RFC 9171. All existing RFC 9171 security considerations (including BPSec integrity/confidentiality protections for administrative records and resilience against malformed CBOR payloads) continue to apply when using the updated IANA registry.

## 5. References

- **Normative:** IANA Bundle Protocol Registry (`https://www.iana.org/assignments/bundle/`), RFC 2119, RFC 8174, RFC 9171.
- **Informative:** CCSDS 734.2-B-1 (Sept 2015), RFC 5050, RFC 7116, RFC 8126.
