# Host launch decisions

This internal #32438 / #32570 path has no public activation. It covers the
importless Wasm profile's exact public graph reads and clock ticks.

Create one `createLaunchPolicy` per authenticated wallet and trusted origin.
The trusted host supplies its user identity, Ed25519 signing keys, a prompt
such as `launchDialog(surface)`, and a durable `append(receipt)` that returns
true on success. Give `policy.open(input, host)` the same signed input and
host controls as the isolated runner. The host grant set is the upper bound on
requests. The worker receives only the user's selection within that bound.

The policy verifies admission, publication, pins and bytes before showing a
prompt. The browser prompt requires a trusted top-level document. It dims and
disables the app surface, quotes bounded app text separately and closes on
withdrawal. Guest code starts only after the decision. An escape or denial
leaves app-self access only. A required but ungranted effect refuses the run
with `reason: "capability"` and the host can distinguish `grant: "no-grant"`.

A decision binds the signer to the exact admission digest, app and publisher,
declaration, host ceiling within it, selection, duration and preceding
decision. The signature covers the literal UTF-8 domain
`id.host.privilege/v1\n` followed by the exact record bytes. A change of
permissions, eligible subset or pinned libraries prompts again. A new build
with unchanged declarations can carry the prior narrowed selection. The
default validity and recent-use window share one setting of 30 days. Only a
successful run refreshes recency. At the next prompt the browser leaves
previous one-run choices visible and unchecked. An open-ended grant still needs
review after inactivity. `policy.list()` returns copies of live standing
selections and use counts. `policy.revoke(publisher, app)` withdraws
the selection and interrupts an active run or prompt before logging.

Without a trusted wallet journal, grants last only for this wallet session.
Signed receipts provide audit evidence and cannot authorize a guest on
their own. A private app broker and authenticated wallet journal can
also issue and account for the signed capabilities described below.

Pass the authenticated wallet's optional [ride-along policy](ride-conditions.md)
as `rideAlong` when creating the launch policy. The signed asked-for set stays
in one launch diff. An additional request in the first wants list goes
through the same gate as a later request. Each gets its own decision by
default. A signed no-additional declaration blocks escalation beyond the
starting set before the host looks up any user conditions.

## Scoped declarations

The trusted build service may include `priv` in the authorized recipe. A
declaration describes what an app wants. The host independently chooses
eligible operations and the wallet signs the user's narrowed selection.

```js
const priv = {
  askedFor: [{ op: "time.tick", maxUses: 2 }],
  canAskFor: [{ op: "graph.get", ref, namespace: "studio-*", path: "media/**", maxUses: 1, expires }],
  noAdditional: false,
};
```

The two lists are disjoint by exact graph reference or tick operation.
An optional positive `maxUses` caps attempted deliveries in one isolated
launch, including replay. At open, the user can lower the maximum for
each selected operation. The signed decision and its restored standing
grant preserve that narrower count. A new isolated run has a new counter.
For a later ask, the count bounds each ordinary grant. The optional
`expires` value is an absolute Unix time in milliseconds. A larger or
longer request, like an undeclared operation, follows the warned exception
path under #32571. No-additional blocks those requests before any user
policy runs. A warning cannot substitute for current host permission,
an unexpired scope or a verified inventory binding.

A graph declaration may further restrict an exact public reference by
including both `namespace` and `path`. Both follow the bounded segment
patterns in [ride-along conditions](ride-conditions.md). They never
authorize other objects. Supply a synchronous trusted
`publicGraph.scopeFor({ publisher, app, buildSha256, op, ref })` alongside
the existing public visibility resolver. Return `{ namespace, path }` for
the current verified inventory entry only. Missing, malformed, stale or
out-of-scope evidence denies access. Revoke the live session on inventory
withdrawal. Do not populate the adapter from guest requests.

The signed selection records the declarations. Changing a bound on the
same object shows both the removed and proposed access at open and
requires a new selection. The worker sees exact authorized keys and
numeric limits. Scope labels and the local lookup stay with the host.
This profile has no general file, network or private object permission.

## Private standing grants

