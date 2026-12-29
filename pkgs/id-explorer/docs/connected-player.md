# Private connected player

A trusted host with an authenticated private port can include the isolated
command player when it calls `showConnectedRelease`. Supply the existing
local reader, trust roots, policy and budget. Only the host opts in.

```js
const close = await showConnectedRelease(region, port, query, {
  ...runtime,
  interactive: { observe: interactiveMeter.observe },
});
```

Use a separate interactive meter for the admitted principal, build, variant
and budget source. A general runtime observer already sees raw runs. Avoid
registering the same meter twice. The interactive observer receives one
receipt per returned action, including budget refusals. A launch measures
the time from the trusted Start or Restart action through the first
verified view with enabled input. The signed closure is already local at
that point. This is a warm launch measurement. The interval excludes the
initial listing transfer and does not estimate paint or network time.

The app supplies a text view and a save snapshot. Each input or touch
reopens an isolated worker, restores the latest snapshot, applies the
command and checks the new view. Restart discards the snapshot. Closing
the session or withdrawing the listing clears the controls, source text
and local snapshot. There is no persistent or cross-account save here.
The player adds no effect grants, public endpoints or upload eligibility.

## Fleet proof

Use the built Checklist player and its matching catalog. From the Explorer
directory run `ID_OWNED_PLAYER=/tmp/owned-32438 node test/connected-listing-browser.mjs`.
This starts a private SQLite authority with ephemeral credentials. The
trusted Chromium page receives only the public verifier, release query
and scoped port replies. The test exercises real sandbox workers, keyboard
and touch commands, text-only output, restart, signed demo verification,
authorized source access and immediate withdrawal. The test bridge's byte
count includes its own encoding. It is unsuitable for release download
estimates.

## Checklist in a private Store

The private stage uses the actual Store, its signed-in catalog projection
and Launchpad selection UI. Host it on a dedicated trusted origin with
`data-private-checklist` on the initial top-level Store body. Keep its
private modules outside the public asset build. Load
[the private entry](../store/private-checklist.mjs) with the same Store
module instance, and bundle the existing sandbox worker alongside it.
The private page skips Store service worker registration.

```js
const detach = installChecklist({
  signal: accountSession.signal,
  reader: accountSession.id,
  publisher,
  app,
  approval,
  home,
  authority,
  budget,
  query: { namespace, name: "apps/checklist", version, pin: { binding, target } },
  wallet: { owner: accountSession.id, keys, append },
  connect,
  mountMetrics,
});
```

The host provisions every value independently of the listing. `app` is
the exact Store release UUID. The signed name, manifest target, publisher,
approval digest, version and owned module digest must all match. This
stage accepts only the pinned first-party Checklist binary. It excludes
publisher links, unapproved copies, libraries, late requests and external
effects. A normal Checklist build requests no clock input. A signed
profile that asks for clock input gets a host permission prompt before
the worker starts. Supply the authenticated wallet's signing pair and
an `append` which returns true only after accepting a signed decision.
The authenticated Store installation keeps fresh standing choices in
memory across player closes and changes of selection. Returning to the
same approved listing lets the reader review successful launches and
revoke a standing grant without reconnecting or starting the app.
Each open still establishes a new port and checks the signed release.
One-run access never carries over. Replacing the installation or receiving
a live expiry or withdrawal notice discards these choices.
This private view has no durable wallet journal. See
[host launch decisions](launch-privileges.md).

A trusted click calls `connect(signal)` for a fresh private MessagePort.
The peer runs [serveRelease](../src/release-service.mjs) with the original
authenticated request, scoped archive and current policy. Keep signing
credentials and session values on their respective hosts. Abort the stage
on principal change. A different selection, loss of the live connection
or a withdrawal clears the player, source and session snapshot. Restoring
publication requires a fresh open. There is no disconnected execution grant.

The trusted service also checks the signed name, namespace, binding,
manifest, build, demos and other delivered files against its local
account catalog. It verifies descriptor and byte-hash decisions before
delivery and on subsequent status checks. The channel carries no
filing or operator data. A local suspension ends the affected session
even if admission and publication are otherwise current. A fresh session
may still run an independently authorized build without optional source.

The optional synchronous `mountMetrics({ region, signal, record, budget })`
runs after verification. It receives a dedicated host container and the
signed admission record text. Return `{ observe(receipt, metrics), close() }`.
The host owns authorization and retention. Use warm timing for interactions
with this already verified release. The signal aborts and the view closes
when the listing ends. The app can run without this observer.

