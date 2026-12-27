# Private run measurements

The host derives an opaque 256-bit partition from the authenticated principal
and the admitted release scope. Use a separate SQLite Durable Object for
each partition. The host supplies only an approved app identifier, build
digest, dependency and settings digest, measured cache class and budget
source. Keep the namespace, raw credentials and access decisions outside
guest code. Never accept a scope, grant, budget or timestamp from an app.

Use `runMeterStore({ storage, scope, tags, allowed })` inside that object.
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

Every valid sample is stored at full precision. The default window is 15
minutes with 512 receipts and 4,096 frame intervals. Hard limits are one day,
4,096 receipts and 65,536 intervals. Windows exclude their lower bound.
Server receipt time timestamps a frame batch. Loss counts refer to runs and
individual intervals, including intervals in rejected batches. A capacity
eviction inside the requested window flags the result as truncated. A lost
write may itself be impossible to record during storage failure.

Each read or write expires old rows. In an idle partition the host must
also schedule an alarm after the first write and use `prune()` to rearm it
until the partition is empty. This adapter does not register a public route,
create a namespace, enable a production collector or export any data.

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
