# Authorized Roc build evidence (#32439)

The [internal build gate](../src/roc-build.mjs) accepts an exact Roc entry
file graph ID. It has no public Worker route, compiler command, archive binding
or signing credentials. The existing trusted catalog build scripts can run
arbitrary shell commands and must never be used for submitted apps.

## Before compiling

The service authenticates the publisher and selects the app and visibility
scope. The scope is an immutable graph reference to the authorization
context. The service pins the compiler SHA-256, isolated runner image/profile
SHA-256, runner's raw Ed25519 verification key, platform and host file IDs,
budget, and per-library approved SHA-256 values. A developer cannot supply
service configuration.

Call `prepareRocBuild(source, service)`. For every exact ID, the trusted
`authorizedFile` adapter must check visibility, upload and binding authority,
revocation and dependency policy for this scope. It must enforce the supplied
byte bound during retrieval. It returns an affirmative decision, expiry in
Unix milliseconds, evidence graph ID, graph file and bytes, direct dependency
IDs and the privileged library slot or explicit null. Never infer permission
from a matching hash. Resolve mutable aliases before this step.

The gate checks the complete authorized input set, deduplicates shared edges
and binds all paths, edges, evidence IDs and digests into the recipe. Only
regular Roc files under apps or packages, the two pinned platform inputs
and individually pinned shared Roc World modules are eligible. The trusted
service maps each allowed `examples/roc-world/` package file or uppercase
module path to its exact graph ID in `worldModules`. No other platform or
examples directory is eligible. The entry must declare `app [program]`
with `pf: platform "../../../examples/roc-web-wasm/platform.roc"`. Additional
package imports can reference the permitted closure. Only a successful
isolated compiler run can establish Roc validity.
The recipe contains the exact argument vector. A fresh isolated filesystem
must contain only the verified input files, pinned toolchain and bounded
scratch space. An undeclared import must fail, including an attempt to load
a different platform. An isolated supervisor must verify the compiler and
enforce network and host isolation, wall time, peak memory, cumulative work
and total output bounds independently of the guest. The trusted builder
signs the UTF-8 bytes returned by `buildStatement` with a dedicated key
outside the compiler's reach.

## Internal Linux compiler

The [builder adapter](../scripts/roc-builder.mjs) launches a private copy
of the verified [supervisor](../scripts/roc-supervisor.py) bytes with
isolated Python, an empty
environment, a fixed argument vector and the authorized recipe and file
bytes on stdin. The service pins the SHA-256 of the supervisor script and
of the static x86-64 Roc executable inside the Nix package. The Nix
wrapper, shell and package search path do not enter the compiler tree.
The service must independently control the installed runtime and pins.
The tests derive local pins only for their owned fixtures.

Run one build job per dedicated disposable Linux x86-64 runner. Discard
the runner after that job, including after an interrupted supervisor.
The supervisor requires
root to create the chroot and drop privileges, plus libseccomp and
`close_range`. It refuses to run with missing isolation support. The
private directory holds root-owned, read-only inputs, the verified compiler
and an empty private directory for the linker. The child enters that root,
drops groups, UIDs, GIDs and capabilities, prevents privilege gain, closes
inherited descriptors, pins one CPU and applies a syscall allowlist. The
compiler runs with one job and caching disabled. Even in this mode the
linker needs temporary object files. Its only writable directory is a fresh
private scratch area removed on exit. The supervisor checks at each watchdog
poll and after exit for a maximum of 256 entries, 16 directory levels and
64 MiB. These are monitored limits. The per-file kernel limit still applies.
No guest script, host compiler helper, network or shared cache is available.
The compiler receives no credentials or service handles.

| Counter     | Enforcement and evidence                                                                                                                                                                                                       |
| ----------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| timeMs      | Parent measures monotonic elapsed time from fork through exit and kills overruns.                                                                                                                                              |
| work        | CPU milliseconds for the entire thread group. Parent checks the process CPU clock and final user plus kernel CPU time. A hard CPU limit backs the watchdog.                                                                    |
| memoryBytes | Hard virtual address-space limit. The receipt reports peak resident bytes from the kernel.                                                                                                                                     |
| outputBytes | Hard size limit per file. Only the regular file at /scratch/result.wasm is collected after exit. The receipt counts the final file size plus discarded stdout and stderr. Rewrites do not accumulate as additional disk bytes. |

