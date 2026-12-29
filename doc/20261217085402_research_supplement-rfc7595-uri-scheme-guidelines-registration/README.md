# RFC 7595 (BCP 35): Guidelines and Registration Procedures for URI Schemes

- **Batch**: `21513-b291` (`Track C`, cells `C385`-`C387`)
- **References**: `developing-today/code#21513`, `#18437`, `#20785`
- **Primary Sources**:
  - https://www.rfc-editor.org/info/rfc7595/ (RFC 7595 / BCP 35, D. Thaler, T. Hansen, T. Hardie, L. Masinter, June 2015)
  - https://datatracker.ietf.org/doc/rfc7595/

## 1. Overview and Evolution from RFC 4395

RFC 7595 (Best Current Practice 35) defines the technical guidelines and IANA registration workflow for Uniform Resource Identifier (URI) schemes, obsoleting RFC 4395. Key structural changes introduced by RFC 7595 include:

- **Unified Registry**: Merged the previously separate Permanent, Provisional, and Historical URI scheme registries into a single IANA URI Schemes registry with an explicit `Status` column (`Permanent`, `Provisional`, or `Historical`) and an Expert-approved `Notes` column to reduce collisions and make existing conventions visible in one place.
- **Streamlined Provisional Policy**: Changed `Provisional` registration from Expert Review to **First Come First Served (FCFS)** and removed the mandatory mailing-list review prerequisite for provisional entries, encouraging early registration of real-world schemes to prevent namespace collisions.
- **Reserved Documentation Scheme**: Registered the `example` URI scheme as `Permanent` (Section 8) so specifications, tutorials, and tests can illustrate URI syntax without colliding with deployed or future production schemes.

## 2. Registration Status Tiers and Policies

| Status          | IANA Policy                                                   | Intended Use                                                             | Specification Requirement                                        |
| :-------------- | :------------------------------------------------------------ | :----------------------------------------------------------------------- | :--------------------------------------------------------------- |
| **Permanent**   | Expert Review (IESG approval for IETF Standards Track)        | Standards and long-lived, broadly interoperable Internet schemes         | Full public specification REQUIRED; meets all Section 3 criteria |
| **Provisional** | First Come First Served                                       | Deployed, experimental, or community schemes needing collision avoidance | Full specification optional; lightweight template sufficient     |
| **Historical**  | Expert Review (IESG approval to move Permanent -> Historical) | Deprecated, obsolete, or superseded schemes preserved for reference      | Documented reason for retirement / non-use                       |

Private use inside closed environments (Section 6) still risks collisions when URIs leak across boundaries; RFC 7595 strongly encourages `Provisional` registration or constructing the scheme name from a reversed domain name or unique namespace (Section 3.8).

## 3. Section 3 Criteria for Permanent Scheme Definitions

Permanent URI scheme specifications MUST satisfy nine design dimensions:

1. **Demonstrable, New, Long-Lived Utility (3.1)**: Justify why a new scheme is required rather than reusing `https:`, `urn:`, or existing media/fragment conventions.
2. **Syntactic Compatibility (3.2)**: Conform to RFC 3986 generic URI syntax (`scheme = ALPHA *( ALPHA / DIGIT / "+" / "-" / "." )`), reuse hierarchical `//authority/path` forms where hierarchical naming applies, and avoid inventing incompatible delimiters.
3. **Well Defined (3.3)**: Unambiguously specify syntax, canonicalization, equivalence, and resolution behavior.
4. **Definition of Operations (3.4)**: Define what invoking or dereferencing the URI does (including a default operation, or explicitly stating when no GET-like retrieval exists).
5. **Context of Use (3.5)**: Document which protocols and applications consume the scheme and any usage restrictions.
6. **Internationalization and Character Encoding (3.6)**: Align with RFC 3986 percent-encoding of UTF-8 octets and IRI mapping (RFC 3987).
7. **Clear Security and Privacy Considerations (3.7)**: Explicitly document privacy-sensitive scheme-specific parts, spoofing/confusion risks, and transport assumptions.
8. **Scheme Name Considerations (3.8)**: Avoid colliding with registered schemes, file extensions, or trademarks; prefer short, clear ASCII names (or domain-derived prefixes for vendor-scoped schemes).
9. **Interoperability Considerations (3.9)**: Call out cross-platform handler registration and parser edge cases.

## 4. Registration Template and Lifecycle

RFC 7595 Section 7.4 trims the registration template to five core fields (moving syntax and encoding details into the referenced scheme specification):

- `Scheme name`
- `Status` (`Permanent`, `Provisional`, or `Historical`)
- `Applications/protocols that use this scheme name`
- `Contact`
- `Change controller` (plus `References` and optional `Notes`)

For `Permanent` requests, applicants circulate the proposal for community review (four weeks is recommended), address feedback, and submit to IANA, which marks the entry `Pending Review` while the Designated Expert decides whether to accept as `Permanent`, suggest `Provisional`, or escalate for IETF/IESG review.

| Status          | IANA Policy                                                   | Intended Use                                                             | Specification Requirement                                        |
| :-------------- | :------------------------------------------------------------ | :----------------------------------------------------------------------- | :--------------------------------------------------------------- |
| **Permanent**   | Expert Review (IESG approval for IETF Standards Track)        | Standards and long-lived, broadly interoperable Internet schemes         | Full public specification REQUIRED; meets all Section 3 criteria |
| **Provisional** | First Come First Served                                       | Deployed, experimental, or community schemes needing collision avoidance | Full specification optional; lightweight template sufficient     |
| **Historical**  | Expert Review (IESG approval to move Permanent -> Historical) | Deprecated, obsolete, or superseded schemes preserved for reference      | Documented reason for retirement / non-use                       |
