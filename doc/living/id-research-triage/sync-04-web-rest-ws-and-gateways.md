# Research-Inventory Triage — Sync & Transport Part 4: Web, REST, WebSocket, & Gateways

- **Snapshot commit**: `9198bf5c85e48d85a3ad0d3a1af11a8d26623219`
- **Generated (UTC)**: `2026-12-09T21:04:43Z`
- **Tracking**: Refs #20788, Refs #18437, Refs #20785
- **Scope**: 11 un-issued `sync-and-transport` entries from `pkgs/id/book/research/idea-inventory.toml` (`IDEA-0193`, `IDEA-0209`, `IDEA-0212`, `IDEA-0213`, `IDEA-0454`, `IDEA-0467`, `IDEA-0575`, `IDEA-0576`, `IDEA-0588`, `IDEA-0589`, `IDEA-0591`).
- **Dedupe evidence**: Checked live open GitHub issues (`#21533`, `#21543`, `#21544`, `#21546`, `#17070`, `#9087`).
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`).

> **Status update (`bb5a4ab491`, 2026-12-30):** Core `id-web` auth, REST contract, WebSocket profile, collaboration, and `id-core` GraphQL guard slices tracked in this triage file have landed in `pkgs/id/`:
>
> - **Packet Y4-B (`IDEA-0209` — partially landed):** Server-side `prosemirror-collab` per-document collaboration state, MessagePack wire protocol, and step/schema validation have landed in `pkgs/id/crates/id-web/src/collab.rs` (5,883 lines) and `pkgs/id/crates/id-web/src/collab_steps.rs` (3,069 lines; `StepSchema`, `StepRefusal`, `DocModel`, `check_steps`, `check_steps_in_doc`); old-version GC polish remains open.
> - **Packet Y4-C (`IDEA-0467`, `#21451` first slice):** The pre-execution static guard for GraphQL documents (`LIST_FACTOR`, `GqlField`, `GqlFragment`, `OperationKind`, `GqlDocument`, `GraphqlCaps`, `FieldPolicy`, `GuardReport`, `GuardError`, `guard`) has landed in `pkgs/id/crates/id-core/src/graph/graphql_guard.rs` (312 lines). Full `graphql-transport-ws` server wiring and per-protocol latency budgets (`IDEA-0454`) remain open.
> - **Deduped `#21533` (`IDEA-0575`, sender-constrained HTTP/REST/WS capability proofs):** The pure DPoP proof core (`MAX_PROOF_AGE_SECS`, `MAX_PROOF_SKEW_SECS`, `DPOP_PROOF_DOMAIN`, `ProofClaims`, `ProofError`, `jwk_thumbprint`, `access_token_hash`, `ReplayCache`, `verify_dpop_proof`, `SenderConstraint`) has landed in `pkgs/id/crates/id-web/src/sender_constrained.rs` (621 lines).
> - **Deduped `#21543` (`IDEA-0588`, credentialed remote access):** Signed remote access policy and proof verification for `/v1/runs` and `/v1/sessions/*` (`PROOF_DOMAIN`, `REMOTE_PROOF_HEADER`, `RemoteScope`, `PolicyKey`, `RemoteAccessPolicy`, `RemoteProof`, `canonical_message`) have landed in `pkgs/id/crates/id-web/src/remote_access.rs` (1,352 lines).
> - **Deduped `#21544` (`IDEA-0589`, REST API contract standardization — slices landed):** RFC 9457 `application/problem+json` error responses (`Problem` in `pkgs/id/crates/id-web/src/problem.rs`, 209 lines) and transport-free `Idempotency-Key` deduplication (`MAX_KEY_LENGTH`, `IdempotencyKey`, `KeyError`, `RecordedResponse`, `BeginOutcome`, `IdempotencyStore` in `pkgs/id/crates/id-web/src/idempotency.rs`, 675 lines) have landed; full route rollout and cursor pagination remain open.
> - **Deduped `#21546` (`IDEA-0591`, WebSocket profile & binary postcard frames — slice landed):** `id.postcard.v1` profile negotiation and TLV chunk reassembly over the world WebSocket carrier have landed in `pkgs/id/crates/id-web/src/world_ws_profile.rs` (1,416 lines).
> - **Remaining scope:** Packet **Y4-A** (`IDEA-0193`, `IDEA-0212`), old-version GC under **Y4-B**, full route rollout for `#21544`, and `graphql-transport-ws` / latency budgets under **Y4-C** remain open.

## 1. Entry Accounting Table (11 Entries)

