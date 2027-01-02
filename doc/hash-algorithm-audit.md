# Hash Algorithm Audit (`R3.04`) — "What's Using SHA-256?"

- **Status**: Authoritative repository census (verified against live source tree, post-Phase-6 / upstream merge `c352e90070`)
- **Primary Content-Addressing Standard**: **BLAKE3-256** (`HashProfile::RawBlake3_256`, `iroh_blobs::Hash`, `pkgs/id/packages/id-hash/Blake3.roc`, `pkgs/id-explorer/graph/blake3.mjs`)
- **Scope**: All Rust crates (`pkgs/id/crates/**`, `pkgs/id/src/**`, `pkgs/id/benchmarks/**`), all JavaScript / TypeScript modules (`pkgs/id-explorer/**`, `pkgs/id/hosted-worker/**`, `pkgs/id/nav-worker/**`, `pkgs/id/web/**`, `pkgs/id/packages/id-sprites/**`, `pkgs/id/examples/roc-web-wasm/**`), and all Roc apps & packages (`pkgs/id/apps/**`, `pkgs/id/packages/**`, `pkgs/id/examples/**`).

---

## 1. Executive Summary

`developing-today/code` uses **BLAKE3-256** (`raw-blake3-256`) as its native content-addressing hash across Iroh blobs, core graph objects, `id-core` content IDs, `QueryCap::id()`, `IdempotencyStore`, and transclusion records.

Where **SHA-256** remains in the repository, every occurrence falls into one of **four explicitly classified buckets**:

| Category                                                               | Meaning                                                                                                                                                                            |                                                                                                                                                             Rust Files |                                                                                                                JS/TS Production Files |                                                                                                                         Roc Files | Disposition                                                                                                                                                                                                          |
| ---------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------: | ------------------------------------------------------------------------------------------------------------------------------------: | --------------------------------------------------------------------------------------------------------------------------------: | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **A. External Protocol & Crypto Standards**                            | Standards-mandated SHA-256 (RFCs, FIPS, TLS TOFU, OpenSSH, BIP-39, OIDC, OPAQUE, DPoP, ATProto CID/PLC, WebCrypto HMAC/RSA, CSP)                                                   |                                                                                                  26 _(17 core-crate + 7 `id-import-atproto` + 2 `id-platform-gemini`)_ |                                                                                                                                   15+ |                                                                                         4 apps/libs _(+ 4 `id-hash` test suites)_ | **Keep SHA-256 permanently** (spec-mandated).                                                                                                                                                                        |
| **B. Wire-Pinned v1 Envelopes, Cross-Host & Named `sha256` Contracts** | Signed v1 federation/directory/capability envelopes, `id.run/v1` `build_sha256`, browser WebCrypto WASM/ROM pins, R2/D1 object-plane `sha256` keys, named JSON/SQL `sha256` fields | 52 _(36 core-crate + 14 `id-bridge-irc`/`id-config`/`id-currency-registry`/`id-pcap`/`pkgs/id/src` + 2 `id-core/discovery` & `id-web/presentation`)_ + 3 bench/fixture | 240+ _(22 VM adapters, 22 VM fixture builders, `id-explorer/{player,src,store,super,scripts}`, `hosted-worker`, `id-sprites`, `web`)_ | 22 _(17 games emitting `id.run/v1` `build_sha256`, `RunGraph.roc`, `Sprites.roc`, `study`, `qr`, `HiddenView.roc` + 3 pkg tests)_ | **Keep SHA-256 for v1 compatibility**; new v2 envelopes default to BLAKE3 (`raw-blake3-256`).                                                                                                                        |
| **C. Purely Local / Internal Digests — Migrated to BLAKE3 (Phase 1D)** | Internal opaque salts & in-memory dedup fingerprints never serialized as named SHA-256                                                                                             |                                                                                                                             **4 migrated** (`id-caps` ×3, `id-web` ×1) |                                                                 _(Prior pass migrated `player/transclude.mjs` to `graph/blake3.mjs`)_ |                                                                                                                                 — | **Migrated to BLAKE3 in Phase 1D** (`sha2` removed from `query_cap.rs`, `query_ceiling.rs`, `query_policy.rs`, `idempotency.rs`).                                                                                    |
| **D. Internal Roc App Digests — Migrated to BLAKE3 (Phase 4)**         | Self-contained Roc apps previously importing `hash.Sha256` for internal commit-reveal / snippet / paste / table hashing (no external standard or v1 wire pin)                      |                                                                                                                                                                      0 |                                                                                                                                     0 |                                                                            **14 migrated** _(13 apps + 1 example; `0` remaining)_ | **Completed in Phase 4 (`aa791701b3`)**: all 14 migrated to `hash.Blake3`. Live `rg -n 'import hash\.Sha256' pkgs/id/apps/ pkgs/id/examples/` returns only `pkgs/id/apps/hash-checksum/core/App.roc:8` (Category A). |

