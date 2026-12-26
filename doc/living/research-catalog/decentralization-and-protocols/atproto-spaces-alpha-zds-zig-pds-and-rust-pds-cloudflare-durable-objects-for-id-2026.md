# Atproto Spaces (Alpha to Public Beta), ZDS (Zig PDS), and `rust-pds-cloudflare` (`stelyph-core` on Durable Objects) for `id` and Cloudflare (2026)

- **Lane**: Research Library Lane 2 — Decentralization & Protocols (`lane2-b080`)
- **Last verified**: 2026-12-25
- **Tracking**: `Refs #20785`
- **Primary targets**: `id` (decentralized identity, permissioned vs. E2EE sync boundary), `fleet` / `super` (ReBAC/Zanzibar-backed space authorities), and Cloudflare Workers / Durable Objects / R2 edge hosting
- **Related catalog notes**:
  - [AT Protocol Sync `v1.1`, Tap, `did:plc`, and MST Verification (2025–2026): Federated PDS and Serverless Webhooks](./atproto-sync-v11-tap-did-plc-and-mst-verification-2025-2026-federated-pds-and-serverless-webhooks-2026.md)
  - [AT Protocol Tap Webhooks and `did:plc` 72-Hour Recovery Lessons for `id` and Cloudflare (2026)](./atproto-tap-webhooks-and-did-plc-72h-recovery-lessons-for-id-and-cloudflare-2026.md)
  - [Automerge `3.6`, Repo `3.0` GA, Keyhive PADME/Zeroization, Keyline, Subduction, `hyper-iroh` `1.0`, and Durable Objects (Dec 2026)](./automerge-36-repo-30-ga-keyhive-padme-zeroization-keyline-subduction-hyper-iroh-10-and-durable-objects-dec-2026.md)
  - [BAO-Tree 16 KiB Outboard Bitfields and Willow25 Range Reconciliation (2026)](./bao-tree-16kib-outboard-bitfields-and-willow25-range-reconciliation-2026.md)
  - [LiveStore: Event-Sourced SQLite Local-First Architecture on Cloudflare (2026)](./livestore-event-sourced-sqlite-local-first-cloudflare-2026.md)

## Executive Summary

In the second half of 2026, the AT Protocol ecosystem crossed two major architectural milestones relevant to `id` and our Cloudflare edge stack:

