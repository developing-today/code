# Meshtastic (`v2.6`–`v2.7.26` & `v2.8` Alpha, 2025–Dec 2026): LoRa Next-Hop Routing, X25519 PKI, Security CVEs & MeshCore vs. Reticulum

- **Slug**: `meshtastic-26-to-2726-and-28-alpha-2025-2026-lora-next-hop-routing-x25519-pki-cves-and-meshcore-vs-reticulum-2026`
- **Category**: `decentralization-and-protocols`
- **Lane**: Lane 2 — Decentralization & Protocols
- **Status**: `r2` (deep-dive complete)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-06-23`
- **Tracking**: `Refs #20785`
- **Related**:
  - [Meshtastic `2.7` vs. Reticulum & MeshCore for Homelab & Off-Grid Mesh](./meshtastic-27-vs-reticulum-and-meshcore-for-homelab-and-offgrid-mesh-2026.md)
  - [Reticulum (`RNS 1.0`) & LXMF Rust Ecosystem](./reticulum-rns-10-and-lxmf-rust-ecosystem-2025-2026-cryptographic-mesh-500-byte-mtu-and-four-rust-engines-2026.md)

## 1. Executive Summary & Dec 2026 Release State

As of December 2026, **Meshtastic**'s stable firmware is **`2.7.26`**, while the **`2.8.x`** branch is in alpha (with the initial `2.8.0` build revoked over a packet-signing flaw) ([Node Star Hardened Mesh Guide, Dec 6, 2026](https://nodestar.net/hardened-mesh-guide.html), [Meshtastic Firmware Releases](https://github.com/meshtastic/firmware/releases)). Between `2.6` (Feb 2025 preview) and `2.7.26`, Meshtastic introduced **Next-Hop Routing** for Direct Messages, standalone **Meshtastic UI (MUI)** + **InkHUD** (e-ink) + **BaseUI** (`2.7`), optimized LoRa slot-time calculations, and TAK (`iTAK` / `TAK Aware`) bridging ([Meshtastic 2.6 Preview](https://meshtastic.org/blog/meshtastic-2-6-preview/), [Meshtastic Blog](https://meshtastic.org/blog/)).

## 2. Architecture: Radio Limits, Managed Flooding & Next-Hop Routing

