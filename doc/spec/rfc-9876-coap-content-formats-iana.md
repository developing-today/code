# RFC 9876: Updates to the IANA Registration Procedures for Constrained Application Protocol (CoAP) Content-Formats

- **RFC:** 9876
- **Title:** Updates to the IANA Registration Procedures for Constrained Application Protocol (CoAP) Content-Formats
- **Category:** Proposed Standard (IETF Stream, CoRE Working Group / WIT Area)
- **Published:** November 2025
- **Authors:** T. Fossati, E. Dijk
- **Updates:** RFC 7252 (replaces Section 12.3)
- **DOI:** `10.17487/RFC9876`
- **Canonical Reference:** <https://www.rfc-editor.org/info/rfc9876/>
- **Related Standards:** RFC 7252 (CoAP), RFC 8126 (BCP 26, IANA Guidelines), RFC 7120 (Early IANA Allocation), RFC 9110 (HTTP Semantics), RFC 9193 (SenML Content-Format terminology)

## 1. Purpose and Scope (Section 1)

RFC 7252 Section 12.3 established the IANA "CoAP Content-Formats" registry under the "Constrained RESTful Environments (CoRE) Parameters" registry group, assigning numeric identifiers (`0-65535`) to combinations of Internet Media Types (with optional parameters) and Content Codings. Because the original First Come First Served (FCFS) range (`10000-64999`) bypassed Expert Review, invalid or semantically duplicate combinations were occasionally registered.

RFC 9876 replaces RFC 7252 Section 12.3 to:

1. Restructure registration policies across code point ranges and require Expert Review for most allocations.
2. Formalize temporary Content-Format registrations across `0-64997`.
3. Add a dedicated `Media Type` column to the registry (placed to the right of `Content Type`).
4. Define a normative Expert Review checklist and canonical Content Type string format.
5. Reserve Content-Format identifiers `64998` and `64999` for documentation.

## 2. Updated Registry Allocation Ranges (Section 4.1, Table 1)

| Range         | Registration Procedure                                              | Conditions / Notes                                                                                                                                                   |
| ------------- | ------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `0-255`       | Expert Review                                                       | Single-byte scarce space; Section 4.1.3 checklist + scarcity review; temporary IDs exempt from RFC 7120 renewal                                                      |
| `256-9999`    | IETF Review with Expert Review, or IESG Approval with Expert Review | RFC 7120 early allocation applies with designated expert approval                                                                                                    |
| `10000-19999` | Expert Review                                                       | Section 4.1.3 review procedure                                                                                                                                       |
| `20000-32999` | First Come First Served (FCFS)                                      | Allowed **only** if: no parameters, empty Content Coding, Media Type not yet used in this registry, and Media Type is registered (or approved) in IANA "Media Types" |
| `33000-64997` | Expert Review                                                       | Section 4.1.3 review procedure                                                                                                                                       |
| `64998-64999` | Reserved for Documentation                                          | Reserved by RFC 9876 Section 4.3                                                                                                                                     |
| `65000-65535` | Experimental Use                                                    | No operational use; **MUST NOT** be used in operational deployments or vendor-specific assignments                                                                   |

## 3. Temporary Registrations and Media Type Column (Sections 4.1.1-4.1.2)

- **Temporary Registrations (Section 4.1.1):** Permitted across `0-64997` (for example, via RFC 7120 early allocation or whenever the referenced Media Type is listed in the "Provisional Standard Media Type Registry").
  - Once the required procedure completes and the Media Type enters the permanent "Media Types" registry, IANA removes the temporary marker.
  - If an underlying Internet-Draft or provisional Media Type is abandoned before completion, IANA removes the entry and returns the ID to `Unassigned` (note: in `10000-64997`, abandonment of a non-standards document alone does not remove an entry because no standards process is required).
  - Temporary allocations in `0-255` are managed directly by designated experts rather than the formal RFC 7120 renewal timer.
- **Media Type Column (Section 4.1.2):** Lists the base Media Type name with a hyperlink to the IANA "Media Types" or "Provisional Standard Media Type Registry". Requesters do not fill this column separately because it is derived from `Content Type`.

## 4. Expert Review Checklist and Preferred Format (Sections 4.1.3-4.1.5)

Designated experts verify all six criteria:

1. The `(Content-Type, Content Coding)` combination is not already present (including semantically equivalent duplicates).
2. The Media Type is registered or approved in IANA "Media Types", or listed in "Provisional Standard Media Type Registry" (provisional Media Types are permitted **only** in ranges `0-255` and `256-9999`).
3. All optional parameter names are defined for that Media Type and all parameter values are valid.
4. `Content Type` conforms to the preferred canonical string format (Section 4.1.4, aligned with RFC 9110 Section 8.3.1):
   - Lowercase for all case-insensitive elements.
   - Parameter values quoted only when required by RFC 9110 Section 5.6.6 `quoted-string` rules; otherwise unquoted.
   - Single `;` with **no adjacent whitespace** separating Media Type and parameters.
5. Any specified `Content Coding` exists (or is approved) in the IANA "HTTP Content Coding Registry".
6. Code point conservation is evaluated (strictly for `0-255`, and where parameter/coding combinations consume substantial space in `256-9999`, `10000-19999`, and `33000-64997`).

**Invalid Request Patterns Rejected by Section 4.1.5:** Unknown Media Types (`application/unknown+cbor`), unknown parameter names (`application/cose;unknown-parameter=1`), invalid parameter values (`application/cose;cose-type=invalid`), unknown Content Codings (`inflate`), default parameter duplication (`application/my;parameter=default` vs `application/my`), default `identity` Content Coding duplication, and case-insensitive semantic equivalents (such as URN NID case differences in `eat_profile="urn:example:1"` vs `"urn:EXAMPLE:1"` per RFC 8141).

## 5. Security Considerations (Section 3)

Tightening registration procedures reduces the risk of malicious or erroneous manipulation of the CoAP Content-Formats registry; otherwise RFC 7252 security considerations remain unchanged.
