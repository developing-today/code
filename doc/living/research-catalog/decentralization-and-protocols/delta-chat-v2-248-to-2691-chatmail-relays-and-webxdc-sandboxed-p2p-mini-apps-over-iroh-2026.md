# Delta Chat V2 (`2.48`–`2.69.1`), Chatmail Relays & Webxdc Sandboxed P2P Mini-Apps over Iroh (2025–2026)

- **Revision**: `r2` (deep dive)
- **Lane**: Lane 2 — Decentralization & Protocols (`lane2-b044`)
- **Date**: 2026-12-23
- **Tracking**: `Refs #20785`
- **Primary Sources**:
  - [Delta Chat Official Blog](https://delta.chat/en/blog)
  - [deltachat/deltachat-desktop `CHANGELOG.md`](https://github.com/deltachat/deltachat-desktop/blob/main/CHANGELOG.md)
  - [Delta Chat Forum — P2P and Proxy Settings / IP Privacy](https://forum.delta.chat/t/p2p-and-proxy-settings-don-t-risk-leaking-ip/4274)
  - [Feld — Delta Chat Technical Overview (Mar 2025)](https://blog.feld.me/posts/2025/03/deltachat-is-actually-good-though/)
  - [Delta Chat Fediverse Engineering Updates (`@delta@chaos.social`)](https://fe.disroot.org/@delta@chaos.social)
  - [Chatmail PyPI Operations Tooling (`hpk`)](https://pypi.org/user/hpk/)

## Executive Summary

Between late 2024 and November 2026, **Delta Chat** evolved from a traditional Autocrypt email client into a **zero-phone-number, relay-federated P2P messaging and mini-app runtime** built on a shared Rust core (`chatmail/core` / `libdeltachat`). **Delta Chat V2** (August 2025 onward) enforced always-on end-to-end encryption by default, while the March–November 2026 releases (**`2.48`** through **`2.69.1`**, Nov 18, 2026) introduced **near-zero server metadata**, **multi-path delivery across multiple Chatmail relays**, **native WebRTC audio/video calls** backed by Rust `chatmail-turn` relays, and **Iroh-powered realtime P2P channels** inside sandboxed **Webxdc** `.xdc` mini-apps.

## 2024–2026 Architecture & Release Timeline

| Milestone                 | Date         | Core Technical Shift                                                                                                                                                                                                    |
| :------------------------ | :----------- | :---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Iroh Realtime Integration | Nov 2024     | Embedded **Iroh** QUIC P2P networking inside `libdeltachat` for ephemeral Webxdc realtime state sync and local multi-device account transfer                                                                            |
| JSON-RPC Core Bindings    | Feb 2025     | Added language-agnostic JSON-RPC interface to Rust `chatmail/core` alongside legacy CFFI, decoupling UI shells (Desktop/Electron, Android, iOS, TUI)                                                                    |
| Delta Chat V2             | Aug 2025     | Enforced E2EE always-on by default, retiring legacy unencrypted email-compatibility flows for Chatmail profiles                                                                                                         |
| FOSDEM 2026 & `2.48+`     | Feb–Mar 2026 | Announced **AutoCrypt v2** (adding forward secrecy and post-quantum cryptography); shipped near-zero server metadata, multi-path multi-relay delivery, group descriptions, and native WebRTC calls over `chatmail-turn` |
| `2.65.0`–`2.69.1`         | Nov 2026     | Pinned messages, resilient decentralized onboarding, Webxdc security hardening (blocking unfocused dialog triggers and empty-name locale leaks), Electron 45, and Core `2.69.0` (Nov 18, 2026)                          |

## Chatmail Relays: Email Infrastructure as Dumb Encrypted Packet Routers

Rather than inventing a greenfield federated directory protocol, Delta Chat V2 repurposes minimal SMTP/IMAP **Chatmail relays** strictly as store-and-forward encrypted packet buffers:

- **Zero Identity Directory**: Accounts require no phone number, government ID, or global username registry; onboarding creates a random throwaway address on a Chatmail relay and exchanges verified key material out-of-band (QR code or invite link).
- **Cryptography**: Baseline V2 profiles use **Ed25519 / Curve25519 + AES-128** via Autocrypt, with **AutoCrypt v2** (announced at FOSDEM 2026) introducing **Perfect Forward Secrecy (PFS)** and **Post-Quantum Cryptography (PQC)** upgrades.
- **Multi-Path Resilience (`2.48+`)**: Clients can route traffic across multiple relays simultaneously, reducing single-relay metadata correlation and surviving individual relay outages.
- **Operations Tooling**: The Chatmail ecosystem ships dedicated Python/CLI operators' tools—`cmrelayinfo` (advertises Iroh relay and TURN capabilities alongside mail endpoints), `cmping`, `cmtop`, and `cmlxc`—making self-hosted relay fleets auditable and lightweight.

## Webxdc: Sandboxed Offline-First `.xdc` Mini-Apps over Iroh

**Webxdc** treats collaborative mini-apps as self-contained **`.xdc` ZIP archives** (HTML/CSS/JS + manifest) distributed directly inside encrypted chat threads:

- **Strict Network Sandbox**: A running Webxdc app has **zero direct internet access** (no `fetch`, no WebSockets, no external CDNs). All persistent state updates flow through `window.webxdc.sendUpdate()`, which rides over the chat's encrypted message transport.
- **Ephemeral Iroh Realtime Channels**: For low-latency interactive workloads (collaborative editors, shared whiteboards, turn-based or real-time multiplayer games—demonstrated by running **Quake III Arena** multiplayer over Iroh inside a Delta Chat room), `libdeltachat` opens an ephemeral **Iroh QUIC P2P** channel scoped to the Webxdc instance and chat peers.
- **2026 Security Hardening (`2.65`–`2.69.1`)**: Hardened the Webxdc host container against UI-redressing/focus-stealing attacks by blocking unfocused dialog triggers and closing an empty-name locale-leak vector.

## Privacy, Threat-Model & Packaging Trade-Offs

1. **IP Exposure vs. Low Latency**: Direct P2P transport (Iroh QUIC hole-punching and WebRTC ICE candidates) can expose peer IP addresses to other chat participants. Delta Chat exposes explicit controls to disable Webxdc realtime channels or force relay-only TURN routing for users operating behind proxies or Tor.
2. **Binary Footprint Discipline**: Embedding Iroh and Rust crypto increases dependency count, yet platform-specific F-Droid APKs remain around **~20 MB** (and `2.33` trimmed **11 MB** compared to Delta Chat `1.0`'s 64 MB APK), demonstrating that Rust + Iroh P2P stacks can stay lean on mobile when aggressively split by ABI.

## Relevance to `developing-today/code`

Delta Chat's architecture is one of the strongest production proofs of **Iroh as an embedded transport layer** inside an offline-first Rust core. Its **Webxdc `.xdc` ZIP sandbox** model—zero internet access, host-mediated persistence, optional ephemeral Iroh realtime channels—closely parallels how `id` and the ROC Arcade program can distribute untrusted, peer-synced interactive modules safely.

## Related Research

- Starter synthesis: [Webxdc ZIP Sandbox over Iroh vs. ROC Arcade Cartridge Distribution for `id`](./webxdc-zip-sandbox-over-iroh-vs-roc-arcade-cartridge-distribution-for-id-2026.md)
- Underlying P2P transport: [Iroh 1.0 & `iroh-blobs` (`0.90`–`1.0`)](./iroh-1-0-and-iroh-blobs-090-to-10-2025-2026-irpc-connection-pool-provider-events-and-modular-protocols-2026.md)
- Alternative P2P app distribution: [Holepunch Hypercore 10, Autobase, Bare & Pear (2025–2026)](./holepunch-hypercore-10-autobase-bare-and-pear-2025-2026-multiwriter-merkle-logs-embeddable-js-runtime-and-p2p-app-delivery-2026.md)
- Onion-routed comparison: [Arti (`1.4`–`2.9`) Rust Tor](./arti-14-to-29-2025-2026-rust-tor-cgo-conflux-onion-services-and-relay-milestone-2026.md) & [Veilid (`0.5`–`0.6`)](./veilid-05-to-06-2025-2026-rust-onion-routed-p2p-private-routes-dht-vld1-ml-dsa-and-iroh-hybrid-2026.md)
