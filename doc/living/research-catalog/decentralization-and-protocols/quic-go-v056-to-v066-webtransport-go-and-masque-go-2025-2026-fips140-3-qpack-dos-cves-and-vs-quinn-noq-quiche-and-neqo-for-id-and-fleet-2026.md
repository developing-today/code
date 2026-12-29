# `quic-go` (`v0.56`–`v0.66.0`), `webtransport-go` (`draft-16`), and `masque-go` (2025–2026): Pure-Go QUIC/HTTP/3, FIPS 140-3, QPACK DoS CVEs, and Comparison vs. `quinn`, `noq`, `quiche`, and `neqo` for `id`, `Fleet`, and `Super`

- **Category:** Decentralization & Protocols (`doc/living/research-catalog/decentralization-and-protocols/`)
- **Status:** Living research brief (December 2026)
- **Primary Upstream Projects:**
  - [`quic-go/quic-go`](https://github.com/quic-go/quic-go) ([pkg.go.dev](https://pkg.go.dev/github.com/quic-go/quic-go)) — MIT-licensed pure-Go QUIC & HTTP/3 stack (`v0.66.0`, published Nov 24, 2026; imported by 1,233 modules / 1,603 packages)
  - [`quic-go/webtransport-go`](https://github.com/quic-go/webtransport-go/releases) — WebTransport over HTTP/3 (`draft-16`, Aug 2026)
  - [`quic-go/masque-go`](https://github.com/quic-go/masque-go/releases) — MASQUE CONNECT-UDP / RFC 9298 & RFC 9209 proxy implementation (updated Dec 20, 2026)
- **Related Catalog Articles:**
  - [`quinn-rs` QUIC/Proto Transport for Iroh & HTTP/3](./quinn-rs-quic-proto-transport-for-iroh-and-http3-2026.md)
  - [`noq` QUIC & `iroh-blobs` 1.0 Modular P2P Transport Refresh](./noq-quic-and-iroh-blobs-10-modular-p2p-transport-refresh-2026.md)
  - [Cloudflare `quiche` (`0.26`–`0.30.2`): BoringSSL PQ, Zero-Copy Datagrams & FFI Hardening](./cloudflare-quiche-026-to-0302-boring5-pq-zero-copy-datagrams-and-ffi-hardening-2026.md)
  - [Mozilla `neqo` (`0.20`–`0.37`): Sans-IO Rust QUIC/HTTP/3, NSS, `RESET_STREAM_AT` & `qlog` Overhead](./mozilla-neqo-020-to-037-2025-2026-sans-io-rust-quic-http3-nss-reset-stream-at-and-nesquic-qlog-overhead-vs-noq-quinn-quiche-and-s2n-quic-2026.md)
  - [Hyperium `h3` (2025–2026): Rust HTTP/3 QPACK Header Accordions DoS & WebTransport Gaps](./hyperium-h3-2025-2026-rust-http3-qpack-header-accordions-dos-frame-panics-and-h3-webtransport-gaps-vs-quiche-neqo-and-wtransport-for-id-and-fleet-2026.md)
  - [`wtransport` (`0.6`–`0.7.2`): Rust WebTransport over HTTP/3 & Browser-to-Rust Streams](./wtransport-06-to-072-2025-2026-rust-webtransport-over-http3-quinn-accept-with-headers-and-browser-to-rust-streams-2026.md)
  - [MASQUE `CONNECT-UDP` (RFC 9298), `CONNECT-IP` (RFC 9484) & HTTP/3 Tunneling](./masque-connect-udp-rfc9298-connect-ip-rfc9484-and-http3-tunneling-2026.md)

## 1. Executive Summary

Between late 2025 and late 2026, the **`quic-go`** ecosystem (`quic-go` `v0.56` through `v0.66.0`, `webtransport-go` through `draft-16`, and `masque-go` through Dec 2026) matured into the reference pure-Go QUIC/HTTP/3 stack for Go-native proxies, P2P relays (including `go-libp2p`), and FIPS 140-3 regulated edge gateways. Three developments define the 2025–2026 window:

1. **FIPS 140-3 via Go Standard Library Crypto (`v0.60+` / Go 1.26+):** Starting in `v0.60` when built with Go 1.26+, `quic-go` routes FIPS-relevant QUIC cryptographic operations through the Go standard library crypto module, eliminating CGo/BoringSSL build friction for FIPS-constrained Go binaries.
2. **Two High-Impact QPACK Memory-Exhaustion CVEs (`CVE-2025-64702` and `CVE-2026-40898`):** Both mirrored the broader HTTP/3 "QPACK header/trailer accordion" failure class also seen in Rust's `hyperium/h3` — enforcing `maxHeaderBytes` on compressed wire bytes rather than decoded header/trailer expansion. Both were patched (`v0.57.0` for headers; `v0.59.1` for trailers), creating a hard minimum-version floor (`>= v0.60.0`, preferably `v0.66.0`) for any production Go HTTP/3 deployment.
3. **First-Class `RESET_STREAM_AT`, WebTransport `draft-16`, and MASQUE `CONNECT-UDP` Reuse:** `webtransport-go` stopped hijacking streams from HTTP/3, moved to own the underlying QUIC connection, adopted QUIC Stream Resets with Partial Delivery (`RESET_STREAM_AT`) for reliable header delivery, and implemented `draft-16` flow control and session pooling. `masque-go` added `CONNECT-UDP` reuse over existing HTTP/3 connections and RFC 9209 `Proxy-Status` headers through `quic-go v0.65.0` and Go 1.27.

For `developing-today/code` (`id`, `Fleet`, and `Super`), **`noq` / `quinn` remain the primary in-process Rust QUIC transports** for Iroh P2P and Rust services, while **`quic-go` (`v0.66.0+`) is the top-choice external interoperability test oracle and Go-side edge/relay/MASQUE/FIPS companion** whenever a Go control-plane binary, `go-libp2p` bridge, or cross-implementation HTTP/3 + WebTransport + MASQUE conformance harness is needed.

## 2. `quic-go` (`v0.56`–`v0.66.0`) Protocol & Engineering Evolution

[`quic-go`](https://github.com/quic-go/quic-go) implements QUIC v1/v2 (RFC 9000, RFC 9001, RFC 9002), Unreliable Datagrams (RFC 9221), DPLPMTUD (RFC 8899), HTTP/3, and `qlog`. Across [`v0.56`–`v0.66.0` (Nov 24, 2026)](https://github.com/quic-go/quic-go/releases), the project focused on cryptographic compliance, 0-RTT edge-case safety, algorithmic DoS removal, and HTTP/3 strictness.

### 2.1 FIPS 140-3 Support (`v0.60+`, Go `1.26+`)

- Starting with `quic-go v0.60` compiled with Go `1.26+`, FIPS-relevant QUIC cryptographic code paths use the Go standard library cryptographic primitives, enabling FIPS 140-3 mode without CGo bindings to BoringSSL or OpenSSL ([pkg.go.dev](https://pkg.go.dev/github.com/quic-go/quic-go)).
- **Trade-off for `Fleet` / `Super`:** Unlike Cloudflare `quiche` (BoringSSL C/C++ FFI) or Mozilla `neqo` (NSS C FFI), a Go edge proxy or MASQUE relay built on `quic-go v0.60+` compiles as a single static binary with pure-Go FIPS 140-3 compliance.

### 2.2 0-RTT & Session-Ticket Hardening

Recent releases closed subtle 0-RTT state-machine and cross-version downgrade/rejection bugs ([`quic-go` releases](https://github.com/quic-go/quic-go/releases)):

- **QUIC-Version Binding (`#6283`, `#6292`, `#6295`):** Both address validation tokens and TLS session tickets are now cryptographically bound to the negotiated QUIC version, preventing cross-version replay or version-mismatch resumption hazards.
- **0-RTT Key Retention & Rejection Cleanup (`#6260`, `#6278`, `#6279`):** Servers no longer drop 0-RTT keys prematurely (`#6260`); `NEW_CONNECTION_ID` frames received during 0-RTT rejection are preserved (`#6279`); and oversized `DATAGRAM` frames arriving after 0-RTT rejection are dropped safely rather than tearing down the connection (`#6278`).

### 2.3 Algorithmic Complexity, Scheduling, ECN & API Correctness

- **Non-Quadratic ACK Processing (`#6517`):** Eliminated quadratic ACK-range processing when the oldest sent packet remains unacknowledged — a classic CPU-exhaustion vector under selective packet drop or adversarial ACK manipulation.
- **Non-Quadratic `TryWriteAll` (`#6042`, `#6043`):** Fixed quadratic buffer copying in `TryWriteAll`.
- **Datagram vs. Control-Frame Fairness (`#5970`):** Unreliable `DATAGRAM` frames can no longer starve ACKs, control frames, or stream retransmissions — directly relevant to media/telemetry workloads mixing datagrams and reliable control streams.
- **`RESET_STREAM_AT` + `CancelRead` Unblocking (`#6022`):** Calling `CancelRead` properly unblocks concurrent `Read`/`Peek` callers after `RESET_STREAM_AT`, preventing goroutine leaks in WebTransport and HTTP/3 handlers.
- **ECN & Socket Migration Safety (`#6381`, `#6444`):** ECN markings are preserved across path-probe ACKs (`#6381`), and migrating a connection onto a non-ECN-capable socket no longer panics (`#6444`).
- **Observability & API Cleanup:** Added `qlog.RedactIPs` (`#5943`) for privacy-safe `qlog` capture in production; removed the `GSO` field from `ConnectionState` (`#6370`); added mutex serialization for concurrent stream reads/writes (`#6345`); aligned `http3` request parsing with `net/http` (`#5839`, `#5841`, `#5852`); enforced `H3_DATAGRAM_ERROR` on HTTP Datagrams outside Extended CONNECT (`#6322`); and simplified `HTTPStreamer.HTTPStream` to return only `*Stream` (`#6245`).

### 2.4 Remaining Operational Caveats

- **Congestion Control:** BBRv3 remains an open feature request (`quic-go#4565`); production deployments default to Cubic/Reno, which can underperform BBR on high-BDP or cellular links compared to `quiche` or `noq`/`quinn` BBR profiles.
- **Containerized UDP Receive Buffers:** Running `quic-go` inside Docker/Kubernetes containers without bumping `net.core.rmem_max` / `net.core.wmem_max` still triggers throughput degradation warnings (`quic-go#3801`). Any `Fleet` Talos/Kubernetes deployment running `quic-go` (or `noq`/`quinn`) should tune kernel UDP socket buffers explicitly via sysctl.

## 3. 2025–2026 QPACK DoS Advisories (`CVE-2025-64702` & `CVE-2026-40898`)

Two consecutive HTTP/3 QPACK memory-exhaustion vulnerabilities illustrate a recurring implementation trap across QUIC/HTTP/3 stacks (see also our sibling audit of [`hyperium/h3` QPACK header accordions](./hyperium-h3-2025-2026-rust-http3-qpack-header-accordions-dos-frame-panics-and-h3-webtransport-gaps-vs-quiche-neqo-and-wtransport-for-id-and-fleet-2026.md)):

| CVE / Advisory                               | Published            | Affected Versions    | Fixed In      | Root Cause & Impact                                                                                                                                                                                                                                                                                                                                                                            |
| :------------------------------------------- | :------------------- | :------------------- | :------------ | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`CVE-2025-64702`** (`GHSA-g754-hx8w-x2g6`) | Dec 11, 2025         | `quic-go < v0.57.0`  | **`v0.57.0`** | `http3/conn.go` checked compressed `HEADERS` frame length against `maxHeaderBytes` without bounding decoded header section bytes, allowing small QPACK-compressed frames to trigger OOM; fixed with decoded-size accounting (`errHeaderTooLarge`) ([NVD](https://nvd.nist.gov/vuln/detail/CVE-2025-64702); [SentinelOne](https://www.sentinelone.com/vulnerability-database/cve-2025-64702/)). |
| **`CVE-2026-40898`** (`GHSA-vvgj-x9jq-8cj9`) | May 31 / Jun 4, 2026 | `quic-go <= v0.59.0` | **`v0.59.1`** | Follow-up QPACK **trailer** expansion memory exhaustion in HTTP/3 client and server; propagated downstream to `go-libp2p-kad-dht` in Aug 2026 ([GHSA-vvgj-x9jq-8cj9](https://github.com/advisories/GHSA-vvgj-x9jq-8cj9); [NVD `quic-go` CPE](https://nvd.nist.gov/vuln/search?resultType=records&cpeFilterMode=cpe&cpeName=cpe:2.3:a:quic-go_project:quic-go:0.14.0:*:*:*:*:*:*:*)).           |

**Design Lesson for `id` and `Fleet`:** Every HTTP/3 server or client — whether Go (`quic-go`) or Rust (`h3`, `quiche`, `neqo`) — must enforce decoded byte caps on **both** initial `HEADERS` frames and trailing `HEADERS` (trailers). Any fuzz or conformance test suite for `id` / `Fleet` HTTP/3 gateways should include QPACK static-table repetition payloads in both header and trailer positions.

## 4. `webtransport-go` (`draft-16`) & `masque-go` (Dec 2026)

### 4.1 `quic-go/webtransport-go` Architecture Shift

[`webtransport-go`](https://github.com/quic-go/webtransport-go/releases) underwent a major architectural rewrite in 2026:

- **Connection Ownership & `RESET_STREAM_AT` (Jan 2026, `quic-go v0.59.0` API):** `webtransport-go` moved from hijacking streams out of `http3` to owning the underlying QUIC connection directly (`#221`), added Application Protocol Negotiation (`#190`), and adopted **QUIC Stream Resets with Partial Delivery (`RESET_STREAM_AT`)** so WebTransport stream headers are reliably delivered even when a stream is reset early (`#239`).
- **Draft Progression (`draft-15` -> `draft-16`, Jun–Aug 2026):** Shipped full `draft-15` support (Jun 15, 2026) followed by **`draft-16`** (Jul 27, 2026), adding WebTransport-layer flow control, multi-session pooling (`ClientConn` / `Transport.NewClientConn`), and explicit `RequirementsNotMetError` when a peer lacks datagram or partial-stream-reset support (`#351`). The Aug 30, 2026 release targets `quic-go v0.62.0` and requires Go `1.26+`.
- **Standards Tracking Note:** On Nov 2, 2026, the IETF WebTransport WG advanced to HTTP/3 `draft-17` and HTTP/2 `draft-16`, while Media over QUIC Transport (MOQT) reached `draft-23` ([ForaSoft WebTransport Nov 23, 2026](https://www.forasoft.com/learn/video-streaming/articles-streaming/webtransport-whip)). Track `webtransport-go` for `draft-17` alignment before pinning browser interoperability targets.

### 4.2 `quic-go/masque-go` (`CONNECT-UDP` Reuse & `Proxy-Status`)

[`masque-go`](https://github.com/quic-go/masque-go/releases) (updated through Dec 20, 2026) tracks `quic-go v0.65.0` and Go `1.27` (dropping Go `1.25`) and ships production-grade MASQUE proxy mechanics:

- **Multiplexed `CONNECT-UDP` Reuse (`#140`):** Reuses an existing HTTP/3 connection across multiple `CONNECT-UDP` tunnels rather than spinning up a fresh QUIC handshake per proxied UDP flow.
- **RFC 9209 `Proxy-Status` (`#94`, `#102`) & `Capsule-Protocol` (`#144`):** Emits structured proxy diagnostics and standard capsule negotiation headers for intermediary observability.
- **Clean Teardown on Target Failure (`#148`):** Tears down the MASQUE stream cleanly when UDP target forwarding fails instead of hanging idle streams.

## 5. Comparative Matrix: `quic-go` vs. `quinn`, `noq`, `quiche`, and `neqo`

| Dimension                               | `quic-go` (`v0.66.0`)                                                           | `quinn` / `noq`                                                   | Cloudflare `quiche` (`0.30.x`)                                  | Mozilla `neqo` (`0.37.x`)                             |
| :-------------------------------------- | :------------------------------------------------------------------------------ | :---------------------------------------------------------------- | :-------------------------------------------------------------- | :---------------------------------------------------- |
| **Language / Runtime**                  | Pure Go (Go `1.26+` / `1.27`)                                                   | Pure Rust (Tokio async + sans-IO `proto`)                         | Rust + BoringSSL C/C++ FFI                                      | Pure Rust sans-IO + NSS C FFI                         |
| **FIPS 140-3 Path**                     | Pure-Go stdlib crypto (`v0.60+`, Go `1.26+`)                                    | Via `aws-lc-rs` FIPS backend                                      | Via BoringSSL FIPS module                                       | Via NSS FIPS module                                   |
| **HTTP/3 & QPACK**                      | Built-in `http3` (CVEs fixed `>= v0.59.1`)                                      | External (`hyperium/h3` or custom)                                | Built-in `quiche::h3`                                           | Built-in `neqo-http3`                                 |
| **WebTransport**                        | First-class `webtransport-go` (`draft-16`, `RESET_STREAM_AT`)                   | External (`wtransport`, `h3-webtransport`)                        | Manual / custom over `quiche::h3`                               | Spec-leading `neqo-http3` + `RESET_STREAM_AT`         |
| **MASQUE (`CONNECT-UDP`)**              | First-class `masque-go` (RFC 9298, RFC 9209, reuse)                             | Custom / external                                                 | Strong (Cloudflare edge MASQUE)                                 | Partial / test-oriented                               |
| **Congestion Control**                  | Cubic / Reno (BBRv3 open: `#4565`)                                              | Cubic, NewReno, BBR                                               | Cubic, Reno, BBR, BBR2                                          | Cubic, NewReno                                        |
| **Best Fit in `developing-today/code`** | Interop test oracle, Go edge/MASQUE relay, `go-libp2p` bridge, FIPS Go services | Primary in-process Rust transport for `id` (Iroh/`noq`) & `Fleet` | High-throughput C/Rust edge proxies needing BoringSSL PQ + BBR2 | Strict RFC/draft conformance oracle & Firefox interop |

## 6. Architectural Implications for `id`, `Fleet`, and `Super`

1. **Keep `noq`/`quinn` as the In-Process Rust Core — Use `quic-go` as the Cross-Implementation Interop & MASQUE Oracle:** `id` already centers on Rust + Iroh (`noq`/`quinn`). Adding a Go FFI boundary inside `id` would add unnecessary runtime overhead (Go GC + CGo). Instead, `quic-go v0.66.0` + `webtransport-go` + `masque-go` make an ideal out-of-process integration test harness to validate `id`/`Fleet` HTTP/3, WebTransport (`RESET_STREAM_AT`), and MASQUE `CONNECT-UDP` behavior against an independent pure-Go stack.
2. **Enforce QPACK Header & Trailer Decoded-Size Regression Tests:** Both `CVE-2025-64702` and `CVE-2026-40898` in `quic-go` (and the parallel `hyperium/h3` header accordion issues) show that trailer-frame QPACK accounting is frequently missed. Any `Fleet` or `Super` HTTP/3 ingress should test compressed-vs-decoded byte limits on both headers and trailers in CI.
3. **MASQUE `CONNECT-UDP` Relay Option for Restricted Networks:** If `Fleet` or `id` nodes need UDP relay traversal through strict corporate HTTPS-only firewalls where raw UDP is blocked, a lightweight Go relay binary using `masque-go` + `quic-go v0.66.0` gives RFC 9298 `CONNECT-UDP` connection reuse, RFC 9209 `Proxy-Status` diagnostics, and pure-Go FIPS 140-3 support with minimal operational footprint.
4. **Standardize Container UDP Sysctls & `qlog.RedactIPs`:** For any `Fleet` Kubernetes/Talos node running QUIC workloads (`noq`, `quinn`, or `quic-go`), standardize `net.core.rmem_max` / `wmem_max` tuning and adopt IP-redacted `qlog` capture (`qlog.RedactIPs` pattern) so production packet traces never leak client IPs into observability storage.