The compiler boundary accepts at most 120 seconds of wall time and CPU
work, 64 GiB of address space and 8 MiB of output. Active service budgets
may be smaller. Only a successful exit, acceptable counters and a Wasm
header allow bytes to reach the signing adapter. Before signing, the
adapter repeats the authorization walk, compares both recipe keys and
checks both deadlines. Runtime verification still applies. This is an
internal worker contract with no public route.

## Admission and replay

`admitRocBuild(source, service)` repeats authorization before a cache lookup.
On an authorized miss it returns the error `isolated-build-required`. After a
build, supply the canonical record string, lowercase hex signature and exact
Wasm bytes as its third argument. Store graph packs in a private R2 bucket
outside all public blob handlers. Each immutable pack contains the inputs,
result and signed build record. The SHA-256 recipe key separates publishers,
authorization contexts, builder trust roots, policy and exact source bytes.
An atomic create preserves the first artifact. A differing later result is
reported for reproducibility investigation. Re-reading verifies every file,
the signature, the recipe and the result before issuing a short-lived
admission. The status provider must approve the exact result and build ID.

The returned `bytes`, `record` and `signature` feed `runIsolated`. Omitting
`service.priv` preserves the original recipe and its empty permission sets
with additional requests blocked. A trusted publisher may supply a
[scoped declaration](launch-privileges.md). It is copied into the recipe
before the authorization walk. Both the isolated builder and the service
sign the declaration, so a changed request needs a fresh proof and cannot
reuse a cached build. The named player checks agreement with the archive.
The runtime still checks admission, pins, revocation, ABI and resource use. The admission's build digest identifies
the signed evidence descriptor in the pack. Historical packs stay private
when names move. Publication, named versions, demo replays and source views
remain separate, gated work.

Run `node --test test/roc-build.test.mjs test/isolation.test.mjs` from
`pkgs/id-explorer` on Fleet or repository CI. Test-only signatures on fixed
ABI vectors verify the handoff to the real sandbox. On a capable Fleet
worker run `/usr/bin/python3 -I test/roc-supervisor.py -v` for kernel
boundary and refusal probes. After preparing the trusted wasm32 host,
run `node test/roc-supervisor-smoke.mjs /absolute/path/to/.roc-wrapped`
for an owned Checklist build, archive readback and isolated execution.
These checks do not publish an app or provision production keys.

## Authored demo verification

The internal [release demo check](../player/isolation/release-demo.mjs)
accepts an unsigned decimal 64-bit seed string and up to 1,024 authored
input or touch commands. Each command names a participant and text input.
The graph record is limited to 256 KiB. Use public demonstration inputs
only. Saved state, guest output and network responses stay out of the record.

At publication, call `captureDemo(release, host, { seed, actions })`. Retain
its graph file and bytes under the release's visibility rules. The trusted
release manifest must name the returned exact file ID. At verification,
use that ID independently of the downloaded bytes in
`verifyDemo(release, host, pinnedId, bytes)`. A demo never supplies its own
trust root. A renewed admission can authorize the same exact evidence.
Changing the publisher, app, ABI, Wasm, service build and its dependency
closure, approval, pinned libraries or declared permissions requires a
new check.

Each verification runs three separately metered workers. The first starts
the app and applies the commands. The second restores the resulting save
and checks an exact round trip. The third repeats the commands and compares
the digest of both views, records and snapshot. Every worker requires
current admission and status. No guest effect or live answer is granted.
Keep live-only demos outside this input-only profile.

The summary contains host-generated counts and checks for the listing.
A touch command is a replay input, not evidence of a real device tap.
The separate Chromium test exercises the actual Checklist control.
Listing publication, live demos and boot bundle membership remain gated.

## Measuring isolated runs

Use one [run meter](../player/run-metering.mjs) per trusted principal,
release, variant, observed cache state and budget source. For an authored
demo, derive its tags with `demoMeterScope(record, settingsHash)` from the
host's trusted admission record and optional 64-digit lowercase hex digest
of the host settings. The variant binds the release evidence, pins, declared
permissions and settings. A renewed expiry leaves it unchanged. Meter scope
does not authorize a launch.

