# `rsky` Rust AT Protocol Suite (`rsky-pds`, `rsky-pds-router`, `rsky-space`) & Atproto Spaces Alpha: Per-Account SQLite, Live PDS Migration, and LtHash Permissioned Data (2026)

- **Lane**: Research Library Lane 2 — Decentralization & Protocols (`lane2-b076`)
- **Last verified**: 2026-12-25
- **Tracking**: `Refs #20785`
- **Primary targets**: `id`, `Super`, `Launchpad`, `Fleet`, Cloudflare / Nix
- **Related catalog notes**:
  - [AT Protocol Sync v1.1, Tap, `did:plc`, and MST Verification (2025–2026)](./atproto-sync-v11-tap-did-plc-and-mst-verification-2025-2026-federated-pds-and-serverless-webhooks-2026.md)
  - [AT Protocol Tap Webhooks & `did:plc` 72-Hour Recovery Lessons for `id` and Cloudflare (2026)](./atproto-tap-webhooks-and-did-plc-72h-recovery-lessons-for-id-and-cloudflare-2026.md)
  - [Keyhive 0.6 Relay Access & Automerge-Repo 3 for `id` Sync (Starter)](./keyhive-06-relay-access-and-automerge-repo-3-for-id-sync-starter.md)
  - [Willow Protocol & Meadowcap Final (2026): 3D RBSR, LCMUX, Drop Format, and Willow'25](./willow-protocol-and-meadowcap-final-2026-3d-rbsr-lcmux-drop-format-and-willow25-2026.md)
  - [p2panda 0.8.3 (Dec 2026): Supervisor Actors, Unified Core RNG, UniFFI Gaps, and Reflection v0.6 Pre-1.0 Gate](./p2panda-083-dec-2026-supervisor-actors-unified-core-rng-uniffi-gaps-and-reflection-v06-pre-10-gate-2026.md)
  - [Automerge Mask-Author, Repo 3.0, Subduction, Sedimentree, and Go/Python Interop (2026)](./automerge-mask-author-repo-30-subduction-sedimentree-and-go-py-interop-2026.md)

## Executive Summary

During 2026, two major shifts changed how the AT Protocol (`atproto`) maps onto local-first and self-hosted Rust architectures:

1. **Production-oriented Rust AT Protocol stack (`blacksky-algorithms/rsky`)**: Actively maintained by Blacksky Algorithms ([`blacksky-algorithms/rsky`](https://github.com/blacksky-algorithms/rsky)), `rsky` provides a full second implementation of AT Protocol in Rust — including a per-account SQLite Personal Data Server (`rsky-pds`), a zero-downtime migration router (`rsky-pds-router`) that journals writes across two PDS implementations sharing one data directory, a network relay (`rsky-relay`), Jetstream/Firehose consumers, an AppView indexer (`rsky-wintermute`), a DASL CAR archive explorer (`rsky-satnav`), and permissioned-space services (`rsky-space`, `rsky-space-host`, `rsky-daemon`).
2. **Atproto Spaces Alpha (Aug 20, 2026)**: Formerly called "the permissioned data protocol," **Atproto Spaces** extends AT Protocol beyond public-only repositories to support **access-controlled, non-public data** ([Atproto Spaces Alpha announcement, Aug 20, 2026](https://atproto.com/blog/atproto-spaces-alpha)). Early independent implementations include **`rsky` PDS** (Rust), **ZDS** (Zig PDS), **`atproto-crates` PDS** (Rust), and **HappyView** (AppView framework).

For `developing-today/code`, `rsky`'s **`rsky-pds-router`** write-journaling strangler pattern and **per-account SQLite + S3/disk blob** layout offer directly reusable operational patterns for `id` and `Launchpad` self-hosting (including behind Cloudflare Tunnels), while **Atproto Spaces** remains strictly **alpha / non-production** until security review, backup semantics, and schema stability land.

## 1. `rsky` Modular Rust Architecture

[`blacksky-algorithms/rsky`](https://github.com/blacksky-algorithms/rsky) splits the AT Protocol stack into reusable Rust crates (published to `crates.io`), Lexicon extensions (`/lexicons`), and deployable services:

| Component                                                              | Role & Verified Mechanism                                                                                                                                                                                                                                                          | Operational Relevance to `developing-today/code`                                                                                                                                |
| ---------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`rsky-pds`**                                                         | Rust Personal Data Server: **one SQLite store on disk per account**, blobs stored on local disk or S3, outbound email via Mailgun or any SMTP server.                                                                                                                              | Matches `id` / Turso / Cloudflare R2 (S3-compatible) per-tenant SQLite isolation; straightforward to self-host behind Cloudflare Tunnel.                                        |
| **`rsky-pds-router`**                                                  | Stateless HTTP router fronting **two PDS implementations sharing one data directory**: pins each account to one writer, migrates reads one account at a time, and **journals every write before forwarding** so accounts migrate live without downtime.                            | Gold-standard strangler-fig pattern for migrating live per-account SQLite services (e.g., migrating `id` storage engines or Turso/libSQL backends without maintenance windows). |
| **`rsky-space`**, **`rsky-space-host`**, **`rsky-daemon`**             | Permissioned-data primitives: **LtHash commits**, space credentials, and permissioned repos; `rsky-space-host` issues credentials and routes write notifications; `rsky-daemon` pulls each member's permissioned repo from their PDS, verifies it, and indexes the combined space. | Clean architectural comparison point against **Willow + Meadowcap**, **Keyhive + Automerge**, and **p2panda Spaces** for private group sync in `id` / `Super`.                  |
| **`rsky-relay`**, **`rsky-firehose`**, **`rsky-jetstream-subscriber`** | Network crawler/firehose relay and Jetstream consumer (actively patched, e.g., `certifi` CA update for the emSign CA compromise).                                                                                                                                                  | Reference for resilient Rust event-stream ingestion and CA trust hygiene.                                                                                                       |
| **`rsky-wintermute`**, **`rsky-feedgen`**, **`rsky-labeler`**          | AppView indexer/backfiller, custom feed generator, and moderation labeler.                                                                                                                                                                                                         | Shows how community self-governance decouples storage (PDS) from indexing and moderation policy.                                                                                |
| **`rsky-satnav`**                                                      | "Structured Archive Traversal, Navigation & Verification" tool for inspecting DASL CAR files and AT Protocol repos.                                                                                                                                                                | Useful diagnostic model for verifying content-addressed export archives in `id`.                                                                                                |

## 2. Atproto Spaces Alpha (Aug 20, 2026) & Security Boundaries

On August 20, 2026, Bluesky/ATProto opened the **Atproto Spaces Alpha** ([atproto.com/blog/atproto-spaces-alpha](https://atproto.com/blog/atproto-spaces-alpha)) to enable non-public, permissioned data on AT Protocol. In `rsky`'s implementation, members keep their permissioned space repos on their own PDS using **LtHash commits** and space credentials issued by a `rsky-space-host`, while `rsky-daemon` pulls, verifies, and indexes member repos into a unified space view ([`blacksky-algorithms/rsky`](https://github.com/blacksky-algorithms/rsky)).

### Verified Alpha Caveats (Do Not Use for Real Private Data Yet)

The official Atproto Spaces Alpha notice explicitly warns ([Aug 20, 2026](https://atproto.com/blog/atproto-spaces-alpha)):

- **No security review yet**: Do not upload sensitive personal or third-party data.
- **No backups & destructive migrations**: Alpha PDS data has no recovery path and the alpha PDS is retired at the end of the alpha.
- **Unstable wire/schema contract**: Protocol design, SDKs, and database schemas are not final and will require breaking revisions.
- **Upstream `rsky` maturity warning**: `blacksky-algorithms/rsky` itself is marked a work-in-progress where breaking changes occur and PRs without prior issue discussion are closed.

## 3. Comparing Atproto Spaces (`rsky`) vs. Local-First P2P Private Sync (Willow, Keyhive, p2panda)

| Dimension                               | Atproto Spaces (`rsky-space` / `rsky-daemon`)                                                                                                                                                                                                     | Willow + Meadowcap / Keyhive + Automerge / p2panda                                                                                                                                                                                          |
| --------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Authority & sync topology**           | Federated hub-and-spoke: per-user PDS stores member repos; `rsky-space-host` issues credentials & routes notifications; `rsky-daemon` pulls and indexes.                                                                                          | True peer-to-peer / local-first: devices sync directly or via untrusted relays (Willow 3D RBSR, Keyhive CGKA, p2panda Spaces).                                                                                                              |
| **Offline-first & conflict resolution** | Repo commits with **LtHash** verification; designed around online PDS + indexer pulls rather than offline CRDT text merging.                                                                                                                      | First-class offline editing with CRDT convergence (Automerge/Loro) or range-based set reconciliation (Willow/p2panda).                                                                                                                      |
| **Identity & discovery**                | Built-in `did:plc` / `did:web` handles, OAuth 2.1 (`DPoP`/`PAR`/`PKCE`, e.g., [`mike10010100/skyauth`](https://github.com/trueberryless/awesome-atproto)), and global firehose interop.                                                           | Custom keypairs/DIDs; no built-in global social discovery graph unless bridged (as in [`jediwright/local-first-social-native`](https://github.com/trueberryless/awesome-atproto), which pairs Automerge + Keyhive with `atproto` identity). |
| **Cloudflare / Edge fit**               | Strong: Rust PDS templates already target Cloudflare Workers (`Spirallex/rust-pds-cloudflare` using `stelyph-core`; [`awesome-atproto`](https://github.com/trueberryless/awesome-atproto)), and `rsky-pds` runs cleanly behind Cloudflare Tunnel. | Strong for relays/blobs, but full P2P hole-punching still needs Iroh/QUIC relays outside Workers.                                                                                                                                           |

## 4. Concrete Relevance to `id`, `Super`, `Launchpad`, and Cloudflare/Nix

1. **Adopt `rsky-pds-router`'s live-migration pattern (not the alpha Spaces protocol)**: Pinning each tenant/account to a single writer while journaling writes before forwarding allows zero-downtime storage-engine upgrades across per-account SQLite databases in `id` and `Launchpad`.
2. **Track the hybrid identity + local-first pattern**: Projects like `local-first-social-native` (Rust core on Automerge + Keyhive + UniFFI + `atproto` identity) validate combining **AT Protocol identity (`did:plc` / OAuth 2.1 DPoP)** with **true local-first CRDT/E2EE storage** instead of waiting for Atproto Spaces to exit alpha.
3. **Evaluate `skyauth` (`#![forbid(unsafe_code)]`) for `id` OAuth 2.1**: If `id` integrates AT Protocol login/identity, a pure-safe Rust OAuth 2.1 client supporting RFC 9449 (DPoP), RFC 9126 (PAR), and RFC 7636 (PKCE) aligns with our Nix/Rust security posture.
4. **Wait on Atproto Spaces for private user data**: Keep Atproto Spaces on a quarterly watch until Bluesky/Blacksky publish a security-reviewed beta spec with stable Lexicons and backup/migration guarantees.

## References

1. [`blacksky-algorithms/rsky` — Rust AT Protocol Implementation (`rsky-pds`, `rsky-pds-router`, `rsky-space`, `rsky-satnav`)](https://github.com/blacksky-algorithms/rsky)
2. [`blacksky-algorithms` GitHub Organization](https://github.com/blacksky-algorithms)
3. [AT Protocol Blog — _The Atproto Spaces Alpha is Live_ (Aug 20, 2026)](https://atproto.com/blog/atproto-spaces-alpha)
4. [`trueberryless/awesome-atproto` — Curated Rust & Cloudflare Workers AT Protocol Ecosystem (`rust-pds-cloudflare`, `local-first-social-native`, `skyauth`)](https://github.com/trueberryless/awesome-atproto)
