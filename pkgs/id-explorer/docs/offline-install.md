# Private offline installation of a named release

A trusted host can acquire one exact release and its minimum required
dependency set through [offline-install.mjs](../src/offline-install.mjs).
The [boot cache](cache-policy.md) owns account protection, pinning,
budgets, eviction, revalidation and authorization of individual bytes.

## Supply a complete plan

Use `offlinePlan({query, variant, boot, late})` in the trusted catalog.
The query must pin the exact signed binding, manifest and version.
The variant identifies the app, build and privilege or compiler choices.
Supply one boot plan ID and up to 63 distinct additional required plan
IDs. An explicit empty late list is valid only if the host has determined
that the initial set is sufficient. A startup trace alone cannot make
that determination. The host must authenticate the catalog and keep
these exact records, signed name history and admission material available
under the active account policy.

The resulting content ID binds these choices. It grants no authority.
`offlineInstallation(id, {cache, lookup, authorized, pack, host, signal})`
uses these inputs.

- `cache` is the account's boot cache. Its key and storage remain private.
- `lookup(id, signal)` returns the catalog record. `authorized(plan)`
  independently confirms the current release and complete dependency list
  synchronously. The host must invalidate the signal on withdrawal.
- `pack(id, signal)` supplies trusted per-plan metadata, clearance, trust
  anchor and optional request adapter. The catalog and metadata must be
  available locally to work without a network connection.
- `host` is the existing named-release authority. Normal name signatures,
  history, source, admission expiry, catalog publication and live status
  checks still apply. Loss of required fresh permission blocks use.

## Acquire and open

1. Use `inspect()` before acquisition. It reports the number of required
   plans, which late plans remain, unique decoded payload bytes, missing
   payload bytes, cumulative quota pressure and policy conflicts. It
   neither requests missing bodies nor exposes plaintext.
2. Each `advance()` pins at most one missing plan. Stop between steps to
   pause. Abort an in-flight operation with the caller's signal. Reopen
   the same ID to resume from verified persistent pins. An interrupted
   plan can require a repeat transfer. No byte-level resume is claimed.
3. A pinned set may still have a retracted name or expired admission.
   `open({remember:true})` reports ready only after the signed release
   reader has rechecked the exact binding, manifest, artifact, demos
   and admission through the existing host. Missing bodies cannot cause
   transport fallback. A stale permission is reported explicitly.
4. The encrypted `lastInstallation(cache, query)` bookmark holds only
   the installation ID. Reopen that exact ID for another play. To check
   a recorded run, use the ID kept with that recording and the original
   events. Plain `open()` leaves the last-used pointer unchanged.
5. Use `readLate(planId, objectId)` only in the trusted host. Each read
   requires the installed plan, current release, object membership,
   clearance and a verified payload. No guest permission is added.
6. `removeInstallation(cache, record)` also works after withdrawal. It
   drops only that attachment and the matching bookmark. Other releases,
   manual pins, user saves and replay journals remain independent.

The [integration tests](../test/offline-install.test.mjs) use a real
signed namespace, boot and late pack, isolated worker, account policy and
catalog. They cover interruption, lost bodies, newer floating labels,
exact playback, quota pressure, removal, retraction and account changes.
This API leaves Store and Super presentation, discovery sets, provider
availability, continuous sync and publication policy to their owners.
There is no deployment, shared personalized shell or new public endpoint.
