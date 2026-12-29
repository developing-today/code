# Private run metrics

A trusted top-level host can mount the [dashboard](../player/run-dashboard.mjs)
in a dedicated region and load [its stylesheet](../player/run-dashboard.css).
The module registers no route, sends no requests and does not run guest code.
Keep the region outside any guest surface.

Create separate [meters](../player/run-metering.mjs) for one authorized
principal, immutable release, budget source and demonstration script.
Derive each variant from the trusted admission and settings using
`demoMeterScope`. Keep cold, warm, partial and unknown cache states separate. Pass
only the corresponding aggregate `report` handles to the dashboard.

```js
const clear = showRunDashboard(region, {
  appId,
  buildSha256,
  source,
  windowMs: 600_000,
  signal: access.signal,
  variants: [
    {
      variantHash,
      cold: coldMeter.report,
      warm: warmMeter.report,
      views: { cold: (ms) => coldMeter.views(ms, sites) },
    },
    { variantHash: otherHash, unknown: otherMeter.report },
  ],
});
```

The host owns authorization. Never mix users, even for matching release
tags. Abort the access signal when authorization changes or the principal
signs out, then discard the meters. Call `clear()` to unmount. Replacing
a dashboard retires its old controls and cleanup handle. A scope mismatch
or a failed report clears the comparison and displays a generic failure.

## Signed boot and demo measurements