| Entry ID    | Tier | Disposition                                                               | Target Packet / Existing Issue / Reason                                                                                                                                |
| ----------- | ---- | ------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `IDEA-0193` | 3    | **Clustered -> Packet Y4-A**                                              | Browser quota, eviction, and process-restart proofs (`QuotaExceededError`, full browser relaunch persistence, honest unsynced-draft loss after whole-origin eviction). |
| `IDEA-0209` | 3    | **Clustered -> Packet Y4-B**                                              | Real-time per-document collaboration sessions in the web UI (save-button sync first, real-time sync + old-version GC later).                                           |
| `IDEA-0212` | 3    | **Clustered -> Packet Y4-A**                                              | Self-hosted tier differs by adapters only, never by protocol behaviour (`#9087`).                                                                                      |
| `IDEA-0213` | 3    | **Partially landed / deduped (`#13918`, `#14774` landed; `#17070` open)** | Service-worker offline shell + IndexedDB cache landed; remaining offline-drafts E2E regression is tracked by open `#17070`.                                            |
| `IDEA-0454` | 3    | **Superseded / split across `#21544`, `#21546`, & Packet Y4-C**           | Track E REST/WS/GraphQL audit completed 2026-12-02; REST (`#21544`) and WS (`#21546`) are filed, leaving GraphQL (`IDEA-0467`) and latency-budget docs in Packet Y4-C. |
| `IDEA-0467` | 3    | **Clustered -> Packet Y4-C**                                              | GraphQL read surface over records/documents/graph queries with `graphql-transport-ws` subscriptions filtered by querier capability.                                    |
| `IDEA-0575` | 3    | **Deduped -> open `#21533`**                                              | Sender-constrained HTTP/REST/WS capability wire profile (RFC 9421 / RFC 9449 DPoP) and REST-only agent gateway is verbatim `#21533`.                                   |
| `IDEA-0576` | 3    | **Deduped -> open `#21533`**                                              | Attenuated ActivityPub/Fediverse bridge and zero-install fragment-to-DPoP plain web capability gateway is verbatim `#21533`.                                           |
| `IDEA-0588` | 3    | **Deduped -> open `#21543`**                                              | Remote credentialed access for `/v1/runs` and `/v1/sessions/*` is verbatim `#21543`.                                                                                   |
| `IDEA-0589` | 3    | **Deduped -> open `#21544`**                                              | REST API contract standardization (RFC 9457 errors, cursor pagination, `Idempotency-Key`) is verbatim `#21544`.                                                        |
| `IDEA-0591` | 3    | **Deduped -> open `#21546`**                                              | WebSocket hardening (frame caps, `/ws/stream` auth & lag), binary `#5808` postcard frames, and `Sec-WebSocket-Protocol` routing is verbatim `#21546`.                  |

## 2. Issue-Ready Packets

### Packet Y4-A: Browser quota/eviction/relaunch proofs and self-hosted adapter-only parity gate (`#9087`)

- **Proposed title**: `test(id-web): add browser QuotaExceeded/eviction/relaunch proofs and self-hosted adapter-only protocol parity check (#9087)`
- **Covers**: `IDEA-0193`, `IDEA-0212`
- **Problem statement**: Browser local-first storage needs real `QuotaExceededError`, full browser relaunch persistence, and honest unsynced-draft loss reporting after whole-origin eviction, alongside an automated parity check ensuring self-hosted and hosted tiers differ strictly by adapters (`#9087`), never protocol semantics.
- **Dedupe evidence**: `#17070` tracks offline-drafts E2E regression; real `QuotaExceededError`/whole-origin-eviction proofs and `#9087` self-hosted parity checks are un-issued.
- **Acceptance sketch**:
  1. Add Playwright/Chromium storage-quota, relaunch, and whole-origin-eviction tests verifying honest draft-loss UX.
  2. Add CI parity tests running identical protocol transcripts against self-hosted and hosted adapter stacks.

### Packet Y4-B: Per-document collaboration sessions in the web UI

- **Proposed title**: `feat(id-web): add per-document collaboration sessions with graceful conflict handling and old-version GC`
- **Covers**: `IDEA-0209`
- **Problem statement**: Each document opened in the web UI needs an isolated collaboration session supporting explicit save-button sync first, followed by live real-time sync with graceful conflict resolution and old-version garbage collection.
- **Dedupe evidence**: Checked open `id-web` issues (`#21546` hardens WebSocket routes, not per-document web editor collaboration sessions).
- **Acceptance sketch**:
  1. Scope web editor sessions per document ID with explicit conflict markers and save-button store sync.
  2. Layer real-time delta streaming over hardened WebSocket routes and prune superseded draft versions.

### Packet Y4-C: Capability-filtered GraphQL read surface (`graphql-transport-ws`) and per-protocol latency budgets

- **Proposed title**: `design(id-web): evaluate capability-filtered GraphQL read surface (graphql-transport-ws) and document per-protocol latency budgets`
- **Covers**: `IDEA-0467`, `IDEA-0454` (remaining latency-budget doc)
- **Problem statement**: Following the Track E audit (`#21544` REST, `#21546` WS), ID needs an explicit evaluation of a capability-filtered GraphQL read/subscription surface (`graphql-transport-ws`) against Track C `GraphQueryIR` (`#21519`) plus documented per-protocol latency budgets.
- **Dedupe evidence**: `#21519` covers `GraphQueryIR` and `#21544`/`#21546` cover REST/WS; GraphQL read/subscription evaluation and per-protocol latency-budget guidance remain un-issued.
- **Acceptance sketch**:
  1. Benchmark/evaluate GraphQL over `GraphQueryIR` with capability-filtered `graphql-transport-ws` subscriptions and publish per-protocol latency budgets in platform docs.

## Fleet Schedule & CI Cross-Reference

- Canonical schedule registry: [`doc/fleet-schedule-registry.md`](../../fleet-schedule-registry.md) (Surface 4 GitHub Actions schedules L732–L843 bidirectionally audited cleanly at `dad52fb9c065`: 98/98 cron workflows match across 193 `.github/workflows/*.yml` files, zero drift).
- Scheduled `id` and drift verification workflows: [`id-docs.yml`](../../../.github/workflows/id-docs.yml) (`name: id docs`, cron `17 7 * * *` UTC, `workflow_dispatch`), [`id-check.yml`](../../../.github/workflows/id-check.yml) (`name: id`, cron `41 8 * * *` UTC, `workflow_dispatch`), and [`drift-census.yml`](../../../.github/workflows/drift-census.yml) (`name: drift census`, cron `17 8 * * *` UTC, `workflow_dispatch`).
