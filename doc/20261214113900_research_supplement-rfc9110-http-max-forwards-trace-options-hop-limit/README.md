# Research Supplement: RFC 9110 Section 7.6.2 HTTP `Max-Forwards` -- `TRACE`/`OPTIONS` Hop Limiting

- **Batch**: `21513-b156` (`offset-producer-seat`)
- **Track / Cells**: Track E (`E205`-`E207`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [RFC 9110: HTTP Semantics, Section 7.6.2 (`Max-Forwards`)](https://datatracker.ietf.org/doc/html/rfc9110) and operational proxy behavior documented in [HTTP Header Guide: `Max-Forwards`](https://http.dev/max-forwards), covering method scoping, hop-by-hop decrementing, `Max-Forwards: 0` loopback termination, and real-world proxy divergences.

## 2. Syntax and Strict Method Scoping (`E205`)

- **Header syntax**: `Max-Forwards: <non-negative-integer>` specifies the maximum number of remaining intermediaries that may forward the request before an intermediary responds directly as the final recipient.
- **Strictly `TRACE` and `OPTIONS`**: RFC 9110 defines `Max-Forwards` semantics **only** for `TRACE` and `OPTIONS`. Intermediaries SHOULD ignore `Max-Forwards` on all other methods (such as `GET` or `POST`), avoiding unintended request termination on normal traffic.

## 3. Hop-by-Hop Decrementing, Clamping & `0` Termination (`E206`)

- **Decrement before forwarding**: When a proxy or gateway receives a `TRACE` or `OPTIONS` request with `Max-Forwards > 0`, it decrements the integer value by `1` (or clamps it down to a locally configured maximum) before forwarding upstream.
- **Final-recipient response at `0`**: When an intermediary receives `Max-Forwards: 0`, it MUST NOT forward the request further; instead, it responds directly as the final recipient:
  - For `TRACE`, it returns `200 OK` with `Content-Type: message/http` echoing the received request message.
  - For `OPTIONS`, it returns the communication options supported by that intermediary itself.
- **Traceroute-style path discovery with `Via`**: Starting at `Max-Forwards: 0` and incrementing by `1` on successive probes maps each hop in a reverse-proxy/CDN chain alongside the `Via` header.

## 4. Implementation Divergences and Security Boundaries (`E207`)

- **Proxy divergence**: Apache httpd implements full decrementing and rejects unparseable values (and `Max-Forwards: 0` on non-`TRACE`/`OPTIONS` methods) with `400 Bad Request`; nginx neither decrements `Max-Forwards` nor supports `TRACE` (returning `405 Method Not Allowed`), breaking end-to-end `TRACE` hop discovery through nginx-fronted stacks.
- **Browser / Fetch restriction**: The Fetch standard forbids `TRACE` requests from browser scripts, mitigating historical cross-site tracing (XST) exposure.

## 5. Actionable Engineering & Lint Takeaways

1. **Scope `Max-Forwards` handling strictly to `TRACE` and `OPTIONS` in custom proxies**: Do not apply hop-limit termination to `GET`/`POST`/`PUT` unless explicitly enforcing a separate loop-detection policy.
2. **Validate integer syntax and clamp large values**: Reject malformed `Max-Forwards` values and clamp extreme counts to prevent proxy-chain abuse.
3. **Do not rely on `TRACE` + `Max-Forwards` across heterogeneous CDN/nginx edges**: Use `OPTIONS` probes or dedicated trace headers when traversing intermediaries that disable `TRACE`.

## 6. References

- [RFC 9110: HTTP Semantics (Section 7.6.2 Max-Forwards)](https://datatracker.ietf.org/doc/html/rfc9110)
- [HTTP Header Guide: Max-Forwards](https://http.dev/max-forwards)