Call [`showLaunchGrants(region, policy, session.signal)`](../player/isolation/grant-view.mjs)
in a dedicated region of the trusted top-level document. Supply the current
wallet's launch policy. Keep both objects in the host. On sign-out, abort
the session signal and discard the policy. The returned view also exposes
`refresh()` and `close()`. Replacing a view disconnects the previous wallet
and clears its controls.

The view uses `policy.list()` and listens for invalidations via
`policy.subscribe(refresh)`. It refreshes on expiry and visibility changes.
It shows the publisher, app, live selected scopes, additional-request rule,
expiration, successful launches and last successful launch. When a scope
expires before the grant, the view removes that scope at its own deadline.
It shows when the last remaining access ends and hides the row once no
scopes remain. The signed selection stays intact for audit and revocation.
The counters cover successful launches under the current decision,
including verified prior uses if the wallet restored the decision.
Broker-backed selections also show the recorded operation counts
below. Denials and one-off decisions stay out of the list.

A trusted click calls `policy.revoke(publisher, app, decisionId)`. A stale
row cannot revoke a replacement grant. Authority is withdrawn and any
running guest is interrupted before the signed revocation is stored. A
storage failure leaves the grant withdrawn and displays a local warning.

## Signed capabilities for admitted apps

When the private admission broker connects an app through
`admitAppRelease`, it supplies the checked app genesis, publisher
namespace, world, path and active signing binding. The wallet prompt
shows that recipient. The user signs one root Meadowcap with no
delegation depth. It binds the selected clock and public graph
operations, exact objects, namespace and path patterns, narrowed
per-run maxima, expiry and lifetime. Use still requires the current
host ceiling, publication and binding. A key rotation ends the old
connection. The same app identity can restore the bounded selection
through a fresh admission. A different world or recipient cannot.

The private authenticated standing journal retains signed decisions
as immutable graph records with the `id.wallet.launch-selection/v1`
label. The descriptor ID of this signed decision identifies the
capability. Revocation names it directly. Denial grants no scope.
Run-only and session choices are recorded and expire with their session.
Only the explicit wallet choice below can restore a grant without a fixed
expiry.

For an accepted launch the trusted worker reports counts for the
original grant's operations. The host checks the signed limits and
effect budget. The bound app signs a commitment to the run's build,
admission, replay flag, per-scope attempts, cumulative totals and prior
record. The delegated actor names the capability and chain commitment.
The private `id.wallet.launch-usage/v1` record and the signed wallet
head commit together before the host caches the artifact or delivers
the result. On restore, the wallet checks both signatures, the graph
references, the current release and the historical binding. The saved
inventory can verify the wallet-signed head before connecting the app.

The view shows per-scope attempts across successful launches and both
record IDs. Failed launches never advance these counters. A failed
read whose refusal reaches a successful run counts as an attempt.
A replay counts as a launch and is marked in its record. Payment grants
and settlements stay in the ledger. These counters confer no spending,
publication or private-read authority. The journal and graph bytes
remain inside the authenticated wallet service.

## Restoring signed launch grants

An authenticated host can opt in to the [standing grant journal](../player/isolation/standing-journal.mjs)
with `conditionWallet({ ...options, standing: { storage, provider, active } })`.
Give it the private wallet service's SQLite Durable Object storage and
stable provider ID. The trusted synchronous `active(user, provider, id)`
must return true for the current account session when `id` is null and
for a still-authorized launch decision when given its SHA-256. The host
must withdraw the session signal when logging out. Only the trusted
wallet service owns this storage. A guest or browser import cannot set
the current head.

On each open the host verifies the admission and bytes before reading
the user's exact publisher and app row. It checks the wallet signature
on the head and on the original selection. The signed head pins the
provider, raw Ed25519 admission public key, graph policy and escalation
app key. The admission key must have an exportable public component.
The same narrowed selection can carry across verified builds when
permissions, pinned libraries and host ceiling are unchanged.
Publications and wallet authority must still be active. The host checks
permanent refusals again at launch. A damaged row or unrecognized
wallet verification key prevents restoration and requires trusted
recovery. No change to the provider can reuse the prior grant.

