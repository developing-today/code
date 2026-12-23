# Slack Nebula `v1.9.7`–`v1.12.0` & Dec 2026 Post-Quantum Trunk: TUN/UDP GSO/GRO Offloads, Native Go FIPS 140-3, Local Identity API, and `Noise_IX1+mlkem` (2026)

- **Lane**: Lane 2 — Decentralization & Protocols (`decentralization-and-protocols`)
- **Stage**: `r2` (Deep Dive)
- **Starter Draft**: [slack-nebula-112-vs-yggdrasil-and-headscale-for-homelab-and-fleet-starter.md](./slack-nebula-112-vs-yggdrasil-and-headscale-for-homelab-and-fleet-starter.md)
- **Related Program**: Research Library (`#20785`), `fleet` / homelab overlay networking & Android peering
- **Last Verified**: 2026-12-23

## 1. Executive Summary

**Slack Nebula** (`slackhq/nebula`, Go) is a certificate-authenticated, Noise-encrypted peer-to-peer overlay mesh network using lightweight **Lighthouses** for peer discovery and UDP hole punching while keeping the data plane fully decentralized ([slackhq/nebula](https://github.com/slackhq/nebula)). Unlike Tailscale/Headscale (which rely on a central coordination server to push peer lists and ACLs), Nebula embeds IP ranges, groups, and subnets directly inside CA-signed node certificates and enforces a stateless/conntrack host firewall on every peer.

Between **`v1.9.7`** (October 2025) and **`v1.12.0`** (October 29, 2026), Nebula delivered dual-stack IPv6 + v2 ASN.1 certificates, Linux **TUN TSO/USO and UDP GSO/GRO offloads** with 128-packet `sendmmsg` batching, **native CGO-free Go FIPS 140-3** mode, a local control socket (`nebula ctl`) + opt-in HTTP identity API, critical security fixes (`CVE-2025-62820`, `GHSA-69x3-g4r3-p962`, IPv6 protocol firewall bypass), and an Android 11+ sandbox underlay-discovery fix ([slackhq/nebula Releases](https://github.com/slackhq/nebula/releases)). In December 2026, `main` additionally landed **`Noise_IX1+mlkem`** (`#2120`), **`MLKEM1024_MLDSA87`** (pure post-quantum), and **`Ed25519_MLKEM768_MLDSA65` in FIPS mode** (`#2158`) ([slackhq/nebula](https://github.com/slackhq/nebula)).

## 2. Release & Trunk Progression (`v1.9.7` → `v1.12.0` → Dec 2026)

| Release / Milestone | Date | Verified Architecture, Performance & Security Changes | Primary Source |
| :--- | :--- | :--- | :--- |
| **`v1.9.7`** | 2025-10-10 | Fixed **`CVE-2025-62820`** (`#1494`): tightened CIDR/source IP validation when a sender's certificate uses `unsafe_routes` (cert v1/v2) or multiple IPs (cert v2), preventing authenticated peers from spoofing arbitrary overlay source IPs. | [slackhq/nebula Releases](https://github.com/slackhq/nebula/releases), [CVE-2025-62820 Analysis](https://www.sentinelone.com/vulnerability-database/cve-2025-62820/) |
| **`v1.10.0` – `v1.10.3`** | Dec 2025 – Feb 2026 | Added IPv6 + multiple IPv4/IPv6 overlay addresses, **v2 ASN.1 certificate format**, ECMP `unsafe_routes`, PKCS11 P256, and `default_local_cidr_any: false` (`v1.10.0`). `v1.10.3` fixed **`GHSA-69x3-g4r3-p962`** (P256 ECDSA signature malleability blocklist bypass) by checking both representations and clamping new P256 certs to low-s form. | [slackhq/nebula Releases](https://github.com/slackhq/nebula/releases) |
| **`v1.11.0` – `v1.11.2`** | Jul – Sep 2026 | Migrated logging from `logrus` to Go `slog` (`#1672`); fixed swapped `inbound_action`/`outbound_action` reject/drop policy (`#1798`); fixed IPv6 non-TCP/UDP protocol firewall bypass (`#1840`) and enforced outbound nonce-wrap rehandshakes (`#1841`). `v1.11.2` fixed Windows IPv6 `NLMTU` stuck at 65535 (`#1871`), **Android 11+ netlink sandbox failure** that hid LAN underlay addresses (`#1881`), and macOS loopback IPv6 checksum corruption (`#1862`). | [slackhq/nebula Releases](https://github.com/slackhq/nebula/releases) |
| **`v1.12.0`** | 2026-10-29 | Added opt-in **Linux TUN offloads (TSO/USO) and UDP GSO/GRO** (`tun.use_offloads`, `listen.udp_offloads`), **128-packet `sendmmsg` batching**, and performance-core CPU thread pinning (`#1704`, `#1861`). Added **native Go FIPS 140-3** (no CGO, P256 + AES only, deprecating boringcrypto, `#1696`). Added `local_api` control socket (`nebula ctl`) and opt-in HTTP identity API (`GET /v1/identity`, `/v1/identity/<vpn addr>`) (`#1975`, `#1988`), experimental split DNS on macOS/Windows (`#2009`), relay packet batching + spoofed-source drop (`#1971`, `#1980`), and Go `1.27.3` requirement. | [slackhq/nebula Releases](https://github.com/slackhq/nebula/releases) |
| **Dec 2026 `main`** | Dec 2026 | Switched to `flynn/noise` with **`Noise_IX1+mlkem` (`#2120`)**, rewrote KEM manager with 4-message confirm & always-fragmentation + pending KEM responder caps, removed boringcrypto (`#2079`), added pure-PQ **`MLKEM1024_MLDSA87`** and hybrid **`Ed25519_MLKEM768_MLDSA65` in FIPS mode (`#2158`)**, and defaulted `GOFIPS140=v1.26.0` (`#2114`). | [slackhq/nebula](https://github.com/slackhq/nebula) |

## 3. Architectural Trade-Offs & Failure Modes

1. **Certificate-Embedded Policy vs. Dynamic Coordination**: Embedding groups and CIDRs in signed certs eliminates a runtime control-plane SPOF, but revocation requires distributing SHA-256 fingerprints in `pki.blocklist` (strictly validated as hex SHA-256 starting in `v1.12.0`, `#1964`). `GHSA-69x3-g4r3-p962` demonstrated how non-canonical P256 signatures could bypass fingerprint blocklists until low-s clamping landed in `v1.10.3`.
2. **Linux Offloads & MTU Hygiene**: `v1.12.0` caps `tun.mtu` at `8937` so relayed packets always fit (`#1899`) and refuses pre-created Linux TUN devices (`#1704`). Enabling `tun.use_offloads` and `listen.udp_offloads` brings Nebula closer to kernel WireGuard throughput while keeping user-space firewall flexibility.
3. **Android 11+ & Cross-Platform Gotchas**: Prior to `v1.11.2` (`#1881`), Android 11+ SELinux/sandbox restrictions on `bind()` for netlink route sockets prevented Android nodes from advertising LAN underlay addresses, forcing same-LAN peers to hairpin via Lighthouse-observed public addresses.

## 4. Relevance to `developing-today/code` (`fleet`, `id`, Homelab)

- **Homelab / `fleet` Overlay**: Compared to [Headscale/Tailscale](../protocols-standards/headscale-custom-derp-vs-tailscale-peer-relays.md) (dynamic control plane) and [Yggdrasil `0.5.15`](./yggdrasil-0515-ironwood-ipv6-mesh-routing-quic-sni-and-security-hardening-2026.md) (self-routing IPv6 mesh without a CA), Nebula `v1.12+` hits a sweet spot for offline-resilient, CA-governed `fleet` meshes—especially with its new `GET /v1/identity/<vpn addr>` local API for service-level peer identity and upcoming `Noise_IX1+mlkem` post-quantum handshakes (complementing [Noise & PQNoise](./noise-protocol-snow-rust-and-pqnoise-ml-kem-2026.md)).

## 5. Cross-References

- Starter draft: [slack-nebula-112-vs-yggdrasil-and-headscale-for-homelab-and-fleet-starter.md](./slack-nebula-112-vs-yggdrasil-and-headscale-for-homelab-and-fleet-starter.md)
- Related overlay & handshake studies:
  - [Yggdrasil `0.5.15` Ironwood IPv6 Mesh](./yggdrasil-0515-ironwood-ipv6-mesh-routing-quic-sni-and-security-hardening-2026.md)
  - [Noise Protocol (`snow`) & PQNoise ML-KEM](./noise-protocol-snow-rust-and-pqnoise-ml-kem-2026.md)
  - [Headscale Custom DERP vs. Tailscale Peer Relays](../protocols-standards/headscale-custom-derp-vs-tailscale-peer-relays.md)
