# Built-in graph publication

The private publisher supplies a first-party admission and a signed
namespace binding. The manifest may opt into built-in publication with
a platform object ID and a list of reusable art and code. Each shared
entry identifies its exact graph descriptor, author, license and kind.
These fields travel in the signed target. They do not grant access or
prove a license. Older manifest bytes retain their identities.

The authenticated host supplies the plan and classification for each
object. The direct manifest dependencies include the platform, source,
boot record and shared objects. The boot record in turn names a wire
bundle and its members. The graph's usual transitive checks cover the
rest of the source and any dynamic inputs. Authorizing a boot member
does not authorize source.

Use `builtInPublications(storage).promote(release, host, expected)`
with the current promoted binding or null for the first entry. A
different binding wins a race only if the old binding is still current
when the transaction appends the new row. The trusted host opens the
signed pack, rechecks access to source and replays each demo before
writing the closure. The independent verifier reopens the retained
objects. A missing asset or failed check leaves the previous row intact.

The private host calls `latest({ namespace, name }, host)` to resolve
the promoted target. A newer name binding can be staged independently.
Callers check `proof.current()` at use and disconnect the returned
release when finished. `open(release, host, { pinned: true })` accepts
an exact historical release with current authority. Withdrawal and
admission expiry still apply. SQL stores only pointers. This integration
adds no public endpoint or deployment configuration.

## Local takedown decisions

Open the release through the local `releaseNames` adapter. The publication
and rank verifier uses that adapter's account catalog, including when
takedown intake is installed after a release opens. A custom resolver can
still support ordinary play but cannot mint publication or rank evidence.

With intake installed, `host.describe(id, policy)` must also return the
authorized graph file descriptor as `file`. Preflight verifies its ID and
checks both descriptor and byte hash for every transitive member before
demo replay or transfer. The manifest also carries the exact signed binding,
name and namespace scope. No field on a manifest, client request or upload
selects the catalog or supplies the takedown result.

An annotation alone permits otherwise eligible publication. A suspension
blocks verification, promotion, rank and further use of the retained proof,
including pinned and in-flight reads. An observed suspension ends that proof.
After restoration, reopen the evidence to recheck the full closure and any
independent decisions. No retained bytes or publication rows are deleted.

## Check a staged release directory

The private Node release host can supply the already parsed entries from
`built/try/player/catalog.json` to `stagedPlayer` in
`scripts/staged-builtins.mjs`. The first argument is the absolute player
directory, the second is its array of browser entries. Keep the directory
immutable during the release. Duplicate IDs and service rows are refused.

For each app, call the returned function with the catalog ID, verified
named release, publication index, trusted host and
`{ revision, previous }`. Use the full Git commit and the previous
promoted binding, or null for the first release. This reads one module,
checks its actual size and SHA-256 against both the selected release and
the stage, and matches the numeric version to the signed binding.

The host must provide a synchronous `approveStage(selection)` that returns
true only for a separately approved, current candidate. Match the revision
and successful catalog gate, the intended predecessor, the catalog slot
and version, artifact and build hash, app, publisher, storage scope,
namespace, name, signed binding, manifest, source and platform. Compare
against independent release records. Never derive this approval from the
submitted catalog or the ability to read an object. Revocation must take
effect during verification. Do not start a nested storage transaction.

A lost acknowledgement can be retried with the same approval. A current
match reopens the original evidence without a second upload or history
entry. Every other head change requires fresh review. Record the returned
binding, manifest and evidence ID against the release revision in private
operator logs. This operation does not deploy a Worker or allow a failed
catalog gate to be marked successful.

## Confirm a staged catalog

Call `stageCatalog(directory, { revision, catalogSha256, authorized, resolve, signal })`
from the private release host with a trusted, immutable staging directory.
Pin the exact catalog bytes and source revision in a separate approval record.
The synchronous `authorized(scope)` checks that record and the current release
gate. For each non-service slot, `resolve(entry, scope)` supplies the independently
admitted release, index, host and expected previous binding. Its per-slot
approval has the same requirements as a single promotion. Service rows with
no module are counted separately. Duplicate IDs or targets fail the check.