```js
const scope = demoMeterScope(release.record, settingsHash);
const meter = createRunMeter({ ...scope, source: host.budget.source, cache: "unknown" });
const measured = { ...host, settingsHash, observe: meter.observe };
await verifyDemo(release, measured, pinnedId, bytes);
const report = meter.report();
```

The report covers the meter's retained time window. Its `demo.run`,
`demo.reload` and `demo.replay` sections use the same counters, refusals,
observation counts and percentile rules as the full report. If comparing
scripts within a release, keep a separate meter for each script. Script
inputs, object IDs, dependency paths and settings stay out of receipts.

Each worker measures the following completed stages with its own monotonic
clock. A refusal can leave later stages unobserved.

| Observation      | Interval                                                                                                |
| ---------------- | ------------------------------------------------------------------------------------------------------- |
| `verificationMs` | Worker execution entry through artifact hash check, graph setup and Wasm validation and instrumentation |
| `instantiateMs`  | Wasm compilation and instantiation through the ABI version check                                        |
| `initMs`         | Guest initialization through the first accepted wants document                                          |
| `firstViewMs`    | Worker execution entry through the first returned guest view, if requested                              |
| `actionsMs`      | Entire nonempty action sequence including any effect waits                                              |

`firstViewMs` overlaps the earlier stages. The parent measures the wider
`elapsedMs` interval independently. Explicit host startup observations
take precedence for matching startup fields. Use host observations for
actual network transfers, cache state, first interaction and rendered
frames. These stay missing in the offline worker-only probe. The Fleet
Checklist smoke prints the measured stage distributions for both capture
and verification.

## Connected listing check

For an internal listing, supply the trusted release manifest's exact demo
file IDs as `demoIds` on the connected release host. Use a distinct
connection per manifest. Disconnect the old connection if the release,
viewer or manifest changes. Call `showDemoCheck` from the trusted host
with a dedicated region, the connection, current admission and artifact,
the selected ID and the demo bytes. The listing verifies the pinned ID
and reruns the checks. It renders only the exact build hash, host labels
and input counts. It discards stale results and clears evidence on
withdrawal or expiry. Call the returned cleanup function when removing
the listing. No public catalog or community execution route is enabled.

Run `ID_OWNED_PLAYER=/path/to/player node test/listing-check-browser.mjs`
from `pkgs/id-explorer` on Fleet with the owned catalog and Checklist.

### Existing source trees and catalog listings

The trusted service can pin a single application directory in
`sourceRoot` when the catalog listing has a different ID. For example,
a UUID can identify the listing while `apps/checklist/web/main.roc`
remains the entry in the authorized graph. The default directory is the
listing ID. An override becomes part of the signed recipe, alongside the
listing, source descriptor, compiler arguments and closure. Changing a
listing does not allow reuse of a previous listing's proof or cache.
The supervisor independently checks the entry against its exact source
descriptor. Source visibility remains a separate authorization decision.

## Private connected service

Use one dedicated MessagePort pair per named release and signed-in viewer.
The private host owns both ends of this setup. It gives one port to
`serveRelease` in `src/release-service.mjs` and the other to
`openConnectedRelease` or `showConnectedRelease` in
`player/isolation/release-client.mjs`. Never transfer either port to
the guest. The player independently verifies the signed binding, admission,
manifest, artifact, build evidence and demo descriptors before a run.
`showConnectedRelease` requires a trusted top-level listing region.

The service takes the authenticated Request, the catalog's storage and
PublisherAccounts instance, the trusted namespace home, admission public
key and exact library pins. Keep the following authorities server-side.

- The synchronous policy supplies `ceiling(reader)`, `eligible(reader,
namespace, name)`, `sourceAllowed(reader, sourceID)` and
  `evidenceAllowed(reader, buildID)`. The latter authorizes release of the
  signed build recipe and its dependency metadata to the trusted player.
  It grants no source bytes. This adapter reads the local personal
  namespace journal. Group or foreign authority needs separate provisioning.