_(Note: Four additional Rust files import `sha2::Sha512` — **not** SHA-256 — for Ed25519/Seitan/batch derivation: `pkgs/id/crates/id-core/src/graph/journal_batch.rs`, `pkgs/id/crates/id-core/src/jini_lease/tests.rs`, `pkgs/id/crates/id-directory/src/seitan/derive.rs`, and `pkgs/id/crates/id-store/src/graph_journal_store.rs`.)_

---

## 2. Complete Rust Crate Audit

Across the 7 core platform crates (`id-core`, `id-caps`, `id-store`, `id-sync`, `id-directory`, `id-worlds`, `id-web`), the initial survey identified **64** `sha2::Sha256` source files (`17` Category A, `36` Category B + `2` named-field API files `discovery.rs`/`presentation.rs`, `4` Category C migrated in Phase 1D, plus `5` multi-profile/duplicate-counted helper files listed explicitly below). Including peripheral crates (`id-import-atproto`, `id-platform-gemini`, `id-bridge-irc`, `id-config`, `id-currency-registry`, `id-pcap`), the `pkgs/id/src/` facade, and benchmarks/fixtures gives the complete workspace total of **92 non-test Rust `Sha256` files** before Phase 1D (**88 remaining** after migrating 4 Category C files to BLAKE3).

### 2.1 Category A — External Protocol & Cryptographic Standards (MUST REMAIN SHA-256)

#### Core Platform Crates (17 files + 3 multi-profile consumers)

| File                                                        | Governing Standard / Reason                                                                      |
| ----------------------------------------------------------- | ------------------------------------------------------------------------------------------------ |
| `pkgs/id/crates/id-core/src/cose_key_thumbprint.rs`         | **RFC 9679** COSE Key Thumbprint (`SHA-256` / `SHA-384` / `SHA-512`)                             |
| `pkgs/id/crates/id-core/src/oidc_login.rs`                  | **RFC 7636** OIDC PKCE `S256` code challenge                                                     |
| `pkgs/id/crates/id-store/src/login_authorizer.rs`           | **RFC 7636** OIDC PKCE `S256` authorization verification                                         |
| `pkgs/id/crates/id-core/src/opaque_login.rs`                | **RFC 9807** OPAQUE PAKE cipher suite (`SHA-256`)                                                |
| `pkgs/id/crates/id-web/src/sender_constrained.rs`           | **RFC 7638 / RFC 9449** JWK Thumbprint & DPoP `ath` (`SHA-256`)                                  |
| `pkgs/id/crates/id-core/src/seed_phrase.rs`                 | **BIP-39** mnemonic entropy checksum (`SHA-256`)                                                 |
| `pkgs/id/crates/id-worlds/src/world_ssh.rs`                 | **OpenSSH** host key fingerprint (`SHA256:...` via `HashAlg::Sha256`)                            |
| `pkgs/id/crates/id-worlds/src/world_ssh/client.rs`          | **OpenSSH** client verification of `SHA256:...` host fingerprints                                |
| `pkgs/id/crates/id-worlds/src/world_caller_context.rs`      | **RFC 2104** HMAC-SHA256 caller-context MAC (cross-verified with Cloudflare Worker WebCrypto)    |
| `pkgs/id/crates/id-web/src/world_ws.rs`                     | **RFC 2104 / RFC 5869** WebSocket handshake / token MAC (`SHA-256`)                              |
| `pkgs/id/crates/id-web/src/collab/graph/presence/gossip.rs` | **RFC 5869** HKDF-SHA256 gossip key derivation                                                   |
| `pkgs/id/crates/id-core/src/graph/blob_migration/crypto.rs` | **RFC 5869** HKDF-SHA256 blob migration envelope key derivation                                  |
| `pkgs/id/crates/id-core/src/recovery_codes.rs`              | **RFC 2104** HMAC-SHA256 / SHA-256 recovery code verification                                    |
| `pkgs/id/crates/id-core/src/hash_profile.rs`                | Explicit multi-profile verifier supporting both `RawBlake3_256` and `AtlasChunkSha256Utf8`       |
| `pkgs/id/crates/id-core/src/id_shape.rs`                    | Multi-profile content ID shape parser/validator (`raw-blake3-256` and `atlas-chunk-sha256-utf8`) |
| `pkgs/id/crates/id-core/src/content_id.rs`                  | Content ID bridge preserving multi-profile verification without digest translation               |
| `pkgs/id/crates/id-core/src/graph/journal.rs`               | Multi-profile content-id handling (`HashProfile`)                                                |

