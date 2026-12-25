---
slug: headscale-custom-derp-vs-tailscale-peer-relays
title: "Self-Hosted Headscale + Custom DERP vs. Tailscale Peer Relays for Homelab & fleet"
category: protocols-standards
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-25"
next_refresh_at: "2027-03-25"
related_items:
  - tailscale-peer-relays-ga-derp-nat-traversal-2026.md
  - p2p-nat-traversal-hole-punching-derp-iroh-relays.md
  - masque-connect-ip-rfc9484-mesh-tunneling.md
---

# Self-Hosted `Headscale` + Custom DERP vs. Tailscale Peer Relays for Homelab & `fleet`

- **Tracking**: `Refs #20785`
- **Related Catalog Items**:
  - [Tailscale Peer Relays (GA Feb 2026): Self-Hosted High-Throughput WireGuard Relays Against Symmetric & CGNAT](./tailscale-peer-relays-ga-derp-nat-traversal-2026.md)
  - [P2P NAT Traversal, QUIC Hole Punching & Stateless Relays (Tailscale DERP & Iroh Relay)](./p2p-nat-traversal-hole-punching-derp-iroh-relays.md)
  - [MASQUE `CONNECT-IP` (`RFC 9484`) Mesh Tunneling](./masque-connect-ip-rfc9484-mesh-tunneling.md)

## 1. Executive Summary & Epistemic Classification