- The private archive supplies `read(reader, objectID, signal)`,
  `buildEvidence(reader, buildID, signal)`, `admission(reader, artifactID,
signal)` and `status(reader, app, buildSHA256, signal, record)`.
  Each read must enforce the reader's current access before returning the
  exact object. A lookup returns its file descriptor and bytes. An
  admission returns a signed record. Only an explicit active decision
  permits use. Never accept archive callbacks or keys from a listing.
- The player gets its expected reader, home, authority key, library pins,
  budget, observer and any wallet controls from the trusted host. The
  service never receives the wallet, signing capability or observer.
  Execution still uses the same isolated worker and metering rules.

Opening selects one verified closure. The only subsequent calls are a
fresh status check, a read of this release's separately authorized source
and disconnect. The service caps each port at 4,096 requests and 64 MiB
of object payload, including repeat source reads. The trusted client
serializes up to eight queued requests, gives opening ten seconds and
requires a status response within three seconds after one second idle.
The server drops inactive ports after twelve seconds. Budget refusal,
source denial and session loss never grant a fallback capability.

Disconnect on an account switch or host teardown. An effective catalog
withdrawal interrupts the channel through the committed revision watcher.
A hide followed by a restore requires a new connection. Session loss,
changed approval, a stale name, lost evidence access, an expired reply or
a replayed response invalidate the live cache. Independently stored offline
copies remain local. This transport does not provision an endpoint, issuer,
archive or compiler. It adds no public route or upload execution.

On Fleet, run `node --experimental-transform-types --test
test/release-service.test.mjs test/named-release.test.mjs
test/connected-release.test.mjs test/roc-build.test.mjs`. The service
tests use temporary signing keys, real SQLite transactions, MessagePorts
and worker threads. The service-Roc fixture signs the ABI vector through
the archive verifier. The separate supervisor proof exercises the actual
compiler.

### Connect a service-compiled release

On the trusted builder side, call
[`rocReleaseArchive(source, service, publication)`](../src/roc-release-archive.mjs)
for an existing cache entry. Supply the resulting archive to
`serveRelease`. Reopening repeats the authorized dependency walk, exact
recipe comparison, signature verification and approval check. A missing
or damaged pack ends the attempt. This operation cannot start a compiler.
A new admission has a fixed expiry for the whole connection.

The publication authority provides these checks.

- `allowed(reader, identity)` returns a current synchronous decision for
  the app, publisher, build hash, artifact, build evidence and source
  identities. The adapter repeats it after asynchronous reads and status
  checks. The trusted host must honor changes in build eligibility.
- `status(reader, identity, signal)` checks current execution approval.
  `sourceAllowed` and `evidenceAllowed` apply independently using the same
  signatures as the service policy. A reader can rehearse the approved
  artifact without permission to see its source.
- `read(reader, id, signal)` looks up authorized manifest and demo records.
  The adapter projects source, evidence and Wasm from the verified pack
  alone. Other compiler inputs, credentials, the signing key and the
  storage adapter stay with the builder.

The dedicated Fleet command
`node test/roc-supervisor-smoke.mjs /absolute/path/to/.roc-wrapped`
also exercises the [connected player](../test/roc-supervisor-connected.mjs)
against the real isolated Checklist result. It signs in a separate
temporary reader through PublisherAccounts, moves the signed name to a
second demo manifest, then selects and replays the original pinned
version. It compares the records and snapshot with the local run and
withdraws the SQL publication while a new worker is running. Use the
same disposable runner, verified toolchain and supervisor restrictions
described above. Never supply a production credential.

### Compare isolated Checklist jobs

Use two fresh dedicated Fleet workers at the same tested revision. Prepare
the exact platform host, supervisor and pinned static compiler independently
on each worker. From `pkgs/id-explorer`, run the first command on the sender
and the second on the receiver. Each job invokes the isolated compiler once.

```sh
node test/roc-supervisor-smoke.mjs "$ROC" --save-receipt /tmp/checklist.json
node test/roc-supervisor-smoke.mjs "$ROC" --check-receipt /tmp/checklist.json "$EXPECTED_SHA256"
```

Transfer only this owned test receipt over the private test channel. Pin
`EXPECTED_SHA256` on the receiver from the trusted sender log separately.
Never derive it from the file under test. The receipt contains the
disposable public identities, a builder signature, signed counters, digests
and the authored public demo. Keep private graph packs, source, signing
keys, credentials and catalog sessions on their original workers.

