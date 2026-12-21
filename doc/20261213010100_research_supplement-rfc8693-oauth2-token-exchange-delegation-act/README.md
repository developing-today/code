# Track E Supplement (E112-E114): RFC 8693 OAuth 2.0 Token Exchange -- Delegation (act), Impersonation & Audience Scoping

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track E (Identity, OAuth 2.0, OIDC, AuthZ & Security Specs) -- `E112`, `E113`, `E114`
- **Created**: 2026-12-13T01:01:00Z

## 1. Scope & Motivation

In multi-hop microservice architectures, forwarding a user's original bearer
access token directly to downstream services widens blast radius (over-broad
`aud`/`scope`) and obscures which intermediary invoked the downstream API.
**RFC 8693** (January 2020) standardizes an HTTP/JSON Security Token Service
(STS) grant (`grant_type=urn:ietf:params:oauth:grant-type:token-exchange`) for
exchanging an incoming token for a downscoped, audience-bound token supporting
either **impersonation** or **delegation**.

## 2. Core Request & Response Parameters (`E112`)

| Parameter                              | Required                                                            | Semantics                                                                                 |
| -------------------------------------- | ------------------------------------------------------------------- | ----------------------------------------------------------------------------------------- |
| `subject_token` / `subject_token_type` | Required                                                            | Identity of the party on behalf of whom the request is made (e.g., end user)              |
| `actor_token` / `actor_token_type`     | Optional (`actor_token_type` required iff `actor_token` is present) | Identity of the acting intermediary service                                               |
| `resource` / `audience`                | Optional                                                            | Target service URI(s) or logical audience names to bind the newly issued token            |
| `scope` / `requested_token_type`       | Optional                                                            | Narrowed permissions and requested token format URI; response returns `issued_token_type` |

- **Access Token vs JWT**: RFC 8693 explicitly emphasizes that an access token
  represents a delegated authorization decision, whereas JWT is merely a token
  format; `issued_token_type` clarifies which semantics apply.

## 3. Delegation (`act` Claim) vs Impersonation (`E113`)

- **Impersonation**: The STS issues a token whose `sub` is the original
  subject with no actor provenance, so the downstream service cannot
  distinguish whether the subject or an intermediary acted. Use sparingly when
  legacy backends cannot inspect delegation chains.
- **Delegation (`act` & `may_act` Claims)**: The STS embeds a nested `act`
  (Actor) claim inside the issued token identifying the acting service (and any
  prior intermediaries in multi-hop chains), preserving full auditability.
  Conversely, `may_act` (Section 4.4) inside an incoming token expresses which
  party is authorized to become an actor for that subject.

## 4. Security & Data-Minimization Guardrails (`E114`)

- **Least-Privilege Downscoping**: Every exchange hop should restrict `audience`
  / `resource`, narrow `scope`, and shorten token lifetime (`exp`) to prevent
  token replay across unrelated services.
- **Data Minimization**: RFC 8693 Privacy Considerations instruct deployments
  to include only the minimally necessary subject attributes (such as an
  opaque or pseudonymous subject identifier) in downstream exchanged tokens.

## 5. Primary References

- IETF RFC 8693 -- OAuth 2.0 Token Exchange (January 2020):
  https://www.rfc-editor.org/info/rfc8693/
- IETF RFC 8693 XML Source (`act` / `may_act` claims):
  https://www.rfc-editor.org/rfc/rfc8693.xml
