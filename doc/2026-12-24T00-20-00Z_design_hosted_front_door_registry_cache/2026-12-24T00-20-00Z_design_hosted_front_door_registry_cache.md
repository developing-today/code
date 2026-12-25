# Front door registry reads without a central round trip (#29625)

Status: design. Slice 0 (#29653) has merged.

## Intent

Every routed request to the hosted Worker reads one row from the central `TENANCY_DB` before it reaches the tenant (`TenancyRegistry.binding`, a join of `binding`, `account` and `tenant_db`). D1 runs one database's queries one at a time, and Cloudflare's limits page gives 1,000 queries a second as the ceiling for 1 ms queries. So the whole service's request rate is capped at about what one D1 database serves, whatever the number of tenants, and every request pays a round trip to that database.

The goal is to drop that read from the steady-state path without weakening what it guarantees today.

## What the row decides

The read is not only an access check. The front door uses six facts from the row, and the risk of serving a stale copy differs for each.

| Fact                                                          | Changed by            | What a stale copy would do                                                | Does the destination already refuse?                                                                            |
| ------------------------------------------------------------- | --------------------- | ------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------- |
| `binding.status` (active, rebind_pending, superseded)         | rebind route          | serve a rebound or superseded binding                                     | no                                                                                                              |
| `account.state` (active, suspended, closed)                   | operator              | serve a suspended or closed account                                       | no                                                                                                              |
| `tenant_db.state` (suspended, export_only, deleting, deleted) | `TenantOpsDO`         | let writes through to a suspended or deleting tenant                      | no                                                                                                              |
| `tenant_db` jurisdiction                                      | migration coordinator | route to the source jurisdiction after a switch                           | yes: the source UserDO is frozen and then sealed, and the fence lives in the object itself                      |
| `tenant_db.tenant_worker_activation`, database id             | activation            | route to the old UserDO after the tenant Worker took over, or the reverse | the tenant Worker refuses without a verified activation; the old UserDO is not shown to refuse after activation |
| `binding.iroh_id`                                             | rebind route          | forward the old ID key as the bridge identity                             | no                                                                                                              |

The row also picks the branch: tenancy routes go to `TenantOpsDO`, world sessions and publications have their own paths, and data-plane routes go to the UserDO or the tenant Worker.

## Options compared

1. **In-isolate cache with a TTL.** Cheap, and it needs no new writes. Its revocation window is the TTL for every fact above, and nothing can shorten it, because a write cannot reach other isolates. Its hit rate depends on how much of one tenant's traffic lands on one isolate, which Cloudflare does not promise.
2. **Push the row into the UserDO and route on the credential alone** (as #29625 first sketched it). This does not work as stated. The row picks the destination (UserDO, tenant Worker, `TenantOpsDO`, the public plane), so the front door cannot route without it. It would also need a second write, through an outbox, on every state change.
3. **D1 read replication.** This spreads the reads across replicas and lifts the single-database ceiling. It keeps the round trip, and a replica read outside a session can lag, which is the same kind of window as option 1.
4. **Epoch-stamped cache with checks at the destination (recommended).** This is option 1, but correctness no longer depends on the TTL. Details below.

## Recommended design

**Registry epoch.** Add `registry_epoch INTEGER NOT NULL DEFAULT 0` to `binding`. Every write that changes one of the six facts for a binding bumps it in the same statement or batch: rebind, account suspend and resume, tenant lifecycle moves, jurisdiction switch, and tenant Worker activation. A change at the account level bumps every binding of that account.

**The front door caches the row by binding id**, with its epoch, in isolate memory for up to `REGISTRY_CACHE_TTL_MS`, which defaults to 60 seconds. A request that hits the cache forwards `x-hosted-registry-epoch` to the destination, and the front door strips any copy a client sent, the same way it strips the routing headers.

**The destination keeps an epoch floor.** The UserDO and the tenant Worker's UserDO store the highest registry epoch they have been told about, in their own storage. A request whose epoch is below the floor is refused with `409 registry_stale` before it reaches any route. The front door then drops its cache entry, reads the registry fresh, and retries once.

**Writers raise the floor after they commit.** The step that changes the central row then calls the destination with the new epoch, using an internal principal header such as the migration and holder ones. If the destination cannot be reached, the step is recorded in an outbox table in `TENANCY_DB`, and the cron retries it. The window for that binding is how long the outbox takes to deliver, and never more than the TTL, because every cache entry expires within it.

**Routes stay on the fresh read where no destination can hold a floor.** `/v1/tenant/*` (`TenantOpsDO` reads its own state), publications (the public plane is per jurisdiction, not per binding), world sessions and every internal route keep today's read on each request. Only data-plane routes use the cache, and they are most of the traffic.

**Refusals are never cached.** A missing, inactive or mismatched row is read fresh on every request, so a binding that becomes active is served at once.

### Windows after this design

| Change                                                | Window                                                                                                          |
| ----------------------------------------------------- | --------------------------------------------------------------------------------------------------------------- |
| Rebind, suspend, closing an account, tenant lifecycle | from the commit until the destination's floor is raised: one internal call, at most the TTL if the outbox fails |
| Jurisdiction switch                                   | none: the source fence refuses, as today                                                                        |
| Tenant Worker activation                              | none, once the activation step also raises the old UserDO's floor                                               |
| A binding that becomes active                         | none                                                                                                            |

The tenancy architecture design already accepts a window for suspension. In its lifecycle table, existing credentials "expire on their own TTL" after a suspension. This design keeps the window that short, or shorter.

## Slices

0. Start the registry read and the directory reads together (#29653, merged). Each request waits for one round trip instead of two.
1. Add `registry_epoch` and bump it in every writer, with a test for each writer that checks the bump.
2. Store an epoch floor in UserDO and refuse a stale epoch with `409 registry_stale`, plus the internal route that raises the floor.
3. Writers raise the floor after they commit, through an outbox in `TENANCY_DB` that the cron drains.
4. Add the front door cache, data-plane routes only, with the refresh and one retry on `registry_stale`. It is switched off by default and turned on by setting `REGISTRY_CACHE_TTL_MS`.
5. Set the floor from tenant Worker activation, and refuse in the old UserDO once a tenant Worker owns it, if it does not refuse already. The cache is not turned on for D1 tenants until this slice lands.

## Not in scope

The per-request directory reads (`HOSTED_DIRECTORY`) stay as they are. They hold the migration phase, which the source fence already enforces. They can retire with the legacy inventory.

## 2026-12-24T00:50:00Z Revision: a content stamp instead of a central epoch

The central `TENANCY_DB` schema is not migrated by the deploy workflow. Production is at version 5, applied by hand. An epoch column would therefore need a manual migration before any slice could ship, and a trigger bug in that migration would break every rebind and lifecycle write. A content stamp needs no central change and gives the same guarantee.

- **Stamp.** `registryStamp(row)` is a hash of the six facts the front door uses, in a fixed order. The front door computes it from whatever row it routed on, whether fresh or cached, and forwards it as `x-hosted-registry-stamp`. It strips any copy a client sent.
- **The destination verifies.** The UserDO keeps the last stamp it verified, in memory only. A request whose stamp matches is served. On a mismatch, or when it holds no stamp (a new or evicted object), the UserDO reads the central row itself, which it can because it shares the Worker's `TENANCY_DB` binding. If the fresh stamp equals the request's stamp, it stores the stamp and serves. Otherwise it refuses with `409 registry_stale`, and the front door rereads and retries once.
- **Writers invalidate.** After a writer commits, it tells the binding's UserDO to drop its verified stamp, so the next request is checked against the central row. Dropping a stamp is idempotent and needs no ordering, so a late or repeated call is harmless. A lost call reopens the window only until the cache entry expires.
- **Steady state.** The front door reads the central row only on a cache miss. The UserDO reads it only after an invalidation, a mismatch or an eviction.

This replaces slices 1 to 3 above:

1. Add `registryStamp`, have the front door forward it, and have the UserDO verify it on data-plane requests, reading the central row on a mismatch. The front door still reads fresh on every request, so behaviour is unchanged, apart from one central read per object wake.
2. Writers (rebind, tenant lifecycle publish, tenant Worker activation, migration switch) drop the destination's stamp after they commit.
3. Front door cache, as slice 4 above.

The windows table is unchanged. Tenant Worker scripts have no `TENANCY_DB` binding, so D1 tenants that use one stay on the fresh read until slice 5.

## 2026-12-24T01:40:00Z Update: verify age and the cache

- The UserDO trusts a verified stamp for at most 10 seconds (`REGISTRY_VERIFY_MAX_AGE_MS`), then reads its row again. That bounds the window when no writer drops the stamp, so writer drops shorten the window but are no longer needed for correctness.
- The front door cache has landed, off by default. Setting `REGISTRY_CACHE_TTL_MS` turns it on for bodyless data-plane requests only, and only when `HOSTED_DIRECTORY` is not bound. A request with a body is never replayed, so it always reads fresh. On `409 registry_stale` the front door drops its entry and retries once on a fresh read.
- Before the cache is turned on in production, the rebind route should drop the stamp. The ID key is the one fact where a 10-second window matters to a caller whose old key leaked.

## 2026-12-24T02:10:00Z Update: rebind drops the stamp, and the cache is on

- After a rebind commits, the front door forgets its cached row and posts to the binding's UserDO, in the jurisdiction its tenant row names, to drop the verified stamp. A new ID key takes effect on the next request.
- Tenant lifecycle writes do not drop yet. `TenantOpsDO` may reach the user namespace only from its platform transfer, and a routing-boundary test enforces that. Lifecycle changes rely on the 10-second verify age, and writes always read fresh, so a suspended or export-only tenant's writes are refused at once.
- Production turns the cache on at 30 seconds (`REGISTRY_CACHE_TTL_MS` in `wrangler.deploy.toml`). With no `HOSTED_DIRECTORY` and no tenant Worker namespace bound there, a cached GET or HEAD reaches its UserDO without a central read.

## 2026-12-24T09:20:00Z Update: small writes use the cache (#30040)

- A request with a body may now route on a cached row when its declared `content-length` is at most 1 MiB (`REGISTRY_REPLAY_BODY_MAX`). Only then does the front door read the body into memory, so the retry on `409 registry_stale` can send it again. A body of unknown length, or a larger one, reads the registry fresh and streams, as before.
- The front door marks a request it routed on a cached row with `x-hosted-registry-cached`, stripped from clients. The UserDO trusts its verified stamp for such a write for at most 1 second (`REGISTRY_WRITE_VERIFY_MAX_AGE_MS`), not 10. Writes that the front door routed on a fresh read keep the 10-second rule, so nothing changes while the cache is off.
- The window for writes after a suspension, an export-only switch or a delete is therefore about a second, where it was none. The stamp check runs before any route, so a write refused as stale has had no effect, and its retry on the fresh row is refused by the lifecycle check.
- The central database is now read for writes about once a second for each busy tenant object, rather than once per write.

## 2026-12-24T12-40-00Z Update: what is left

With #30042, every data-plane request that production routes to the hosted worker's UserDO can use the cache: bodyless ones, and writes with a declared body of at most 1 MiB. The central registry is read on a cache miss, after a drop or a stale route, and about once a second for a busy object's writes. Slice 5, tenant Worker scripts, is tracked in #30203; production binds no tenant Worker namespace yet, so no live tenant takes that path.

## 2026-12-24T23-40-00Z Update: slice 5, tenant Worker scripts

- Each uploaded tenant script gets a cross-script `TENANT_OPS` binding to the hosted worker's `TenantOpsDO`. Its UserDO reads its stamp from `GET /v1/tenant/registry-stamp` there, which answers the stamp only when the row names the asking database, and 404s anything that came through the front door.
- `RegistryStampCheck.checkStamp` takes a stamp reader, so the hosted UserDO (from `TENANCY_DB`) and a tenant script (from `TenantOpsDO`) share the same verify-age and drop rules.
- The UserDO marks an answer it verified with `x-hosted-registry-verified`. The front door now forwards the stamp to tenant scripts as well, but caches a tenant script's row only once an answer carries that header. A script built before this, or one that could not reach `TenantOpsDO`, keeps the fresh read.
- Tenant lifecycle writes still rely on the verify age to reach tenant scripts, as they do for the hosted UserDO.