The [comparison](../test/roc-supervisor-reproduction.mjs) distinguishes
changed inputs from a changed result. The diagnostic input digest covers
the complete ordered graph, including the exact host, authorization
evidence for each file, compiler, ABI, supervisor, options and budgets.
Only the fixture app, publisher, scope and builder identities vary between
jobs. The compiler uses `--no-cache` and `--jobs=1` inside fresh isolation.
The private service archive still uses the **full** authorized recipe key.
Neither matching Wasm nor matching diagnostic digests permit a cache hit.

The receiver uses freshly approved files and its own compiled Wasm to
reconstruct the sender's signed statement and complete graph pack. It
checks their exact SHA-256 values, verifies the original builder signature,
reopens the archive read-only, and tests denial after lost authorization
or revocation. Under a fresh local admission it reconstructs the original
manifest and replays the pinned demo, including save and restore. This
owned test grants no catalog lease or permission to republish a name.
The service result is raw Wasm. Public release optimization and size
checks remain separate.

### Cache-first private builder

The trusted Linux service calls
[`buildOrReuseAuthorized(source, service, runner)`](../scripts/roc-builder.mjs)
with a pinned compiler path and the builder's private signing key in
`runner`. Use `packet` as the admitted result. The `cacheHit` flag describes
the initial lookup. The optional `candidate` on a cold build is private
diagnostic evidence. A competing first writer may already have signed the
same result at a different time. Only the stored evidence ID in `packet`
belongs to the published result.

Every call walks the authorized graph before reading the private bucket.
A hit verifies the pack and builder signature, checks current status and
signs a fresh short-lived admission. No compiler is needed for a hit.
The bucket must report a missing key with `null` or `undefined`. A thrown
error, malformed object, denied dependency, invalid signature or inactive
build ends the request without launching a replacement.

For a miss the builder repeats authorization before touching the compiler.
It checks the original recipe key and both deadlines, runs the isolated
compiler, then repeats authorization before signing. Admission rechecks
the proof against the live graph and the first stored result. The private
archive reader and the connected player have no path to this launcher.
Keep the single-build disposable runner rule for every cold job.

### Signed-in publisher entry updates

The private host can call
[`submitRocEntry(request, host, runner)`](../scripts/roc-submission.mjs)
to build a candidate for an existing personal or group listing. Supply
the exact HTTPS origin, PublisherAccounts, catalog and its transactional
storage in `host`. Enable the private catalog allowance policy first.
The developer sends one same-origin POST with an exact Content-Length
and the UTF-8 entry as `text/plain`. The 6 MiB input limit includes all
dependencies. A switched peer session cannot submit on the owner's behalf.

The trusted `host.profile` supplies the normal build service configuration,
including the existing app ID, publisher, policy scope and source root.
Its `authorizeEntry` callback checks the exact entry ID and descriptor and
returns the normal authorization decision, evidence, expiry and approved
edges with an explicit null library slot. The adapter supplies the bytes.
All other files come from `authorizedFile`. Both callbacks and `status`
receive the host's original scope, the authenticated actor ID and a
`submission` digest binding the policy, app, publisher, actor and entry.
That digest scopes the signed recipe and cache lookup. Keep the policy
current for every callback, including read-only archive opens.

Each authorized attempt consumes an upload before body processing, even
on a cache hit. The source must fit the listing's replacement allowance.
Retained packs use the signed storage allowances described below.
The adapter never writes the source into catalog history. Publishing the admitted Wasm
still requires normal package quotas, a signed name and release checks.
Keep the result on the trusted host. After publication, `openArchive`
rechecks the exact published package, verifies the cached build and
requires independent reader policy. The player receives no publisher
session or compiler. A publication change invalidates the reader.

On a fresh disposable worker with the verified prerequisites above, use
`node --experimental-transform-types test/roc-supervisor-smoke.mjs "$ROC" --submit`
to exercise the owned Checklist entry from signed-in upload through cold
compilation, warm reuse, SQL publication, connected replay and withdrawal.
This integration adds no public endpoint or automatic release.

### Replay a superseded private build

