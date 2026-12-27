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
successful run refreshes recency. An explicit open-ended grant still needs
review after inactivity. `policy.list()` returns copies of live standing
selections and session use counts. `policy.revoke(publisher, app)` withdraws
the selection and interrupts an active run or prompt before logging.

Standing state lasts only for this wallet session. A new session prompts
again. Signed receipts provide audit evidence and cannot authorize a guest
on their own. Durable Meadowcap graph grants, namespace and path enforcement
and graph-backed usage accounting remain dependencies of #32570.

Pass the authenticated wallet's optional [ride-along policy](ride-conditions.md)
as `rideAlong` when creating the launch policy. The signed asked-for set stays
in one launch diff. An additional request in the first wants list goes
through the same gate as a later request. Each gets its own decision by
default. A signed no-additional declaration blocks escalation beyond the
starting set before the host looks up any user conditions.

## Private standing grants

Call [`showLaunchGrants(region, policy, session.signal)`](../player/isolation/grant-view.mjs)
in a dedicated region of the trusted top-level document. Supply the current
wallet's launch policy. Keep both objects in the host. On sign-out, abort
the session signal and discard the policy. The returned view also exposes
`refresh()` and `close()`. Replacing a view disconnects the previous wallet
and clears its controls.

The view uses `policy.list()` and listens for invalidations via
`policy.subscribe(refresh)`. It refreshes on expiry and visibility changes.
It shows the publisher, app, exact selected scopes, additional-request rule,
expiration, successful launches and last successful launch. The counters
cover launches under the current standing decision in this wallet session.
They do not count individual effects. Denials and one-off decisions stay
out of the list.

A trusted click calls `policy.revoke(publisher, app, decisionId)`. A stale
row cannot revoke a replacement grant. Authority is withdrawn and any
running guest is interrupted before the signed revocation is stored. A
storage failure leaves the grant withdrawn and displays a local warning.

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
const wallet = await conditionWallet({ user, keys, signal, prompt, append, attributes })
const panel = wallet.show(region)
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