_(Multi-profile consumers in `id-store`: `pkgs/id/crates/id-store/src/blob_object_store.rs`, `graph_query_ir.rs`, and `replay_graph.rs` dispatch through `HashProfile` without importing `sha2` directly.)_

#### External-Protocol Adapter Crates (9 files)

| File                                                  | Governing Standard / Reason                                          |
| ----------------------------------------------------- | -------------------------------------------------------------------- |
| `pkgs/id/crates/id-import-atproto/src/apply.rs`       | **ATProto / IPLD** CIDv1 `sha2-256` record application               |
| `pkgs/id/crates/id-import-atproto/src/cid.rs`         | **IPLD** CIDv1 multihash `0x12` (`sha2-256`)                         |
| `pkgs/id/crates/id-import-atproto/src/did.rs`         | **ATProto** DID document & PLC digest verification                   |
| `pkgs/id/crates/id-import-atproto/src/live_verify.rs` | **ATProto** live commit & CAR block `sha2-256` verification          |
| `pkgs/id/crates/id-import-atproto/src/mst.rs`         | **ATProto** Merkle Search Tree key hashing (`SHA-256`)               |
| `pkgs/id/crates/id-import-atproto/src/plc.rs`         | **did:plc** genesis operation `SHA-256` base32 DID derivation        |
| `pkgs/id/crates/id-import-atproto/src/repo.rs`        | **ATProto** repository commit/CAR verification                       |
| `pkgs/id/crates/id-platform-gemini/src/curator.rs`    | **Gemini** TLS certificate `SHA-256` TOFU pinning                    |
| `pkgs/id/crates/id-platform-gemini/src/lib.rs`        | **Gemini** TLS server certificate `SHA-256` fingerprint presentation |

---

### 2.2 Category B — Wire-Pinned v1 Signed Envelopes, Cross-Host Digests & Named `sha256` Fields (KEEP SHA-256 in v1)

Changing these to BLAKE3 without a versioned v2 wire migration would break cross-node signature verification, offline replay proofs, browser WebCrypto `buildSha256` parity, or public struct/JSON fields explicitly named `sha256`.

#### Core Platform Crates (38 files)

- **Browser WebCrypto `buildSha256` & Web Session Parity (5 files)**:
  - `pkgs/id/crates/id-worlds/src/program_bundle.rs` — WASM/program bundle `sha256` matching browser `computeWasmSha256`
  - `pkgs/id/crates/id-worlds/src/sandbox.rs` — guest module hash pin & sandbox attestation
  - `pkgs/id/crates/id-web/src/sessions.rs` — session token digest verification
  - `pkgs/id/crates/id-web/src/identity.rs` — web identity/token hash digest
  - `pkgs/id/crates/id-web/src/default_home_routes/apps_common.rs` — `sha256_hex` helper used for ATProto commit verification, interchange attachment prefixes, and signed v1 route envelopes
- **Explicitly Named Public/HTTP `sha256` Fields (2 files)**:
  - `pkgs/id/crates/id-core/src/discovery.rs` — `DefaultsProvenance { sha256: Option<String>, .. }` public API field
  - `pkgs/id/crates/id-web/src/presentation.rs` — `AssetEntry { hash: String, .. }` documented HTTP cache-busting SHA-256 prefix
