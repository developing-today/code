# Ecosystem Ladder Reconciliation (`S1.10`) — Status & Gap Record

- **Timestamp:** `2026-12-19T02:45:00Z`
- **Base `origin/main` SHA:** `f11bb85a36d2fbdd9d0a94839159eb26ad448be3`
- **Branch:** `feat/b4a-sdks-wants-gallery`
- **Scope:** `S1.10` (`#27685`, `#27657`), reconciling ladder issues `#6278`, `#6291`, `#6293`, `#6294`, `#6308` (and adjacent later steps `#6295`, `#6309`, `#6310`, `#6311`) plus the slice landed by this PR (`S1.5`–`S1.9`, `#21543`).

## Request & Intent

`S1.10` requires that each ecosystem ladder step is either implemented on `origin/main` or explicitly deferred with a tracked issue — none silently assumed shipped. Prior status prose (`doc/super/granular-breakdown.md`, `doc/super/status.md`) still listed `S1.10` as `unknown`/`Open` ("design records only") and cited a stale packaged-app count of `42` instead of the `285` valid `app.toml` manifests present in `pkgs/id/apps/`.

## Ladder Reconciliation Matrix

| Ladder step | Issue | GitHub state | Existing design doc (`origin/main`) | Design PR / merge SHA | Implemented modules on `origin/main` | Explicitly NOT shipped / open gaps |
| --- | --- | --- | --- | --- | --- | --- |
| Core program ecosystem | `#6278` | CLOSED (`status:done`) | `doc/2026-11-10T21-24-00Z_design_id_program_ecosystem/2026-11-10T21-24-00Z_design_id_program_ecosystem.md` | `#8288` (`69ef2ee1a6c58395f28471cffe35ea36fc78b259`) | `#8280` bundle/sideload, `#8281` registry protocol, `#8282` template snapshot export/import | — |
| Program ecosystem v1 (share, fork) | `#6291` | CLOSED (`status:done`) | `doc/2026-11-11T05-01-15Z_design_id_program_ecosystem_v1/2026-11-11T05-01-15Z_design_id_program_ecosystem_v1.md` | `#8541` (`44fd6a414ca5c83069f49e007556b8156b9d909e`) | `pkgs/id/crates/id-worlds/src/program_bundle.rs` (D1–D5 bundles, lineage/fork, ABI descriptors) | No standalone CLI `program` E2E test file in `id-worlds/tests/` |
| Program ecosystem v2 (gallery & updates) | `#6293` | CLOSED (`status:done`) | `doc/2026-11-11T05-24-00Z_design_id_program_ecosystem_v2/2026-11-11T05-24-00Z_design_id_program_ecosystem_v2.md` | `#8547` (`3646bb6c9e61501e61bdec8fda3b51a602c734d2`) | `program_registry.rs`, `program_registry_net.rs`, `program_update.rs`, `WorldService::update_bundle` | `#8546` OPEN (update channels + update flow into worlds); `WorldService::install_bundle` (`world_session/service.rs:888-994`) does not yet consult `TombstoneSet` on direct sideloads; legacy `*.withdrawn` files are not signature-re-verified on `Registry::open_dir` |
| Program ecosystem v3 (public gallery) | `#6294` | CLOSED (`status:done`) | `doc/2026-11-14T13-33-00Z_design_id_program_ecosystem_v3/2026-11-14T13-33-00Z_design_id_program_ecosystem_v3.md` | Task 16804 (linked on `#6294`) | `#10003` list/fetch/search, `#10004` operator layer (author pages, signed collections, overlay), `#10005` admission & transparency list; `id-web/src/gallery.rs`, `id-cli/src/commands/gallery.rs` | No hosted public gallery URL live yet (`S1.13` / `#27685`); `operator/transparency.jsonl` remains unsigned plain JSONL; open PR `#25118` adds `Content-Disposition` attachment header on OK bundle responses |
| Creator tooling v1 (owner basics) | `#6308` | CLOSED (`status:done`) | `doc/2026-11-18_design_id6308_creator_owner_basics_v1.md` | `#11779` (`c1cf733a8b8e579b56d06a77ba716140ca95a2fc`) | `#11774` `world_owner_report.rs`, `#11775` live membership/metrics, `#11776` `world_storage.rs`, `#11777` `id-cli/src/commands/world/owner.rs`, `#11778` moderation actor audit | Minor stale `status/parked` + `queue/parked` labels remain on closed issue `#6308` |
| Adjacent later ladder steps | `#6295`, `#6309`, `#6310`, `#6311` | All CLOSED | `doc/2026-11-23T21-00-00Z_design_id6309_creator_cross_world_v2_outline.md`, `doc/2026-11-24T16-12-00Z_design_id6310_creator_public_world_safety_v3_outline.md`, `doc/2026-11-28T23-46-00Z_design_id6311_creator_ecosystem_v4_outline.md` | — | `creator_index.rs`, `creator_announcements.rs`, `creator_org_views.rs`, `creator_dashboard.rs`, `creator_endpoint.rs`, `creator_placement.rs`, `creator_growth.rs` | `#27685` OPEN (parent delivery discipline); `#27664` OPEN (run history/rankings/SDK) |

