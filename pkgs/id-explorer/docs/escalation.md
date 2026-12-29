# Mid-run permissions (#32571)

This internal module has no public entry point. The host supplies the
#32570 admission verifier and decision signer, the wallet actor, a pinned
app public key, session identity and the original host policy ceiling.
The ceiling uses exact content refs, `time.tick` and currency operations
with a signed app, world and path. Currency permissions require the pinned
library and its trusted host binding. A missing permission in that
ceiling cannot be granted. The user's narrower launch selection
does not replace the host ceiling.

The sole guest input to `request` is a decoded `permission.request` effect
with an id and args containing a scope, positive use cap, absolute expiry
in milliseconds and optional reason and context strings. Never pass host
objects, functions or DOM handles to a guest. A signed no-additional
marker blocks all scopes beyond the launch set before user policy runs.
For eligible scopes outside both declared sets, the host displays its own
warning and sets the signed out-of-ceiling bit.

Keep one `escalationState` per authenticated user across runs. The private
denial journal below supplies this state and restores permanent denials
before presenting a request. The defaults allow four requests per
minute per publisher and app, with a five-minute per-scope cooldown after
denial. A duplicate gets pending. Adjacent requests share a static dialog
only if the user's policy explicitly returns `share` for each. Without
a classifier each request has its own decision. A policy can also return
`separate` or `block`.

The host's pause operation suspends the guest and returns a resume
function. The web adapter belongs in the trusted top-level document above
an isolated frame. The host owns the 60-second timeout, the admission
and session abort signals and the choice controls. The whole dialog closes
at the earliest of the host timeout, admission expiry or any visible
request's expiry. Late replies cannot grant access or record a permanent
refusal. Call `close` when a run ends. A standing grant requires an explicit
choice. The host stores each accepted decision privately as a signed graph
record with a commitment to the admission and no app text. Return its
descriptor ID from `retain` only after durable storage. Treat the returned
grant as evidence for host-side enforcement. A guest echoing its contents
has no authority.

## Private worker integration (#32438)

Only the trusted launch host opts in by supplying `host.escalation` with
`appKey`, `pause`, `prompt`, `retain` and optional policy controls. The
connected wallet supplies shared state. A standalone host must provide
its own. The launch policy supplies the wallet signer, identity, verifier
and the original host ceiling. No channel opens for replay. Without this
opt-in the worker continues to refuse permission effects.

The app emits a request in its ABI v1 wants list. The worker settles it in
an effects round and sends one participant-zero result for that request
ID. A subsequent wants list can contain the granted operation. Permission
effects settle in guest callback order. The wallet's optional
[ride-along policy](ride-conditions.md) can allow adjacent asks to share
one prompt. The original fuel, byte, effect and wall budgets include
consent and waiting. A timeout or withdrawal closes the channel and
signals the private retention callback.

The launch host tracks each new session or one-off grant privately by
exact object, tick or currency operation. It charges one use per attempt,
checks live authorization before starting and before delivery, and clears
the table when the run ends. It refuses overlapping launch permissions.
Only a host with a verified kept-grant handler offers a standing choice.
Replay of a permission effect remains unsupported.

## Choose the admitted reader's display

In the private `openPlayer` host, set `runtime.escalation.display` alongside
the existing `pause` and `retain` functions. Omit `runtime.escalation.prompt`
when using a display. The harness takes the graph app, publisher, build
and name from the verified release. Only a live, authenticated top-level
host can display a request. Neither the guest nor a catalog entry can
select the renderer.

For the web use `{ kind: "web", surface }`. On an explicitly provisioned
private Android host use `{ kind: "android", surface, admissionPort }`.
The host provides a dedicated private channel and binds the native end
through [PlayerActivity](../../id/android/launchpad/permission-admission.md).
The control port sends one ticket and cancellation only. Any message
from the native end retires the reader. It cannot approve a request.

If the host already has an authenticated ticket transport it may supply
`attach` instead of `admissionPort`. Register the listener before
initiating native admission. The harness calls
`attach(ticket, signal)` on the first eligible ask with the exact
`app`, `publisher`, `buildSha256`, packaged `slug` and fresh 64-hex
`nonce`. Hand these values to the trusted admission owner through the
host's private integration. Keep them out of URLs and app messages.
The owner must verify the ticket independently, close this admission on
abort and reject if it cannot bind the current packaged build.

The Android handoff accepts one native port on the exact packaged
player page within five seconds. The private marker is
`id.permissions/v1/` followed by the nonce. Only the receiving host
uses this marker. A synthetic event, a message from another window
or a replacement port cannot take over. A missing handoff denies the
request. There is no fallback to a browser dialog on Android.

The standard packaged player does not load this private host. Its
normal page loads, intents and guest calls never establish admission.
Keep the original offline content policy and asset allowlist intact.

## Private Android host

The trusted admission owner must bind the exact publisher, app, build
and packaged player page before attaching the native dialog. Give the
top-level host the private port and call `androidEscalationPrompt(surface, port)`.
Keep both endpoints outside the guest. Drop the channel on pause,
navigation, withdrawal and teardown. This adapter does not attach
itself to arbitrary apps or create a public permission endpoint.

The host sends the signed currency scopes in the launch and later
declarations. Each requested currency operation names its exact key.
The native sheet resolves the app, world, path, approval rule, expiry
and original ceilings from that declaration. App explanations stay in
the labelled quote. A balance read never offers charge controls.

The private port accepts one reply for the current sheet ID. Each approval
must include the selected action, positive whole use count and absolute
expiry returned by the native sheet. A single use must have a count of
one. Standing consent requires the host to have enabled that choice.
A denial or permanent denial contains only its action. An incomplete or
invalid choice records a normal denial for that row. Other rows retain
their individual decisions. A missing row invalidates the entire reply.