- **Signed Federation & Artifact v1 Wire Contracts (`id-sync`, 12 files)**:
  - `pkgs/id/crates/id-sync/src/artifact.rs`
  - `pkgs/id/crates/id-sync/src/bridge_export.rs`
  - `pkgs/id/crates/id-sync/src/federation/slices/b06_rejection_events.rs`
  - `pkgs/id/crates/id-sync/src/federation/slices/b07_conflict_report.rs`
  - `pkgs/id/crates/id-sync/src/federation/slices/b09_anti_entropy.rs`
  - `pkgs/id/crates/id-sync/src/federation/slices/b17_query_grants.rs`
  - `pkgs/id/crates/id-sync/src/federation/slices/b19_signed_receipt.rs`
  - `pkgs/id/crates/id-sync/src/federation/slices/b20_request_identity.rs`
  - `pkgs/id/crates/id-sync/src/federation/slices/b21_result_dedup.rs`
  - `pkgs/id/crates/id-sync/src/federation/slices/b24_topology_probe.rs`
  - `pkgs/id/crates/id-sync/src/federation/slices/b29_receipt_contradiction.rs`
  - `pkgs/id/crates/id-sync/src/federation/slices/b32_ingest_gate.rs`
- **Signed Directory & Keyset v1 Wire Contracts (`id-directory`, 7 files)**:
  - `pkgs/id/crates/id-directory/src/directory.rs`
  - `pkgs/id/crates/id-directory/src/directory/validate.rs`
  - `pkgs/id/crates/id-directory/src/directory_auth.rs`
  - `pkgs/id/crates/id-directory/src/directory_log.rs`
  - `pkgs/id/crates/id-directory/src/keyset.rs`
  - `pkgs/id/crates/id-directory/src/keyset_pairing.rs`
  - `pkgs/id/crates/id-directory/src/recovery.rs`
- **Signed Core Receipts & Manifests (`id-core`, 6 files; `id-store`, 1 file; `id-worlds`, 1 file)**:
  - `pkgs/id/crates/id-core/src/existence_receipt.rs`
  - `pkgs/id/crates/id-core/src/localization_bundle.rs`
  - `pkgs/id/crates/id-core/src/login_binding.rs`
  - `pkgs/id/crates/id-core/src/setup_statement.rs`
  - `pkgs/id/crates/id-core/src/transport_advertisement.rs`
  - `pkgs/id/crates/id-core/src/vfs_location.rs`
  - `pkgs/id/crates/id-store/src/vfs_snapshot.rs` (`"sha256:..."` Parquet snapshot manifest)
  - `pkgs/id/crates/id-worlds/src/world/util.rs` (capability bearer token digest)
- **Signed Capability & Policy Canonical Digests (`id-caps`, 13 files)**:
  - `pkgs/id/crates/id-caps/src/agent_delegation.rs`
  - `pkgs/id/crates/id-caps/src/cap_baseline.rs` (`baseline_key` 64-hex SHA-256 contract)
  - `pkgs/id/crates/id-caps/src/cap_expr.rs`
  - `pkgs/id/crates/id-caps/src/creation_cap.rs`
  - `pkgs/id/crates/id-caps/src/declaration.rs`
  - `pkgs/id/crates/id-caps/src/mcp_bridge.rs`
  - `pkgs/id/crates/id-caps/src/mcp_policy.rs`
  - `pkgs/id/crates/id-caps/src/platform_declaration.rs`
  - `pkgs/id/crates/id-caps/src/platform_performance.rs`
  - `pkgs/id/crates/id-caps/src/platform_performance_fixture.rs`
  - `pkgs/id/crates/id-caps/src/specialization.rs`
  - `pkgs/id/crates/id-caps/src/work_surfaces.rs`
  - `pkgs/id/crates/id-caps/src/world_facts.rs`

#### Peripheral Crates, Facade (`pkgs/id/src/`), and Benchmarks/Fixtures (17 files)

