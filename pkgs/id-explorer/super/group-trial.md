# Super movement commit experiment

In the paired local workerd runs, 96 movers produced 145,920 peer receipts in either mode. The number of WebSocket motion messages fell from 145,920 to 3,071 with fanout batching. Median acknowledgment time fell from 232.164 to 34.572 ms. P95 fell from 365.149 to 200.374 ms. The exceedance count fell from 16 to one out of 16 bursts. One synchronized burst contains 6.25% of samples, enough to dominate p95. A scheduler stall is possible and the measurements do not isolate SQLite time.

The next experiment addresses the two SQLite operations and one transaction per movement before acknowledgment. Distinct movers negotiate both batch and commit capabilities. Up to 16 accepted traces wait for a 2 ms timer, a second update by the same sender, or an ordering barrier. One multi-row insert appends every event and a second updates every anchor in the same transaction. At full packing, 96 movers need six transactions instead of 96. Slow writers can incur the timer delay with no grouping benefit. This change leaves browser defaults unchanged.

From pkgs/id-explorer, use the existing room benchmark environment.

```sh
node --test super/world.test.mjs
node super/measure-room.mjs > control.json
node super/measure-room.mjs --group > treatment.json
```

Repeat in reverse order on the same runner. Require identical delivery and acknowledgment counts, preserved correction and capacity tests, and no increase in missed burst budgets. Look for repeatable reductions in median and p95 acknowledgment time. Check the single-mover latency penalty at all three sizes. Retain the existing per-move commits if group delay outweighs the gains. A browser rollout would require explicit hello negotiation and a separate reconnect, process-failure and hibernation test.
