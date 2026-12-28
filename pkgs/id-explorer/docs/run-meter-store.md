# Private run measurements

The host derives an opaque 256-bit partition from the authenticated principal
and the admitted release scope. Use a separate SQLite Durable Object for
each partition. The host supplies only an approved app identifier, build
digest, dependency and settings digest, measured cache class and budget
source. Keep the namespace, raw credentials and access decisions outside
guest code. Never accept a scope, grant, budget or timestamp from an app.

Use `durableRunMeter(ctx, { scope, tags, allowed })` from
`src/durable-run-meter.mjs` inside that object. Await its write callbacks.
The lower-level synchronous store alone only expires rows on access.
The host checks `allowed(action, scope, tags)` against its current policy.
Only a writer can initialize the scope. Changing the scope or retention
policy requires a different partition. Reopening an actor preserves the
original policy, the latest clock reading and loss counters.

| Grant       | Available operation                                                                                          |
| ----------- | ------------------------------------------------------------------------------------------------------------ |
| `write`     | Deliver a host receipt via `observe`, or send intervals in ms through `frame` or `frames` (1–256 per batch). |
| `aggregate` | Read the existing dashboard report for this scope. It contains no trace identifiers or individual samples.   |
| `receipts`  | Inspect this principal's redacted receipts, trace context and intervals.                                     |
| `prune`     | Expire old rows and get the next expiry in epoch ms, or null for an empty partition.                         |

Pass only the observation callback to the isolated runner. Schedule delivery
through the trusted host. Check the boolean write result separately. A lost
receipt never changes the runner's decision. Never include paths, free text,
arguments, payloads, identity labels or trace baggage.

The collector and dashboard share a fixed set of outcomes. A rejected
limit still counts under a valid budget source. An invalid source cannot
supply a receipt. Unknown reasons never enter the report. The dashboard
displays only the corresponding host labels.

Every valid sample is stored at full precision. The default window is 15
minutes with 512 receipts and 4,096 frame intervals. Hard limits are one day,
4,096 receipts and 65,536 intervals. Windows exclude their lower bound.
Server receipt time timestamps a frame batch. Loss counts refer to runs and
individual intervals, including intervals in rejected batches. A capacity
eviction inside the requested window flags the result as truncated. A lost
write may itself be impossible to record during storage failure.

The object owns its single alarm. Include this handler in the same class.

```js
async alarm() {
  await runMeterAlarm(this.ctx);
}
```

Each write arms the earliest deadline before committing a sample. A burst
cannot postpone that deadline. If scheduling fails the write returns false.
The alarm reopens the original policy for pruning only, deletes expired rows
and rearms for any survivors. When adopting an older partition, invoke
`runMeterAlarm(ctx)` once on activation to cover previously idle rows.
Reads keep filtering by the current clock even if alarm delivery is late.
This adapter registers no public route and does not enable a production collector.

## Linked stages

One host can join a browser startup, an isolated run, a server request
and a graph or peer call. Create the trace in the trusted host with
`newRunSpan()`. Use `measureRunStage` around each asynchronous operation.
The callback receives the child context. Give an isolated worker receipt
its own child through `observe(receipt, { trace: newRunSpan(parent) })`.
Keep the guest outside the measurement API.

Use `runTraceParent` for the sampled version-00 header. The receiver
must already know the expected correlation from the authorized session.
`matchRunParent` checks that binding. If the binding is unavailable, skip
the linkage or start a separate trace. Never authorize a call from its
trace, or propagate arbitrary headers, URLs, SQL or baggage.

The collector gives each admitted source a separate `writer` callback.
It pins the component and opaque deployment and instance digests from
host policy. Both write and span grants are checked on each observation.
The host limits the number of origins. Query labels are a fixed set of
operation classes. The source clock measures elapsed milliseconds.
Ingestion time uses the collector clock. Nested durations and byte counts
can overlap and must be compared by stage, never added across layers.

A receipts grant permits `spans(windowMs)`. An aggregate grant permits
`stages(windowMs, filter)` for this partition. Filters select an approved
component, stage, query class, instance or deployment. Results group only
by component and stage and omit trace, deployment and instance IDs.
Distributions follow the dashboard's minimum sample rules. The newest
4,096 spans have independent capacity, loss counters and the same expiry
as the run window. No cross-user directory or external exporter is used.

With the same aggregate grant, `views(windowMs, sites)` computes app,
deployment, instance and fixed query class summaries from one snapshot.
Pass at most 16 distinct `{ deployment, instance }` pairs. Each deployment
summary covers exactly the instances shown for that deployment. The app
and query summaries retain historical samples, including retired sites.

When the trusted host tracks assignments, set the `activeSites` option on
the meter and call `views(windowMs)` without a list. The synchronous
callback receives `(scope, tags, through)` after aggregate authorization.
Read the host's authorized assignment snapshot at this cutoff. Throw if
it is unavailable. The aggregate grant is rechecked after collection.
A caller cannot substitute a different roster.

