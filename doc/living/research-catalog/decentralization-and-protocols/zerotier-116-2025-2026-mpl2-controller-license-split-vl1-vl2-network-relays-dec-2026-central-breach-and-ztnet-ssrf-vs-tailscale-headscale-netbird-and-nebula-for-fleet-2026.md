# ZeroTier One `1.16.0`–`1.16.2` (2025–2026): MPL-2.0 Core vs. Source-Available Controller Split, VL1/VL2 Virtual Ethernet, Dec 2026 Central Breach & `ztnet` SSRF vs. Tailscale, Headscale, NetBird & Nebula for Fleet

- **Category**: Decentralization & Protocols — P2P Overlay Mesh Networks (Layer 2 vs. Layer 3)
- **Catalog Track**: Research Library Lane 2 — Decentralization & Protocols (`Refs #20785`)
- **Last Verified**: 2026-12-27
- **Primary Subjects**: ZeroTier One `1.16.0`–`1.16.2` (Aug 2025 – May 2026), New ZeroTier Central (ReBAC, API v2, Service Accounts), December 2026 ZeroTier Central Security Breach, `sinamics/ztnet` `CVE-2026-155957`
- **Comparison Baselines**: Tailscale `1.104`, Headscale `0.30`, NetBird `0.85`–`0.86`, Slack Nebula `1.12`, Mullvad GotaTun + Rosenpass, Yggdrasil `0.5.15`, Fleet / Homelab / `id`

## Executive Summary

Between August 2025 and December 2026, **ZeroTier** underwent three major shifts that directly reshape its fit for self-hosted, sovereign, and homelab/Fleet infrastructure:

