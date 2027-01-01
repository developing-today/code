# `n0-computer/dumbpipe`, `pigeons` (`iroh-pigeons`), and `iroh-ssh` (2025–2026) — Iroh QUIC P2P Socket & SSH Tunneling, Endpoint Tickets, Custom ALPNs, and Zero-VPN Access for `id`, Fleet, and Homelab

- **Catalog Lane**: `decentralization-and-protocols` (Research Library Lane 2)
- **Status**: Completed (`2026-12-31`)
- **Refresh Cadence**: Semi-annual (next refresh: `2027-06-30`)
- **Tracking**: `Refs #20785`
- **Primary Targets**: `id` (peer-to-peer remote diagnostics, Unix-socket & custom-ALPN debugging), `Fleet` / `Launchpad` (zero-VPN SSH access to edge nodes behind CGNAT/corporate firewalls without exposing port 22), Homelab (Threadripper cluster & remote node administration without static IPs or public bastions)

---

## 1. Executive Summary

One of the sharpest operational wins of **Iroh (`1.0` series)** is turning peer-to-peer QUIC NAT traversal (Ed25519 Endpoint IDs + TLS 1.3 + QUIC address discovery + HTTPS/WebSocket relay fallback) into drop-in Unix plumbing that replaces `netcat`, reverse SSH tunnels, and bastion hosts. Three closely related Rust tools define this ecosystem as of **December 2026**:

