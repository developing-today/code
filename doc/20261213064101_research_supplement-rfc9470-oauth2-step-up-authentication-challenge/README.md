# Research Supplement: OAuth 2.0 Step-Up Authentication Challenge Protocol (`RFC 9470`)

- **Batch**: `21513-b98` (`offset-producer-seat`)
- **Track / Cells**: Track E (`E127`-`E129`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [RFC 9470: OAuth 2.0 Step Up Authentication Challenge Protocol](https://www.rfc-editor.org/info/rfc9470/) (September 2023) alongside deployment guidance in [OpenID iGov OAuth 2.0 Profile](https://openid.net/specs/openid-igov-oauth2-1_0-05.html) and [PingAuthorize Step-Up Authentication Docs](https://docs.pingidentity.com/pingauthorize/11.1/pingauthorize_policy_administration_guide/paz_step_up_auth.html). RFC 9470 extends RFC 6750 Bearer token error challenges so a resource server can dynamically request stronger or fresher user authentication when an otherwise valid access token is insufficient for a sensitive operation.

## 2. Primary Specification & Grounded Mechanics

### 2.1 The `insufficient_user_authentication` Challenge

When a resource server receives an access token whose underlying authentication event does not meet the endpoint's assurance level or freshness policy, it responds with HTTP **`401 Unauthorized`** and a `WWW-Authenticate` Bearer challenge carrying the RFC 9470 error code:

- **`error="insufficient_user_authentication"`**: Signals to the client that the user must re-authenticate (distinct from `invalid_token` or `insufficient_scope`, and distinct from `403 Forbidden` when policy outright denies the principal).
- **`acr_values`**: Space-delimited list of acceptable Authentication Context Class Reference values indicating the required authentication strength (e.g., hardware-backed MFA / AAL2+).
- **`max_age`**: Maximum allowable elapsed time (in seconds) since the user last actively authenticated (`auth_time`).
- **`error_description`** (optional): Human-readable explanation for diagnostics.

### 2.2 Client-to-AS Step-Up Round Trip

1. The client parses `error="insufficient_user_authentication"`, `acr_values`, and `max_age` from the resource server's `WWW-Authenticate` header.
2. The client initiates a new authorization request to the authorization server carrying the requested `acr_values` and/or `max_age` parameters (as defined in OpenID Connect Core).
3. The authorization server prompts the user for the stronger factor or fresh authentication, issues a new access token reflecting the updated authentication context (`acr` / `auth_time`), and the client retries the protected resource request.

### 2.3 Deployment Policy Alignment (Section 8)

RFC 9470 Section 8 emphasizes that the protocol standardizes the _signaling_ channel between resource server and client, but smooth user experience depends on **coordinated policies** between each resource server and authorization server pair (ensuring requested `acr_values` are actually supported and mintable by the AS).

## 3. Architecture & Security Guardrails

| Hazard                                                   | Root Cause                                                                                                               | Guardrail                                                                                                  |
| -------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------- |
| Infinite step-up redirect loop                           | Resource server demands an `acr_values` level the authorization server cannot satisfy or does not embed in the new token | Synchronize supported `acr_values` vocabularies between RS and AS, and bound client step-up retry attempts |
| Confusing authorization refusal with step-up             | Returning `401 insufficient_user_authentication` to a user who lacks permission even after MFA                           | Evaluate access-control policy (`@allow`/`@deny` -> `403`) before emitting `401` step-up challenges        |
| Stale session satisfies `acr_values` without fresh login | Sending only `acr_values` when the user already reached that level hours earlier                                         | Include `max_age` alongside `acr_values` whenever high-risk mutations require recent active authentication |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 9470: OAuth 2.0 Step Up Authentication Challenge Protocol -- RFC Editor](https://www.rfc-editor.org/info/rfc9470/)
- [International Government Assurance Profile (iGov) for OAuth 2.0 -- OpenID](https://openid.net/specs/openid-igov-oauth2-1_0-05.html)
- [Step-Up Authentication for APIs -- Ping Identity Docs](https://docs.pingidentity.com/pingauthorize/11.1/pingauthorize_policy_administration_guide/paz_step_up_auth.html)
  RFC 9470 Section 8 emphasizes that the protocol standardizes the _signaling_ channel between resource server and client, but smooth user experience depends on **coordinated policies** between each resource server and authorization server pair (ensuring requested `acr_values` are actually supported and mintable by the AS).
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Infinite step-up redirect loop | Resource server demands an `acr_values` level the authorization server cannot satisfy or does not embed in the new token | Synchronize supported `acr_values` vocabularies between RS and AS, and bound client step-up retry attempts |
  | Confusing authorization refusal with step-up | Returning `401 insufficient_user_authentication` to a user who lacks permission even after MFA | Evaluate access-control policy (`@allow`/`@deny` -> `403`) before emitting `401` step-up challenges |
  | Stale session satisfies `acr_values` without fresh login | Sending only `acr_values` when the user already reached that level hours earlier | Include `max_age` alongside `acr_values` whenever high-risk mutations require recent active authentication |
