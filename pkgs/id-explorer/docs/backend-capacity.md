# Private backend capacity

`backendCapacity` is the operator's SQLite coordinator for #32514. Bind one
authority to a capacity pool, including every edge and operator-managed
host that can run the same backend. The caller is a trusted host adapter.
There is no public route, graph writer, app lookup or deployment binding.

## Admission and demand

The operator pins the complete roster of backend, shard, host and instance
IDs, the #32474 run scope per instance, four per-turn ceilings, pooled
limits, soft budgets, and window lengths. The policy survives actor restart.
A different policy is rejected. Changing the roster requires a coordinated
drain and policy migration that preserves in-flight work. Creating a second
coordinator for the same capacity would violate the contract.

1. A host publishes at most one forecast per slot with `demand`. Replacing
   the forecast prevents retries from multiplying demand. Use zero to
   withdraw it. Forecasts expire at the next accounting window.
2. Before a turn, `reserve` claims a positive maximum for every dimension
   against the next per-instance sequence. Enforce those same or stricter
   limits at the sandbox and host. A rejected reservation cannot run.
3. After the worker stops, `settle` validates the #32474 observation against
   the reservation. A complete observation refunds unused service. A lost
   or interrupted worker costs its full reservation. Reconcile any
   outstanding sequence before restarting work. Never clear a reservation
   while its worker can still run.
4. Fuel, elapsed milliseconds rounded up and transferred bytes are summed
   per window. Memory is charged conservatively as the sum of per-turn peak
   bytes. Resident world memory and local concurrent limits still need the
   host's hard enforcement under #22209 and #7574. In-flight reservations
   stay charged across window boundaries.

A soft overage alone never stops a turn. When projected demand would exceed
a physical limit, first select the largest relative resource pressure.
Pause the backend with the largest excess in that metric. Break ties by
requested service and then backend ID. If no backend exceeds its soft
budget, physical capacity still wins. Recompute after removing only that
backend's future demand. Preserve earlier usage, checkpoint and drain any
in-flight turn. The last 128 transitions include metric, excess and a
generation. A trusted resume must present the current generation, wait for
drain and recheck capacity. Resume does not restore a world by itself.

## Activity and privacy

Only an authenticated host can map a player to a pool-private, opaque
identifier. Repeated pulses in one lease across all shards and hosts count
once. The configured player cap bounds the active set and 256 intervals
bound a recent window. No credit accrues beyond the end of an observed
lease. Distinct recent players, concurrent leases and full player-windows
of aggregate time each add one configured increment, capped at the hard
budget. These weights are a private initial policy. They set no commercial
entitlement. Payment options remain with #32524.

`report` requires separate aggregate authority. It omits player identities,
connections, host IDs and shard IDs. Only the operator stores pulse times
and opaque keys, pruning after the window and last lease on the next
request. No network or country diversity input is enabled. The coordinator
accepts no raw connection address. A public or peer connection itself can
reveal a network endpoint, so this makes no anonymity promise.

The independent P2 website and APK binding in `country.mjs` requires a
purpose, approved current review tied to the active account, surface and
artifact, and a successful audit for every access. Only a coarse declared
or estimated country code can return. No guest or production app uses it.

Run the isolated tests from `pkgs/id-explorer` with Node 24 and the package
dependencies installed.

```sh
node --experimental-transform-types --test test/backend-*.test.mjs
```