- `pkgs/id/crates/id-bridge-irc/src/bridge.rs` — IRC bridge message/transcript digest
- `pkgs/id/crates/id-config/src/rollout.rs` — deterministic rollout cohort hashing
- `pkgs/id/crates/id-currency-registry/src/grants.rs` — signed currency grant digest (cross-verified with `hosted-worker/src/currency/crypto.ts`)
- `pkgs/id/crates/id-pcap/src/receipts.rs` — packet-capture receipt digest
- `pkgs/id/src/{artifact.rs,backup.rs,boards/render.rs,boards/validate.rs,grant_service.rs,grants.rs,hosted_binding.rs,hosted_export.rs,hosted_ingest.rs,hosted_transfer.rs}` (10 files) — CLI/facade artifact, backup, board-bundle, grant, and Cloudflare `hosted-worker` transfer/ingest SHA-256 parity
- `pkgs/id/benchmarks/src/lib.rs`, `pkgs/id/benchmarks/vm/native-compare/src/main.rs` — VM snapshot benchmark SHA-256 parity with JS harnesses
- `pkgs/id/preservation/fixtures/offline-recovery-v1/source/pkgs/id/crates/id-worlds/src/sandbox.rs` — frozen offline-recovery preservation fixture (immutable historical snapshot)

---

### 2.3 Category C — Purely Local / Internal Rust Digests Migrated to BLAKE3 (Phase 1D, 4 files)

These four files used `Sha256` solely for opaque process-local `u64` cursor salts or private in-memory request fingerprints (never serialized or named as SHA-256 on any wire interface) and were migrated directly to **BLAKE3** in Phase 1D:

| File                                          | Symbol                                        | Previous                          | Migrated To                                                    | Verification                                   |
| --------------------------------------------- | --------------------------------------------- | --------------------------------- | -------------------------------------------------------------- | ---------------------------------------------- |
| `pkgs/id/crates/id-caps/src/query_cap.rs`     | `CapReadPolicy::authority_generation`         | `sha2::Sha256`                    | `blake3::Hasher` (matching `QueryCap::id()`)                   | `cargo test -p id-caps --lib -- query_cap`     |
| `pkgs/id/crates/id-caps/src/query_ceiling.rs` | `CeilingReadPolicy::authority_generation`     | `sha2::Sha256`                    | `blake3::Hasher`                                               | `cargo test -p id-caps --lib -- query_ceiling` |
| `pkgs/id/crates/id-caps/src/query_policy.rs`  | `ClassifiedGraphPolicy::authority_generation` | `sha2::Sha256` _(import removed)_ | `blake3::Hasher`                                               | `cargo test -p id-caps --lib -- query_policy`  |
| `pkgs/id/crates/id-web/src/idempotency.rs`    | `IdempotencyStore::fingerprint`               | `sha2::Sha256` _(import removed)_ | `*iroh_blobs::Hash::new(request_body).as_bytes()` (BLAKE3-256) | `cargo test -p id-web --lib -- idempotency`    |

---

## 3. Complete JavaScript / TypeScript Audit (`pkgs/id-explorer`, Workers, Sprites, Web)

All production JS/TS SHA-256 usages fall into well-defined standard or v1 cross-runtime interoperability contracts (native browser `crypto.subtle.digest("SHA-256", ...)` and Node `node:crypto` have zero-dependency SHA-256 built in, whereas BLAKE3 is used in JS via `pkgs/id-explorer/graph/blake3.mjs` for native graph addressing and transclusion).

### 3.1 External Standards & Web Platform APIs

- **OAuth / Google JWT / Worker HMAC-SHA256**:
  - `pkgs/id-explorer/src/google.mjs`, `pkgs/id-explorer/src/index.ts` (`RSASSA-PKCS1-v1_5` with `SHA-256`)
  - `pkgs/id/hosted-worker/src/{publication.ts,tenant-ops.ts,world-blob-plane.ts,world-caller-context.ts}` (`HMAC` with `SHA-256` matching Rust `world_caller_context.rs`)
- **HTTP Content Security Policy (`'sha256-...'`)**:
  - `pkgs/id-explorer/stage-flight.mjs`, `pkgs/id/examples/flock-view/standalone.mjs`, `pkgs/id/examples/flock-view/gpu/standalone.mjs`
- **OCI Container Image Digests (`@sha256:`)**:
  - `pkgs/id-explorer/deploy.mjs`
- **Gemini TLS TOFU Verification**:
  - `pkgs/id/examples/tutorials/notes-wall/verify.mjs` (plus E2E probes in `pkgs/id/tests/e2e_multiplatform/`)
