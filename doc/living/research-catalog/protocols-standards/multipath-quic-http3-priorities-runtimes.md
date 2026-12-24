# HTTP/3 (RFC 9114), Extensible Priorities (RFC 9218), Multipath QUIC & Production Runtimes

- **Slug**: `multipath-quic-http3-priorities-runtimes`
- **Category**: `protocols-standards`
- **Lane**: `lane-2 (decentralization-and-protocols)`
- **Status**: `r2` (Deep Research Complete)
- **Last Researched**: `2026-12-21`
- **Next Refresh**: `2027-03-21`
- **Related Items**:
  - [WebTransport & WebRTC](./webtransport-webrtc.md)
  - [Multi-Transport Carriers](../topics-concepts/multi-transport-carriers.md)
  - [Cloudflare workerd](../software-tools/cloudflare-workerd.md)
  - [Iroh P2P Networking Stack](../software-tools/iroh.md)
  - [Latency Ladder](../crosscutting/latency-ladder.md)

## 1. Executive Summary & Standards Landscape

**HTTP/3 (RFC 9114)** runs HTTP semantics over **QUIC (RFC 9000)**—an encrypted, multiplexed UDP transport with built-in TLS 1.3 (RFC 9001) and independent stream loss recovery (RFC 9002). By late 2026, QUIC/HTTP/3 has crossed majority traffic share on mobile-first access networks, driven by mobile apps switching defaults independently of browsers. Beyond baseline HTTP/3, four companion specifications define modern real-time and multi-network engineering:

- **QPACK (RFC 9204)**: Out-of-order-safe header compression for HTTP/3 that avoids HPACK's TCP head-of-line blocking by using unidirectional encoder/decoder streams.
- **Extensible Prioritization Scheme (RFC 9218)**: Replaces HTTP/2's complex dependency tree with simple `urgency` (`u=0..7`, default `3`) and `incremental` (`i`, boolean) Structured Field parameters, carried via HTTP headers or `PRIORITY_UPDATE` frames.
- **HTTP Datagrams & MASQUE (RFC 9221, RFC 9297, RFC 9298, RFC 9484)**: Unreliable QUIC datagrams (`RFC 9221`) + HTTP Datagrams/Capsules (`RFC 9297`) power **CONNECT-UDP (`RFC 9298`)** and **CONNECT-IP (`RFC 9484`)** relays over UDP/443, tunneling QUIC/UDP/IP traffic through restrictive corporate firewalls.
- **Multipath QUIC (`draft-ietf-quic-multipath`)**: Extends QUIC's single-active-path Connection Migration (RFC 9000 Section 9) to concurrent multi-path scheduling (e.g., simultaneous Wi-Fi + 5G cellular aggregation and seamless handover), implemented experimentally across `quic-go`, `quiche`, and `quinn` forks.

## 2. Architecture & Design Trade-offs

### Independent Stream Recovery & Connection Migration

In HTTP/2 over TCP, a single dropped packet stalls every multiplexed stream in the kernel receive buffer. QUIC frames each stream independently over UDP: packet loss affects only the stream(s) whose frames were in that packet. Connection IDs (CIDs) decouple transport identity from the 4-tuple `(src_ip, src_port, dst_ip, dst_port)`, allowing a mobile client switching from Wi-Fi to LTE/5G to migrate seamlessly without re-handshaking TLS.

### Edge-Only Termination vs. End-to-End QUIC