## What This Branch (`feat/b4a-sdks-wants-gallery`) Lands

- **`S1.5` & `S1.6` (SDK parity & fixes):**
  - Cross-guest host parity test `pkgs/id/crates/id-worlds/tests/program_sdk_counter_parity.rs` executing checked-in `roc-counter`, `rust-counter`, and `zig-counter` `.wasm` binaries via `Sandbox` and `WorldProgram` (explicitly asserting and documenting real whitespace `restore` divergences).
  - `MAX_OUTPUT_BYTES = 65_536` (streamed without eager `quote` allocation), container `MAX_DEPTH = 64` on both `decode` and `encode`, UTF-16 surrogate pair decoding (rejecting lone surrogates), and rejection of raw unescaped control bytes `0x00..=0x1F` in `pkgs/id/examples/rust-world/src/json.rs`.
  - ASCII-only `text::trim` in `pkgs/id/examples/rust-counter/src/lib.rs` (checked-in `.wasm` binaries cannot be rebuilt without `wasm32-unknown-unknown`, `zig 0.16.0`, or `roc`).
  - Fixed memory leak in `pkgs/id/examples/zig-sdk/src/cap.zig` (`Session.attach` calls `document.deinit(alloc)` when `id` is not pending; not compiled/run locally because `zig 0.16.0` is absent).
  - Updated stale claims in `rust-counter/README.md` and `zig-counter/README.md`.
- **`S1.7` (`wants` protocol & `cap_denied` consistency):**
  - Added `pkgs/id/crates/id-caps/WANTS_PROTOCOL.md` covering all 7 `CapErrorCode` values, all enforced limit constants, duplicate-key rejection, `args` object-or-null rule, optional advisory `"reason"`, and all 63 `PRODUCTION_CATALOG_ENTRIES` (50 runtime + 13 `PlatformModule`s; plus note on 2 `CLIENT_CATALOG_ENTRIES`).
  - Added `pkgs/id/crates/id-caps/tests/wants_protocol_contract.rs` enforcing doc-to-code parity, boundary limits, and `cap_denied` wire output (with `proptest`).
  - Added additive `"error": "cap_denied"` alongside `"cap_denied": true` at all 5 refusal sites in `id-web/src/default_home_routes/layout_caps.rs`.
