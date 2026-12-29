# Track B Research Supplement: RFC 9449 OAuth 2.0 Demonstrating Proof of Possession (DPoP)

- **Cells**: `B271`, `B272`, `B273`
- **Batch**: `21513-b205` (`code-producer-seat`)
- **Refs**: `#21513`, `#18437`, `#20785`

## 1. Application-Layer Sender Constraining (B271)

RFC 9449 defines **Demonstrating Proof of Possession (DPoP)** as an application-level mechanism to sender-constrain OAuth 2.0 access tokens and (for public clients) refresh tokens without requiring mutual TLS (`RFC 8705`) or transport-layer token binding:

- **Asymmetric Key Binding**: The client holds an asymmetric public/private key pair (for example, ES256 / P-256 stored in non-extractable browser or hardware-backed key storage) and sends a freshly signed `DPoP` HTTP header JWT on token and resource requests.
- **Confirmation Claim (`cnf.jkt`)**: The authorization server verifies the proof, computes the RFC 7638 SHA-256 JWK thumbprint of the client's public key, and binds the issued token via `cnf.jkt`, returning `token_type: DPoP` instead of `Bearer`.
- **Non-Authentication Role**: DPoP constrains token presentation to the key holder; it does not replace OAuth client authentication.

## 2. DPoP Proof JWT Anatomy and Verification (B272)

Each DPoP proof is a short-lived, single-request JWS signed with an asymmetric algorithm (symmetric algorithms such as `HS256` are forbidden):

- **JOSE Header**:
  - `typ`: MUST be `"dpop+jwt"`.
  - `alg`: Asymmetric signature algorithm (e.g., `ES256`, `EdDSA`).
  - `jwk`: Public key in JWK format (MUST NOT contain private key parameters).
- **Payload Claims**:
  - `jti`: Unique token identifier for replay detection within the freshness window.
  - `htm`: HTTP method of the target request (e.g., `POST`, `GET`).
  - `htu`: HTTP target URI **without** query string or fragment components.
  - `iat`: Creation timestamp checked within a tight server skew window.
  - `ath` (resource server requests): Base64url-encoded SHA-256 hash of the presented access token, preventing reuse of one proof across different access tokens.
  - `nonce` (when required): Server-issued freshness value from a prior `DPoP-Nonce` response header.

## 3. Resource Server Checks and Nonce Rotation (B273)

- **Authorization Header Scheme**: Resource servers expect `Authorization: DPoP <access_token>` alongside the `DPoP: <proof_jwt>` header, verify the proof signature and `htm`/`htu`/`jti`/`iat`/`ath`, and confirm the embedded public key's RFC 7638 thumbprint matches the token's `cnf.jkt`.
- **Per-Server Nonces**: Authorization servers and resource servers issue and rotate `DPoP-Nonce` values independently to limit proof pre-computation; clients retry with the latest server-specific nonce when challenged.
- **Observability Hygiene**: Servers should avoid logging raw DPoP proof headers to prevent leaking request-bound cryptographic metadata into telemetry pipelines.

## Sources

- IETF RFC 9449, _OAuth 2.0 Demonstrating Proof of Possession (DPoP)_: https://datatracker.ietf.org/doc/html/rfc9449
- IETF RFC 7638, _JSON Web Key (JWK) Thumbprint_: https://datatracker.ietf.org/doc/html/rfc7638
- IETF RFC 9449, _OAuth 2.0 Demonstrating Proof of Possession (DPoP)_: https://datatracker.ietf.org/doc/html/rfc9449
- IETF RFC 7638, _JSON Web Key (JWK) Thumbprint_: https://datatracker.ietf.org/doc/html/rfc7638