In Fleet, stage both `apps/checklist-web.wasm` and `apps/launchpad-web.wasm`
plus the matching Checklist catalog in the owned player directory. Run
`ID_OWNED_PLAYER=/tmp/owned-32438 node test/store-checklist-browser.mjs`.
The private Chromium exercise uses an in-memory account, ephemeral keys
and a signed test profile requesting optional clock access. It verifies
both wallet choices, the real Store and worker, replay, live withdrawal
and host cleanup without contacting a deployed service.

### Private Checklist dashboard

The authenticated host can pass `mountMetrics: checklistMetrics({ signal,
allowed, publish })` from `store/checklist-metrics.mjs` to `installChecklist`.
The host owns a separate abort signal for permission to measure. Abort it
on withdrawal, sign-out or a change of account. The synchronous `allowed`
callback checks eligibility for the admitted app, build, variant and
budget source before display and collection. A page with no measurement
permission can run with the observer omitted.

Pass a trusted `settingsHash` when settings affect the variant. Use the
same SHA-256 in `demoMeterScope(record, settingsHash)` on the private
collector. A different setting receives a different variant partition.
Omitting the hash preserves the default variant.

To show sizes alongside the timings, pass the result of
`measureReleaseSizes({ appId, buildSha256, bytes, sourceLengths })`
from `player/release-sizes.mjs` as `sizes`. Compute it in the same host
module instance for the exact admitted app and build. Include only source
lengths the reader may see, or omit those lengths entirely. The dashboard
checks the measured object against both identifiers and keeps compiled
and gzip bytes separate from observed transfer costs. The host never
sends the module or source contents to the measurement collector.

This view measures warm interactions with the already verified module.
It reports worker outcomes and first interactivity for this session. The
startup download belongs to the boot report. The local window defaults
to 15 minutes. An optional trusted `publish(tags, row, signal)` callback
receives only the checked measurements, outcome and scope. Honor its
abort signal during delivery. Use a separately authenticated private
collector and apply its own access checks. Collector failure cannot
unlock a grant or interrupt the app. No public upload is configured.

### Visible frame timing

The private Checklist host calls `listingMeter.trackFrames()` only around
an admitted command or touch. The meter records intervals in milliseconds
between consecutive animation callbacks in the visible page. The resulting
FPS measures browser scheduling during the action. It cannot establish
guest rendering throughput. Start and restart prompts, hidden periods
and idle time between commands contribute no interval. An action shorter
than two animation callbacks can leave the count at zero.

To retain intervals outside the local dashboard provide a separate
`publishFrames(tags, batch, signal)` callback to `checklistMetrics`.
Each batch contains one to 256 numbers without wall times, command text,
viewer identity or release contents. Keep uploads in the private host,
respect the signal and derive the destination from its authenticated
assignment. Inside the existing SQLite actor call
`collectListingFrames(ctx, options, observedTags, batch)`. It requires
both listing and write grants and the exact assigned release and cache
tags. It validates the entire batch before writing. A failed observation
never changes the execution result.

The Fleet Store check spans several Chromium frames during one private
command, verifies the same intervals in a fresh actor read and withdraws
measurement permission while Checklist continues running. The test
intentionally holds a worker response across frames. Treat these results
as wiring and counting checks, never a performance benchmark.

### Private Store for additional approved releases

On a separately provisioned top-level Store, use only
`data-private-approved` on the initial body. Bundle
`store/private-release.mjs` with the same Store instance. Call
`installPrivateRelease` with the account signal, reader, publisher, Store
UUID, home, authority, budget, wallet, connection and optional metrics
defined above. The trusted release host must additionally supply

- The Store `name` and exact signed `query` for `apps/<name>`, version,
  binding and target.
- The admitted `route` of `reviewed` or `service-roc`, the exact module
  `buildSha256` and the graph `admissionId` computed with `digest` on
  the UTF-8 bytes of the independently verified admission record.
- A `Set` of host permission ceilings in `grants` and a `Map` of exact
  library digests in `pins`. These are snapshotted on installation.
  The signed policy and interactive wallet still govern each launch.

Provision the selection independently of the catalog. Discard it on
account change or admission renewal. Detach before installing another
selection. The original Checklist-only stage stays separate. Neither
private entry ships in the public Store. A catalog field or URL cannot
enable either stage.

Run the same Fleet browser exercise with the `reviewed` and `service-roc`
arguments separately. These tests use the owned Checklist module and
temporary signing authorities. The service fixture tests the signed
archive protocol. The supervisor suite exercises the isolated compiler.