The operator reads and verifies all module files before publishing the first
slot. Each promotion then reads its file again and reopens its current proof.
After the proof checks and any promoted head checks, the operator reopens
each module in catalog order. It verifies the approved length and SHA-256
with a single 64 KiB buffer, then checks the catalog digest again.

This final pass verifies each file at the time of its read. Keep the stage
immutable through handoff. Check `current()` again for authority and
publication changes. It does not read the files. Discard a stale receipt.
Each app commits independently. A later failure leaves earlier commits
in place and returns no catalog receipt.
Retry against the same reviewed selection to reuse those commits. A changed
binding needs new approval. This private check does not authorize deployment.

## Publish the independently reviewed inventory

The private operator entry point is `publishReviewedCatalog` in
`scripts/publish-reviewed-catalog.mjs`. Supply the immutable player directory
and an object containing `revision`, `catalogSha256`, `authorized`, `reviews`
and an optional abort signal. Each review supplies its trusted `storage`,
publication `host`, exact `selection` described above and a synchronous
`current(selection, inputs)` that checks the review is still valid. Obtain these
from the release authority independently of the staged files. The operator
opens the reviewed version and binding against the host's signed names,
checks the entire non-service inventory before any append, and reopens
the promoted heads from storage before returning the receipt.

### Prepare the inputs for independent review

Start from a trusted, immutable copy of `pkgs/id` at the release revision
with its actual wasm32 host and generated sprite Gallery in place. Keep
the review tree separate from the candidate files it will be compared
against. Use a new reader after any rebuild.

In the private build environment run these commands from `pkgs/id` before
freezing the tree.

```sh
bash packages/id-sprites/ensure-gallery.sh
ID_BUILTIN_SOURCES=1 bash apps/rain-harvest-calc/web/build.sh
ID_BUILTIN_SOURCES=1 bash apps/launchpad/web/build.sh
ID_BUILTIN_SOURCES=1 bash examples/roc-web-wasm/build-apps.sh \
  brass-lantern-if drive-time pet-feeding-calc race-pace-splits whiteboard
```

These seven apps build compact hosts in isolated directories. Each private
review copy is keyed by the final module SHA-256. The inventory binds
the exact linked host to the platform descriptor. A missing copy stops
review. Keep these copies out of public player assets.

```js
import { browserSources } from "./scripts/browser-sources.mjs";

const inspect = await browserSources(root);
const { source, platform, files, inputs } = await inspect(catalogId, storeId);
```

The first argument selects the repository layout for the app. An optional
Store UUID changes only the entry descriptor label to match an existing
admission. Compare both returned root IDs and every input edge with the
independent review before handing `inputs` to the publication host.
`files` contains the paths, descriptors and bytes for private inspection.
Each path starts under `pkgs/id`. Share identical objects by ID after
classification and review.

The inventory includes the registry manifest `app.toml`, the first-party Roc
headers, capitalized package modules, web recipe, shared helpers, linked host,
its Zig sources and the generated gallery inputs where applicable.
For packaged apps it also binds `examples/roc-web-wasm/build-apps.sh`
to the entry. This driver controls the Roc cache for each build attempt.
Use it when reproducing a catalog build. The Notes Wall tutorial runs
its own recipe outside that driver.
It includes sibling modules conservatively. Review their visibility too.
The reader rejects unknown package paths, missing exposed modules, symlinks
and cyclic package references. It never executes these files. Independent
build verification still covers external tools, compiler versions, custom
recipe behavior and any new input layout. This inventory grants no right
to upload or run anything.

On Fleet, set `ID_BUILTIN_SOURCES=1` and run
`node --test test/browser-sources.test.mjs` to inspect every non-service
app in `src/packaged.json`. The separate staged Checklist test also
publishes those inputs in a private fixture and reads them back by ID.

### Compare a complete independent build