A static assignment uses the pair alone. For recyclable pairs include
both `admittedAt` and `expiresAt` in collector clock milliseconds.
At the snapshot cutoff, admission is inclusive and expiry exclusive.
A fresh admission excludes earlier samples on the same pair. Each pair
may appear once. Filtering and ordinal assignment happen before any data
leaves the actor. Ordinals apply only to this snapshot.
The response omits digests, individual spans and trace context.
Each distribution uses the original samples. The scope remains a single
authorized principal, release, variant, cache class and budget source.

Use [measurePeerSync](../player/run-peer-sync.mjs) at the receiving host
with the existing partial sync options. Give the wrapper a trusted peer
writer as `observe`, a received `header` and the `expected` parent from
the authorized session. A missing or mismatched parent starts an unrelated
trace. The wrapper preserves the sync authorization, byte budget and errors.
Each completed sync counts pull calls, actual metadata and payload bytes,
and the number and size of verified chunks reused locally. This excludes
transport framing. Failed syncs omit the counters because a reserved pull
can exceed the bytes that actually arrived.

## Active private backend instances

For a host with private backend custody, opt in per installed slot with
the `metering` option on `hostedWorld`. The host pins `scope`, `tags`,
the slot name as `slot`, the manifest `version` and `artifact`, and two
opaque 256-bit digests as `deployment` and `instance`. Assign a fresh
instance digest when replacing a slot or its storage. Only an authorized
host can supply the optional trace `parent`. Keep all of these options,
the slot roster and the delivery callback outside the player protocol.

Both the world authority and the capacity pool require the `meter` grant.
The host's `send(site, sample)` schedules delivery to the matching private
collector and handles any asynchronous work using its runtime's lifetime
mechanism. Give the collector an independently authenticated source and
recheck its write and span permissions. Never expose the callback or accept
source fields from the guest. Do not share the backend scheduler's alarm
with the durable collector.

For a synchronous host snapshot, use the already admitted world handles
for this principal and release. Supply the following callback on the
meter. The clock must agree with the backend clock.

```js
const activeSites = (scope, tags, through) => worlds.map((world) => world.activeSite(scope, tags, through)).filter(Boolean);
```

For separate actors, the host must obtain an authorized assignment
snapshot at the requested cutoff. An unavailable or stale roster fails
the read. Paused and revoked assignments disappear from both active
levels. Resuming or installing a new world generation starts a new
instance series, even if the clock has not advanced. A pool pressure
pause hides the same generation until capacity recovery. Historical
samples remain in the app summary until expiry.

A `server` / `turn` span counts one committed executor invocation,
including a catch-up chunk. Elapsed time is the executor's receipt
time in milliseconds. For a remote placement, transferred bytes count
the actual request and response bodies on the private service binding.
Local invocations omit this counter. The authority check runs before
execution and again after checkpoint commit. Failed, duplicated or
uncommitted calls add no successful turn. The capacity ledger remains
authoritative for all charges, including interrupted work.

### Private service bindings between actors

Use the adapters in [backend/roster.mjs](../src/backend/roster.mjs)
when the backend authorities and collector have separate SQLite stores.
Keep the Fetcher bindings private to the trusted hosts. No public worker
route or guest request selects an authority, a slot or a cutoff.

On each backend host, configure
`serveWorldRoster({ scope, tags, id, worlds, authenticate, allowed })`.
Give it a fixed ordered list of admitted world handles. Authenticate the
calling service using the trusted binding context. Check the current
roster grant through `allowed(id, scope, tags, through)` on each host.
Use a distinct opaque 256-bit assignment ID per authority and rotate
it whenever the assignment or its order changes. The request digest
and nonce bind a response to a read. Neither conveys permission.

On the collector, configure the matching grant and bind one source per
authority. Each source supplies the expected deployment digest for each
slot in the same order. Several slots can share a deployment.

```js
const activeSites = privateWorldRoster({
  scope,
  tags,
  sources: [{ id, binding, deployments }],
  allowed,
  signal,
});
const meter = durableRunMeter(ctx, { scope, tags, allowed: meterAllowed, activeSites });
const report = await meter.views(windowMs);
```

The collector snapshots its window before starting parallel reads. It
sends only an assignment digest, a fresh nonce and the collector cutoff.
Each authority resolves its slots at that cutoff and returns one opaque
deployment and instance pair per active slot, or null for an inactive
slot. Across all authorities the maximum is 16 slots. The collector uses
the configured order even if the responses arrive in a different order.

Caller cancellation, an unavailable authority, a stale cutoff, an
unexpected deployment, a duplicate pair or a missing slot fails the whole
read. The default timeout is 1,500 ms and the maximum is 10,000 ms.
No previous roster is cached. The collector verifies access and retention
again before returning aggregates. Local SQLite transactions never wait
on a network reply. A host using the original synchronous roster still
gets a synchronous result.
