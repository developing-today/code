# Research Supplement: RFC 8586 Loop Detection in Content Delivery Networks (CDNs)

- **Batch**: `21513-b352` (`code-producer-seat`)
- **Track / Cells**: Track C (`C466`-`C468`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: S. Ludin, M. Nottingham, and N. Sullivan, _Loop Detection in Content Delivery Networks (CDNs)_, RFC 8586, April 2019 -- https://www.rfc-editor.org/rfc/rfc8586

## 1. Motivation and `CDN-Loop` Header Grammar (C466)

Multi-CDN deployments and customer-configured origin DNS records frequently suffer from accidental forwarding loops where CDN A forwards a request to CDN B (or back to CDN A's own edge) infinitely, exhausting edge capacity and causing cascading outages. Standard `Via` headers are unreliable for loop detection because many CDNs strip, alter, or omit `Via` or allow origin customers to spoof it.

RFC 8586 defines the dedicated **`CDN-Loop`** HTTP request header field:

- **ABNF Grammar (Section 2)**:
  - `CDN-Loop = 1#cdn-info` (comma-separated list; multiple `CDN-Loop` headers are combined per HTTP list rules).
  - `cdn-info = cdn-id *( OWS ";" OWS parameter )`
  - `cdn-id = ( uri-host [ ":" port ] ) / pseudonym` (case-insensitive comparison for `uri-host` / `pseudonym` tokens).
  - Optional semicolon-delimited parameters (e.g., `loops=2`, opaque tokens, or signed nonces) may carry CDN-specific metadata.

## 2. Forwarding, Loop Detection, and Multi-Hop Semantics (C467)

1. **Ingress Inspection**:
   - Before forwarding a request, a CDN checks all `CDN-Loop` values for its own `cdn-id` (and any internal parameters such as a signed per-CDN token or hop limit).
   - If the CDN's own identifier is already present (or exceeds a configured hop allowance for intentional nested routing), the CDN **breaks the loop immediately** by returning an HTTP `5xx` error (commonly `508 Loop Detected` or `502 Bad Gateway`) without forwarding further.
2. **Egress Appending**:
   - When forwarding a request toward an origin or upstream CDN, the CDN appends a new `cdn-info` entry containing its own `cdn-id` to `CDN-Loop` while **preserving all existing entries** from upstream CDNs.
3. **Hop-by-Hop vs. End-to-End**:
   - `CDN-Loop` MUST NOT be listed in the `Connection` header (so intermediate proxies do not strip it).
   - It is strictly a request header and has no defined meaning in HTTP responses.

## 3. Spoofing Mitigation and Spec-Gen Invariants (C468)

- **Client Spoofing Defense (Section 3)**: Because an external attacker could send a forged `CDN-Loop: mycdn` header to induce self-DoS (`508` errors) against a CDN, CDNs SHOULD either strip untrusted external `CDN-Loop` entries matching their own `cdn-id` only if not carrying a valid secret/HMAC parameter, or embed a rotating secret/MAC parameter in their `cdn-info` entry so only genuine self-forwarded requests trigger loop termination.
- **HTTP Proxy & Edge Test Targets**:
  1. Verify a CDN edge appends its `cdn-id` to an incoming `CDN-Loop` header while preserving prior upstream `cdn-info` entries intact.
  2. Verify an incoming request already containing the CDN's authenticated `cdn-id` terminates with an error (`508`/`502`) and triggers zero upstream requests.
  3. Verify `cdn-id` comparison handles case-insensitive `uri-host` values and multiple `CDN-Loop` header lines equivalently to a single comma-joined header.
  4. Verify `CDN-Loop` is never added to the `Connection` header and never stripped when forwarding to another CDN.
- **Primary Source**: S. Ludin, M. Nottingham, and N. Sullivan, _Loop Detection in Content Delivery Networks (CDNs)_, RFC 8586, April 2019 -- https://www.rfc-editor.org/rfc/rfc8586
