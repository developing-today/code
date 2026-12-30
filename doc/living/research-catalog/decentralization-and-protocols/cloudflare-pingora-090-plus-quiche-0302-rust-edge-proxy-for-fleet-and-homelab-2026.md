# Cloudflare Pingora `0.9.0` + `quiche 0.30.2` Rust Edge Proxy for `fleet` & Homelab

- **Revision**: `r2` (promoted deep research; expanded from `r1` starter synthesis)
- **Lane**: Lane 2 — Decentralization & Protocols (`lane2-b044`)
- **Last Researched**: `2026-12-25`
- **Next Refresh**: `2027-03-25`
- **Tracking**: `Refs #20785`
- **Primary Deep Dives & Related Research**:
  - [Cloudflare Pingora (`0.8.0`–`0.9.0`, 2025–2026): Smuggling & HTTP/2 Bomb CVEs, `boring-rs 5.x`, and Graceful Upgrades](./cloudflare-pingora-080-to-090-rust-async-http-proxy-smuggling-h2-cves-boring5-and-graceful-upgrades-2026.md)
  - [Cloudflare `quiche` (`0.26`–`0.30.2`): Boring 5 PQ, Zero-Copy Datagrams & FFI Hardening](./cloudflare-quiche-026-to-0302-boring5-pq-zero-copy-datagrams-and-ffi-hardening-2026.md)
  - [Quinn (`quinn 0.11.12` & `quinn-proto 0.11.19`) QUIC Transport for Iroh & HTTP/3](./quinn-rs-quic-proto-transport-for-iroh-and-http3-2026.md)

## 1. Executive Summary

