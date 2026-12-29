# Fleet scheduler: optimistic commits and conflict fraction, measured against Omega

Issue: #25754 (refs #21513, #18437, #20785). Kind: design note.

## Intent

#25754 asks for a design note that applies Omega (Schwarzkopf et al., EuroSys 2013) to our shared-state schedulers. It covers three things: separating batch work from low-latency work, incremental optimistic commits, and conflict-fraction telemetry.

The Drive source supplement named in the issue is not in this repository. This note works from the Omega paper and from the code on `main` at the time of writing.

**Verified when:**

- Each Omega mechanism below is matched to the fleet code that does the same job, or marked absent, with a file reference.
- The proposed telemetry slice is concrete enough to implement and test without further design.

A reviewer checks the citations against `main`. This note changes no behaviour.

## 1. Omega, in the parts that matter here

- **Shared state, optimistic concurrency.** Every scheduler sees the whole cell state and makes decisions against its own copy. It then commits a transaction against the shared state. A commit fails if another scheduler changed what this one decided on, and the loser retries with fresh state.
- **Separate schedulers per workload.** Batch jobs and long-running services use separate schedulers with different policies and decision times. A slow service decision does not hold up a fast batch decision, because neither holds a lock.
- **Incremental commits.** A transaction that places many tasks can commit the ones that do not conflict and retry only the ones that do. The alternative is all-or-nothing ("gang") commits, which Omega found too costly at high conflict rates.
- **Fine-grained conflict detection.** Conflicts are detected per machine, using sequence numbers, not per cell. Two schedulers touching different machines never conflict. Detection can be stricter, so that any change to the machine counts, or looser, so that only overcommitting the resource counts.
- **Conflict fraction is the health signal.** This is the share of transactions that had to retry. Omega shows it is what limits scaling: when conflict fraction rises, scheduler busyness and wasted work rise with it, well before any lock would have been the bottleneck.

## 2. The fleet's equivalents

The fleet queue (`pkgs/fleet/crates/fleet-queue/src/turso_queue/`) and the placement coordinator already follow Omega's shape. Shared state lives in one libSQL primary, and every decision commits as one conditional `UPDATE`. Whether the affected-row count is zero decides the winner (`placement_coord.rs`, module docs). Nothing holds a lock across a decision.

| Omega mechanism                 | Fleet equivalent                                                                                                                                                                                                                                | Where                                                                                                                        |
| ------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------- |
| Optimistic commit with retry    | The pick reads one candidate id, then claims it with a conditional `UPDATE` by id that re-checks the full pick predicate. Zero affected rows means the race was lost, and the loop picks again.                                                 | `lifecycle.rs` (pick loop, around lines 628 to 708); `claim.rs` `claim_update_sql` (around line 2005)                        |
| Fine-grained conflict detection | Conflicts are per task row (the `WHERE id = ?` plus predicate re-check) and per owner slot row in placement. Two claimers taking different rows never conflict.                                                                                 | `claim.rs` `claim_update_sql`; `placement_coord.rs` (reserve, around line 338)                                               |
| Separate workloads              | Streams and queues are scoped by the claim's `scope` (queue, filter, requirements). Handoff picks use their own predicate and bypass the bundle cap. Capacity parks have a budget bypass. There is no latency class with its own decision path. | `claim.rs` `default_pick_predicate` and `handoff_pick_predicate` (around lines 2086 to 2101); `lifecycle.rs` bundle cap gate |
| Incremental commits             | A launch claims up to `BUNDLE_CLAIM_CAP` (10) tasks, one transaction per task. A lost race costs one row, never the whole bundle.                                                                                                               | `lib.rs` line 49; `lifecycle.rs`                                                                                             |
| Separate retry budgets          | Race losses and quarantines have separate budgets (#9609): 32 race losses per call, and `MAX_CLAIM_QUARANTINES_PER_CALL` (512) quarantines.                                                                                                     | `lifecycle.rs` (pick loop; constant around line 869)                                                                         |
| Conflict-fraction telemetry     | **Absent.** Lost races are deliberately event-free ("ordinary contention, re-picked in the same call", `claim.rs` around line 1500). The count lives in a local `skipped` variable and is dropped when the call returns.                        | `lifecycle.rs` pick loop                                                                                                     |

## 3. Two findings

### 3.1 Every claimer races for the same row

The pick query orders by `(priority IS NULL), priority ASC, created_at ASC LIMIT 1`. So every concurrent claimer in the same scope selects the same head row. With N lanes claiming at once, one wins and N − 1 lose and pick again, and the next round repeats this on the new head. Total wasted commits grow roughly with N², while useful claims grow with N.

Omega avoided this because its schedulers mostly chose different machines. Our pick has no source of divergence at all.

### 3.2 Running out of the race budget looks like an empty queue

After 32 lost races the pick returns `Ok(None)`. `verb_claim` then answers with `row: null`, plus the #8154 counts of queued, at-cap, not-yet-due and parked-due rows. A client that reads only `row` sees "nothing to claim" while claimable rows exist. The counts let a careful reader infer contention (queued > 0 but no row), but the response never says that is what happened.

## 4. Proposed slice: measure before changing the pick

Omega's lesson is to watch conflict fraction before changing the algorithm, so the first slice is telemetry only.

1. **`race_losses` on every claim response.** Return the count of race losses in the response, whether or not a row was claimed.
2. **Name budget exhaustion.** When the race budget runs out, set `outcome: "contention_exhausted"` next to `row: null`. A client can then retry after a short jitter instead of reporting an empty queue.
3. **One aggregate event per sweep, not per loss.** `coordinator_sweep` already runs periodically. It should record a `claim_contention` event with total claims, total race losses and the resulting conflict fraction (losses ÷ (claims + losses)) for the interval. This keeps the "no event per lost race" rule from #6985.
4. **Tests at the queue layer.** Use the existing in-memory Hrana double (`hrana_double.rs`). Interleave two claimers on a one-row queue and assert the loser's response carries `race_losses ≥ 1`. Force 32 losses and assert `contention_exhausted`. Run one sweep and assert a `claim_contention` event with the expected fraction.

Only if the measured fraction is material should the pick change. The Omega-consistent fix would be to read the top K eligible ids (K about 2 × concurrent claimers) and start each claimer at a different offset into that list. The offset would come from a hash of the claim session, so lanes spread across rows while priority order is kept within the window. That change needs its own record, because it relaxes strict head-of-queue order.

## 5. Out of scope

- **A latency class with its own decision path.** Omega's batch and service split pays off when decision times differ by orders of magnitude. Fleet claims are all short SQL transactions, so there is no evidence yet that a slow class blocks a fast one.
- **Gang claims.** Nothing in the fleet needs several tasks to be claimed atomically together. The bundle model is already incremental.
