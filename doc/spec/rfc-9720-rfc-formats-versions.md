# RFC 9720 -- RFC Formats and Versions

- **RFC**: 9720
- **Title**: RFC Formats and Versions
- **Authors**: P. Hoffman (ICANN), H. Flanagan (Spherical Cow Consulting)
- **Published**: January 2025
- **Category**: Informational (Editorial Stream)
- **Working Group / Body**: RFC Series Working Group (RSWG) / RFC Series Approval Board (RSAB)
- **Obsoletes**: RFC 7990
- **Updates**: RFC 9280 (and subsequently updated by RFC 9920)
- **DOI**: https://doi.org/10.17487/RFC9720
- **Canonical URL**: https://www.rfc-editor.org/info/rfc9720/
- **Related Specifications**: RFC 7991 (xml2rfc v3 / RFCXML), RFC 7996 (SVG 1.2 RFC), RFC 7997 (Non-ASCII Characters in RFCs), RFC 9280 (RFC Editor Model v3)

## 1. Purpose and Scope

RFC 9720 defines the terminology, lifecycle, reissue policy, and archiving requirements for RFC formats and versions in the RFC Series. It obsoletes RFC 7990 to replace the ambiguous term "canonical format" with precise definitions and updates RFC 9280 to clarify when and how the RFC Production Center (RPC) may reissue published RFCs while preserving their semantic content.

## 2. Core Terminology

RFC 9720 replaces "canonical format" with four distinct terms and updates institutional references from "RFC Editor" to the **RFC Production Center (RPC)**:

| Term                    | Definition                                                                                                  |
| ----------------------- | ----------------------------------------------------------------------------------------------------------- |
| **Definitive format**   | The authoritative markup format for RFCs: **RFCXML** (formerly known as xml2rfc v3, RFC 7991).              |
| **Definitive version**  | A published RFC encoded in the definitive format (RFCXML).                                                  |
| **Publication format**  | A reader-facing rendered format derived from the definitive version: **HTML**, **plain text**, and **PDF**. |
| **Publication version** | A published RFC rendered in one of the publication formats.                                                 |

## 3. Updates to RFC 9280

RFC 9720 modifies the RFC Editor Model (RFC 9280) in two sections:

- **Section 7.6 (Immutability and Reissue)**: Updated to state that once published, RFCs may be reissued, but the semantic content of publication versions shall be preserved to the greatest extent possible.
- **Section 7.8 (Consistency -- New)**: Added to state that RFCs are copyedited, formatted, and then published, and that they may be reissued to maintain a consistent presentation across the series.

## 4. Definitive Version Requirements (RFCXML)

The first RFC published under the v3 XML format was RFC 8651 (October 2019). A definitive version in RFCXML MUST satisfy self-containment and archival hygiene rules:

- **Self-contained**: All external inputs (such as XML entities, includes, and external references) are expanded inline prior to publication.
- **Embedded Graphics and Characters**: May include SVG 1.2 RFC diagrams (RFC 7996) and UTF-8 non-ASCII characters (RFC 7997).
- **Forbidden Constructs**:
  - No `src` attributes on `<artwork>` or `<sourcecode>` elements (all payloads MUST be embedded inline).
  - No XML comments (`<!-- ... -->`).
  - No XML processing instructions (`<? ... ?>`).

## 5. Reissue Policy and Archiving Requirements

- **Permitted Reissue Triggers**: The RPC may update the definitive version and/or publication versions to accommodate RFCXML schema evolution, correct XML encoding/markup defects, or adopt improved rendering tooling for HTML/text/PDF output.
- **Semantic Preservation**: Any reissue MUST preserve the technical and semantic content of the published RFC to the greatest extent possible; substantive technical changes still require a new RFC or errata, not a silent reissue.
- **Public Reissue Log**: The RPC MUST maintain a publicly visible log recording every reissue event.
- **Historical Archiving**: All prior definitive versions and publication versions MUST be archived with their original creation and reissue dates, and archived versions MUST remain retrievable via the same public access methods used for current versions.

## 6. IANA and Security Considerations

- **IANA Actions**: None.
- **Security Considerations**: Preserving cryptographic/checksum integrity and maintaining an auditable public reissue log prevents confusion between original and reissued renderings when downstream tooling verifies RFC hashes or references archived specifications.

## 7. Compliance Checklist for Tooling and Mirrors

1. Treat the RFCXML file (`.xml`) as the **definitive version** for RFC 8651 onward, and HTML/TXT/PDF as derived **publication versions**.
2. Strip or reject `src` attributes on `<artwork>`/`<sourcecode>`, XML comments, and processing instructions when validating definitive RFCXML documents.
3. Track both `creation` and `reissue` timestamps in local RFC mirrors and do not assume published RFC bytes are permanently immutable across reissues.
4. Preserve access to archived historical versions alongside the latest reissued version.
