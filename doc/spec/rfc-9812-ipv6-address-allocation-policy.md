# RFC 9812: Clarification of IPv6 Address Allocation Policy

## 1. Document Metadata

- **Identifier:** RFC 9812 (BCP 242)
- **Title:** Clarification of IPv6 Address Allocation Policy
- **Status:** Best Current Practice (October 2025)
- **Authors:** B. Carpenter, S. Krishnan, D. Farmer
- **Working Group / Area:** IETF 6MAN, Internet (INT) Area
- **Canonical Reference:** https://www.rfc-editor.org/info/rfc9812/
- **Updates:** RFC 7249 (Internet Numbers Registries)

## 2. Purpose and Governance Change

Approximately seven-eighths of the top-level IPv6 address space (all prefixes outside the `2000::/3` Global Unicast allocation and existing reserved blocks) is marked `"Reserved by IETF"` in the IANA `"IPv6 Address Space"` registry. Historically, because no stricter BCP 26 (RFC 8126) registration policy was explicitly recorded for that registry, allocations defaulted to the fallback `"IESG Approval"` policy.

RFC 9812 formally strengthens the registration procedure for the `"IPv6 Address Space"` registry from `"IESG Approval"` to **`"IETF Review"`** (as defined in BCP 26 / RFC 8126).

## 3. Rationale and Scope Boundaries

- **Registry consistency:** Aligns the top-level `"IPv6 Address Space"` registry with the existing `"IETF Review"` policies used by the `"IPv6 Global Unicast Address Space"` and `"IPv6 Special-Purpose Address Space"` registries.
- **Operational precedent:** Matches how IETF consensus was already applied in practice, such as moving `5f00::/16` via RFC 9602.
- **Why not Standards Action:** RFC 9812 explicitly rejects requiring `"Standards Action"` because opening or reallocating top-level IPv6 address ranges may be an operational or administrative policy decision (for example, an Informational or BCP document) that does not require publishing a new protocol standard.

## 4. Normative Text Update to RFC 7249

RFC 9812 updates Section 2.3, paragraph 1 of RFC 7249 by adding the explicit requirement that IPv6 address space allocations from the IETF-reserved pool occur:

> through "IETF Review" as defined in [BCP26]

## 5. Historical Stream Clarification (RFC 1881)

RFC 9812 also clarifies that RFC 1881 (_IPv6 Address Allocation Management_) belongs to the IETF Stream (per RFC 8729) rather than being misclassified as `"Legacy"`.

## 6. IANA Considerations

IANA updated the registration procedure for the `"IPv6 Address Space"` registry from `"IESG Approval"` to `"IETF Review"`.

## 7. Security Considerations

RFC 9812 introduces no new protocol security mechanisms and inherits the security and operational address-accountability considerations of RFC 7249.
