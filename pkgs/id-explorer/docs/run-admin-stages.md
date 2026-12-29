# Private administrative stage summaries

[adminStages](../src/run-admin-stages.mjs) computes one authorized
summary across a fixed set of SQLite actors. It installs no route,
directory, credentials or default permissions. Existing user dashboards
stay single-principal. Production access decisions remain with the host.

## Policy and access

The trusted service pins all of the following before it issues a reader.

- Use one app, immutable build, variant, budget source and cache class.
- Select two to eight distinct principal partitions for those exact tags.
  Derive each scope from the authenticated principal and release. Never
  count two devices or sessions of one person as distinct principals.
- Fix the time window and any deployment, instance, component, stage or
  query filter. An instance needs a deployment. An empty filter covers
  every stage of the app within those release tags.
- Supply the administrator's access signal and a synchronous policy
  callback. It must return exactly true for both the administrator and
  every contributor before collection and immediately before delivery.
  Check current authority, including withdrawal. The requested cutoff
  describes the measurements and cannot prove a grant is current.

Configure each collector only inside an authenticated service call.
The [run meter](run-meter-store.md) requires both its aggregate grant
and an explicit `allowContribution(scope, plan, through)` callback.
Omitting the callback removes the contribution method. The callback
must authorize this service, membership list, release, selection and
window. It runs before and after taking a snapshot.

The private service binds each source's `contribute` to its own meter
through a trusted channel. The channel carries opaque scope and policy
bindings plus independent sorted values for each counter and duration.
These values are sensitive. Never expose that method, its results or
the scope list to clients, including an administrator's browser. Give
the administrative view only the final report.

```js
const report = adminStages({
  tags,
  sources,
  filter: { deployment, instance, query: "pull" },
  windowMs: 300_000,
  signal: lease.signal,
  allowed(action, plan, through, scope) {
    return action === "administrator" ? policy.mayRead(plan, through) : action === "contribute" && policy.mayInclude(scope, plan, through);
  },
});
const summary = await report();
```

Use fixed, authorized comparisons. Repeated queries over varying groups
or windows can allow inference by subtraction. The service must enforce
the approved membership, cadence and withdrawal policy. The helper
provides no anonymity guarantee or authority to activate a live service.

## Interpreting a report

Each call pins a common ingestion cutoff. Every actor must retain the
entire requested window through delivery. Leave enough retention for
inter-actor latency. The lower bound is exclusive, the upper inclusive.
An actor failure, wrong scope, stale window or revoked grant fails the
whole comparison. The abort signal also releases a waiting reader.

Only component and stage pairs present in every partition appear.
A counter requires observations in every partition. Missing counters
have zero samples and a null total. Overflow has a null total with
positive samples. The reported count covers visible stages. A failure
still contributes elapsed time. Exact nearest ranks use the combined
samples and require 2, 10 and 100 observations for p50, p90 and p99.
The `incomplete` flag conservatively indicates an overwritten span in
any actor's retention window or a recorded lifetime drop.

Read the result in memory. It contains the fixed release tags, bounds,
visible count, loss flag, fixed stage labels, failure counts, distributions
and totals. It omits membership, trace IDs, site IDs, event timestamps
and individual observations. No administrative copy is stored.

## Fleet verification

From `pkgs/id-explorer` run the focused tests on Fleet.

```sh
node --test test/run-admin-stages.test.mjs test/run-metering.test.mjs
```

Two independent workerd SQLite actors supply observed data. The tests
exercise private grants, redaction, exact window edges and selected
sites. Uneven populations test exact ranks, missing counters and overflow.
Separate negative cases cover scope substitution, actor failure, stalled
collection, stale retention and withdrawal.
