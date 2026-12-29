# Tailscale `1.90`–`1.104.4` (2025–2026): Peer Relays GA, DERP, `tsnet`, and `TS-2026-013` vs. Headscale `0.30` & Iroh Relays for `Fleet` and `id`

- **Category:** Decentralization & Protocols (`Research Library Lane 2`)
- **Status:** Deep-dive reference (verified December 2026)
- **Tracking:** `Refs #20785`
- **Target Systems:** `Fleet` (homelab, NixOS, and cluster control-plane overlay), `id` (peer-to-peer sync and mobile handoff via Iroh)
- **Related Catalog Entries:**
  - [Headscale `0.29`–`0.30` Self-Hosted WireGuard Control Plane](./headscale-029-to-030-2026-self-hosted-wireguard-control-plane-derp-oidc-acls-and-migration-for-fleet-and-homelab-2026.md)
  - [Iroh `1.0` Self-Hosted Relays and Always-On Mesh Peer for `id`](./iroh-1-0-self-hosted-relays-and-always-on-mesh-peer-for-id.md)
  - [Iroh `1.5`–`1.7` Post-Quantum `X25519MLKEM768`, Relay v3, and `noq` Hardening](./iroh-15-to-17-post-quantum-x25519mlkem768-relay-v3-and-noq-hardening-2026.md)
  - [Mullvad `GotaTun` `0.1`–`0.10.3` and `Rosenpass` `0.2.3` Userspace WireGuard & PQ PSK Rotation](./mullvad-gotatun-01-to-0103-and-rosenpass-023-2025-2026-rust-userspace-wireguard-daita-aws-lc-rs-security-hardening-and-pq-psk-rotation-for-fleet-and-homelab-2026.md)
  - [Slack Nebula `1.12` vs. Yggdrasil and Headscale for Homelab and `Fleet`](./slack-nebula-112-vs-yggdrasil-and-headscale-for-homelab-and-fleet-starter.md)
  - [RFC 10069 Multipath QUIC: Path IDs, Per-Path PN Spaces, and Mobile Handoff for `id` and Iroh](./rfc-10069-multiple-paths-for-quic-2026-path-ids-per-path-pn-spaces-96bit-aead-nonces-and-mobile-handoff-for-id-and-iroh-2026.md)

## 1. Executive Summary

Between October 2025 and December 2026, Tailscale (`1.90` through `1.104.4`) fundamentally reshaped the fallback-relay tier of WireGuard mesh networking by shipping **Peer Relays** (beta October 29, 2025; GA February 18, 2026) while simultaneously hardening the client daemon (`tailscaled`), Go toolchain (`1.25` -> `1.26` -> `1.27.3`), and certificate trust store (`TS-2026-013`). Peer Relays insert a dedicated, UDP-based, user-hosted relay hop **between** direct NAT-traversed WireGuard and shared HTTPS/TCP DERP servers—and Tailscale made **2 peer relays free forever** across all plans.

For `developing-today/code`, this sharpens the architectural boundary between **`Fleet`** and **`id`**:

1. **`Fleet` (operator/cluster management plane):** Tailscale `1.104.4+` clients paired with either Tailscale SaaS (using 2 free Peer Relays on residential/VPS edge nodes) or self-hosted **Headscale `0.30`** (which now serves the native Tailscale API, supports OAuth clients for `tsnet`/CI, and supports `tailscale cert` / `tailscale serve`) remain the cleanest Layer-3 overlay for SSH, NixOS deployments, and homelab-to-cloud administration.
2. **`id` (application-layer P2P data plane):** Tailscale Peer Relays do **not** replace Iroh's Relay v3 or QUIC-native hole punching for `id`. `id` requires unprivileged, library-embedded, multi-tenant P2P connectivity without OS-level TUN/network-extension privileges, strict `100.64.0.0/10` IPam ownership, or a central tailnet ACL graph.
3. **Security baseline (`1.104.4` floor):** Any `Fleet` node or embedded `tsnet` binary running Tailscale `< 1.104.4` should be treated as stale due to **`TS-2026-013`** (compromised TLS intermediate certificates distrusted via Go `1.27.3` in `1.104.4`) alongside `tailscale serve` and `tailscale ssh` hardening.

## 2. Tailscale Peer Relays Architecture (Beta Oct 2025 -> GA Feb 2026)

Historically, when two Tailscale peers sat behind symmetric NAT (`MappingVariesByDestIP: true` in `tailscale netcheck`) or restrictive corporate/mobile firewalls that blocked direct UDP hole punching, traffic fell back directly to **DERP** (Designated Encrypted Relay for Packets)—a shared, multi-tenant TCP/HTTPS relay tier. Self-hosting a custom DERP server required TLS certificate management, dedicated DNS/HTTPS plumbing, and custom DERP map JSON maintenance.

