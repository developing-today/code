# RFC 9806: Updates to SIPREC to Correct Metadata Media Type (D925-D927)

- **Primary Source**: [RFC 9806 -- Updates to SIP-Based Media Recording (SIPREC) to Correct Metadata Media Type](https://www.rfc-editor.org/info/rfc9806/) (D. Mongrain; SIPCORE WG; June 2025; Proposed Standard; updates RFC 7866; DOI `https://doi.org/10.17487/RFC9806`)
- **Batch / Track**: `21513-b699` / Track D (`D925-D927`)
- **Related Issues**: Refs #21513, Refs #18437, Refs #20785

## 1. Normative Correction to RFC 7866

SIPREC is specified across RFC 7865 (Session Initiation Protocol Recording Metadata) and RFC 7866 (Session Recording Protocol). RFC 7865 normatively defined the XML metadata media type as `application/rs-metadata+xml`, whereas RFC 7866 used `application/rs-metadata` (reported in Erratum ID 7987) and neither RFC registered the media type with IANA.

RFC 9806 resolves Erratum 7987 by replacing every occurrence in RFC 7866 of:

- `application/rs-metadata`

with:

- `application/rs-metadata+xml`

## 2. IANA Media Type Registration

| Registration Field                                   | Value                                                                 |
| ---------------------------------------------------- | --------------------------------------------------------------------- |
| Type name                                            | `application`                                                         |
| Subtype name                                         | `rs-metadata+xml`                                                     |
| Required / Optional parameters                       | `N/A` / `N/A`                                                         |
| Encoding considerations                              | Same as `application/xml` per RFC 7303                                |
| Published specifications                             | RFC 7865, RFC 9806                                                    |
| Applications                                         | Session Recording Clients (SRCs) and Session Recording Servers (SRSs) |
| Intended usage                                       | `COMMON` (no usage restrictions)                                      |
| Contact / Author / Change controller                 | IETF SIPCORE Working Group (`sipcore@ietf.org`) / IETF                |
| Deprecated aliases / Magic numbers / File extensions | `N/A`                                                                 |

## 3. Interoperability and Security Considerations

- **Interoperability**: Legacy implementations following unpatched RFC 7866 may emit `application/rs-metadata`; RFC 9806 designates `application/rs-metadata+xml` as the canonical registered media type.
- **Security**: Introduces no new security considerations beyond those already documented in RFC 7866 and RFC 7303 (`application/xml` handling).

## 4. Verification Checklist (Producer Static Audit)

- Confirm SRC/SRS MIME encoders emit `Content-Type: application/rs-metadata+xml` with no required parameters.
- Ensure XML encoding/parsing follows RFC 7303 (`application/xml`) rules.
- If compatibility with unpatched RFC 7866 peers is required, log a deprecation warning when receiving legacy `application/rs-metadata` while always sending `application/rs-metadata+xml`.
