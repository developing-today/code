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

## Local decisions at delivery

The private server checks the signed name, binding, namespace and
manifest against its own account catalog. It checks the boot plan,
all late plans, each authorized descriptor and byte hash, and the
bundle actually returned, including a partial response. A signed
suspension affecting the installation returns a withdrawal on the
next authenticated status or pack request. An annotation alone does
not block a transfer.

This gate runs on the server. Disconnected copies still follow their
existing last-known permissions. On reconnect a withdrawal can close
a running app and block opening the installed copy. Local historical
receipts and user saves are unchanged. After restoration, installation
requires current host permission and fresh verification.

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
keys outside guest control. The host must stage the shell, local player worker
and decoder before going offline. See the private restart path below.

Create one library in each trusted shell using
[`createOfflineLibrary`](../player/isolation/offline-library.mjs). In
addition to the installation inputs above, supply the authenticated
`owner`, a synchronous `account()` accessor, a lifetime `signal` and
`forListing({ id, sha256, version }, signal)` returning the approved
installation ID or null. The Store cross-checks that ID's app, build and
version. If the Store advertises a different version, the library checks
the account's last-used bookmark for that exact namespace and name. It
shows an attached copy of the same app first. **View Store version**
inspects the advertised version without moving the bookmark. Only
**Open offline** remembers another copy. Each copy still requires its
own signed release, admission, complete dependencies and permission.

When the advertised release is outside a private host's permit,
`forListing` returns null. An optional `bookmarkQuery(listing, signal)`
can identify the trusted name to check for an existing last-used copy.
The private host only does this for the same app, byte hash and unambiguous name.
This cannot authorize a download of the new release.

The catalog may provide a plain-text title. Abort the lifetime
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
  If catalog access disappears during a download, **Remove incomplete
  download** offers a separate confirmation without displaying app details.
  The device rechecks the account, download attempt, missing packs and
  absence of signed history before releasing that pin. A completed copy
  or an older pin without an expected pack count needs its catalog back.
- The private sync controller passes aggregate events to
  `library.syncState`. A review notice preserves local progress. Offline
  play here is a new session with no verified score.

The [Chromium test](../test/offline-library.test.mjs) uses the actual Store
and Super modules, a signed test publication of the owned Checklist build,
one required late pack and a private browser store. Run it with
`node --test test/offline-library.test.mjs` after building the Brotli
decoder and setting `CHROME_BIN` and `ID_OWNED_PLAYER` for Chromium and the
staged catalog with Checklist and Launchpad. It loads the host shell
before disconnecting, supplies the host worker locally and rejects any
offline pack fetch. This does not test cold navigation to an uncached
shell, discovery sets, remote outcome verification or a live deployment.

## Review a selected set before downloading

An authenticated host can add **Recommended**, **Popular** and **Complete
set** to **Offline apps** in Super. Supply two additional library inputs.

- `selection(kind, signal)` returns `{ kind, scope, count, ids }` for
  `recommended`, `popular` or `complete`. Use an approved snapshot of
  the full selected scope. The host supplies the ranking, membership,
  ordered exact installation IDs and independent count. The scope is a
  short user-facing description such as “Algebra course, fall term”.
  Include only releases eligible for the current account and device.
  Never derive the complete list from a visible page of search results.
- `setLimit` is the host's operational budget for releases per review.
  Empty, duplicate, truncated and over-budget selections are refused.
  Scope a large library more narrowly before trying again. Each release
  keeps its existing limit of one boot and up to 63 late plans.

`previewOfflineSet(kind, runtime)` verifies the plans and checks the
encrypted inventory without requesting pack bodies. Review the scope,
versions, decoded storage required, missing bytes and savings from
shared files. Two files count once only within the same cache tier and
scope. The preview checks the aggregate pin budget, current policy and
inventory size. A transfer's wire size depends on compression and the response.
Free space can change while a transfer is in progress.

After a deliberate user action, pass the original review and the same
active cache to `acquireOfflineSet(review, runtime, onProgress)`. The host
rechecks the selection and available storage first. A change to the scope,
membership, ordering, policy or an increase in missing bytes requires
another review. A review grants no authority. Pause with the caller's
abort signal and request a new preview to resume. Previously verified
packs stay pinned even if another file is interrupted or refused. A fully
pinned set is still subject to each app's individual signed release,
admission and availability checks before opening. Remove any copy through
the existing per-release control.

[Set tests](../test/offline-sets.test.mjs) use two different signed apps
and a shared account cache to check cross-app reuse, isolation across
cache tiers, refusal under cumulative pressure and resumption. The
Chromium case uses two signed versions of Checklist. The private test host
chooses a different version for each ranked set and both for the complete
scope. No public ranking, catalog API or deployment changes are required.

## Restart from a private offline shell

