# Iroh Pkarr Opt-In Discovery & LAN IP Filtering for id (Starter Draft)

- **Slug**: `iroh-pkarr-opt-in-discovery-and-lan-ip-filtering-for-id-starter`
- **Category**: P2P Discovery Privacy & Threat Modeling
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [Iroh Global Node & Content Discovery over Mainline DHT & Pkarr: BEP44, SHA-1(blake3), Privacy & Post-Quantum Limits (2026)](./iroh-pkarr-mainline-dht-node-and-content-discovery-privacy-and-pq-limits-2026.md)
- **Tracking**: `Refs #20785`

## Seed Scope

Define the safe Iroh discovery policy for `id` and `fleet`:

1. **Opt-In Global Publishing**: Keep Mainline DHT/Pkarr publishing disabled by default on client devices, filtering RFC 1918 LAN IPs when enabled on always-on `fleet` nodes.
2. **Public-Only Content Announcements**: Restrict `iroh-content-discovery` (`SHA-1(blake3_hash)`) strictly to public artifacts (e.g., public ROC Arcade cartridges / Nix cache), never private user blobs.