1. **The `1.16.0` License Split & Controller Removal (Aug 21, 2025)**: ZeroTier One `1.16.0` moved the client core (`node/`, `include/`) and service (`service/`, `osdep/`) to the OSI-approved **Mozilla Public License 2.0 (MPL-2.0)**, while placing the network controller (`controller/`) under the proprietary **ZeroTier Source-Available License v1** and stripping it from default binary builds (`make ZT_NONFREE=1` changes the resulting binary's license to commercial) ([ZeroTierOne RELEASE-NOTES.md](https://github.com/zerotier/ZeroTierOne/blob/dev/RELEASE-NOTES.md); [Birdhost 2026 Comparison](https://birdhost.de/en/blog/netbird-vs-zerotier)). Community all-in-one self-hosted wrappers such as `kmahyyg/ztncui-aio` archived in direct response ([kmahyyg/ztncui-aio](https://github.com/kmahyyg/ztncui-aio)).
2. **Operational & Control-Plane Modernization (`1.16.0`–`1.16.2` + New Central)**: `1.16.0` introduced **Network-Specific Relays (preview/beta)** (allowing designated nodes—even non-members—to relay traffic ahead of Planet roots) and stopped counting bridges toward multicast limits; `1.16.2` (May 20, 2026) raised the bridged-node ceiling from **256 to 512**, added Ubuntu 26.04 build support, and fixed Windows ARM `.msi` and network-switching delays ([ZeroTier 1.16.2 Blog](https://www.zerotier.com/blog/a-cleaner-core-zerotier-1-16-2-update-is-here/); [ZeroTier Changelog](https://docs.zerotier.com/changelog/)). ZeroTier also rolled out **New Central** with hierarchical organizations, **Relationship-Based Access Control (ReBAC)**, Central API v2, Service Accounts (exempt from user seats), Webhooks, and custom Planet loading via URL/QR on mobile.
3. **Late-December 2026 Security Incidents (Hosted & Self-Hosted)**: On December 24, 2026, ZeroTier notified customers of **unauthorized access to ZeroTier systems between December 18 and December 22, 2026** (detected December 21), advising customers to **recreate ZeroTier networks and migrate all devices** onto newly generated ZeroTier-hosted controller keys and to reset MFA ([r/zerotier Customer Notice](https://www.reddit.com/r/zerotier/comments/1yt0lnz/zerotier_security_breach/)). In the same week (December 21–22, 2026), the popular self-hosted web UI `sinamics/ztnet` disclosed **CVE-2026-155957** (post-authentication full-reflection SSRF via `UserOptions.ztCentralApiUrl`, fixed in `0.8.6`) ([Miggo CVE-2026-155957](https://www.miggo.io/vulnerability-database/cve/CVE-2026-155957)).

**Bottom Line for `Fleet` & Homelab**: Do **not** select ZeroTier as the default overlay for `Fleet` or `id`. WireGuard-based Layer 3 meshes (**Headscale `0.30` / Tailscale `1.104`**, **NetBird `0.85`–`0.86`**, or **Mullvad GotaTun + Rosenpass**) deliver kernel-speed forwarding, cryptographic forward secrecy, and cleaner OSI-open self-hosting without a commercial controller license split. Keep ZeroTier strictly as a specialized **Layer 2 virtual Ethernet** fallback when multicast/mDNS, non-IP protocols, or bridged physical LAN segments are hard requirements—and if used, run an isolated self-hosted controller + TLS/SSH inside the overlay.

## 1. Release Timeline (`1.14.x` -> `1.16.2`) & New Central Evolution

| Release / Event               | Date            | Verified Highlights                                                                                                                                                                                                                                                                                                                                                                                        |
| ----------------------------- | --------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **ZeroTier One `1.14.2`**     | Oct 23, 2024    | Final `1.14.x` release prior to the `1.16` MPL-2.0 / controller license split ([RELEASE-NOTES.md](https://github.com/zerotier/ZeroTierOne/blob/dev/RELEASE-NOTES.md)).                                                                                                                                                                                                                                     |
| **ZeroTier One `1.16.0`**     | Aug 21, 2025    | Core (`node/`, `include/`) & service (`service/`, `osdep/`) relicensed to **MPL-2.0**; `controller/` moved to commercial source-available license and excluded from default builds (`ZT_NONFREE=1`); **Network-Specific Relays (beta)**; bridges excluded from multicast limits; multipath bridge flow fix ([Adaptiva Patch Notes](https://adaptiva.com/patch-library/1000006358_patch_for_zerotier_x64)). |
| **ZeroTier One `1.16.1`**     | Dec 22, 2025    | Maintenance and stability update on the `1.16` branch ([RELEASE-NOTES.md](https://github.com/zerotier/ZeroTierOne/blob/dev/RELEASE-NOTES.md)).                                                                                                                                                                                                                                                             |
| **ZeroTier One `1.16.2`**     | May 20, 2026    | Raised bridged nodes limit **256 -> 512**; Ubuntu 26.04 build support; fixed Windows ARM `.msi` installer and multi-minute Windows network-switch delays; blocked duplicate DesktopUI instances; refreshed Rust dependencies ([ZeroTier 1.16.2 Blog](https://www.zerotier.com/blog/a-cleaner-core-zerotier-1-16-2-update-is-here/)).                                                                       |
| **New Central Rollout**       | 2025–2026       | Hierarchical orgs, **ReBAC**, Central API v2, Service Accounts (do not count against user seat limits), Webhooks, syntax-highlighted Flow Rules editor, mobile custom Planet via URL/QR ([ZeroTier Changelog](https://docs.zerotier.com/changelog/)).                                                                                                                                                      |
| **Central Security Breach**   | Dec 18–24, 2026 | Unauthorized access Dec 18–22 (detected Dec 21); customers advised to recreate networks (rotating hosted controller keys) and reset MFA ([r/zerotier Customer Notice](https://www.reddit.com/r/zerotier/comments/1yt0lnz/zerotier_security_breach/)).                                                                                                                                                      |
| **`ztnet` `CVE-2026-155957`** | Dec 21–22, 2026 | Post-auth full-reflection SSRF in `sinamics/ztnet` `< 0.8.6` via unvalidated `UserOptions.ztCentralApiUrl` ([Miggo CVE-2026-155957](https://www.miggo.io/vulnerability-database/cve/CVE-2026-155957)).                                                                                                                                                                                                     |

## 2. Protocol Architecture: VL1 Transport, VL2 Virtual Ethernet & Cryptography

ZeroTier splits networking into two distinct layers rather than adopting WireGuard ([ZeroTier Protocol Docs](https://docs.zerotier.com/protocol/); [Birdhost 2026 Comparison](https://birdhost.de/en/blog/netbird-vs-zerotier)):

1. **VL1 (Peer-to-Peer Encrypted Transport)**:
   - **Identity & Key Exchange**: Nodes are identified by a 40-bit ZeroTier address derived from a Curve25519/Ed25519 public keypair.
   - **Symmetric Cipher**: Historically Salsa20/12-Poly1305; modern releases support **AES-GMAC-SIV** (audited by Trail of Bits), delivering hardware AES-NI / ARMv8 Crypto acceleration on x86-64 and ARM64 ([RELEASE-NOTES.md](https://github.com/zerotier/ZeroTierOne/blob/dev/RELEASE-NOTES.md)).
   - **Forward Secrecy Gap (Critical Verification Note)**: ZeroTier's own protocol specification explicitly states as of October 2026: _"As of today we do not implement forward secrecy or other stateful cryptographic features in VL1"_ ([ZeroTier Protocol Docs](https://docs.zerotier.com/protocol/)), recommending TLS or SSH inside the overlay for sensitive traffic. Independent 2026 audits flagged a documentation/marketing contradiction where ZeroTier's pricing page listed "Perfect Forward Secrecy" despite VL1 omitting it ([vploq Tailscale vs ZeroTier](https://vploq.com/blogs/news/tailscale-vs-zerotier)). Treat VL1 as **lacking forward secrecy** until protocol-level ephemeral rekeying is verified in code.
   - **Root Servers (Planet), Moons & Network-Specific Relays**: Peer discovery and fallback relaying default to four globally distributed "Planet" root servers operated by ZeroTier Inc. Operators can deploy custom **Moons** (private roots), custom **Planet** files (now loadable via URL/QR on mobile clients), or `1.16.0`'s **Network-Specific Relays** to prefer organization-owned relays over global roots.
   - **Multipath / Bonding**: Built-in active-passive and active-active link bonding modeled after Linux kernel bonding for multi-WAN failover and load balancing.
2. **VL2 (Virtualized Layer 2 Ethernet)**:
   - Emulates a flat Ethernet switch over VL1: supports L2 broadcast, multicast (e.g., mDNS/Bonjour, LAN game discovery, industrial/legacy L2 protocols), custom EtherTypes, and Linux L2 bridging (up to **512 bridged nodes** in `1.16.2`) so non-agent physical LAN devices can join the overlay.
   - **Flow Rules Engine**: Stateless/stateful packet-filtering rules compiled to bytecode and signed by the network controller, supporting tag-based micro-segmentation and capabilities.
   - **Mobile & Wasm Constraints**: On **iOS and Android**, OS VPN APIs (`NEPacketTunnelProvider` / `VpnService`) operate at Layer 3 and block L2 broadcast/multicast ([Birdhost 2026 Comparison](https://birdhost.de/en/blog/netbird-vs-zerotier)). ZeroTier also has no native browser/Wasm data-plane equivalent to `iroh` or WebTransport.

## 3. Licensing, Self-Hosting & 2026 Pricing Realities

ZeroTier's commercial model tightened considerably between 2024 and 2026 ([ZeroTier Pricing](https://www.zerotier.com/pricing/); [vploq Comparison](https://vploq.com/blogs/news/tailscale-vs-zerotier)):

| Plan                       | 2026 Pricing                   | Included Capacity & Key Boundaries                                                                                                            |
| -------------------------- | ------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------- |
| **Personal (Free)**        | \$0                            | Non-commercial only; 10 devices on 1 network, 1 admin (grandfathered legacy accounts retained 25 devices).                                    |
| **Essential**              | \$18/mo + \$2.00/extra device  | Commercial license; 10 included devices (up from \$5/mo at July 2024 launch), 10 networks, 5 admins, OIDC SSO, 30-day audit logs, API access. |
| **Scale**                  | \$179/mo + \$1.80/extra device | 100 included devices, unlimited networks, 10 admins, custom flow rules, ticketed SLA support.                                                 |
| **Enterprise / Sovereign** | Custom (500+ devices)          | Commercial self-hosted & air-gapped deployments, HSM/embedded support, 90-day audit logs, priority SLA.                                       |

**Self-Hosting Friction After `1.16.0`**: Because `controller/` is now under the commercial ZeroTier Source-Available License v1 and excluded from default binaries (`ZT_NONFREE=1`), self-hosting a commercial ZeroTier controller without an Enterprise agreement is legally restricted, and third-party UIs (`ztnet`, archived `ztncui-aio`) must wrap a non-free controller build while carrying their own web-surface risk (as demonstrated by `ztnet` `CVE-2026-155957`).

## 4. Security Analysis: December 2026 Central Breach & `ztnet` SSRF

Two December 2026 incidents crystallize the operational risk profile of centralized vs. self-hosted ZeroTier control planes:

1. **ZeroTier Central Unauthorized Access (Dec 18–22, 2026)**:
   - **Verified facts**: In a December 24, 2026 customer notification, ZeroTier reported unauthorized access detected December 21 (spanning December 18–22) and advised customers to **recreate ZeroTier networks and migrate all devices** (noting new networks use newly generated ZeroTier-hosted controller keys) and **reset MFA** ([r/zerotier Customer Notice](https://www.reddit.com/r/zerotier/comments/1yt0lnz/zerotier_security_breach/)).
   - **Architectural lesson**: Because a ZeroTier network controller signs membership certificates and flow rules for every node in a network, compromise of hosted controller keys forces a **full network-ID rotation and device re-enrollment**—whereas self-hosted controllers hold their own controller keys locally (though operators still had to await official confirmation on whether release signing/source repos were affected).
2. **`sinamics/ztnet` `CVE-2026-155957` (Dec 21–22, 2026)**:
   - Prior to `0.8.6`, any authenticated non-admin `USER` could write `UserOptions.ztCentralApiUrl` via tRPC `auth.setZtApi` with only `z.string()` validation, triggering full-reflection server-side requests (including cross-host redirects and POSTs) to loopback, RFC1918, Docker bridges, and `169.254.169.254` cloud metadata ([Miggo CVE-2026-155957](https://www.miggo.io/vulnerability-database/cve/CVE-2026-155957)).
   - **Mitigation**: Upgrade `ztnet` to `>= 0.8.6`, disable open self-registration, and isolate any self-hosted controller UI behind strict egress filtering and private-only ingress.

## 5. Comparative Matrix vs. Catalog Overlay Meshes (`Fleet`, `id`, Homelab)

| Dimension                 | ZeroTier One `1.16.2`                                            | Tailscale `1.104` / Headscale `0.30`         | NetBird `0.85`–`0.86`                | Slack Nebula `1.12`                    | GotaTun + Rosenpass                   | Yggdrasil `0.5.15`                          |
| ------------------------- | ---------------------------------------------------------------- | -------------------------------------------- | ------------------------------------ | -------------------------------------- | ------------------------------------- | ------------------------------------------- |
| **OSI Layer**             | **Layer 2** (Virtual Ethernet)                                   | Layer 3 (IP)                                 | Layer 3 (IP)                         | Layer 3 (IP)                           | Layer 3 (IP)                          | Layer 3 (IPv6 compact routing)              |
| **Data Plane**            | Custom VL1 (AES-GMAC-SIV / Salsa20)                              | WireGuard (kernel or `wireguard-go`)         | WireGuard (kernel or userspace)      | Noise / AES-GCM / ChaCha20 + PQ ML-KEM | Rust userspace WireGuard + PQ PSK     | Ironwood spanning-tree + QUIC/TLS           |
| **Forward Secrecy**       | **No** (omitted in VL1 per docs)                                 | **Yes** (WireGuard Noise IK rekeying)        | **Yes** (WireGuard + ML-KEM PQ)      | **Yes** (Noise + Dec 2026 ML-KEM)      | **Yes** (+ PQ Rosenpass PSK)          | Session-keyed encrypted links               |
| **Self-Host License**     | Client MPL-2.0; **Controller Source-Available** (`ZT_NONFREE=1`) | Tailscale BSD-3 client / **Headscale BSD-3** | **BSD-3 / AGPL** full stack + UI     | **MIT** (self-hosted CA & lighthouses) | **GPL-3.0 / MIT-Apache-2.0**          | **LGPL-3.0** (decentralized, no controller) |
| **Multicast / L2 Bridge** | **Native** (up to 512 bridged nodes; non-mobile)                 | No native L2                                 | No native L2                         | No native L2                           | No native L2                          | No native L2                                |
| **Best Fit for Us**       | Rare L2-only bridging / mDNS / XCP-ng lab edge cases             | Primary `Fleet` / homelab L3 mesh            | Full-stack self-hosted L3 + IdP + PQ | Zero-vendor-dependency cert-CA mesh    | Hardened Rust WireGuard + PQ research | Decentralized IPv6 underlay fallback        |

Cross-references in this catalog:

- Tailscale & Headscale: [Tailscale 1.90–1.104 Peer Relays & DERP vs. Headscale & Iroh](./tailscale-190-to-1104-2025-2026-peer-relays-ga-derp-tsnet-ts-2026-013-vs-headscale-030-and-iroh-relays-for-fleet-and-id-2026.md) and [Headscale 0.29–0.30 Self-Hosted WireGuard Control Plane](./headscale-029-to-030-2026-self-hosted-wireguard-control-plane-derp-oidc-acls-and-migration-for-fleet-and-homelab-2026.md).
- NetBird & Nebula: [NetBird 0.65–0.85 Combined Server, ML-KEM PQ & ICE Relay](./netbird-065-to-085-2025-2026-combined-server-native-ml-kem-pq-cve-2026-115576-reverse-proxy-and-pion-ice-relay-vs-tailscale-headscale-and-nebula-for-fleet-2026.md) and [Slack Nebula 1.9.7–1.12.0 TUN/UDP Offloads & ML-KEM](./slack-nebula-197-to-1120-tun-udp-offloads-fips140-3-and-dec-2026-pq-mlkem-2026.md).
- Rust WireGuard PQ & IPv6 Mesh: [Mullvad GotaTun & Rosenpass 0.2.3 PQ-PSK Rotation](./mullvad-gotatun-01-to-0103-and-rosenpass-023-2025-2026-rust-userspace-wireguard-daita-aws-lc-rs-security-hardening-and-pq-psk-rotation-for-fleet-and-homelab-2026.md) and [Yggdrasil 0.5.15 Ironwood IPv6 Mesh](./yggdrasil-0515-ironwood-ipv6-mesh-routing-quic-sni-and-security-hardening-2026.md).

## 6. Concrete Recommendations for `Fleet`, `id`, and Homelab

1. **Keep `Fleet` & Homelab Standardized on Layer 3 WireGuard + Forward Secrecy**:
   - Between the `1.16.0` commercial source-available controller split, the VL1 forward-secrecy omission, and the December 2026 hosted Central breach requiring full network recreation, ZeroTier carries unnecessary licensing and control-plane risk compared to **Headscale `0.30`**, **NetBird `0.85`–`0.86`**, or **Slack Nebula `1.12`**.
2. **Reserve ZeroTier Strictly for Hard L2 Requirements**:
   - Only reach for ZeroTier when a workload genuinely requires Layer 2 broadcast/multicast, non-IP EtherTypes, or transparent L2 Ethernet bridging across sites (e.g., niche homelab/XCP-ng L2 lab experiments)—and even then, verify TLS/SSH wraps all sensitive payloads so VL1's lack of forward secrecy is non-fatal.
3. **Adopt Control-Plane Key Isolation as a Hard Invariant for `id` & `Fleet`**:
   - The December 2026 ZeroTier Central incident reinforces why `id` and `Fleet` must keep root/authority signing keys strictly self-custodied (or threshold/hardware-backed) so no third-party SaaS control-plane compromise can force a fleet-wide network re-enrollment.

## Sources

- [ZeroTierOne RELEASE-NOTES.md (GitHub)](https://github.com/zerotier/ZeroTierOne/blob/dev/RELEASE-NOTES.md)
- [ZeroTier Blog — A Cleaner Core: ZeroTier 1.16.2 Update Is Here (May 2026)](https://www.zerotier.com/blog/a-cleaner-core-zerotier-1-16-2-update-is-here/)
- [ZeroTier Documentation — Changelog](https://docs.zerotier.com/changelog/)
- [ZeroTier Documentation — The Protocol (VL1/VL2 & Forward Secrecy)](https://docs.zerotier.com/protocol/)
- [ZeroTier Pricing Plans (2026)](https://www.zerotier.com/pricing/)
- [Adaptiva Patch Notes — ZeroTier 1.16.0](https://adaptiva.com/patch-library/1000006358_patch_for_zerotier_x64)
- [r/zerotier — ZeroTier Security Breach Customer Notice (Dec 24, 2026)](https://www.reddit.com/r/zerotier/comments/1yt0lnz/zerotier_security_breach/)
- [Miggo Vulnerability Database — CVE-2026-155957 (`ztnet` SSRF, Dec 22, 2026)](https://www.miggo.io/vulnerability-database/cve/CVE-2026-155957)
- [GitHub — `kmahyyg/ztncui-aio` Archive Notice (Post-1.16.0 Controller License Split)](https://github.com/kmahyyg/ztncui-aio)
- [Birdhost — NetBird vs. ZeroTier Comparison 2026 (Jul 31, 2026)](https://birdhost.de/en/blog/netbird-vs-zerotier)
- [vploq — Tailscale vs. ZeroTier Comparison (2026)](https://vploq.com/blogs/news/tailscale-vs-zerotier)
