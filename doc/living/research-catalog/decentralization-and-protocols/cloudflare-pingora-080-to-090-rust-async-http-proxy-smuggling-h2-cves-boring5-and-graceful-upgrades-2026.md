# Cloudflare Pingora (`0.8.0`–`0.9.0`, 2025–2026): Rust Async HTTP Proxy, Smuggling & HTTP/2 Bomb CVEs, `boring-rs 5.x`, and Graceful Upgrades

- **Revision**: `r2` (deep dive)
- **Lane**: Lane 2 — Decentralization & Protocols (`lane2-b044`)
- **Date**: 2026-12-23
- **Tracking**: `Refs #20785`
- **Primary Sources**:
  - [cloudflare/pingora GitHub Releases (`0.8.0`, `0.8.1`, `0.9.0`)](https://github.com/cloudflare/pingora/releases)
  - [Zentinel Engineering — Pingora CVE Response & Downstream Fork Analysis (2026)](https://zentinelproxy.io/blog/pingora-cve-response/)
  - [OpenCVE Insights — HTTP/2 Bomb (`CVE-2026-49975`)](https://app.opencve.io/insights/http2-bomb)

## Executive Summary

Cloudflare's **Pingora** is the memory-safe Rust async HTTP/TCP proxy framework powering Cloudflare's edge in place of NGINX. Across its 2026 release arc—**`0.8.0` (Mar 2, 2026)**, **`0.8.1` (Jun 4, 2026)**, and **`0.9.0` (Nov 2, 2026)**—Pingora hardened its HTTP/1.x and HTTP/2 parsers against high-severity request-smuggling and memory-exhaustion CVEs, aligned its TLS layer with **`boring-rs 5.x`** (matching `cloudflare/quiche 0.30.2`), tightened header invariants by removing `DerefMut`, modularized Prometheus telemetry, and added explicit graceful-upgrade signaling between old and new proxy processes.

## 2026 Release Progression (`0.8.0` -> `0.9.0`)

| Release     | Date        | Key Capabilities & Breaking Changes                                                                                                                                                                                                                                                                                                                                                                                                                          |
| :---------- | :---------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`0.8.0`** | Mar 2, 2026 | mTLS client certificate verification (`HttpProxy::new_mtls`), `ConnectionFilter` trait for early TCP accept-path filtering, virtual L4 stream abstraction, `rustls` `verify_cert`/`verify_hostname` + `SSLKEYLOGFILE`, background subrequests, `ketama` consistent-hash persistence fix, cache-key construction fix, and HTTP request smuggling CVE patches                                                                                                  |
| **`0.8.1`** | Jun 4, 2026 | Security release imposing default HTTP/2 server limits (**64 KiB decoded headers**, **100 concurrent streams**) to mitigate HTTP/2 Bomb memory exhaustion, plus `rustls-webpki` advisory fixes                                                                                                                                                                                                                                                               |
| **`0.9.0`** | Nov 2, 2026 | MSRV bumped to **Rust `1.85`** (`pingora-foundations` `1.88`); upgraded TLS stack to **`boring-rs 5.x`**; split Prometheus into optional `pingora-prometheus` crate; removed `DerefMut` on `RequestHeader`/`ResponseHeader`; strips hop-by-hop and `Connection`-nominated headers on upstream requests by default; added graceful-upgrade signaling between old/new processes, per-listener L4 buffer tuning, and Tokio blocking-pool & poll-time histograms |

## 2026 Security Hardening & CVE Record

Pingora's 2026 advisories underscore that memory safety eliminates buffer overflows, not protocol-state-machine bugs:

| CVE / Advisory                                | Affected Area                      | Root Cause                                                                                                         | Remediation                                                                                 |
| :-------------------------------------------- | :--------------------------------- | :----------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------ |
| **`CVE-2026-2833`** (Rajat Raghav)            | HTTP/1.0 framing                   | Accepted `Transfer-Encoding: chunked` on HTTP/1.0 requests, creating CL/TE desynchronization with upstream servers | Fixed in `0.8.0`: strict HTTP/1.0 framing rejection                                         |
| **`CVE-2026-2835`** (Rajat Raghav)            | HTTP Upgrade pipelining            | Pipelined second request following an `Upgrade` header could be forwarded as raw passthrough bytes                 | Fixed in `0.8.0`: strict upgrade boundary handling                                          |
| **`CVE-2026-49975` class** (HTTP/2 Bomb)      | HTTP/2 server header/stream limits | Unbounded default HTTP/2 decoded header size and concurrent stream limits allowed memory exhaustion                | Fixed in `0.8.1`: default caps of **64 KiB decoded headers** and **100 concurrent streams** |
| **`GHSA-7gpj-mj4q-x62x` / `CVE-2026-105297`** | HTTP/2 / proxy handling            | Disclosed by Cloudflare on Oct 20, 2026 (following earlier `h2` bump for MadeYouReset)                             | Patched across downstream `0.8.x` / `0.9.0` upgrade path                                    |

## Architectural Highlights in `0.9.0`

1. **Invariant-Preserving Header API**: Removing `DerefMut` from `RequestHeader` and `ResponseHeader` stops user proxy filters from mutating underlying `http::HeaderMap` structures in ways that bypass Pingora's internal framing or hop-by-hop tracking. Combined with **default stripping of hop-by-hop and `Connection`-nominated headers** on upstream requests, `0.9.0` closes a classic class of reverse-proxy smuggling bugs.
2. **Zero-Downtime Graceful Upgrades**: `0.9.0` adds explicit inter-process signaling between the retiring and incoming proxy workers, complementing Pingora's socket-passing upgrade workflow so homelab and edge fleets can rotate binaries and TLS configs without dropping active streams.
3. **Observability Without Mandatory Bloat**: Extracting Prometheus metrics into `pingora-prometheus` shrinks minimal proxy binaries, while new **Tokio blocking-pool** and **task poll-time histograms** expose event-loop stalls directly in production.
4. **TLS Convergence (`boring-rs 5.x`)**: Moving Pingora to `boring-rs 5.x` aligns its BoringSSL bindings with `cloudflare/quiche 0.30.2`, avoiding duplicate BoringSSL symbol/crate-graph conflicts when pairing Pingora (HTTP/1.1 + HTTP/2) with `quiche` (HTTP/3 / QUIC).

## Ecosystem & Downstream Fork Dynamics

Because Cloudflare primarily develops Pingora to match its internal edge cadence, downstream projects occasionally carry lightweight forks for upstream-pending features. Notably, **Zentinel** has published `zentinel-pingora-*` crates on crates.io since August 2026 carrying three small feature patches while tracking Cloudflare's security releases closely. Teams adopting Pingora should plan for either clean upstream pinning (`0.9.0+`) or disciplined security backporting if maintaining a fork.

## Relevance to `developing-today/code`

Pingora `0.9.0` is a high-signal candidate for **`fleet`** and **homelab** ingress/egress proxies where predictable memory bounds, `ConnectionFilter` early TCP rejection, mTLS (`HttpProxy::new_mtls`), and zero-downtime binary upgrades matter—especially when paired with `cloudflare/quiche 0.30.2` for unified `boring-rs 5.x` HTTP/1.1–HTTP/3 termination.

## Related Research

- Starter synthesis: [Cloudflare Pingora `0.9.0` + `quiche 0.30.2` Rust Edge Proxy for `fleet` & Homelab](./cloudflare-pingora-090-plus-quiche-0302-rust-edge-proxy-for-fleet-and-homelab-2026.md)
- Companion QUIC / HTTP/3 stack: [Cloudflare `quiche` (`0.26`–`0.30.2`): `boring 5.x`, Post-Quantum, Zero-Copy Datagrams & FFI Hardening](./cloudflare-quiche-026-to-0302-boring5-pq-zero-copy-datagrams-and-ffi-hardening-2026.md)
- Pure-Rust QUIC alternative: [`quinn-rs` QUIC Transport for Iroh & HTTP/3](./quinn-rs-quic-proto-transport-for-iroh-and-http3-2026.md)
