# Research Supplement: RFC 8162 -- SMIMEA DNS Certificates for S/MIME

- **Batch / Track**: `21513-b449` / Track E (`E595-E597`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: P. Hoffman, J. Schlyter, _Using Secure DNS to Associate Certificates with Domain Names for S/MIME_, RFC 8162 (IETF DANE WG, Experimental, May 2017), DOI `https://doi.org/10.17487/RFC8162`, `https://www.rfc-editor.org/info/rfc8162/`

## 1. Purpose and Resource Record Format

RFC 8162 defines the **SMIMEA** DNS resource record (`RRtype 53`, class-independent) to associate an S/MIME end-entity certificate or public key with an email address via DNSSEC-protected DNS, paralleling TLSA (RFC 6698) for TLS and OPENPGPKEY (RFC 7929) for OpenPGP.

- **Wire & Presentation Format**: Identical to the TLSA record format defined in Section 2.1 of RFC 6698 (Certificate Usage, Selector, Matching Type, and Certificate Association Data).
- **Experiment Goal**: Evaluates DNSSEC-backed key discovery as a mechanism to improve access to S/MIME public keys for end-to-end email encryption and authentication by MUAs, MUA plugins, or MTAs.

## 2. Mapping Email Addresses to DNS Owner Names

Because email local-parts (RFC 5322 / RFC 6530) permit characters that are invalid or case-ambiguous in DNS labels, RFC 8162 defines a deterministic 6-step mapping:

1. Convert the local-part to UTF-8 if represented in another charset.
2. Canonicalize the local-part: remove comments/folding whitespace (CFWS) around dots when unquoted, strip enclosing double quotes, and strip literal quoting.
3. If non-ASCII characters are present, normalize using Unicode Normalization Form C (NFC, per RFC 6530 Section 10.1).
4. Compute the SHA2-256 hash of the canonicalized local-part, truncate to **28 octets** (224 bits), and hex-encode it as the leftmost DNS label (56 hex characters).
5. Append the fixed underscore label `_smimecert` as the second leftmost label.
6. Append the email address's domain name (right-hand side) to produce `<56-hex>._smimecert.<domain>`.

## 3. Transport, Size, and Security Considerations

- **TCP Preference**: Because full X.509 certificates can make SMIMEA responses large, applications SHOULD query SMIMEA records over **TCP** rather than UDP.
- **Amplification Defense**: Authoritative DNS servers MAY decline to serve SMIMEA records over UDP unless the client IP has been verified with DNS Cookies (RFC 7873).
- **Privacy & Policy**: Truncated SHA-256 hashing prevents casual zone-walking of plaintext local-parts in signed zones, though dictionary guessing against known local-parts remains possible; trust-anchor handling remains governed by local client policy.
