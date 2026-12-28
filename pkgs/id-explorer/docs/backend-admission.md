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
the restore trial against that exact state at installation. Every call
rechecks current authority and artifact identity. Time, gas, memory and
wire limits apply independently of pooled soft budgets. On failure the
previous checkpoint stays in custody.

Production publisher identity, review routing, placement, compilation,
transport and alarm bindings are outside this private integration. Review
and admission never activate live infrastructure.

## Private browser form

The host mounts `mountBackendSubmission` with an authenticated account,
a proposed server project and an abort signal. Load `publisher-form.css`
in the same private, top-level document. The form shows the immutable
artifact, clients, requested interval and privileged dependencies.
The service `describe` call returns an acknowledgment bound to the
publisher, scope and signed origin. Any change to the disclosed request
invalidates that acknowledgment. The server independently checks
licenses, evidence, privileges and review requirements on submission.

Use `mountBackendDecision` for the independent reviewer. Render private
evidence only in the host's protected viewer after a fresh evidence
authorization check. The viewer must treat bytes as untrusted and never
fetch embedded resources. The browser never receives a signing key or an
execution handle. Abort and clear the page when the identity changes.

Run the isolated browser test with Chromium and the package dependencies.

```sh
CHROME_BIN=/path/to/chromium node --experimental-transform-types test/backend-publisher-browser.mjs
```
