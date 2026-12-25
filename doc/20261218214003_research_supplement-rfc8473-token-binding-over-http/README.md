# Research Supplement: RFC 8473 -- Token Binding over HTTP

- **Batch**: `21513-b365` (`offset-producer-seat`)
- **Track / Cells**: Track C (`C484`-`C486`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: A. Popov, M. Nystroem, D. Balfanz, A. Langley, and J. Hodges, _Token Binding over HTTP_, RFC 8473 (October 2018; companion to RFC 8471 and RFC 8472) -- https://www.rfc-editor.org/rfc/rfc8473

## 1. `Sec-Token-Binding` Request Header and Key-Pair Scoping (C484)

RFC 8473 defines the HTTP binding for the Token Binding Protocol (RFC 8471) negotiated via TLS extension (RFC 8472), allowing HTTP servers to cryptographically bind bearer tokens (cookies, OAuth tokens) to a client's TLS-bound asymmetric key pair so stolen tokens cannot be replayed on another connection:

- **`Sec-Token-Binding` Request Header**: Sent by an HTTP client ONLY when Token Binding was negotiated on the underlying TLS connection. Carries the base64url-encoded (without padding) `TokenBindingMessage` containing at least a `provided_token_binding` structure signing the connection's TLS Exported Keying Material (`EXPORTER-Token-Binding`, 32 bytes).
- **HTTPS Key-Pair Scoping (Privacy vs. Cookie Sharing)**:
  - For privacy, clients MUST use distinct Token Binding key pairs across different eTLD+1 (effective top-level domain + 1 label) sites so servers on unrelated domains cannot correlate users via a shared public key.
  - Within the same eTLD+1, the client uses the same key pair so all servers sharing a domain-scoped cookie observe the same Provided Token Binding ID.

## 2. Federation and `Include-Referred-Token-Binding-ID` (C485)

In federated SSO / OAuth redirect flows, a Relying Party (RP) redirects a browser to an Identity Provider (IdP) that needs to bind a freshly minted assertion or token to the client's **RP** Token Binding ID rather than the IdP's own key:

- **`Include-Referred-Token-Binding-ID: true` Response Header**: When an RP responds with a `3xx` redirect to an IdP over HTTPS, it may include `Include-Referred-Token-Binding-ID: true`.
- **Referred Token Binding Emission**: Upon following that redirect to the IdP, the client includes BOTH its `provided_token_binding` (for the IdP) AND a `referred_token_binding` (for the RP's key pair, signed over the IdP connection's EKM) inside `Sec-Token-Binding`.
- **Single-Hop Rule**: The client sends the `referred_token_binding` only to the immediate redirect target and does not propagate it across unrelated subsequent navigations.

## 3. Spec-Gen Invariants and Test Targets (C486)

- **HTTP Token Binding Verification Test Targets**:
  1. Verify a client omits `Sec-Token-Binding` on plaintext HTTP or on TLS connections where RFC 8472 Token Binding was not negotiated.
  2. Verify a server receiving a bound cookie/token whose embedded Token Binding ID does not match the verified `provided_token_binding` ID in `Sec-Token-Binding` rejects the request as a token-replay attempt.
  3. Verify clients generate distinct Provided Token Binding IDs for `app.example.com` vs. `app.example.org` (different eTLD+1) and reuse the same ID for `a.example.com` and `b.example.com`.
  4. Verify a `302` redirect carrying `Include-Referred-Token-Binding-ID: true` causes the client to attach a `referred_token_binding` for the redirecting origin on the redirected request only.
- **Primary Source**: A. Popov, M. Nystroem, D. Balfanz, A. Langley, and J. Hodges, *Token Binding over HTTP*, RFC 8473 (October 2018; companion to RFC 8471 and RFC 8472) -- https://www.rfc-editor.org/rfc/rfc8473
