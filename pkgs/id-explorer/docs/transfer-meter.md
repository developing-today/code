# Transfer observations

The trusted host constructs a [transfer meter](../src/transfer-meter.mjs)
on a dedicated SQLite Durable Object for one principal, release and variant.
Use the host's opaque partition digest as scope. Never reuse a partition
across accounts. No route, binding, external exporter or guest access is
enabled. The host supplies synchronous authorization checks for writing,
reading the tuning series and reading decision details. Expose decision
details only to an authorized operator or the principal they concern.
Only allowlisted public bundle digests identify edge series. Recheck that
allowlist at read time.

On the dedicated object, await `durableTransferMeter(ctx, options)` from
`src/durable-transfer-meter.mjs` and use `async alarm() { await transferMeterAlarm(this.ctx); }`.
Only an authorized writer may initialize a new partition or adopt a legacy
log. For migration supply the legacy host's original retention and capacity.
Both settings are then pinned. Use a new partition to change them.

Await `observe` after measuring the operation.
It returns false on storage failure or rejected input. Never use telemetry
to authorize a transfer, decide if a byte budget was respected, or initiate
a retry. Maintain enforcement counters independently.

The default window contains up to 1,024 observations over the last 24 hours.
Readers and writers prune on access. The dedicated actor also schedules
the earliest expiry before writing, so idle partitions delete expired rows.
The maintenance callback has only the prune permission. The lower-level
synchronous meter is for callers that manage their own cleanup. Report pages
contain 32 observations by default, up to 64. Pass the returned cursor as
after until more is false. The counters for overwritten and dropped
observations are cumulative. If storage is down, even recording a loss
may fail.

The seven series retain the following units.

- Assembly pairs load fraction and custom input bytes with measured milliseconds.
- Edge entries give hit counts, observations and rates per public bundle per page.
- Compression reports packed over original bytes per codec and media class.
- Network pairs framed bytes per millisecond of body read wait with
  elapsed milliseconds from request dispatch to response headers.
- Waste reports unused bytes over actual reusable payload bytes.
- Bloom reports confirmed false hits over known absent probes. Evictions
  and corrupt local entries alone do not establish a false hit.
- Diff reports transferred chunk bytes over the whole object size.

Combine counts before computing rates across pages. A zero denominator is
missing. Decisions separately retain the effective policy digest, numeric
cost inputs, selected strategy and estimated and actual bytes. The stored
miss vector consists of sizes and compression estimates in matching order.
No names, paths, caller IDs or request bodies are included.

Run the SQLite and access fixtures on Fleet from pkgs/id-explorer with
`node --test test/transfer-meter.test.mjs`. They run the code on workerd
with a test-only adapter. The bundle encoder supplies a measured assembly
and compression sample. The delivery fixture verifies a real Bloom hit
and miss against SQLite. Additional checks use a local workerd cache
and a loopback HTTP client with a signed bundle and a framed batch.

For strategy replay, keep the separately authorized policy record pinned by
its version. New planner decisions also retain the seven effective settings,
the bounded reason code and the estimated costs in milliseconds for each
available strategy. Unset settings stay null. The reader can compare these
fields with a replay while policy labels and evidence IDs stay private.
Older records omit fields the writer did not supply. The decision includes
the indices covered by a reusable bundle, so a remaining individual request
can be costed from the same inputs without revealing object names. A fully held set records a zero-byte decision. The
completed flag distinguishes interrupted transfers from successful deliveries.
The tests exercise batch delivery inside workerd, retrieve the redacted record
in a new call and replay against both matching and changed policies.

## Reading a dashboard window

Supply `tagsFor(scope)` on the first authorized writer and on every
subsequent writer and reader for a dashboard partition. Use the same
trusted tags as the run collector. For a verified app admission, derive
the app, build and variant with `demoMeterScope(record, settingsHash)`
and include the observed cache class and host budget source. The meter
pins only those five fields alongside the retention and capacity settings.
Samples cannot supply or change that assignment.

Each write and both read paths check the stored assignment. Changing
a build, settings variant, source or cache class requires a separate
partition. A rejected observation never prevents verified delivery.
A partition created without tags, including an existing legacy log,
keeps its scoped report pages and expiry policy. Start a fresh partition
for dashboard measurements. A later lookup cannot attribute earlier
untagged history to an app.

