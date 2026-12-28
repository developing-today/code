# Policy for retaining verified boot packs

This is a private host option on `loadBootPack` and the signed release
`bootReader`. It adds no public route, install UI, service worker, or
execution permission. A host that omits `cache` keeps the existing boot
path. The bytes, descriptors, build, variant, receipts and plan ID retain
their existing checks.

## Defaults and overrides

`resolveCachePolicy` returns an immutable `id.cache-policy/v1` record. Each
layer supplies a stable label and a sparse settings object. The first
explicit value wins in user, host, app order **per setting**. Zero and
false are explicit values. The record includes every layer, the winning
source and reason per setting, and a BLAKE3 version over the canonical
record. The trusted host pins the expected version independently, verifies
it at use and supplies a new handle after a policy change. Transfer
strategy thresholds keep their own `id.transfer-policy/v1` version.

| Setting                       | Default | Meaning                                                                              |
| ----------------------------- | ------- | ------------------------------------------------------------------------------------ |
| startupPrefetch, latePrefetch | false   | Permit the corresponding host-initiated prefetch of a verified plan                  |
| pin                           | false   | Permit an explicit install with separate host confirmation of the request            |
| retainMs                      | 0       | No durable ordinary retention. An explicit pin survives ordinary expiry              |
| revalidateMs                  | 0       | Ask the authority on every open. Positive values bound reuse of a current answer     |
| allowStale                    | false   | Allow a previously checked, unexpired exact plan on unavailable authority            |
| appBytes, userBytes           | unset   | Optional nonnegative limits on unique decoded payload bytes in this host and account |

The trusted host must supply a finite device allocation. It may also
supply independently approved safety or classification ceilings. Each
ceiling can only reduce a number or disable a behavior. A safety ban on
pins blocks reuse of an existing pin pending explicit removal. Ordinary
preference changes leave an existing pin visible as a conflict. The
caller still enforces read clearance, validity of the name, signature,
current publication, source, capabilities and release admission.

## Host contract

Construct `createBootCache` with the existing graph object adapter
(`get`, `set`, `delete`), stable `owner` and `upstream` identifiers,
a live `account()` guard, an account-owned nonextractable AES-GCM 256-bit
key, `deviceBytes`, `policy`, `expectedVersion()` and `status(id, signal)`.
The trusted host obtains the account key separately and revokes the host
signal on sign-out. It must never pass the key, handle or object adapter
to an app. Native hosts serialize inventory changes via
`exclusive(name, operation)` across all their writers. Browsers use Web
Locks by default. No shared shell page receives account data.

The authority reports `current`, `absent`, `revoked`, `not-held` (peer
miss) or `unavailable`. Only the last permits a stale opening, marked
`stale`, with the same policy version, complete local bytes and positive
clearance. An authoritative denial marks the retained entry unusable
through a restart. A new positive answer is needed to replace it.
`requireFresh(id)` can require contact every time. No remote ruling or
erasure can reach an isolated device until it reconnects. The host owns
live revocation and the trusted clock.

Pass the handle as `cache` together with a fresh private `store: new Map()`
per opening. Optional `cacheIntent` values are `open` (default),
`startup-prefetch`, `late-prefetch`, `install` and `inspect`. Install also
requires a trusted `allowPin(id)` confirmation. Inspect returns policy,
revalidation, payload costs, missing member count and quota or pin
conflicts without transferring a body or returning plaintext. Use
`offline: true` to forbid missing-member transfers. The host must supply
an offline status provider when disconnected. Call
`removeBootCache(cache, { id, scope })` to remove an exact retained plan.
Public and scoped content have distinct cache keys even with equal bytes.

Every write verifies decoded payloads and publishes the inventory last.
A quota preflight precedes any bundle request. The commit repeats that
check and evicts expired and least recently used unpinned plans first.
Another plan sharing a verified object can retain it. The encrypted
inventory is capped at 1 MiB. Payload budgets exclude the index, sealing
and database overhead. The backend may still report storage pressure
while new and old objects coexist. A crash or backend deletion failure
can leave unreferenced ciphertext. That ciphertext cannot become a hit.
`cleanupPending` reports failed deletions on commit. Lost bodies appear
incomplete and can be fetched again. Corrupt ciphertext fails closed.
The host must clear damaged storage if the inventory or its key is lost.

The optional host `observe` callback receives `id.boot-cache-event/v1`
with the version, intent, outcome, revalidation, evictions, cleanup count
and the standard successful transfer counters. It receives no object IDs,
app or account identifiers, labels, URLs, plaintext or exception text.
The existing release observer still receives its startup and transfer
measurements. No public telemetry upload is enabled.

## Coverage and limits

Run `node --test test/graph-cache-policy.test.mjs test/graph-boot-cache.test.mjs`
in `pkgs/id-explorer` with `CHROME_BIN` pointing to Chromium for the browser
case. The shared fixture reopens SQLite and IndexedDB adapters, exercises
signed packs, prefetch, warm reuse, explicit pins, quota and write
failures, account switching, revalidation, denied stale reads and
removal. A reviewed release test checks real named-release media and demo
access after an account switch. The native fixture uses Node and SQLite.

A complete pinned **boot plan** covers only its verified members. It
cannot establish offline readiness for late references, mutable names,
source, account saves, run evidence or replay. The store and player must
still verify the independent minimum offline closure and relevant
authority. No change here opts a user into sync or publishes a run.

## Native SQLite host

On Node 24.13, open `nativeBootStorage(absolutePath)` from
`graph/native-boot-storage.mjs` in a host-owned private directory.
Pass its `objects` and `exclusive` to `createBootCache` with the existing
trusted account, key, policy, budget, authority and revocation hooks.
Keep that file separate from public ordered reads. A host without a key,
permission or current account cannot use this adapter to grant access.

SQLite stores the same sealed inventory and sealed payload rows as the
browser. A single inventory operation acquires a writer transaction before
reading its inputs. No network fetch belongs inside one of these operations.
Transactions across handles or processes wait up to five seconds by default.
Set `waitMs` from 0 to 30,000 to change the contention deadline. SQLite
serializes writes to the file, including changes to other accounts.
Aborted writes roll back together. A busy file does not authorize fallback
to a different account. Stop accepting new operations and wait for pending
ones to finish before calling `close()`. Reopen with the account's original
key. The database never supplies that key.

Run `test/native-boot-storage.test.mjs` and `test/graph-boot-cache.test.mjs`
in Fleet with Chromium enabled. The first exercises process contention,
interruption and rollback. The second checks actual account-scoped packs,
private and public cache isolation, and signed release reopen.
