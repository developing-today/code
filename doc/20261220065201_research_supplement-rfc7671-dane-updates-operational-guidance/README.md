# Research Supplement: RFC 7671 -- DANE Protocol Updates and Operational Guidance

- **Batch / Track**: `21513-b447` / Track E (`E592-E594`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: V. Dukhovni, W. Hardaker, _The DNS-Based Authentication of Named Entities (DANE) Protocol: Updates and Operational Guidance_, RFC 7671 (Proposed Standard, October 2015), `https://www.rfc-editor.org/info/rfc7671/`

## 1. Scope and Relationship to RFC 6698

RFC 7671 clarifies and updates the DANE TLSA specification (RFC 6698) based on operational and implementation experience across TLS clients, servers, and DNSSEC deployments. It provides normative updates for certificate-usage evaluation, CNAME handling, chain construction, and operational key rollover.

## 2. TLSA Certificate Usages and Practical Recommendations

- **Usage Semantics**: Clarifies `PKIX-TA(0)`, `PKIX-EE(1)`, `DANE-TA(2)`, and `DANE-EE(3)` (using the acronyms from RFC 7218) as well as private-use matching type `PrivMatch(255)`.
- **DANE-EE(3) and DANE-TA(2) Preference**: Outside the web browser ecosystem, there is no universal canon of trusted public CAs; RFC 7671 notes there is no security advantage in preferring `PKIX-TA(0)` or `PKIX-EE(1)` when `DANE-TA(2)` and `DANE-EE(3)` are supported.
- **PKIX-TA(0) Chain Construction**: When validating a `PKIX-TA(0)` TLSA record, if no matching certificate has yet been found, a client MUST continue extending the certificate chain even after encountering a locally trusted anchor certificate.

## 3. Multi-Tenant Hosting and CNAME Behavior

- **CNAME Aliasing**: Clarifies how TLS servers hosting multiple customer domains can alias customer hostnames via `CNAME` to a provider-managed target name (for example, `www.example.com. IN CNAME ex-com.example.net.`).
- **Operational Simplification**: Associating a single certificate with the provider's canonical TLSA target simplifies multi-domain hosting without requiring the certificate to embed every customer reference identifier when `DANE-EE(3)` is used cleanly with DNSSEC-validated CNAME chains.

## 4. Specification and Operational Relevance

- **Rollover Safety**: Operators rotating TLS keys or certificates must publish both old and new TLSA records (or use `SPKI(1)` selectors across certificate renewals with the same keypair) for at least one DNS TTL window before switching server certificates.
- **Validator Consistency**: Clients must distinguish DNSSEC-bogus responses (hard fail) from insecure/unsigned responses (fall back to standard PKIX or opportunistic policy depending on application profile).