Tailscale introduced **Peer Relays** in beta on [October 29, 2025](https://tailscale.com/blog/peer-relays-beta) and promoted the feature to **General Availability on February 18, 2026** ([What Is a Mesh VPN, Oct 2026](https://encapsulated.network/what-is-a-mesh-vpn/)).

### 2.1 Transport, Encapsulation, and Path Selection

- **End-to-end WireGuard over UDP:** Peer Relays forward encrypted WireGuard payloads over a single configured UDP port rather than terminating TLS or encapsulating over TCP like DERP. The relay node cannot decrypt peer traffic.
- **Per-session VNI isolation:** Relayed flows are tagged with a Virtual Network Identifier (for example, `vni:619` in `tailscale ping` output) to multiplex and isolate concurrent relayed peer sessions cleanly over a single exposed UDP port ([Tailscale Blog: Using Peer Relays on International Networks, Jan 26, 2026](https://tailscale.com/blog/peer-relays-international-networks)).
- **Strict 3-tier path preference:** Tailscale evaluates paths in strict priority order:
  1. **Direct (NAT traversal):** Peer-to-peer UDP WireGuard whenever hole punching succeeds.
  2. **Peer Relay (dedicated capacity):** User-designated tailnet node(s) with a single UDP port-forward, off by default until explicitly enabled and authorized by ACL grants.
  3. **DERP (shared baseline):** Graceful automatic fallback to Tailscale-managed or custom DERP servers if direct and peer-relay paths are unavailable.
- **Pricing floor:** All Tailscale customers—including Free/Personal plans—receive **2 peer relays free forever** ([Tailscale Blog: Peer Relays Beta](https://tailscale.com/blog/peer-relays-beta)).

### 2.2 Operational Setup & Real-World Homelab Benchmark

Configuring a `Fleet` or homelab node as a Peer Relay requires three steps ([Tailscale Blog, Jan 26, 2026](https://tailscale.com/blog/peer-relays-international-networks)):

1. Enable the UDP relay listener on the chosen node:
   ```bash
   tailscale set --relay-server-port=40000
   ```
2. Add a single UDP port-forward on the edge router/firewall for that port (no inbound TCP/443 or TLS cert lifecycle required).
3. Authorize which source/destination peers may relay through the node via tailnet ACL grants.

Diagnostics rely on `tailscale netcheck` (to confirm whether a client sits behind symmetric NAT via `MappingVariesByDestIP: true`) and `tailscale ping <peer>` (which surfaces `via peer-relay(...)` with the active `vni:<id>`).

In Tailscale's published [international-network benchmark](https://tailscale.com/blog/peer-relays-international-networks) anchored on a **Robbinsdale, MN residential fiber homelab**, switching a symmetric-NAT path from the shared Chicago DERP server to a self-hosted Peer Relay cut round-trip latency from **452 ms to 298–306 ms** (~150 ms reduction) while delivering a **12.5x throughput increase**. Because this benchmark closely mirrors a Minnesota residential fiber homelab topology, it provides an unusually direct performance baseline for `Fleet` remote-access planning.

## 3. Tailscale Client & Security Evolution (`1.90`–`1.104.4`, 2025–2026)

| Release Line  | Date Window          | Key Operational & Security Changes                                                                                                                                                                                                                                                                 | `Fleet` / `tsnet` Impact                                                                                                                    |
| :------------ | :------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------ |
| **`1.90.x`**  | Late 2025 – Feb 2026 | Fixed `tailscaled` event-burst deadlocks, system wake-up hangs, sporadic TPM panics, and 10-second `tsrecorder` SSH hangs ([Tailscale Changelog](https://tailscale.com/changelog); [openSUSE Advisory](https://www.tenable.com/plugins/nessus/298725)).                                            | Eliminates laptop sleep/wake stalls and SSH session-recording freezes on operator workstations.                                             |
| **`1.94.0`**  | Early 2026           | Added `IS SET` / `NOT SET` device posture operators; auto-accepted Tailscale Services virtual IPs regardless of `--accept-routes`; added DERP unique sender cardinality estimates ([Tailscale Changelog](https://tailscale.com/changelog)).                                                        | Simplifies posture-gated ACLs and removes a common footgun where `--accept-routes=false` broke Tailscale Services VIPs on Linux servers.    |
| **`1.96.x`**  | Spring 2026          | Upgraded Go toolchain from `1.25` to `1.26`; fixed high-network-map memory leaks in `tailscaled` ([Tailscale Changelog](https://tailscale.com/changelog)).                                                                                                                                         | Stabilizes long-running NixOS/container daemons and large `Fleet` tailnets.                                                                 |
| **`1.98.2`**  | May 19, 2026         | Fixed macOS/iOS Network Extension out-of-memory (OOM) crashes on large tailnets ([Tailscale macOS/iOS Release History](https://apps.apple.com/fr/app/tailscale/id1470499037?l=en-GB&platform=mac)).                                                                                                | Critical for Apple Silicon and iOS clients connected to multi-cluster tailnets.                                                             |
| **`1.104.2`** | Oct 21, 2026         | Patched MagicDNS resolution regressions triggered after host network interface changes ([Tailscale macOS/iOS Release History](https://apps.apple.com/fr/app/tailscale/id1470499037?l=en-GB&platform=mac)).                                                                                         | Prevents stale DNS after Wi-Fi/cellular or VPN handoffs.                                                                                    |
| **`1.104.4`** | Oct 28, 2026         | Upgraded Go to `1.27.3` to explicitly distrust compromised TLS intermediate certificates (**`TS-2026-013`**); patched security issues in `tailscale serve` and `tailscale ssh` ([Tailscale macOS/iOS Release History](https://apps.apple.com/fr/app/tailscale/id1470499037?l=en-GB&platform=mac)). | **Mandatory minimum floor** for all `Fleet` nodes, `tailscale serve` reverse proxies, `tailscale ssh` hosts, and embedded `tsnet` services. |

## 4. Headscale `0.30` + Headplane vs. Tailscale SaaS + Peer Relays

Self-hosting the control plane with **Headscale `0.30`** ([Headscale CHANGELOG](https://github.com/juanfont/headscale/blob/main/CHANGELOG.md)) and **Headplane** ([Headplane CHANGELOG](https://github.com/tale/headplane/blob/main/CHANGELOG.md)) closed several long-standing ecosystem gaps in 2026, while introducing strict version and migration constraints:

- **Native Tailscale API compatibility:** Headscale `0.30` serves the native Tailscale API, allowing the official Tailscale Terraform provider and Kubernetes Operator to target a self-hosted Headscale instance without bespoke forks.
- **OAuth clients for `tsnet` and CI:** Headscale `0.30` adds OAuth client credentials, enabling ephemeral `tsnet` services, containers, and GitHub Actions runners to join a self-hosted tailnet cleanly.
- **`tailscale cert` and `tailscale serve` support:** Services running on `Fleet` nodes can now terminate HTTPS and expose internal web UIs via `tailscale serve` under Headscale `0.30`.
- **Hard migration and client floors:**
  - Minimum Tailscale client version is **`v1.86.0`** (satisfied automatically if `Fleet` enforces the `1.104.4+` security floor).
  - Strict IP prefix enforcement (`100.64.0.0/10` for IPv4, `fd7a:115c:a1e0::/48` for IPv6).
  - **gRPC is removed** and `/api/v1` is deprecated for removal in `0.33`.
  - Upgrades to `0.30` **must step through `0.29.x`** and perform an irreversible database migration.
- **Headplane operational pairing:** Headplane requires Headscale `>= 0.27.0` (using `/version` capability detection), adds boot-resilient startup so UI containers do not crash-loop while Headscale initializes, and supports optional in-process HTTPS/1.1 TLS termination with `NODE_EXTRA_CA_CERTS` for private CAs.

**Key divergence:** Tailscale SaaS gives `Fleet` turnkey **Peer Relays GA** (2 free forever) with zero DERP certificate maintenance, whereas Headscale `0.30` prioritizes full control-plane sovereignty and native API/OAuth/K8s-operator compatibility while still relying on direct UDP WireGuard + DERP (Tailscale public DERP or self-hosted `derper`).

## 5. Comparative Matrix: Tailscale Peer Relays vs. Headscale `0.30` vs. Iroh Relays

| Dimension                            | Tailscale `1.104.4+` (SaaS + Peer Relays GA)                             | Headscale `0.30` + Tailscale `1.104.4+`                        | Iroh `1.5`–`1.7` + Relay v3 (`id`)                                     |
| :----------------------------------- | :----------------------------------------------------------------------- | :------------------------------------------------------------- | :--------------------------------------------------------------------- |
| **Primary Role in Repo**             | `Fleet` / homelab L3 admin mesh (lowest ops overhead)                    | `Fleet` sovereign L3 admin mesh (self-hosted control plane)    | `id` application-layer P2P transport & sync                            |
| **Transport & Crypto**               | WireGuard (UDP direct or UDP Peer Relay w/ VNI; TCP/HTTPS DERP fallback) | WireGuard (UDP direct; TCP/HTTPS DERP fallback)                | QUIC (`noq`) w/ post-quantum `X25519MLKEM768` + Relay v3               |
| **NAT Fallback Tier**                | Direct -> **Peer Relay (UDP, 2 free)** -> DERP (TCP/HTTPS)               | Direct -> DERP (public or self-hosted `derper`)                | Direct QUIC hole punch -> Iroh Relay v3 (HTTP/WebSocket)               |
| **Control Plane / Identity**         | Tailscale SaaS + OIDC/SAML + ACL grants                                  | Self-hosted Headscale `0.30` (native API, OAuth, K8s operator) | Decentralized Ed25519 `NodeId` + discovery (no central IPAM)           |
| **OS Privileges Required**           | TUN / Network Extension (except `tsnet` userspace Go apps)               | TUN / Network Extension (except `tsnet`)                       | **None** (pure library embeddable in Rust/Android/desktop)             |
| **Security Baseline (Dec 2026)**     | `>= 1.104.4` (Go `1.27.3`, `TS-2026-013`, `serve`/`ssh` fixes)           | Headscale `0.30` + client `>= 1.104.4` (min `1.86.0`)          | Iroh `1.7+` (`noq` hardening + PQ key exchange)                        |
| **Homelab Symmetric-NAT Throughput** | High (12.5x vs. DERP in MN fiber benchmark; ~150 ms lower RTT)           | Limited by DERP unless custom low-latency `derper` deployed    | High on direct QUIC; relay-bound until Multipath QUIC / direct upgrade |

## 6. Architectural Recommendations for `Fleet` and `id`

1. **Enforce Tailscale `>= 1.104.4` across `Fleet` and `tsnet` binaries:** Pin NixOS packages, container images, and any Go `tsnet` dependencies to `1.104.4+` (Go `1.27.3+`) so `TS-2026-013` intermediate cert distrust and `tailscale serve` / `tailscale ssh` fixes are universal.
2. **Adopt a 2-node Peer Relay pair for `Fleet` remote access (if on Tailscale SaaS):** Designate one residential fiber homelab node and one low-latency cloud VPS as the 2 free Peer Relays (`tailscale set --relay-server-port=<port>` + single UDP port forward + scoped ACL grants) to bypass Chicago DERP congestion when traveling behind symmetric CGNAT or hotel/cellular firewalls.
3. **Keep Headscale `0.30` + Headplane as the sovereign fallback/self-hosted track:** If `Fleet` moves its control plane off Tailscale SaaS, stage the mandatory `0.29.x -> 0.30` DB backup and migration path, audit all IP prefixes against `100.64.0.0/10` and `fd7a:115c:a1e0::/48`, drop any legacy gRPC/`/api/v1` automation in favor of the native Tailscale API and OAuth clients, and pair with Headplane's boot-resilient container.
4. **Preserve strict layer separation with `id` (Iroh):** Do **not** couple `id` peer-to-peer sync to Tailscale or `tsnet`. Keep `Fleet` as the operator/infrastructure Layer-3 overlay and let `id` continue evolving on Iroh Relay v3, PQ `X25519MLKEM768`, and future RFC 10069 Multipath QUIC handoff.
5. **Track post-quantum WireGuard parity separately:** Neither Tailscale `1.104.4` nor Headscale `0.30` replaces the PQ key-exchange posture already tracked in our [Iroh `1.5`–`1.7`](./iroh-15-to-17-post-quantum-x25519mlkem768-relay-v3-and-noq-hardening-2026.md) and [`GotaTun` / `Rosenpass`](./mullvad-gotatun-01-to-0103-and-rosenpass-023-2025-2026-rust-userspace-wireguard-daita-aws-lc-rs-security-hardening-and-pq-psk-rotation-for-fleet-and-homelab-2026.md) studies; evaluate `Rosenpass` PSK rotation or upstream Tailscale PQ announcements before treating the L3 admin mesh as PQ-hardened.

## 7. Primary Sources

- [Tailscale Blog — Peer Relays Beta (Oct 29, 2025)](https://tailscale.com/blog/peer-relays-beta)
- [Tailscale Blog — Using Peer Relays on International Networks (Jan 26, 2026)](https://tailscale.com/blog/peer-relays-international-networks)
- [Encapsulated Network — What Is a Mesh VPN (Oct 6, 2026)](https://encapsulated.network/what-is-a-mesh-vpn/)
- [Tailscale Changelog (Dec 16, 2026)](https://tailscale.com/changelog)
- [Tenable / openSUSE Security Advisory for Tailscale `1.90.x` (Feb 12, 2026)](https://www.tenable.com/plugins/nessus/298725)
- [Tailscale macOS/iOS Release History (`1.98.2` – `1.104.4`, `TS-2026-013`)](https://apps.apple.com/fr/app/tailscale/id1470499037?l=en-GB&platform=mac)
- [Headscale `CHANGELOG.md` (`0.29.x` – `0.30`)](https://github.com/juanfont/headscale/blob/main/CHANGELOG.md)
- [Headplane `CHANGELOG.md` (Dec 2026)](https://github.com/tale/headplane/blob/main/CHANGELOG.md)
