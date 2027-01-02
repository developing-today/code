# OpenZiti (`v2.0`–`v2.0.9`): HA Controllers, Dark Management Plane, BrowZer Wasm, `GHSA-5m4x-r6jg-v3wq` & Trade-Offs vs. Tailscale, Nebula, and Iroh (2025–2026)

- **Lane:** Research Library Lane 2 — Decentralization & Protocols (`research-library-lane2-b254-v1`)
- **Last Verified:** 2027-01-02
- **Tracking:** Refs #20785
- **Relevance:** `id` application-embedded zero-trust transport, `fleet` / `homelab` dark services & MCP/AI agent gateways, `launchpad` browser-to-private-app access

## Executive Summary

[OpenZiti](https://github.com/openziti/ziti) (Apache 2.0, created and maintained by [NetFoundry](https://netfoundry.io/openziti/)) is an open-source, programmable zero-trust overlay network designed around **outbound-only "dark" services**, **X.509 mTLS identity**, **libsodium ChaCha20-Poly1305 end-to-end encryption**, and a **multi-hop smart-routing mesh fabric**. Unlike host-level WireGuard meshes (Tailscale, Nebula, NetBird) that primarily connect L3 network interfaces, OpenZiti supports three progressive trust models: network-level gateways, host-level tunnelers (`ziti-edge-tunnel`), and **in-process SDK embedding** where an application opens zero listening ports—not even on `localhost` ([OpenZiti Overview](https://netfoundry.io/docs/openziti/active/intro/), [Go Module `v2.0.9`](https://pkg.go.dev/github.com/openziti/ziti/v2)).

In mid-2026, [OpenZiti v2.0](https://blog.openziti.io/announcing-openziti-v2-0) (June 30, 2026; latest `v2.0.9` published November 17, 2026 per [GitHub Releases](https://github.com/openziti/ziti/releases)) delivered three major architectural shifts: **production-grade distributed HA controllers**, **OIDC/JWT authentication by default** with a new three-tier permissions model (beta), and a **fully dark management plane** where controllers bind their own management APIs over the overlay itself (`ziti edge login --network-identity`). Subsequent `v2.0.x` hardening (including `v2.0.9`) patched critical PKI/CSR boundary bugs—most notably **`GHSA-5m4x-r6jg-v3wq` (High)**, where router CSRs could request arbitrary URI SANs including SPIFFE IDs—and enforced immediate circuit teardown when a tunneler's dial policy is revoked.

## Architecture & Three-Tier Zero-Trust Model

An OpenZiti deployment consists of three core runtime components ([GitHub `openziti/ziti`](https://github.com/openziti/ziti), [NetFoundry Docs](https://netfoundry.io/docs/openziti/active/intro/)):

1. **Controller(s):** Authoritative control plane managing X.509 identities, services, dial/bind policies, posture checks (OS version, MFA, process presence), and network topology. In `v2.0+`, controllers run as a production HA cluster and push a bespoke router data model to edge routers so routers can validate distributed JWT auth without constant polling.
2. **Edge Routers (Mesh Fabric):** Form an encrypted data-plane mesh that continuously measures link latency, throughput, and dynamic cost (expanded beyond the legacy `64K` cap in `v2.0`) to perform smart routing with automatic failover. Public routers act as ingress/egress fabric relays; private ("dark") routers sit inside restricted networks using outbound-only connections.
3. **Endpoints (SDKs, Tunnelers & BrowZer):**
   - **Application-Embedded SDKs (Strongest):** Official Apache 2.0 SDKs ship for **Go, C (`ziti-sdk-c` `1.22.0`), Python, Node.js, Java/Kotlin (`ziti-sdk-jvm`), Swift, and C#**. Traffic is encrypted end-to-end in-process via libsodium (`ChaCha20-Poly1305`) before hitting any socket; no inbound port exists on the host.
   - **Tunnelers (Zero Code Changes):** Native tunnelers (`ziti-tunnel-sdk-c` `v1.23.3`, [GitHub Releases](https://github.com/openziti/ziti-tunnel-sdk-c/releases)) run on Linux, Windows, macOS, iOS, and Android to intercept TCP/UDP traffic transparently for unmodified apps.
   - **BrowZer (Clientless Browser Access):** [OpenZiti BrowZer](https://blog.openziti.io/introducing-openziti-browzer) bootstraps a browser-resident runtime, **Service Worker (ZBSW)**, and **WebAssembly module** after OIDC SSO, performing X.509/mTLS crypto inside the JS/Wasm runtime so plain browsers can reach dark web apps (including HTML5 RDP/SSH gateways like Apache Guacamole) with zero installed agents.

## What Changed in `v2.0`–`v2.0.9` (2026) & Security Advisories

| Milestone / Advisory | Scope & Mechanics | Operational Impact |
| :--- | :--- | :--- |
| **HA Controllers GA (`v2.0`)** | Distributed controller redundancy + bespoke router data-model sync ([v2.0 Announcement](https://blog.openziti.io/announcing-openziti-v2-0)) | Eliminates the single-controller SPOF; requires upgrading controllers before routers (`1.6.x` → `2.0` breaking upgrade boundary) |
| **Dark Management Plane (`v2.0`)** | Controllers bind management APIs over the Ziti overlay; `ziti edge login --network-identity` | Removes the last public/network listening port from the control plane |
| **OIDC/JWT Default & Permissions (`v2.0`)** | JWT auth replaces legacy API/service sessions (deprecated, removal in `v3.0`); JIT OIDC enrollment; 3-tier `Global` / `Entity` / `Entity.Action` RBAC (beta) | Aligns with federated IdPs and breaks away from binary admin/non-admin control |
| **Router Stability (`v2.0`)** | Per-router single-worker goroutine pools for connect events; dynamic smart-routing cost cap raised past `64K` | Fixes goroutine leaks during high router churn |
| **`GHSA-5m4x-r6jg-v3wq` (High, `v2.0.9`)** | Router enrollment/renewal copied CSR-requested URI SANs (including SPIFFE IDs) into signed certs ([GitHub Releases](https://github.com/openziti/ziti/releases)) | A compromised router could impersonate a controller peer (if sharing root CA) or satisfy another identity's token cert-binding; fixed via `ROUTER_CSR_SPIFFE_ID_NOT_ALLOWED` |
| **`GHSA-ccq6-vc5v-4ghh` (Low, `v2.0.9`)** | Controller and router wrote complete service session tokens into structured logs at Info/Error | Exposed half of a credential pair to log aggregation/backups; fixed to log non-credential session IDs |
| **Tunneler Policy & Proxy Removal (`v2.0.9`)** | Revoking dial access immediately closes live tunneler circuits; edge router API proxy removed | Prevents stale authorized circuits after revocation; clients must connect to controller directly or via TLS passthrough LB |

**AI / Agentic Extensions (Vendor-Announced):** In the [v2.0 announcement](https://blog.openziti.io/announcing-openziti-v2-0), NetFoundry also introduced Apache 2.0 projects built atop OpenZiti—**Agora** (agent-to-agent zero-trust networking), **LLM Gateway**, and **MCP Gateway**—so private MCP tool servers and LLMs can run completely dark with per-agent cryptographic identities.

## Failure Modes, Benchmarks & Protocol Trade-Offs

- **TCP-over-Overlay Throughput Penalty vs. Direct UDP:** Unlike WireGuard (Tailscale, Nebula, NetBird) or QUIC (Iroh), OpenZiti carries traffic over **TCP synthesized to port 443** across edge routers. While this guarantees traversal across strict corporate firewalls and CG-NAT without UDP hole-punching, OpenZiti maintainers note on [OpenZiti Discourse](https://openziti.discourse.group/t/ziti-performance-benchmark/640) that when smart routing cannot beat BGP, raw throughput typically lands around **`~25–50%+` of direct internet / tuned WireGuard** (vendor-reported baseline; independent 2026 `v2.0` throughput benchmarks remain scarce).
- **Operational Complexity:** Independent ZTNA evaluations ([FAUN.dev 2026 Comparison](https://faun.dev/toolbox/openziti-vs-perimeter-81/)) highlight a steep initial learning curve (`45/100` ease-of-use vs. `88/100` portability) because operators must model identities, services, dial/bind policies, edge router policies, and PKI/controller upgrades before the first packet flows.
- **No First-Party Rust SDK:** Official SDKs cover Go, C, Python, Node.js, Java/Kotlin, Swift, and C#. Rust applications (`id`, `fleet` daemons) must either bind `ziti-sdk-c` via C FFI or delegate transport to a sidecar/host tunneler.
- **PKI Blast Radius:** `GHSA-5m4x-r6jg-v3wq` underscores the hazard of sharing a single root CA between HA controller peer auth and edge-router enrollment; operators should strictly separate controller cluster PKI from edge enrollment CAs and audit `csr.sans.uri`.

## Comparison: OpenZiti `v2.0` vs. Tailscale, Nebula & Iroh

| Dimension | OpenZiti `v2.0` | Tailscale / Headscale | Slack Nebula `1.12` | Iroh (QUIC P2P) |
| :--- | :--- | :--- | :--- | :--- |
| **Primary Model** | App-embedded / dark-service zero-trust overlay | L3 WireGuard VPN mesh (`tsnet` for Go) | Self-hosted L3 UDP overlay with Lighthouse | Rust P2P QUIC direct + relay transport |
| **Transport** | TCP/443 multi-hop smart-routed fabric + libsodium E2EE | Direct UDP WireGuard + DERP TCP/HTTPS fallback | Direct UDP (Noise + AES/ChaCha20) | Direct UDP QUIC + HTTP/HTTPS relay fallback |
| **Zero Inbound Ports** | Native (services, dark routers & `v2.0` controller) | Via DERP / `tsnet` | Requires reachable Lighthouse UDP | Via Iroh relays + hole-punching |
| **Browser Clientless** | **BrowZer** (Wasm + Service Worker + OIDC) | No native clientless dark-app proxy | No | WebTransport / Wasm (alpha/transport-level) |
| **Rust / Android Fit** | C FFI (`ziti-sdk-c`) or Android tunneler app | Official Android app; Go-centric `tsnet` | Go/mobile apps; no Rust embed SDK | **First-class Rust**, Android/iOS FFI |
| **Control Plane License** | 100% Apache 2.0 (HA Raft in `v2.0`) | Proprietary SaaS (or OSS Headscale) | Open-source (MIT) | Open-source (Apache 2.0 / MIT) |

## Relevance to `developing-today/code` (`id`, `fleet`, `launchpad`, `homelab`)

1. **Do Not Replace Iroh inside `id`:** `id` is Rust-first and needs direct QUIC hole-punching, BLAKE3 verified streaming, and decentralized P2P without an always-on central controller cluster. OpenZiti's lack of a native Rust SDK and its mandatory controller/router fabric make it a poor fit for `id`'s core P2P sync layer.
2. **Strong Fit for Dark `fleet` / `homelab` MCP & Admin Planes:** For exposing private `homelab` or `fleet` admin UIs, MCP tool servers, or internal APIs without public ingress ports or proprietary SaaS lock-in, OpenZiti `v2.0`'s **dark management plane** + **BrowZer** (OIDC + Wasm Service Worker) offers a compelling self-hosted alternative to Cloudflare Tunnels or Tailscale Funnel.
3. **Hardening Checklist if Adopted:** Pin `>= v2.0.9` to capture `GHSA-5m4x-r6jg-v3wq` and `GHSA-ccq6-vc5v-4ghh`, isolate HA controller peer CAs from router enrollment CAs, prefer OIDC/JWT auth over deprecated legacy API sessions, and benchmark TCP-over-fabric latency against WireGuard/Tailscale before carrying latency-sensitive media or storage replication.

## Related Catalog Entries

- [Tailscale 1.90–1.104 (Peer Relays GA, DERP, `tsnet`, vs. Headscale & Iroh Relays)](./tailscale-190-to-1104-2025-2026-peer-relays-ga-derp-tsnet-ts-2026-013-vs-headscale-030-and-iroh-relays-for-fleet-and-id-2026.md)
- [Slack Nebula 1.9.7–1.12.0 (TUN UDP Offloads, FIPS 140-3 & Post-Quantum ML-KEM)](./slack-nebula-197-to-1120-tun-udp-offloads-fips140-3-and-dec-2026-pq-mlkem-2026.md)
- [ZeroTier 1.16 (MPL-2 Controller Split, VL1/VL2 Relays & Central Breach vs. Tailscale/Nebula)](./zerotier-116-2025-2026-mpl2-controller-license-split-vl1-vl2-network-relays-dec-2026-central-breach-and-ztnet-ssrf-vs-tailscale-headscale-netbird-and-nebula-for-fleet-2026.md)
- [SPIFFE & SPIRE 1.13–1.15.2 (ML-DSA, X25519MLKEM768 PQ SVIDs & OPA Partial Eval)](./spiffe-and-spire-113-to-1152-2025-2026-ml-dsa-x25519mlkem768-pq-svids-opa-partial-eval-http-challenge-ssrf-and-vs-wimse-ucan-dpop-for-id-and-fleet-2026.md)
- [Yggdrasil 0.5.15 (Ironwood IPv6 Mesh Routing, QUIC SNI & Security Hardening)](./yggdrasil-0515-ironwood-ipv6-mesh-routing-quic-sni-and-security-hardening-2026.md)
- [ThreeFold Mycelium 0.6–0.7.10 (Babel IPv6 `400::/7` Overlay vs. Yggdrasil, Iroh, Tailscale & Nebula)](./threefold-mycelium-06-to-0710-babel-ipv6-400-overlay-private-psk-vsock-message-bus-and-socks5-vs-yggdrasil-iroh-tailscale-nebula-2026.md)
