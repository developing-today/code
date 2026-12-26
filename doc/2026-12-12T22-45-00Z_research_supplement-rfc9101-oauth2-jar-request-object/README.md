# Track E Supplement (E106-E108): RFC 9101 OAuth 2.0 JWT-Secured Authorization Request (JAR)

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track E (Identity, Auth & Access Control) -- `E106`, `E107`, `E108`
- **Created**: 2026-12-12T22:45:00Z

## 1. Scope & Motivation

Plain OAuth 2.0 authorization requests pass parameters (`scope`, `redirect_uri`,
`state`, `code_challenge`) as unsigned URL query parameters through the user's
browser, leaving them vulnerable to parameter injection, silent downgrade, and
missing client authenticity. RFC 9101 (August 2021) defines **JWT-Secured
Authorization Request (JAR)**, encapsulating the entire authorization request
payload inside a signed (and optionally encrypted) JSON Web Token called a
**Request Object** (`application/oauth-authz-req+jwt`).

## 2. Delivery Modes & Request Object Structure (`E106`)

| Mode             | Query Parameter     | Characteristics                                                                                                                                            |
| ---------------- | ------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **By Value**     | `request=<JWT>`     | Client embeds the signed Request Object JWT directly in the authorization request; zero extra server fetch, but subject to browser/proxy URL length limits |
| **By Reference** | `request_uri=<URI>` | Client hosts (or pushes via PAR RFC 9126) the Request Object and passes a reference URI; keeps browser URLs short and supports large claim payloads        |

- **JWT Claims & Header**: The JOSE header carries `alg`, `kid` (recommended
  for key rotation), and media type `application/oauth-authz-req+jwt`. The
  payload contains the OAuth 2.0 authorization parameters (`client_id`,
  `response_type`, `redirect_uri`, `scope`, `state`, `code_challenge`, `exp`,
  `iss`, `aud`).
- **Mandatory Validation**: The authorization server validates the JWT
  signature against the client's registered JWKS (`jwks_uri` or static key,
  e.g., EC >= P-256 or RSA 2048-4096 bits), checks `exp`, verifies required
  OAuth claims, and ensures `redirect_uri` is registered for the client.

## 3. `request_uri` SSRF & Combining JAR with PAR (`E107`)

- **SSRF & DNS-Rebinding Defenses**: When an authorization server dereferences
  a client-hosted `request_uri`, RFC 9101 Section 10.4.1 requires strict HTTP
  safeguards: cap response size and fetch timeout, verify the response media
  type (`application/oauth-authz-req+jwt`), block private/loopback network
  destinations, and prevent DNS rebinding.
- **JAR + PAR (RFC 9126)**: Pushing a JAR Request Object to the authorization
  server's back-channel PAR endpoint eliminates external `request_uri` SSRF
  altogether while combining JAR's non-repudiable client signature with PAR's
  short-lived single-use server-issued `request_uri`.

## 4. Operational Trade-Offs (`E108`)

- **CPU & Key-Rotation Overhead**: Signing and verifying asymmetric JWTs on
  every authorization request adds CPU cost and requires automated client JWKS
  rotation hygiene (`kid` matching). Keep claims concise if passing `request`
  by value over browser redirects.

## 5. Primary References

- IETF RFC 9101 -- The OAuth 2.0 Authorization Framework: JWT-Secured Authorization Request (JAR, August 2021):
  https://www.rfc-editor.org/info/rfc9101/
  | Mode | Query Parameter | Characteristics |
  | --- | --- | --- |
  | **By Value** | `request=<JWT>` | Client embeds the signed Request Object JWT directly in the authorization request; zero extra server fetch, but subject to browser/proxy URL length limits |
  | **By Reference** | `request_uri=<URI>` | Client hosts (or pushes via PAR RFC 9126) the Request Object and passes a reference URI; keeps browser URLs short and supports large claim payloads |
