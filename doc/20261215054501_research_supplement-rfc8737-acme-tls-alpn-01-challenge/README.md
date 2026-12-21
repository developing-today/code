# RFC 8737: ACME TLS-ALPN-01 Domain Validation Challenge

- **Track / Cells**: Track B (`B253`, `B254`, `B255`)
- **Batch**: `21513-b192` (`offset-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Motivation and Replacement of TLS-SNI

RFC 8737 extends the Automated Certificate Management Environment (ACME, RFC 8555) with the `tls-alpn-01` validation method, enabling domain control validation strictly at the TLS layer on port 443 without exposing port 80 (`http-01`) or modifying HTTP backends.

- **Why TLS-SNI was retired**: Early ACME TLS-SNI challenges could be abused on shared multi-tenant hosting platforms where an unprivileged tenant could register an arbitrary SNI validation hostname on the same TLS terminator.
- **Explicit opt-in via ALPN**: `tls-alpn-01` requires the TLS endpoint to explicitly negotiate the dedicated ALPN protocol identifier `acme-tls/1` (RFC 7301), ensuring validation only succeeds on infrastructure deliberately configured to handle ACME TLS-layer proofs.

## 2. The `acme-tls/1` Protocol and Certificate Extension

During validation, the ACME server initiates a TLS 1.2 or higher handshake to the target host, sending the domain name in SNI and advertising `acme-tls/1` in ALPN:

- **Zero application data**: `acme-tls/1` carries no application-layer payload. Once the handshake completes and the validation certificate is inspected, the client MUST immediately close the connection without exchanging further data.
- **Self-signed validation certificate**: The server presents a purpose-built X.509 certificate containing:
  - A `subjectAltName` (`dNSName`) matching the domain being validated (and later extended to IP identifiers by RFC 8738).
  - A **critical** `id-pe-acmeIdentifier` extension (`OBJECT IDENTIFIER ::= { id-pe 31 }`). Marking the extension critical prevents non-ACME TLS clients from inadvertently accepting the validation certificate.
- **ASN.1 payload**: The extension's `extnValue` is the ASN.1 DER encoding of `Authorization ::= OCTET STRING (SIZE (32))`, holding the 32-byte SHA-256 digest of the ACME key authorization string.

## 3. Operational Trade-Offs and Interoperability

- **TLS-terminating proxies and CDNs**: Well suited to edge load balancers and reverse proxies that terminate TLS before forwarding HTTP traffic, and works when port 80 is blocked.
- **Wildcard limitation**: Like `http-01`, `tls-alpn-01` validates individual hostnames (or IPs via RFC 8738) and cannot authorize wildcard identifiers (`*.example.com`), which still require `dns-01`.
- **Standard TLS stack compliance**: Although RFC 8737 does not require RFC 5280 chain validation on the ephemeral certificate, ACME servers using off-the-shelf TLS stacks may still require a valid self-signature and completed handshake.

## 4. Primary Sources

- RFC 8737: Automated Certificate Management Environment (ACME) TLS ALPN Challenge Extension: https://www.rfc-editor.org/info/rfc8737/
- Let's Encrypt Challenge Types (`TLS-ALPN-01`): https://letsencrypt.org/docs/challenge-types/