A trusted host can keep signed catalog history for an already verified
installation. Set `keepHistory: true` in the connected installation or
library runtime. A successful current `open()` seals the exact name
binding, manifest, admission and required plan descriptors in a separate
encrypted catalog for that account. This also happens when Store checks
readiness or a set finishes pinning. An offline result using last-known
permission cannot refresh that history. The catalog has its own 1 MiB
metadata budget. Device pressure or a missing record can require a
connected refresh. Removal drops the matching record alongside the
installation. The owner key, signing keys and saves are never in the
catalog.

[`buildOfflineShell`](../offline-shell-build.mjs) accepts a reviewed
browser adapter path, a decoder byte array and its independently trusted
SHA-256 pin. The build returns a map of relative names to bytes and
headers for a separate, secure `/private-offline/` directory. Supply the
files and their headers together on a trusted host. No deployment script
or existing public route serves them. The adapter module is bundled into
publicly cacheable code and must contain no account data or secrets.

The adapter exports `unlock({ signal, decodeBrotli, createWorker })`. It
authenticates a local account in response to a user action, supplies an
account lifetime signal and builds the private runtime described above.
Use the supplied decoder and worker factory, a current policy, the
owner's nonextractable key and the same upstream scope as the connected
Store. Supply release and bundle trust roots independently, along with
current publication, authorization, required freshness and name checks.
Abort on account changes and respect the shell's signal on lock.
`useOfflineHistory(runtime)` supplies the local catalog, signed lookup,
manifest, admission and boot descriptors. The host must still provide
the clearance and trust portions of `pack`. The shell cannot acquire
missing app bytes, grant fresh permission or enroll a new account offline.

The service worker installs only the exact static home page, bundled
client, isolated worker and decoder. Each body is size and digest checked,
including fallback reads. The install omits credentials and discards
network headers. A changed, private, redirected or invalid response
cannot become a fallback copy. An HTTP refusal takes precedence over
cached bytes. A transport failure permits a verified local response.
Account pages, query strings and runtime API responses stay outside
the allowlist.

The [browser test](../test/offline-home.test.mjs) prepares an owned
Checklist publication in an online profile, closes the Chromium process,
stops the loopback origin and reopens the same profile in a new process.
The test device bridge provides the independent unlock and trust material.
It supplies no app payloads or signed history after restart. The test
covers a different account, a fresh-only denial, last-known permission,
an isolated command and lock. A production account provider and live routing remain outside this test.

## Recheck permissions on contact

The private library checks installed releases at connected browser startup,
on an online event and on return from the browser's back-forward cache.
The trusted host can also call `library.revalidate()` after learning about
an authority change. Alternatively, supply
`watchAccess(revalidate, signal)` to subscribe on account unlock and
return a function that removes the subscription. The event only prompts
a fresh check. Only the trusted status adapter can report an authoritative
absence or withdrawal.

The [monitor](../src/offline-revalidation.mjs) checks visible releases
first, then the remaining installation IDs for this owner. Concurrent
requests share a scan. A notification during a scan schedules another
pass. Each required plan bypasses the normal freshness interval for a
status check without fetching or exposing its payload. A missing peer
copy does not conceal an authoritative withdrawal of another dependency.
An unauthorized player disconnects and clears its command view.
A recorded withdrawal continues to block use when the authority later
becomes unreachable. A temporary outage can use last-known permission
only when current policy allows it. Other copies and independent saves
stay intact.

An isolated device cannot learn a new ruling until it makes contact.
Rechecking does not erase an isolated copy or authorize a public result.
The [native tests](../test/offline-revalidation.test.mjs) cover warm
permissions, late withdrawal, interrupted account lifetimes, overlapping
notifications and ordering. The Chromium restart test uses a real online
event and a controlled authority response while the original content
server remains stopped.

## Signed-in private installation

A separately provisioned secure origin can use
[`privateOfflineService`](../src/offline-private-service.mjs) with
`buildOfflineShell({ privateHost, decoder, decoderPin })`. The built-in
profile supports exact reviewed or first-party public releases and one
active account per origin. Each release needs a closed list of boot and
late packs, no added capabilities and no library pins. Keep untrusted
scripts off this isolated origin. Account separation assumes the browser
protects its profile and trusted origin.

The service takes the existing storage, PublisherAccounts instance, home
key, admission authority and a distinct Ed25519 permit signing key. Give
it an `entry` made by `offlinePlan` plus a title for a single release.
To enable Super's set controls, supply `collection` instead.

```js
const collection = {
  scope: "Classroom tools",
  entries: [editor, reader],
  recommended: [reader.id],
  popular: [editor.id, reader.id],
};
```

