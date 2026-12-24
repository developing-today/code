# Research Supplement: Building Protocols with HTTP (`RFC 9205` / `BCP 56`)

- **Batch**: `21513-b106` (`offset-producer-seat`)
- **Track / Cells**: Track C (`C139`-`C141`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the IETF Best Current Practice for designing application protocols and APIs atop HTTP from [RFC 9205: Building Protocols with HTTP (BCP 56)](https://www.rfc-editor.org/info/rfc9205/) (June 2022, obsoleting RFC 3205).

## 2. Primary Specification & Grounded Mechanics

### 2.1 URL Ownership & Avoiding New URI Schemes (Section 4.4)

- **Authority Control (`BCP 190`)**: The path structure of an HTTP URL belongs to the server's authority (operator), giving deployments flexibility over routing and reverse proxies. Specifications for HTTP-based application protocols SHOULD NOT hardcode fixed application URL paths (except via properly registered `/.well-known/` URIs when bootstrap discovery is required).
- **Do Not Mint Custom URI Schemes**: Reusing `https` (and `http`) preserves compatibility with existing HTTP libraries, intermediaries, and browser secure-context guarantees, whereas custom URI schemes are typically treated as insecure or unsupported by generic tooling.

### 2.2 Generic Semantics for Intermediaries & Status Codes (Section 4.6)

- **Registered Status Codes Only**: Applications MUST only use registered HTTP status codes; HTTP status codes communicate semantics not just to the application client, but also to **generic HTTP components** (caches, CDNs, proxies, retry middleware).
- **No Application-Specific Reinterpretation**: Do not overload standard status codes with contradictory transport semantics (e.g., returning `200 OK` for server failures that should trigger retry/circuit-breaking, or inventing unregistered numeric codes).

### 2.3 Designing for Interposed Caches (Section 4.9)

Even when an HTTP-based application protocol is not explicitly designed to exploit HTTP caching, it MUST account for **interposed caches** (in the client, corporate proxy, CDN, or reverse proxy) by setting explicit freshness, `Cache-Control`, and `Vary` directives so intermediaries preserve correct application behavior.

## 3. Architecture & Operational Guardrails

| Hazard                                                  | Root Cause                                                                                               | Guardrail                                                                                                                                   |
| ------------------------------------------------------- | -------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------- |
| Deployment conflicts with reverse-proxy path routing    | Protocol spec hardcodes fixed root paths (e.g., `/api/v1/widget`) instead of server-configured base URLs | Discover endpoints via configuration, link relations, or registered `/.well-known/` bootstrap documents per BCP 190 / RFC 9205              |
| Intermediary caches serve stale or cross-user responses | Protocol ignores HTTP caching rules assuming no cache sits on the path                                   | Emit explicit `Cache-Control` (e.g., `no-store` / `private`) and accurate `Vary` headers on every protocol response                         |
| Proxies misclassify errors or drop retries              | Returning `200 OK` with an embedded error envelope or inventing unregistered status codes                | Use registered RFC 9110 status codes aligned with generic HTTP semantics and carry rich error details in structured bodies (e.g., RFC 9457) |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 9205: Building Protocols with HTTP (BCP 56) -- RFC Editor](https://www.rfc-editor.org/info/rfc9205/)