The publisher host can call
[`replaySubmittedRoc(request, host, { id, demo })`](../scripts/roc-submission.mjs)
with an empty same-origin POST from the original personal publisher,
the superseded review ID and one of its authored demo IDs. This path
covers ordinary local service builds. It requires a visible current
package and cannot serve, promote or rebind the superseded package.

Retain the publication's server-side `reference`, demo objects and
original service profile independently of the current listing. Use
that profile with fresh policy callbacks, the private archives, trusted
runtime and authenticated review host. Supply `host.history` with the
retained `reference`, local signing `home`, `namespace`, explicit
`version`, signed `binding`, current `ceiling()`, synchronous
`authorize(pin)` and private `readDemo(id)`. The host must check the
exact actor, app, review, binding, manifest and demo on every access.
The reviewed path is `apps/<listing name>`. Never take archive locators,
signing keys, permission callbacks or Wasm from the request.

The [history guard](../scripts/roc-history.mjs) checks the signed name
receipt, current namespace and package policy, object withdrawals and
session. The service walks the authorized inputs again, verifies the
retained build and issues a fresh short-lived admission. Three isolated
passes check execution, restoration and replay. Only the binding, manifest
and demo summary return to the host. Missing retention or denied access
ends the attempt without fetching another version or compiling a substitute.

### First private listing

To compile before the first package exists, the trusted host can call
`catalog.planPublication(actor, listing)` with the original signed-in
actor and a complete app manifest. The catalog must have private
allowances enabled. Pass the returned draft unchanged as `host.draft`.
Use its `id` for `host.profile.app` and its `namespace` for the publisher.
The draft is an in-memory handle on that catalog instance. It gives a
build a stable app UUID but reserves neither a name nor a quota slot.
Discard it after the job. A lost draft requires a fresh build identity.
The listing goes through the normal manifest validator and cannot set
an external launch target.

Call `submitRocEntry` as above. Only the trusted host receives the
candidate. A failed or abandoned build leaves the catalog and its
download history empty. To commit the admitted package, explicitly
call `await candidate.publishFirst()` during the authenticated request.
The host reauthorizes the session and exact archived build, ignores
mutations to returned bytes and applies the package allowance separately
from the source upload. A competing publisher of the same name wins
if they commit first. The draft cannot replace them.

For results above 1 MiB the host must supply its private package bucket
as `host.bucket`. The normal R2 reservation, checksum, cleanup and final
quota checks apply. The host repeats authorization after transfer. A
package alone grants no execution rights. Continue with the signed
manifest, namespace, demo and reader checks before opening a release.

On a dedicated disposable worker, use the same verified prerequisites
and run `node --experimental-transform-types test/roc-supervisor-smoke.mjs "$ROC" --first`
to verify that the only history entry is the compiled Checklist package,
then exercise signed naming, private play, historical replay and withdrawal.

### Retained private build packs

For publisher uploads construct
[`privateRocArchives(storage, policy)`](../scripts/roc-archive.mjs) on
the same serialized SQLite storage as the catalog, namespace authority
and graph accounting. Supply its handle as `host.archives`. The developer
path no longer accepts a generic bucket as its archive. The separate
package bucket remains available for the final Wasm download.

The host supplies synchronous, trusted callbacks. `locate` maps the
app and publisher to the exact graph namespace and personal or group
account. `authorize` checks each operation against current private
content and custody policy. The host also supplies the actor's
`ceiling`, active `operator`, scoped report `access` and redacted
`meter(namespace, account)` from graph storage. Keep the clock and
reporting window consistent. Install signed defaults through the usual
storage controls. No implicit storage grant exists.

One private pack contains the source, dependencies, signed evidence
and result. Storage admission checks the actual pack size and charges
the original account and namespace once. The usage record, signed
allowance check, rate counter, immutable key and parts of at most
128 KiB commit together. Ordinary graph files and compiler packs share
the same account limit. The durable charge survives a telemetry outage.
Local verification does not represent network egress. The private pack
is never a flat graph download. A withdrawn release retains its charge
and evidence for historical review. There is no automatic eviction.

