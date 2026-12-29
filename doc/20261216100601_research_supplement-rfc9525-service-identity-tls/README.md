# RFC 9525: Service Identity in TLS (Obsoleting RFC 6125)

- **Batch**: `21513-b246` (`code-producer-seat`)
- **Track / Cells**: Track B (`B325`-`B327`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Producer-complete, statically audited (`compiled_by_producer: false`)

## 1. Key Normative Changes from RFC 6125

Published in November 2023 (P. Saint-Andre & R. Salz), **RFC 9525** obsoletes RFC 6125 and modernizes how TLS clients construct reference identifiers and verify presented identities in X.509 certificates (complementing, rather than replacing, PKIX certification path validation in RFC 5280):

1. **Complete removal of `CN-ID` (Common Name fallback)**: Domain names MUST NOT be placed in or checked against the certificate subject's `commonName` (`CN`) attribute; service identity is expressed exclusively via `subjectAltName` (SAN) entries.
2. **Wildcard support by default, strictly constrained**: Wildcard matching is enabled by default, but a presented wildcard identifier is valid **only** if it contains a single `*` character appearing as the **complete left-most label** (for example, `*.example.com`). Partial-label wildcards (like `f*.example.com`) or non-left-most wildcards are invalid and MUST be ignored.
3. **Explicit `IP-ID` coverage**: Distinguishes IPv4/IPv6 addresses from DNS names using the RFC 3986 Section 3.2.2 "first-match-wins" rule (because dotted-quad IPv4 strings are syntactically valid DNS names).

## 2. Taxonomy of Presented Identifier Types (`subjectAltName`)

| Identifier Type | Direct vs. Indirect                | Unrestricted vs. Service-Restricted    | Notes                                                                             |
| --------------- | ---------------------------------- | -------------------------------------- | --------------------------------------------------------------------------------- |
| `DNS-ID`        | Direct                             | Unrestricted                           | Baseline FQDN identifier (`dNSName`); SHOULD be included for interoperability.    |
| `IP-ID`         | Direct                             | Unrestricted                           | Exact IPv4 or IPv6 address match (`iPAddress`).                                   |
| `SRV-ID`        | Typically indirect (can be direct) | Restricted to application service type | Scoped via DNS SRV service label (e.g., XMPP).                                    |
| `URI-ID`        | Direct                             | Restricted to application service type | Scheme matched case-insensitively plus FQDN host (e.g., `sip:voice.example.edu`). |

## 3. Verification Procedure

1. **Construct reference identifiers**: The client derives one or more reference identifiers from the user-intended source domain (must be an FQDN; non-FQDNs are out of scope) and, where applicable, the application service type.
2. **Match presented identifiers**: The client compares reference identifiers against SAN entries (`DNS-ID`, `IP-ID`, `SRV-ID`, `URI-ID`). If an application service type is present, both the domain and the service type MUST match.
3. **Wildcard nuance**: TLS wildcard matching under RFC 9525 matches exactly one single label at the left-most position -- unlike DNS wildcards (RFC 1034 / RFC 4592), which can match multiple labels.

## 4. Sources

- RFC 9525: Service Identity in TLS: https://www.rfc-editor.org/info/rfc9525/
- RFC 6125 (Obsoleted predecessor): https://www.rfc-editor.org/info/rfc6125/
  | Identifier Type | Direct vs. Indirect | Unrestricted vs. Service-Restricted | Notes |
  | --- | --- | --- | --- |
  | `DNS-ID` | Direct | Unrestricted | Baseline FQDN identifier (`dNSName`); SHOULD be included for interoperability. |
  | `IP-ID` | Direct | Unrestricted | Exact IPv4 or IPv6 address match (`iPAddress`). |
  | `SRV-ID` | Typically indirect (can be direct) | Restricted to application service type | Scoped via DNS SRV service label (e.g., XMPP). |
  | `URI-ID` | Direct | Restricted to application service type | Scheme matched case-insensitively plus FQDN host (e.g., `sip:voice.example.edu`). |