A widely overlooked operational reality (verified in Cloudflare's December 2026 Speed docs and real-world QUIC analyses): **most CDN "HTTP/3" deployments terminate QUIC at the edge and speak HTTP/2 over TCP to the origin**. Cloudflare explicitly notes that _"HTTP/3 connection to the origin is not yet supported"_ and that enabling zone HTTP/3 does not automatically cover R2 custom domains without separate configuration. True end-to-end QUIC requires running an HTTP/3-capable origin (`quic-go`, `quinn`/`h3`, `quiche`, Caddy, Nginx) or Cloudflare Tunnel (`cloudflared` QUIC mode).

### Production Runtime Comparison (Late 2026)

| Runtime                       | Language     | Standards Coverage                                                                                                       | Notable Strengths & Limits                                                                                                  |
| :---------------------------- | :----------- | :----------------------------------------------------------------------------------------------------------------------- | :-------------------------------------------------------------------------------------------------------------------------- |
| **`quic-go`** (`quic-go.net`) | Pure Go      | RFC 9000, 9114, 9204, 9218, 9221, 9297, 9298 (`masque-go`), 9484 (`connect-ip-go`), `webtransport-go`, `qlog`, Multipath | Works in Go's **FIPS 140-3** mode; continuously fuzzed on OSS-Fuzz and tested in QUIC Interop Runner.                       |
| **`quinn` / `h3`**            | Pure Rust    | RFC 9000–9002, 9221, sans-IO `quinn-proto`, `h3`/`h3-webtransport`                                                       | Powers **Iroh**; clean async Tokio integration and sans-IO core for deterministic simulation/PBT.                           |
| **Cloudflare `quiche`**       | Rust (C FFI) | RFC 9000–9002, 9114, 9204, 9218, 9221, MASQUE, Multipath                                                                 | Battle-tested at Cloudflare edge scale; requires BoringSSL C FFI (heavier cross-compile than pure-Rust `quinn` + `rustls`). |

## 3. Failure Modes & Security Considerations

- **0-RTT Replay Attacks**: QUIC 0-RTT early data is vulnerable to network-level replay. Applications MUST restrict 0-RTT strictly to idempotent, side-effect-free requests (`GET`/`HEAD` without state mutation) or enforce single-use anti-replay tokens at the edge.
- **UDP Blocking & MTU Blackholing**: ~3–7% of enterprise/hotel networks block or aggressively rate-limit UDP/443. Clients must implement Happy Eyeballs fallback to HTTP/2 over TCP and Path MTU Discovery (DPLPMTUD) to avoid silent stalls on sub-1280-byte tunnels.
- **Parser DoS on Extensions (QPACK & RFC 9218)**: Real-world vulnerabilities have repeatedly targeted extension parsers—for example, QPACK dynamic-table memory exhaustion and uncaught exceptions on out-of-range RFC 9218 urgency values (e.g., `u=99` triggering CVSS 7.5 DoS in Apache Tomcat 9.0, reported Sep 2026). Always bound QPACK dynamic table size and validate `u ∈ [0, 7]`.
- **Server Preferred Address Abuse**: Academic security research (May 2025) demonstrated data exfiltration/redirection risks if firewalls fail to inspect QUIC's Server Preferred Address migration signaling.

## 4. Cross-Platform, Wasm & Android Implications

- **Browser WebTransport Gap (2026)**: While Chromium/Edge (97+) support the browser `WebTransport` API over HTTP/3, real-world testing notes that **Firefox and Safari still have incomplete/unavailable WebTransport support as of 2026** in several environments—making WebSocket/HTTP/2 or WebRTC fallback mandatory for universal web apps.
- **Android / Mobile**: Native Android apps (Cronet, OkHttp/QUIC, or Rust `quinn`/`iroh` via JNI/UniFFI) bypass browser limitations and gain immediate benefits from Connection Migration and 0-RTT on cellular handovers.
- **Wasm**: Browser Wasm modules cannot open raw UDP sockets; they must inherit HTTP/3 transparently via `fetch()` or use `WebTransport` when available.

## 5. Relevance to `developing-today/code` (`id`, Launchpad, Super, Fleet, Cloudflare/Nix)

- **Cloudflare Workers & R2 (`id` / `Launchpad`)**: Cloudflare edge terminates HTTP/3 + 0-RTT for end users automatically, but origin fetches remain TCP/HTTP/2—keep `id` edge APIs idempotent for 0-RTT and avoid assuming end-to-end QUIC datagrams to non-Worker origins.
- **P2P & Fleet Mesh (`Super` / `Fleet`)**: `quinn` (via Iroh) gives our Rust services pure-Rust QUIC without BoringSSL FFI friction in Nix builds, while `quic-go` is a strong reference if Go-based MASQUE (`CONNECT-UDP`/`CONNECT-IP`) relays are ever needed for UDP-restricted corporate networks.
- **RFC 9218 Resource Scheduling**: Applying explicit `Priority: u=0` (critical state/Wasm bootstrap) vs. `Priority: u=6, i` (background asset prefetch) improves perceived startup latency in `Launchpad` and `id` web clients.

## 6. Primary Citations & Links

- [Cloudflare Speed Docs — HTTP/3 (with QUIC) (Dec 2026)](https://developers.cloudflare.com/speed/optimization/protocol/http3/)
- [quic-go Official Documentation (HTTP/3, WebTransport, MASQUE, FIPS 140-3)](https://quic-go.net/)
- [quic-go Go Package Reference (Nov 2026)](https://pkg.go.dev/github.com/quic-go/quic-go)
- [QUIC vs TCP Real-World Analysis Whitepaper (PQ Crypta, 2026)](https://pqcrypta.com/quic-whitepaper/)
- [IETF Multipath QUIC Draft (`draft-ietf-quic-multipath`)](https://datatracker.ietf.org/doc/draft-ietf-quic-multipath/)
- [Exploiting QUIC's Server Preferred Address Feature (arXiv:2505.05292, May 2025)](https://arxiv.org/html/2505.05292v1)
