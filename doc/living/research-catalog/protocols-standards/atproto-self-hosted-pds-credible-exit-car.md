---
slug: atproto-self-hosted-pds-credible-exit-car
title: "Self-Hosting an ATProto PDS & Credible Exit via did:plc Rotation Keys + .car Backups"
category: protocols-standards
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-27"
next_refresh_at: "2027-03-27"
related_items:
  - at-protocol-mst-did-plc-sync-11-pds-2026.md
  - nostr-atproto-activitypub-federation.md
  - ipfs-kubo-035-to-039-trustless-http-car-sweep-provider-2026.md
  - ../software-tools/litestream-ltx-sqlite-r2-disaster-recovery.md
---

# Self-Hosting an ATProto PDS & Credible Exit via `did:plc` Rotation Keys + `.car` Backups

## Executive Summary & Epistemic Classification

Running a personal or homelab **AT Protocol Personal Data Server (PDS)** on NixOS requires minimal hardware (`1 GB RAM`, `1 vCPU`, `20 GB SSD` for 1–20 users), but **credible exit**—the ability to migrate your identity and data even if your PDS host is compromised, offline, or hostile—depends on two disciplined controls configured _before_ an incident: (1) registering a user-held, offline **`did:plc` rotation key** at **index 0** (highest priority, enabling a **72-hour override** of any lower-priority PDS key); and (2) automating verified **`.car` repository exports** (`com.atproto.sync.getRepo`) alongside blob and private-preference backups.

### Separation of Verified Facts, Vendor/Author Claims, and Speculation