Combining **Cloudflare Pingora `0.9.0`** (Nov 2, 2026) with **`cloudflare/quiche 0.30.2`** (Dec 2026) is now materially cleaner than in early 2026 because both crates have converged on **`boring-rs 5.x`** and a compatible **Rust `1.88+` MSRV** (`quiche 0.29.0+` requires `1.88`; `pingora 0.9.0` requires `1.85` with `pingora-foundations` at `1.88`) ([cloudflare/pingora Releases](https://github.com/cloudflare/pingora/releases), [cloudflare/quiche Releases](https://github.com/cloudflare/quiche/releases)).

For `fleet` and homelab edge nodes, the architectural choice splits cleanly along a **C/C++ FFI vs. pure-Rust portability** axis:

- **Linux x86_64/arm64 edge ingress (`fleet` / homelab)**: Pingora `0.9.0` (`boringssl`) + `quiche 0.30.2` gives a single unified BoringSSL graph, post-quantum TLS defaults, early L4 filtering (`ConnectionFilter`), mTLS (`HttpProxy::new_mtls`), zero-downtime graceful-upgrade signaling, and hard HTTP/2 + HTTP/3 DoS caps.
- **Cross-compiled / pure-Rust / Android / Wasm edges (`id` / lightweight agents)**: Pingora with `rustls` (where only HTTP/1.1+2 is needed) paired with **`quinn-rs` (`quinn 0.11.12` + `quinn-proto >= 0.11.19`)** avoids BoringSSL C/C++ toolchain friction while preserving memory safety—provided `quinn-proto >= 0.11.19` is pinned against 2026 DoS CVEs (`CVE-2026-31812`, `CVE-2026-145176`).

## 2. Cargo Graph Convergence & BoringSSL `5.x` Mechanics

### 2.1 Why `0.9.0` + `0.30.2` Resolves Earlier Build Collisions

Prior to late 2026, combining Pingora and `quiche` in one Rust binary frequently failed at link time due to incompatible `boring` major versions or vendored OpenSSL/BoringSSL symbol clashes:

1. **`quiche 0.29.0`–`0.30.2` Cleanup**: `quiche 0.29.0` removed the legacy `openssl` and `boringssl-vendored` features, standardizing on `boringssl-boring-crate` and raising MSRV to **Rust `1.88`**. `quiche 0.30.0` (Sep 17, 2026) widened the `boring` dependency range to `>=4.19,<6` so fresh Cargo resolution selects **`boring 5.x`** by default ([cloudflare/quiche Releases](https://github.com/cloudflare/quiche/releases)).
2. **Pingora `0.9.0` Alignment**: Pingora `0.9.0` (Nov 2, 2026) upgraded its TLS layer directly to the **`boring-rs 5.x`** API (updating `PeerOptions::curve` to `Cow`) ([cloudflare/pingora Releases](https://github.com/cloudflare/pingora/releases), [pingora CHANGELOG](https://github.com/cloudflare/pingora/blob/main/CHANGELOG.md)).
3. **Critical Build & Wire Watchouts**:
   - **Post-Quantum Multi-Packet `ClientHello`**: Because Boring `5.x` enables post-quantum key-exchange groups by default, QUIC `ClientHello` messages can exceed a single Initial packet and split across multiple UDP datagrams—interacting with Path MTU and QUIC anti-amplification limits. Operators needing deterministic single-packet `ClientHello` payloads should tune `Config::set_curves_list()` and monitor `Stats::amplification_limited_count` ([cloudflare/quiche Releases](https://github.com/cloudflare/quiche/releases)).
   - **C++ Runtime Linkage**: Under Boring `5.x`, static C builds linking `libquiche.a` must link the C++ runtime; in NixOS/Musl cross-compilation, ensure `libstdc++` / `libc++` and `cmake`/`clang` are declared in the flake derivation ([cloudflare/quiche Releases](https://github.com/cloudflare/quiche/releases)).
   - **Sans-I/O Impedance Mismatch**: Pingora is an opinionated Tokio async framework with its own `ProxyHttp` trait and service lifecycle, whereas `quiche` is strictly sans-I/O (`conn.recv()`, `conn.send()`, `conn.on_timeout()`). Unifying them in one binary means either running a dedicated UDP/QUIC ingress loop feeding HTTP/3 requests into Pingora's upstream pool, or running `quiche` as a front-door HTTP/3 terminator forwarding over loopback/Unix sockets to Pingora.

## 3. Defense-in-Depth Hardening & 2026 CVE Matrix

Both stacks underwent significant 2026 protocol-state-machine hardening—demonstrating that Rust memory safety removes buffer overflows but still requires strict parser bounds and state-machine invariants:

| Stack & Version               | Advisory / Change                       | Vulnerability / Failure Mode                                                                                              | Concrete Default / Mitigation                                                                                                                                                                                                        |
| :---------------------------- | :-------------------------------------- | :------------------------------------------------------------------------------------------------------------------------ | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Pingora `0.8.0`**           | `CVE-2026-2833`                         | Accepted `Transfer-Encoding: chunked` on HTTP/1.0 requests (CL/TE smuggling)                                              | Strict HTTP/1.0 framing rejection ([Feedly Cloudflare CVEs](https://feedly.com/cve/vendors/cloudflare))                                                                                                                              |
| **Pingora `0.8.0` / `0.8.1`** | `CVE-2026-2835`                         | Pipelined request after `Upgrade` header forwarded as raw passthrough bytes                                               | Strict upgrade boundary isolation ([Feedly Cloudflare CVEs](https://feedly.com/cve/vendors/cloudflare))                                                                                                                              |
| **Pingora `0.8.1`**           | `CVE-2026-49975` class (HTTP/2 Bomb)    | Unbounded default HTTP/2 decoded header size & concurrent streams caused OOM                                              | Default caps: **64 KiB** decoded headers, **100** concurrent streams ([OpenCVE HTTP/2 Bomb](https://app.opencve.io/insights/http2-bomb))                                                                                             |
| **Pingora `0.8.x` → `0.9.0`** | `CVE-2026-105297` / `105298` / `105299` | Oct 20, 2026 Pingora proxy/HTTP handling advisories (`<0.8.1` affected by all three; `0.8.1..<0.9.0` by two)              | Upgrade to `0.9.0+` ([VMRT Pingora CVE Analysis](https://vmrt.pl/blog/cloudflare-pingora-cve-2026-105299-105297-105298-crate-w-twojej-binarce.html))                                                                                 |
| **Pingora `0.9.0`**           | API hardening                           | Downstream filters mutating `HeaderMap` via `DerefMut` could break framing invariants; hop-by-hop headers leaked upstream | Removed `DerefMut` on `RequestHeader`/`ResponseHeader`; strips hop-by-hop & `Connection`-nominated headers by default ([cloudflare/pingora Releases](https://github.com/cloudflare/pingora/releases))                                |
| **`quiche 0.29.2`**           | C FFI UAF fixes                         | Use-after-free in `quiche_connection_id_iter_next()` and `quiche_conn_retired_scid_next()` (`ffi` feature only)           | Replaced with `quiche_conn_retired_scid_iter()`; pure-Rust API unaffected ([cloudflare/quiche Releases](https://github.com/cloudflare/quiche/releases))                                                                              |
| **`quiche 0.29.3`**           | HTTP/3 & `PathEvent` DoS                | Unbounded `PathEvent` queue under source-port churn; RFC 9114 32-byte field overhead bypass                               | Bounded `PathEvent` queue; **32 KiB** default `SETTINGS_MAX_FIELD_SECTION_SIZE` with 32-byte per-field overhead; zero-buffering skip of unknown frames ([cloudflare/quiche Releases](https://github.com/cloudflare/quiche/releases)) |
| **`quiche 0.30.1`–`0.30.2`**  | Congestion & migration fixes            | Unbounded outstanding packet tracking; stalls during connection migration and stream completion                           | Default **22,000** `max_outstanding_sent_packets`; migration/completion stall fixes & 32-bit overflow fixes ([cloudflare/quiche Releases](https://github.com/cloudflare/quiche/releases))                                            |

## 4. Architecture & Operations for `fleet` and Homelab Edge Nodes

### 4.1 Four-Layer Homelab Ingress Profile

1. **Early L4 Rejection (`ConnectionFilter`)**: Reject disallowed source CIDRs, abusive IPs, or L4 connection bursts immediately on TCP accept _before_ allocating TLS handshake state or HTTP/2 buffers ([pingora CHANGELOG](https://github.com/cloudflare/pingora/blob/main/CHANGELOG.md)).
2. **Mutual TLS (`HttpProxy::new_mtls`)**: Enforce client certificate verification on admin/control-plane routes (`fleet` node registration, internal metrics) directly inside Pingora rather than delegating to an external sidecar ([cloudflare/pingora Releases](https://github.com/cloudflare/pingora/releases)).
3. **Zero-Downtime NixOS/Talos Upgrades**: Use Pingora `0.9.0`'s explicit inter-process graceful-upgrade signaling + socket passing so binary and certificate rotations drain active HTTP/2 streams without dropping long-lived SSE/WebSocket sessions ([cloudflare/pingora Releases](https://github.com/cloudflare/pingora/releases)).
4. **Lean Telemetry (`pingora-prometheus` + Tokio Histograms)**: Keep minimal edge builds slim by opting into `pingora-prometheus` only where scraped, and enable `0.9.0`'s Tokio blocking-pool and task poll-time histograms to catch synchronous I/O or TLS stalls before they cascade into tail latency ([cloudflare/pingora Releases](https://github.com/cloudflare/pingora/releases)).

### 4.2 Upstream Pinning vs. Downstream Fork Risk (Zentinel Lesson)

Because Cloudflare develops Pingora primarily for its own edge, downstream projects like **Zentinel** have shipped `zentinel-pingora-*` crates carrying small custom patches while racing to backport Cloudflare's security releases ([Zentinel Pingora CVE Response](https://zentinelproxy.io/blog/pingora-cve-response/)). For `fleet`, **stay strictly on upstream `pingora >= 0.9.0` and `quiche >= 0.30.2`** rather than maintaining a fork: the 2026 CVE cadence shows that rapid upstream security upgrades outweigh minor custom filter hooks.

### 4.3 Stack Comparison: `Pingora + quiche` vs. `Pingora (rustls) + quinn` vs. Envoy

| Criterion                            | Pingora `0.9.0` (`boring`) + `quiche 0.30.2`                               | Pingora `0.9.0` (`rustls`) + `quinn 0.11.12`                    | Envoy (C++)                                      |
| :----------------------------------- | :------------------------------------------------------------------------- | :-------------------------------------------------------------- | :----------------------------------------------- |
| **TLS & Crypto Stack**               | Unified `boring-rs 5.x` (PQ enabled by default)                            | Pure Rust `rustls 0.23` (`aws-lc-rs` / `ring`)                  | Built-in BoringSSL                               |
| **Memory Safety**                    | Rust proxy + Rust QUIC state machine + C/C++ BoringSSL                     | Pure Rust proxy + pure Rust QUIC (`quinn-proto`)                | C++ throughout                                   |
| **HTTP/3 & MASQUE Maturity**         | Production-proven at Cloudflare edge; sans-I/O `quiche` requires glue loop | Native Tokio async (`quinn`), `h3` crate; lighter cross-compile | Turnkey HTTP/3 + `CONNECT-UDP` + xDS config      |
| **Build / Nix / Android Ergonomics** | Heavy (C/C++ BoringSSL + Rust `1.88` MSRV)                                 | Clean pure-Rust Cargo builds across Linux/Android/Wasm          | Prebuilt binary preferred; heavy C++ Bazel build |

## 5. Evidence Hygiene: Verified Facts vs. Vendor Claims vs. Speculation

- **Verified Facts**: Pingora `0.8.0`/`0.8.1`/`0.9.0` and `quiche 0.26.0`–`0.30.2` release dates, `boring-rs 5.x` convergence, Rust `1.88` MSRV (`quiche` and `pingora-foundations`), `CVE-2026-2833`, `CVE-2026-2835`, `CVE-2026-49975` (`64 KiB` / `100` streams), `CVE-2026-105297`/`105298`/`105299`, `DerefMut` removal, `quiche` `32 KiB` field-section limit, `22,000` outstanding packet cap, and C FFI UAF fixes ([cloudflare/pingora Releases](https://github.com/cloudflare/pingora/releases), [cloudflare/quiche Releases](https://github.com/cloudflare/quiche/releases), [Feedly Cloudflare CVEs](https://feedly.com/cve/vendors/cloudflare), [VMRT Analysis](https://vmrt.pl/blog/cloudflare-pingora-cve-2026-105299-105297-105298-crate-w-twojej-binarce.html)).
- **Vendor Claims**: Cloudflare cites Pingora and `quiche` as powering its global edge HTTP/1–3 and Android/curl HTTP/3 deployments with major memory and CPU savings over NGINX ([cloudflare/quiche GitHub](https://github.com/cloudflare/quiche), [cloudflare/pingora Releases](https://github.com/cloudflare/pingora/releases)).
- **Speculation / Open Lab Work**: Actual RSS memory footprint of a minimal `HttpProxy::new_mtls` + `ConnectionFilter` binary under a simulated 10,000-stream HTTP/2 flood on our homelab nodes, and whether Cargo feature unification between `pingora 0.9.0` and `quiche 0.30.2` compiles cleanly without workspace `[patch.crates-io]` overrides under `nixpkgs` Rust `1.88+`, require a local build and benchmark spike.

## 6. Cross-Platform, Wasm & Android Implications

- **Android**: `quiche` supports Android via `cargo-ndk` (v2.0+) and powers Android's DNS-over-HTTP/3 resolver ([cloudflare/quiche GitHub](https://github.com/cloudflare/quiche)), while Pingora is a Linux/Unix server-side proxy framework (not a mobile client library). For Android clients in `id`, prefer `quinn`/`iroh` rather than embedding Pingora.
- **Wasm**: Neither Pingora nor BoringSSL-backed `quiche` targets `wasm32-unknown-unknown`; Wasm clients connect _to_ Pingora/`quiche` edge nodes via browser HTTP/3 or WebTransport.

## 7. Concrete Relevance to `id`, Roc, Launchpad, Super, and `Fleet`

- **`Fleet` & Homelab**: Strongest fit as a Rust-native, Nix-packaged L4/L7 edge reverse proxy replacing ad-hoc NGINX/Caddy ingress where `ConnectionFilter`, mTLS (`HttpProxy::new_mtls`), graceful socket-passing upgrades, and bounded HTTP/2–3 DoS limits are required.
- **`id`**: Keep `id` on Iroh/`quinn-rs` (`quinn-proto >= 0.11.19`) for P2P NAT traversal and Android/cross-platform portability; Pingora + `quiche` only applies if `id` operates a dedicated HTTP/3 edge gateway or relay front door.
- **`Launchpad` & `Super`**: Can run behind a Pingora `0.9.0` edge node in homelab/self-hosted deployments to enforce `ConnectionFilter` rate gates, hop-by-hop header hygiene, and zero-downtime blue/green binary restarts.
- **Roc**: No direct coupling; Roc-compiled services or WebAssembly workers can sit behind Pingora as HTTP/1.1 or HTTP/2 upstreams with Tokio poll-time histograms monitoring upstream latency.

## 8. Primary Citations

1. [cloudflare/pingora GitHub Releases (`0.8.0`, `0.8.1`, `0.9.0`)](https://github.com/cloudflare/pingora/releases)
2. [cloudflare/pingora CHANGELOG.md](https://github.com/cloudflare/pingora/blob/main/CHANGELOG.md)
3. [cloudflare/quiche GitHub Repository & README](https://github.com/cloudflare/quiche)
4. [cloudflare/quiche GitHub Releases (`0.26.0`–`0.30.2`)](https://github.com/cloudflare/quiche/releases)
5. [Zentinel Engineering — Pingora CVE Response & Downstream Fork Analysis (2026)](https://zentinelproxy.io/blog/pingora-cve-response/)
6. [OpenCVE Insights — HTTP/2 Bomb (`CVE-2026-49975`)](https://app.opencve.io/insights/http2-bomb)
7. [Feedly — Cloudflare Pingora `CVE-2026-2835` Commit & Remediation](https://feedly.com/cve/vendors/cloudflare)
8. [VMRT — Cloudflare Pingora `CVE-2026-105299` / `105297` / `105298` Analysis (Oct 20, 2026)](https://vmrt.pl/blog/cloudflare-pingora-cve-2026-105299-105297-105298-crate-w-twojej-binarce.html)
