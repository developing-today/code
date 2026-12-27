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
