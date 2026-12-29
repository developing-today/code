# Briar / Bramble Offline Sync vs. SimpleX `v7` & Delta Chat V2 for `id` Android

- **Slug**: `briar-bramble-vs-simplex-deltachat-starter`
- **Lane**: Lane 2 — Decentralization & Protocols (`decentralization-and-protocols`)
- **Batch**: `lane2-b046` (`research-library-lane2-b046-v1`)
- **Status**: `r2` (promoted from `r1` starter synthesis — primary-source grounded architecture, audit lessons, and `id` Android blueprint)
- **Last Researched**: `2026-12-26`
- **Next Refresh**: `2027-06-26`
- **Tracking**: `Refs #20785`
- **Related Catalog Items**:
  - [Briar (`1.5.24`, Oct 2026) & Bramble Deep Dive](./briar-1524-and-bramble-2025-2026-offline-p2p-sync-tor-bluetooth-maintenance-mode-and-android-tradeoffs-2026.md)
  - [SimpleX Chat (`v6.3`–`v7.1.4`, 2025–2026)](./simplex-chat-v63-to-v714-2025-2026-zero-identifier-smp-queues-pq-double-ratchet-and-trail-of-bits-audit-2026.md)
  - [Delta Chat V2 (`2.48`–`2.69.1`), Chatmail Relays & Webxdc Sandboxed P2P Mini-Apps over Iroh](./delta-chat-v2-248-to-2691-chatmail-relays-and-webxdc-sandboxed-p2p-mini-apps-over-iroh-2026.md)

## Executive Summary

Designing **`id`** for Android (alongside desktop and browser peers) forces an architectural choice between **pure server-free offline sync**, **zero-identifier async relay queues**, and **pragmatic hybrid relay + direct P2P**. Comparing **Briar `1.5.24` / Bramble** (entered maintenance mode Jul 2026), **SimpleX Chat `v7.1.4`** (post-Nov 2026 Trail of Bits audit), and **Delta Chat V2 `2.69.1`** (Chatmail relays + embedded Iroh Webxdc) exposes a clear design lesson for `id`:

