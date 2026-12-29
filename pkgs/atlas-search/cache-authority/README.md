# Atlas search authorization before rollout

[#20637](https://github.com/developing-today/code/issues/20637) needs a current tenant and policy epoch each time the Worker calls `executeSearch`. This adapter runs against the ID central registry and the existing bounded QueryCache path. It does not change a deployed route, create a binding, or apply a migration.

## Source of truth

Use one private Atlas service installation for one hosted tenant. Provision its immutable binding ID as the deployment's `tenant`. Cache partitioning alone cannot isolate different source databases. A service that fans out to multiple users needs source routing and its own authorization before using this adapter.

The [ID tenancy schema](../../id/hosted-worker/tenancy/migrations/0001_tenancy_baseline.sql) already describes account state, active bindings and tenant lifecycle. Neither its schema version nor a peer's policy version gives the epoch of an Atlas search grant. The [test](test/authority.test.ts) adds **fixture-only** relations in a temporary D1 database.

| Required projection                                                                                 | Publisher responsibility                                                                                                                                                 |
| --------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `atlas_search_epoch(tenant_id, policy_epoch)`                                                       | Exactly one current monotonic nonnegative safe integer per tenant. Never reuse a generation, including after restore.                                                    |
| `atlas_search_grant(tenant_id, caller_kind, caller_id, ceiling, corpora, policy_epoch, revoked_at)` | Exactly one live grant per allowed tuple in the current generation. Serialize the sorted distinct corpus IDs as compact JSON. An empty list represents the whole corpus. |

The #9083 policy owner must publish the epoch and the complete set of current grants atomically with each policy change, including account suspension, reactivation, rebind, scope change and role revocation. An old grant never becomes current simply because the epoch advanced. A missing publication denies the search. The fixture demonstrates the required shape. An authoritative publisher and deployed D1 binding are outstanding.

## Integration

1. After the existing gate check, use `{ kind: "gate" }` and `GATE_SCOPE` for REST. For MCP, use the same caller only for the shared-token fallback. When agent tokens are configured, pass `{ kind: "agent", id: agentId }` from authentication, even for an agent named `hosted-per-user`. Resolve its ceiling and corpus list from trusted policy. Never derive these inputs from a request header, session or tool argument.
2. Call `authorizedSearch` for every normalized, clamped search, including each MCP batch item. It starts a primary D1 session and checks one current grant against all three live registry rows. Missing, malformed, ambiguous or unavailable evidence yields a refusal before any search-service call or cached response. Only the two boolean cache flags pass through. A warm hit still checks authority and skips source fan-out.
3. Use `gateQueryKey` for REST inspect and purge. Refuse a null key. A policy change moves all three routes to a new key.
4. Gate rollout on the real policy publisher, an audit of the service's tenant binding and live route tests. Replace both existing callers together and remove the legacy indefinite read/write branch in the Worker. Cover expiry of embedding-only and failed fills. Direct Worker callers today still use the old path.

## Remote verification

Dispatch the following in a disposable Fleet checkout at the repository root. The copies allow the existing pinned Worker pool to run the independent test without adding a production release trigger.

```sh
set -e
cd pkgs/atlas-search/worker
cp ../cache-authority/test/authority.test.ts test/
cp ../../id/hosted-worker/tenancy/migrations/0001_tenancy_baseline.sql test/
npm ci --no-audit --no-fund
npm run typecheck
npm test -- test/authority.test.ts test/cache_policy.test.ts test/control_record.test.ts
```

The Worker pool uses local D1 and Durable Object emulation on Fleet. Search and embedding replies are synthetic. The warm-hit oracle counts source reads, advances the policy epoch, checks immediate refusal and grants the next epoch under a distinct cache key.

## Scheduled verification & fleet registry

- **Worker test workflow:** [`.github/workflows/atlas-search-worker-tests.yml`](../../../.github/workflows/atlas-search-worker-tests.yml) runs on a daily `17 7 * * *` (`07:17 UTC`) schedule and `workflow_dispatch` (`worker-tests` job, `15 min` timeout, running `npm ci && npm test` in `pkgs/atlas-search/worker`).
- **Fleet schedule registry:** See [`doc/fleet-schedule-registry.md`](../../../doc/fleet-schedule-registry.md) (Surface 4 for `atlas-search-worker-tests.yml` and Surface 7 for the `atlas-search` Cloudflare Worker retention cycle `17 */6 * * *`, every 6 hours at `:17 UTC`).