- **Multi-Algorithm Checksum Tool**:
  - `pkgs/id-explorer/player/touch/tools.mjs` (`hash-checksum` command surface exposing `sha256`, `blake3`, `sha1`, `md5`, `crc32`)

### 3.2 `id.run/v1` Release Pins, Replay Transcripts & Player Isolation (`pkgs/id-explorer` & `roc-web-wasm`)

- **Core WASM & Replay Hashers**:
  - `pkgs/id/examples/roc-web-wasm/web/{runtime.mjs,live-session.mjs,run-replay.mjs}` (`computeWasmSha256`, `sha256HexSync`, canonical run transcript digest)
- **Player, Isolation, Club & Reach**:
  - `pkgs/id-explorer/player/{player.mjs,cabinet-sw.js,cabinet-smoke.mjs,listing-meter.mjs,release-sizes.mjs,replay-viewer.mjs,replay-worker.mjs,run-dashboard.mjs,run-metering.mjs,run-trail.mjs,saves.mjs,trail-smoke.mjs}`, `player/replays/evidence.mjs`, `player/club/{app-services,competition,score-proof,scores}.mjs`, `player/isolation/{android-prompt,conditions,denial-store,escalation,escalation-dialog,execute,launch,launch-dialog,listing-check,offline-library,offline-private,offline-shell-worker,reader-prompt,reads,release-client,release-demo,sandbox,scopes,source-listing,standing-journal}.mjs`, `reach/{surf,surf-replay,surf-viewer,wake-proof,wake-worker}.mjs`, `reach-portable.mjs`
  - _(Note: `pkgs/id-explorer/player/transclude.mjs` already computes `instantiationSha` with **BLAKE3** via `graph/blake3.mjs`; only an outdated JSDoc comment at L355 still mentions SHA-256.)_
- **Explorer Worker Backend, Store & Build Scripts**:
  - `pkgs/id-explorer/src/{account-administration,account-stage-metrics,builtin-assets,builtin-publications,catalog,catalog-pages,connected-release,garden,graph,historical-play,history-routes,identity,league,named-release,offline-install,offline-private-service,public-closure,queues,r2,rank-custody,release-service,release-session,replay-library,resolution-player,roc-build,roc-release-archive,run-evidence,runs,save-objects,save-session,score-boards,score-host,score-verifier,source-compile,store,tiny-town,validator-archive,vm-score-verifier,wake-verified}.mjs`, `src/{public,realms-release,starter}.ts`, `src/backend/{admission,publisher-form,roc-archive}.mjs`, `src/mail/{catalog,notifications,retention}.mjs`, `src/payments/{app-actions,app-admission,app-harness,authority,wallet-grants}.mjs`
  - `pkgs/id-explorer/store/{author-preview,private-release,publish,release-review,store,wasm-preview}.mjs`
  - `pkgs/id-explorer/{archive-validators,midway-release,offline-shell-build,release-census,score-validator-history}.mjs`, `pkgs/id-explorer/scripts/*.mjs`, `pkgs/id-explorer/community/{panel,private-saves}.mjs`, `pkgs/id-explorer/pages/editor.mjs`, `pkgs/id-explorer/system/system.mjs`
- **Why SHA-256 stays here**: All of these verify or display `buildSha256` / `wasmSha256` / `validatorSha256` against signed `id.run/v1` receipts, D1/SQLite `sha256` columns, R2 object keys, and Rust `program_bundle.rs` / `sandbox.rs`.

### 3.3 VM Consoles & Cartridge Descriptors (`pkgs/id-explorer/platforms/`)

- `pkgs/id-explorer/platforms/sha256.mjs` (pure-JS synchronous FIPS 180-4 SHA-256)
- All **22 VM adapters** (`pkgs/id-explorer/platforms/adapters/{chip8,dos,gb,gba,genesis,glulx,liko12,lowres-nx,makecode-arcade,microw8,n64,nes,pico8,psx,pyxel,snes,tic80,uxn,vircon32,wasm4,zmachine,zzt}.mjs`) and their **21 fixture builders** (`platforms/fixtures/*/build_fixtures.mjs`, `microw8/generate_negative_fixtures.mjs`)
- `platforms/{cartridge-compiler,cartridge-manifest,chip8-console,console-switcher,save-envelope,vm-replay,vm-watch}.mjs` and `platforms/ram-watch/descriptors-{fixtures,vendored}.mjs`
- **Why SHA-256 stays here**: Save-slot isolation keys (`id:vm:v1:<system>:<profile>:<sha256>`), vendored ROM lockfiles, and RAM-watch descriptor lookup tables are keyed by on-disk cartridge SHA-256.