Keep the candidate's serializable `reference` in trusted release metadata.
After restart call `reopenSubmittedRoc(reference, host, access)` with
current catalog, storage, archives, profile and independent reader policy.
Reopening rechecks the active package, namespace owner, era, uploader
scope and entry grant before reading the indexed source range. The
ordinary authorized dependency walk then precedes opening the full
pack. A missing or damaged pack is terminal for the reader. Neither the
uploader's session nor a private builder key is needed.

The `--first` and `--submit` Fleet proofs close and reopen the disposable
file-backed database before warm reuse and again before connected
replay. Both check the catalog, exact pack charge, namespace and
account totals, one upload and zero internal network egress.

### Author-only browser drafts

Use `previewRocEntry(request, host, runner)` in the private builder with
the personal draft above. It takes the same authenticated, bounded Roc
entry upload, charges the attempt and uses the isolated compiler or the
verified cache. It requires the author's own account. Existing listings
and group publishers are ineligible for this personal flow.

Keep the returned adapter on the trusted host. Bind its `read` and
`current` methods to fresh, same-origin, empty POSTs authenticated by
the original device session. Route them to that session's adapter only.
The server rechecks the draft, dependency permissions, archived build
and live status before responding. Only `read` returns bytes, together
with the admission record and its signature. Use private no-store
transport. Never send the session cookie, keys, uploader or archive to
the player. Discard the adapter at its signed expiry or on disconnect.

In the author's trusted page, load the private `store/author-preview.mjs`
entry and the usual isolated `worker.mjs` beside its browser bundle.
Call `mountAuthorPreview(parent, options)` with the signed-in `reader`,
pinned `authority` verification key, library `pins`, host `budget` and
a `signal` aborted at logout or account change. Pass `preview` containing
the service's exact `author`, `app`, `build` and `expires` plus the two
authenticated callbacks. Browser callbacks take the session abort
signal. Decode the signed bytes and signature as Uint8Array values.
The optional `observe` callback receives local worker counters.

Each opening lasts at most the remaining minute of the signed admission.
It shows the build and Wasm digest. A fresh status check guards each run
and delivery of its result. A worker has no granted effects, graph
connection, score issuer or server budget. A local snapshot lasts only
for the preview. No namespace, release, listing or history row is written.
Publication requires a separate submission through the applicable release
checks. This private integration adds no public route or group trust grant.

With the same disposable Fleet prerequisites, Node 24 and Playwright
Chromium installed, run the private browser oracle from `pkgs/id-explorer`.

```sh
node --experimental-transform-types test/roc-supervisor-smoke.mjs "$ROC" --preview
```

### Private group drafts and promotion

A group draft uses the same personal device session and metered private
archive. The host connects `host.group` to `NamespaceDelegates` on the
same account authority. Supply the delegates object, stable namespace
and signed grant ID as `{ delegates, namespace, grant }`. Both catalog
membership and a current group mandate for the actor are required. The
delegation chain must permit publishing to `apps/<listing name>`. The
group account, namespace and ownership era must match the storage
authority. Replacing the grant requires a new submission.

For a separate share request call
`shareRocEntry(request, host, runner, viewer)`. The viewer is one exact
account selected by the publisher. Keep this adapter on the private host.
Its authenticated operations use the same empty POST convention as the
personal preview. Bind the viewer's session to `describe`, `trust`,
`read`, `current` and `revoke`. Only the original publisher session can
`withdraw` the invitation. Trust, revocation and withdrawal take the exact
invitation ID after the request. No operation on this adapter publishes
a package, binds a name or grants a server capability.

On the viewer's private page call `mountGroupPreview(parent, options)`
from the author preview entry. Supply the viewer's `reader`, pinned
`authority`, `pins`, `budget`, abort `signal` and an `invitation` adapter.
The adapter exposes the five viewer operations. Pass the invitation ID
first for trust or revocation and the abort signal last for all calls.
Show the group principal, name, exact build and expiry before consent.
The viewer needs no membership. The Meadowcap preview area is limited to
that viewer, path and time. It cannot be delegated or used for namespace
actions. The host also pins the device session and signed build. Revoking
trust closes the player. The invitation expires with its signed admission
or when its private host is discarded.

For the first group package, call `submitRocEntry` separately and use the
normal `publishFirst` path. Both inline and large-object promotions recheck
the signed lineage, membership and exact package at commit. The private
`roc_group_promotions` row records the app, validated listing, artifact,
build, publisher, actor, membership proof, grant, lineage and ownership
era in the same transaction. Package admission does not create a signed
namespace binding. Existing listings and general release review have
their own gates.