- **Do not couple everyday mobile sync to always-on Tor onion services** (Briar's battery tax, simultaneous-online friction, and iOS impossibility drove its maintenance-mode ceiling).
- **Adopt Bramble's transport-agnostic sync + removable-media/LAN fallback** as an optional offline layer, **SimpleX's strict cryptographic authorization invariants** (never trusting relay framing for membership/role changes), and **Delta Chat V2's hybrid model** (lightweight encrypted store-and-forward relays for sleeping mobile devices paired with direct **Iroh QUIC** for low-latency realtime sync).

## Comparative Matrix (Late 2026 State)

| Dimension                  | Briar (`1.5.24`, Maintenance Mode)                                                                      | SimpleX Chat (`v7.1.4`)                                                                              | Delta Chat V2 (`2.69.1`)                                                                             |
| :------------------------- | :------------------------------------------------------------------------------------------------------ | :--------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------- |
| Project Status (Dec 2026)  | Maintenance mode (Jul 2026; security/Tor fixes only; Desktop `0.6.5-beta`, Mailbox `1.0.9`)             | Active; post-Nov 2026 Trail of Bits audit (49 findings remediated across `v7.0.0`–`v7.1.4`)          | Active; Rust `chatmail/core` `2.69.0`, always-on E2EE, AutoCrypt v2 PFS/PQC roadmap                  |
| Offline / No-Internet Sync | Native contact-to-contact sync over Bluetooth (~10–30 m), local Wi-Fi, and USB/SD removable drives      | No (requires SMP/XFTP relay reachability)                                                            | Limited (LAN multi-device/Webxdc over Iroh; async relies on Chatmail SMTP/IMAP relays)               |
| Async Mobile Delivery      | Requires separate always-on **Briar Mailbox** device (otherwise both peers must be online concurrently) | Native unidirectional **SMP** + **XFTP** encrypted async queues                                      | Native multi-path **Chatmail** relays + standard mobile push                                         |
| Metadata & Identity Model  | Zero central servers; Tor hides IPs online; QR/BQP in-person verification; no password reset            | **Zero user identifiers** (no long-term public key across contacts); separate pairwise SMP queues    | Random throwaway Chatmail addresses; QR/invite verification; multi-relay routing reduces correlation |
| Platform & Packaging       | Android-first (F-Droid/APK/Play) + Desktop beta (no BT/removable drives); **no iOS**                    | Android, iOS, Desktop (`simplexmq` Haskell core)                                                     | Android (~20 MB ABI-split F-Droid APK), iOS, Desktop, TUI (`libdeltachat` Rust core + JSON-RPC)      |
| Audit & Security Posture   | GPLv3, Cure53-audited Bramble protocol; no general crowd-relay mesh                                     | Trail of Bits 2026 audit exposed untrusted-relay forgery (`TOB-SMPLXCHAT-33`/`-34`), fixed in `v7.x` | Webxdc zero-internet ZIP sandbox hardened in `2.65`–`2.69.1`; explicit IP-leak proxy toggles         |

## Protocol Mechanics & Architectural Trade-Offs

### 1. Briar / Bramble: Transport-Agnostic Delay-Tolerant Sync

- **Bramble Protocol Suite**: Separates cryptographic sync records from transports, using BQP (QR code key exchange) and the Bramble Handshake Protocol (`briar://` links) to sync idempotent encrypted messages over Tor, local Wi-Fi, Bluetooth (contact-to-contact, not a stranger-hopping mesh), or USB/SD cards.
- **Why Mobile UX Suffers**: Android Doze kills background daemons unless Briar holds persistent foreground services, running an embedded Tor onion service drains battery, signing out on reboot halts message receipt until re-login, and Apple's background/Tor restrictions blocked an iOS port indefinitely (`#445`). Briar Mailbox partially mitigates offline receipt but requires users to maintain a second always-on device.

### 2. SimpleX `v7.1.4`: Zero-Identifier Queues & Untrusted-Relay Hardening

- **Unidirectional SMP Queues**: Every contact pair uses independent send/receive queue addresses with zero shared user ID, preventing server-side social-graph correlation.
- **Critical Nov 2026 Trail of Bits Audit Lesson**: High-severity findings `TOB-SMPLXCHAT-33` and `TOB-SMPLXCHAT-34` showed that a compromised relay could inject forged admin events or unsigned moderator signing keys into a group. SimpleX remediated these in `v7.0.0`–`v7.1.4` by requiring cryptographic authorization from existing verified members—a mandatory invariant for any relay-assisted decentralized protocol.

### 3. Delta Chat V2 `2.69.1`: Hybrid Chatmail Relays + Embedded Iroh Webxdc

- **Dumb Encrypted Packet Relays**: Repurposes minimal SMTP/IMAP Chatmail relays strictly as encrypted store-and-forward buffers with multi-path delivery across multiple relays (`2.48+`) and tiny ops tooling (`cmrelayinfo`, `cmping`, `cmtop`).
- **Embedded Iroh + Webxdc Sandbox**: `libdeltachat` embeds **Iroh QUIC** for ephemeral low-latency P2P channels inside zero-internet `.xdc` ZIP mini-apps while keeping Android ABI-split APKs around ~20 MB—proving Rust + Iroh stays mobile-lean when paired with an async relay tier.

## Failure Modes & Cross-Platform / Wasm / Android Implications

1. **Always-On Mobile Daemon Battery Drain**: Requiring Android devices to stay awake as Tor hidden services or always-on P2P listeners fails mainstream reliability; an encrypted async store-and-forward relay (self-hostable on `Fleet`) is essential for sleeping phones.
2. **Untrusted Relay Privilege Injection**: Never trust relay-delivered membership, role, or key-rotation framing without end-to-end signatures rooted in verified group members (SimpleX `TOB-SMPLXCHAT-33`/`-34`).
3. **Direct P2P IP Exposure**: Direct Iroh QUIC hole-punching reveals peer IP addresses to chat partners; `id` Android must expose a Delta Chat-style "relay-only / proxy" privacy toggle for sensitive contexts.
4. **Wasm / Browser Parity**: Neither Briar (Tor/Bluetooth) nor native Haskell `simplexmq` targets browsers cleanly, whereas a Rust core with JSON-RPC/UniFFI bindings + Iroh WebSocket relay fallback (mirroring Delta Chat's Rust core) spans Android, iOS, Desktop, and `wasm32`.

## Verified Facts vs Vendor Claims vs Speculation

- **Verified Facts**:
  - Briar entered maintenance mode in July 2026 (security/bug fixes only), released Android `1.5.24` (Oct 30, 2026) and Desktop `0.6.5-beta` (Feb 2026), remains Android/Desktop-only (no iOS), and syncs contact-to-contact via Tor, Wi-Fi, Bluetooth (~10–30 m), and USB/SD removable drives (with optional Briar Mailbox `1.0.9`).
  - SimpleX Chat published its Nov 24, 2026 Trail of Bits security audit covering 16 areas and remediating 49 findings across `v7.0.0`–`v7.1.4`, including `TOB-SMPLXCHAT-33` and `TOB-SMPLXCHAT-34` (untrusted relay admin/key injection).
  - Delta Chat V2 (`2.48`–`2.69.1`, Nov 18, 2026) runs on Rust `chatmail/core` with JSON-RPC bindings, always-on E2EE, multi-path Chatmail relays, embedded Iroh QUIC for Webxdc `.xdc` sandboxed mini-apps, and ~20 MB ABI-split F-Droid APKs.
- **Vendor / Community Claims**:
  - Briar and privacy reviewers highlight Bramble's Cure53 audit and unmatched blackout resilience when all internet links are severed; Delta Chat highlights AutoCrypt v2's PFS/PQC roadmap announced at FOSDEM 2026.
- **Speculation & Open Design Decisions for `id`**:
  - Whether `id` Android should add Bluetooth/Wi-Fi Direct offline bundle exchange (Bramble-style) in Phase 2 or prioritize encrypted file-drop export + LAN mDNS Iroh sync first depends on real-world user demand vs Android Bluetooth permission complexity.

## Relevance to `developing-today/code` (`id`, Roc, Launchpad, Super, Fleet)

- **`id` Android & Core**: Combine **Delta Chat's hybrid Rust + Iroh + async relay architecture**, **Bramble's transport-agnostic sync + file-drop/LAN offline export**, and **SimpleX's cryptographically verified membership invariants** (`TOB-SMPLXCHAT-33`/`-34` lessons), shipping ABI-split Android builds with an explicit relay-only IP-privacy toggle.
- **`Fleet` & `Super`**: Self-host lightweight, zero-knowledge encrypted async store-and-forward relays (alongside `iroh-relay`) on `Fleet`/`Super` so sleeping `id` Android/iOS peers receive updates reliably without a separate Briar Mailbox device.
- **`Roc` & `Launchpad`**: Delta Chat's `.xdc` zero-internet ZIP sandbox over ephemeral Iroh channels validates `id` + `ROC Arcade`'s model for distributing untrusted, peer-synced interactive cartridges safely.

## Primary Citations

- [Briar Official Site (`1.5.24`, Oct 30, 2026 & Maintenance Mode)](https://briarproject.org/)
- [Privacy Guides — Briar Is in Maintenance Mode (Jul 15, 2026)](https://discuss.privacyguides.net/t/briar-is-in-maintenance-mode/39160)
- [PrivacyGear — Briar `1.5.24` Technical Guide (Nov 6, 2026)](https://privacygear.nl/en/guides/briar-guide/)
- [SimpleX Chat — Trail of Bits Security Audit 2026: Findings and Fixes (Nov 2026)](https://simplex.chat/blog/20261123-trail-of-bits-security-audit-2026-findings.html)
- [Delta Chat Desktop `CHANGELOG.md` (`2.48`–`2.69.1`)](https://github.com/deltachat/deltachat-desktop/blob/main/CHANGELOG.md)
- [Companion Catalog Article — Briar `1.5.24` & Bramble Deep Dive](./briar-1524-and-bramble-2025-2026-offline-p2p-sync-tor-bluetooth-maintenance-mode-and-android-tradeoffs-2026.md)
- [Companion Catalog Article — SimpleX Chat `v6.3`–`v7.1.4` & Trail of Bits Audit](./simplex-chat-v63-to-v714-2025-2026-zero-identifier-smp-queues-pq-double-ratchet-and-trail-of-bits-audit-2026.md)
- [Companion Catalog Article — Delta Chat V2 & Webxdc over Iroh](./delta-chat-v2-248-to-2691-chatmail-relays-and-webxdc-sandboxed-p2p-mini-apps-over-iroh-2026.md)
