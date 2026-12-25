# RFC 6749: The OAuth 2.0 Authorization Framework

- **Track / Cells**: Track B (`B406`, `B407`, `B408`)
- **Batch**: `21513-b306`
- **Issue Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: https://www.rfc-editor.org/info/rfc6749/

## Specification Metadata

- **Published**: October 2012 (D. Hardt, Ed.), Standards Track
- **Obsoletes**: RFC 5849 (OAuth 1.0)
- **Notable Updates**: RFC 7636 (PKCE), RFC 8252 (OAuth 2.0 for Native Apps), RFC 8996 (TLS 1.0/1.1 deprecation), RFC 9700 (Best Current Practice for OAuth 2.0 Security)

## Four Protocol Roles

1. **Resource Owner**: The entity (typically an end user) capable of granting access to a protected resource.
2. **Resource Server**: The server hosting protected resources, capable of accepting and responding to protected resource requests authenticated with access tokens.
3. **Client**: An application making protected resource requests on behalf of the resource owner and with its authorization (classified as _confidential_ or _public_ depending on its ability to maintain client authentication integrity).
4. **Authorization Server**: The server issuing access tokens to the client after authenticating the resource owner and obtaining authorization.

## Core Authorization Grants (Section 4)

- **Authorization Code Grant (Section 4.1)**: Two-step flow where the authorization endpoint returns a short-lived `code` via browser redirect, and the client exchanges `code` at the back-channel token endpoint for an access token. Remains the primary recommended user-delegated flow when paired with PKCE (RFC 7636).
- **Implicit Grant (Section 4.2)**: Single-step browser flow returning an access token directly in the redirect URI fragment. **Deprecated** by RFC 9700 due to token leakage via browser history, referrer headers, and lack of sender/code binding.
- **Resource Owner Password Grant (Section 4.3)**: Direct exchange of end-user username and password at the token endpoint. **Deprecated** by RFC 9700 because it exposes primary user passwords to clients and breaks MFA/federated login.
- **Client Grant (Section 4.4)**: Machine-to-machine flow where a confidential client authenticates directly to the token endpoint to obtain an access token when acting on its own behalf rather than delegating a user session.

## Refresh Tokens and Wire Encoding

- **Refreshing Access Tokens (Section 6)**: Authorization servers may issue long-lived refresh tokens alongside short-lived access tokens so clients can obtain new access tokens at the token endpoint (`grant_type=refresh_token`) without re-prompting the resource owner.
- **Token Endpoint Encoding (Appendix B)**: Requests to the token endpoint use HTTP `POST` with `Content-Type: application/x-www-form-urlencoded` and UTF-8 percent-encoding rules; responses return JSON (`application/json;charset=UTF-8`) with `Cache-Control: no-store` and `Pragma: no-cache`.

## Modern Hardening Checklist (Post-RFC 6749)

- Require exact redirect URI matching on the authorization server (no open wildcard matching).
- Enforce PKCE (`S256`) on all Authorization Code flows, including confidential clients (per RFC 9700).
- Disable Implicit (Section 4.2) and Resource Owner Password (Section 4.3) grants in new deployments.
- Use `state` or `iss` (RFC 9207) protections against CSRF and authorization server mix-up attacks.

3. **Client**: An application making protected resource requests on behalf of the resource owner and with its authorization (classified as _confidential_ or _public_ depending on its ability to maintain client authentication integrity).