- **`S1.8` (`runs.rs` verification):**
  - Added additive `"code": "cap_denied"` on missing-required-capability `403` refusals in `id-web/src/runs.rs` (preserving the exact `"error"` message).
  - Added `pkgs/id/crates/id-web/tests/runs_manifest_caps.rs` verifying all `>= 285` packaged `pkgs/id/apps/*/app.toml` manifests deserialize minimal `RunManifest` entries (`root: None`, since `id-web` does not depend on `id-cli`'s `app_manifest` asset loader) and serve HTTP 200 on `GET /v1/apps/{app}/manifest`, unknown apps return 404, missing required caps return 403 `"cap_denied"` without spawning commands, and `Runs`-only proofs cannot create or attach sessions via `POST /v1/runs`.
- **`S1.9` (Authoritative signed tombstone delisting):**
  - Added `TombstoneRole`, `ProgramTombstone`, `SignedProgramTombstone`, `TombstoneError`, `TombstoneSet`, `MAX_TOMBSTONES = 4_096`, `MAX_TOMBSTONE_BYTES = 4_096`, `MAX_SIGNED_TOMBSTONE_FILE_BYTES = 8_192`, `validate_trusted_tombstone_keys`, and `AdmissionConfig::trusted_tombstone_keys` in `id-worlds/src/program_gallery_admission.rs` (Ed25519 `verify_strict` over `TOMBSTONE_DOMAIN || blake3(tombstone)`, pre-parse size cap, duplicate-key-rejecting JSON parsing, control-char rejection on `note`, identity-bound `Author` tombstones matching full `ProgramIdentity` vs trusted `Operator` tombstones matching `content_hash`, `O(log T)` `by_hash` index, monotonic `seq`, anti-replay, equivocation refusal, atomic `TombstoneSet::merge`, and durable `operator/tombstones.jsonl` append/compaction).
  - Added `RegistryError::Tombstoned` (`code = "tombstoned"`) in `program_registry.rs`.
  - Integrated fail-closed `TombstoneSet` loading and enforcement across `Gallery` (`program_gallery.rs`: `list`, `lists`, `fetch`, `search`, `author_page`, `pending`, `publish`, `remove`, `refuse`, `reinstate`, `approve`, and held-bundle identity mismatch rejection on `apply_tombstone`/`sync_tombstones`).
  - Added paginated Iroh `Tombstones` (`MAX_TOMBSTONES_PAGE = 128`) / `ApplyTombstone` (read-only registries accept only trusted `Operator` or held-bundle identity-matching `Author` tombstones), duplicate-key-rejecting JSON parsing across all Iroh gates, and `fetch_checked` helper in `program_registry_net.rs`, HTTP `GET /api/gallery/tombstones` (bounded) + `410 Gone` (`Cache-Control: no-store`) + collection `tombstoned_hashes` annotation in `id-web/src/gallery.rs`, CLI `Tombstone` (size-bounded) / `Tombstones` / `SyncTombstones` (`from_dir` check) in `id-cli/src/{cli,commands}/gallery.rs`, and full E2E + `proptest` CRDT + regression tests in `id-worlds/tests/program_gallery_tombstone.rs`.
- **`#21543` / PR `#26353` reconciliation:**
  - Integrated `id-web/src/remote_access.rs` (credited to PR `#26353` / `fb890068`) with security fixes: rejects `expires_at <= issued_at`, clamps `max_proof_ttl_secs` to `MAX_ALLOWED_PROOF_TTL_SECS = 3_600` (rejecting `0`), validates `key_id` against whitespace/control/newline injection, adds bounded fail-closed `(key_id, nonce)` `ReplayCache` with per-`key_id` quotas updated only after signature verification, documents the TLS/mTLS requirement for `v1` coarse-scope bearer proofs (no HTTP request binding), uses dedicated `X-Id-Remote-Proof` header, checks expanded forwarding headers (`x-forwarded-proto`, `x-forwarded-port`, `x-original-forwarded-for`, `x-client-ip`, `true-client-ip`, `fly-client-ip`, `fastly-client-ip`, `via`), and enforces `RemoteScope::Runs` + `RemoteScope::Sessions` separation on `POST /v1/runs` across all 7 remote-access handler sites (`runs.rs`, `sessions.rs`, `presentation.rs`).

## Tracked Deferred Follow-ups

- Direct-sideload tombstone hook in `id-worlds/src/world_session/service.rs:888-994` (`WorldService::install_bundle`).
- Re-verification of legacy `*.withdrawn` signatures in `Registry::open_dir`.
- Updating `pkgs/id/examples/roc-world/ABI.md` to match `id-caps/WANTS_PROTOCOL.md` (currently outside this branch's file ownership).
- Declaring `[capabilities]` in packaged `pkgs/id/apps/*/app.toml` manifests (currently `0 / 285`) and correcting stale `42` -> `285` counts in `doc/super/`.
- Fleet CI rebuilds for `wasm32-unknown-unknown` (`rust-counter`, `rust-cells`, `rust-orbit`, `rust-colony`), `zig 0.16.0` (`zig-sdk`, `zig-counter`), and `roc` (`roc-counter`).
- `#21543` remaining legs: CLI proof-issuer command and `--remote-access-policy` server flag.
- `#8546` (update channels into worlds) and `S1.13` (hosted public gallery URL).

## Verified when:

1. Every row in the Ladder Reconciliation Matrix names either verified `origin/main` modules or an explicit open issue/gap — zero steps silently assumed shipped.
2. `python3 -I scripts/research_workflow.py check --repo-root .` exits 0 with this record indexed in `doc/README.md`.
3. `cargo test --jobs 2 -p id-caps`, `id-web` (`--lib` + `runs_manifest_caps`, `default_home_routes*`, `web_router_security`), `id-worlds --all-features` (`program_sdk_counter_parity`, `program_gallery_tombstone`, `--lib program_`), `id-cli --lib gallery`, and standalone `examples/rust-*` native unit tests pass (`sandbox::tests::conformance` passes 4/5 with 1 pre-existing upstream `ABI.md` 16-vs-14 export-count mismatch outside B4a owned files).
4. `.github/scripts/check-rust-module-reach.sh` and `python3 -I scripts/research_workflow.py check --repo-root .` exit 0, and every B4a file is below the 2,500-line limit in `pkgs/id/scripts/prod-lines-check.sh` (which currently reports 2 pre-existing upstream files over 2,500 outside B4a owned files: `id-core/src/world_presentation.rs` and `id-store/src/blob_migration/tests.rs`).
