# RFC 9850: The SSLKEYLOGFILE Format for TLS

- **Document**: [RFC 9850](https://www.rfc-editor.org/info/rfc9850/)
- **Status**: Informational (July 2026)
- **Stream / Area / WG**: IETF / Security Area (SEC) / Transport Layer Security (TLS)
- **Authors**: M. Thomson, Y. Rosomakho, H. Tschofenig
- **Issue References**: Refs #21513, Refs #18437, Refs #20785

## 1. Scope and Applicability

RFC 9850 documents the `SSLKEYLOGFILE` text format used to log per-connection secrets from TLS 1.2, TLS 1.3 (RFC 9846), DTLS 1.3, QUIC (RFC 9000/9001), and Encrypted Client Hello (ECH, RFC 9849) so diagnostic tools can decrypt captured traffic.

- **Test-Only Applicability (Section 1.1)**: Exposing key logs completely undermines TLS confidentiality, integrity, and forward secrecy. This mechanism **MUST NOT** be used in production systems; compiled software should use conditional compilation so production binaries cannot enable key logging.

## 2. File Syntax and Parsing Rules (Section 2)

- **Encoding**: UTF-8 without a Byte Order Mark (`U+FEFF` **MUST NOT** appear). Format tokens are ASCII; comments MAY contain UTF-8.
- **Line Endings & Comments**: Parsers **MUST** accept `CRLF`, `CR`, or `LF`. Empty lines and lines starting with `#` (`U+23`) are ignored.
- **Record Grammar**: Each non-comment line holds three space-separated (`U+20`) fields:
  ```text
  <label> <client_random> <secret>
  ```
  - `label`: Uppercase secret type identifier.
  - `client_random`: 32-byte `ClientHello.random` encoded as 64 hex characters (case-insensitive; parsers MUST accept both lowercase and uppercase hex).
  - `secret`: Hex-encoded secret whose byte length depends on the cipher suite / hash / KEM.
- Secrets are written continuously as generated and may be interleaved across concurrent connections; cipher suites and protocol parameters are not annotated in the log, so a handshake capture is needed alongside the key log.

## 3. Registered Secret Labels (Sections 2.1-2.3 & Section 4.2)

IANA created the `TLS SSLKEYLOGFILE Labels` registry (policy: `Specification Required`) with 10 initial entries:

### 3.1 TLS 1.3 Labels (Use Inner `ClientHello.random` if ECH Succeeded, Else Outer)

- `CLIENT_EARLY_TRAFFIC_SECRET`: Client 0-RTT early data records.
- `EARLY_EXPORTER_SECRET`: Early exporter secret.
- `CLIENT_HANDSHAKE_TRAFFIC_SECRET`: Client handshake records.
- `SERVER_HANDSHAKE_TRAFFIC_SECRET`: Server handshake records.
- `CLIENT_TRAFFIC_SECRET_0`: Initial client application data (`client_application_traffic_secret_0`).
- `SERVER_TRAFFIC_SECRET_0`: Initial server application data (`server_application_traffic_secret_0`).
- `EXPORTER_SECRET`: Post-handshake exporter secret.

### 3.2 TLS 1.2 and Earlier

- `CLIENT_RANDOM`: Connection master secret (higher risk than TLS 1.3 secrets because it also allows session resumption, endpoint impersonation, renegotiation injection, and `Finished` forgery).

### 3.3 ECH Labels (Always Use Outer `ClientHello.random`)

- `ECH_SECRET`: HPKE KEM `shared_secret` used to encrypt/decrypt `ClientHelloInner`.
- `ECH_CONFIG`: Hex-encoded serialized `ECHConfig` used to construct the ECH extension.

## 4. Media Type and Security Considerations (Sections 3-4)

- **Media Type**: `application/sslkeylogfile` (UTF-8 without BOM or ASCII; `Intended usage: COMMON`).
- **Active Injection & Exporter Risk**: Because logged traffic secrets derive symmetric keys, an attacker can inject or modify active-connection data, not only passively decrypt. Exporter secrets can compromise application-layer session bindings (RFC 8471) or Exported Authenticators (RFC 9261); implementations may omit exporter secrets or require separate authorization.
- **Access Control & HPKE Surface**: Strict OS file permissions and launch-context authorization are required. Exposing `ECH_SECRET` reveals `ClientHelloInner` (including SNI) and introduces extra key-extraction surface in HPKE libraries.
