# RFC 9806: Updates to SIP-Based Media Recording (SIPREC) to Correct Metadata Media Type

- **Status:** Proposed Standard (June 2025)
- **Author:** D. Mongrain (IETF SIPCORE, ART Area)
- **Updates:** RFC 7866 (aligning with RFC 7865 and resolving RFC Erratum 7987)
- **Canonical Reference:** https://www.rfc-editor.org/info/rfc9806/
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Purpose and Normative Update

The SIP-based Media Recording (SIPREC) specifications previously contradicted each other on the Content-Type media type for XML recording metadata: RFC 7865 specified `application/rs-metadata+xml`, whereas RFC 7866 used `application/rs-metadata`, and neither document registered the media type with IANA.

RFC 9806 resolves Erratum 7987 and closes the registration gap:

- **Normative Replacement in RFC 7866:** Every occurrence of `application/rs-metadata` in RFC 7866 is replaced with `application/rs-metadata+xml`.
- **Interoperability Note:** Session Recording Clients (SRCs) and Session Recording Servers (SRSs) conforming to RFC 7865 and RFC 9806 emit `application/rs-metadata+xml`; implementations interoperating with unpatched RFC 7866 peers should be aware of the superseded `application/rs-metadata` label.

## 2. IANA Media Type Registration

| Registration Field                                  | Value                                                                 |
| --------------------------------------------------- | --------------------------------------------------------------------- |
| Type name                                           | `application`                                                         |
| Subtype name                                        | `rs-metadata+xml`                                                     |
| Required parameters                                 | N/A                                                                   |
| Optional parameters                                 | N/A                                                                   |
| Encoding considerations                             | Same as `application/xml` per RFC 7303                                |
| Security considerations                             | N/A (inherits RFC 7866 security considerations)                       |
| Interoperability considerations                     | Replaces `application/rs-metadata` previously printed in RFC 7866     |
| Published specification                             | RFC 7865, RFC 9806                                                    |
| Applications                                        | Session Recording Clients (SRCs) and Session Recording Servers (SRSs) |
| Fragment identifier / Magic / Extensions / Mac type | N/A                                                                   |
| Intended usage                                      | `COMMON`                                                              |
| Restrictions on usage                               | None                                                                  |
| Author / Contact                                    | IETF SIPCORE Working Group (`sipcore@ietf.org`)                       |
| Change controller                                   | IETF                                                                  |

## 3. Security Considerations

RFC 9806 clarifies media-type labeling inconsistencies and introduces no new security considerations beyond those already documented in RFC 7866 (and XML media type processing per RFC 7303).

## 4. Conformance Checklist

1. Emit `Content-Type: application/rs-metadata+xml` for all SIPREC XML recording metadata payloads in SRCs and SRSs.
2. Follow RFC 7303 XML media type encoding rules for `application/rs-metadata+xml`.
3. Treat RFC 7866 references to `application/rs-metadata` as superseded by `application/rs-metadata+xml`.
