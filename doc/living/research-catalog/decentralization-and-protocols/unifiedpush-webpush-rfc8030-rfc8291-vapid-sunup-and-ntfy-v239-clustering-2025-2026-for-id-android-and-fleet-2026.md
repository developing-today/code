# UnifiedPush (2025–2026 Full WebPush RFC 8030 / RFC 8291 / VAPID Parity), `Sunup`, and `ntfy` (`v2.31`–`v2.39.0` GA PostgreSQL Clustering & Security Hardening) for FCM-Free Android & Local-First Wakeups in `id` and `Fleet`

- **Lane**: Research Library Lane 2 — Decentralization & Protocols
- **Batch**: `research-library-lane2-b097-v1`
- **Researched**: 2026-12-26
- **Scope**: Decentralized mobile/desktop push wakeups, WebPush (`RFC 8030` / `RFC 8291` / `RFC 8292`), `Sunup`, `ntfy` (`v2.39.0`), Android Doze/Android 17 local-network constraints, and `Fleet`/`id` wakeup architecture
- **Tracking**: `Refs #20785`

## Executive Summary

Local-first and peer-to-peer apps on Android face a classic operational bottleneck: Android Doze aggressively suspends background sockets, yet adopting Firebase Cloud Messaging (FCM) normally forces decentralized backends through a single developer-controlled push gateway and excludes de-Googled/F-Droid users. Between 2025 and December 2026, two upstream milestones turned **UnifiedPush + standard WebPush** into a practical, production-grade wakeup layer for `developing-today/code`:

