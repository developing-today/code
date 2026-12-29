# Research Supplement: RFC 7871 -- EDNS0 Client Subnet (`ECS`), Scope Prefix & Caching

- **Batch**: `21513-b122` (`offset-producer-seat`)
- **Track / Cells**: Track B (`B160`-`B162`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes EDNS0 Client Subnet (`ECS`) prefix truncation, authoritative `SCOPE PREFIX-LENGTH` caching semantics, and DNS privacy opt-out controls from [RFC 7871: Client Subnet in DNS Queries](https://www.rfc-editor.org/info/rfc7871/) and [RFC 8932: Recommendations for DNS Privacy Service Operators](https://www.rfc-editor.org/info/rfc8932/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 `SOURCE PREFIX-LENGTH` Truncation & `SCOPE PREFIX-LENGTH`

- **Purpose**: When clients use remote public recursive resolvers, CDN authoritative nameservers lose visibility into the client's network locality. RFC 7871 defines an EDNS0 option allowing a recursive resolver to include a **truncated** prefix of the client's IP address (`FAMILY`, `SOURCE PREFIX-LENGTH`, `SCOPE PREFIX-LENGTH`, `ADDRESS`).
- **Query Formatting (Section 7.1.1)**: In outgoing queries, the recursive resolver sets `SCOPE PREFIX-LENGTH = 0`, truncates `ADDRESS` to `SOURCE PREFIX-LENGTH` bits (shorter than the full client IP for privacy, typically `/24` for IPv4 or `/56` for IPv6, zero-padding only the final octet), and MUST clamp `SOURCE PREFIX-LENGTH` to the shorter of any incoming query's `SOURCE PREFIX-LENGTH` and the resolver's maximum cacheable prefix length.
- **Authoritative Response Scope**: The authoritative nameserver echoes `SOURCE PREFIX-LENGTH` and sets `SCOPE PREFIX-LENGTH` to indicate how broadly the answer may be cached by the recursive resolver (a `SCOPE PREFIX-LENGTH` of `0` means the answer is valid for all clients regardless of subnet).

### 2.2 Privacy Opt-Out (`SOURCE PREFIX-LENGTH = 0`) & Cache Fragmentation

- **Explicit Privacy Opt-Out**: Per RFC 7871 Section 7.1.2 and RFC 8932, a stub or forwarding resolver MAY send an ECS option with `SOURCE PREFIX-LENGTH = 0` to signal that the recursive resolver MUST NOT reveal client subnet information to authoritative servers.
- **Cache Explosion Risk**: Because ECS keys recursive resolver caches by `(QNAME, QTYPE, subnet)`, naive ECS forwarding fragments resolver cache hit ratios, multiplies upstream authoritative query volume, and opens cache-exhaustion vectors if resolvers do not cap prefix lengths and restrict ECS to whitelisted/ECS-capable authoritative zones.

## 3. Architecture & Operational Guardrails

| Hazard                                                             | Root Cause                                                                                                    | Guardrail                                                                                                                |
| ------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------ |
| Client IP privacy leakage to third-party authoritative DNS servers | Forwarding full `/32` or `/128` client addresses or ignoring `SOURCE PREFIX-LENGTH = 0`                       | Truncate ECS prefixes (e.g., `/24` IPv4, `/56` IPv6) and strictly honor `SOURCE PREFIX-LENGTH = 0` per RFC 8932          |
| Recursive resolver cache fragmentation & upstream amplification    | Enabling ECS globally for all authoritative zones without prefix caps                                         | Limit ECS forwarding to zones that return non-zero `SCOPE PREFIX-LENGTH` and enforce maximum cacheable prefix lengths    |
| Misrouted CDN traffic on stale ECS refresh                         | Refreshing a cached entry using a previous shorter `SCOPE PREFIX-LENGTH` instead of the resolver's max prefix | Always send the resolver's longest cacheable `SOURCE PREFIX-LENGTH` on unrestricted refreshes per RFC 7871 Section 7.1.1 |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 7871: Client Subnet in DNS Queries -- RFC Editor](https://www.rfc-editor.org/info/rfc7871/)
- [RFC 8932: Recommendations for DNS Privacy Service Operators -- RFC Editor](https://www.rfc-editor.org/info/rfc8932/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Client IP privacy leakage to third-party authoritative DNS servers | Forwarding full `/32` or `/128` client addresses or ignoring `SOURCE PREFIX-LENGTH = 0` | Truncate ECS prefixes (e.g., `/24` IPv4, `/56` IPv6) and strictly honor `SOURCE PREFIX-LENGTH = 0` per RFC 8932 |
  | Recursive resolver cache fragmentation & upstream amplification | Enabling ECS globally for all authoritative zones without prefix caps | Limit ECS forwarding to zones that return non-zero `SCOPE PREFIX-LENGTH` and enforce maximum cacheable prefix lengths |
  | Misrouted CDN traffic on stale ECS refresh | Refreshing a cached entry using a previous shorter `SCOPE PREFIX-LENGTH` instead of the resolver's max prefix | Always send the resolver's longest cacheable `SOURCE PREFIX-LENGTH` on unrestricted refreshes per RFC 7871 Section 7.1.1 |