The journal stores at most one head per user, publisher and app. A
successful launch commits its start time and increments the signed use
count when the worker result is accepted. A failed run never refreshes
recency. The original expiry remains fixed. Run-only choices, denials
and legacy `until-revoked` selections supply no restorable approval.

For a broker-backed app requesting only public graph reads or clock
ticks at launch, the private dialog offers **Until I revoke on this
wallet**. The trusted prompt must return `duration: "wallet-until-revoked"`
to record this choice. The signed selection includes `walletLifetime: true`.
The wallet still rechecks the current app, scope limits, user and provider
on every open and asks again after inactivity or a permission change.
No existing selection inherits this lifetime. The default remains 30 days.
Payment selections cannot use this option. The grants view lets the user
review and revoke a saved grant before reopening the app.

Withdrawal invalidates the previous head synchronously before awaiting
the signed record. An interruption can leave an empty head which
confers no authority. The revision check rejects stale writers and
other sessions sharing the SQLite handle receive immediate
invalidation. Across processes the trusted host still supplies live
withdrawal signals. The journal depends on the service protecting its
SQLite state from rollback. It provides no cross-device transport.

## Connected runs

Give the trusted connected release the authenticated wallet's
`launchPolicy` when establishing the connection. Supply `grants` as a
host ceiling. Each run, including a warm cache hit, enters the policy
before guest startup. The wallet and connection must belong to the same
principal. Disconnect and discard both handles when changing principals.
Release withdrawal aborts an open prompt. Disconnecting cannot undo a
decision already signed, but the worker still needs live authorization.

Without a wallet policy the adapter provides app-self access only. A
caller-supplied ceiling, graph handle or permission channel cannot grant
privileges in that mode. Checking a pinned demo never opens a wallet
prompt or a live permission channel.

## Editing additional request rules

The private wallet host mounts the editor beside the standing grants.
Create one wallet for the authenticated account and bind it to the
session's abort signal.

```js
const wallet = await conditionWallet({ user, keys, signal, prompt, append, attributes });
const panel = wallet.show(region);
```

Use the same wallet for connected releases. Saving or removing a rule
invalidates that revision of the wallet and its connections. The editor
remains available under the account session, while the standing grant
controls retire. Open a new wallet before running another app. On
logout abort the account signal to clear both views.

Choose an operation and a decision. A shared prompt still requires a
choice for each request. Leave an optional field blank to apply the rule
across values, or enter exact IDs for the publisher, app or namespace.
Path patterns can include or exclude a folder. The additional filters
cover usage, purpose, UTC expiry, currency amounts and rates. Enter
currency limits in integer minor units and provide the currency ID.
Review the complete rule before saving. The editor preserves existing
compound rules when adding or removing another rule.

The [condition language](ride-conditions.md) defines matching,
precedence and the treatment of missing metadata. A concurrent edit
requires a reload. A failed write never displays a successful save.
The Chromium proof in `test/condition-view-browser.mjs` exercises trusted
touch, signed browser storage across reload, competing tabs and wallet
replacement.

## Publisher package withdrawal

The private host binds a connection to the catalog's current publication
revision. Hiding a publisher release, replacing its bytes, or changing
the effective suspension of its SHA-256 advances that revision in the
same SQLite transaction. A committed withdrawal interrupts a running
worker or wallet prompt, drops its ephemeral artifact and clears the
verified listing. A restore requires a fresh connection even if both
changes committed before the queued watcher ran. A transaction rollback
preserves the prior revision.

For a recorded local object suspension or restoration, construct a
catalog writer with the trusted synchronous `localPackageDecision(id)`
lookup and call `catalog.applyPackageDecision(id)` inside the operator's
`transactionSync`. Only this private writer can project decisions. The
lookup authenticates the local journal and maps the exact object to its
verified package SHA-256. It returns the effective disposition across
all cases affecting those bytes, with `id` and `previous` immutable graph
references (initially `previous` is null), `local: true`, `scope: "object"`,
`operator` account ID, `rationale` class, `sha256` and `action` of
`suspend` or `restore`. Out-of-order transitions fail. Repeating the
current decision has no effect. The projection keeps the head for each
hash. The journal retains the history and evidence.

