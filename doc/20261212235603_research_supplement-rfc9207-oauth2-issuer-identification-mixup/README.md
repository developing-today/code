# Track E Supplement (E109-E111): RFC 9207 OAuth 2.0 Authorization Server Issuer Identification (Mix-Up Defense)

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track E (Identity, OAuth 2.0, OIDC, AuthZ & Security Specs) -- `E109`, `E110`, `E111`
- **Created**: 2026-12-12T23:56:00Z

## 1. Scope & Motivation

When an OAuth 2.0 client integrates with **multiple** authorization servers
(AS) -- at least one of which is attacker-controlled or compromised -- and
reuses a single redirect URI across servers, it is vulnerable to **mix-up
attacks**: the malicious AS redirects the user to an honest AS, receives the
resulting authorization code via the client's confusion about which AS answered,
and redeems the victim's code. RFC 9207 (March 2022) closes this gap by adding
an explicit `iss` parameter to the authorization response.

## 2. The `iss` Authorization Response Parameter (`E109`)

- **Server Requirement**: An AS supporting RFC 9207 includes the `iss` parameter
  in the authorization response (both success and error responses), set to the
  AS's exact RFC 8414 issuer identifier URL.
- **Discovery Metadata Contract**: The AS MUST advertise support in its OAuth
  2.0 Authorization Server Metadata document via:

```json
{
  "issuer": "https://as.example.com",
  "authorization_response_iss_parameter_supported": true
}
```

- **Default Value**: If `authorization_response_iss_parameter_supported` is
  omitted, its default is `false`. Returning `iss` in authorization responses
  while omitting or setting this metadata flag to `false` violates RFC 9207
  Section 3.

## 3. Client Validation Rules (`E110`)

| Step                                 | Client Action                                                                                                                           | On Failure                                       |
| ------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------ |
| **1. Bind Expected Issuer**          | Record the selected AS's expected `issuer` in the client's session/state before redirecting the user agent                              | N/A                                              |
| **2. Require `iss` When Advertised** | If the selected AS advertises `authorization_response_iss_parameter_supported: true`, require `iss` to be present in the callback       | Abort flow; do not send `code` to token endpoint |
| **3. Exact String Comparison**       | Decode `iss` from `application/x-www-form-urlencoded` and compare byte-for-byte with the expected `issuer` (no fuzzy URL normalization) | Reject response immediately                      |

- **No Leakage Before Validation**: Clients MUST validate `iss` **before**
  sending the authorization `code` to any token endpoint; otherwise, a mix-up
  attack still leaks the honest AS's code to the attacker's token endpoint.

## 4. Interaction with OIDC, PKCE & Per-Issuer Redirect URIs (`E111`)

- **Why PKCE Alone Is Insufficient**: PKCE binds the `code` to the client's
  `code_verifier`, but in a mix-up attack the confused client itself sends BOTH
  the honest AS's `code` and its own `code_verifier` to the attacker's token
  endpoint if it misidentifies the issuer.
- **OpenID Connect Synergy**: OIDC flows that return an `id_token` from the
  authorization endpoint (or check `id_token.iss` before token exchange) offer
  overlapping protection, but plain OAuth 2.0 (and OIDC Authorization Code flow
  before token exchange) needs RFC 9207 `iss` (or distinct per-AS redirect URIs)
  to prevent pre-exchange code leakage.

## 5. Primary References

- IETF RFC 9207 -- OAuth 2.0 Authorization Server Issuer Identification (March 2022):
  https://www.rfc-editor.org/info/rfc9207/
- IETF Datatracker (`draft-ietf-oauth-iss-auth-resp-05`):
  https://datatracker.ietf.org/doc/draft-ietf-oauth-iss-auth-resp/05/
