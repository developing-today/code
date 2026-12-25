# Research Supplement: RFC 5802 & RFC 7677 SCRAM / SCRAM-SHA-256(-PLUS) (B499-B501)

- **Story**: `Refs #21513` (`Refs #18437`, `Refs #20785`)
- **Batch / Cells**: `21513-b376` / `B499-B501` (Track B)
- **Primary Sources**:
  - IETF RFC 5802, _Salted Challenge Response Authentication Mechanism (SCRAM) SASL and GSS-API Mechanisms_, C. Newman, A. Menon-Sen, A. Melnikov, N. Williams (July 2010): https://www.rfc-editor.org/info/rfc5802/
  - IETF RFC 7677, _SCRAM-SHA-256 and SCRAM-SHA-256-PLUS Simple Authentication and Security Layer (SASL) Mechanisms_, T. Hansen (November 2015): https://www.rfc-editor.org/info/rfc7677/

## 1. Protocol Properties and Message Structure

SCRAM is a client-first, challenge-response SASL and GSS-API authentication family that avoids transmitting plaintext passwords on the wire and avoids storing raw passwords on the server. Messages are comma-separated lists of single-letter attribute-value pairs with canonical RFC 4648 Base64 encoding (no whitespace):

- **`s`**: Base64-encoded per-user random salt sent in the server's first message.
- **`i`**: PBKDF2-style iteration count for the selected hash function and user.
- **`p`**: Base64-encoded `ClientProof` proving client knowledge of the salted password without exposing `StoredKey` or `ServerKey`.
- **`v`**: Base64-encoded `ServerSignature` sent in the server-final message (additional data with success) proving the server holds the user's `ServerKey` (mutual authentication over the concatenated `AuthMessage`).

Key protocol properties from RFC 5802 Section 5:

- Client-first mechanism sending additional verification data on success.
- Supports authorization identity (`authzid`) transfer protected by the authentication hash.
- Provides **no** SASL security layer; confidentiality and integrity come from an external transport such as TLS bound via channel binding.
- Supports optional and mandatory extensions; unrecognized mandatory extensions MUST fail authentication (e.g., `extensions-not-supported`), while unknown optional extensions MUST be ignored.

## 2. Channel Binding (`-PLUS`) and Downgrade Protection

SCRAM negotiates TLS channel binding via the `-PLUS` mechanism suffix and the GS2 header `gs2-cbind-flag`:

- `n`: Client does not support channel binding.
- `y`: Client supports channel binding but believes the server does not (detects MITM stripping of `-PLUS` advertisement when the server actually supports it).
- `p=<cb-name>`: Client requires channel binding using the named type (e.g., `tls-server-end-point` or `tls-unique`).

In GSS-API usage, SCRAM security contexts always set `GSS_C_MUTUAL_FLAG` (`mutual_state = TRUE`) and support standard acceptor name syntaxes such as `GSS_C_NT_HOSTBASED_SERVICE`.

## 3. SHA-256 Upgrade (RFC 7677) and TLS 1.3 Update

RFC 7677 registers `SCRAM-SHA-256` and `SCRAM-SHA-256-PLUS` using identical RFC 5802 mechanics with SHA-256 (`RFC 6234`) replacing SHA-1 for `HMAC()` and `H()`, establishes the IANA `SASL SCRAM Family Mechanisms` registry, and is updated by `RFC 9266` for TLS 1.3 channel bindings (`tls-exporter`).

## 4. Architecture and Verification Notes

- Always prefer `SCRAM-SHA-256-PLUS` over TLS with channel binding enabled to prevent credential-relay and MITM attacks.
- Enforce a minimum iteration count `i` on both client and server and verify `ServerSignature` (`v`) before trusting the authenticated session.
  - IETF RFC 5802, _Salted Challenge Response Authentication Mechanism (SCRAM) SASL and GSS-API Mechanisms_, C. Newman, A. Menon-Sen, A. Melnikov, N. Williams (July 2010): https://www.rfc-editor.org/info/rfc5802/
  - IETF RFC 7677, _SCRAM-SHA-256 and SCRAM-SHA-256-PLUS Simple Authentication and Security Layer (SASL) Mechanisms_, T. Hansen (November 2015): https://www.rfc-editor.org/info/rfc7677/
