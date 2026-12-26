# Pubky Homeserver v0.20 & SDK (2026): PKARR Mainline DHT Discovery, Grant+PoP JWS Auth, `/priv` Guarded Storage & Credible Exit vs. Iroh, Willow, and AT Protocol

- **Lane**: Research Library Lane 2 — Decentralization & Protocols
- **Batch**: `research-library-lane2-b087-v1`
- **Researched**: 2026-12-25
- **Status**: Active reference (grounded in `pubky/pubky-homeserver` `v0.20.0` / Dec 2026 `main`, `pubky` Rust SDK docs.rs, `pubky.org` Developer Guide & Glossary Nov 2026, and `pubky/pkarr`)
- **Primary Sources**:
  - [Pubky Homeserver Repository (`pubky/pubky-core` / `pubky/pubky-homeserver`, MIT)](https://github.com/pubky/pubky-core)
  - [Pubky Developer Guide (Updated Nov 30, 2026)](https://pubky.org/developer-guide/)
  - [Pubky Glossary & Security Terminology (Updated Nov 22, 2026)](https://pubky.org/glossary/)
  - [Pubky Resources (`pubky-core-ffi`, `pkdns`, `pubky-app-templates`)](https://pubky.org/resources/)
  - [Rust `pubky` Crate Documentation (`docs.rs/pubky`)](https://docs.rs/pubky/latest/pubky/)
  - [PKARR Repository (`pubky/pkarr`)](https://github.com/pubky/pkarr)
  - [PKARR Releases (`pubky/pkarr/releases`)](https://github.com/pubky/pkarr/releases)

## Executive Summary

**Pubky** (MIT-licensed, Rust-first, built by Synonym) is an open protocol for **per-public-key HTTP backends ("Homeservers")** designed for censorship-resistant web applications and **credible exit**. Instead of anchoring user identity in DNS domains (like AT Protocol's `did:web` / handles) or requiring full P2P NAT traversal between every pair of phones (like raw Iroh/libp2p), Pubky makes an **Ed25519 public key** the user's root identity (`pubky<z32>`), resolves that user's current Homeserver via signed **PKARR** records on the **BitTorrent Mainline DHT** (10M+ nodes), and exposes simple WebDAV-like HTTP `PUT`/`GET`/`DELETE`/`LIST` storage plus Server-Sent Events (`/events-stream`) for indexers such as **Pubky Nexus**.

Between September and December 2026 (`pubky-homeserver v0.20.0`, MSRV Rust `1.91`, daily commits through Dec 25, 2026), Pubky completed a major authentication and security transition—replacing legacy cookie sessions with **cryptographically signed JWS Grants bound to Proof-of-Possession (PoP) keys** (`GrantClaims`, `PopProofClaims`, `GrantManager`, `grant_id` on auth approval `#896`, session/capability binding `#937`), adding `event_time` to `/events-stream` (`#924`), and shipping alpha access-controlled **`/priv/` Guarded Storage**. Crucially, **homeserver mirroring, automated backup restore, Pubky Noise E2EE channels, and Paykit remain unshipped / WIP**, and `/priv/` provides **operator-enforced access control, not end-to-end encryption**.

For `developing-today/code`, Pubky offers an illuminating middle ground between pure P2P (**Iroh + Willow**) and hosted HTTP backends (**Cloudflare Workers / R2**): its **Grant + PoP JWS** keyless QR/deep-link auth pattern (`Pubky Ring` + E2EE `httprelay.io`) and **PKARR `_pubky` credible-exit pointer** are directly reusable design references for `id` and `launchpad`, while Iroh + Willow remains superior whenever offline-first local-first sync, BLAKE3 verified streaming, or post-quantum transport (`X25519MLKEM768`) is required.

## Architecture & Protocol Stack

### 1. Identity, Key Formats & PKARR/PKDNS Resolution

- **Dual String Representations**: `pubky::PublicKey` strictly separates **display format** (`pubky<z32>`, for UI/logs) from **transport/storage format** (raw `z32`, used in `_pubky.<z32>` hostnames, `/storage/<z32>/...` path segments, JSON/DB storage, and legacy `pubky-host` headers).
- **PKARR (`pkarr ^8`) & `PKDNS`**: A user's Homeserver pointer is a signed DNS-like record (`_pubky`) published to the BitTorrent Mainline DHT (with a default `DEFAULT_STALE_AFTER` of `1 hour` and periodic republication). Native Rust/mobile clients query Mainline DHT directly or via `pkdns`; browser/WASM clients (`@synonymdev/pubky`) cannot speak UDP DHT and instead query HTTPS **PKARR relays** (default `https://pkarr.pubky.org`, configurable to self-hosted relays).
- **Canonical Transport Addressing**: `resolve_pubky` maps `pubky<owner>/pub/app/file` to `https://_pubky.<owner_z32>/storage/<owner_z32>/pub/app/file` over **PubkyTLS** (direct public-key-authenticated TLS on port `6287` in local Docker testnet, with ICANN HTTP fallback on port `6286`), falling back to legacy host-header addressing when a homeserver does not advertise `path-addressed-storage`.
- **Credible Exit**: Migrating to a new Homeserver requires copying user files and calling `signer.pkdns().publish_homeserver_force(Some(&new_homeserver_id))`—preserving the user's cryptographic identity and social graph pointers without registrar or platform approval.

### 2. Homeserver Storage, `StorageLock` & Event Streams

- **Storage Internals**: `pubky-homeserver` stores blobs on a filesystem behind an HTTP API while **PostgreSQL** tracks users, storage quotas, active sessions/grants, signup tokens (`Homegate` supports SMS and Lightning Network anti-spam verification), and `/events-stream` logs.
- **Path & Namespace Rules**:
  - **`/pub/<app-domain>/...`**: Publicly readable without authentication (`PublicStorage::get` / `list`); authenticated writes require a capability covering the path.
  - **`/priv/...` (Alpha, `v0.10.0+`)**: **Guarded Storage**—readable only with an authenticated session for the owner holding matching capabilities. **Verified security distinction:** the [Pubky Glossary](https://pubky.org/glossary/) explicitly warns that `/priv/` provides _access control, not encryption_; apps requiring confidentiality from the Homeserver operator must encrypt payloads client-side.
  - **File vs. Prefix Conflict**: A path cannot be both a file and an implicit directory prefix (writing `/pub/app/foo/bar.json` when `/pub/app/foo` exists—or vice versa—returns `409 Conflict`).
  - **Exclusive Write Locking**: `StorageLock` provides a homeserver-granted exclusive write lock on a single file path to reduce concurrent overwrite races.
- **Indexing via `/events-stream` & Pubky Nexus**: Aggregators like **Pubky Nexus** (`https://nexus.pubky.app/v0/...`) subscribe to Homeserver SSE feeds (`/events-stream`, updated Dec 2026 in `#924` to include `event_time`) to build global search, feeds, and notifications without owning user data.

### 3. Keyless App Auth: Grant + PoP JWS & E2EE HTTP Relay

Pubky replaced legacy cookie sessions (`PubkyCookieAuthFlow`, deprecated) with a capability-scoped **Grant + Proof-of-Possession (PoP)** protocol designed so user root keys stay inside an external signer app (**Pubky Ring** on iOS/Android) rather than inside web apps:

1. The requesting app defines canonical path scopes (e.g., `Capabilities::builder().read_write("/pub/example.com/").finish()`) and starts a `PubkyGrantAuthFlow` (supporting `x-callback` deep links and `DelegatedGrantAuthFlowState` for browser resumption).
2. The app displays a QR/deep-link URL pointing to an **Encrypted HTTP Relay Inbox Channel** (`EncryptedHttpRelayInboxChannel`, channel ID derived as `base64url(hash(secret))`, payload E2EE with `secret` so the relay cannot read tokens; MIT-licensed `httprelay.io` can be self-hosted).
3. The user approves in Pubky Ring; the Homeserver issues a signed **Grant JWS** (`GRANT_JWS_TYP`, `GrantId` `jti`, returned via `#896` and bound to session identity/capabilities in `#937`) tied to the app's PoP key (`POP_JWS_TYP` + `PopNonce` replay protection).
4. Users inspect and revoke active grants via `GrantManager` (`GET /auth/grant/sessions`). Note that if a grant also delivered scoped encryption keys, revoking/expiring the grant stops future Homeserver calls, while already-delivered encryption keys remain usable.

## Failure Modes, Security Gotchas & Shipped vs. Planned Reality

1. **Unbounded SSE Buffer Default (DoS Hazard)**: The `pubky` Rust/JS SDK uses `sse-core` with a default event size limit of **`usize::MAX`** (effectively unbounded). Production subscribers **must** call `.max_event_bytes(8192)` / `.maxEventBytes(8192)` (and tune `max_error_body_bytes`, default `4096`) to prevent OOM from oversized or unterminated SSE frames.
2. **Unencrypted Local Grant Secret Export**: `GrantSessionView::export_local_secret()` returns an **unencrypted** blob containing both the grant and its private PoP key (`write_secret_file` panics on grant sessions). Apps must store it in OS keychains/encrypted storage and never log it.
3. **Default Relay Single Point of Failure**: Omitting a custom relay in `PubkyGrantAuthFlow` defaults to Synonym's hosted relay; if it goes down, logins stall. Production apps should self-host `httprelay.io` (MIT/Docker) and custom PKARR relays.
4. **Mainline DHT Privacy & Ephemerality**: As analyzed in [Iroh PKARR & Mainline DHT Privacy/PQ Limits](./iroh-pkarr-mainline-dht-node-and-content-discovery-privacy-and-pq-limits-2026.md), Mainline DHT records are public, ephemeral (requiring periodic republication), and Ed25519-only (no post-quantum signature path yet).
5. **Shipped vs. Planned (Verified Dec 2026)**:
   - **Shipped**: `/pub` storage, Grant+PoP capability sessions, PKARR/PKDNS discovery, `pubky-app-specs`, resumable auth flows, `/events-stream`, `pubky-testnet`.
   - **Alpha / WIP (Not Production-Ready or Unshipped)**: `/priv` guarded storage (alpha, operator-visible), **homeserver mirroring / backup restore / two-way backup (NOT shipped)**, **Pubky Noise** (E2EE P2P channels, WIP), and **Paykit** (Bitcoin/Lightning payment discovery, WIP).

## Architectural Comparison (Dec 2026)

| Dimension                  | Pubky (`v0.20.0`)                                                       | Iroh `1.7` + Willow (`Willow25`)                            | AT Protocol (PDS)                              |
| :------------------------- | :---------------------------------------------------------------------- | :---------------------------------------------------------- | :--------------------------------------------- |
| **Root Identity**          | Ed25519 `pubky<z32>` (self-sovereign)                                   | Ed25519 NodeId / NamespaceId                                | `did:plc` (centralized dir) or `did:web` (DNS) |
| **Discovery**              | PKARR signed records on Mainline DHT + PKDNS                            | PKARR / DNS / mDNS + Relay v3                               | PLC directory + DNS TXT/HTTPS                  |
| **Data & Sync Model**      | Per-key HTTP/PubkyTLS files + PostgreSQL + SSE `/events-stream`         | 3D RBSR (`Willow25`) + BLAKE3 verified blobs (`iroh-blobs`) | Signed MST Merkle repos + CAR firehose         |
| **Authorization**          | Capability-scoped Grant + PoP JWS (`GrantManager`)                      | Meadowcap capability chains (offline delegable)             | OAuth 2.1 + DPoP                               |
| **Offline-First / CRDTs**  | HTTP-first (no native CRDT/offline sync)                                | Native local-first / offline sync (+ Automerge/Keyhive)     | Online PDS-first                               |
| **Post-Quantum Transport** | Standard TLS (`rustls`) / Ed25519 PKARR                                 | `X25519MLKEM768` hybrid PQ QUIC (Iroh `1.7`)                | Standard TLS                                   |
| **Browser / Mobile Path**  | `@synonymdev/pubky` (WASM + HTTP relays), RN, UniFFI (`pubky-core-ffi`) | `iroh-ffi` v2 UniFFI + Wasm WebSocket/WebTransport          | Native HTTP/JSON everywhere                    |

## Cross-Platform, Wasm & Android Implications

- **Wasm & Browsers**: `@synonymdev/pubky` compiles the Rust `pubky` crate via `wasm-bindgen-futures`, transparently swapping UDP Mainline DHT for HTTPS PKARR relays and using `ReadableStream` for `/events-stream`—much simpler for pure-browser web apps than running full QUIC/NAT traversal in Wasm.
- **Android & iOS**: Ships both `@synonymdev/react-native-pubky` and native UniFFI bindings (`pubky-core-ffi`), closely mirroring `iroh-ffi` v2 ([Iroh FFI UniFFI v1→v2](./iroh-ffi-uniffi-bindings-v1-to-v2-kotlin-android-swift-python-and-nodejs-for-id-2026.md)).

## Concrete Relevance to `developing-today/code` (`id`, `launchpad`, `fleet`)

- **Reusable Auth Pattern for `id` & `launchpad`**: Pubky's **keyless QR/deep-link Grant + PoP JWS flow** over an **E2EE store-and-forward HTTP relay** (`base64url(hash(secret))`) is a clean, MIT-licensed blueprint for letting browser/Wasm `launchpad` sessions obtain short-lived, path-scoped capabilities from a mobile/desktop `id` signer without ever exposing root keys to the browser.
- **Why Not Replace Iroh + Willow in `id`**: Pubky's Homeserver requires an always-online PostgreSQL-backed HTTP server, lacks native offline-first CRDT/3D-RBSR reconciliation, has no shipped multi-homeserver mirroring/backup restore yet, and lacks post-quantum transport. Keep **Iroh `1.7` + Willow25 + Automerge/Keyhive** as `id`'s primary P2P sync substrate, while noting Pubky as a lightweight HTTP-accessible public-publishing or credible-exit gateway pattern.
- **Cloudflare / Homelab Synergy**: Because `httprelay.io` and PKARR HTTP relays are stateless/ephemeral HTTP services, self-hosting a relay on Cloudflare Workers or `fleet` removes external relay dependency if any `id` or `launchpad` experiment adopts Pubky auth or PKARR discovery.

## Related Catalog Articles

- [Iroh PKARR & Mainline DHT Node/Content Discovery: Privacy & PQ Limits](./iroh-pkarr-mainline-dht-node-and-content-discovery-privacy-and-pq-limits-2026.md)
- [Willow Protocol & Meadowcap Final 2026: 3D RBSR, LCMUX, Drop Format & Willow25](./willow-protocol-and-meadowcap-final-2026-3d-rbsr-lcmux-drop-format-and-willow25-2026.md)
- [Iroh 1.5 to 1.7: Post-Quantum `X25519MLKEM768`, Relay v3 & `noq` Hardening](./iroh-15-to-17-post-quantum-x25519mlkem768-relay-v3-and-noq-hardening-2026.md)
- [Iroh FFI UniFFI Bindings v1→v2 (Kotlin/Android, Swift, Python & Node.js) for `id`](./iroh-ffi-uniffi-bindings-v1-to-v2-kotlin-android-swift-python-and-nodejs-for-id-2026.md)
- [Automerge 3.6, Repo 3.0 GA, Keyhive, Subduction & Iroh 1.0 (Dec 2026)](./automerge-36-repo-30-ga-keyhive-padme-zeroization-keyline-subduction-hyper-iroh-10-and-durable-objects-dec-2026.md)
