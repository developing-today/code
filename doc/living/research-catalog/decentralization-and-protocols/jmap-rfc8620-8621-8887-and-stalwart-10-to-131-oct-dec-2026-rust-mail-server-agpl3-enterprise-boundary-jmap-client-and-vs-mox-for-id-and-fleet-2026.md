# JMAP (`RFC 8620` / `8621` / `8887`) & Stalwart `1.0`–`1.3.1` (Oct–Dec 2026) — Rust All-in-One Federated Mail Server, AGPL-3.0 / SELv2 Open-Core Boundary, `jmap-client`, and vs. `mox` for `id` & `Fleet`

- **Category:** Decentralization & Protocols (`research-library-lane2`)
- **Primary Sources:** [`stalwartlabs/jmap-client` (GitHub)](https://github.com/stalwartlabs/jmap-client), [Stalwart Roadmap (stalw.art, updated Dec 21, 2026)](https://stalw.art/blog/roadmap/), [Stalwart Labs Directory & Release Timeline (`1.0`–`1.3.0`, emailexpert)](https://emailexpert.com/directory/stalwart-labs/), [Stalwart `v1.3.1` Release Mirror (Dec 17, 2026)](https://sourceforge.net/projects/stalwart-mail-server.mirror/files/v1.3.1/stalwart-x86_64-apple-darwin.tar.gz.sha256/download), [Choosing a Self-Hosted Mail Server in 2026 (`Stalwart`, `mox`, `mailcow`, AhaSend, Oct 22, 2026)](https://ahasend.com/blog/choosing-self-hosted-mail-server-2026-ten-complete-servers-compared), [Stalwart vs. Mailu (`1.0.0` Upgrade Breaking Changes, Jabali Panel, Nov 21, 2026)](https://jabali-panel.com/blog/stalwart-vs-mailu/), [Stalwart JMAP Archival & Storage Overview (Dec 10, 2026)](https://hostedsoftware.org/tools/stalwart-jmap/)
- **Last Verified:** 2026-12-28
- **Tracking:** `Refs #20785`

## Executive Summary

**JMAP** (JSON Meta Application Protocol — `RFC 8620` Core, `RFC 8621` Mail, `RFC 8887` WebSocket subprotocol) replaces IMAP's stateful TCP command-response model with batched JSON-over-HTTP/HTTPS (and WebSocket/EventSource push), dramatically reducing mobile/offline sync round trips while preserving open email federation. In Q4 2026, **Stalwart** (`stalwartlabs/stalwart`), the flagship Rust all-in-one JMAP/IMAP/SMTP/CalDAV/CardDAV/WebDAV server, reached **`1.0.0` (Oct 26, 2026)** and iterated rapidly to **`1.3.0` (Dec 14, 2026)** (adding open-source booking pages and meeting polls) and **`1.3.1` (Dec 17, 2026)**.

For `developing-today/code` (`id` mail/directory integration and `Fleet` self-hosted infrastructure), Stalwart pairs cleanly with our Rust/S3/PostgreSQL/FoundationDB stack and official `stalwartlabs/jmap-client` crate, **but** requires explicit awareness of three constraints: (1) its **AGPL-3.0 + SELv2 open-core boundary** (multi-tenancy, read replicas, sharding, SCIM, archiving, live telemetry, and LLM spam filtering are Enterprise-only), (2) a **non-in-place breaking migration from `0.16.x` to `1.0.0`**, and (3) a **Fiduciary CLA** for upstream contributors. For single-tenant permissive self-hosting without JMAP, NLnet-funded **`mox`** (Go, MIT) remains the cleanest zero-copyleft alternative.

## JMAP Protocol Architecture & Standards

- **Core (`RFC 8620`):** Stateless HTTP/HTTPS JSON RPC with method-call batching and back-references (`#resultReference`), letting a client fetch mailbox state, query message IDs, and retrieve message headers/bodies in a **single HTTP round trip**. Uses opaque `state` strings per object type (`Email/changes`, `Mailbox/changes`) for delta synchronization.
- **Mail (`RFC 8621`):** Standardizes mailboxes, threads, messages, submissions, identities, and vacation responses over JMAP Core without IMAP's custom grammar, UIDVALIDITY resets, or persistent idle TCP sockets.
- **Push & Real-Time (`RFC 8887` & EventSource):** Supports `JMAP over WebSocket` (`RFC 8887`), HTTP Server-Sent Events (`EventSource`), and WebPush (`RFC 8030` / `RFC 8291`), making it a natural fit for battery-constrained Android clients (via UnifiedPush/WebPush) and Cloudflare Workers / Wasm browser clients.
- **Extensions:** Sieve script management (`DRAFT-SIEVE-14`), plus JMAP for Calendars, Contacts, and File Storage (explicitly on Stalwart's post-1.0 roadmap alongside existing CalDAV/CardDAV/WebDAV compatibility).

## Stalwart `1.0`–`1.3.1` (Oct–Dec 2026) Architecture & Evolution

### Unified Rust Server & Pluggable Storage

The standalone `stalwartlabs/jmap-server` repo was archived in October 2024 and consolidated into `stalwartlabs/stalwart`, a single Rust binary covering:

- **Protocols:** JMAP, IMAP4rev2, POP3, SMTP (with DKIM automatic key rotation, SPF, DMARC, MTA-STS, DANE, TLS-RPT, REQUIRETLS), CalDAV, CardDAV, and WebDAV.
- **Storage Backends:** Pluggable data/blob stores supporting **RocksDB, SQLite, PostgreSQL, MySQL, FoundationDB, and S3-compatible object storage** (directly compatible with Cloudflare R2, Garage, or SeaweedFS for blob offload).
- **Resource Footprint & Security:** Runs small deployments (5–10 users) from ~1 GB RAM and 1 CPU core with built-in statistical/rule-based spam/phishing filtering, encryption at rest (S/MIME or OpenPGP), and built-in ACME TLS.
- **2026 Release Cadence:**
  - `0.16.0` (Apr 20, 2026): Rewritten WebUI, JMAP management, DNS automation (breaking changes).
  - `1.0.0` (Oct 26, 2026): First stable release with revised storage layout; **existing `0.16.x` deployments cannot upgrade in place** (requires migration). Published vendor benchmarks against Postfix 3.11 + Dovecot 2.4 on Azure hardware (_vendor-run benchmark; not independently replicated_).
  - `1.1.1` (Nov 16, 2026) → `1.2.2` → `1.3.0` (Dec 14, 2026, open-source booking pages & meeting polls) → `1.3.1` (Dec 17, 2026).

### Open-Core Licensing Boundary & Audit Posture

- **Dual License (`AGPL-3.0` / `SELv2`):** ~85% of features ship under **AGPL-3.0**; ~15% require the proprietary **Stalwart Enterprise License v2** (`€2.00` down to `€0.89`/mailbox/year, or a `$5/month` sponsor license). Contributors must sign a **Fiduciary Contributor License Agreement (FCLA)**.
- **Enterprise-Only Features:** Multi-tenancy, read replicas, sharding, SCIM provisioning, archiving, LLM spam classifier, custom branding, and live telemetry. Note that basic clustering is available, while horizontal read-replica/sharded multi-tenant scale sits behind `SELv2`.
- **Security Audit Caveat:** Radically Open Security audited Stalwart `0.13.2` (Oct 7, 2025 retest: 2 high + 5 low findings initially, 6 resolved and 1 low quota issue remaining). That report is a **dated pre-1.0 assessment**, not a certification of `1.0`–`1.3.1`.
- **Webmail Gap:** Stalwart does not yet ship built-in webmail (planned post-1.0), requiring external JMAP/IMAP clients.

### Rust Client Ecosystem (`stalwartlabs/jmap-client`)

`stalwartlabs/jmap-client` provides a native Rust implementation of `RFC 8620` (Core), `RFC 8621` (Mail), `RFC 8887` (WebSocket), `EventSource` streams, and `DRAFT-SIEVE-14`, with both async (default) and optional `blocking` Cargo features—making it straightforward to integrate JMAP sync into `id` Rust crates or CLI/bridge services.

## Comparison: Stalwart `1.3.1` vs. `mox` (`0.0.17`) vs. `mailcow`

| Dimension                            | Stalwart `1.3.1` (Dec 2026)                                              | `mox` `0.0.17` (Aug 2026)                                          | `mailcow` (`2026-09a`)                                                               |
| ------------------------------------ | ------------------------------------------------------------------------ | ------------------------------------------------------------------ | ------------------------------------------------------------------------------------ |
| Language & Footprint                 | Single Rust binary (~1 GB RAM for 5–10 users)                            | Single Go binary (~512 MB RAM, 2 config files)                     | Docker Compose bundle (Postfix/Dovecot/Rspamd/SOGo/MariaDB/Redis; ~6 GiB RAM + swap) |
| License                              | **AGPL-3.0** (~85% OSS) + **SELv2** Enterprise (~15%) + FCLA             | **MIT** (100% permissive, NLnet-funded)                            | GPL-3.0 (paid support/hosting)                                                       |
| Protocols                            | JMAP, IMAP4rev2, POP3, SMTP, CalDAV, CardDAV, WebDAV                     | IMAP4rev2, SMTP, early webmail, webhooks (no JMAP/POP3/CalDAV yet) | IMAP, POP3, SMTP, ManageSieve, CalDAV, CardDAV, ActiveSync, SOGo webmail             |
| Storage & Scale                      | RocksDB, SQLite, Postgres, MySQL, FoundationDB, S3                       | Local filesystem / SQLite-style single host                        | MariaDB + local maildir                                                              |
| Clustering / Multi-Tenant            | Clustering OSS; multi-tenancy, sharding & read replicas Enterprise       | Single-node only                                                   | Single-node only                                                                     |
| Best Fit for `developing-today/code` | `Fleet`/homelab JMAP+S3/Postgres mail server & `id` JMAP protocol target | Ultra-lean permissive MIT self-hosted SMTP/IMAP relay              | Traditional Docker groupware appliance (heavy for Talos)                             |

## Concrete Relevance to `developing-today/code` (`id` & `Fleet`)

1. **Adopt JMAP (`RFC 8620`/`8621`/`8887`) as the Federated Mail Sync Contract for `id`:** Using `stalwartlabs/jmap-client` (or clean-room JMAP JSON over HTTP/3 + WebSocket/UnifiedPush) gives `id` single-round-trip delta sync (`state` tokens) and clean browser/Wasm/Android compatibility without implementing stateful IMAP parsers.
2. **Self-Host Stalwart `1.3.1+` on Talos / `Fleet` with PostgreSQL + S3/R2 Blob Storage:** For single-tenant homelab or `Fleet` mail/calendar/contacts, Stalwart's AGPL-3.0 Community edition covers JMAP, IMAP4rev2, SMTP (DANE/MTA-STS/DKIM auto-rotation), CalDAV/CardDAV, and S3 blob offload without needing Enterprise multi-tenancy. Pin `1.3.1+` (avoid `0.16.x` due to the non-in-place `1.0` migration).
3. **Keep `mox` as the Permissive MIT Fallback:** If `Fleet` ever needs an embeddable or non-copyleft transactional SMTP/IMAP daemon with webhooks and per-account suppression lists, `mox` avoids AGPL-3.0 and Enterprise feature gating entirely.

## Related Catalog Entries

- [Delta Chat v2 (`2.48`–`2.69.1`): Chatmail Relays & WebXDC Sandboxed P2P Mini-Apps over Iroh (2026)](./delta-chat-v2-248-to-2691-chatmail-relays-and-webxdc-sandboxed-p2p-mini-apps-over-iroh-2026.md)
- [ACME ARI (`RFC 9773`), `dns-persist-01` & Let's Encrypt 2025–2026 for `Fleet`, `Launchpad` & `id`](./acme-ari-rfc9773-dns-persist-01-and-lets-encrypt-2025-2026-6-day-ip-certs-45-day-lifetimes-tls-client-eku-removal-and-rust-acme-clients-for-fleet-launchpad-and-id-2026.md)
- [OpenPGP v6 (`RFC 9580`) & PQC (`RFC 9980`): Sequoia-PGP, rPGP & GnuPG (2026)](./openpgp-v6-rfc9580-and-pqc-rfc9980-2026-sequoia-pgp-rpgp-gnupg-2523-gpg-fail-and-keyserver-gaps-for-id-launchpad-and-nix-2026.md)
- [Hickory DNS `0.26.0`–`0.26.4` (Dec 2026): DoQ, DoH3, `RFC 9539` & DNSSEC Hardening](./hickory-dns-0260-to-0264-dec-2026-doq-doh3-rfc9539-android-dns-cloudflare-h3-grease-and-dnssec-cve-hardening-for-iroh-id-and-fleet-2026.md)
- [UnifiedPush, WebPush (`RFC 8030`/`8291`), VAPID, Sunup & `ntfy` `v2.3.9` Clustering for `id` Android & `Fleet` (2026)](./unifiedpush-webpush-rfc8030-rfc8291-vapid-sunup-and-ntfy-v239-clustering-2025-2026-for-id-android-and-fleet-2026.md)
- [Matrix 2.0 Simplified Sliding Sync (`MSC4186`), Native OIDC, `matrix-rust-sdk` `0.19.1` & `vodozemac` `0.11.2` (2026)](./matrix-2-0-simplified-sliding-sync-msc4186-native-oidc-matrix-rust-sdk-0191-and-vodozemac-0112-2026.md)