For charges, the user can lower the per-charge and cumulative limits in
minor units. The dialog and harness both validate the canonical decimal
strings, including the full unsigned 128-bit range. An absent or widened
limit denies the ask. The native host never signs a grant or moves
funds. The existing wallet signs the final choice and checks the
capability again at use. Scope cooldowns remain distinct by operation
and currency across builds within the wallet session.

## Private permanent denials (#32793)

The [connected wallet](../player/isolation/condition-wallet.mjs) creates
one [denial journal](../player/isolation/denial-store.mjs) per signed
wallet revision. The host supplies the user ID, signing pair and logout
signal. It binds the release to the exact publisher, app and pinned app
key. Abort the signal before switching accounts. Do not wrap the prompt
or retention callback a second time.

```js
const wallet = await conditionWallet({ user, keys, signal, prompt, append, report });
const escalation = { appKey, prompt: webEscalationPrompt(surface), retain, pause };
const release = wallet.connect(catalog, identity, { ...controls, escalation });
```

The adapter stores only signed `never` records in the private host
origin's IndexedDB. The original `retain` still handles fresh grants
and ordinary denials. A suppressed request may produce a signed ordinary
denial in that writer. The app receives the same `deny` response.
The journal stores neither guest explanations nor private keys.

A later build cannot bypass a permanent denial by asking at launch.
The wallet checks the signed admission's launch scopes even when no
mid-run channel exists. It removes matching scopes before a prompt,
retires a conflicting warm grant, and checks again before signing and
after retaining a choice. Other scopes remain eligible. A failed lookup
refuses privileged startup. Only the authenticated host sees storage
diagnostics. This journal restores no positive authorization.

An exact lookup binds wallet, publisher, app and either the tick operation
or an exact graph reference. Before showing a prompt, the adapter checks
the descriptor, content digest, signed envelope and scope. It restores
only suppression in the wallet's in-memory state. Build changes and app
key rotation preserve the refusal. A changed wallet signing key requires
trusted recovery of the prior verification key or migration.

Concurrent tabs append separate signed records. The adapter rechecks
for a committed denial before and after retaining a new grant. This
leaves previously issued grants subject to their own revocation rules.
Read or verification failures block the request. Failed writes leave the
local suppression in memory and cannot promise persistence after logout.
Use the private `report` callback to surface `denial-unavailable` to the
wallet. Clearing site data removes this device's history. The journal
does not synchronize across devices or detect deletion of an entire row.

An injected private `denialStore` on the wallet (the standalone journal
uses `store`) must implement `read(pair, signal)`, returning
a signed graph item or `null` for a missing pair, and
`append(pair, item, signal)`, returning the item ID only after commit.
Both operations honor abort. The Fleet checks in `pkgs/id-explorer` are
`node --test test/denial-store.test.mjs` and `node test/denial-store-browser.mjs`.

## Signed grants on a connected private player

For the wallet-bound player opened by `app.openPlayer`, the publisher
broker supplies the current app key. A granted graph read or clock tick
adds a wallet-signed delegation to the private decision. It identifies the
app's stable genesis, namespace, world, path, admission and binding. The
scope preserves any declared namespace and path selectors, the narrowed
request count, lifetime and expiration. The guest receives only the
existing bounded permission response. Currency has its own wallet and
ledger verification.

A newly opened wallet checks the decision signature and the authority of
the binding at issuance before reusing a kept permission. The current
binding must name the same app. Rotation cannot replenish the old use
limit. An authority or admission change, expired scope, revoked permission
or absent historical binding prevents reuse.

Before each delegated operation the trusted player charges the attempt,
checks the live permission and obtains the current app's signature over
the decision ID and session. The private wallet saves an immutable
`id.wallet.permission-usage/v1` graph record before permitting delivery.
A failed audit write stops the operation. The record contains the signed
decision and the app proof with no explanation text or graph payload.
Attempts count even when a later read fails.

## Prompt limits across private player sessions

When an authenticated wallet opens an admitted app with `openPlayer`, its
private SQLite journal also enforces the request window, denial cooldown
and pending prompt check. The key includes the account, wallet provider,
publisher and app. The cooldown and pending state additionally name the
exact scope. Reopening the wallet or rotating the app key cannot reset
these checks.

The signed zone and host checks run first. No-additional refusals create
no queue entries. Planning a shared prompt consumes nothing. A joint
decision reserves all slots in one transaction or none. Another wallet
using the same authority sees a pending result for an outstanding scope.
A reservation becomes inactive on completion. An abandoned reservation
expires after ten minutes. At most 512 live or cooling entries are kept
per app and account, and expired entries are reclaimed on the next
reservation. Storage failure refuses a new prompt. These rows contain
timers and scope identifiers only and supply no authorization.

Independent wallet stores require a shared authority for cross-device
limits. Standalone hosts still supply their own `escalationState`.

## Check the Android reader across runtimes

On Fleet with Gradle, JDK 17, Android SDK 35 and Node 24, run
`bash test/android/reader-wire.sh` in `pkgs/id-explorer`. This runs
the Launchpad debug unit tests before using the compiled
Android admission and sheet classes and the JSON library from Gradle.
The test hands the private reader’s control packet, independently
admitted identity, guest bytes and permission message to Java. The Java fixture selects a one-use limit. The reader verifies
the signed grant and the resulting balance for limits on either side
of the purchase amount. This checks the protocol. WebView dispatch
and a physical touch still require a device check.