- **Verified Facts (Primary Docs, Specs & Operator Guides)**:
  - `did:plc` identities are anchored to a signed genesis operation whose hash forms the DID string; control rests in a priority-ordered list of `1` to `5` public rotation keys (`k256` or `p256` only) stored in the PLC operation log at `plc.directory`, separate from the `#atproto` repository signing key held by the PDS ([ATProto Account Recovery Guide](https://atproto.com/guides/account-recovery); [Safeguard.sh PDS Guide](https://safeguard.sh/resources/blog/at-protocol-explained-self-hosting-a-bluesky-personal-data-server-pds)).
  - A higher-priority (lower-index) `did:plc` rotation key can **nullify** operations (including hijacks or tombstones) signed by a lower-priority key within a **72-hour recovery window**; the public audit log for any DID is inspectable at `https://plc.directory/{did}/log/audit` ([ATProto Account Recovery Guide](https://atproto.com/guides/account-recovery); [Safeguard.sh PDS Guide](https://safeguard.sh/resources/blog/at-protocol-explained-self-hosting-a-bluesky-personal-data-server-pds)).
  - Registering a self-custodied rotation key with the official `goat` CLI uses `goat key generate`, `goat account login`, and `goat account plc add-rotation-key --first --token <EMAIL_TOKEN> did:key:<PUBKEY>` ([ATProto Account Recovery Guide](https://atproto.com/guides/account-recovery)).
  - Full repository exports are served unauthenticated over HTTP GET at `com.atproto.sync.getRepo`, returning all repository records, Merkle Search Tree (MST) nodes, and the signed commit object in a single `.car` (Content Addressable aRchive) file ([ATProto Sync Specification](https://atproto.com/specs/sync)).
  - Bluesky's official self-hosting guidance recommends `1 GB RAM`, `1 CPU core`, and `20 GB SSD` for `1–20` users; since Sync `1.1`, Relays no longer need archival copies, and community PDS implementations include `Tranquil PDS` (Rust) and `Cocoon` (Go) alongside official `bluesky-social/pds` ([ATProto Self-Hosting Guide](https://atproto.com/guides/self-hosting); [Safeguard.sh PDS Guide](https://safeguard.sh/resources/blog/at-protocol-explained-self-hosting-a-bluesky-personal-data-server-pds)).
  - All ATProto repository records (posts, profiles, likes, follows, blocks) are **public by design**; direct messages are not end-to-end encrypted by Bluesky ([Safeguard.sh PDS Guide](https://safeguard.sh/resources/blog/at-protocol-explained-self-hosting-a-bluesky-personal-data-server-pds)).
- **Vendor / Community Claims**:
  - Rust PDS implementers (`atproto-crates` / `atproto-pds` design notes) argue that per-account SQLite or pure-Rust embedded LSM stores (`Fjall`) simplify single-host isolation, crash-safe WAL recovery, and per-account compaction compared to multi-container Docker stacks ([atproto-crates PDS Operator Guide](https://atproto-crates.com/pds.html); [atproto-pds Impl Notes](https://gist.github.com/ngerakines/efd4c8fd0d9e75f8796f40edc6748a0c)).
- **Speculation / Unverified Local Projections**:
  - Automating `did:plc` audit-log polling into a homelab alerting hook (e.g., `Fleet`/`Super` watcher checking `plc.directory/{did}/log/audit` every 15 minutes so the 72-hour override window is never missed) has not yet been wired into `developing-today/code`, but is trivial to run as a stateless systemd timer.

## Architecture, History & Evolution

1. **Decoupling Identity (`did:plc`) from Hosting (`PDS`)**: Traditional federated protocols (ActivityPub/Mastodon) bind user identity to a server's DNS domain—if the instance vanishes or turns hostile, followers and history are fractured. ATProto splits identity into a self-authenticating `did:plc` (or domain-bound `did:web`, which lacks rotation-key recovery) hosted on a lightweight PDS that signs MST commits and streams `#commit`, `#sync`, `#identity`, and `#account` events to Relays ([ATProto Self-Hosting Guide](https://atproto.com/guides/self-hosting); [Safeguard.sh PDS Guide](https://safeguard.sh/resources/blog/at-protocol-explained-self-hosting-a-bluesky-personal-data-server-pds)).
2. **Cooperative vs. Adversarial Migration**: Cooperative migration (`com.atproto.server.createAccount` with service auth -> `getRepo`/`importRepo` CAR -> `listMissingBlobs`/`uploadBlob` -> `getPreferences`/`putPreferences` -> `signPlcOperation` -> `activateAccount`) works smoothly when both hosts cooperate. Adversarial migration—pioneered and documented by David Buchanan—proves that a user holding an offline index-0 rotation key and recent `.car` + blob backups can unilaterally re-point their DID to a new PDS without any cooperation from the old host ([Adversarial ATProto PDS Migration](https://www.da.vidbuchanan.co.uk/blog/adversarial-pds-migration.html)).
3. **Evolution of Single-Host PDS Implementations**: While `bluesky-social/pds` ships a three-container Docker Compose stack (with `pds.env` holding the operator rotation key and SQLite per account), 2026 brought lighter native Rust (`Tranquil PDS`, `atproto-crates`) and Go (`Cocoon`) implementations suited for declarative NixOS modules with `systemd` sandboxing and `0600` key directories.

## Core Mechanics, Protocols & State Models

### NixOS Homelab PDS Packaging & Reverse-Proxy Posture

- **Compute & Storage**: Allocate `1–2 vCPU`, `1–2 GB RAM`, and `20+ GB` SSD (on `ZFS` with periodic snapshots) for a personal/family PDS (`1–20` accounts).
- **Ingress & TLS**: Terminate TLS at Caddy/Nginx/Traefik with wildcard or on-demand TLS if hosting `<user>.pds.example.com` handles; keep your PDS domain separate from any AppView domain ([ATProto Self-Hosting Guide](https://atproto.com/guides/self-hosting)). Configure SMTP (`PDS_EMAIL_SMTP_URL`) for PLC operation confirmation tokens and rate-limit public XRPC endpoints.
- **Secret Custody (`pds.env` / `keys/`)**: Anyone who reads `pds.env` (or `PDS_DATA_DIRECTORY/keys/` in Rust PDSes) can sign PLC operations and rewrite hosted identities ([Safeguard.sh PDS Guide](https://safeguard.sh/resources/blog/at-protocol-explained-self-hosting-a-bluesky-personal-data-server-pds); [atproto-crates PDS Guide](https://atproto-crates.com/pds.html)). Store secrets via `sops-nix` or `agenix` with mode `0600` and never commit them to Nix store derivations.

### Offline `did:plc` Rotation Key & 72-Hour Override Workflow

1. **Generate & Store Offline**: Generate a `k256` or `p256` keypair (`goat key generate`) on an air-gapped or hardware-backed workstation; store the private key in a hardware-backed password manager + offline paper/metal backup.
2. **Register at Index 0 (`--first`)**: Run `goat account plc add-rotation-key --first --token <TOKEN> did:key:<PUBKEY>` so your offline key sits strictly _above_ the PDS's rotation key. Verify via `https://plc.directory/{did}/log/audit`.
3. **Watchdog Monitoring**: Poll `plc.directory/{did}/log/audit` hourly; if a compromised PDS signs an unauthorized rotation or tombstone, you have exactly **72 hours** to submit a superseding operation signed by your index-0 key that points your DID to a fresh PDS, installs a new `#atproto` signing key, and strips the compromised PDS's rotation key.
4. **Watch Out for Key-Order Footgun During Migration**: When running `goat plc update --add-rotation-key "$RECOMMENDED_ROTATION_KEY"` for a new PDS, `--add-rotation-key` prepends the new PDS key to index 0—you **must** manually reorder `plc_operation.json` before signing so your offline recovery key remains at index 0 ([Adversarial ATProto PDS Migration](https://www.da.vidbuchanan.co.uk/blog/adversarial-pds-migration.html)).

### Automated `.car` + Blob Backup & Verification Loop

A `.car` export alone does **not** include media blobs (images/video) or private preferences (muted words, saved feeds):

1. **Public Repo Snapshot**: Periodically fetch `GET /xrpc/com.atproto.sync.getRepo?did=<DID>` (unauthenticated) to a timestamped `.car` file and verify its MST root + `#atproto` commit signature offline.
2. **Blobs & Private State**: Sync blobs via `com.atproto.sync.listBlobs` + `getBlob` (content-addressed by CID) and export authenticated preferences (`app.bsky.actor.getPreferences`), encrypting private state before replicating to off-site `R2`/S3 storage alongside SQLite/Litestream backups of the PDS data directory.

## Comparison: ATProto `did:plc` Credible Exit vs. `did:web` & Local-First `id`

| Property                      | Self-Hosted ATProto PDS (`did:plc`)                     | ATProto (`did:web`)                                            | `id` (Local-First `iroh` + Keyhive)                           |
| :---------------------------- | :------------------------------------------------------ | :------------------------------------------------------------- | :------------------------------------------------------------ |
| **Root of Trust**             | Hash-chained `plc.directory` log + index-0 rotation key | HTTPS + DNS domain control                                     | User device/proxy public keys (no central directory)          |
| **Host Compromise Recovery**  | 72-hour override via offline index-0 rotation key       | Immediate if DNS registrar intact; lost forever if domain lost | Local-first copies + `Keyline` revocation / `BeeKEM` rotation |
| **Data Portability Format**   | `.car` (MST + signed commits) + CID blobs + prefs       | `.car` + CID blobs + prefs                                     | Content-addressed `BLAKE3` blobs + CRDT logs                  |
| **Privacy Model**             | Public repo by design; DMs not E2EE                     | Public repo by design                                          | E2EE spaces by default; relay-only cloud sync                 |
| **Minimum Homelab Footprint** | `1 GB RAM`, `1 vCPU`, `20 GB SSD`                       | `1 GB RAM`, `1 vCPU`, `20 GB SSD`                              | Embedded binary on desktop/mobile/homelab node                |

_Source grounding_: [ATProto Account Recovery](https://atproto.com/guides/account-recovery), [Safeguard.sh PDS Guide](https://safeguard.sh/resources/blog/at-protocol-explained-self-hosting-a-bluesky-personal-data-server-pds), [ATProto Sync Spec](https://atproto.com/specs/sync).

## Trade-Offs, Failure Modes & Mitigations

1. **Missing the 72-Hour Override Window**: If a PDS host is silently compromised and rotates keys while the owner is not watching, the 72-hour window expires permanently. **Mitigation**: Run an automated `plc.directory` audit-log monitor that pages immediately on any unapproved operation hash.
2. **Incomplete Backups (`.car` Without Blobs or `keys/`)**: Restoring a `.car` alone leaves broken image embeds; restoring a PDS server without `PDS_DATA_DIRECTORY/keys/` (or `pds.env`) leaves accounts unrecoverable ([atproto-crates PDS Guide](https://atproto-crates.com/pds.html)). **Mitigation**: Automate end-to-end restore drills into a disposable staging PDS quarterly.
3. **Aggressive Service-Auth Caching (24h)**: After migrating to a new PDS, some AppViews/services cache identity documents aggressively, causing transient service-auth errors for up to 24 hours ([Safeguard.sh PDS Guide](https://safeguard.sh/resources/blog/at-protocol-explained-self-hosting-a-bluesky-personal-data-server-pds)). **Mitigation**: Keep the old PDS alive (deactivated, not deleted) during the 24–72 hour transition window when performing cooperative migrations.
4. **Losing the Offline Rotation Key**: Self-custodying a rotation key means losing it permanently forfeits independent recovery ([ATProto Account Recovery](https://atproto.com/guides/account-recovery)). **Mitigation**: Split/replicate the offline key across two physically separate encrypted backups and verify the public `did:key` matches `plc.directory` after creation.

## Cross-Platform, Wasm & Android Implications

- **Web / Wasm**: Client-side `.car` verification and `did:plc` operation inspection (`k256`/`p256` signature checks + DAG-CBOR decoding) compile cleanly to Wasm, allowing browser-based recovery dashboards to verify backups and prepare unsigned `plc_operation.json` payloads without trusting a backend.
- **Android**: Hardware-backed Android Keystore (`P-256` keys) aligns directly with `did:plc`'s native `p256` rotation-key curve support, enabling a future mobile recovery signer that never exports the raw rotation private key.

## Concrete Relevance to `id`, `Roc`, `Launchpad`, `Super`, and `Fleet`

- **`id`**: Offers a strong reference contrast for `id`'s own identity-recovery and credible-exit model: `did:plc`'s 72-hour priority-ordered rotation key window and unauthenticated `.car` repo export show how to give users verifiable, host-independent exit without requiring an online origin server.
- **`Launchpad`**: Can ship a hardened NixOS/container self-hosted PDS blueprint (`bluesky-social/pds` or Rust `Tranquil PDS`) with pre-wired `sops-nix` secret handling, Caddy TLS, and scheduled `.car` + blob backups to Cloudflare `R2`.
- **`Fleet`**: Homelab nodes managed by `Fleet` can host a personal PDS alongside a lightweight `plc.directory` audit-log watchdog alerting on unexpected DID operations within minutes.
- **`Super`**: Can ingest public ATProto firehose / `.car` archives as read-only social knowledge sources while enforcing strict separation from private E2EE `Super` workspaces.
- **`Roc`**: Public release announcements, devlogs, and community leaderboards for `ROC Arcade` can be published to an ATProto lexicon hosted on a self-owned PDS, guaranteeing portable community archives.

## Verified Cross-Links

- [AT Protocol: MST, `did:plc`, Sync 1.1 & PDS (2026)](at-protocol-mst-did-plc-sync-11-pds-2026.md)
- [Nostr, ATProto & ActivityPub Federation Comparison](nostr-atproto-activitypub-federation.md)
- [IPFS Kubo 0.35–0.39 Trustless HTTP `.car` & Sweep Provider (2026)](ipfs-kubo-035-to-039-trustless-http-car-sweep-provider-2026.md)
- [Litestream LTX SQLite-to-R2 Disaster Recovery](../software-tools/litestream-ltx-sqlite-r2-disaster-recovery.md)

## Primary Citations

- [AT Protocol Docs — Account Recovery (`did:plc` Rotation Keys & `goat`)](https://atproto.com/guides/account-recovery)
- [AT Protocol Docs — Self-Hosting a PDS, Relays & Community Implementations](https://atproto.com/guides/self-hosting)
- [AT Protocol Specification — Sync (`com.atproto.sync.getRepo` `.car` Exports)](https://atproto.com/specs/sync)
- [Safeguard.sh — AT Protocol Explained: Self-Hosting a Bluesky PDS (Oct 24, 2026)](https://safeguard.sh/resources/blog/at-protocol-explained-self-hosting-a-bluesky-personal-data-server-pds)
- [David Buchanan — Adversarial ATProto PDS Migration](https://www.da.vidbuchanan.co.uk/blog/adversarial-pds-migration.html)
- [`atproto-crates` — PDS Operator Guide](https://atproto-crates.com/pds.html)
- [GitHub Gist — `atproto-pds` Implementation & BlockStore Planning Notes](https://gist.github.com/ngerakines/efd4c8fd0d9e75f8796f40edc6748a0c)