Pass `rebuild: { root, registry }` to `publishReviewedCatalog` to check the
candidate against a second build before any promotion. Use the independent
checkout's absolute `pkgs/id` directory for `root`. Build every browser
target there, including the Notes Wall tutorial and both compact hosts above.
Keep each final module in the app's own `web` directory. Regenerate
`pkgs/id-explorer/src/packaged.json` with `python3 catalog.py --write` at
the approved revision and pass its parsed array as `registry`. Check that
`GITHUB_SHA`, if set, matches the independent checkout. Keep the tree
immutable and separate from the staged candidate.

The check recreates the exact player catalog bytes from the independent
registry and approved module digests. It skips services as the player
build does. It checks the source revision, paths and versions, then
compares every local module digest, source, platform and dependency edge
against the review. A different permissions list, build, generated file
or manifest stops publication before the first append. Modules may exceed
one graph pack up to the execution policy's module limit.

This option compares existing outputs without running build scripts.
The release authority remains responsible for independence and toolchain
verification. Omitting `rebuild` keeps the existing review and stage checks
without proving a second build. Older inventories need a new review to
include the exact `app.toml` descriptor.

The inventory retains an app's `cartridges/manifest.json` when present.
This file supplies catalog provenance such as CHIP-8's upstream and
vendor revisions. The app descriptor points to its exact bytes. Adding,
removing or changing the manifest requires renewed review. Inspection
does not fetch or execute any referenced cartridge.

### Verify a retained catalog without publishing

Call `verifyReviewedCatalog(directory, { revision, catalogSha256, authorized,
reviews, signal, rebuild })` from `scripts/publish-reviewed-catalog.mjs`.
Supply the same independently approved slots and build inventory as for
publication. Each slot also needs the previously recorded graph ID in
`selection.evidence`. Require that value in the slot's current approval.
The independent rebuild is mandatory. The reader needs the signer actor
and scope, read access to both archives and the current policy. It needs
neither a signing key nor a writable publication index.

The check pins the staged bytes, resolves every exact release, rechecks
the retained signatures and holds, and refuses missing objects. It does
not run guests, fetch missing objects, or promote any slot. It returns
`{ revision, catalogSha256, verifiedSlots }` only after the same final module,
catalog and authority checks. The result describes those reads. Recheck live
authority before serving or promoting anything.

### Retain the reviewed source tree

Each operator review also supplies `inputs`, the independent build inventory
of exact `{ id, dependencies }` records rooted at the entry source and
platform. Include the compiled host under the platform and every required
module and package under its importing source. The synchronous approval
callback receives the frozen selection and inventory. Match both against
the release authority. Neither a path nor the entry file alone proves that
the complete reviewed program is available.

Before any append, every declared edge must agree with the publication
host. The same check applies during transfer, retry and independent readback.
The ordinary publication policy still controls visibility, signed upload
evidence and retention. A missing reviewed dependency requires repairing
the host inventory or obtaining a new review.

On Fleet, set `ID_BUILTIN_SOURCES=1` and `ID_OWNED_PLAYER` to the private
Checklist stage after building the wasm32 host, then run
`node --test test/staged-builtins.test.mjs` to exercise full source readback.

### Release the handles

Keep the receipt private. At handoff require `receipt.current()` to be true.
Call `receipt.disconnect()` in a finally block to release the connections.
A serialized receipt cannot substitute for current authority. No deployment
job can supply its own approvals from the catalog or a successful build.

## Retaining large compiled modules

The private closure archive preserves the module's original file descriptor,
whole-content hash and admission SHA-256. If the module and its header would
exceed a 16 MiB graph pack, the archive stores the payload using the existing
content-defined chunks. A metadata-only pack at the original object ID
pairs the original descriptor with a private chunk descriptor for the same
size and hash. Only the original ID appears in the release and its evidence.