### 3.4 Cloudflare Workers, Web Assets, Sprites & Super

- **`pkgs/id/hosted-worker/src/`** (16 files: `admission-gate`, `attachment-export`, `currency/crypto`, `export`, `initial-binding-route`, `migration-operator`, `migration-snapshot`, `object-plane`, `object-plane-conformance`, `object-plane-r2`, `publish-index`, `references`, `registry-stamp`, `tenant-worker-upload`, `user-do`, `world-blob-store`) + **`pkgs/id/nav-worker/src/index.ts`** + **`pkgs/id/web/`** (`scripts/build-manifest.ts`, `src/world-http.ts`, `src/world-test-connect.ts`) + **`pkgs/id/worker-poc/`**: Object-plane `sha256` content IDs, `atlas-chunk-sha256-utf8`, `payload_sha256`, and bearer-token hashes matching Rust `pkgs/id/src/hosted_*.rs`.
- **Sprites (`pkgs/id/packages/id-sprites/*`, `pkgs/id-explorer/graph/{sprites,picker,sdk,brotli-decoder,boot-cache,kenney/*}.mjs`, `pkgs/id/apps/sprite-studio/studio/*`)**: Native graph descriptors use **BLAKE3**, while image/tile assets carry dual `sha256` content pins (`ReplyData.sha256` in `Sprites.roc`).
- **Super (`pkgs/id-explorer/super/{avatars/achievements,measure-directory,music-jukebox,places-server,places-workerd,shop-server,signed-smoke,sync,theme-dag,world}.mjs`)**: Signed achievement/shop/places HMAC & WebCrypto sync digests (browser + workerd parity).

---

## 4. Complete Roc Apps & Packages Audit (48 `.roc` Files)

### 4.1 External-Standard Library & Protocol Apps (MUST REMAIN SHA-256 — 4 core files + 4 test suites)

| File                                                                                                                                 | Role                                                                                             |
| ------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------ |
| `pkgs/id/packages/id-hash/Sha256.roc` _(+ `package.roc`, `tests/{Consumer,HashBoundary1629z,HashVectors1925z,ShaMd5Edge0716z}.roc`)_ | Pure Roc FIPS 180-4 SHA-256 library (coexists alongside `Blake3.roc`).                           |
| `pkgs/id/apps/hash-checksum/core/App.roc`                                                                                            | Multi-algorithm hash & checksum calculator (offers SHA-256 alongside BLAKE3, SHA-1, MD5, CRC32). |
| `pkgs/id/apps/gemini-viewer/core/App.roc`                                                                                            | Gemini TLS certificate `SHA-256` TOFU pin store (protocol-mandated).                             |
| `pkgs/id/apps/ssh-viewer/core/App.roc`                                                                                               | OpenSSH `SHA256:...` host-key fingerprint store (protocol-mandated).                             |

### 4.2 Wire-Pinned `id.run/v1` (`build_sha256`) & Schema Fields (KEEP SHA-256 in v1 — 22 files + 3 pkg tests)

- **`id.run/v1` Run Graph Schema (`pkgs/id/packages/id-graph/RunGraph.roc` + 2 tests)**:
  The `id.run/v1` replay envelope includes the required field `build_sha256 : Str` verified by `pkgs/id-explorer/src/score-verifier.mjs`, `player/club/score-proof.mjs`, and `examples/roc-web-wasm/web/live-session.mjs`. **17 Roc games** emit this schema field directly:
  `asteroids`, `basalt-borough`, `burrow`, `cart-runner`, `cells`, `colony`, `connect-four`, `defender-scroll`, `hex-tactics`, `lunar-lander`, `mini-crossword`, `morris-mill`, `rogue-fov-dungeon`, `snake-arena`, `sonar-hunt`, `tempest-tunnel`, `territory`.
