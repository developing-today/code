# pkgs/id Ingress-Path Census — Part 5: Web, Hosted Worker, Currency, & PG Surfaces

- **Snapshot commit**: `a403639abde997202067f6d84122eee251e46386`
- **Generated (UTC)**: `2026-12-09T18:38:33Z`
- **Tracking**: Refs #20791, Refs #10192, Refs #20785
- **Method**: Derived from `pkgs/id/crates/id-web/src/`, `pkgs/id/hosted-worker/src/`, `pkgs/id/src/hosted_binding.rs`, `pkgs/id/src/currency/`, `pkgs/id/src/currency_poc/`, and `pkgs/id/crates/id-pg/src/`, cross-referenced against `pkgs/id/tests/operation-path-inventory.md` (`P-ING-04`, `P-WR-02`) and `pkgs/id/crates/id-store/src/admission.rs`.

## 1. `crates/id-web` Real-Time & HTTP Mutation Handlers (vs `P-ING-04`)

`P-ING-04` lists `crates/id-web/src/routes.rs :: create_router` as `partial` because `WebRouteAdmission` is not yet wired into Axum middleware. Code inspection confirms three high-traffic mutation handlers execute directly without `WebRouteAdmission`:

| Path | Code location (verified at `a403639abd`) | Store / state reached | `AdmissionPipeline` adapter? | Inventory row? | Tests present? | Follow-up disposition |
| --- | --- | --- | --- | --- | --- | --- |
| Collaborative editing WebSocket & checkpoint publish | `crates/id-web/src/collab.rs:1693` (`ws_collab_handler`), `:348` (`try_apply_steps`), `:1122` (`publish_note_checkpoint`) | Persisted note documents & ProseMirror step history | **No** | Subsumed under `P-ING-04` (`partial`) | Unit tests in `collab.rs` | Wire `WebRouteAdmission` middleware into `create_router` and add WS step-mutation bypass test. |
| Tags WebSocket & HTTP set/delete handlers | `crates/id-web/src/tags_ws.rs:206` (`ws_tags_handler`), `:364` (`set_tag_handler`), `:411` (`del_tag_handler`) | Retained tag store | **No** | Subsumed under `P-ING-04` (`partial`) | Unit tests in `tags_ws.rs` | Same `P-ING-04` router-middleware migration. |
| HTTPS/SSE bridge POST handler | `crates/id-web/src/wss_https.rs:247` (`https_post_handler`) | Bridge session ingress over HTTPS | **No** | Subsumed under `P-ING-04` (`partial`) | Unit tests in `wss_https.rs` | Same `P-ING-04` router-middleware migration. |

## 2. Hosted Worker (`pkgs/id/hosted-worker/src/`) Non-Bridge Write Routes

`P-WR-02` documents `POST /v1/bridge/push`, `GET /v1/bridge/ws` (`admitHostedBridgeBatch`), and `POST /v1/bridge/b02-snapshot`. The following additional write/migration/publication surfaces in `hosted-worker` and `src/hosted_binding.rs` are not inventoried:

| Path | Code location (verified at `a403639abd`) | Store / state reached | `AdmissionPipeline` / hosted gate? | Inventory row? | Tests present? | Follow-up disposition |
| --- | --- | --- | --- | --- | --- | --- |
| Hosted blob upload (`PUT /v1/blobs`) | `hosted-worker/src/user-do.ts:1992` (`PUT /v1/blobs`) | Tenant blob object plane (R2/DO) & blob ref index | **No** (`admitHostedBridgeBatch` not used; uses auth + storage check) | **No** | `hosted-worker/test/blobs.test.ts`, `cse-blobs.test.ts` | File issue: add inventory row for hosted blob upload and verify gate/replay semantics. |
| Hosted migration control & import routes | `hosted-worker/src/user-do.ts:1035` (`POST /v1/migration/import`), `:1038` (`POST /v1/migration/rehome-d1`), `:1129` (`activate`), `:1225` (`seal`); `migration-operator.ts:107` (`handleMigrationOperatorRequest`) | Migrated tenant SQLite/D1 tables & continuity fence | **No** (operator auth + migration fence) | **No** (only `d1-rehome.ts replay()` mentioned as legacy in `P-WR-02`) | Hosted-worker migration/rehome test suite | File issue: inventory hosted migration/transfer mutation routes explicitly. |
| Hosted publish index & tenant worker transfer | `hosted-worker/src/publish-index.ts:233` (`publish`), `tenant-worker-transfer.ts:59` (`transferTenantWorkerState`), `storage-contract.ts:569` (`admit`) | Public publish index & transferred tenant worker state | Separate `storage-contract.ts :: admit` | **No** | Hosted-worker test suite | Track under hosted-worker inventory expansion issue. |
| Hosted binding proof & keyset registration | `src/hosted_binding.rs:1027` (`submit_proof`), `:1365` (`register_keyset`) | Tenant root keyset binding state | **No** | **No** | Unit tests in `src/hosted_binding.rs` | File issue: inventory hosted keyset binding ingress and evaluate `AdmissionPipeline` wiring. |

## 3. Currency Gateway & PostgreSQL Registration Surfaces

| Path | Code location (verified at `a403639abd`) | Store / state reached | `AdmissionPipeline` adapter? | Inventory row? | Tests present? | Follow-up disposition |
| --- | --- | --- | --- | --- | --- | --- |
| Currency gateway admission & request handler | `src/currency/gateway.rs:576` (`admit`), `src/currency/gateway_service.rs:1461` (`handle`), `src/currency/gateway_service/convert.rs:501` (`handle_convert`) | Currency ledger, transfers, and conversion offers | **No** (custom `gateway::admit`) | **No** | Unit tests in `gateway.rs`, `gateway_service.rs` | File issue: inventory currency gateway mutation paths and evaluate uniform `AdmissionPipeline` alignment. |
| Currency PoC intent executor | `src/currency_poc/executor.rs:313` (`submit`) | PoC currency transfer executor | **No** | **No** | No unit tests in `executor.rs` | Classify as PoC or wire behind gateway admission in currency follow-up issue. |
| PostgreSQL adapter registration | `crates/id-pg/src/registration.rs:509` (`register`) | PostgreSQL store registration metadata | **No** | **No** | `crates/id-pg/tests/registration.rs` | File issue: add inventory row (or explicitly scope under `P-PORT-01`) for `id-pg` registration writes. |
