# Private publisher backend admission

`backendAdmissions` supplies a versioned server adapter to the
[operator lifecycle](backend-lifecycle.md). This code has no public route,
deployment binding or service credentials. Its host grants privileges and
supplies verified files. A publisher cannot provide authority, placement,
capacity, the sandbox implementation or a status callback through a form.

## Publisher submission and review

Use an authenticated, bounded private host. Require `id.backend/v1`, an
exact backend and Wasm digest, a source reference, both licenses, declared
ownership, exact client and backend caller artifacts, idle behavior, step
limits and any interval. Prebuilt Wasm requires an explanation for its
direct use. A custom or unapproved license or doubtful ownership requires
a reason, a safety explanation, an affirmative rights statement and
independent review. These requirements also apply to Roc submissions.

The publisher may upload bounded extra evidence into private SQLite.
Receipts are content references. The candidate binds the submitted
references to the publisher. Only an authorized independent reviewer can
read bytes linked to that application. Never render uploaded files as
active content. A reviewer can record a single acceptance or rejection
with a reason. Review and preparation are separate host permissions.

The host must independently verify ownership and source linkage. Its
artifact adapter refreshes the #32439 signed admission for a verified
isolated Roc build or supplies an approved lower-level sandbox admission
for exact prebuilt bytes. Pin compiler, build, dependency digests and
effects. The private test builder authenticates fixed ABI fixtures and
exercises the existing build verifier without claiming a compiler run.

Ordinary verified Roc builds use automatic server admission. Direct
Wasm always requires separate server review, including first-party client
builds. The current server profile refuses JavaScript and other native
binaries. A launch, preview, group signature or client approval grants no
server authority. Unattended intervals, privileged dependencies, other
backend callers and a clock subscription require explicit justification,
review and an exact-version disclosure to the player before joining.

## Preparing and running a version

The server protocol passes bounded step, input and interval records as
data through the existing isolated Roc Wasm worker. It grants no ambient
network, file, storage or graph access. The end-to-end clock here is the
operator's simulated time. Historical steps never open a live effect
channel. The narrow adapter settles no guest-issued effects. A reviewed
clock declaration cannot open an independent background timer.

Accepted candidates become installable only after the operator runs
metered initialization and a snapshot/restore round trip. For a live
upgrade, supply the current checkpoint to `prepare`. The scheduler checks
the restore trial against that exact state at installation. Preparation, installation, player turns, alarms and operator execution
all use the same version check as release review. Recheck the exact
request, publisher ownership, source custody, active authority, pinned
libraries and the private world's revocation record. A previous approval
or a retained copy of an executor manifest cannot revive a revoked
version. Repeat these checks after worker completion. A withdrawn
authority prevents the result from committing, with the reservation
still charged and the earlier checkpoint unchanged. The historical
review decision remains available to an authorized reviewer. Time, gas, memory and
wire limits apply independently of pooled soft budgets. On failure the
previous checkpoint stays in custody.

## Signed-in publisher and reviewer service

The account host can mount `privateBackendPanels` from
`src/backend/private-panels.mjs` at the private same-origin POST path
`/private/backend-admission`. Pass the existing admission storage, a
`PublisherAccounts` instance, the HTTPS origin and the operator's admission
host. Keep the catalog, review assignments and backend decisions in one
synchronous authorization boundary. No public Worker route is registered.

- The panel derives the actor from the current root account. The backend
  actor is the 64 hex characters following the account's `u-` prefix.
  The host's `allowed(actor, action, backend)` must authorize that actor
  for the named backend. Upload requires both publish and upload rights.
- Supply a synchronous `reviewerFor(backend, version)` that reads the
  operator's current assignment and returns the exact reviewer account ID
  including `u-`. An assignment also needs the host's review permission.
  Publishers and their directly linked accounts cannot review the request.
  Reassignment blocks the earlier reviewer from reading or deciding.
- The trusted page opens `backendPanelClient` from
  `src/backend/panel-client.mjs` with `account`, `signal`, `backend` and
  either the publisher's `artifact` and `approvedLicense` or the assigned
  `version` and a protected `inspect(bytes, signal)` viewer. Pass the
  returned host to the corresponding mount below. Use the same lifetime
  signal for the client and mount. An account change must abort both.
  Panel tokens expire after ten minutes or earlier on session expiry.
  Reload after expiry, actor restart or eviction.

