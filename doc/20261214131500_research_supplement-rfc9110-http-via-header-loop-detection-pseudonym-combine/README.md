# Research Supplement: RFC 9110 Section 7.6.3 HTTP `Via` Header -- Loop Detection & Pseudonyms

- **Batch**: `21513-b159` (`code-producer-seat`)
- **Track / Cells**: Track E (`E208`-`E210`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [RFC 9110: HTTP Semantics, Section 7.6.3 (`Via`)](https://datatracker.ietf.org/doc/html/rfc9110) ([RFC Editor info page](https://www.rfc-editor.org/info/rfc9110/)), covering how proxies and gateways record themselves in forwarded requests and responses, pseudonymization of internal hostnames, loop detection, and the distinction between `Via` and `Forwarded` (RFC 7239).

## 2. Syntax: `received-protocol` and `received-by` (`E208`)

Every HTTP proxy or gateway MUST append its own entry to the `Via` header field when forwarding a request or response:

- **Member structure**: `received-protocol RWS received-by [ RWS comment ]`, where `received-protocol` records the protocol version received on the inbound hop (omitting `HTTP/` when the protocol is HTTP, e.g., `1.1`) and `received-by` is either `uri-host [ ":" port ]` or a `pseudonym` (`token`).
- **Ordered hop chain**: Entries accumulate in forwarding order, allowing downstream recipients and origin servers to reconstruct the sequence of intermediaries and protocol transitions (for example, HTTP/2 to HTTP/1.1) along the message path.

## 3. Loop Detection and Internal Topology Privacy (`E209`)

- **Forwarding-loop prevention**: A proxy detects routing loops by checking whether its own `received-by` identifier (or pseudonym) already appears in an incoming request's `Via` header and rejecting looped requests rather than forwarding indefinitely.
- **Pseudonymizing internal infrastructure**: Proxies behind a firewall or CDN edge SHOULD replace internal DNS hostnames and ports with a non-sensitive `pseudonym` token so internal network topology is not leaked externally while still preserving loop detection.
- **Distinct from client IP forwarding**: `Via` identifies _intermediaries_ and protocol hops, never the originating client's IP address (which is the separate domain of `Forwarded` in RFC 7239).

## 4. Combining Entries and Blind Tunneling (`E210`)

- **Safe entry combining**: An intermediary MAY combine multiple adjacent `Via` entries that represent the same organizational boundary or identical `received-protocol` values when hiding internal multi-hop fan-out, without breaking outer loop detection.
- **Blind `CONNECT` tunnels**: When a proxy establishes a `CONNECT` tunnel (Section 9.3.6), it switches to blind byte-stream forwarding for the tunneled TLS traffic and does not inspect or append `Via` headers inside the encrypted stream.

## 5. Actionable Engineering & Lint Takeaways

1. **Always configure a stable per-proxy `Via` pseudonym on edge/reverse proxies**: Prevent internal hostname disclosure while keeping loop detection deterministic.
2. **Enforce `Via`-based loop rejection before upstream dispatch**: Reject self-referencing `Via` hops early to prevent amplification storms on misconfigured DNS or ingress rules.
3. **Do not parse `Via` for client IP attribution**: Use `Forwarded` (RFC 7239) or trusted-hop `X-Forwarded-For` parsing instead.

## 6. References

- [RFC 9110: HTTP Semantics (Section 7.6.3 `Via`)](https://datatracker.ietf.org/doc/html/rfc9110)
- [RFC 9110 Info Page (RFC Editor)](https://www.rfc-editor.org/info/rfc9110/)
