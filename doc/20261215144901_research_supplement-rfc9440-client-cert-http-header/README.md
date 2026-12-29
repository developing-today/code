# RFC 9440: `Client-Cert` and `Client-Cert-Chain` HTTP Header Fields for TLS-Terminating Reverse Proxies

- **Batch**: `21513-b210` (Track B, items `B277`-`B279`)
- **Refs**: `developing-today/code#21513`, `#18437`, `#20785`
- **Primary Sources**:
  - [IETF RFC 9440 -- Client-Cert HTTP Header Field](https://www.rfc-editor.org/info/rfc9440/)
  - [HTTP Header Reference -- `Client-Cert`](https://http.dev/client-cert)
  - [HTTP Header Reference -- `Client-Cert-Chain`](https://http.dev/client-cert-chain)

## 1. Purpose and Structured Field Encoding (`B277`)

RFC 9440 (Informational, July 2023) standardizes two request-only HTTP extension headers that let a TLS-terminating reverse proxy (TTRP) convey client certificate material from a mutually authenticated TLS (mTLS) connection to an upstream origin server without vendor-specific header syntax:

- **`Client-Cert`**: A singleton Structured Field Byte Sequence (base64-encoded DER end-entity client certificate wrapped in `:` delimiters). Never carries a list and never appears in HTTP responses.
- **`Client-Cert-Chain`**: A Structured Field List of Byte Sequences carrying the validation chain when the origin server requires intermediate certificates beyond the end-entity certificate. Each certificate is individually DER-encoded and base64-wrapped rather than concatenated into a single blob.

## 2. Chain Ordering and Pairing Rules (`B278`)

- **Validation order**: Certificates in `Client-Cert-Chain` appear in validation order, starting with the issuer of the end-entity client certificate followed by each subsequent intermediate CA.
- **Excluded endpoints**: The end-entity client certificate is always excluded from `Client-Cert-Chain` (it belongs exclusively in `Client-Cert`), and the root trust anchor may be omitted when already held by the origin server.
- **Pairing constraint**: A proxy MUST NOT emit `Client-Cert-Chain` without also emitting `Client-Cert`.

## 3. Mandatory Unconditional Sanitization (`B279`)

Because HTTP headers are trivially forged by untrusted clients, RFC 9440 Section 4 mandates strict boundary sanitization:

- **Unconditional strip at the edge**: A TTRP MUST strip or overwrite any inbound `Client-Cert` and `Client-Cert-Chain` headers on **every** incoming request -- including requests that presented no mTLS client certificate at all. Sanitizing only when a certificate is present leaves a direct header-injection bypass.
- **Trust boundary at the origin**: Origin servers must accept `Client-Cert` / `Client-Cert-Chain` only over an authenticated, isolated channel from their trusted TTRP, and verify that the TTRP only forwards certificates that passed validation (rather than unverified or revoked edge certificates).

## 4. Deployment Audit Checklist

- Confirm reverse-proxy ingress rules unconditionally strip inbound `Client-Cert` and `Client-Cert-Chain` headers before evaluating mTLS state.
- Ensure origin parsers reject empty or malformed `Client-Cert` headers rather than promoting an intermediate from `Client-Cert-Chain`.