Each entry includes its own title and exact plan. Complete follows the
order of `entries`. Both rankings contain unique plan IDs from that list.
The service signs the scope, titles, ordered selections and individual
permits together. A selection missing a required approval is unavailable.
Other eligible selections can still be reviewed. A shared inventory needs
matching cache preferences across members. If they differ, the service
rechecks the session and each approval before returning an empty private
409 catalog response with `x-id-offline-conflict: cache-policy`. Store and
Super explain the conflict without listing members or their settings.
Configure separate scopes for incompatible policies, then reload.
A catalog larger than the existing 2 MiB reply budget still fails setup.

Status checks and transfers include the exact installation ID and its own
approval, even for versions sharing the same pack. The device seals the
signed collection under the account key. Each expiry or withdrawal stops
only that release. A new unlock checks the signed snapshot and honors each
recorded withdrawal before using last-known permission.

Supply these trusted host callbacks.

- `policy.eligible(reader, namespace, name)` checks current access.
  `policy.access(reader, planId)` returns a stable decision with a fixed
  absolute `expires` in milliseconds and an explicit cache `policy`
  preference object, or refuses the request. A changing decision ends the
  old permission. This profile accepts preferences without extra ceilings.
  Permission to pin and permission to use stale data both default off.
- `archive.read(reader, target, signal)` provides the signed name's
  manifest. The service also checks `archive.admission(reader, artifact,
signal)` and `archive.status(reader, app, sha, signal, record)` against
  the exact approved build and current catalog revision.
- `pack(reader, key, signal, transfer)` supplies a verified public plan
  and row authorization. Only a transfer needs the bundle and signing
  inputs to `serveBootPack`. Status requests check every dependency
  without sending any file bodies.

On that private host only, mount the service under `/private-install/`.
It accepts same-origin JSON POSTs with the existing signed-in cookie.
The service rechecks the effective ID, root, session and current approval
before replying. The signed decision binds the exact origin, local login
generation, account, session fingerprint, publication revision, plan,
admission and policy. Its lifetime cannot outlast the session, admission
or host decision. A fingerprint cannot authenticate a request.

Provide `privateHost` with the namespace `home`, three public Ed25519 byte
arrays (`permit`, `admission` and `issuer`), a `deviceBytes` limit and a
foreground `checkMs` interval. The issuer verifies publisher bundles
signed by the release actor. Serve the returned `files` and headers at
`/private-offline/`. Serve `client` separately as an online-only module
and include it on the private Store and Super pages marked with
`data-private-offline` on the body. An optional `data-offline-status`
region shows a link or a setup error. The client prepares the static
shell before offering installation. Users still choose **Keep offline**
to acquire a copy.

The existing account dialog confirms the cookie and changes the local
login generation. The private client stores the encrypted decision or set with
a nonextractable, per-account AES key in a separate IndexedDB vault.
A signed-out marker, changed generation, refused session or expired
decision stops access. A disconnected cold open must verify the saved
decision and the signed release again. Reconnecting or returning to the
foreground checks the host. A withdrawal ends active play and stays
blocked on the next disconnected unlock. The flow neither publishes
scores nor replaces private progress.

The [integration tests](../test/offline-private.test.mjs) exercise a real
passkey ceremony in a temporary Chromium profile, the Store and Super
entry modules, a signed Checklist build, process shutdown, cold play with
the origin stopped, SQL publication withdrawal and cross-tab sign-out.
The collection case checks two versions sharing both packs. It withdraws
one approval, locks the library and opens the other version disconnected.
No production endpoint, service worker registration or deployment policy
is changed by building this profile.

### Private progress for approved releases

For a release with a restorable snapshot, return `progress: true` in the
trusted `policy.access(reader, planId)` decision. Give the service
`commitProgress: privateProgressCommit(privateStorage)` with a dedicated
durable SQLite store supporting `sql.exec` and `transactionSync`. The signed
permit then enables this exact installation. Other releases retain their
session-only behavior. Keep this authority independent of public archives,
scores and replay eligibility.

Before changing the local save or queueing an edit, the player asks a
fresh instance of the signed build to restore, render and reproduce the
snapshot under its normal limits. If that fails, the previous state and
pending command stay on screen. A successful edit goes to encrypted
browser storage. Start checks the saved state again before resuming.
The existing backup preference defaults to enabled. Pausing stops uploads
and leaves local saves and queued work intact. A session never receives
another installation's save. Removing a pin leaves progress intact.

The [reconnect client](graph-reconnect.md) drains on authenticated startup,
new edits and foreground return. It checks the session and permission before
sending a private state payload. The server repeats those checks and stores
the revision against the expected previous head. A lost reply retries the
same revision. A competing head shows a review warning and preserves the
local edit. This adapter neither fetches another device's save nor resolves
conflicts automatically. No closed-browser wake is required.

The Chromium progress case in `test/offline-private.test.mjs` restarts
the browser offline, retries through a lost reply and SQLite restart,
checks a conflicting head, and pauses sync with the shared preference.
