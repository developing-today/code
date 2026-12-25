# Research Supplement: RFC 6698 -- DANE TLS Protocol (TLSA Resource Record)

- **Batch**: `21513-b366` (`code-producer-seat`)
- **Track / Cells**: Track E (`E484`-`E486`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: P. Hoffman and J. Schlyter, _The DNS-Based Authentication of Named Entities (DANE) Transport Layer Security (TLS) Protocol: TLSA_, RFC 6698 (August 2012) -- https://www.rfc-editor.org/info/rfc6698/

## 1. TLSA RRtype, Owner Name Prefixing, and Wire Format (E484)

RFC 6698 defines the DNS `TLSA` resource record (RRtype `52`, class-independent) to bind X.509 server certificates or public keys to DNS domain names secured by DNSSEC:

- **Prefixed Owner Name**: Stored at `_<port>._<transport>.<hostname>` (for example, `_443._tcp.www.example.com`), where `<port>` is the decimal TCP/UDP/SCTP port number and `<transport>` is the lowercase transport protocol label.
- **RDATA Wire Format (3-Octet Header + Association Data)**:
  1. `Certificate Usage` (1 octet): `0` (`PKIX-TA`, CA constraint), `1` (`PKIX-EE`, service certificate constraint), `2` (`DANE-TA`, trust anchor assertion), `3` (`DANE-EE`, domain-issued certificate).
  2. `Selector` (1 octet): `0` (full DER-encoded X.509 certificate), `1` (DER-encoded `SubjectPublicKeyInfo` structure only).
  3. `Matching Type` (1 octet): `0` (exact full data, unhashed), `1` (SHA-256 digest, 32 bytes / 64 hex chars), `2` (SHA-512 digest, 64 bytes / 128 hex chars).
  4. `Certificate Association Data`: hexadecimal representation of the selected data or digest.

## 2. Validation Semantics and DNSSEC Trust Coupling (E485)

- **PKIX vs. DANE Modes**:
  - Usages `0` and `1` require standard PKIX chain validation to a locally trusted CA _in addition_ to matching the TLSA record.
  - Usages `2` and `3` bypass the local CA store: `DANE-TA` (`2`) uses the matched certificate as the trust anchor for chain validation, while `DANE-EE` (`3`) directly authenticates the server's end-entity certificate or SPKI.
- **DNSSEC Dependency & Multi-Record Rollover**:
  - Clients MUST only trust TLSA records validated via DNSSEC (`AD` bit from a trusted validating resolver or local validation). Bogus DNSSEC responses MUST cause validation failure.
  - Multiple TLSA records at the same owner name represent a logical OR, enabling zero-downtime key/certificate rollover by publishing both current and next records before swapping server certificates.

## 3. Spec-Gen Invariants and Test Targets (E486)

- **DANE TLSA Validator Test Targets**:
  1. Verify owner-name construction formats `_<port>._<transport>.<fqdn>` with lowercase transport labels and rejects malformed RDATA shorter than 4 octets or mismatched SHA-256 (`!= 32` bytes) / SHA-512 (`!= 64` bytes) lengths.
  2. Verify usage `0`/`1` rejects a matching TLSA record when PKIX chain validation fails, whereas usage `3` (`DANE-EE`) accepts a matching self-signed certificate without a local CA anchor.
  3. Verify selector `1` (`SubjectPublicKeyInfo`) succeeds across certificate renewals that reuse the same key pair, while selector `0` requires an exact certificate match.
  4. Verify a TLSA RRset containing two records (current + next) accepts a TLS handshake matching either record and rejects a handshake matching neither.
- **Primary Source**: P. Hoffman and J. Schlyter, *The DNS-Based Authentication of Named Entities (DANE) Transport Layer Security (TLS) Protocol: TLSA*, RFC 6698 (August 2012) -- https://www.rfc-editor.org/info/rfc6698/
  - Usages `0` and `1` require standard PKIX chain validation to a locally trusted CA *in addition* to matching the TLSA record.
