# `iroh-blobs 0.105` `CrashConsistency` & Custom `Store::from_client` for `id`

- **Slug**: `iroh-blobs-0105-crash-consistency-and-custom-store-for-id-starter`
- **Lane**: `decentralization-and-protocols` (Lane 2 — promoted via `am-catalog-promotion-124951`)
- **Batch**: `lane2-b060`
- **Status**: `r2` (Deep Research Promotion)
- **Last Researched**: `2026-12-27`
- **Next Refresh**: `2027-03-24`
- **Tracking**: `Refs #20785`
- **Related Articles**:
  - [`iroh-blobs` 0.104.1–0.105.0 (Nov 2026 Refresh): `Store::from_client`, `CrashConsistency` & `irpc 1.0`](./iroh-blobs-0105-store-from-client-and-crash-consistency-redb-2026-refresh.md)
  - [NATS 2.15 JetStream Object Store vs. `iroh-blobs 0.105` Verified Streaming (2026)](./nats-215-jetstream-object-store-vs-iroh-blobs-0105-verified-streaming-2026.md)
  - [Applying `bao-tree` `16 KiB` Outboards to `id` Blobs & Cloudflare R2 Nix Binary Cache Verification](../software-tools/bao-tree-16kib-outboard-verification-for-id-and-nix-cache.md)

## Executive Summary

`iroh-blobs 0.105.0` (released November 13, 2026) marks an architectural inflection point for `id` and `Fleet`: it upgrades its RPC substrate to **`irpc 1.0`**, introduces **`Store::from_client`** so custom storage backends (Cloudflare R2, Garage S3, or custom `redb`/SQLite tiers) can plug directly into the `iroh-blobs` store API, splits durability cleanly between **`CrashConsistency::PowerLoss`** and **`CrashConsistency::ProcessCrash`**, switches tag enumeration to **streaming listings**, and disables provider `observe` events by default. Combined with the **`iroh >= 1.4.2`** security floor (`GHSA-9cgq-f6jg-g7w6` / relay fixes) and `0.104.1`'s GC TOCTOU and Wasm main-thread fixes, `0.105.0` is ready to anchor `id`'s local-first blob plane and `Fleet`'s read-through R2 cache.

## 1. `iroh-blobs 0.104.1` -> `0.105.0` Breaking Changes & Architecture

| Change (`CHANGELOG.md`)                                                                   | Release / PR             | Behavioral Impact                                                                                                                              | Migration Action for `id` / `Fleet`                                                                |
| ----------------------------------------------------------------------------------------- | ------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------- |
| **`Store::from_client` (`#259`) + `irpc 1.0` (`#335`)**                                   | `0.105.0` (Nov 13, 2026) | Exposes `Store` over any `irpc 1.0` client, decoupling `iroh-blobs` from built-in `FsStore`/`MemStore`                                         | Implement custom `irpc 1.0` R2/S3 read-through adapter for `Fleet` & hybrid `id` gateways          |
| **`CrashConsistency::ProcessCrash` (`#353`) & `PowerLoss` sync scoping (`#352`, `#351`)** | `0.105.0`                | Detects/recovers from OS crashes under `ProcessCrash`; only `fsync`s data files under `PowerLoss`; syncs imported blob before marking complete | Set `PowerLoss` for user-authored `id` vaults; set `ProcessCrash` for ephemeral `Fleet`/Nix caches |
| **Streaming tag & temp-tag listings (`#344`)**                                            | `0.105.0`                | Replaces eager in-memory `Vec` tag listings with async streams                                                                                 | Refactor tag GC/audit loops to consume streams; eliminates OOM on large tag tables                 |
| **Provider event masks (`#271`) & push outcome (`#348`)**                                 | `0.105.0`                | Consistent event mask rules; `observe` disabled by default; pushers receive outcome                                                            | Explicitly opt in to required provider events if telemetry/UI progress depends on them             |
| **Empty hash answered in client (`#341`) & `proto::rules` (`#342`)**                      | `0.105.0`                | Empty BLAKE3 hash short-circuits in client (never hits store); protocol rules verified by state machines                                       | Remove custom empty-hash special cases in custom `Store::from_client` backends                     |
| **GC TOCTOU fixes (`#248`, `#240`, `#324`) & browser non-blocking import (`#323`)**       | `0.104.1` (Nov 4, 2026)  | Fixes race where live blobs written during GC mark phase could be swept; prevents Wasm browser-thread stalls                                   | Mandatory baseline (`>= 0.105.0` includes all `0.104.1` fixes)                                     |