The writer reads all chunks back before committing the root. The independent
verifier reopens the root and verifies all chunks and the whole digest before
a signed hold. A stale permission, missing chunk, damaged tree or mismatched
hash stops the promotion. This path covers the release build and the exact
validator selected by an approved rank plan. Each must match its own SHA-256.
A dependency label alone cannot authorize a large module read.
The 24 MiB module ceiling, policy limit and 32 MiB total closure budget
still apply. The wire bundle also counts toward that total. Existing graph
packs and streamed dependency descriptors keep their formats.

For a private integration check, set `ID_LARGE_PLAYER` to the directory
containing the compiled `abyss-ledger-web.wasm` and
`bloodline-ascent-web.wasm` from this checkout. The built-in publication
suite exercises their authored inputs, restore, replay, archive retention
and readback against a local R2 test service. These checks use test signing
keys and grant no catalog or deployment authority.

## Compare an already promoted browser release

Use a second, clean checkout at the successful release commit. On Fleet,
regenerate the registry with `python3 catalog.py --write` in its
`pkgs/id-explorer` directory with `GITHUB_SHA` set to that revision.
Rebuild the selected apps with the release toolchain in that checkout.
Keep their outputs in the original web folders. Include the generated
gallery and compact host sidecar for apps that use them.

From the checker checkout's `pkgs/id-explorer` directory, run

```sh
node test/published-browser-builds.mjs "$release_checkout" "$revision" "$catalog_sha256" checklist core-graph notes-wall
```

Use the catalog digest recorded separately for the promoted release.
The check compares the complete registry with the live catalog, then
compares the requested modules with both the independent build and
public bytes. It walks the source graph for each of those modules and
counts shared inputs once. The origin and GET paths are fixed. The
checker never runs downloaded modules. A revision or catalog change
during the comparison invalidates the result.

A match covers the listed binaries and registry metadata. The operator
still needs the separate signed review and graph custody evidence for
each publication.

### Capture the examples from a tool's forms

For a first-party tool with authored forms in `player/touch/tools.mjs`,
use `captureFormDemo(entry, release, host)` from
`scripts/builtin-form-demos.mjs` in the private publisher. Supply the
independently selected browser slot, the matching signed first-party
admission with source and bytes, and the trusted execution host. Check the
catalog ID against the Store app in the independent review. They use
different naming systems.

The script uses only the repository's example field values. Timers first
selects a fixed manual clock. Jira and Sticky Didit use the local startup
preset to avoid subscribing to live channels. The normal launch keeps
its host behavior. Demo replay grants no extra effects. It runs the
commands, reloads a save and replays offline inside the existing sandbox.
For the private preview boot trace, pass `BigInt(formDemo(id).seed)` as
`release.seed` to `prepareBootRelease`. Record the evidence seed along
with that trace. A local preview does not verify the live startup path.

Retain the resulting `object` with the demo role and pass its exact ID to
`prepareBootRelease` in `demos` before signing the binding. Review the
result along with its build. Keep the old demo bytes when the examples
change. Apps without forms still need their own authored inputs.

For private Fleet evidence, compile the owned browser tools from the
checkout, including Notes Wall via its tutorial web build script. Run
`ID_FORM_DEMOS=all node --test test/builtin-form-demos.test.mjs`.
A comma-separated list of catalog IDs selects a subset. The test exercises
the original form jobs and checks the demo against a signed test release,
then reads the retained object with its source disconnected. It uses
temporary test authorities and does not publish anything publicly.

Each selected build also opens its signed boot pack twice against the
same private fixture store, first empty and then populated. The test
reports nearest ranks across the selected builds for each cache state,
including fetch, verification, first guest view and the three offline
passes. An unobserved phase has zero samples. Insufficient ranks stay
null. These are local test-host timings in milliseconds. They exclude
screen paint, human interaction and network latency on a deployed site.

### Capture a portable game preview

For an ID in `gameDemoIds` use `captureGameDemo(entry, release, host)`
from `scripts/builtin-game-demos.mjs`. The same private admission, slot
review, graph retention and boot steps apply. Pass the preview seed from
`BigInt(gameDemo(id).seed)` when tracing that preview. Input comes from
the existing authored portable playthroughs. Single keys, whole commands
and participant-issued ticks keep their original meaning. Practice matches
include the actual computer turns. Chess and Checkers use two local
participants. The Reef Rush listing demonstrates the first kelp bed.
The complete four-bed run exceeds the preview fuel budget.

