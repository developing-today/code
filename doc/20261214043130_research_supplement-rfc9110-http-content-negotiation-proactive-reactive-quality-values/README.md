# Research Supplement: RFC 9110 Section 12 -- HTTP Content Negotiation (Proactive vs. Reactive)

- **Batch**: `21513-b141` (`code-producer-seat`)
- **Track / Cells**: Track E (`E184`-`E186`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes HTTP content negotiation semantics -- specifically proactive (server-driven) vs. reactive (agent-driven) negotiation, selected-representation coupling to conditional requests, and shared-cache `Vary` obligations -- from [RFC 9110: HTTP Semantics](https://datatracker.ietf.org/doc/html/rfc9110).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Selected Representation & Proactive Negotiation

- **Selected Representation Coupling**: When a target resource has multiple representations (varying by media type, language, or content coding), content negotiation (Section 12) chooses a **selected representation** whose data and metadata govern conditional-request evaluation (Section 13) and response construction for `200 OK`, `206 Partial Content`, and `304 Not Modified` responses to `GET`.
- **Proactive (Server-Driven) Negotiation**: The origin server selects a representation using client-supplied preference header fields (`Accept`, `Accept-Encoding`, `Accept-Language`) and quality weights (`q` values). Because proactive selection inspects request headers, every negotiating response must declare the relevant nominating request header names in `Vary` (for example, `Vary: Accept-Encoding`) so shared caches do not serve a compressed or alternate representation to an incompatible client.

### 2.2 Reactive (Agent-Driven) Negotiation Trade-Offs

- **When Reactive Negotiation Wins**: RFC 9110 notes that reactive negotiation is advantageous when responses vary across common dimensions (type, language, or encoding), when the origin server cannot reliably infer user-agent capabilities from the initial request alone, and when public caches are heavily relied upon to distribute server load and cut network transfer.
- **Latency Cost**: Reactive negotiation carries two explicit costs: transmitting a list of alternatives to the user agent (which degrades user-perceived latency if placed in the header section) and requiring a **second HTTP request** to fetch the chosen alternate representation.

## 3. Architecture & Operational Guardrails

| Hazard                                                                       | Root Cause                                                                                                            | Guardrail                                                                                                                                  |
| ---------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------ |
| Shared CDN serves `br`/`gzip` payload to client that only accepts `identity` | Negotiating on `Accept-Encoding` without emitting `Vary: Accept-Encoding` on the response                             | Always pair server-driven content negotiation with the exact `Vary` header listing every request header consulted during selection         |
| Cache fragmentation / low CDN hit ratio                                      | Listing high-cardinality headers (such as raw `Accept-Language` or `User-Agent`) in `Vary` without edge normalization | Normalize negotiation keys at the CDN edge or use distinct canonical URLs (reactive negotiation) for cache-heavy public assets             |
| Mismatched `ETag` / `304` across representations                             | Generating identical strong `ETag` values for uncompressed and `gzip`-encoded variants of the same resource           | Scope `ETag` values per selected representation (including content coding) so conditional requests evaluate against the negotiated variant |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 9110: HTTP Semantics -- IETF Datatracker](https://datatracker.ietf.org/doc/html/rfc9110)