For a [signed pack](release-sizes.md#signed-boot-and-demo-session), create
one `releaseSessionMeter` from `src/release-session.mjs` per authenticated
principal, authorized demo descriptor, immutable release and budget.
Use the same meter across independent opens of that release. Keep the
meter and the access signal in the trusted host.

```js
const sessionMeter = releaseSessionMeter({
  record,
  budget,
  demo,
  signal: access.signal,
  allowed,
  document,
  publish,
  publishFrames,
});
const { appId, buildSha256 } = demoMeterScope(record);
const clear = showRunDashboard(region, {
  appId,
  buildSha256,
  source: budget.source,
  signal: access.signal,
  windowMs: 900_000,
  variants: [sessionMeter],
});
await showSourceListing(listing, query, {
  ...host,
  sessionMeter,
  observeReleaseSession() {
    clear.refresh();
  },
});
```

Use the admitted record, independently selected demo ID, existing
`bootReader` and the same budget as the host. If the host pins settings,
supply the same `settingsHash`. The synchronous `allowed(action, tags)`
must approve each `write` or `aggregate`. On withdrawal, abort the access
signal to discard samples, stop frame callbacks and remove the view.
The optional publishing callbacks receive `(tags, sample, signal)` or
`(tags, intervals, signal)`. Use the [private collector](run-meter-store.md)
in the matching authorized partition with the listing and write grants.
The collector assigns its own clock. Browser telemetry is never authority
for a resource charge, grant or host decision.

An opening contributes its first verified demo once. The three worker
receipts correspond to the original run, saved-state reload and replay.
Only the original run carries the boot requests, bytes and cache counts.
The dashboard separates partial hits from cold and warm openings.
**Signed boot** includes inventory lookup and verification. **Pack checks**
covers extraction and verification of fetched members. **Verification**
covers worker verification. These intervals can overlap. A fully cached
opening reports zero transferred bytes and no fetch duration.

Pass the trusted page's `document` to observe consecutive visible frame
callbacks during the selected demo attempt. Hidden and idle gaps are
excluded. Attempts may produce intervals even if verification subsequently
fails. They cannot produce successful run receipts. FPS describes browser
frame cadence during the operation. First interactive remains missing for
an offline demo that never enabled input.

The Fleet proof in `test/boot-listing-browser.mjs` exercises cold, warm
and partial inventories with the staged Checklist and Brotli decoder.
It compares actual response lengths, local measurements, the rendered
dashboard and a separately reopened SQLite meter for each cache class.

## Reading the tables

Refresh takes a new snapshot of each meter. The sample window must fit
inside every meter's retention period. Reports share a duration and have
individual ingestion cutoffs. The selected group's UTC bounds exclude the
start and include the end. The comparison always covers all passes. Select
a variant, cache state and demo pass to inspect its distributions, totals,
outcomes and refusal reasons.

Each row shows its own sample count. Missing means there was no observation.
Too few means the meter has fewer than 2, 10 or 100 observations for p50,
p90 or p99 respectively. Overflow means the total exceeds the safe integer
range. A measured zero remains zero. Partial worker counters stay out of
percentiles. Completed stages and the parent's elapsed time still count.
The view reports overwritten windows and lifetime observation losses.

Stage intervals can overlap. A guest view does not establish when the
host enabled interaction. Frame intervals belong to the entire meter
window, so individual passes omit frame metrics. Transfer counters need
explicit host observations. Resource units and clocks follow the
[run-meter contract](roc-build-evidence.md#measuring-isolated-runs).

The optional `views` handles read aggregate stage reports from a private
[SQLite meter](run-meter-store.md). The authorized host supplies a stable
list of active sites. Each site contains a deployment and instance digest.
Site numbers refer to positions in this list. Deployment numbers follow
first appearance. These numbers have meaning only within this comparison.

Choose **All runs** to inspect the linked stages. **All sites** covers
the app, build, variant, cache class and budget source in this principal's
partition. Select a deployment, instance or query class to narrow the
table. The stage snapshot has its own displayed time bounds and loss
counters. A failed stage contributes to elapsed time and the failure
count. Bytes and requests only include explicit observations.

Use **Transfer measure** under **Stage costs** to compare requests,
transferred bytes, cache hits or bytes from cache across the selected
components and stages. Each row shows the total, observation count and
p50, p90 and p99 for that counter. A span without a reported counter
contributes to elapsed time only. A reported zero counts as a sample.
Switching site or query updates both tables together.

## Fleet verification

From `pkgs/id-explorer`, run with the staged Checklist player and Chromium.

```sh
node --test test/run-metering.test.mjs
ID_OWNED_PLAYER=/tmp/owned-32438 node test/run-dashboard-browser.mjs
```

The Chromium proof checks the catalog pin, one uncompressed module body
download, an explicit in-memory cache hit, six isolated demo passes and an
output-limit refusal. It samples browser animation intervals around the
demo. The host never renders the guest view in this probe, so interactive
time remains missing. A separate control variant exercises exact ranks,
truncation and loss counters. The proof also checks mobile overflow,
keyboard refresh, hidden private inputs, scope mismatches and withdrawal.
Without `ID_OWNED_PLAYER` it exercises the import-free ABI fixture instead.

The same browser check links a cold launch to the private server's
verified graph batch. A single sampled trace connects the browser,
app host, server, graph and a second Chromium tab to three worker receipts.
The second tab pulls the captured demo over a private BroadcastChannel.
The test compares the sender's three frame lengths with the receiver's
verified manifest, group and payload. The browser checks
a new [SQLite meter](run-meter-store.md) handle's aggregate report.
The test keeps transfer layers separate. Graph protocol bytes include
framing. The browser receives only the verified module payload.

## Graph transfer measurements

A trusted host may supply a `tuning` reader for an existing variant and
cache class. Give its dedicated [transfer meter](transfer-meter.md) a
synchronous `tagsFor(scope)` lookup into the host's authenticated,
immutable assignment. Return the approved tags for this partition. If a
run meter is connected, its tags must agree. Throw for an unassigned,
expired or mismatched partition.
Keep the assignment independent of the request and local to the service.

For an in-process reader, add `tuning: { cold: transfer.overview }` to
the matching variant. Across an actor boundary collect the approved
snapshot on the server first, then pass a synchronous handle to that
snapshot for its approved window. Refresh snapshots through authenticated
host calls. Abort the dashboard lease immediately on loss of access.
The host must retire a stale handle even when the window has yet to expire.

A variant can supply only `tuning` or `views`, including the unknown cache
class. Its run comparison cells remain missing. Select **All runs** to
see the independently authorized tables. Selecting a particular demo pass
hides them because they summarize the entire window.

The **Assembly by server load** table groups observed bundle assembly
times by ten percentage points of load. Each occupied group shows p50,
p90 and p99 for input bytes and elapsed milliseconds over the same
observations. Compare these distributions before attributing a change
in cost to load.

The **Graph transfers** section appears under **All runs**. Each read
covers a single ingestion window in the transfer actor. Its bounds can
differ from the run and span cutoffs. The summary uses every retained
observation in the window, including rows after the first report page.
Counters on different layers can overlap. Missing rates have no positive
denominator. Overflow hides an unsafe total. Overwritten and dropped counts
cover this meter's lifetime and can reflect losses before this window.
No individual decisions, bundle hashes or network addresses are needed.
