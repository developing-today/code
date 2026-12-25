# Research Supplement: MapReduce (OSDI 2004) -- Fault Tolerance, Combiners & Backup Tasks

- **Batch**: `21513-b124` (`offset-producer-seat`)
- **Track / Cells**: Track A (`A163`-`A165`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the parallel execution model, local combiner optimization, and straggler-mitigating backup tasks from [MapReduce: Simplified Data Processing on Large Clusters (Dean & Ghemawat, OSDI 2004)](https://research.google/pubs/mapreduce-simplified-data-processing-on-large-clusters/) ([PDF](https://static.googleusercontent.com/media/research.google.com/vi//archive/mapreduce-osdi04.pdf?hl=vi)).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Combiner Functions (Map-Side Partial Aggregation)

- **Reducing Shuffle Volume**: When intermediate keys exhibit high repetition (such as word counts) and the user's `reduce` operation is commutative and associative, MapReduce supports an optional **combiner** function executed on each map worker before intermediate records cross the network.
- **Implementation Equivalence**: Typically the exact same code implements both the combiner and the reducer; the sole difference is where the MapReduce library writes output -- a reducer writes to the final output file, whereas a combiner writes to an intermediate local file that will be fetched by a reduce task.

### 2.2 Stragglers & Speculative Backup Tasks

- **Tail-Latency Amplification**: On large commodity clusters, a handful of slow machines ("stragglers" suffering from degraded disks, CPU contention, or bad NICs) can disproportionately delay job completion. In the OSDI 2004 sort benchmark with backup tasks disabled, all except 5 reduce tasks finished by 960 seconds, yet those last few stragglers delayed total completion by an extra 300 seconds.
- **Speculative Execution**: When a MapReduce operation approaches completion, the master schedules **backup executions** of the remaining in-progress tasks on idle workers. Whichever execution (primary or backup) finishes first marks the task complete and commits its output atomically, dramatically cutting tail latency at minimal extra cluster cost.

## 3. Architecture & Operational Guardrails

| Hazard                                                      | Root Cause                                                                                                                 | Guardrail                                                                                                       |
| ----------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------- |
| Incorrect aggregated results from combiner reuse            | Attaching a non-associative or non-commutative reducer (e.g., arithmetic mean without `(sum, count)` tuples) as a combiner | Only use a combiner when partial reduction preserves algebraic equivalence across arbitrary partition groupings |
| Corrupted outputs under speculative backup tasks or retries | Non-deterministic or side-effecting `map`/`reduce` functions writing directly to shared external stores                    | Keep task functions deterministic and commit outputs via atomic file renames managed by the coordinator         |
| Long-tail job latency on commodity fleets                   | Waiting indefinitely on degraded worker nodes without speculative re-execution                                             | Enable bounded backup/speculative execution for trailing in-progress tasks once the bulk of a stage finishes    |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [MapReduce: Simplified Data Processing on Large Clusters (Dean & Ghemawat, OSDI 2004) -- Google Research](https://research.google/pubs/mapreduce-simplified-data-processing-on-large-clusters/)
- [MapReduce OSDI 2004 Paper PDF -- Google Research Archive](https://static.googleusercontent.com/media/research.google.com/vi//archive/mapreduce-osdi04.pdf?hl=vi)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Incorrect aggregated results from combiner reuse | Attaching a non-associative or non-commutative reducer (e.g., arithmetic mean without `(sum, count)` tuples) as a combiner | Only use a combiner when partial reduction preserves algebraic equivalence across arbitrary partition groupings |
  | Corrupted outputs under speculative backup tasks or retries | Non-deterministic or side-effecting `map`/`reduce` functions writing directly to shared external stores | Keep task functions deterministic and commit outputs via atomic file renames managed by the coordinator |
  | Long-tail job latency on commodity fleets | Waiting indefinitely on degraded worker nodes without speculative re-execution | Enable bounded backup/speculative execution for trailing in-progress tasks once the bulk of a stage finishes |
