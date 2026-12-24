# RFC 8417: Security Event Token (SET) and `secevent+jwt` Typing

- **Batch**: `21513-b297` (`Track B`, cells `B394`-`B396`)
- **Primary Sources**:
  - [RFC 8417: Security Event Token (SET)](https://www.rfc-editor.org/info/rfc8417/) (July 2018, P. Hunt, M. Jones, W. Denniss, M. Ansari)
  - [RFC 8935: Push-Based Security Event Token (SET) Delivery Using HTTP](https://www.rfc-editor.org/info/rfc8935/) (November 2020)

## 1. SET Data Model & Required Claims (B394)

RFC 8417 profiles JWT (RFC 7519) for representing historical security and identity events (such as account suspension, token revocation prior to expiry, session logout, or email-identifier reassignment):

- **Structured `events` claim**: Maps one or more URI **Event Identifiers** to JSON-object **Event Payloads**.
- **Required identity & dedup claims**: `iss` (issuer of the SET -- which may differ from the issuer of the subject), `jti` (unique identifier within an event feed for duplicate detection), and `iat` (issuance time).
- **Avoid `exp` on SETs**: Because a SET asserts a historical fact that already occurred rather than granting future authorization, including `exp` is NOT RECOMMENDED.

## 2. Explicit Typing (`secevent+jwt`) & Confusion Prevention (B395)

- **Preventing JWT cross-protocol confusion**: Whenever a SET could be confused with access tokens, ID tokens, or other JWT types in the same application context, the JOSE header MUST include explicit typing using `"typ": "secevent+jwt"` (omitting the `"application/"` prefix per RFC 7515).
- **HTTP Push delivery (RFC 8935)**: Transmitters deliver SETs via HTTP `POST` over TLS with `Content-Type: application/secevent+jwt` and `Accept: application/json`, and recipients acknowledge valid SETs with HTTP `202 Accepted` and an empty body.

## 3. Sequencing Limits & Engineering Takeaways (B396)

- **No built-in ordering**: RFC 8417 deliberately defines no cross-SET sequencing mechanism; workflows where ordering matters (such as create-before-modify provisioning) must enforce ordering at the profiling or application layer.
- **Engineering takeaways for `developing-today/code`**:
  - Strictly enforce `typ: "secevent+jwt"` on SET verifiers and reject `secevent+jwt` tokens on OAuth/OIDC authorization endpoints to eliminate token-confusion vulnerabilities.
  - Deduplicate incoming SET feeds by `(iss, jti)` and design event handlers to be idempotent and resilient to out-of-order delivery.

Refs #21513
Refs #18437
Refs #20785