1. **UnifiedPush reached full WebPush specification parity (April 2025)**: UnifiedPush now aligns cleanly with **RFC 8030** (HTTP Push), **RFC 8291** (payload encryption), and **RFC 8292** (VAPID sender authorization), paired with `Sunup` (an Android distributor backed by Mozilla's push service) and `embedded-fcm-distributor` (direct WebPush-over-FCM with VAPID for Google Play Services devices—eliminating bespoke developer push gateways).
2. **`ntfy` server `v2.39.0` reached GA PostgreSQL clustering (December 22, 2026)** alongside critical late-2026 security hardening (`v2.38.1` template DoS fixes, `v2.38.3` WebPush SSRF and proxy IP-spoofing fixes, `v2.39.0` template crash fix) and an Android client update (December 21, 2026) targeting **Android 17**'s new local-network permission for self-hosted LAN servers.

For `id`, `Super`, and `Fleet`, this means a single standards-based **WebPush (VAPID + RFC 8291)** wakeup sender can serve browser Wasm clients, Google Play Android devices (`embedded-fcm-distributor`), de-Googled Android devices (`Sunup`), and self-hosted `Fleet` deployments (`ntfy v2.39.0` clustered on PostgreSQL) using **content-free "sync ping" wakeups** that trigger direct **Iroh `1.7`** sync without leaking application metadata to push relays.

---

## Protocol Architecture & The Notification Triangle

UnifiedPush separates **push transport** from **application backends** by defining two clean interfaces ([UnifiedPush Overview](https://unifiedpush.org/news/20221218_unifiedpush/)):

1. **Device-side IPC API** (Android Broadcast Intents; Linux D-Bus): Connects any end-user app (e.g., `id`, Element, Nextcloud Talk, Mastodon clients) to whichever **distributor** app the user chooses (`Sunup`, `ntfy`, `NextPush`, `/e/OS` built-in distributor, or `embedded-fcm-distributor`).
2. **Server-side Push API (WebPush)**: Connects any application server or relay to the user's chosen push server over standard HTTP using **RFC 8030** (delivery), **RFC 8291** (end-to-end payload encryption), and **RFC 8292** (VAPID asymmetric sender authentication).

### The Notification Triangle (September 2026)

UnifiedPush frames mobile wakeup trade-offs as a triangle where any architecture can optimize at most **two of three** properties ([UnifiedPush, Sep 24, 2026](https://unifiedpush.org/news/20260924_notification_triangle/)):

- **Instant**: Sub-second delivery so real-time messages or sync triggers aren't missed.
- **Efficient**: Minimal battery, RAM, and cellular radio wakeups (consolidating all apps into a single persistent connection).
- **Standalone**: Zero third-party relay or distributor infrastructure.

Direct per-app background sockets (e.g., maintaining an always-on Tor/Iroh/WebSocket connection per app) achieve _Instant + Standalone_ at severe Android battery cost under Doze. Polling achieves _Efficient + Standalone_ at high latency. UnifiedPush achieves _Instant + Efficient_ while replacing a single vendor monopoly with **user-selectable or self-hostable distributors**, and preserving privacy by sending either **RFC 8291 encrypted payloads** or **content-free wake pings** that merely instruct the app to open a direct sync session.

### WebPush Ecosystem Momentum (2025–2026)

- **Zero-gateway FCM via VAPID**: Google's FCM servers accept standard WebPush requests authenticated with VAPID keys. Using UnifiedPush's `embedded-fcm-distributor`, an app can register Play Services users for direct WebPush-over-FCM while keeping the exact same UnifiedPush + WebPush server codepath for `Sunup` and `ntfy` users ([UnifiedPush, Jan 31, 2025](https://unifiedpush.org/news/20250131_push_for_decentralized/)).
- **Broader protocol convergence**: Mastodon 4.4 adopted standard WebPush, JMAP natively supports WebPush, Nextcloud 34+ with Nextcloud Talk 24.0.2+ supports UnifiedPush/WebPush out of the box with `Sunup` ([Nextcloud Blog, Sep 1, 2026](https://nextcloud.com/blog/unifiedpush-android-nextcloud-talk/)), an IETF `mailmaint` draft for **IMAP WEBPUSH** was presented at IETF 122 ([IETF 122 Slides, Mar 20, 2025](https://datatracker.ietf.org/meeting/122/materials/slides-122-mailmaint-imap-webpush-01)), and a WebPush proposal is open for Matrix.

---

## Security & Privacy Threat Model (Android IPC + Server-Side SSRF/DDoS)

### Device-Side IPC Hardening (Android)

Per UnifiedPush's security architecture ([UnifiedPush Security & Privacy, May 14, 2025](https://unifiedpush.org/news/20250513_push_security_privacy/)):

- **Targeted Broadcast Intents**: IPC calls are scoped to the specific target app so other installed apps cannot eavesdrop on push payloads.
- **Caller Identity Verification**: On **Android 14+**, registration intents include the platform flag sharing the sender's real identity with the distributor. On **Android < 14**, distributors identify callers via an attached `PendingIntent`—which carries a known caveat: a malicious app could replay a `PendingIntent` received from another app to exhaust that app's distributor registration rate limit.
- **Registration Secret Token & System Lifecycle**: A per-registration secret token authorizes push delivery and unsubscription, while privileged system broadcast intents notify distributors when an app is uninstalled or its data is wiped.

### Push-Server & Application-Server Defenses

Because UnifiedPush lets untrusted clients supply arbitrary push endpoint URLs (Capability URLs), decentralized application servers face **SSRF** and **DDoS amplification** risks ([UnifiedPush, May 14, 2025](https://unifiedpush.org/news/20250513_push_security_privacy/); [IETF 122 IMAP WEBPUSH](https://datatracker.ietf.org/meeting/122/materials/slides-122-mailmaint-imap-webpush-01)):

| Threat                                            | Mandatory Defense                                                                                                                                                                                                                                                          |
| ------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Leaked Capability URL / Malicious Push Server** | Enforce **VAPID (`RFC 8292`)** sender signatures and mandatory **RFC 8291** payload encryption (reject unencrypted pushes on the client so even the push server cannot forge valid notifications).                                                                         |
| **Server-Side Request Forgery (SSRF)**            | Reject private/loopback/link-local/cloud-metadata IP ranges on push endpoints (with an explicit admin allowlist for homelab/LAN self-hosters) and **never follow HTTP redirects**.                                                                                         |
| **DDoS Amplification via Untrusted Endpoints**    | Send a **single validation ping** with a verification token before activating a push subscription; immediately delete subscriptions returning HTTP `404`; temporarily disable endpoints on repeated delivery failures; batch or rate-limit notifications per subscription. |

---

## `ntfy` Server (`v2.29`–`v2.39.0`) & Android Client Deep Dive (2026)

`ntfy` is the leading self-hostable HTTP pub-sub and UnifiedPush server/distributor. Between October and December 2026, `ntfy` matured from single-node SQLite deployments into a production clustered PostgreSQL service while closing several high-impact security issues ([ntfy Release Notes](https://docs.ntfy.sh/releases/); [ntfy Configuration Docs](https://docs.ntfy.sh/config/)).

### 2026 Release & Security Timeline

| Version                 | Release Date       | Key Changes & Security Fixes                                                                                                                                                                                                                                                                    |
| ----------------------- | ------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`v2.26.0`**           | Jul 9, 2026        | Added hard-capped execution timeouts for message templates to close template DoS vectors.                                                                                                                                                                                                       |
| **Android `v1.25.2`**   | Jul 23, 2026       | Made "connection lost" alerts configurable and disabled by default.                                                                                                                                                                                                                             |
| **`v2.31.0`–`v2.31.x`** | Oct 12–16, 2026    | Shipped first experimental multi-node clustering over shared PostgreSQL; Oct 16 fixed a severe reconnect regression where `since=<message ID>` scanned every message in a topic by adding a dedicated index.                                                                                    |
| **`v2.32.0`–`v2.33.0`** | Oct 18–23, 2026    | Leader-only DB writer jobs, schema version floor checks, non-buffering proxy headers for streaming subscriptions, Go `1.27.3` (rejecting compromised eMudhra intermediate CAs), and `ntfy_db_pool_*` / cluster peer Prometheus metrics.                                                         |
| **`v2.35.0`–`v2.37.x`** | Oct 30–Nov 2, 2026 | Persistent shared PostgreSQL daily visitor limits across restarts (rolling visitor-local day), experimental local Unix admin socket (`experimental-listen-admin-unix`, auth via socket filesystem permissions), and Nov 2 fix for excessive DB writes on UnifiedPush topic subscriber activity. |
| **`v2.38.1`**           | Nov 16, 2026       | **Security**: Hardened message templating against crafted templates causing server crashes, memory exhaustion, or deadline overruns.                                                                                                                                                            |
| **`v2.38.3`**           | Nov 27, 2026       | **Security**: Closed a **WebPush endpoint SSRF gap** (which allowed anyone able to read a topic to trigger server requests to arbitrary hosts), fixed proxy IP spoofing behind HAProxy/reverse proxies, and added per-visitor/per-topic Firebase rate limits.                                   |
| **Android (Dec 21)**    | Dec 21, 2026       | Targets **Android 17**; requests Android 17's new **"local network" permission** when configured against a self-hosted LAN server.                                                                                                                                                              |
| **`v2.39.0`**           | Dec 22, 2026       | **PostgreSQL clustering reaches GA** (cluster nodes share visitor rate limits over the mesh every second so clients cannot multiply quotas across replicas). **Security**: Fixed another template crash vector and required current password for account email changes.                         |

### Self-Hosting Configuration Invariants (`Fleet` / Homelab)

- **PostgreSQL auth default trap**: Setting `database-url` switches `ntfy` from SQLite to PostgreSQL (and forbids setting `cache-file`, `auth-file`, or `web-push-file`) and implicitly enables auth, **but default access remains `read-write`** unless you explicitly set `auth-default-access: "deny-all"`.
- **UnifiedPush ACL under `deny-all`**: Grant anonymous `write-only` access to the UnifiedPush topic prefix (`ntfy access '*' 'up*' write-only`) or individual topics so remote application servers can push without reading subscriber topics.
- **Pool & attachment tuning**: Monitor `ntfy_db_pool_connections_in_use`, `ntfy_db_pool_waits_total`, and `ntfy_db_pool_wait_seconds_total` per pool (`primary` vs. `replica`); store notification attachments in an S3-compatible bucket (such as Cloudflare R2) via `attachment-cache-dir` + `base-url`.

---

## Distributor & Wakeup Strategy Comparison

| Strategy                                                  | Transport / Backend                             | Battery / Doze Impact                  | Self-Hostable?                 | De-Googled Android?         | Best Fit for `developing-today/code`                           |
| --------------------------------------------------------- | ----------------------------------------------- | -------------------------------------- | ------------------------------ | --------------------------- | -------------------------------------------------------------- |
| **`Sunup` (Mozilla Push)**                                | WebPush (`RFC 8030/8291/8292`) via Mozilla Push | Low (single shared foreground service) | No (uses Mozilla relay)        | Yes (F-Droid)               | Zero-setup default for de-Googled `id` users                   |
| **Self-hosted `ntfy v2.39.0`**                            | HTTP/SSE/WS + WebPush; GA PostgreSQL cluster    | Low (single shared distributor)        | Yes (`Fleet` / homelab)        | Yes (F-Droid)               | Sovereign `Fleet` / homelab push & ops alerts                  |
| **`embedded-fcm-distributor`**                            | Direct WebPush + VAPID to Google FCM            | Very Low (OS-level Play Services)      | N/A (no custom gateway needed) | No (requires Play Services) | Zero-friction fallback for mainstream Play Store `id` installs |
| **Direct Persistent P2P Socket** (Iroh / Briar / SimpleX) | Direct QUIC/Tor/TCP per app                     | High under Android Doze                | Yes (fully standalone)         | Yes                         | Active foreground sync only; pair with UnifiedPush wakeups     |

---

## Cross-Platform, Wasm & Mobile Implications

- **Android**: Distributors maintain one shared connection via a foreground service (users can disable battery optimization for the distributor and hide the persistent "Foreground Service" notification in Android Settings without impairing delivery, per [Nextcloud, Sep 1, 2026](https://nextcloud.com/blog/unifiedpush-android-nextcloud-talk/)). On **Android 17+**, apps or distributors connecting to LAN-hosted `ntfy` instances must request the new local-network permission.
- **Web / Wasm (`id` Web, `Super`)**: Browsers implement the exact same **RFC 8030 / RFC 8291 / RFC 8292** Push API via Service Workers, allowing one shared Rust/Cloudflare Worker WebPush sender to wake both Wasm web tabs and Android UnifiedPush clients.
- **Linux Desktop**: UnifiedPush defines a D-Bus client specification so desktop Linux apps can share a single distributor daemon instead of keeping redundant background sockets open.
- **iOS Limitation**: Apple supports WebPush for installed Home Screen PWAs, but native iOS apps still cannot receive arbitrary UnifiedPush/WebPush wakeups and must continue using APNs ([UnifiedPush, Jan 31, 2025](https://unifiedpush.org/news/20250131_push_for_decentralized/)).

---

## Concrete Recommendations for `developing-today/code`

1. **Adopt "Wake-Ping + Iroh Sync" in `id` Android**: Never send plaintext messages, CRDT deltas, or social graph metadata through push relays. Send minimal **RFC 8291 encrypted wake pings** (authenticated with **VAPID RFC 8292**) via UnifiedPush to wake `id` out of Android Doze, then perform actual state reconciliation over **Iroh `1.7`** (`X25519MLKEM768`) or local-first sync transports.
2. **Ship Dual-Path Registration (`UnifiedPush` + `embedded-fcm-distributor`)**: Detect user-installed UnifiedPush distributors (`Sunup`, `ntfy`, `NextPush`, `/e/OS`) first, and fall back to `embedded-fcm-distributor` on Google Play devices so `Fleet` never needs to operate a proprietary FCM gateway.
3. **Deploy Clustered `ntfy v2.39.0` on `Fleet` PostgreSQL**: Pin `>= v2.39.0` (capturing the `v2.38.1`/`v2.38.3`/`v2.39.0` template DoS and WebPush SSRF fixes), set `auth-default-access: "deny-all"` with `up*` write-only ACLs, wire `ntfy_db_pool_*` metrics into Prometheus, and back attachments with Cloudflare R2 if needed.
4. **Harden Any `Fleet` / Cloudflare Worker WebPush Sender**: Enforce strict SSRF egress validation (deny private/metadata IPs, disable HTTP redirects), require a single-token subscription verification handshake, auto-prune HTTP `404` subscriptions, and rate-limit per topic/subscriber.

---

## Related Research Catalog Documents

- [p2panda `0.8` Session Authoriser & Android Doze Budget for `id` (Starter)](./p2panda-08-session-authoriser-and-android-doze-budget-for-id-starter.md)
- [Briar `1.5.24` & Bramble (2025–2026): Offline P2P Sync, Tor/Bluetooth, Maintenance Mode & Android Trade-Offs](./briar-1524-and-bramble-2025-2026-offline-p2p-sync-tor-bluetooth-maintenance-mode-and-android-tradeoffs-2026.md)
- [Delta Chat `v2` (`2.48`–`2.69.1`), Chatmail Relays & WebXDC Sandboxed P2P Mini-Apps over Iroh (2026)](./delta-chat-v2-248-to-2691-chatmail-relays-and-webxdc-sandboxed-p2p-mini-apps-over-iroh-2026.md)
- [Matrix `2.0`: Simplified Sliding Sync (MSC4186), Native OIDC, `matrix-rust-sdk 0.19.1` & `vodozemac 0.11.2` (2026)](./matrix-2-0-simplified-sliding-sync-msc4186-native-oidc-matrix-rust-sdk-0191-and-vodozemac-0112-2026.md)
- [SimpleX Chat `v6.3`–`v7.1.4` (2025–2026): Zero-Identifier SMP Queues, PQ Double Ratchet & Trail of Bits Audit](./simplex-chat-v63-to-v714-2025-2026-zero-identifier-smp-queues-pq-double-ratchet-and-trail-of-bits-audit-2026.md)
- [Iroh `1.5` to `1.7`: Post-Quantum `X25519MLKEM768`, Relay v3 & `noq` Hardening (2026)](./iroh-15-to-17-post-quantum-x25519mlkem768-relay-v3-and-noq-hardening-2026.md)

---

## Primary Sources

- [ntfy Official Release Notes (`v2.25`–`v2.39.0` & Android, Dec 22, 2026)](https://docs.ntfy.sh/releases/)
- [ntfy Official Server Configuration Docs (PostgreSQL, Pools, UnifiedPush ACLs)](https://docs.ntfy.sh/config/)
- [UnifiedPush — Different Ways to Receive Notifications (Notification Triangle, Sep 24, 2026)](https://unifiedpush.org/news/20260924_notification_triangle/)
- [UnifiedPush — Push Notifications, Security and Privacy (May 14, 2025)](https://unifiedpush.org/news/20250513_push_security_privacy/)
- [UnifiedPush — Push Notifications for Decentralized Services & `embedded-fcm-distributor` (Jan 31, 2025)](https://unifiedpush.org/news/20250131_push_for_decentralized/)
- [UnifiedPush — Decentralized Open-Source Push Protocol Overview (Updated Apr 11, 2025)](https://unifiedpush.org/news/20221218_unifiedpush/)
- [Nextcloud — How to Set Up UnifiedPush on Android with Sunup (Sep 1, 2026)](https://nextcloud.com/blog/unifiedpush-android-nextcloud-talk/)
- [IETF 122 `mailmaint` — The IMAP WEBPUSH Extension Slides (Mar 20, 2025)](https://datatracker.ietf.org/meeting/122/materials/slides-122-mailmaint-imap-webpush-01)
- [Element Docs — Using UnifiedPush and `ntfy` for Push Notifications](https://docs.element.io/latest/element-support/element-androidios-client-settings/using-unified-push-and-ntfy-for-push-notifications/)