The `meter.overview(windowMs)` reader verifies the aggregate grant and
the exact assignment before and after collection. It scans one SQLite
cursor and retains only the numeric series and bounded groups needed by
the [dashboard](run-dashboard.md). Original event times, identities,
decision records and bundle digests stay in the service.

Load, assembly time, assembly input size, client latency, body read rate
and changed chunk bytes have independent nearest-rank distributions.
The `assemblyByLoad` rows also group measured assembly times and input sizes
by server load. Each populated band spans ten percentage points, including
its lower bound. The last band includes 100%. Each distribution requires
the same minimum sample counts as its window-wide counterpart. The bands
serve reporting only and leave planner thresholds unchanged.
Each ratio combines numerators and denominators over the window before
division. Edge hits include only bundles currently approved for public
reporting. The detailed per-bundle counts and paired load and assembly
observations remain in the separately scoped report pages.

## Measuring Bloom false positives

On the authorized client, build the per-request summary with
`createCacheSummary({ ...authority, held, sets, measureBloom: true })`.
Give the original returned byte array to `deliverTransfer` as `summary`
along with its existing meter. For the standalone `loadBatch` path,
also set `transferMeter` to that principal's scoped write handle. The
upstream still receives just the standard binary summary. No change to
the cache policy, batch journal or wire format is needed.

The creator retains a one-use local inventory snapshot alongside the
original array. Keep that array only for the negotiation. Copying the
array does not copy the snapshot. A transfer cannot reconstruct the
inventory from a filter or classify all cache repairs as false positives.

The observer checks the original scope and current classification.
Every distinct authorized, verified payload absent from the creation
inventory contributes one probe. It contributes a false hit only when
the actual Bloom result was positive. Complete set members, true hits,
later evictions, corruption and repeated aliases do not inflate either
count. A changed or unrecognized summary, an exact list, replay, a
withdrawn grant, an inconsistent response or a sample with no eligible
probes produces no rate. The transfer path stores the two counts beside
the existing redacted decision. Standalone batch delivery emits only
the two counts. A missing collector cannot change verified delivery.

## Measuring public edge hits

A trusted host can pass a read-only Cache API handle and a pinned key
as `candidate.edge = { cache, key }` to `deliverTransfer`. Cache population
and admission stay with the existing host. No fetch, cache write, new
lifetime or public route is implied. A miss is an actual `undefined`
result, followed by verified delivery from the pinned origin. Hits must
pass the same size, index, signature, membership and classification
checks. An invalid entry fails closed. The planner's `edgeHot` prediction
stays independent of the result.

Give the host and the scoped meter the same synchronous `publicBundle`
allowlist. Its argument is the 64 lowercase hex digits of a public
bundle digest. Delivery records only completed transfers whose members
remain public. The meter checks the digest on write and again on read.
An absent allowlist on the delivery host omits the hit series. Keys,
receipts and the contents of the cache never enter telemetry.

## Measuring the client transport

Pass the authorized transfer writer as `networkMeter` to `loadBatch`
or the reconnect host for a remote descriptor batch. Each verified
request, including any exact repair, has its own timing. A replay,
cancelled stream or refused batch produces no network observation.
The scoped writer still controls authorization and retention.

Latency runs from invoking the transport through response headers.
It includes processing while awaiting the response. The rate uses
framed bytes divided by elapsed time awaiting reads that returned
data, excluding local verification, callbacks and cache installs.
These are client measurements of the selected transport. They are
unsuitable as raw link capacity or pure propagation delay. A timer
with no measurable body wait leaves the rate missing. Keep local
in-process simulation separate from network cohorts. Neither rate nor
latency is copied from planning inputs.

## Comparing compression by content

Custom and reusable transfers group decoded members after verification.
Each group records an encoding and two byte counts. The numerator sums
the signed member lengths on the wire. The denominator sums the decoded
member sizes, including repeated members. Exclude the container header.
Keep raw members separate and add byte totals before dividing across
transfers. A group with no original bytes has no ratio.

Text and JSON use the corresponding descriptor formats. Binary members
use bounded header checks for Wasm v1, PNG, JPEG, GIF, WebP, AVIF, FLAC,
WAVE, M4A, AVI and M4V. Unknown headers and opaque records remain in
the other category. These coarse groups are for measurement alone.
They grant no trust, media interpretation or execution rights. No path,
file extension, header bytes or object ID enters the series.
