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

## Offer offline controls in a private host

Use the existing Store detail and Super account menu in a trusted,
top-level shell. Mark that private shell's body with `data-private-offline`.
The public pages do not have this marker. It prevents accidental mounting
and grants no authority. Do not cache personalized HTML in a shared
service worker. Keep the signed catalog, admission records and decryption
keys outside guest control. The host still has to supply the shell, local
player worker and decoder before going offline.

Create one library in each trusted shell using
[`createOfflineLibrary`](../player/isolation/offline-library.mjs). In
addition to the installation inputs above, supply the authenticated
`owner`, a synchronous `account()` accessor, a lifetime `signal` and
`forListing({ id, sha256, version }, signal)` returning the approved
installation ID or null. The Store cross-checks that ID's app, build and
version. The catalog may provide a plain-text title. Abort the lifetime
immediately on sign-out, account change or loss of the private host.
Invalidate release access on a takedown and keep the owner's removal
path available.

- In Store, call `attachOfflineStore(library)` from the Store module.
  The listing shows the decoded required and missing bytes before a
  download. Choose **Keep offline**, **Pause download** or **Resume
  download**. **Inspect storage** rechecks pins, dependencies and current
  permission. An interrupted transfer can request that pack again.
- In Super, call `attachOfflineSuper(library)` from its main module.
  Choose **Offline apps** in the hotel menu. Only private installation
  attachments appear here. Choose a version, identified by its version
  label and build in the details. **Last used** marks the last exact
  copy opened for that name. **Open offline** repeats the signed checks,
  reports stale permission and offers the isolated command player.
  **Remove offline copy** requires confirmation and leaves saves intact.
- A private sync controller can pass aggregate events to
  `library.syncState`. The review notice changes no local position or
  score. Offline play here is a new session, with no verified outcome.
  The host still owns the protected journal and any later verification.

The [Chromium test](../test/offline-library.test.mjs) uses the actual Store
and Super modules, a signed test publication of the owned Checklist build,
one required late pack and a private browser store. Run it with
`node --test test/offline-library.test.mjs` after building the Brotli
decoder and setting `CHROME_BIN` and `ID_OWNED_PLAYER` for Chromium and the
staged catalog with Checklist and Launchpad. It loads the host shell
before disconnecting, supplies the host worker locally and rejects any
offline pack fetch. This does not test cold navigation to an uncached
shell, discovery sets, remote outcome verification or a live deployment.
