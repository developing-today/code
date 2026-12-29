# Track E Supplement (E100-E102): RFC 8705 OAuth 2.0 Mutual-TLS Client Authentication & Certificate-Bound Access Tokens

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track E (Identity, Auth & Access Control) -- `E100`, `E101`, `E102`
- **Created**: 2026-12-12T20:42:00Z

## 1. Scope & Motivation

Standard OAuth 2.0 bearer access tokens can be replayed by any party that
intercepts them from logs, proxies, or compromised hosts. RFC 8705 (Proposed
Standard) mitigates bearer token theft by binding OAuth 2.0 client
authentication and issued access tokens to the client's X.509 certificate
presented during a mutual-TLS (mTLS) handshake.

## 2. Mutual-TLS Client Authentication Methods (`E100`)

RFC 8705 defines two distinct mTLS client authentication mechanisms at the
authorization server's token endpoint (as well as introspection under RFC 7662
and revocation under RFC 7009):

| Method                                                                 | Trust Model                                                    | Client Metadata & Verification                                                                                                                                                                       |
| ---------------------------------------------------------------------- | -------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **PKI Mutual-TLS (`tls_client_auth`)**                                 | X.509 certificate chain validated against a trusted CA         | Client presents a CA-issued certificate; authorization server validates the chain and matches a configured subject identifier (such as `tls_client_auth_subject_dn`, SAN DNS, SAN URI, or SAN email) |
| **Self-Signed Certificate Mutual-TLS (`self_signed_tls_client_auth`)** | Direct public-key / certificate pinning without a CA hierarchy | Client registers its public key via JWKS (`jwks` or `jwks_uri`); authorization server checks that the certificate presented on the TLS connection matches a registered key                           |

- **Missing or Mismatched Certificate at Token Endpoint**: When a client
  configured for mTLS omits a client certificate or presents one that fails
  validation, the authorization server rejects the request with the OAuth 2.0
  `invalid_client` error.

## 3. Certificate-Bound Access Tokens & `cnf.x5t#S256` (`E101`)

- **Confirmation Claim Structure**: RFC 8705 binds an access token to the
  client's TLS certificate using the JWT Confirmation Method (`cnf`) claim with
  member `x5t#S256`:
  ```json
  {
    "cnf": {
      "x5t#S256": "<base64url-encoded SHA-256 thumbprint without '=' padding>"
    }
  }
  ```
- **Thumbprint Computation**: `x5t#S256` is the base64url-encoded (no `=`
  padding) SHA-256 hash of the DER-encoded X.509 client certificate presented
  at the token endpoint.
- **Opaque Tokens via Introspection**: For non-JWT opaque access tokens, the
  authorization server returns the same `cnf: { "x5t#S256": "..." }` object in
  the RFC 7662 token introspection response so protected resources can enforce
  the binding uniformly.
- **Resource Server Enforcement**: On every API call, the protected resource
  computes the SHA-256 thumbprint of the client's mTLS connection certificate
  and compares it against `cnf.x5t#S256`. A missing certificate or thumbprint
  mismatch MUST be rejected with HTTP `401 Unauthorized` and error code
  `invalid_token`.

## 4. Operational Trade-Offs & Reverse-Proxy Termination (`E102`)

- **mTLS Termination Behind Load Balancers**: When TLS terminates at an edge
  gateway or reverse proxy rather than the application process, the proxy must
  strip untrusted client-supplied headers and forward the verified peer
  certificate (or its computed SHA-256 thumbprint) over a trusted internal hop
  so attackers cannot spoof `x5t#S256`.
- **Certificate Rotation Impact**: Rotating a client's X.509 certificate
  invalidates all still-unexpired access tokens bound to the previous
  thumbprint. Clients should either drain in-flight tokens before switching
  certificates or acquire fresh tokens immediately under the new TLS session.

## 5. Primary References

- IETF RFC 8705 -- OAuth 2.0 Mutual-TLS Client Authentication and Certificate-Bound Access Tokens:
  https://www.rfc-editor.org/rfc/rfc8705
- Safewhere Identify Docs -- Mutual-TLS Client Authentication and Certificate-Bound Access Tokens (RFC 8705 & RFC 7662 introspection):
  https://docs.safewhere.com/identify/concepts/connections/oauth/concepts/mutual-tls-client-authentication-and-certificate-bound-access-tokens.html
  | Method | Trust Model | Client Metadata & Verification |
  | --- | --- | --- |
  | **PKI Mutual-TLS (`tls_client_auth`)** | X.509 certificate chain validated against a trusted CA | Client presents a CA-issued certificate; authorization server validates the chain and matches a configured subject identifier (such as `tls_client_auth_subject_dn`, SAN DNS, SAN URI, or SAN email) |
  | **Self-Signed Certificate Mutual-TLS (`self_signed_tls_client_auth`)** | Direct public-key / certificate pinning without a CA hierarchy | Client registers its public key via JWKS (`jwks` or `jwks_uri`); authorization server checks that the certificate presented on the TLS connection matches a registered key |
