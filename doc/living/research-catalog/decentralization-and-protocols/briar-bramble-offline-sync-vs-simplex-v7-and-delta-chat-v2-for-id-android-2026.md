# Briar / Bramble Offline Sync vs. SimpleX `v7` & Delta Chat V2 for `id` Android

- **Slug**: `briar-bramble-vs-simplex-deltachat-starter`
- **Lane**: Lane 2 — Decentralization & Protocols (`decentralization-and-protocols`)
- **Batch**: `lane2-b046` (`research-library-lane2-b046-v1`)
- **Status**: `r1` (Starter Synthesis)
- **Last Researched**: 2026-12-23
- **Next Refresh**: 2027-06-23
- **Tracking**: `Refs #20785`
- **Related Catalog Items**:
  - [Briar (`1.5.24`, Oct 2026) & Bramble Deep Dive](./briar-1524-and-bramble-2025-2026-offline-p2p-sync-tor-bluetooth-maintenance-mode-and-android-tradeoffs-2026.md)
  - [SimpleX Chat (`v6.3`–`v7.1.4`, 2025–2026)](./simplex-chat-v63-to-v714-2025-2026-zero-identifier-smp-queues-pq-double-ratchet-and-trail-of-bits-audit-2026.md)

## Comparison Matrix

| Dimension                      | Briar (`1.5.24`, Maintenance Mode)                 | SimpleX Chat (`v7.1.4`)              | Delta Chat V2 (`2.69.1`)                       |
| :----------------------------- | :------------------------------------------------- | :----------------------------------- | :--------------------------------------------- |
| **Offline / No-Internet Sync** | Native (Bluetooth, Wi-Fi, SD card)                 | No (requires SMP relay reachability) | Limited (chatmail/SMTP-IMAP + Webxdc Iroh LAN) |
| **Async Mobile Delivery**      | Requires self-hosted Briar Mailbox                 | Native unidirectional SMP queues     | Native IMAP/chatmail push                      |
| **Platform Coverage**          | Android + Desktop (no iOS)                         | Android, iOS, Desktop                | Android, iOS, Desktop                          |
| **Lesson for `id`**            | Transport-agnostic Bramble sync + file-drop export | Zero-ID encrypted async relay queues | Pragmatic hybrid relay + direct Iroh P2P       |