The catalog checks that projection independently of manual hides for
all publisher listings with matching bytes. Download and publication
checks include R2 handoff, alias changes and publisher rollbacks. A
different build can replace a suspended package. Restoring an object
cannot override an administrator's listing hide.

Filing a report, annotation or receiving a foreign notice does not
suspend distribution. Intake and adjudication belong to #32529–#32532.
This hook adds no public command. The host still supplies a live
release signal across process boundaries and aborts on loss of contact.
Already delivered bytes, local saves and disconnected copies remain
outside the server's control.

## Admitted connected reader

In the private publisher service, set `harness(reader, identity, signal)`
on `admitPublisherApp`. This host-only factory returns the authenticated
reader's `conditionWallet` as `wallet` plus a trusted `runtime` with the
private worker factory, budgets and operation ceiling. Use a wallet with
a standing journal. The factory receives the authenticated reader ID,
the verified publisher, app and build, and the reader service lifetime.

Call `await app.openPlayer(readerRequest, signal)` on the trusted host.
The adapter connects a dedicated release channel, binds the wallet to the
reader and supplies the live app delegate for signed use records. It
pins the host's namespace and approval authorities independently of the
runtime options. The same wallet handles signed preferences, denials
and withdrawals. Replacing its settings ends the player. A different
account, a copied wallet object or a session without a protected journal
cannot open this path. The returned named player carries no signer,
wallet or raw message port.

Call `player.disconnect()` on teardown. A key rotation or withdrawal
ends old handles. Reopening after rotation checks historical use proofs
against the old binding before restoring a still-valid app grant.
The ordinary read-only port remains available for plays without this
trusted host integration.

## Binding charges to a purpose

A signed `currency.charge` declaration may include an exact `purpose`
identifier such as `tool:pickaxe`. The launch and mid-run prompts show it
with the approved amounts. The app must supply the same case-sensitive
identifier on the charge. Missing or different purposes fail the wallet
grant's required condition, including after the wallet reopens. The
ordinary caps and approval threshold still apply. Balance reads do not
take a purpose. A conflicting purpose from the host blocks prompt grouping
and the request. App explanation text has no effect on the condition.

The check binds the declared identifier to the recorded operation.
Fulfilment of a purchase remains a separate marketplace responsibility.

## Limiting how often a charge can settle

A signed charge scope may pair `rateLimit` with `rateWindowMs`. Both are
positive safe integers. Each settled charge operation uses one slot in
the current fixed window, including each leg of a multi-charge intent.
For example, a limit of 2 and a window of 60000 ms allow two charges in
each UTC minute. The windows start at the Unix epoch. Charges can occur
on both sides of a boundary.

The ledger uses its own clock and stores one counter per signed grant
condition, replacing the previous window only when a later window settles.
The issuer and each ancestor keep independent counters. Failed proposals
and retries consume no additional slots. Reconnecting a wallet preserves
the same grant and its counters. The per-charge and cumulative amount
limits, purpose and confirmation rules remain in force across windows.
This condition governs charges separately from the wallet's limits on
the frequency of permission prompts.

## Using a launch choice in a private Worker

The private admitted player can service `currency.charge` and
`currency.balance.read` in an effects round when the authenticated
wallet selected that operation at launch. The host must opt into the
private permission channel with its pinned library, account resolver,
signer and durable receipt store. The Worker gets only the operation
result. Each request consumes the ordinary effect budget. A launch
decision never gives a Worker a signer, spending token or general graph
permission.

For an operation already selected at launch, the host checks the same
admission, live wallet and current scope surrounding the effect. It
makes a private handle for that individual call and drops it on return
or failure. A one-run choice cannot be used through the separate
standing-grant API. Later requests for other operations still require
their own permission decision. Replay cannot trigger a currency effect.

The reader ID can differ from the public key of the account selected
by the host for that reader. Both launch and mid-run decisions must
verify with the selected account's key. The published app identity,
world, path and exact admission remain bound to the decision.
