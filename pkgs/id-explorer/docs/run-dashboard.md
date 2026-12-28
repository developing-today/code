# Private run metrics

A trusted top-level host can mount the [dashboard](../player/run-dashboard.mjs)
in a dedicated region and load [its stylesheet](../player/run-dashboard.css).
The module registers no route, sends no requests and does not run guest code.
Keep the region outside any guest surface.

Create separate [meters](../player/run-metering.mjs) for one authorized
principal, immutable release, budget source and demonstration script.
Derive each variant from the trusted admission and settings using
`demoMeterScope`. Keep cold, warm and unknown cache states separate. Pass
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
