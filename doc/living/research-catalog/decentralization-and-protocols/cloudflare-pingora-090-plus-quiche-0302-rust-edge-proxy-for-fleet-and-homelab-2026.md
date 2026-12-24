# Cloudflare Pingora `0.9.0` + `quiche 0.30.2` Rust Edge Proxy for `fleet` & Homelab

- **Revision**: `r1` (starter synthesis)
- **Lane**: Lane 2 — Decentralization & Protocols (`lane2-b044`)
- **Date**: 2026-12-23
- **Tracking**: `Refs #20785`

## Core Question

With **Pingora `0.9.0`** (Nov 2, 2026) upgrading to **`boring-rs 5.x`**, adding `HttpProxy::new_mtls`, `ConnectionFilter`, default hop-by-hop header stripping, and graceful-upgrade signaling, how cleanly can Pingora pair with **`cloudflare/quiche 0.30.2`** (or pure-Rust `quinn-rs`) as a memory-safe reverse proxy for `fleet` and homelab edge nodes?

## Key Integration Hypotheses

1. **Single BoringSSL Graph**: Both Pingora `0.9.0` and `quiche 0.30.2` converge on `boring-rs 5.x`, eliminating C-symbol collisions when building a unified HTTP/1.1 + HTTP/2 + HTTP/3 ingress binary—though operators who prefer zero C/C++ FFI must evaluate Pingora's `rustls` backend alongside `quinn-rs`.
2. **Defense-in-Depth Defaults**: Pingora `0.8.1` + `0.9.0` enforce safe defaults out of the box—**64 KiB** HTTP/2 decoded header cap, **100** concurrent streams, strict HTTP/1.0 framing (`CVE-2026-2833`), upgrade-pipeline isolation (`CVE-2026-2835`), and automatic hop-by-hop header stripping.
3. **Homelab & Fleet Operations**: `ConnectionFilter` enables cheap L4 allowlist/geo/rate rejection before TLS handshakes, while `0.9.0`'s graceful-upgrade signaling + optional `pingora-prometheus` crate support zero-downtime NixOS/Talos rollouts with Tokio poll-time observability.

## Next Research Steps (`r1` -> `r2`)

1. Verify Cargo feature-unification behavior when compiling `pingora 0.9.0` (`boringssl` vs `rustls`) alongside `quiche 0.30.2` on Rust `1.88+` (respecting `pingora-foundations`'s `1.88` MSRV).
2. Evaluate Zentinel's `zentinel-pingora-*` patch set to see whether any missing upstream hooks (e.g., custom filter lifecycle) are needed for `fleet` workloads.
3. Prototype a minimal `HttpProxy::new_mtls` + `ConnectionFilter` homelab ingress config and measure memory footprint under simulated HTTP/2 stream floods.

## Related Research

- Primary deep dive: [Cloudflare Pingora (`0.8.0`–`0.9.0`, 2025–2026)](./cloudflare-pingora-080-to-090-rust-async-http-proxy-smuggling-h2-cves-boring5-and-graceful-upgrades-2026.md)
- Companion HTTP/3 engine: [Cloudflare `quiche` (`0.26`–`0.30.2`)](./cloudflare-quiche-026-to-0302-boring5-pq-zero-copy-datagrams-and-ffi-hardening-2026.md)
- Pure-Rust QUIC alternative: [`quinn-rs` QUIC Transport for Iroh & HTTP/3](./quinn-rs-quic-proto-transport-for-iroh-and-http3-2026.md)
