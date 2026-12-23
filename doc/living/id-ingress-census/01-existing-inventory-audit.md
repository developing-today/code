# pkgs/id Ingress-Path Census — Part 1: Existing Inventory Audit & Method

- **Snapshot commit**: `a403639abde997202067f6d84122eee251e46386`
- **Generated (UTC)**: `2026-12-09T18:38:33Z`
- **Tracking**: Refs #20791, Refs #10192, Refs #20785
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`; all file paths and symbol definitions verified directly against the checked-in tree at `a403639abde997202067f6d84122eee251e46386`).

## 1. Reproducible Census Method

To allow future runs to re-derive and diff this baseline mechanically without relying on the existing inventory as an oracle:

1. **Inventory verification**: Parse every `| P-... |` row in `pkgs/id/tests/operation-path-inventory.md`, confirm the referenced file and symbol exist in `pkgs/id/` at `a403639abde997202067f6d84122eee251e46386`, and verify whether the named bypass test file exists.
2. **Adapter enumeration**: Search all `*.rs` and `*.ts` files under `pkgs/id/` (excluding `tests/` and `*_test.rs`) for `AdmissionPipeline`, `AdmissionGate`, `admit_canonical`, `admit_transport_verified`, `admitHostedBridgeBatch`, and `pub struct *Admission`.
3. **Code-derived ingress discovery**: Enumerate public entry points (`pub fn`, `pub async fn`, `export function`, `export async function`, and HTTP/WebSocket route handlers) across `pkgs/id/src/`, `pkgs/id/crates/*/src/`, and `pkgs/id/hosted-worker/src/` matching ingress/write/import/sync/restore/publish/accept/receive/submit/handle verbs, then inspect each surface for store writes, pipeline wiring, inventory row presence, and test coverage.
4. **Disposition classification**:
   - **Confirmed gated**: Wired through `AdmissionPipeline` / `AdmissionGate` (or equivalent documented fixed gate) with bypass tests.
   - **Wired-but-partial / missing bypass test**: Adapter exists or fixed check exists, but direct callers remain or bypass test is `MISSING` -> propose conformance series or caller migration.
   - **Un-wired / uninventoried**: External data reaches a store without routing through `pkgs/id/crates/id-store/src/admission.rs` and without a row in `pkgs/id/tests/operation-path-inventory.md` -> file production follow-up issue (never fixed inside the census).

## 2. Verification of All 17 Existing Inventory Rows

All 17 rows in `pkgs/id/tests/operation-path-inventory.md` (enforced by `pkgs/id/tests/admission_path_coverage.rs`) were checked against `a403639abde997202067f6d84122eee251e46386`. **Zero rows are orphaned**; all 17 referenced files and symbols exist.

| ID | Class | Entry point (verified at `a403639abd`) | Pipeline adapter present? | Bypass test present? | Inventory status | Census audit notes & follow-up |
| --- | --- | --- | --- | --- | --- | --- |
| `P-ING-01` | ingress | `crates/id-sync/src/envelope.rs` (`verify`, line 86) | Yes (`FriendEnvelopeAdmission`, line 163) | Yes (`tests/friend_envelope_admission.rs`) | `partial` | Direct `Envelope::verify` callers remain; caller-migration work needed. |
| `P-ING-02` | sync | `crates/id-sync/src/envelope_net.rs` (`answer_frames`, line 150) | No (`AdmissionPipeline` not wired) | **No (`MISSING`)** | `partial` | **Miss**: missing bypass test and pipeline adapter. Propose conformance series after adapter wiring. |
| `P-ING-03` | query | `crates/id-sync/src/protocol.rs` (`handle`, line 1405) | Yes (`MetaProtocolAdmission`, line 110) | Yes (`tests/meta_protocol_admission.rs`) | `partial` | Direct `MetaProtocol::handle` callers remain. |
| `P-ING-04` | ingress | `crates/id-web/src/routes.rs` (`create_router`, line 500) | Yes (`WebRouteAdmission`, `crates/id-web/src/admission.rs:38`) | Yes (`crates/id-web/tests/web_route_admission.rs`) | `partial` | Axum handlers (`collab.rs`, `tags_ws.rs`, `wss_https.rs`) still execute directly without middleware; see Part 5. |
| `P-ING-05` | ingress | `src/hosted_export.rs` (`verify_import`, line 799) | Yes (`HostedImportAdmission`, line 1017) | Yes (`tests/hosted_export_admission.rs`) | `partial` | **Miss**: `src/hosted_ingest.rs:272` (`ingest_import`) still consumes raw `verify_import` token instead of `HostedImportAdmission`; see Part 2. |
| `P-ING-06` | sync | `src/backup.rs` (`verify`, line 162) | Yes (`BackupAdmission`, line 977; sole mutation path) | Yes (`tests/backup_admission.rs`) | `gated` | Confirmed gated; private store methods block external bypass. |
| `P-WR-01` | write | `crates/id-core/src/membership/gate.rs` (`admit`, line 28) | Fixed domain gate (`admit`) | Yes (`tests/membership_scenarios.rs`) | `gated` | Confirmed gated. |
| `P-WR-02` | write | `crates/id-events/src/event_store/ingest.rs` (`ingest`, line 163) | Yes (`EventsAdmission`, `BridgeBatchAdmission`, `admitHostedBridgeBatch`) | Yes (`hosted-worker/test/bridge-do.test.ts`) | `gated` | Confirmed gated for native/hosted Bridge V2; non-bridge `user-do.ts` write routes are uninventoried (see Part 5). |
| `P-WR-03` | write | `crates/id-worlds/src/world_store.rs` (`FileJournal`, line 86) | Yes (`WorldJournalAdmission`, line 2249) | Yes (`crates/id-worlds/tests/world_journal_admission.rs`) | `partial` | Direct `FileJournal::append` callers remain. |
| `P-WR-04` | write | `src/grant_service.rs` (`RegistrationService::register`, line 681) | Yes (`AdmissionPipeline` + `GrantAdmissionIntent`) | Yes (`src/grant_service.rs` unit tests) | `gated` | Confirmed gated. |
| `P-RD-01` | read | `src/blob_gate.rs` (`decide`) | Fixed read gate | Yes (`tests/blob_gate.rs`) | `gated` | Confirmed gated (read-only). |
| `P-RD-02` | read | `src/blob_gate.rs` (`decide_with_blocks`) | Fixed read gate | Yes (`tests/blob_gate.rs`) | `gated` | Confirmed gated (read-only). |
| `P-SY-01` | stream | `crates/id-sync/src/log_sync.rs` (`run_log_sync`, line 639) | Yes (`SyncAdmission` on `/id-sync/2`) | Yes (`crates/id-sync/src/log_sync.rs`) | `gated` | Confirmed gated; `/id-sync/1` legacy opt-in explicitly documented. |
| `P-SY-02` | sync | `crates/id-sync/src/dht.rs` (`from_worlds`, line 38) | Opt-in policy gate | Yes (`tests/dht_opt_in.rs`) | `gated` | Confirmed gated (advisory discovery). |
| `P-QY-01` | query | `crates/id-sync/src/federation/slices/mod.rs` (`B_SLICE_REGISTRY`, line 4) | No (`AdmissionPipeline` not wired) | **No (`MISSING`)** | `unmigrated` | **Stale inventory description**: `b18_query_privacy.rs` and `b19_signed_receipt.rs` now exist in code alongside `b02..b32`; see Part 3. |
| `P-BU-01` | bucket | `crates/id-core/src/port.rs` (`ObjectBucketPort`, line 336) | No production adapter | Yes (`tests/port_contract.rs`) | `unmigrated` | Confirmed unmigrated (port contract only). |
| `P-PORT-01` | write | `crates/id-core/src/port.rs` (`Port`) | Port contract capability gate | Yes (`tests/store_port_boundary.rs`) | `gated` | Confirmed gated. |

## 3. Summary of Cross-Tree Census Series

The code-derived discovery across the full `pkgs/id` workspace is split into four companion files in `doc/living/id-ingress-census/`:

- **Part 2** (`02-importers-and-bridges.md`): External importers & protocol bridges (`id-import-atproto`, `id-import-notion`, `id-bridge-irc`, `src/hosted_ingest.rs`, `src/device_bridge.rs`, `id-android-remote`).
- **Part 3** (`03-directory-sync-and-federation.md`): `id-directory`, non-inventoried `id-sync` ingress (`relay_ingest`, `artifact`, `registry`), and implemented `id-sync/src/federation/` slices & record store.
- **Part 4** (`04-worlds-and-events.md`): `id-worlds` import/restore/replication/intent/registry/gallery/SSH/Telnet ingress and non-inventoried `id-events` surfaces.
- **Part 5** (`05-web-hosted-and-currency.md`): `id-web` WS/HTTP mutation handlers, non-bridge `hosted-worker` routes, `src/hosted_binding.rs`, `src/currency/` gateways, and `id-pg` registration.

## 4. Proposed Conformance Series (Existing Inventory Gaps)

1. **`P-ING-02` bypass & framing conformance series**: Once `crates/id-sync/src/envelope_net.rs :: answer_frames` is wired through `AdmissionPipeline`, add `pkgs/id/tests/envelope_net_admission.rs` covering malformed frames, unauthorized peers, replay rejection, and pre-commit refusal without store side effects.
2. **`P-ING-05` downstream ingest conformance series**: After `src/hosted_ingest.rs :: ingest_import` requires an `AdmissionReceipt` from `HostedImportAdmission` rather than raw `VerifiedImport`, add bypass tests asserting un-admitted bundles cannot reach `hosted_ingest`.
