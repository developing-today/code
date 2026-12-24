# Briar (`1.5.24`, Oct 2026) & Bramble Protocol Suite: Offline P2P Sync, Tor/Bluetooth/Wi-Fi, Maintenance Mode & Android Trade-Offs

- **Slug**: `briar-1524-and-bramble-2025-2026`
- **Lane**: Lane 2 — Decentralization & Protocols (`decentralization-and-protocols`)
- **Batch**: `lane2-b046` (`research-library-lane2-b046-v1`)
- **Status**: `r2` (Deep Dive)
- **Last Researched**: 2026-12-23
- **Next Refresh**: 2027-06-23
- **Tracking**: `Refs #20785`
- **Related Catalog Items**:
  - [Briar / Bramble Offline Sync vs. SimpleX `v7` & Delta Chat V2 for `id` Android](./briar-bramble-offline-sync-vs-simplex-v7-and-delta-chat-v2-for-id-android-2026.md)
  - [SimpleX Chat (`v6.3`–`v7.1.4`, 2025–2026)](./simplex-chat-v63-to-v714-2025-2026-zero-identifier-smp-queues-pq-double-ratchet-and-trail-of-bits-audit-2026.md)

## 1. Executive Summary & 2026 Maintenance-Mode Inflection

**Briar** is a GPL-licensed, Android-first peer-to-peer encrypted messenger, forum, and blog platform built on the **Bramble** transport and synchronization protocol suite, designed for activists and journalists operating under surveillance or complete internet blackouts ([Briar Wikipedia](<https://en.wikipedia.org/wiki/Briar_(software)>), [OpenHaven Briar Profile](https://openhaven.net/protocols/briar/)).

On **July 15, 2026**, the Briar maintainers announced that the project has entered **maintenance mode** — refuting rumors of an outright shutdown while confirming that development is now limited to essential security updates and bug fixes, exemplified by Android **`1.5.24`** released October 30, 2026 ([Privacy Guides — Briar Maintenance Mode](https://discuss.privacyguides.net/t/briar-is-in-maintenance-mode/39160), [Briar Wikipedia](<https://en.wikipedia.org/wiki/Briar_(software)>)). Despite feature-development slowdown, Bramble remains a reference architecture for delay-tolerant offline sync — cited in IETF [`draft-sharma-oepb-01`](https://datatracker.ietf.org/doc/html/draft-sharma-oepb-01) (Sep 30, 2026) and reused by 2026 derivatives such as Zerion Chat.

## 2. Bramble Architecture & Multi-Transport Sync

- **Zero Central Servers**: Contact lists, private chats, groups, forums, and blogs live in a local encrypted database on each device; contacts are added in person via QR code or out-of-band link with no central directory ([OpenHaven Briar Profile](https://openhaven.net/protocols/briar/)).
- **Transport Agnosticism**: Bramble separates cryptographic message synchronization from transport links, syncing seamlessly across **Tor** (metadata-resistant internet), **local Wi-Fi**, **Bluetooth**, and **removable memory cards** when networks are severed.
- **Async Delivery via Briar Mailbox**: Because pure P2P requires both peers to be online simultaneously, Briar added an optional self-hosted **Briar Mailbox** companion (running on a spare Android phone or Raspberry Pi) that stores encrypted blobs while the primary device is offline.
- **Stack**: Written in Java/Kotlin (Android via F-Droid, Google Play, direct APK; community-maintained Briar Desktop and headless mode).

## 3. Structural Failure Modes & Why Maintenance Mode Happened

1. **No iOS Client (`#445` — "Probably not")**: Apple's background execution limits, Tor daemon constraints, and Bluetooth/Wi-Fi P2P restrictions blocked a viable iOS port, capping mainstream reach ([Briar Wikipedia](<https://en.wikipedia.org/wiki/Briar_(software)>)).
2. **Simultaneous-Online UX Friction & Battery Tax**: Running an embedded Tor onion service continuously on Android drains battery and causes message delivery delays whenever peers are not concurrently online (mitigated but not eliminated by deploying a separate Briar Mailbox).
3. **Maintenance & Sustainability**: Small grant-funded teams (Open Technology Fund / Access Now) struggle to carry multi-transport Android/Desktop + Tor maintenance indefinitely — a cautionary parallel to single-team P2P stacks.

## 4. Cross-Platform, Wasm & Android Implications

- **Android-First Reality**: Briar proves that local-first, delay-tolerant sync over Wi-Fi/Bluetooth/removable media works reliably on Android, **but** mobile OS background policies (Android Doze + iOS background suspension) make always-on onion services painful without an async store-and-forward relay.
- **Wasm / Web**: No web client exists; browsers lack raw Tor/Bluetooth RFCOMM/mDNS transport access.

## 5. Concrete Relevance to `developing-today/code`

- **`id` & Local-First Offline Sync**: Decoupling the **sync protocol** (idempotent encrypted object DAG/offers) from **pluggable transports** (LAN Wi-Fi, Iroh QUIC, removable media/file export, optional async mailbox/relay) is directly reusable for `id` on Android and desktop — without coupling `id` to Tor-only always-on daemons.
- **Async Relay Necessity**: Pair direct P2P (Iroh/Willow) with an optional zero-knowledge encrypted relay/mailbox (similar to Briar Mailbox or SimpleX SMP queues) so mobile peers never miss updates while asleep.

## 6. Primary Citations

- [Briar (software) — Wikipedia (`1.5.24`, Oct 30, 2026 & iOS `#445`)](<https://en.wikipedia.org/wiki/Briar_(software)>)
- [Privacy Guides — Briar Is in Maintenance Mode (Jul 15, 2026)](https://discuss.privacyguides.net/t/briar-is-in-maintenance-mode/39160)
- [OpenHaven — Briar Decentralized Application Profile (Oct 29, 2026)](https://openhaven.net/protocols/briar/)
- [IETF `draft-sharma-oepb-01` — Bramble Protocol Reference (Sep 30, 2026)](https://datatracker.ietf.org/doc/html/draft-sharma-oepb-01)