1. **`n0-computer/dumbpipe` (`v0.40.4`, MIT / Apache-2.0)**: Number 0's `netcat`-inspired P2P pipe (`cargo install dumbpipe` / `brew install dumbpipe`) forwarding `stdio`, multiplexed local TCP ports (`listen-tcp`/`connect-tcp`), Unix domain sockets (`listen-unix`/`connect-unix`), and cross-type bridges (`listen-unix` → `connect-tcp`), plus an expert `--custom-alpn` mode for speaking raw bytes to any existing Iroh service ([`n0-computer/dumbpipe`](https://github.com/n0-computer/dumbpipe)).
2. **`n0-computer/pigeons` / crate `iroh-pigeons` ([`pigeons.computer`](https://pigeons.computer/), Apache-2.0 / MIT, 2026)**: Number 0's official SSH-over-Iroh successor to `dumbpipe` ("the next thing after dumbpipe" — Brendan O'Brien, Dec 30, 2026). Splits roles into a persistent server **roost** (`pigeons roost` / `pigeons service install` on Linux `systemd`, macOS `launchd`, and Windows `SCM`) and an SSH `ProxyCommand` client (`pigeons add` → `pigeons fly --stdio`), letting developers run unmodified `ssh user@my-server` with zero VPN or port forwarding—and also ships as an embeddable Rust crate (`cargo add iroh-pigeons`) ([`n0-computer/pigeons`](https://github.com/n0-computer/pigeons); [Brendan O'Brien transcript, Dec 30, 2026](https://sozai.app/transcript/brendan-obrien-iroh-syncing-terabytes-peer-to-peer/)).
3. **`rustonbsd/iroh-ssh` (`v0.2.12`, MIT)**: The community forerunner that pioneered the SSH `ProxyCommand`-over-Iroh pattern (`iroh-ssh server --persist`, `iroh-ssh user@<ENDPOINT_ID>`, `.ssh/iroh_ssh_ed25519` persistent keys, Linux & Windows service mode) and inspired `pigeons`'s architecture ([`rustonbsd/iroh-ssh`](https://github.com/rustonbsd/iroh-ssh)).

For **`id`**, **`Fleet`**, and **Homelab**, these tools solve two distinct problems: (a) **ephemeral, zero-config debugging & socket bridging** (`dumbpipe`), and (b) **always-on, key-addressed SSH without a VPN control plane** (`pigeons` / `iroh-pigeons`), while exposing a critical real-world operational hazard—consumer ISP security filters blocking `dns.iroh.link` and regional n0 relays—that makes self-hosted relay pinning mandatory for production reliability.

---

## 2. Architecture & Feature Comparison

| Dimension                      | `n0-computer/dumbpipe` (`v0.40.4`)                                                                                | `n0-computer/pigeons` (`iroh-pigeons`)                                                                                             | `rustonbsd/iroh-ssh` (`v0.2.12`)                                                 |
| :----------------------------- | :---------------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------- |
| **Primary Role**               | General-purpose P2P `netcat` (`stdio`, TCP, Unix sockets, raw ALPN)                                               | Production SSH-over-Iroh (`roost` + `fly --stdio` + `ProxyCommand`)                                                                | Community SSH-over-Iroh wrapper (`server` + `proxy` + `ProxyCommand`)            |
| **License**                    | MIT / Apache-2.0                                                                                                  | Dual Apache-2.0 / MIT (`N0, INC.` 2026)                                                                                            | MIT                                                                              |
| **Identity Persistence**       | Ephemeral by default; persistent via `IROH_SECRET` env var                                                        | Persistent by default (`~/.ssh/pigeons_ed25519`); `--ephemeral` opt-in                                                             | Ephemeral by default; `--persist` creates `.ssh/iroh_ssh_ed25519`                |
| **Addressing UX**              | Full ticket (`endpoint...` encoding ID + relay/addrs) or identity-only ticket                                     | 64-hex Ed25519 Endpoint ID mapped via `pigeons add` to `~/.ssh/config` `Host`                                                      | `iroh-ssh user@<64-hex-endpoint-id>`                                             |
| **Transport & Multiplexing**   | Iroh QUIC + TLS 1.3; `listen-tcp` / `connect-tcp` multiplexes arbitrary connections as separate local TCP streams | Iroh QUIC + TLS 1.3 (`pigeons fly --stdio` for `ProxyCommand`, or `pigeons fly <ID>` binding local port)                           | Iroh QUIC + TLS 1.3 proxying to local `sshd` (default port `22` or `--ssh-port`) |
| **Service Daemon Support**     | Foreground CLI (bring your own `systemd`/`launchd`)                                                               | Built-in `pigeons service install` (**Linux `systemd`**, **macOS `launchd`**, **Windows `SCM`**)                                   | `iroh-ssh service install` (Linux & Windows; macOS listed on roadmap)            |
| **Embeddable Rust Crate**      | CLI-oriented reference tool                                                                                       | Yes: `cargo add iroh-pigeons` (library + `pigeons` CLI)                                                                            | CLI binary (`cargo install iroh-ssh`)                                            |
| **Custom ALPN / Raw Protocol** | Yes: `--custom-alpn utf8:/iroh-bytes/2` (or hex); disables dumbpipe's own handshake                               | Fixed SSH tunneling protocol                                                                                                       | Fixed SSH tunneling protocol                                                     |
| **Telemetry**                  | None                                                                                                              | Opt-in interactive prompt (`telemetry_enabled = true` in user or `/etc/pigeons/config.toml`); pushes 1-min Iroh counters over Iroh | None                                                                             |

_Sources: [`n0-computer/dumbpipe`](https://github.com/n0-computer/dumbpipe), [`n0-computer/dumbpipe/src/main.rs`](https://github.com/n0-computer/dumbpipe/blob/main/src/main.rs), [`n0-computer/pigeons`](https://github.com/n0-computer/pigeons), [`pigeons.computer`](https://pigeons.computer/), [`rustonbsd/iroh-ssh`](https://github.com/rustonbsd/iroh-ssh)._

---

## 3. Protocol Mechanics, Security Model & Real-World Failure Modes

### 3.1 QUIC + Ed25519 Endpoint Authentication (Zero-MITM Transport)

All three tools inherit Iroh's core transport guarantees:

- **Public-Key Addressing**: A peer is addressed by its 256-bit Ed25519 `EndpointId`, which is verified directly inside the QUIC/TLS 1.3 handshake. Even when traffic falls back through an HTTPS/WebSocket relay (for example, on corporate networks that block UDP outright), the relay only forwards opaque QUIC packets and cannot MITM the stream ([Iroh 1.0 HN discussion](https://news.ycombinator.com/item?id=48542480)).
- **No STUN Dependency**: Since `iroh 0.90` (June 2025), Iroh dropped STUN from `iroh-relay` in favor of **QUIC address discovery**, simplifying NAT traversal and relay deployment ([iroh v0.90 blog](https://www.iroh.computer/blog/iroh-0-90-the-canary-series)).
- **Layered Security Boundary ("The Pigeon Carries the Letter")**: Both `pigeons` and `iroh-ssh` explicitly warn that **anyone holding the Endpoint ID can reach the local SSH port**. Because Endpoint IDs are discovery capabilities—not authorization tokens—SSH itself (public-key auth, SSH certificates, `AllowUsers`, disabling password auth) remains the sole access-control boundary. Likewise, `dumbpipe listen-tcp --host localhost:3000` exposes an unauthenticated local HTTP/DB/Zellij socket to anyone who obtains the ticket; `dumbpipe` provides transport confidentiality, not application-layer AuthZ.

### 3.2 `dumbpipe` Cross-Socket Bridging & Custom ALPNs

Two `dumbpipe` primitives punch well above basic port forwarding:

- **Mixed-Transport Bridging**: Listeners and connectors are decoupled. A remote host can expose a Unix domain socket (`dumbpipe listen-unix --socket-path /var/run/my-app.sock` or a Zellij session socket) while a local client consumes it as a TCP port (`dumbpipe connect-tcp --addr 127.0.0.1:8080 <ticket>`) or another Unix socket (`connect-unix`).
- **Raw Iroh Service Probing (`--custom-alpn`)**: Passing `--custom-alpn utf8:/iroh-bytes/2` (or hex bytes) suppresses `dumbpipe`'s internal handshake on both sides and pipes raw bytes over a single QUIC bidirectional stream using that exact ALPN—turning `dumbpipe` into a universal CLI debugger for `iroh-blobs`, `iroh-gossip`, or custom `id` protocols ([`dumbpipe/src/main.rs`](https://github.com/n0-computer/dumbpipe/blob/main/src/main.rs)).

### 3.3 Failure Modes & Operational Pitfalls

1. **ISP "Security Shield" Filtering of `n0` Infrastructure ([`dumbpipe` Issue #60](https://github.com/n0-computer/dumbpipe/issues/60))**: A documented field report on `dumbpipe 0.40.1` showed Charter/Spectrum Security Shield (CUJO) intercepting `dns.iroh.link` (returning an HTTP `302` to `block.charter-prod.hosted.cujo.io` and cutting TLS) and blocking `usw1-1.relay.n0.iroh.link`. Listeners logged `Failed to publish to pkarr ... received corrupt message of type InvalidContentType`, and clients holding **identity-only tickets** hung indefinitely.
   - **Mitigation**: Pin reachable or self-hosted relays (`--relay https://...`, PR `#121`) and distribute **full tickets** embedding the relay URL so clients bypass pkarr/DNS discovery entirely.
2. **Double Congestion Control & Head-of-Line Effects**: Running TCP-based SSH (or `listen-tcp`) over a QUIC stream layers SSH's flow control on top of QUIC's congestion controller. While QUIC handles packet loss and connection migration (e.g., Wi-Fi → cellular) far better than raw TCP, high-loss links can still exhibit TCP-over-QUIC bufferbloat if local socket buffers are oversized.
3. **Public Relay Rate Limits & Telemetry Leakage**: Number 0's public relays are rate-limited; bulk `scp`/`rsync` or `ffmpeg` streaming over relayed connections requires self-hosted `iroh-relay` nodes. In `pigeons`, enabling `telemetry_enabled = true` sends 1-minute counters over an Iroh connection—exposing the sender's `EndpointId` to n0's collector, which may conflict with privacy-sensitive Fleet/Homelab deployments unless explicitly left `false` in `/etc/pigeons/config.toml`.
4. **No Built-In Fleet Key Revocation**: As n0 engineers noted on Hacker News, Iroh intentionally has no central fleet management or key revocation plane—revoking a compromised laptop requires revoking its SSH key/certificate on target hosts (or adding an allowlist check at the `roost` / `Endpoint` accept layer).

---

## 4. Cross-Platform, Wasm & Android Implications

- **Desktop & Server (`systemd` / `launchd` / `SCM`)**: `pigeons` ships first-class OS service installers across Linux, macOS, and Windows, and community reports confirm `pigeons` runs even on **illumos** ([illumos.cafe Mastodon, Oct 22, 2026](https://mastodon.illumos.cafe/@zolaris/117487180315301431)).
- **Android & Browser/Wasm**: Because `iroh` itself compiles to Rust/Kotlin/Swift/JS (with WebSocket/WebTransport relay fallback when raw UDP is unavailable in browsers), embedding **`iroh-pigeons`** or a `dumbpipe`-style stream forwarder inside an Android app or `id` companion binary enables zero-VPN SSH/socket access from mobile devices on CGNAT carrier networks without requiring an Android `VpnService` (avoiding the single-active-VPN-slot limitation of Tailscale/WireGuard!).

---

## 5. Concrete Relevance to Our Projects (`id`, `Fleet`, `Launchpad`, Homelab)

1. **Zero-VPN Homelab & Threadripper Cluster Access**: Deploying `pigeons service install` (with `telemetry_enabled = false` in `/etc/pigeons/config.toml` and SSH certificate/key-only auth) gives instant, NAT-proof `ssh` to homelab nodes, Apple Silicon build boxes, and remote edge devices without maintaining a VPN mesh or exposing port 22.
2. **Self-Hosted Relay Pinning for `Fleet` & `Launchpad`**: Never rely solely on `dns.iroh.link` or public n0 relays for unattended `Fleet` nodes—ISP filters (CUJO/Spectrum) and corporate proxies can silently blackhole `pkarr` publishing. Run a self-hosted `iroh-relay` on our own domain and pin it in full tickets / `Endpoint` config.
3. **Embedding `iroh-pigeons` / Custom-ALPN `dumbpipe` in `id`**:
   - Use `dumbpipe --custom-alpn` in developer workflows and CI smoke tests to poke `id`'s Iroh endpoints directly from the shell without writing bespoke Rust test clients.
   - Because `iroh-pigeons` is dual-licensed Apache-2.0/MIT and embeddable as a crate, `Fleet` agents can optionally expose an authenticated, allowlist-gated administrative tunnel (checking the peer's `EndpointId` against an authorized Ed25519 key set _before_ proxying to local `sshd` or Unix admin sockets—closing the "anyone with the Endpoint ID can reach port 22" gap!).

---

## 6. Verification Status & Epistemic Boundaries

- **Verified Facts**: `dumbpipe v0.40.4` CLI modes (`listen-tcp`, `connect-tcp`, `listen-unix`, `connect-unix`, `--custom-alpn`, `IROH_SECRET`), Issue `#60` CUJO/Spectrum `dns.iroh.link` blocking and `#121` `--relay` workaround, `n0-computer/pigeons` (`iroh-pigeons` crate, `roost`/`fly --stdio`/`add`/`service install`, `~/.ssh/pigeons_ed25519`, opt-in telemetry in `/etc/pigeons/config.toml`, dual Apache-2.0/MIT license), and `rustonbsd/iroh-ssh v0.2.12` (MIT, `.ssh/iroh_ssh_ed25519`, `ProxyCommand`) are all directly verified from primary GitHub repositories and official websites.
- **Open Gaps / Future Refresh**: Benchmark raw throughput and latency of `pigeons` / `dumbpipe` over direct QUIC vs. relayed HTTPS/WebSocket vs. WireGuard/Tailscale SSH on high-packet-loss cellular links; track whether `iroh-pigeons` adds native `EndpointId` allowlisting at the `roost` accept layer.

---

## 7. Cross-References & Primary Citations

### Related Research Library Articles

- [IETF QUIC NAT Traversal (`n0` Draft-01, Dec 2026), QUIC Address Discovery & Multipath qlog for Iroh/`noq`](./ietf-quic-nat-traversal-n0-draft-01-dec-2026-quic-address-discovery-draft-01-and-multipath-qlog-for-iroh-noq-id-and-fleet-2026.md)
- [HTTP/3 MASQUE (RFC 9298 / RFC 9484) QUIC Proxy vs. Iroh Relays (2026)](./http3-masque-rfc9298-rfc9484-quic-proxy-vs-iroh-relays-2026.md)
- [BitTorrent Mainline DHT (`mainline 8` / `dht 7.0.0`) & `pkarr 8.1` (2025–2026) and Iroh](./bittorrent-mainline-dht-mainline-8-dht-700-and-pkarr-81-2025-2026-bep-44-server-mode-dos-limits-pkarr-relay-2-pktap-android-uniffi-and-iroh-170-for-id-and-fleet-2026.md)
- [IETF `qlog` Draft-16 (Dec 2026) & Iroh/`noq`/`quiche` Telemetry](./ietf-qlog-draft-16-dec-2026-main-schema-quic-h3-events-json-seq-cddl-uri-versioning-and-iroh-noq-quiche-telemetry-for-id-and-fleet-2026.md)
- [Hickory DNS `0.26.0`–`0.26.4` (Dec 2026): DoQ, DoH3, Android DNS & Cloudflare H3 for Iroh/`id`](./hickory-dns-0260-to-0264-dec-2026-doq-doh3-rfc9539-android-dns-cloudflare-h3-grease-and-dnssec-cve-hardening-for-iroh-id-and-fleet-2026.md)
- [Arti 2.9 Onion Services & CGO vs. Veilid and Iroh Relays for `id` (Starter)](./arti-29-onion-services-and-cgo-vs-veilid-and-iroh-relays-for-id-starter.md)

### Primary External Sources

- [`n0-computer/dumbpipe` (GitHub — README, `v0.40.4`, TCP/Unix/ALPN examples)](https://github.com/n0-computer/dumbpipe)
- [`n0-computer/dumbpipe/src/main.rs` (`IROH_SECRET` & `--custom-alpn` implementation notes)](https://github.com/n0-computer/dumbpipe/blob/main/src/main.rs)
- [`n0-computer/dumbpipe` Issue #60 (ISP CUJO filter blocking `dns.iroh.link` & `--relay` PR #121 field report)](https://github.com/n0-computer/dumbpipe/issues/60)
- [`n0-computer/pigeons` (GitHub — `iroh-pigeons` crate, `roost`/`fly`/`service install`, telemetry & license)](https://github.com/n0-computer/pigeons)
- [`pigeons.computer` (Official Pigeons product & security documentation)](https://pigeons.computer/)
- [`rustonbsd/iroh-ssh` (GitHub — `v0.2.12`, SSH `ProxyCommand` over Iroh)](https://github.com/rustonbsd/iroh-ssh)
- [Iroh v0.90 — The Canary Series (QUIC address discovery replacing STUN, Jun 27, 2025)](https://www.iroh.computer/blog/iroh-0-90-the-canary-series)
- [Brendan O'Brien — Iroh: syncing terabytes of data, peer-to-peer (Dec 30, 2026)](https://sozai.app/transcript/brendan-obrien-iroh-syncing-terabytes-peer-to-peer/)
