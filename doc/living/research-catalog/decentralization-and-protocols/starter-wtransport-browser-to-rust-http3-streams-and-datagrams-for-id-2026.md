# Starter: `wtransport` Browser-to-Rust HTTP/3 Streams and Datagrams for `id` (`2026`)

- **Tier**: `r1` (Starter / Runbook Seed)
- **Lane**: `decentralization-and-protocols` (Lane 2, Batch 048)
- **Date**: `2026-12-23`
- **Tracking**: `Refs #20785`
- **Deep Dive (`r2`)**: [`wtransport` (`0.6.1`–`0.7.2`) Deep Dive](./wtransport-06-to-072-2025-2026-rust-webtransport-over-http3-quinn-accept-with-headers-and-browser-to-rust-streams-2026.md)

## When to Use This Pattern

Use **`wtransport >= 0.7.2`** when browser clients need low-latency bidirectional QUIC streams and unreliable datagrams directly to a Rust (`quinn` + `rustls`) server or relay without WebRTC signaling overhead.

## Implementation Checklist

1. **Pin `wtransport = "0.7.2"`+**: Includes `accept_from_connection` (`0.7.0`), `accept_with_headers` (`0.7.1`), the `#297` `close_reason()` teardown panic fix (`0.7.1`), and the `#317` reachable assertion fix (`0.7.2`).
2. **Authenticate on session upgrade**: Validate bearer/capability tokens during `SessionRequest` and return protocol metadata via `accept_with_headers`.
3. **Pair with WebSocket fallback**: Keep a standard HTTP/2+WebSocket transport fallback for corporate networks that block UDP/443 or browsers behind legacy proxies.
4. **Local/LAN TLS**: Use short-lived (<=14-day) ECDSA self-signed certificates with `serverCertificateHashes` in the browser for local homelab/LAN testing, and ACME/Let's Encrypt certs in production.
