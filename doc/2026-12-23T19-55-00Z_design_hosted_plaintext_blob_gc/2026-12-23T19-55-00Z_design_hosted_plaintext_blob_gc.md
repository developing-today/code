# Hosted plaintext blob GC across tenants (#29536)

## Request and intent

Drew asked on 2026-12-18 for all effort to go to the id project, including scalability and performance in the cloud. Hosted storage cost is one of the open gaps there.

The hosted worker (`pkgs/id/hosted-worker`) deduplicates plaintext blobs across users. `PUT /v1/blobs` writes the bytes once under the bare SHA-256 hash in the jurisdiction's `BLOBS_<j>` R2 bucket, and each user's `UserDO` keeps only its own reference row (`blobs` table, mirrored in the tenant D1 `blob_refs` record, #15538). `DELETE /v1/blobs/{hash}` drops that user's rows and never touches the bytes, because no single object can see the other users' references. Nothing else reclaims them. R2 usage therefore grows with every upload ever made, not with live data.

Client-encrypted blobs use binding-scoped keys (`cse/<binding>/<hash>`), so their only possible referencer is the binding's own object. #29524 (Refs #22238) reclaims those inline on delete. This record covers the shared plaintext case.

## Constraints

- **Never delete referenced bytes.** A missing holder must be impossible; an extra holder only delays GC.
- **No cross-tenant reads.** A sweep must not open other users' Durable Objects or D1 databases, and must not learn which users hold which hash beyond what the ledger needs to count holders.
- **Partition isolation (#3401).** A jurisdiction's ledger sees only that jurisdiction's hashes.
- **Hot path.** Uploads and deletes already cost one D1 write and one R2 head or put. The ledger may add one Durable Object round trip, and only when the user's own reference row is created or removed, not on every dedup hit.
- **Reuse the landed GC machinery.** `GcSweeper` (`src/gc-sweep.ts`, #12806) already implements mark, grace, re-verify, fenced delete, `admitReference` and audit rows over a `ReferenceStore` and `ReferenceIndex`. The public plane (`PublicPlaneDO`) runs it every six hours.

## Design

### Holder ledger

A new Durable Object class, `BlobHolderDO`, one instance per `(jurisdiction, shard)`. The shard is the first two hex characters of the content hash (256 shards per jurisdiction), so the write load of a busy jurisdiction spreads across 256 objects. Each instance holds:

- a `ReferenceStore` for partition `(jurisdiction, tenant-private)` whose rows are `(content_id = hash, holder = binding_id)`, class `standard`;
- a `ReferenceIndex` over that store;
- a `GcSweeper` with the tier's default grace (7 days) and an adapter that deletes the bare-hash key in `BLOBS_<j>`.

The ledger row says only "this binding holds a reference to this hash". It carries no size, name or upload time, so a compromised ledger reveals no more than the dedup flag already does to the uploader.

The instance refuses any hash outside its shard and any jurisdiction other than its own, in the pattern of the sweeper's partition checks.

### Upload

When the `UserDO` is about to create its first reference row for a hash (today's `priorRef.length === 0` branch), it first calls `admit(hash, binding)` on the hash's shard:

1. The shard runs `GcSweeper.admitReference`. A create admitted before a fence clears any candidate. A create that arrives after the hash was fenced is answered `restage`.
2. The shard writes the holder row.
3. The `UserDO` heads and, if needed, puts the bytes as today. On `restage` it always puts, because the fenced delete may already have run. The writer has the bytes in hand, so this is a re-upload, never a loss.

If the admit call fails, the upload fails closed with the existing `tenant_db_unavailable` shape. No bytes are referenced without a holder row.

A dedup hit on the user's own existing reference makes no ledger call.

### Delete

The `UserDO` removes its D1 record and serving row as today, then calls `release(hash, binding)` on the shard last. If `release` fails, the delete still succeeds for the user. The stale holder row only delays GC, and the next reconcile retries the release (see below).

### Sweep

The worker's existing cron (`23 */6 * * *`) gains a second loop. For each jurisdiction it fans out over the shards in batches and calls `sweep` on each `BlobHolderDO`. Inside the shard, `mark` moves hashes with no holder rows into `candidate`, and `sweep` re-verifies past-grace candidates against the shard's own `ReferenceStore`, fences them and deletes the R2 key through the adapter. Every delete writes the existing audit row.

The adapter for bare-hash keys is small: `partition` plus `deleteReplica(contentId, fence)`, which calls `bucket.delete(contentId)` and reports whether an object existed.

### Backfill and the dry-run gate

Plaintext references created before the ledger exists have no holder rows. A sweep must not run with deletes on until every existing reference is registered.

- Each shard keeps a `mode` flag: `dry` (mark and report only) or `live`. New shards start `dry`, as retained objects already do elsewhere (two clean reports before going live).
- A backfill driver walks the account directory, asks each `UserDO` for its plaintext reference hashes (a new internal route that lists hashes only), and admits each one. Admission is idempotent, so the walk can be re-run.
- When a full walk completes with no failures, the driver records a backfill epoch in each shard. A shard goes `live` only after two consecutive sweeps whose dry-run candidate sets were stable and the backfill epoch is set.

### Reconcile

`UserDO.reconcileServingIndex` already rebuilds the serving index from the D1 record. It gains a ledger step: for each plaintext reference it holds, re-admit (idempotent); for each hash released while the ledger was down, retry the release. This closes both failure windows above.

## Scale

- Ledger writes happen once per (user, hash) pair, not per request.
- 256 shards per jurisdiction keep each object's write rate low; the shard count is a constant that can grow later by splitting on a longer prefix, because a hash only ever maps to one shard at a time and the split can be done by copying rows under a fence.
- Each sweep touches only its shard's candidates, with the existing `limit`.

## Slices

1. `BlobHolderDO` with schema, `admit`, `release`, `sweep` (dry only), bare-hash adapter and partition tests. Not bound in `wrangler.toml` yet.
2. Upload and delete wiring in `UserDO`, behind a `BLOB_HOLDERS` binding check (absent binding: today's behaviour).
3. Reconcile step and the internal hash-list route.
4. Backfill driver and the dry-run to live gate.
5. Bindings in `wrangler.toml` and `wrangler.deploy.toml`, cron fan-out, deploy and a live dry-run report.

## Verified when

- A plaintext blob uploaded by two users survives the first user's delete and is deleted from R2 after the second user's delete plus the grace period (test with fake buckets and a fake clock).
- An upload that races the fence is answered `restage`, re-puts its bytes and reads back afterwards.
- A shard in `dry` mode never deletes, and a shard without a backfill epoch never leaves `dry`.
- A shard refuses a hash from another shard or jurisdiction.
- A failed `release` leaves the bytes in place, and the next reconcile releases it.
- After slice 5, a live dry-run report from each jurisdiction lists the candidate count and bytes, matched against an R2 listing of bare-hash keys.

---

## 2026-12-23T21-10-00Z Update: slices 1 to 3 landed

- Slice 1 (#29542): `BlobHolderLedger`, `BareHashBlobAdapter`, the dry-run gate (`recordBackfill`, two dry sweeps, `promote`).
- Slice 2 (#29548): `BlobHolderDO` named `<jurisdiction>:<shard>` in a restricted `BLOB_HOLDERS` namespace; UserDO admits before reusing or writing plaintext bytes, re-puts on `restage`, and releases last on delete. Without the binding nothing changes.
- Slice 3 (#29555): internal `POST /v1/blob-holders/sync` on UserDO (paged admission of the binding's plaintext hashes, retry of releases that failed on delete); the front door strips the internal header.

---

## 2026-12-23T21-10-00Z Discovery: tenant Worker scripts serve blobs too

Tenants with an activated per-tenant D1 database are served by their own Workers for Platforms script (`tenant-worker-binding.ts`), which runs the same UserDO code with the same jurisdiction `BLOBS_<j>` bucket. Their plaintext uploads share bare-hash keys with everyone else's, so a live sweep is only safe once those scripts admit and release holders too. Otherwise a tenant-Worker reference to a hash that another user releases would look unreferenced.

Two changes follow:

- Tenant Worker uploads gain a `BLOB_HOLDERS` binding that points at the hosted worker's `BlobHolderDO` class (a cross-script Durable Object binding), added in `tenantWorkerBindings`. Existing tenant scripts pick it up on their next upload.
- The backfill driver must reach tenant-Worker tenants through the dispatch namespace, as the front door does, and the dry-run gate's `recordBackfill` is sent only after every active binding, on either path, synced without error. A binding whose route cannot be resolved counts as a failure, so the ledger stays dry.

## 2026-12-23T21-10-00Z Decision: the backfill runs from the cron, a page at a time

A Worker invocation has a bounded number of subrequests, so the backfill cannot walk every binding at once. The scheduled handler advances it: each tick syncs a bounded page of active bindings (`binding_id` order from `TENANCY_DB`) and stores its cursor and error count in `TENANCY_DB.meta` (`blob_holder_backfill`). When a full pass ends with no errors, it records the backfill epoch on every shard of every bound jurisdiction, again in bounded pages across ticks. No operator credential is needed.
