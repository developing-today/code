# RFC 9890: An Update to YANG Module Names Registration

- **Status:** Proposed Standard (October 2025)
- **Updates:** RFC 6020 (Section 14)
- **IETF Stream / WG / Area:** IETF / NETMOD Working Group / OPS Area
- **Authors:** A. Bierman, M. Boucadair (Ed.), Q. Wu
- **DOI:** `10.17487/RFC9890`
- **Canonical Reference:** <https://www.rfc-editor.org/info/rfc9890/>
- **Related Standards:** RFC 6020 (YANG 1.0), RFC 7950 (YANG 1.1)

## 1. Purpose and Scope

RFC 9890 updates Section 14 of RFC 6020 to align the IANA "YANG Module Names" registry rules (under the "YANG Parameters" registry group) with actual IETF and IANA practice for registering revised YANG modules and submodules.

RFC 6020 Section 14 originally stated blanket uniqueness rules for registered module names and XML namespaces that, read literally, conflicted with registering new revisions of an existing module (which intentionally preserve both the module name and its XML namespace). RFC 9890 replaces that text with precise rules distinguishing **initial version** registrations from **module/submodule revisions**.

## 2. Normative Replacement Rules (Section 3.2)

RFC 9890 replaces the RFC 6020 Section 14 uniqueness guidance for the IANA "YANG Module Names" registry with the following five rules:

1. **Revision Tracking:** Both YANG modules/submodules and their subsequent revisions are maintained in the "YANG Module Names" registry.
2. **Initial-Version Name Uniqueness:** All **initial version** module names and submodule names MUST be unique within the registry.
3. **Initial-Version XML Namespace Uniqueness:** All XML namespaces of **initial version** modules MUST be unique within the registry.
4. **Revision Name Continuity:** All revisions of a module or submodule MUST have the exact same name as the initial version.
5. **Revision XML Namespace Continuity:** All revisions of a module MUST have the exact same XML namespace as the initial version.

## 3. Operational and Tooling Impact

| Registration Event      | Module / Submodule Name Rule        | XML Namespace Rule                                |
| :---------------------- | :---------------------------------- | :------------------------------------------------ |
| **Initial Version**     | MUST be globally unique in registry | MUST be globally unique in registry (for modules) |
| **Subsequent Revision** | MUST match the initial version name | MUST match the initial version XML namespace      |

- **Registry Validators and CI Linters:** Automated YANG module validation pipelines checking candidate modules against the IANA "YANG Module Names" registry must key uniqueness checks on initial-version entries rather than rejecting valid revisions that reuse an existing `(name, namespace)` pair with a new revision date.
- **No Wire-Protocol or Language Change:** RFC 9890 modifies only IANA registry registration rules; YANG syntax, semantics, and NETCONF/RESTCONF wire encodings are unchanged.

## 4. Security and IANA Considerations

- **Security Considerations:** RFC 9890 introduces no new operational or security risks beyond those already documented for YANG and IANA module registrations in RFC 6020 and RFC 7950.
- **IANA Considerations:** IANA adds RFC 9890 as an additional authoritative reference on the "YANG Module Names" registry under "YANG Parameters".

## 5. Conformance Checklist

- [ ] Enforce name uniqueness and XML namespace uniqueness only across distinct initial-version YANG modules/submodules.
- [ ] Enforce strict equality of module/submodule name and module XML namespace between any new revision and its initial-version registration.
- [ ] Cite both RFC 6020 and RFC 9890 when referencing IANA "YANG Module Names" registry policy.
