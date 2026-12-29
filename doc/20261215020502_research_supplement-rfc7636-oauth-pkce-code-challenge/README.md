# Research Supplement: RFC 7636 Proof Key for Code Exchange (PKCE) -- `code_verifier` & `S256`

- **Batch**: `21513-b185` (`code-producer-seat`)
- **Track / Cells**: Track B (`B244`-`B246`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [RFC 7636: Proof Key for Code Exchange by OAuth Public Clients](https://datatracker.ietf.org/doc/html/rfc7636) and [OAuth 2.1 Draft (`draft-ietf-oauth-v2-1-01`)](https://datatracker.ietf.org/doc/html/draft-ietf-oauth-v2-1-01), covering how PKCE mitigates authorization code interception on native, desktop, and browser-based public clients.

## 2. Protocol Flow & `code_verifier` Entropy (`B244`)

- **Cryptographically random `code_verifier` (Section 7.1)**: Before initiating authorization, the client generates a fresh high-entropy random `code_verifier` with at least 256 bits of entropy -- recommended as 32 cryptographically random octets base64url-encoded without padding into a 43-octet URL-safe string.
- **Challenge binding**: The client derives `code_challenge = BASE64URL-ENCODE(SHA256(ASCII(code_verifier)))` for method `S256` (or `code_challenge = code_verifier` for legacy `plain`) and sends `code_challenge` plus `code_challenge_method` in the authorization request.
- **Token endpoint verification**: When redeeming the authorization code at the token endpoint, the client submits the original `code_verifier`. The authorization server recomputes the transformation and denies token issuance unless it matches the stored `code_challenge`.

## 3. Eavesdropper & Downgrade Defenses (`B245`)

- **Mandatory `S256`, never downgrade to `plain` (Section 7.2)**: Authorization servers supporting PKCE are required to support `S256`. Clients MUST NOT downgrade to `plain` if `S256` fails, because an error on `S256` indicates either a faulty server or an active MITM downgrade attack.
- **Why `plain` is unsafe for new deployments**: With `plain`, an observer on the device or HTTP request path who sees `code_challenge` immediately learns `code_verifier`. `S256` protects `code_verifier` even if the initial authorization request is observed.

## 4. Stateless Authorization Server Requirements (`B246`)

- **Embedding `code_challenge` inside the authorization code**: A stateless authorization server may encode `code_challenge` inside the issued authorization `code` instead of keeping server-side state. However, Section 7.2 mandates that if `plain` is allowed and embedded in `code`, the authorization code MUST be encrypted so that only the authorization server can decrypt and extract it.

## 5. Actionable Engineering Takeaways

1. **Require `S256` exclusively for all new OAuth clients and servers**: Disable `plain` unless strictly required for legacy interoperability, and generate a fresh 32-octet CSPRNG `code_verifier` per authorization attempt.
2. **Reject token requests missing `code_verifier` whenever `code_challenge` was bound**: Prevents an attacker who intercepts the redirect URI callback from redeeming the code without possessing the original verifier.
3. **Never log `code_verifier` in client telemetry or server access logs**: Treat it as a one-time proof token whose exposure during flight negates PKCE protection.

## 6. References

- [RFC 7636: Proof Key for Code Exchange by OAuth Public Clients -- IETF Datatracker](https://datatracker.ietf.org/doc/html/rfc7636)
- [draft-ietf-oauth-v2-1-01: OAuth 2.1 PKCE Challenge Derivation -- IETF Datatracker](https://datatracker.ietf.org/doc/html/draft-ietf-oauth-v2-1-01)