Each call checks the session cookie and current account. Submission
rechecks authority inside the admission transaction after the build
lookup. Decisions record the authenticated reviewer. Neither panel has
preparation, installation, deployment or execution methods. Provisioning
the operator assignment directory, trusted origin, compiler, placement,
transport and alarms remains separate.

Verify with `node --experimental-transform-types --test test/backend-panels.test.mjs`.

## Private browser form

The host mounts `mountBackendSubmission` with an authenticated account,
a proposed server project and an abort signal. Load `publisher-form.css`
in the same private, top-level document. The form shows the immutable
artifact, clients, idle behavior, step limits, requested interval and
privileged dependencies. The service `describe` call binds the
acknowledgment to the publisher, signed origin and exact server scope.
Changing a client, caller or simulation setting requires a fresh
acknowledgment for privileged access. Reordering the same clients or
callers preserves it. The server independently checks licenses, evidence,
privileges and review requirements on submission.

Use `mountBackendDecision` for the independent reviewer. Render private
evidence only in the host's protected viewer after a fresh evidence
authorization check. The viewer must treat bytes as untrusted and never
fetch embedded resources. The browser never receives a signing key or an
execution handle. Abort and clear the page when the identity changes.

### Private account access to a world

A trusted host can mount `privateBackendPlayer` from
`src/backend/private-player.mjs` beside its custody actor. Supply the real
`accounts` catalog, the approved HTTPS account-page `origin`, one pinned
client `artifact` and the usual `hostedWorld` options. Keep the instance,
executor, build resolver, interval policy and placement on the host.
Use one adapter per approved client and world. Keep the same adapter
across requests while the actor is resident.

The adapter serves only a same-origin POST to `/private/backend-player`.
It derives the app principal from the live primary account and configured
artifact. The host must enforce its independent access policy through
`authority.allowed(grant)` including current client, release and world
rights. Keep account state and permission checks synchronously available
to the transaction. The service checks the cookie, identity, active
ownership and session lifetime again before committing asynchronous work.
A withdrawal during execution still charges completed work.

In the trusted account page, create the host with
`await backendPlayerClient({ account, signal })` from
`src/backend/player-client.mjs`. Pass this host to `mountBackendJoin`.
The token expires at session expiry or ten minutes, whichever comes first.
The adapter retains at most 256 tokens. After expiry, eviction or actor
restart, open a fresh host and repeat review and join. This keeps the
existing per-account command sequence and world checkpoint.

After a committed join, call `host.call("call", [sequence, payload])`
for an input, `host.call("view")` for a supported shared command view,
or `host.call("leave")` to end the lease and close this token. Retry
an interrupted input with the same sequence and payload. A committed
retry returns the original turn number. An ambiguous remote execution
can require an operator drain before retry. Treat view text as untrusted.
Keep this host and credentials out of the guest. No operator, scheduler,
publisher, inspection or backend caller operation is available here.
This adapter is private and adds no deployed route.

Run `node --experimental-transform-types --test test/backend-player.test.mjs`.
The private workerd test signs in two devices and sends bounded inputs
through a separate operator binding. The Checklist compiler exercise below
uses the same account path and compares the restored result against
continuous execution of the admitted guest.

### Player review before joining

Mount `mountBackendJoin(root, { host, signal })` from
`src/backend/publisher-form.mjs` in the trusted account page with the same
stylesheet. Bind the player host to the authenticated account, approved
client artifact and one world. Keep the guest, publisher form and reviewer
operations out of that page. The host supplies `account()` and
`call(operation, args, signal)`. Recheck the authenticated session on every
call and abort the panel when the account or selected world changes.

- `reviewJoin` takes no arguments. Return `world.reviewJoin()`. It checks
  the same authority as a join and exposes only the backend, version,
  declared effects and scheduled interval. Opening the panel never starts
  catch-up, grants a lease or reveals a checkpoint.
- `join` takes only the displayed version. Pass it to
  `world.turn("join", { ack: version })` and return only `{ status }`.
  Keep all other operations private. A version is an acknowledgment of
  the disclosure. It cannot authorize a client or grant server access.