- **Sprites Wire Schema**: `pkgs/id/packages/id-sprites/Sprites.roc` (+ `tests/Consumer.roc`) — `ReplyData.sha256` matching `id-sprites/web/assets.mjs`.
- **Study Provenance Schema**: `pkgs/id/apps/study/core/App.roc` — `SourceRelation.{sha256, selector_exact_sha256}` external source verification metadata.
- **Documentation / Quiz Reference Only (no SHA-256 computation)**:
  - `pkgs/id/apps/qr/core/App.roc:1196` — quiz answer option text mentioning `"raw-sha256."`.
  - `pkgs/id/packages/id-hidden-view/HiddenView.roc:106` — doc comment noting callers supply any hash function.

### 4.3 Internal Roc Apps Migrated from `hash.Sha256` to `hash.Blake3` (Phase 4 — 14/14 Completed)

All **14 internal Roc apps/examples** that previously imported `hash.Sha256` solely for internal commit-reveal, deck-fairness, paste/snippet addressing, or table state hashing (no external standard or v1 cross-host SHA-256 wire requirement) were migrated to `hash.Blake3` in **Phase 4 (`aa791701b3`)**:

1. `pkgs/id/apps/battleship/core/App.roc` — **migrated to `hash.Blake3`**
2. `pkgs/id/apps/bridge/core/App.roc` — **migrated to `hash.Blake3`**
3. `pkgs/id/apps/codenames/core/App.roc` — **migrated to `hash.Blake3`**
4. `pkgs/id/apps/cribbage/core/App.roc` — **migrated to `hash.Blake3`**
5. `pkgs/id/apps/eights/game/Game.roc` — **migrated to `hash.Blake3`**
6. `pkgs/id/apps/hearts/core/App.roc` — **migrated to `hash.Blake3`**
7. `pkgs/id/apps/holdem/core/App.roc` — **migrated to `hash.Blake3`**
8. `pkgs/id/apps/liars-dice/core/App.roc` — **migrated to `hash.Blake3`**
9. `pkgs/id/apps/oh-hell/core/App.roc` — **migrated to `hash.Blake3`**
10. `pkgs/id/apps/paste-vault/core/App.roc` — **migrated to `hash.Blake3`**
11. `pkgs/id/apps/riichi-mahjong/game/Game.roc` — **migrated to `hash.Blake3`**
12. `pkgs/id/apps/snippet-share/core/App.roc` — **migrated to `hash.Blake3`**
13. `pkgs/id/apps/spades/core/App.roc` — **migrated to `hash.Blake3`**
14. `pkgs/id/examples/roc-kit-table/core/App.roc` — **migrated to `hash.Blake3`**

_(Live verification confirms `0` Category D apps remain: the ONLY Roc app importing `hash.Sha256` under `pkgs/id/apps/` and `pkgs/id/examples/` is `pkgs/id/apps/hash-checksum/core/App.roc` [Category A explicit multi-hash tool], alongside `pkgs/id/packages/id-hash/`'s own FIPS 180-4 library and test suites. Category B external wire schemas — including `pkgs/id/apps/study/core/App.roc`'s `id.study-source-relation.v1` and the 17 `id.run/v1` `build_sha256` games — remain intentionally preserved.)_

---

## 5. Verification Commands

Re-run this audit check from repository root at any time:

```bash
# Confirm migrated Rust Category C files contain zero sha2 references:
rg -n 'Sha256|sha2' \
  pkgs/id/crates/id-caps/src/query_cap.rs \
  pkgs/id/crates/id-caps/src/query_ceiling.rs \
  pkgs/id/crates/id-caps/src/query_policy.rs \
  pkgs/id/crates/id-web/src/idempotency.rs

# Run unit tests for migrated Rust modules:
CARGO_INCREMENTAL=0 cargo test --manifest-path pkgs/id/Cargo.toml -p id-caps --lib -- query_cap query_ceiling query_policy
CARGO_INCREMENTAL=0 cargo test --manifest-path pkgs/id/Cargo.toml -p id-web --lib -- idempotency

# Confirm ONLY hash-checksum imports hash.Sha256 across pkgs/id/apps/ and pkgs/id/examples/ (1 match = Category A; 0 Category D remaining):
rg -n 'import hash\.Sha256' pkgs/id/apps/ pkgs/id/examples/
```