On a fresh disposable Fleet worker with the compiler and browser
prerequisites above, run the group oracle from `pkgs/id-explorer`.

```sh
node --experimental-transform-types test/roc-supervisor-smoke.mjs "$ROC" --group-preview
```

### Private review and package updates

Keep the review adapter, signing authority and reviewer controls on
the private host. The public Store has no route to them. Review never
signs a name, grants an effect or starts a hosted service.

1. Use the publisher upload profile and private allowances above. Set
   `host.review` to an object with lists of immutable `demos` and
   `services` graph IDs, with an optional `boot` ID. Use an empty service
   list for client-only code. For updates supply the complete app
   `listing` in that object. First releases use the existing catalog
   draft. Group publishers also need the current scoped grant above.
2. Supply the admission authority, pins, status and isolated workers in
   `host.runtime`. Provide `host.readDemo(id)` for each retained demo.
   The host can capture demos of a signed build before submission.
   The service and declaration pins belong to the trusted host.
3. Call `reviewRocEntry(request, host, runner)` for a signed-in Roc
   upload. For a prebuilt package use `reviewPrebuiltRoc(request, host)`
   with a bodyless same-origin POST. Only the host's
   `readPrebuilt(app, publisher)` can supply the record, signature, bytes
   and artifact ID. The reviewed or first-party admission must preexist.
   Both paths return a private handle with the review and manifest IDs.
4. Call `handle.submit(request, id)` with a fresh bodyless same-origin
   POST from that session. The service checks signed provenance and
   replays every pinned demo in isolation. A local source-only build
   without declared effects, additional permissions or services passes
   automatically. Prebuilts, additional effects, hosted topology and
   services require independent review. The previous package stays live.
5. Use `readRocReviews(request, host, before)` for up to 16 recent entries,
   passing the last row's sequence for the next page.
   `decideRocReview(request, host, id, state, reason)` records an independent
   approval, rejection or revocation. Use synchronous
   `reviewer(person, app, role)` checks for read, decide and revoke.
   A published withdrawal also requires `administrator(person)`.
   Services require `servicesAdmitted(id, manifest, services)` at approval
   and publication. These hooks must return true explicitly. The
   [private review view](../store/release-review.mjs) renders an authorized
   row and relays explicit actions through host callbacks. Always
   authorize the caller independently at the host.
6. Use a separate publisher action `handle.publish(request, id)` only
   after approval. It reopens the build, rechecks grants, demo availability
   and predecessor, and writes the package and review history in one
   transaction. For large packages verification repeats after transfer.
   The signed namespace and execution checks above still apply separately.

Each entry includes the exact release manifest ID and a distinct review
ID covering listing metadata, service and effect pins, actor, grant
lineage and predecessor. The private queue retains up to 256 proposals
per app. At that bound it refuses new rows. Reopening an unchanged
proposal returns the durable decision. A lost first-listing draft still
requires a fresh catalog draft.

On a dedicated disposable Fleet worker with the prerequisites above
and Chromium, run
`node --experimental-transform-types test/roc-supervisor-smoke.mjs "$ROC" --review`.
The owned Checklist integration rejects a proposed service from a
second signed-in browser context, publishes a separately checked
client update on a real tap, and verifies the same manifest against
the signed namespace, connected replay and withdrawal.

### Recorded elapsed time for a first-party demo

A private host can set `recordedDemoClock` to true for an approved build.
Its signed launch must request `time.tick` and the host must independently
grant it. Pass `clock: "recorded"` with the seed and actions. A tick
contains exactly `op: "tick"`, a positive integer `interval` and the
cumulative elapsed milliseconds in `now`. Start at zero and add one interval
per tick. The guest must be subscribed to each interval. Keep the ordinary
launch, usage, expiry and effect limits.

There is no wall clock input. The worker receives only recorded ticks and
participant commands. The clock profile cannot authorize graph reads,
other host events, a network request or a permission prompt. A demo without
the marker retains its original bytes and receives no grants. The generic
service build and reviewed artifact paths still use that original profile.
