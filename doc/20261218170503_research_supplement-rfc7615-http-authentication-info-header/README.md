# Research Supplement: RFC 7615 -- HTTP `Authentication-Info` and `Proxy-Authentication-Info`

- **Batch**: `21513-b356` (`code-producer-seat`)
- **Track / Cells**: Track C (`C472`-`C474`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: J. Reschke, _HTTP Authentication-Info and Proxy-Authentication-Info Response Header Fields_, RFC 7615 -- https://www.rfc-editor.org/rfc/rfc7615

## 1. Purpose and Decoupling from Digest Auth (C472)

RFC 7615 extracts and standardizes the **`Authentication-Info`** and **`Proxy-Authentication-Info`** HTTP response header fields (previously defined inside RFC 2617 exclusively for HTTP Digest Authentication) so any HTTP authentication scheme can return post-authentication metadata on successful responses:

- **Mutual Authentication & Nonce Rotation**: Allows the origin server (via `Authentication-Info`) or proxy (via `Proxy-Authentication-Info`) to prove knowledge of the shared secret back to the client (`rspauth`), confirm the client nonce and nonce count (`cnonce`, `nc`, `qop`), and supply a fresh `nextnonce` so the client can preemptively avoid a 401/407 round-trip on the next request.
- **Scheme-Agnostic ABNF Syntax**:
  ```abnf
  Authentication-Info       = #auth-param
  Proxy-Authentication-Info = #auth-param
  ```
  Both headers carry a comma-separated list of `auth-param` (`token BWS "=" BWS ( token / quoted-string )`) pairs whose semantics are defined by the authentication scheme used in the corresponding `Authorization` or `Proxy-Authorization` request header.

## 2. Hop-by-Hop vs. End-to-End Scope and Caching Rules (C473)

- **`Authentication-Info` (End-to-End)**:
  - Sent by the origin server to the user agent in response to an `Authorization`-authenticated request.
  - Because it carries user-specific authentication state, shared caches MUST NOT serve responses containing `Authentication-Info` to other clients unless explicitly permitted by cache directives (and RFC 7615 notes `Authentication-Info` is typically sent on authenticated responses subject to RFC 9111/7234 shared-cache restrictions).
- **`Proxy-Authentication-Info` (Hop-by-Hop)**:
  - Applies strictly to the single hop between the client and the authenticating proxy (in response to `Proxy-Authorization`).
  - Intermediaries MUST NOT forward `Proxy-Authentication-Info` beyond the immediate proxy hop (or mix it with origin `Authentication-Info`).
- **Trailer Usage**: Both header fields MAY be sent in HTTP/1.1 chunked trailers (useful when `rspauth` computes an integrity digest over the streamed response payload), provided the client indicated support or the scheme permits trailer delivery.

## 3. Security Considerations and Spec-Gen Invariants (C474)

- **Parameter Name Case-Insensitivity**: Per HTTP auth-param rules, parameter names (e.g., `nextnonce`, `rspauth`, `qop`, `cnonce`, `nc`) are case-insensitive, while quoted-string values are scheme-defined and typically case-sensitive.
- **HTTP Parser & Auth Test Targets**:
  1. Verify parser accepts valid `auth-param` lists with both `token` and `quoted-string` values (including escaped quotes inside `quoted-string`) and rejects malformed unquoted values containing separators.
  2. Verify `Authentication-Info` is bound strictly to the authentication scheme sent in the request's `Authorization` header (and ignored/rejected if no matching auth scheme was used).
  3. Verify `Proxy-Authentication-Info` is stripped/consumed at the authenticating proxy hop and never leaked downstream to an origin server or upstream across unrelated hops.
  4. Verify duplicate `Authentication-Info` header lines combine cleanly via comma-separated list rules (`#auth-param`) without corrupting quoted strings containing commas.
- **Primary Source**: J. Reschke, *HTTP Authentication-Info and Proxy-Authentication-Info Response Header Fields*, RFC 7615 -- https://www.rfc-editor.org/rfc/rfc7615
