# RFC 4035: Protocol Modifications for the DNS Security Extensions (DNSSEC)

Refs #21513, #18437, #20785

## Primary Sources

- [RFC 4035: Protocol Modifications for the DNS Security Extensions](https://www.rfc-editor.org/info/rfc4035/)
- [RFC 9364: DNS Security Extensions (DNSSEC)](https://www.rfc-editor.org/info/rfc9364/)

## Role in the Core DNSSEC Triad

RFC 4035 (March 2005, Arends, Austein, Larson, Massey, Rose; obsoleting RFC 2535) completes the core DNSSEC triad alongside RFC 4033 (overview) and RFC 4034 (resource records). It specifies protocol behavior for zone signing, authoritative name servers serving signed zones, security-aware resolvers, and response authentication.

## Zone Signing & Delegation Cut Rules

- **Parental `NSEC` and `DS` at zone cuts**: RFC 4035 updates base DNS rules to permit `NSEC` and `DS` RRsets on the **parental side** of a delegation point (zone cut); these RRsets are authoritative for the parent zone.
- **Unsigned glue**: Glue address RRsets (`A`/`AAAA`) associated with delegations MUST NOT be signed by the parent zone.
- **Original TTL reconstruction**: Because caching resolvers decrement TTLs on cached RRsets, validators reconstruct the original TTL from the `RRSIG` Original TTL field before verifying signatures.

## Header Flags & EDNS `DO` Bit

DNSSEC allocates two bits in the DNS message header and relies on the EDNS OPT pseudo-RR `DO` bit (RFC 3225):

- **`DO` (DNSSEC OK) bit**: When a query sets `DO`, a security-aware authoritative name server for a signed zone MUST include relevant `RRSIG`, `NSEC`, and `DS` records in its response.
- **`AD` (Authentic Data) bit**: Set by a security-aware recursive server to indicate that all data in the Answer and Authority sections has been cryptographically validated according to local policy.
- **`CD` (Checking Disabled) bit**: Controlled by resolvers to request unvalidated responses (e.g., when a downstream stub or validating resolver performs its own validation); a security-aware name server MUST copy the `CD` bit from the query into the corresponding response.

## Security-Aware Resolver Verification

- A security-aware resolver MUST support the Section 5 signature verification and authenticated denial-of-existence mechanisms and SHOULD apply them to every received response (including authenticating authoritative error indications and verifying `DNAME`-synthesized records against authentic `DNAME` RRs).
- `DS` validation requires the referenced child `DNSKEY` to have the Zone Key flag (bit 7) set; otherwise neither the `DS` nor the `DNSKEY` may be used for validation.