For a recipe marked `clock: "recorded"`, use the explicitly authorized
[recorded clock](roc-build-evidence.md) profile. No wall clock or
presence events are available. Never replace a refused subscription
with an implicit grant.

In Fleet, build the listed games from the same trusted checkout. Run
`ID_GAME_DEMOS=all node --test test/builtin-game-demos.test.mjs` or set
the variable to a comma-separated subset. The private exercise checks
actual visible changes and Midway outcomes, promotes a signed test release
and reopens the retained demo without its source. No score is submitted.

Portable previews can use the authored clock plan for up to sixteen
ticks. Each step records the exact subscription interval and cumulative
elapsed milliseconds. The isolated host checks every timer request
against the running guest and the signed grant. An altered subscription
therefore invalidates that preview. The complete gameplay routes stay
in the cross-host test suite.

Territory, Glass Orchard, Loomdeep, Sonar Hunt and Tide Lines start in
their local preset. Territory seats its first participant on the first
claim. None of these examples needs a live roster or a clock grant.

### Account for the whole catalog

In the private publisher, use `previewCoverage(entries)` from
`scripts/builtin-catalog-demos.mjs` before preparing a release. Inspect
`missing` separately from `services`. The other three groups identify
the portable games, form examples and individual app listings. This is
an inventory of authored inputs only. A recipe cannot approve an app,
predict a successful replay or stand in for the recorded graph object.

Use `catalogDemo(id)` for the seed and any recorded clock requirement.
Pass the independently approved slot and exact first-party admission to
`captureCatalogDemo(entry, release, host)`. Retain the returned object
with the release as above. If the host refuses it, keep the previous
release. Do not fill a gap with arbitrary key presses or live grants.

To verify the individual listings on Fleet, build the guests and run
`ID_LISTING_DEMOS=all node --test test/builtin-catalog-demos.test.mjs`
or supply a comma-separated subset. A trusted, already staged browser
build may instead be selected with `ID_LISTING_STAGE` (the player
directory) and `ID_LISTING_CATALOG_SHA256` (the independent catalog
digest). Use the matching entry sources. The test checks the file hash
of each selected module and exercises only the private fixture authority.
A staged pass cannot prove an independent rebuild or public promotion.

For a complete check across forms, portable games and individual listings,
use `ID_LISTING_DEMOS=@catalog node --test test/builtin-catalog-demos.test.mjs`.
For four Fleet jobs, select `@catalog:0/4` through `@catalog:3/4` on the
same revision and stage. The check sorts all executable IDs, excludes
services and assigns each ID to exactly one job. It refuses a missing
preview or a different staged roster before splitting the work. This
includes the Notes Wall tutorial in its actual source directory. Set the
directory and its digest together, or omit both for local builds. Each job
checks the bytes it selects. A complete result needs all jobs. The
existing `all` selection still checks just the individual listings.

### Measure paired demo openings

In the private Fleet exercise, set `ID_DEMO_PROFILE=1` alongside
`ID_GAME_DEMOS` or `ID_LISTING_DEMOS` to profile the selected guests.
For example, run `ID_DEMO_PROFILE=1 ID_GAME_DEMOS=reversi node --test test/builtin-game-demos.test.mjs`.
Selected form demos already include these measurements.

Each guest contributes one empty-cache and one warm-cache opening of
the same signed release. The report rejects missing or duplicate samples
and checks the build, variant and offline demo on both openings. It
reports separate cold and warm distributions for transfer, boot,
worker startup, first view, run, reload and replay. Each metric has its
own sample count. A warm fetch has no timing sample. A null percentile
means there are too few observations. These fixture measurements cover
the verified boot payload and offline demo only. They collect no live
traffic and do not measure browser frame rate.
