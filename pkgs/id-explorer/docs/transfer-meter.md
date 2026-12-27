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
- Network pairs bytes per millisecond with round-trip milliseconds.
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
and compression sample. Other series use controlled observations.

For strategy replay, keep the separately authorized policy record pinned by
its version. The decision includes the indices covered by a reusable bundle,
so a remaining individual request can be costed from the same inputs without
revealing object names. A fully held set records a zero-byte decision. The
completed flag distinguishes interrupted transfers from successful deliveries.
The tests exercise batch delivery inside workerd, retrieve the redacted record
in a new call and replay against both matching and changed policies.
