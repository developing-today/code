# Research Supplement: OAuth 2.0 Dynamic Client Registration (`RFC 7591` & `software_statement`)

- **Batch**: `21513-b102` (`offset-producer-seat`)
- **Track / Cells**: Track E (`E133`-`E135`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes OAuth 2.0 Dynamic Client Registration metadata rules, `software_statement` JWT attestation, and lifecycle limitations from [RFC 7591: OAuth 2.0 Dynamic Client Registration Protocol](https://www.rfc-editor.org/info/rfc7591/) (July 2015) and recent IETF work on bounded statement registration in [draft-mcguinness-oauth-cimd-sw-stmt-registration](https://datatracker.ietf.org/doc/draft-mcguinness-oauth-cimd-sw-stmt-registration/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Registration Request, Metadata & `201 Created` Response

RFC 7591 enables OAuth 2.0 clients to register programmatically with an authorization server's registration endpoint via HTTP `POST` (`application/json`):

- **Core Client Metadata**: Includes `redirect_uris` (required for redirect-based grant types), `token_endpoint_auth_method`, `grant_types`, `response_types`, `client_name`, `client_uri`, `scope`, and `software_id`. Metadata names are **case-sensitive**, and the IANA OAuth Dynamic Client Registration Metadata registry forbids registering names that collide case-insensitively with existing entries.
- **Response Semantics (Section 3.2)**: On success, the authorization server responds with **`HTTP 201 Created`** (`application/json`) containing the assigned `client_id` and all effective registered metadata values.

### 2.2 Signed `software_statement` JWT Attestation & Lifetime Bounds

- **`software_statement`**: A JWS-signed JWT issued by a trusted software publisher or federation authority attesting to client metadata (`software_id`, `client_name`, `client_uri`, `redirect_uris`, etc.). When verified by the authorization server, claims inside the `software_statement` take precedence over unsigned top-level registration fields.
- **Unbounded Registration Lifetime Caveat**: RFC 7591 leaves a dynamically registered client's validity unbounded by default (whereas newer proposals such as Client ID Metadata Document software statements bind registration expiry directly to the governing statement's expiration and require renewal). Open registration endpoints without initial access tokens or trusted `software_statement` issuers are vulnerable to client-database exhaustion and phishing-client spam.

## 3. Architecture & Operational Guardrails

| Hazard                                                                     | Root Cause                                                                 | Guardrail                                                                                                         |
| -------------------------------------------------------------------------- | -------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------- |
| Unauthenticated registration endpoint abused for DB exhaustion or phishing | Allowing open dynamic registration without trust anchors or rate limits    | Require either an Initial Access Token or a verified `software_statement` signed by an allowlisted issuer         |
| Attacker overrides `redirect_uris` in unsigned JSON body                   | Merging top-level request fields over verified `software_statement` claims | Enforce strict precedence: verified `software_statement` claims always override top-level registration parameters |
| Orphaned dynamic clients accumulate indefinitely                           | RFC 7591 does not enforce automatic client expiration                      | Enforce TTL/inactivity pruning or bind client registration expiry to the governing `software_statement` expiry    |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 7591: OAuth 2.0 Dynamic Client Registration Protocol -- RFC Editor](https://www.rfc-editor.org/info/rfc7591/)
- [Client ID Metadata Document Software Statement Registration -- IETF Datatracker](https://datatracker.ietf.org/doc/draft-mcguinness-oauth-cimd-sw-stmt-registration/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Unauthenticated registration endpoint abused for DB exhaustion or phishing | Allowing open dynamic registration without trust anchors or rate limits | Require either an Initial Access Token or a verified `software_statement` signed by an allowlisted issuer |
  | Attacker overrides `redirect_uris` in unsigned JSON body | Merging top-level request fields over verified `software_statement` claims | Enforce strict precedence: verified `software_statement` claims always override top-level registration parameters |
  | Orphaned dynamic clients accumulate indefinitely | RFC 7591 does not enforce automatic client expiration | Enforce TTL/inactivity pruning or bind client registration expiry to the governing `software_statement` expiry |