## 2. Durability Tiering: `CrashConsistency::PowerLoss` vs. `ProcessCrash`

- **Verified fact (`0.105.0` `#351`, `#352`, `#353`, `#354`)**:
  - Prior versions either over-synced ephemeral caches or risked recording an imported blob as complete before its data hit disk.
  - `0.105.0` enforces syncing an imported blob before marking it complete (`#351`), writes the in-memory size into its chunk-group slot (`#354`), restricts data-file `fsync` strictly to **`CrashConsistency::PowerLoss`** (`#352`), and adds OS-crash detection and recovery for **`CrashConsistency::ProcessCrash`** (`#353`) ([iroh-blobs CHANGELOG.md](https://github.com/n0-computer/iroh-blobs/blob/main/CHANGELOG.md)).
- **Operational policy**:
  - **`id` user vaults (desktop, Android, homelab primary)**: Always configure **`CrashConsistency::PowerLoss`**. User-authored documents, keys, and attachments cannot tolerate silent zero-filled files after sudden battery pull or power cut.
  - **`Fleet` edge mirrors & Nix binary cache caches**: Configure **`CrashConsistency::ProcessCrash`**. Because every object is content-addressed (`BLAKE3`) and re-fetchable from Cloudflare R2 or peer nodes, avoiding per-file `fsync` dramatically boosts NVMe/SD-card write throughput while still recovering cleanly from daemon restarts or OS crashes.

## 3. Custom `Store::from_client` (`irpc 1.0`) Read-Through Architecture

`Store::from_client` (`#259`) lets `developing-today/code` expose a **hybrid tiered blob store** behind the exact same `iroh-blobs` API:

1. **Tier 0 (Local `FsStore` / `redb` cache)**: Serves hot blobs, `.outboard` (`16 KiB` `bao-tree`) files, and `.bitfield` completion masks locally at NVMe speed.
2. **Tier 1 (`irpc 1.0` Read-Through Backend -> Cloudflare R2 / Garage `v2.6.0`)**: On a local miss for `hash`, the custom `irpc 1.0` handler fetches `blobs/<b3hex>.bao16` and the requested `16 KiB`-aligned byte ranges from `blobs/<b3hex>.data` over HTTP `Range`, streams verified Bao frames directly to the caller, and optionally populates Tier 0 asynchronously.
3. **Protocol Invariants**: Because `0.105.0` short-circuits the empty hash in the client (`#341`) and validates stream state machines via `proto::rules` (`#342`, `#343`), the custom backend only handles non-empty hashes and can assert protocol conformance directly against `proto::rules` in unit/DST tests.

## 4. Security Floor, Failure Modes & Cross-Platform Implications

- **Verified fact (Security Floor `iroh >= 1.4.2`)**: `iroh 1.4.2` shipped security fixes for relays and `iroh` (`GHSA-9cgq-f6jg-g7w6` medium on `iroh`, `GHSA-9mgr-cc4j-g7qv` medium on `iroh-relay`) ([iroh Blog](https://www.iroh.computer/blog); [Limbo Advisory Index](https://limbo.watch/advisory/GHSA-jx4g-cg2x-jc35/)). Because `iroh-blobs 0.104.1` bumped `iroh` only to `1.4.1`, `Cargo.toml` / `Cargo.lock` in `developing-today/code` must explicitly pin **`iroh >= 1.4.2`** (and `constant_time_eq >= 0.6.1`) and enforce it via `cargo-deny` / CI.
- **Failure Modes to Guard Against**:
  1. **Silent telemetry loss after `#271`**: Because provider `observe` events are now disabled by default in `0.105.0`, any `Super` or `Fleet` transfer-progress bar that relied on default provider events will go silent until the explicit event mask is configured.
  2. **Windows cross-drive `TryReference` exports**: Fixed in `0.105.0` (`#361`) via automatic fallback to copy when hard-linking across drives fails; still verify on Windows `Launchpad` builds.
  3. **Feature flag hygiene (`unstable-util`, `#305`)**: `rand`-using helpers are now gated behind `unstable-util`; keep `unstable-util` disabled in production crates to maintain deterministic builds and lean Wasm bundles.
- **Wasm & Android Implications**: `0.104.1` `#323` stops `mem-store` from blocking the browser main thread while hashing imports, making in-browser `Launchpad` blob ingestion responsive. On Android, combine `CrashConsistency::PowerLoss` for local user vaults with `0.105.0` streaming tag listings (`#344`) to stay inside strict mobile RAM ceilings.

## Fact vs. Claim vs. Speculation

- **Verified facts**: All `iroh-blobs 0.105.0` (Nov 13, 2026) and `0.104.1` (Nov 4, 2026) PRs, breaking changes, `irpc 1.0` upgrade, `Store::from_client` (`#259`), `CrashConsistency::PowerLoss`/`ProcessCrash` (`#351`–`#354`), streaming tag listings (`#344`), provider event masks (`#271`), GC TOCTOU fixes (`#248`, `#240`, `#324`), browser non-blocking import (`#323`), and `iroh 1.4.2` / `GHSA-9cgq-f6jg-g7w6` security advisories ([iroh-blobs CHANGELOG.md](https://github.com/n0-computer/iroh-blobs/blob/main/CHANGELOG.md), [iroh Blog](https://www.iroh.computer/blog), [Limbo Advisory Index](https://limbo.watch/advisory/GHSA-jx4g-cg2x-jc35/)).
- **Vendor / author claims**: `iroh` engineering notes that `CrashConsistency::ProcessCrash` safely recovers from OS crashes while skipping per-data-file `fsync` overhead reserved for `PowerLoss` (validate under `turmoil-fs` / real power-cut harness before relying on it for non-reconstructible data).
- **Speculation / forward design**: Implementing a shared `Store::from_client` R2/Garage read-through adapter will let `id`, `Fleet`, and `Launchpad` fetch verified `16 KiB` `bao-tree` streams identically over P2P QUIC or Cloudflare R2 without duplicating verification code.

## Concrete Relevance to `developing-today/code`

- **`id`**: Upgrade workspace to `iroh-blobs 0.105.0` + `irpc 1.0` + `iroh >= 1.4.2`, enforce `CrashConsistency::PowerLoss` for user vaults, migrate tag sweeps to `#344` streaming listings, and validate custom store logic against `proto::rules`.
- **`Fleet`**: Deploy `CrashConsistency::ProcessCrash` on ephemeral edge/Nix cache nodes and prototype a `Store::from_client` read-through adapter backed by Cloudflare R2 / Garage `v2.6.0` `.bao16` sidecars.
- **`Launchpad` (Wasm & Android)**: Benefit immediately from `#323` non-blocking browser import hashing and `#344` low-memory streaming tag listings.
- **`Super` & Roc**: Explicitly opt in to `0.105.0` provider event masks (`#271`) and push-outcome reporting (`#348`) in `Super` sync inspectors; serve `#28437` ROC Arcade asset bundles as content-addressed `iroh-blobs` hashes.

## Primary Sources

- [n0-computer/iroh-blobs — `CHANGELOG.md` (`0.104.1` & `0.105.0`, Nov 2026, GitHub)](https://github.com/n0-computer/iroh-blobs/blob/main/CHANGELOG.md)
- [Iroh Blog — `iroh 1.4.2` Security Fixes for Relays & Identities](https://www.iroh.computer/blog)
- [Limbo Watch — `iroh` / `iroh-relay` GitHub Security Advisories (`GHSA-9cgq-f6jg-g7w6`, `GHSA-9mgr-cc4j-g7qv`)](https://limbo.watch/advisory/GHSA-jx4g-cg2x-jc35/)
- [Iroh Blog — Blob Store Design Challenges (Mar 12, 2025)](https://www.iroh.computer/blog/blob-store-design-challenges)
