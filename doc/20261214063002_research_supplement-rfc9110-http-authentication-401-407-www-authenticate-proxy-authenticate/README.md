# Research Supplement: RFC 9110 Section 11 -- HTTP Authentication (`401`, `407`, `WWW-Authenticate` & `Proxy-Authenticate`)

- **Batch**: `21513-b145` (`code-producer-seat`)
- **Track / Cells**: Track E (`E190`-`E192`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the HTTP authentication challenge-response framework -- `401 Unauthorized` vs. `407 Proxy Authentication Required` vs. `403 Forbidden`, `WWW-Authenticate` / `Authorization`, `Proxy-Authenticate` / `Proxy-Authorization`, proxy forwarding guarantees, and multi-challenge parsing -- from [RFC 9110: HTTP Semantics](https://datatracker.ietf.org/doc/html/rfc9110) and its predecessor [RFC 7235: HTTP/1.1 Authentication](https://datatracker.ietf.org/doc/html/rfc7235).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Origin (`401`) vs. Proxy (`407`) vs. Authorization Refusal (`403`)

- **`401 Unauthorized` + `WWW-Authenticate`**: Indicates the request lacks valid origin authentication for the target resource. A server generating `401` **MUST** include a `WWW-Authenticate` header containing at least one challenge (`1#challenge`) applicable to the target resource. The client may retry with an `Authorization` header.
- **`407 Proxy Authentication Required` + `Proxy-Authenticate`**: Indicates the client must authenticate to an intermediary proxy. The proxy **MUST** send `Proxy-Authenticate` containing a challenge for that proxy, and the client retries with `Proxy-Authorization`. Unlike `WWW-Authenticate`, `Proxy-Authenticate` applies only to the next outbound client on the response chain.
- **`403 Forbidden`**: Used when the server refuses to authorize the request (including policy/token verification failures where re-prompting via `WWW-Authenticate` is inappropriate).

### 2.2 Proxy Integrity & Multi-Challenge Grammar

- **Non-Modification by Forwarding Proxies**: A proxy forwarding a response **MUST NOT** modify `WWW-Authenticate` fields, and a proxy forwarding a request **MUST NOT** modify `Authorization` fields.
- **Complex Challenge Parsing**: Both `WWW-Authenticate` and `Proxy-Authenticate` may appear multiple times in a message, and a single header value may contain multiple comma-separated challenges where each challenge itself contains comma-separated `auth-param` key-value pairs (e.g., `Newauth realm="apps", type=1, Basic realm="simple"`). Naive `split(",")` parsers break on quoted commas and multi-scheme lists.

## 3. Architecture & Operational Guardrails

| Hazard                                                                     | Root Cause                                                                                    | Guardrail                                                                                                                                    |
| -------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------- |
| Non-compliant `401` breaks standard HTTP clients and OAuth2/OIDC libraries | Returning `401 Unauthorized` without a `WWW-Authenticate` challenge header                    | Always emit at least one `WWW-Authenticate` challenge (e.g., `Bearer realm="..."`) on every `401`, or return `403` when no challenge applies |
| Client auth parser crashes on multi-scheme headers                         | Splitting `WWW-Authenticate` naively on `,` instead of parsing RFC 9110 `1#challenge` grammar | Use a standards-compliant challenge parser that handles multiple header lines, quoted strings, and comma-delimited `auth-param`s             |
| Infinite authentication retry loop                                         | Client blindly retries `401` when the server repeats the identical challenge                  | Stop automatic retries after a failed attempt with the same challenge and surface the diagnostic response body                               |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 9110: HTTP Semantics -- IETF Datatracker](https://datatracker.ietf.org/doc/html/rfc9110)
- [RFC 7235: HTTP/1.1 Authentication -- IETF Datatracker](https://datatracker.ietf.org/doc/html/rfc7235)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Non-compliant `401` breaks standard HTTP clients and OAuth2/OIDC libraries | Returning `401 Unauthorized` without a `WWW-Authenticate` challenge header | Always emit at least one `WWW-Authenticate` challenge (e.g., `Bearer realm="..."`) on every `401`, or return `403` when no challenge applies |
  | Client auth parser crashes on multi-scheme headers | Splitting `WWW-Authenticate` naively on `,` instead of parsing RFC 9110 `1#challenge` grammar | Use a standards-compliant challenge parser that handles multiple header lines, quoted strings, and comma-delimited `auth-param`s |
  | Infinite authentication retry loop | Client blindly retries `401` when the server repeats the identical challenge | Stop automatic retries after a failed attempt with the same challenge and surface the diagnostic response body |
