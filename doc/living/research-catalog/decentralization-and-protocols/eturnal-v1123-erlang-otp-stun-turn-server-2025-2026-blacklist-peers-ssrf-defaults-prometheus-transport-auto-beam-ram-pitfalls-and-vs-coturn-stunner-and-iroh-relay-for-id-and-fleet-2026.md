# `eturnal` `v1.12.3` (Erlang/OTP STUN/TURN Server, 2025–2026): Memory-Safe BEAM Architecture, Default SSRF `blacklist_peers`, `transport: auto`, Prometheus Telemetry, Operational Pitfalls, and Comparison vs. `coturn`, `STUNner`, Cloudflare TURN & `iroh-relay` for `id` & Fleet

- **Status**: Living research catalog entry (`r2`)
- **Lane**: Research Library Lane 2 — Decentralization & Protocols (`doc/living/research-catalog/decentralization-and-protocols/`)
- **Program / Tracking Refs**: `Refs #20785`
- **Snapshot Date**: 2027-01-01
- **License Verification**: `processone/eturnal` (`Apache-2.0`) ([`processone/eturnal` GitHub](https://github.com/processone/eturnal))

---

## 1. Executive Summary

When WebRTC or P2P media/data applications cannot punch directly through symmetric corporate NATs, they fall back to **TURN** relaying. Historically, self-hosted deployments defaulted to **`coturn`** (C), whose large legacy feature surface and manual memory management have produced recurring SSRF and memory-safety CVEs. **`eturnal`** (`v1.12.3`, Sep 2026, `Apache-2.0`, maintained by ProcessOne) is the leading **memory-safe, Erlang/OTP (BEAM)** standalone STUN/TURN alternative ([`processone/eturnal`](https://github.com/processone/eturnal), [eturnal Documentation](https://eturnal.net/doc/)).

Built for straightforward YAML configuration (`/etc/eturnal.yml`) and secure-by-default operations, `eturnal` ships **Enable Security's `recommended` SSRF peer blacklist enabled by default**, hard-blocks unroutable/translation prefixes (`0.0.0.0/8`, `::/128`, `2001::/32`, `2002::/16`) so they cannot even be accidentally whitelisted, supports **`transport: auto`** (serving both plaintext TCP and TLS on a single port such as `443`), implements ephemeral **TURN REST API** shared-secret credentials, and bundles **`mod_stats_prometheus`** out of the box ([eturnal Changelog](https://eturnal.net/doc/changelog.html), [Enable Security TURN Best Practices (Feb 2026)](https://www.enablesecurity.com/blog/turn-security-best-practices/)).

At the same time, `eturnal`'s 2025–2026 issue tracker reveals concrete operational edges—including a **Debian 13 / high-`RLIMIT_NOFILE` `>2 GB` startup memory spike (`#97`)**, missing **DTLS (`#5`)** and **UDP PROXY protocol (`#59`)** support, and slow `eturnalctl status` container healthchecks (`#90`)—that clarify exactly when **`id`**, **Fleet**, and **homelab** should choose **`eturnal`** vs. **Cloudflare TURN**, **`coturn`**, Kubernetes-native **`STUNner`**, or **`iroh-relay`**.

---

## 2. Architecture, Security Defaults & Telemetry

### 2.1 BEAM Concurrency & Supervision Model

- **Memory-Safe Isolation**: Running on **Erlang/OTP** (BEAM VM), `eturnal` isolates client allocations and listeners inside supervised lightweight processes—automatically restarting failed listeners and gracefully absorbing malformed UDP packets without C buffer-overflow or use-after-free failure modes ([eturnal Changelog](https://eturnal.net/doc/changelog.html)).
- **Transports & Multiplexing**: Supports **UDP**, **TCP**, and **TLS** over **IPv4 and IPv6** (`relay_ipv4_addr`, `relay_ipv6_addr`), plus `transport: auto` (detecting plaintext TCP vs. TLS on the same listener port, e.g., `443` for corporate firewall traversal).
- **Authentication**: Implements the standard **TURN REST API** ephemeral credential mechanism (`secret` + HMAC-SHA1 time-limited tokens, with `eturnalctl credentials` / `eturnalctl password` helpers) as well as an optional static `credentials` map ([eturnal Documentation](https://eturnal.net/doc/)).

### 2.2 Secure-by-Default SSRF Hardening

TURN servers are high-value **Server-Side Request Forgery (SSRF)** pivots if misconfigured to relay traffic to loopback, cloud metadata (`169.254.169.254`), or private RFC 1918 subnets ([Enable Security (Feb 2026)](https://www.enablesecurity.com/blog/turn-security-best-practices/)). `eturnal` hardens this by default:

- `blacklist_peers` defaults to `recommended` (expanding to Enable Security's blocked-network list including loopback and private ranges).
- `0.0.0.0/8`, `::/128`, `2001::/32` (Teredo), and `2002::/16` (6to4) are **unconditionally blocked** and cannot be overridden by `whitelist_peers` or `whitelist_clients` ([eturnal Documentation](https://eturnal.net/doc/)).
- Dedicated network-segment / security-group isolation remains mandatory defense-in-depth so even a compromised TURN node cannot reach internal databases or control planes.

### 2.3 Built-In Observability (`mod_stats_prometheus`)

Enabling `mod_stats_prometheus` (default `port: 8081`, optional TLS) exports BEAM VM metrics, TURN session byte/duration histograms (with 4 KiB minimum bucket to spot inactive sessions), and STUN/TURN protocol error counters bucketed by transport and error condition—eliminating third-party sidecar exporters ([eturnal Changelog](https://eturnal.net/doc/changelog.html)).

---

## 3. Comparison: `eturnal` vs. `coturn` vs. `STUNner` vs. Cloudflare TURN & `iroh-relay`

| Dimension                    | `eturnal` (`v1.12.3`)                              | `coturn` (C)                                      | `STUNner` (Go / K8s)                | Cloudflare TURN / `iroh-relay`                    |
| ---------------------------- | -------------------------------------------------- | ------------------------------------------------- | ----------------------------------- | ------------------------------------------------- |
| **Language / Memory Safety** | **Erlang/OTP (BEAM)** (memory-safe)                | C (manual memory; historical CVE surface)         | Go (memory-safe)                    | Managed edge / Rust (`iroh-relay`)                |
| **License**                  | `Apache-2.0`                                       | `BSD-3-Clause`                                    | `Apache-2.0`                        | Managed service / `Apache-2.0 OR MIT`             |
| **Config & Ops**             | Single YAML (`/etc/eturnal.yml`) + `eturnalctl`    | Large flat `turnserver.conf` + optional SQL/Redis | Kubernetes Gateway API CRDs         | Zero-ops edge (Cloudflare) / single Rust binary   |
| **SSRF Defaults**            | **`blacklist_peers: recommended` ON by default**   | Must explicitly configure `denied-peer-ip`        | K8s network policy / Gateway routes | Edge-isolated / non-TURN relay                    |
| **Transports**               | UDP, TCP, TLS, `transport: auto` (**no DTLS yet**) | UDP, TCP, TLS, **DTLS**                           | UDP, TCP, TLS, DTLS                 | Anycast UDP/TCP/TLS (CF); HTTPS/WS (`iroh-relay`) |
| **Telemetry**                | Native `mod_stats_prometheus`                      | Built-in Prometheus (newer builds)                | Native Prometheus + K8s             | Cloudflare Analytics / Rust metrics               |

---

## 4. Verified Failure Modes & Operational Gotchas (2025–2026)

Auditing [`processone/eturnal/issues`](https://github.com/processone/eturnal/issues) and downstream container deployments highlights six concrete caveats before deploying `eturnal` in Fleet or homelab:

1. **Debian 13 / High-`RLIMIT_NOFILE` `>2 GB` Startup RAM Spike (`#97`, Sep 2025)**: On Debian 13 and container runtimes with very high default open-file limits, `eturnal 1.12.x` can preallocate **>2 GB RAM at launch** due to Erlang/OTP's port-table sizing unless `LimitNOFILE` / `ERL_MAX_PORTS` is explicitly bounded.
2. **Slow `eturnalctl status` Container Healthchecks (`#90`, Apr 2025)**: Invoking `eturnalctl status` spawns a short-lived BEAM node to query the daemon, which can time out under CPU throttling and mark Docker/Kubernetes containers unhealthy (compare Nextcloud AIO `aio-talk` Alpine 3.24 crash-loop reports in [`nextcloud/all-in-one#8437`](https://github.com/nextcloud/all-in-one/issues/8437)).
3. **No DTLS (`#5`), UDP PROXY Protocol (`#59`), or HMAC-SHA256 Auth (`#78`)**: Applications requiring DTLS-over-UDP TURN or L4 UDP proxy-protocol preservation must still use `coturn` or `STUNner`, and TURN REST auth currently uses HMAC-SHA1 only.
4. **Static Numeric Username Collision (`#105`) & Missing `secret_file` (`#100`)**: Purely numeric static usernames can be misparsed as TURN REST expiry timestamps, and secrets currently require YAML/env injection rather than native `secret_file` loading.
5. **External IP Autodetection Side Effect in Docker**: By default, the official container entrypoint queries `STUN_SERVICE="stun.conversations.im 3478"` at startup to discover its public IPv4/IPv6 unless `STUN_SERVICE=false` and explicit `relay_ipv4_addr`/`relay_ipv6_addr` are configured ([eturnal Changelog](https://eturnal.net/doc/changelog.html)).
6. **Self-Relaying Without NAT Loopback (`#99`)**: Homelab LAN peers behind routers lacking hairpin/NAT loopback cannot self-relay through a LAN-hosted `eturnal` without split-horizon DNS or host-network workarounds.

---

## 5. Concrete Relevance to `id`, Fleet, Super & Homelab

1. **Use `iroh-relay` for Rust P2P (`id`/Fleet), Cloudflare TURN for Public WebRTC, and `eturnal` for Self-Hosted WebRTC**:
   - Keep **`iroh-relay`** for `id` / Fleet Rust QUIC transport (see [BitTorrent Mainline DHT, Pkarr & Iroh](./bittorrent-mainline-dht-mainline-8-dht-700-and-pkarr-81-2025-2026-bep-44-server-mode-dos-limits-pkarr-relay-2-pktap-android-uniffi-and-iroh-170-for-id-and-fleet-2026.md) and [Holochain Kitsune2 WebRTC-to-Iroh Migration](./holochain-06-to-07-and-kitsune2-2025-2026-tx5-webrtc-to-iroh-migration-agent-centric-dht-wasm-zomes-wind-tunnel-and-cal-10-license-vs-iroh-and-willow-for-id-2026.md)).
   - For browser WebRTC workloads (e.g., Matrix/Synapse, Nextcloud Talk, or custom WebRTC media/MoQ fallbacks; compare [Cloudflare MoQ vs. HLS/WebRTC](./cloudflare-moq-draft18-and-moq-rs-vs-hls-webrtc-for-low-latency-streams.md)), prefer **`eturnal` `v1.12.3`** over C `coturn` whenever DTLS is not required, because its BEAM memory safety and default `blacklist_peers: recommended` drastically shrink operational security risk.
2. **Mandatory Fleet/Homelab Deployment Hardening Checklist for `eturnal`**:
   - Explicitly cap `LimitNOFILE` (e.g., `65536`) or `ERL_MAX_PORTS` in systemd/Kubernetes to prevent the `#97` `>2 GB` BEAM startup RAM allocation.
   - Set `STUN_SERVICE=false` with explicit `relay_ipv4_addr` / `relay_ipv6_addr` in containers, enable `mod_stats_prometheus` on an internal interface, use TCP/socket probes instead of `eturnalctl status` for K8s readiness checks, and isolate the TURN pod/VM on a dedicated egress-only network segment.

---

## 6. Related Entries in This Catalog

- [BitTorrent Mainline DHT, `mainline`/`dht` & Pkarr `8.1` + Iroh `1.7.0`](./bittorrent-mainline-dht-mainline-8-dht-700-and-pkarr-81-2025-2026-bep-44-server-mode-dos-limits-pkarr-relay-2-pktap-android-uniffi-and-iroh-170-for-id-and-fleet-2026.md)
- [Cloudflare MoQ Draft-18 & `moq-rs` vs. HLS & WebRTC](./cloudflare-moq-draft18-and-moq-rs-vs-hls-webrtc-for-low-latency-streams.md)
- [Cloudflare Pingora `0.9.0` + `quiche` `0.30.2` Edge Proxy](./cloudflare-pingora-090-plus-quiche-0302-rust-edge-proxy-for-fleet-and-homelab-2026.md)
- [Holochain `0.6`–`0.7` & Kitsune2 `tx5` WebRTC-to-Iroh Migration](./holochain-06-to-07-and-kitsune2-2025-2026-tx5-webrtc-to-iroh-migration-agent-centric-dht-wasm-zomes-wind-tunnel-and-cal-10-license-vs-iroh-and-willow-for-id-2026.md)
- [Delta Chat `v2` Chatmail Relays & WebXDC over Iroh](./delta-chat-v2-248-to-2691-chatmail-relays-and-webxdc-sandboxed-p2p-mini-apps-over-iroh-2026.md)
- [IETF QUIC Multipath (`RFC 10069`) & Rust QUIC Implementations](./draft-ietf-quic-multipath-rfc-10069-and-rust-quic-implementations-2026.md)
- [Arti `1.4`–`2.9` Rust Tor Onion Services & Relay Milestone](./arti-14-to-29-2025-2026-rust-tor-cgo-conflux-onion-services-and-relay-milestone-2026.md)

## 7. Primary Sources

- Official `eturnal` Project — [`processone/eturnal` GitHub (`Apache-2.0`, `v1.12.3`)](https://github.com/processone/eturnal), [eturnal Reference Documentation (Sep 2026)](https://eturnal.net/doc/), [eturnal Changelog (`v1.12.3`)](https://eturnal.net/doc/changelog.html), and [`processone/eturnal` Issue Tracker (`#97`, `#90`, `#99`, `#100`, `#105`, `#5`, `#59`, `#78`)](https://github.com/processone/eturnal/issues).
- Security & Ecosystem References — [Enable Security — TURN Server Security Best Practices (Feb 2026)](https://www.enablesecurity.com/blog/turn-security-best-practices/), [Nextcloud AIO `aio-talk` / `eturnal` Container Issue (`#8437`, Jul 2026)](https://github.com/nextcloud/all-in-one/issues/8437), and [UberLab 7 `eturnal` + Matrix Synapse Deployment Guide](https://lab.uberspace.de/guide_eturnal/).