- **LoRa Wire Budget (Not LoRaWAN)**: Meshtastic shares LoRa physical modulation (e.g., US `902–928 MHz` up to `30 dBm`; EU `869.4–869.65 MHz` with 10% hourly duty cycle) but uses zero gateways or network servers ([Safeguard.sh Meshtastic Explained, Oct 25, 2026](https://safeguard.sh/resources/blog/meshtastic-explained-lora-mesh-messaging-channels-encryption-mqtt-bridging-and-how-to-secure-a-node), [Off-Grid Mesh Comparison, Dec 4, 2026](https://vcsr.io/kb/off-grid-mesh-networking/)). Packets fit inside a **256-byte LoRa limit** (up to 239 bytes of Protobuf payload plus a 12-byte authentication tag when authenticated).
- **Managed Flooding + Congestion Scaling**: Broadcasts use managed flooding (default hop limit `3`, hard max `7`). Before rebroadcasting, a node listens briefly and suppresses its own retransmission if a neighbor already relayed the packet (except `ROUTER`/`ROUTER_LATE` roles), prioritizing weaker-RSSI receivers to extend reach. Above 40 nodes observed in two hours, the firmware scales position/telemetry intervals by $2^{SF} / (\text{BW}_{\text{kHz}} \times 100)$ per extra node (`0.08192` per node on `LongFast`, stretching a 1-hour interval to ~168 minutes on a 62-node mesh).
- **Next-Hop Routing (`2.6+`)**: Direct Messages initially flood to discover a path; each hop remembers which neighbor successfully relayed the exchange and targets that specific next hop on subsequent DMs, falling back to managed flooding on the final retry if the relay disappears.

## 3. Cryptography, Metadata Exposure & 2025–2026 CVEs

- **Cleartext Headers by Design**: Packet headers (source/dest node ID, hop count, packet ID, channel hash) are **never encrypted**, allowing relays without channel keys to forward traffic at the cost of full RF metadata visibility.
- **Channel vs. DM Encryption**: Channels use shared-key **AES-CTR** (128/256-bit) with **no authentication, no integrity check, and no forward secrecy**; the default `LongFast` key (`0x01` / `AQ==`) is publicly documented and must be treated as plaintext. Since `2.5.0`, DMs use **X25519 key agreement + AES-256-CCM**; firmware `2.7.15` ended legacy channel-key DMs. Firmware `2.8.1+` adds **XEdDSA broadcast signing** (`Compatible`/`Balanced`/`Strict`), opt-in AEAD, pubkey-derived node IDs, and off-by-default position/telemetry broadcasts.
- **Critical 2025–2026 CVEs** ([Node Star Hardened Mesh Guide](https://nodestar.net/hardened-mesh-guide.html)):
  - **`CVE-2025-52464`** (CVSS v4 `9.5`, fixed `2.6.11`): Identical vendor-flashed key pairs and low-entropy keygen allowed DM decryption.
  - **`CVE-2025-55292`** (CVSS `8.2`, fixed `2.7.6`): Forged `NodeInfo` packets could impersonate a node and downgrade DMs to the channel key.
  - **`CVE-2025-53627`** (fixed `2.7.15`): Missing flags caused silent DM fallback to channel encryption.
  - **`CVE-2026-42566`** (CVSS `7.5`, fixed `2.7.23`): Malformed input could lock up a device / break iOS BLE management.

## 4. Comparison: Meshtastic vs. MeshCore vs. Reticulum (`RNS`)

- **Meshtastic**: Zero-config client mesh (every radio relays), great for ad-hoc hiker/emergency groups, but busy urban meshes saturate under managed flooding and leak header metadata.
- **MeshCore**: Splits roles strictly — handheld companions never repeat; fixed repeaters flood once to learn routes (up to 64 hops). Uses Ed25519/X25519, though community docs note AES-128-ECB with a 2-byte truncated HMAC ([Off-Grid Mesh Comparison](https://vcsr.io/kb/off-grid-mesh-networking/)).
- **Reticulum (`RNS`)**: Full transport-agnostic cryptographic network stack (LoRa, TCP, Wi-Fi, packet radio) with forward secrecy and no source address on wire packets — stronger threat model at higher setup complexity.

## 5. Concrete Relevance to Our Projects (`id`, `Fleet`, Homelab)

- **Hardware & Off-Grid Telemetry**: Meshtastic `2.7.26` (or hardened `2.8.1+` once stable) is ideal for low-power homelab/out-of-band alerting on RAK4631/Heltec boards _only_ on a private random PSK with MQTT disabled or isolated.
- **Protocol Design Lesson for `id`**: Never ship a public default PSK or unauthenticated CTR mode; Meshtastic's 2025–2026 downgrade CVEs (`CVE-2025-55292`, `CVE-2025-53627`) illustrate why protocol negotiation must reject legacy fallback by default.

## 6. Primary Citations

- [Meshtastic 2.6 Preview: MUI & Next-Hop Routing (Feb 26, 2025)](https://meshtastic.org/blog/meshtastic-2-6-preview/)
- [Meshtastic Official Blog (`2.7` BaseUI & TAK)](https://meshtastic.org/blog/)
- [`meshtastic/firmware` GitHub Releases](https://github.com/meshtastic/firmware/releases)
- [The Hardened Mesh — Node Star Field Guide (Dec 6, 2026)](https://nodestar.net/hardened-mesh-guide.html)
- [Meshtastic Explained — Safeguard.sh (Oct 25, 2026)](https://safeguard.sh/resources/blog/meshtastic-explained-lora-mesh-messaging-channels-encryption-mqtt-bridging-and-how-to-secure-a-node)
- [Off-Grid Mesh Networking Compared (Dec 4, 2026)](https://vcsr.io/kb/off-grid-mesh-networking/)
