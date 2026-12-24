# RFC 3161: Internet X.509 PKI Time-Stamp Protocol (TSP)

Refs #21513, #18437, #20785

## Primary Sources

- [RFC 3161: Internet X.509 Public Key Infrastructure Time-Stamp Protocol (TSP)](https://www.rfc-editor.org/info/rfc3161/)
- [RFC 5816: ESSCertIDv2 Update for RFC 3161](https://www.rfc-editor.org/info/rfc5816/)

## Purpose & Trust Model

RFC 3161 (August 2001, Adams, Cain, Pinkas, Zuccherato) defines a protocol for obtaining cryptographic **Time-Stamp Tokens (TSTs)** from a trusted third party -- a **Time-Stamping Authority (TSA)** -- proving that a specific datum existed before a particular point in time. This underpins long-term digital signatures that remain verifiable even after the original signing certificate expires.

## Core TSA Requirements (Section 2.1)

A compliant TSA is REQUIRED to:

1. Use a trustworthy source of time and include a trustworthy time value in every token.
2. Include a unique integer serial number in every newly generated time-stamp token.
3. Produce a token upon receiving a valid request from a supported subscriber when possible.
4. Include an OID identifying the security policy under which the token was issued.
5. Time-stamp **only a hash representation** (data imprint) produced by a one-way collision-resistant hash function identified by an OID -- never the raw document itself.

## Encoding, Status & Transport Conventions

- **Time encoding**: DER-encoded `GeneralizedTime` in UTC (`YYYYMMDDhhmmss[.s...]Z`), which MUST terminate with `Z`.
- **Status structure**: `PKIStatusInfo` carries `status` (`PKIStatus`, e.g., `granted (0)`), optional `statusString`, and optional `failInfo`.
- **File extensions & transport**: File-based exchanges SHOULD use `.tsq` (Time-Stamp Query) for requests and `.tsr` (Time-Stamp Reply) for responses; RFC 3161 also specifies TCP socket-based transport and HTTP/email transports.
- **RFC 5816 update (2010)**: Adds `ESSCertIDv2` alongside `ESSCertID` in `TSTInfo` signing-certificate references to support migration beyond SHA-1 while preserving backward compatibility.

## Security Considerations

- **TSA key compromise**: If the TSA private key is compromised, its certificate SHALL be revoked (with `reasonCode` recommended); using tokens from two independent TSAs mitigates single-TSA compromise.
- **Key lifetime & re-timestamping**: TSA signing keys have finite lifetimes; long-lived proofs can be preserved via Evidence Recording Authorities or periodic re-timestamping.
- **Client nonce delay risk**: A client relying solely on a nonce without a local clock check SHOULD bound how long it waits for a TSA reply because an on-path attacker can introduce arbitrary delays.