The original framing of **"Headscale + custom DERP vs. Tailscale Peer Relays"** changed materially in mid-2026: **Headscale closed issue `#2841` and shipped Tailscale Peer Relay support in `v0.29.0` (May 2026)** via `tailscale.com/cap/relay` policy grants, meaning self-hosted Headscale operators no longer have to choose between sovereignty and UDP peer relays ([Headscale Issue #2841](https://github.com/juanfont/headscale/issues/2841)). Meanwhile, **Tailscale Peer Relays reached GA on February 18, 2026** across all plans (including the free Personal plan), adding vertical throughput scaling and static load-balanced endpoints ([Tailscale Peer Relays GA Blog](https://tailscale.com/blog/peer-relays-ga)). The real architectural decision for our homelab Threadripper cluster and `fleet` nodes is therefore **control-plane sovereignty vs. ongoing security/upgrade maintenance**—especially given Headscale's active 2026 security cadence (`v0.29.6`–`v0.29.9`) and breaking **`v0.30.0-alpha.1`** migration—and **when custom `cmd/derper` is still necessary** (TCP/443-only restrictive firewalls where UDP peer relays cannot connect).

| Epistemic Tier | Statements Grounded in This Review |
| :------------- | :--------------------------------- |
| **Verified Facts** | **Tailscale Peer Relays** reached GA on Feb 18, 2026 on all plans including free Personal, adding vertical scaling, static endpoints behind load balancers, and improved auditability ([Tailscale Blog](https://tailscale.com/blog/peer-relays-ga)). Tailscale's official DERP documentation (validated Jan 21, 2026) recommends Peer Relays over custom `cmd/derper` servers for throughput/latency, noting custom DERP servers do not support device sharing/cross-tailnet features and miss some control-plane optimizations ([Tailscale DERP Docs](https://tailscale.com/docs/reference/derp-servers)). **Headscale** closed `#2841` (`[Feature] Track for supporting Tailscale Peer Relays`) as completed on May 13, 2026 (`v0.29.0` milestone) using grant capabilities (`tailscale.com/cap/relay`), with maintainer `@kradalby` noting initial `nodeAttr` limitations ([Headscale #2841](https://github.com/juanfont/headscale/issues/2841)). Headscale shipped **`v0.29.9`** (Dec 2026, Go 1.27.5 + ML-DSA-44/65/87 OIDC ID tokens), security releases **`v0.29.6`** (eMudhra `CVE-2026-111943`) and **`v0.29.7`** (12 `oss-scanner` findings + Tailscale `v1.104.4` SSH fixes), **`v0.29.8`** (per-peer capability versions for Tailscale `v1.106+` hybrid WireGuard handshakes), and **`v0.30.0-alpha.1`** (Tailscale API compatibility for Terraform/Kubernetes operator, `headscale generate nixos-options`, `headscale check derp-map`, irreversible DB migration from `0.29.x`, and breaking CLI/gRPC removal) ([Headscale Releases](https://github.com/juanfont/headscale/releases)). |
| **Vendor / Community Claims** | Tailscale states Peer Relays achieve throughput "much closer to a true mesh" and can replace subnet routers in restricted VPCs while preserving Tailscale SSH and MagicDNS ([Tailscale Blog](https://tailscale.com/blog/peer-relays-ga)). Community/Headscale contributors highlight Peer Relays as far easier to deploy in homelabs without static IPs or behind shallow NATs than standalone `cmd/derper` ([Headscale #2841](https://github.com/juanfont/headscale/issues/2841)). |
| **Speculation & Open Questions** | Whether Headscale `v0.30.0` GA will achieve full parity with Tailscale's static-endpoint load-balanced Peer Relay features and `nodeAttr` semantics without regressions remains to be validated once `v0.30` exits alpha. Exact throughput delta between a NixOS-hosted `cmd/derper` over TCP/443 vs. a WireGuard UDP Peer Relay on our Threadripper cluster should be benchmarked locally with `iperf3`. |

## 2. Architecture, Protocol Mechanics & Relay Hierarchy

### 2.1 How DERP Differs from Peer Relays on the Wire

Both DERP and Peer Relays preserve **end-to-end WireGuard encryption**—neither relay holds device private keys or can decrypt traffic ([Tailscale DERP Docs](https://tailscale.com/docs/reference/derp-servers)). Their transport mechanics, however, differ sharply:

1. **Direct P2P (Tier 1)**: Simultaneous UDP hole punching coordinated via STUN/DISCO; zero relay hops, maximum throughput.
2. **Tailscale Peer Relay (Tier 2)**: A designated tailnet node forwards encrypted WireGuard packets over **UDP** (configured with a forwarded/open UDP port or static load-balancer endpoint). Because it avoids TCP-over-TCP encapsulation, it eliminates TCP meltdowns and scales vertically to near-mesh throughput.
3. **DERP / Custom `cmd/derper` (Tier 3)**: Relays both **DISCO** discovery packets and encrypted WireGuard packets over **HTTPS/TCP 443** (dual-stack IPv4/IPv6). Essential as the bootstrap signaling channel and as the last-resort fallback when UDP is completely blocked by corporate firewalls, but suffers TCP-over-TCP head-of-line blocking under packet loss.

### 2.2 Three-Way Deployment Comparison (Late 2026)

| Dimension | **Tailscale SaaS + Peer Relays (Free Personal)** | **Self-Hosted `Headscale v0.29.9+` + Peer Relays** | **Self-Hosted `Headscale` + Custom `cmd/derper`** |
| :-------- | :----------------------------------------------- | :------------------------------------------------- | :------------------------------------------------ |
| **Control-Plane Sovereignty** | Managed by Tailscale Inc. (SaaS coordination + global DERP map) | **Full sovereignty** (self-hosted on NixOS; SQLite/Postgres + OIDC) | **Full sovereignty** (including zero reliance on Tailscale public DERPs) |
| **Relay Data-Plane Protocol** | UDP Peer Relay (Tier 2) + Tailscale global DERP fallback (Tier 3) | UDP Peer Relay via `tailscale.com/cap/relay` grants + optional public/embedded DERP | TCP/443 HTTPS DERP (`cmd/derper`) |
| **Operational & Security Burden** | **Lowest**: Tailscale patches coordination plane, DERPs, and client compat | **Medium–High**: Must track rapid security releases (`v0.29.6`–`v0.29.9`), client floor (`v1.80+`/`v1.106+`), and `v0.30` irreversible migration | **Highest**: Headscale ops **plus** TLS cert renewal, STUN/UDP 3478 + TCP 443 exposure, and `cmd/derper` binary patching |
| **Firewall Traversal (UDP Blocked)** | Automatic fallback to global Tailscale DERPs (TCP/443) | Needs embedded DERP, Tailscale public DERP map, or custom `cmd/derper` for TCP/443 fallback | **Best sovereign fallback** for strict UDP-blocked corporate networks |
| **Cross-Tailnet & Ecosystem Tooling** | Full device sharing, Terraform, K8s operator, Tailnet Lock | `v0.29.x` lacks native Tailscale API; **`v0.30.0-alpha.1`** adds Tailscale API (Terraform + K8s operator) and `generate nixos-options` | Custom DERP disables cross-tailnet device sharing; loses Tailscale control-plane DERP optimizations |

## 3. Operational Trade-Offs & 2026 Failure Modes

1. **Headscale Control-Plane Security & Client-Version Churn**: Running Headscale in production is no longer "set and forget." In H2 2026 alone, operators had to apply `v0.29.2` (fixing `/ts2021` WebSocket GET for JS/Wasm clients and policy-lock reconnect storms on relay policies), `v0.29.6` (eMudhra CA revocation `CVE-2026-111943`), `v0.29.7` (12 `oss-scanner` DoS/auth fixes + `tailscaled v1.104.4` Tailworm SSH fixes), and `v0.29.8` (fixing per-peer capability versions that broke `v1.106+` clients talking to older peers) ([Headscale Releases](https://github.com/juanfont/headscale/releases)).
2. **Headscale `v0.30` Upgrade Cliff**: `v0.30.0-alpha.1` brings major wins (native Tailscale API compatibility, OAuth clients, `tailscale cert`/`serve`, and `headscale generate nixos-options`), **but** enforces an irreversible database migration from `0.29.x`, rejects unknown YAML keys on startup, drops gRPC, rewrites the entire CLI, and requires Tailscale clients `>= v1.86.0`. Automating backups and running `headscale check all` before upgrading is mandatory.
3. **Custom DERP Operational Traps**: Tailscale explicitly warns that custom `cmd/derper` servers cannot debug payloads (traffic is WireGuard-encrypted), break cross-tailnet device sharing, and require maintaining a public IP/TLS cert + STUN port. If a custom DERP is added while the coordination server is unreachable, clients will not learn about it until coordination resumes ([Tailscale DERP Docs](https://tailscale.com/docs/reference/derp-servers)).
4. **Peer Relay Asymmetric Upload & Single-Port Ceiling**: A homelab Peer Relay requires one forwarded UDP port and is bounded by residential ISP upload bandwidth. Placing a Peer Relay on a cheap symmetric-bandwidth VPS (or dual-homing behind a static cloud load balancer) avoids residential uplink saturation.
5. **Android & Wasm Client Compatibility**: Headscale `v0.29.4`–`v0.29.5` fixed Android device-list crashes caused by self-peer inclusion (`#3459`) and stale deleted peers (`#3492`), while `v0.29.2` fixed `/ts2021` WebSocket GET so Tailscale JS/Wasm control clients can connect (`#3359`). Running outdated Headscale `< v0.29.5` breaks mobile and browser Wasm nodes.

## 4. Decision Framework: Which Stack for Homelab & `fleet`?

- **Use Tailscale Free Personal + Self-Hosted Peer Relays** when you want **zero control-plane maintenance** for personal homelab access (Threadripper cluster, laptops, Android phones) while eliminating public DERP bottlenecks via your own UDP Peer Relay.
- **Use Self-Hosted `Headscale v0.29.9` (targeting `v0.30` GA) + Peer Relays (+ Embedded/Public DERP Fallback)** when **control-plane sovereignty**, self-hosted OIDC (including ML-DSA post-quantum tokens in `v0.29.9`), and NixOS declarative IaC (`headscale generate nixos-options` in `v0.30`) are hard requirements for `fleet` infrastructure—avoiding standalone `cmd/derper` unless you need air-gapped or zero-third-party TCP/443 fallback.
- **Add Standalone Custom `cmd/derper`** *only* if `fleet` nodes must traverse strict UDP-blocked corporate networks **without** touching Tailscale Inc.'s public DERP map for DISCO/TCP-443 fallback.

## 5. Concrete Relevance to `id`, Roc, Launchpad, Super & Fleet

- **`id`**: Keep `id`'s application-layer P2P transport independent of the underlay VPN (using **Iroh** over `quinn-rs` + stateless Iroh relays), so `id` nodes work seamlessly whether the underlying host network is Tailscale Peer Relays, Headscale, or bare internet.
- **Roc**: Encode mesh-policy grant rules (`src`, `dst`, `tailscale.com/cap/relay` capability checks) and DERP-map validation as pure Roc configuration generators/validators that emit verified HuJSON policy files for both Tailscale SaaS and Headscale `v0.29+` / `v0.30`.
- **Launchpad**: Surface active path diagnostics (`direct` vs. `peer-relay` vs. `derp(region)`) and client version floor alerts (`tailscaled >= v1.104.4` / `v1.106+` compatibility with Headscale `v0.29.8+`) in Launchpad's node status panel.
- **Super**: Track Headscale release/CVE alerts (`v0.29.x` → `v0.30` migration readiness, `tailscaled` SSH advisory compliance) and Peer Relay vs. DERP fallback ratios across `fleet` regions in Super's fleet-health dashboard.
- **Fleet**: For the NixOS homelab Threadripper cluster, start with **Tailscale Peer Relays** (zero control-plane toil, 2 free relays) for personal admin access, and evaluate **`Headscale v0.30` GA + Peer Relays** on NixOS (leveraging native Tailscale API + Kubernetes operator compatibility and `headscale check derp-map`) for sovereign multi-node `fleet` clusters—skipping standalone `cmd/derper` unless zero-third-party TCP/443 relay sovereignty is explicitly required.

## 6. Primary Citations

- [Tailscale Blog — Tailscale Peer Relays Is Now Generally Available (Feb 18, 2026)](https://tailscale.com/blog/peer-relays-ga)
- [Tailscale Docs — DERP Servers Reference & Custom DERP Caveats (Validated Jan 21, 2026)](https://tailscale.com/docs/reference/derp-servers)
- [Headscale Issue #2841 — Track for Supporting Tailscale Peer Relays (Closed May 13, 2026, `v0.29.0`)](https://github.com/juanfont/headscale/issues/2841)
- [Headscale Releases (`v0.29.1`–`v0.29.9` & `v0.30.0-alpha.1`, Jun–Dec 2026)](https://github.com/juanfont/headscale/releases)
