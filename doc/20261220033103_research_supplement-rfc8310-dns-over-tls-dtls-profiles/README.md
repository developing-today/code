# Research Supplement: RFC 8310 -- Usage Profiles for DNS over TLS and DNS over DTLS

- Story: `developing-today/code #21513` (Refs #21513, Refs #18437, Refs #20785)
- Batch / Track / Cells: `21513-b424` / Track E / `E562-E564`
- Primary Source: https://www.rfc-editor.org/info/rfc8310/

## Overview

RFC 8310 (S. Dickinson, D. Gillmor, T. Reddy; March 2018; Standards Track;
updates RFC 7858) defines authentication usage profiles and (D)TLS protocol
profiles for DNS clients and privacy-enabling DNS servers using DNS over TLS
(DoT, RFC 7858) and DNS over DTLS (DoDTLS, RFC 8094).

## Two Privacy Usage Profiles

1. **Strict Privacy Profile**:
   - Requires the DNS client to securely obtain an authentication domain name
     (or SPKI pin set) and authenticate the server certificate.
   - If authentication fails, the client MUST fail closed rather than falling
     back to cleartext, defending against both passive and active on-path
     attackers.
2. **Opportunistic Privacy Profile**:
   - Follows RFC 7435 Opportunistic Security: clients attempt TLS and
     authenticate when credentials are known, but MAY fall back to
     unauthenticated TLS or cleartext DNS if TLS is unavailable, defending
     primarily against passive surveillance.

## Server Credentials and Verification Rules

- A privacy-enabling DNS server MUST implement DoT (RFC 7858), MAY implement
  DoDTLS (RFC 8094), and SHOULD offer credentials verifiable against its
  authentication domain name.
- **Certificate matching**: A compliant DNS client MUST inspect only the
  certificate's `subjectAltName` extension for the reference identifier and
  MUST NOT inspect the legacy `Subject` (CN) field.
- **DANE option**: When using DANE TLSA records (RFC 6698), the client MUST
  validate them with DNSSEC; meta-queries for DANE records MAY run under
  Opportunistic Privacy or cleartext to avoid trust recursion.

## Spec-Gen Takeaways

- Enforce Strict vs. Opportunistic fallback state machines explicitly so a
  Strict-profile client never silently downgrades to cleartext UDP/TCP port 53
  on certificate mismatch or handshake failure.
- Verify `subjectAltName`-only hostname matching in TLS verifier unit tests
  (rejecting certificates that carry the hostname only in Subject CN).