Privileged versions require a checked confirmation and an explicit join.
Declining sends no join. A changed version clears the previous confirmation
and displays a new review even when the replacement drops all privileges.
Pressure and each bounded catch-up batch require another user action.
Only a committed `join` indicates membership. Closing the panel cannot
undo a committed turn. Use the existing leave operation to end a lease.

Run the isolated browser test with Chromium and the package dependencies.

```sh
CHROME_BIN=/path/to/chromium node --experimental-transform-types test/backend-publisher-browser.mjs
```

## Shared commands for an existing Roc app

The private host can opt a service-built, effect-free Roc model into
`id.roc.command/v1`. Use this only when one shared model and one shared
participant are correct for the app. The host authenticates each player,
orders their commands and keeps separate retry sequences. A model's
internal writer name carries no authority.

Bind `rocBackendArchive(service, { backend, publisher, source, artifact, build })`
on the operator side. Supply the private account
bound to the service's exact `u-` signer, the entry reference, Wasm SHA-256 and
build reference. Each artifact read reopens the authorized build archive
and obtains a fresh signature. A miss, withdrawal or different build fails
closed. The host still supplies its own admission authority, publisher
permissions, current-version check, resource limits and sandbox.

For example, the Checklist project declares
`protocol: { name: "id.roc.command/v1", commands: ["add", "check", "uncheck"] }`
and `idle: "freeze"`. Pin the exact approved client artifacts. The host
must separately approve the exact protocol, commands, clients, origin,
publisher, source, backend and artifact via `commands(scope)` on submission
and on use. The command list is canonicalized before authorization. Changing
the list creates a different version. This profile refuses direct Wasm,
steps, clocks, backend links, privileged dependencies and intervals.

An already joined app may call `turn("call", { sequence, payload })` with
a single UTF-8 command up to 1024 bytes. A verb must be explicitly permitted
and separated from any arguments by an ASCII space. No form results, writer
changes or exports are enabled by the Checklist example. Only a separately
authorized `turn("view")` returns the guest's display string. Treat it as
untrusted data. Views reserve the same hard budgets as commands, charge
restore, reply and checkpoint bytes, and fail if the checkpoint changes or
the reply exceeds 32 KiB. History and aggregate reports exclude reply text.
The command profile uses a distinct checkpoint codec to fence accidental
upgrades from the simulation protocol.

Run `node --experimental-transform-types test/roc-backend-smoke.mjs "$ROC"`
in a fresh disposable [owned compiler environment](roc-build-evidence.md).
The backend has its own effect-free isolated build. The separate client
release proof can declare privileges and cannot grant server access.
The server test compares two clients sharing a
Checklist across a pressure pause, actor reconstruction and idle rejoin
against uninterrupted execution of the same module. A second shard shares
the pool and retains its own checkpoint. The example uses private test SQL
and isolated workers. Placement labels exercise policy only.

## Private release review

A server submission returns a `reference` for the exact version of its
request. The digest covers the plan, interval and submission. The client
release names that reference in `services`. Only the reference belongs
in the client manifest. Keep the server form, proof and database private.

For a private signed-in host, bind `backendReleasePolicy(reviewHost, admissions)`
from `scripts/roc-review-ledger.mjs`. Supply its `servicesAdmitted` to
the review host and its `servicesCurrent` to the named resolver or the
trusted `serveRelease` policy. Use the same synchronous authorization
boundary for the private stores. Pass the exact service list when creating
a release or boot manifest. A service-free release keeps its original ID.

The adapter limits this path to a server submitted by the publishing
account. A group member needs both the group publication grant and
independent server admission under that account. The operator must first
approve and prepare the server version with the SHA-256 of the client in
its allowed set. Source custody, dependencies, version status and revocation
are checked again during review, publication and connected use. A missing
policy cannot open a pinned release. Changing even one service changes
the signed manifest and requires a fresh review. No step here starts a
server, joins a world, allocates budget or grants execution privileges.

Run the linked verification from `pkgs/id-explorer`.

```sh
node --experimental-transform-types --test test/roc-backend-review.test.mjs test/named-release.test.mjs
```

The signed ABI fixture uses temporary accounts and isolated workers. It
checks the release through a reopened metered archive and a signed name,
including a separately authenticated connected reader. The signed client
needs separate launch approval for its clock library. Replay can still
verify the demo with no execution grant. No compiler or
public service is used by this fixture.
