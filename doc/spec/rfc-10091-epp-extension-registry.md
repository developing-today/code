# RFC 10091 (BCP 248): Extension Registry for the Extensible Provisioning Protocol

- **Document:** RFC 10091 / BCP 248 (Best Current Practice, November 2026; obsoletes RFC 7451)
- **Author:** S. Hollenbeck (Verisign Labs)
- **Working Group / Area:** Registration Protocols Extensions (REGEXT) / Operations and Management Area (OPS)
- **Canonical URL:** https://www.rfc-editor.org/info/rfc10091/
- **DOI:** https://doi.org/10.17487/RFC10091
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Purpose and Changes Since RFC 7451

RFC 10091 defines the governance, review criteria, and record schema for the IANA `"Extensions for the Extensible Provisioning Protocol (EPP)"` registry (`https://www.iana.org/assignments/epp-extensions`), obsoleting RFC 7451. Key updates from RFC 7451 (Section 1.1):

- **Status elevated:** Changed from Informational to Best Current Practice (BCP 248).
- **Review list updated:** Public review mailing list updated from `eppext` to `regext@ietf.org`.
- **No Internet-Drafts or early allocation:** Internet-Drafts are explicitly unacceptable as permanent specifications; RFC 7120 early allocations do not apply.
- **Namespace protection:** Designated Experts MUST verify URI syntax/semantics; IETF XML namespaces MUST be reserved strictly for IETF Stream specifications.
- **`Other` document status:** Added `"Other"` for all non-RFC documents (replacing misleading `"Informational"` values on proprietary extensions).
- **Entry removal & operations:** Clarified IESG approval for removing entries and added Section 5 (Operational Considerations).

## 2. Specification and Designated Expert Evaluation (Section 2.1)

The registry operates under the **Specification Required** policy (RFC 8126):

- **Acceptable specifications:** Published RFCs or permanent, readily available proprietary specifications with an English-language reference (non-English versions MAY accompany it). Normative references MUST NOT be marked `"work in progress"`.
- **Expert structure:** IESG appoints a primary Designated Expert and 3-5 backup experts. If the primary is unavailable, backups decide by simple-majority consensus; conflicted experts MUST recuse. All public discussion MUST occur on `regext@ietf.org` (or its successor).
- **Technical and privacy review:** Experts evaluate architectural soundness and security against RFC 3735 (or its replacement) and STD 69, explicitly ensuring privacy consequences are documented.
- **XML URI and namespace enforcement:** XML schemas, schema URIs, and namespace URIs MUST be registered in the IETF XML Registry (RFC 3688). Non-IETF specifications (including non-IETF RFC streams) MUST use non-IETF namespaces.
- **Functional duplication guidance:** Experts SHOULD be permissive toward already-deployed extensions (at least one registry/registrar pair). For undeployed extensions overlapping an existing entry, experts SHOULD notify the registrant and encourage reuse, but perceived similarity SHOULD NOT alone block registration if all requirements are met.

## 3. Registration Form and Processing (Section 2.2)

### 3.1 Required Form Fields (Sections 2.2.1-2.2.2)

| Field                               | Constraints / Allowed Values                                                                             |
| ----------------------------------- | -------------------------------------------------------------------------------------------------------- |
| `Name of Extension`                 | Case-insensitive ASCII string, non-overlapping with existing names (non-ASCII forms may go in `Notes`)   |
| `Document Status`                   | RFCs: `Standards Track`, `Informational`, `Experimental`, `Historic`, or `BCP`; non-RFCs: always `Other` |
| `Reference`                         | Permanent, publicly available RFC number or URL                                                          |
| `Registrant Name and Email Address` | `<name>, <address>` (IETF Stream RFCs: `IETF, <iesg@ietf.org>`)                                          |
| `TLDs`                              | Comma-separated dot-prefixed TLDs (IDNs in RFC 5890 A-label format), `Any`, or `N/A`                     |
| `IPR Disclosure`                    | `None` or URL to BCP 79 / third-party IPR disclosure                                                     |
| `Status`                            | `Active` (implemented/in use) or `Inactive` (unused or reference specification unavailable)              |
| `Notes`                             | `None` or optional notes; MUST document rationale whenever `Status` changes                              |

### 3.2 Request Operations and Lifecycle (Sections 2.2.3-2.2.4)

Submissions to `iana@iana.org` (or the IANA web form) carry one record per form with a subject prefix:

- `INSERT`: Add a new registry entry.
- `MODIFY`: Replace an existing entry (normally registrant-initiated; a Designated Expert may update contact info if the registrant is unresponsive).
- `DEACTIVATE`: Mark an entry `Inactive` (entries may transition `Active` <-> `Inactive`; Designated Experts should mark entries `Inactive` if their reference specification becomes consistently unavailable).
- `REMOVE`: Delete an entry. IETF-consensus registrations MUST have IESG Approval (RFC 8126 Section 4.10); non-IETF registrations may be removed or deactivated with IESG approval or registrant request in consultation with Designated Experts.

## 4. Operational, Security, and IANA Considerations (Sections 3-5)

- **No registry history:** The IANA EPP Extensions registry maintains no deletion history; removing an entry permanently erases tracking for deployed consumers.
- **IANA updates:** IANA replaced RFC 7451 references with RFC 10091, noted that RFC 7120 early allocation does not apply, and migrated all non-RFC entries from `Document Status: Informational` to `Other`.
- **Security:** Introduces no new protocol-level EPP security risks; individual extensions are reviewed under RFC 3735 and STD 69 security requirements.