1. **Atproto Spaces (`proposals/0016-permissioned-data`) moved from Alpha (Aug 20, 2026) to Public Beta (Dec 2026)**: Formerly *"the permissioned data protocol"*, Spaces adds an **access-controlled, non-public data and sync boundary** to AT Protocol — supporting single-user private data (bookmarks, mutes, drafts) up to multi-million-user gated communities — without forcing all records onto a single server ([Atproto Spaces Alpha](https://atproto.com/blog/atproto-spaces-alpha); [Proposal `0016-permissioned-data`](https://github.com/bluesky-social/proposals/blob/main/0016-permissioned-data/README.md); [Dec 2026 Public Beta rollout](https://bsky.app/profile/did:plc:y3dbemzlq5lzfl7osurqzi2c)).
2. **A diverse non-Node.js PDS tier matured around Zig, Rust, and Cloudflare Workers/Durable Objects**: Beyond Bluesky's TypeScript reference PDS, production and beta deployments now include **ZDS** (`zat.dev/zds`, Zig, `v0.29.6` live Dec 2026 with Spaces support), **`rsky`** (Blacksky, Rust) and **`atproto-crates` PDS** (Nick Gerakines, Rust) with verified cross-PDS Spaces reads, and serverless edge PDS templates such as **`Spirallex/rust-pds-cloudflare`** (`stelyph-core` on Cloudflare Workers + Durable Objects) and **Cirrus** (single-user Cloudflare Worker + Durable Object + R2 PDS) ([`atproto-links`](https://github.com/threddyrex/atproto-links); [`atproto-scraping`](https://github.com/mary-ext/atproto-scraping); [`Spirallex/rust-pds-cloudflare`](https://github.com/Spirallex/rust-pds-cloudflare); [Wisp.place Local Dev Docs](https://docs.wisp.place/local-development/)).

## Atproto Spaces Architecture (`0016-permissioned-data`)

Atproto Spaces deliberately separates **permissioned federation** from **end-to-end encryption (E2EE)**:

- **Access Control, Not Confidentiality**: Proposal `0016` states explicitly that Spaces are **not end-to-end encrypted** — both PDSes and authorized applications can read space records to power server-side search, indexing, notifications, aggregation, and moderation. E2EE is treated as an application-layer concern outside the Spaces spec ([Proposal `0016`](https://github.com/bluesky-social/proposals/blob/main/0016-permissioned-data/README.md)).
- **Decentralized Per-User Space Repos**: A space never colocates every member's data on one central host. Instead, each participant stores their records for that space in a **space repo** on their own **repo host** (typically their PDS, though `repo host` and `space host` are decoupled roles). An authorized application fetches each member's space repo from its host, assembles the shared view, and enforces access control.
- **Identity, Modality & Credentials**:
  - **Space Authority (`spaceDid`)**: The root DID that issues credentials for the space — either a user's own DID (personal spaces) or a dedicated DID (enabling community ownership transfer independent of any single user account).
  - **Space Type (NSID) & OAuth Consent Boundary**: Every space has a Lexicon `"type": "space"` NSID that identifies its modality before network resolution and acts as the **OAuth consent boundary** (e.g., granting an app access to one specific forum modality rather than all private spaces).
  - **Space Key (`skey`)**: Distinguishes spaces of the same type under one authority (slug, TID, cryptographic ID, or reserved `self`; max 512 bytes, `rkey` syntax). Space URIs must terminate either at `skey` (referencing the space) or `rkey` (referencing a record).
  - **Pluggable Authorization (No Member List in Protocol)**: Reading or syncing requires a **space credential** signed by the space authority's declared signing key and bound to a key held by the requesting application. Crucially, the protocol carries **no built-in member list** and does not prescribe how the authority decides whether to mint a credential — allowing external ReBAC/SpiceDB/Zanzibar engines to govern credential issuance cleanly.
- **Cross-PDS Interop & Attestation Layering**: In August 2026, [Bulleted App](https://bsky.app/profile/bulleted.app) demonstrated live cross-PDS permissioned reads across `ngerakines.me`'s Rust `atproto-pds`, Blacksky's Rust `rsky`, and `chadtmiller.com`'s `pds.js` (one server minting the delegation token, another minting the credential). By December 2026, domain specs like [HATS (`hats.health`)](https://hats.health/dev/) began layering FHIR R4 records and `atproto-attestation` (`$sig` objects binding `repository`, `space` URI, and record `uri` to prevent cross-space replay) directly onto Atproto Spaces.

## Alternative PDS Implementations: Zig (`ZDS`), Rust, and Cloudflare Workers

| Implementation | Language / Runtime | Storage & Hosting Profile | Spaces / Sync Status (Dec 2026) | Trade-Offs | Source |
| --- | --- | --- | --- | --- | --- |
| **Reference PDS (`@atproto/pds`)** | TypeScript / Node.js | Per-account SQLite + blob store; ~1 GB RAM, 1 vCPU, 20 GB SSD for 1–20 users | Canonical Sync `v1.1` + Spaces beta reference | Highest spec fidelity; heavier RAM/runtime footprint than Zig/Rust or Workers | [Safeguard PDS Guide](https://safeguard.sh/resources/blog/at-protocol-explained-self-hosting-a-bluesky-personal-data-server-pds) |
| **`ZDS` (`zat.dev/zds`)** | **Zig** (+ `zat` utils) | Native binary; active `v0.29.6` nodes on live network; community reports ~171 mW draw on low-power hardware | Early Atproto Spaces implementation highlighted by Bluesky; active Dec 2026 commits | Ultra-low RAM/power for homelab/SBC hosting; smaller maintainer pool than TS/Rust | [sdk.blue](https://sdk.blue/), [atproto-scraping](https://github.com/mary-ext/atproto-scraping), [Spaces Alpha](https://atproto.com/blog/atproto-spaces-alpha), [bmannconsulting.com](https://bmannconsulting.com/links/) |
| **`rsky` & `atproto-crates` PDS** | **Rust** | Native Rust servers (`rsky` by Blacksky; `atproto-crates` by Nick Gerakines) | Verified cross-PDS Spaces reads via Bulleted App; Blacksky runs production community infra | Strong memory safety & Rust ecosystem alignment for `id`/`fleet`; moving target during Spaces beta | [Bulleted App](https://bsky.app/profile/bulleted.app), [Spaces Alpha](https://atproto.com/blog/atproto-spaces-alpha) |
| **`rust-pds-cloudflare` (`stelyph-core`) & `Cirrus`** | **Rust -> Wasm** (Workers) / JS | **Cloudflare Workers + Durable Objects (+ R2)** | Live accounts running `rust-pds-cloudflare` on Bluesky; Cirrus targets single-user Worker+DO+R2 | Zero always-on VPS & pay-per-request edge scaling; constrained by DO WebSocket/firehose billing, 5 MB firehose frame limits, and single-user focus | [`Spirallex/rust-pds-cloudflare`](https://github.com/Spirallex/rust-pds-cloudflare), [pds-counter](https://bsky.app/profile/pds-counter.sharkgirl.pet), [Wisp.place Docs](https://docs.wisp.place/local-development/) |
| **`arroba` `3.1`** | Python (WSGI / Flask) | Pluggable storage ABC (`DatastoreStorage` on GCP Datastore; filesystem TODO) | Sync `v1.1` inductive firehose + covering proofs (`1.0`), OAuth scopes & `xrpc_proxy` (`3.1`, Oct 2026) | Clean reference for MST covering proofs & GCP Datastore backing; Python throughput ceiling | [`snarfed/arroba`](https://github.com/snarfed/arroba) |

## Failure Modes & Design Trade-Offs

- **Permissioned ≠ Confidential (Operator Trust Boundary)**: Because Atproto Spaces intentionally omits E2EE so PDSes and AppViews can index and moderate, a compromised or subpoenaed PDS/AppView can read plaintext space records. Workloads requiring cryptographic confidentiality against the relay/storage host still need **Keyhive** (Automerge) or **Willow25** / client-side symmetric E2EE rather than bare Spaces.
- **Cross-Space Record Replay Without Attestation Binding**: Signed ATProto commits prove authorship in a repo, but without extra `$sig` context binding both `space` URI and record `uri` (as HATS specifies via `atproto-attestation`), an attacker or buggy client could replay a signed record across spaces.
- **Cloudflare Durable Objects Firehose Economics**: Hosting a single-user PDS (`rust-pds-cloudflare` / `Cirrus`) on Workers + Durable Objects + R2 avoids idle VPS cost, but high-fanout `com.atproto.sync.subscribeRepos` WebSocket relays or large blob egress can trigger unexpected DO duration/request charges unless fronted by a dedicated relay or Hibernatable WebSockets.
- **Beta Protocol Churn**: Although Spaces reached public beta in Dec 2026, Bluesky explicitly notes limited production deployment and evolving operational details; 2027's roadmap shifts focus back to developer-facing protocol stability ([tynanpurdy.com](https://tynanpurdy.com/links)).

## Cross-Platform, Wasm & Android Implications

- **Rust/Wasm convergence**: `stelyph-core` (`rust-pds-cloudflare`) validates compiling core ATProto MST/CAR/XRPC logic in Rust to Wasm for Cloudflare Workers — the exact same Rust core can target Android (`JNI`/`UniFFI`) and browser Wasm for local-first verification of Sync `v1.1` covering proofs without trusting an AppView.
- **Mobile & offline limitations**: Because Spaces assumes an online space authority minting short-lived, app-bound credentials and AppViews aggregating member repos, offline-first mobile collaboration still pairs better with **Automerge/Keyhive** or **Iroh** on-device, using Atproto Spaces strictly for federated social/publishable permissioned layers.

## Concrete Relevance to `developing-today/code` (`id`, `fleet`, Cloudflare)

1. **Clear Split Between `id` Confidentiality (Keyhive/Iroh) and Federated Permissioned Views (Atproto Spaces)**: Never treat Atproto Spaces as a substitute for E2EE in `id`. Use Keyhive/Willow/Iroh for host-blind private sync, and evaluate Atproto Spaces only where server-side indexing/federated social discovery with an access perimeter is explicitly desired.
2. **ReBAC/SpiceDB Behind Space Authority**: Because Proposal `0016` leaves space-credential issuance completely pluggable (no member list in the wire protocol), `fleet`/`super` can back a Space Authority DID directly with SpiceDB/OpenFGA/Zanzibar checks without duplicating membership state in ATProto records.
3. **Edge-Hosted Single-Tenant Rust PDS Blueprint**: `Spirallex/rust-pds-cloudflare` (`stelyph-core`) and `ZDS` provide concrete Rust-on-Workers/DO and Zig-on-homelab reference points if `id` ever exposes an optional ATProto-compatible identity/publish bridge without operating a heavy Node.js PDS cluster.

## Verification & Source Classification

- **Verified facts**: Atproto Spaces Alpha launched Aug 20, 2026 (`atproto.com/blog/atproto-spaces-alpha`) and reached Public Beta in Dec 2026 (`proposals/0016-permissioned-data`); Spaces provides access control (not E2EE), decentralized per-user space repos, space authority DIDs, Lexicon `"type": "space"` OAuth consent boundaries, max 512-byte `skey`, and pluggable signed space credentials without a protocol member list; `ZDS` (Zig, `v0.29.6` live Dec 2026), `rsky` (Rust), `atproto-crates` PDS (Rust), `arroba` `3.1` (Oct 2026), and `Spirallex/rust-pds-cloudflare` (`stelyph-core` on Workers + Durable Objects) exist as active ecosystem implementations.
- **Community/deployment claims**: ~171 mW power draw for a `ZDS` instance (from `bmannconsulting.com` link note) and Blacksky's ~$18K cloud savings from colocation (from Bluesky post) are unverified self-reported figures; `rust-pds-cloudflare` internal crate details beyond its Workers/DO template and `stelyph-core` name were not directly cloned in this run.
- **Speculation / synthesis**: Backing an Atproto Space Authority with SpiceDB/Zanzibar in `fleet`, and reusing Rust MST/CAR verification crates across Workers Wasm and Android in `id`.

## Primary Sources

- [bluesky-social/proposals — `0016-permissioned-data` (Atproto Spaces Beta Specification)](https://github.com/bluesky-social/proposals/blob/main/0016-permissioned-data/README.md)
- [AT Protocol Blog — The Atproto Spaces Alpha is Live (Aug 20, 2026)](https://atproto.com/blog/atproto-spaces-alpha)
- [Spirallex/rust-pds-cloudflare — Rust AT Protocol PDS (`stelyph-core`) for Cloudflare Workers & Durable Objects](https://github.com/Spirallex/rust-pds-cloudflare)
- [sdk.blue — AT Protocol SDK & PDS Directory (`zds`, `zat`, Dec 2026)](https://sdk.blue/)
- [mary-ext/atproto-scraping — Live PDS Network Scrape (`zds 0.29.6`, Dec 24, 2026)](https://github.com/mary-ext/atproto-scraping)
- [threddyrex/atproto-links — PDS, Relay & Implementation Registry](https://github.com/threddyrex/atproto-links)
- [Wisp.place Docs — Local Development Network (`Cirrus` Worker/DO/R2 PDS Notes)](https://docs.wisp.place/local-development/)
- [Bulleted App — Cross-PDS Permissioned Spaces Interop (`atproto-pds`, `rsky`, `pds.js`)](https://bsky.app/profile/bulleted.app)
- [HATS (`hats.health`) — FHIR R4 & `atproto-attestation` Layered on Atproto Spaces (Dec 20, 2026)](https://hats.health/dev/)
- [snarfed/arroba — Python ATProto PDS (`3.1`, Sync `v1.1` Inductive Firehose & OAuth Scopes)](https://github.com/snarfed/arroba)
- [Safeguard Blog — AT Protocol Explained: Self-Hosting a PDS (Oct 24, 2026)](https://safeguard.sh/resources/blog/at-protocol-explained-self-hosting-a-bluesky-personal-data-server-pds)
