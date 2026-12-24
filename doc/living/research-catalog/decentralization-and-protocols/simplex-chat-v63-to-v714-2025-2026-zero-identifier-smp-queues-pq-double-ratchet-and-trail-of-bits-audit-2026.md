# SimpleX Chat (`v6.3`–`v7.1.4`, 2025–2026): Zero-Identifier SMP Queues, Post-Quantum Double Ratchet & Nov 2026 Trail of Bits Security Audit

- **Revision**: `r2` (deep dive)
- **Lane**: Lane 2 — Decentralization & Protocols (`lane2-b045`)
- **Date**: 2026-12-23
- **Tracking**: `Refs #20785`
- **Primary Sources**:
  - [SimpleX Chat — Security Audit by Trail of Bits & Our Security Process (Nov 24, 2026)](https://simplex.chat/blog/20261121-simplex-chat-security-audit-trail-of-bits-security-process.html)
  - [SimpleX Chat — Trail of Bits Security Audit 2026: Findings and Fixes](https://simplex.chat/blog/20261123-trail-of-bits-security-audit-2026-findings.html)
  - [simplex-chat/simplex-chat GitHub Releases (`v7.1.4`, Dec 2026)](https://github.com/simplex-chat/simplex-chat/releases)
  - [SimpleX Chat `v6.3` Release Blog (Mar 8, 2025)](https://simplex.chat/blog/20250308-simplex-chat-v6-3-new-user-experience-safety-in-public-groups.html)

## Executive Summary

**SimpleX Chat** (`simplexmq` Haskell core + native Android/iOS/desktop apps) is the most radical metadata-minimization messaging network in production: it uses **zero user identifiers** (no phone numbers, usernames, or even random long-term public-key IDs), instead routing every pairwise or group conversation over independent, unidirectional **SMP (SimpleX Messaging Protocol)** queues and **XFTP** encrypted file relays. Across 2025–2026 (`v6.3` -> `v7.0.0` -> **`v7.1.4`**, Nov/Dec 2026), SimpleX added reproducible server builds, public-group anti-spam/private-moderation controls, and completed its largest **Trail of Bits security audit (published Nov 24, 2026)** across 16 protocol and client areas—remediating 49 findings (plus 2 post-review fixes in `v7.1.4`) while highlighting the subtle attack surface of untrusted relays in zero-identity networks.

## Protocol Architecture & 2025–2026 Evolution

- **Unidirectional Queues (`SMP` + `XFTP`)**: Each contact pair creates separate send/receive queue addresses on user-selected SMP relays; because no long-term identity key binds queues together, server operators cannot correlate a user's social graph across contacts. Authentication relies on out-of-band invite links/QR codes and connection security codes (`TOB-SMPLXCHAT-11`).
- **2025 Hardening (`v6.3`, Mar 8, 2025)**: Shipped reproducible SMP/XFTP server builds, private group-member reports to moderators (invisible to server operators), self-hosted directory-bot CAPTCHA + profanity filters, chat retention periods, and private media file names.
- **2026 Audit & `v7.0.0` -> `v7.1.4` (Jul–Dec 2026)**: Trail of Bits combined two engineer-weeks with AI-assisted formal modeling across 16 areas (post-quantum double ratchet, SMP, groups/channels, XFTP, calls, desktop remote access, and local secret storage). Half of the high-severity fixes shipped in `v7.0.0` (July 2026), with remaining fixes—and X25519 sender command authorization—shipping in **`v7.1.4`** (Nov/Dec 2026).

## Key Findings from the Nov 2026 Trail of Bits Audit

| Finding ID                 | Severity    | Attack Vector                                                                                                             | Resolution (`v7.0.0`–`v7.1.4`)                                                          |
| :------------------------- | :---------- | :------------------------------------------------------------------------------------------------------------------------ | :-------------------------------------------------------------------------------------- |
| `TOB-SMPLXCHAT-33`         | High        | Compromised relay forged verified admin events by injecting a fake high-role member                                       | Resolved: unauthorized privileged members introduced via relay are rejected             |
| `TOB-SMPLXCHAT-34`         | High        | Compromised relay installed a fake admin/moderator signing key via unsigned member introductions                          | Resolved: strict signature/authorization checks on member introductions                 |
| `TOB-SMPLXCHAT-57`         | Medium      | Verified desktop remote controller bypassed `allowRemoteCommand`, gaining unrestricted host command execution             | Resolved in `v7.x`                                                                      |
| `TOB-SMPLXCHAT-20`         | Medium      | Malicious proxy could replay forwarded commands to destination relay                                                      | Resolved + `TOB-SMPLXCHAT-7` (ratchet state no longer committed after failed body auth) |
| `TOB-SMPLXCHAT-23` / `-48` | Low         | Deleted queues leaked memory permanently in `queues`/`links` maps; `ipAddressProtected` ignored `socksMode` under SMOnion | Resolved (`v7.1.4` also fixed iOS per-session Tor circuit reset)                        |
| PQ KEM Handshake Binding   | Future Work | Binding KEM public key and ciphertext into handshake/security code                                                        | Accepted for a future breaking protocol-version upgrade                                 |

## Relevance to `developing-today/code`

SimpleX's 2026 audit reinforces the exact same architectural invariant surfaced in Matrix `CVE-2026-45056`: **whenever a decentralized protocol relies on untrusted relays for group membership or member introductions, every privilege grant and signing-key introduction must be cryptographically authorized by existing verified members—never trusted from relay framing**.

## Related Research

- Starter synthesis: [SimpleX `v7.1.4` Zero-ID Relay Audit Lessons vs. Matrix 2.0 & Delta Chat V2 for `id`](./simplex-v714-zero-id-relay-audit-lessons-vs-matrix-20-and-delta-chat-v2-for-id-2026.md)
- Companion E2EE & metadata-resistant stacks: [Matrix 2.0, `matrix-rust-sdk` (`0.19.1`) & `vodozemac` (`0.11.2`)](./matrix-2-0-simplified-sliding-sync-msc4186-native-oidc-matrix-rust-sdk-0191-and-vodozemac-0112-2026.md), [Delta Chat V2 & Webxdc over Iroh](./delta-chat-v2-248-to-2691-chatmail-relays-and-webxdc-sandboxed-p2p-mini-apps-over-iroh-2026.md), [Arti (`1.4`–`2.9`) Rust Tor](./arti-14-to-29-2025-2026-rust-tor-cgo-conflux-onion-services-and-relay-milestone-2026.md), and [Veilid (`0.5`–`0.6`)](./veilid-05-to-06-2025-2026-rust-onion-routed-p2p-private-routes-dht-vld1-ml-dsa-and-iroh-hybrid-2026.md)
