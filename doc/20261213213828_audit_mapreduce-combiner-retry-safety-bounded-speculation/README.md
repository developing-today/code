# MapReduce Audit: Combiner Safety, Deterministic Retries, Bounded Speculation

Audit record for batch / fan-out worker pipelines in this fleet, against
the three fault-tolerance properties of the MapReduce model (OSDI 2004):
pre-aggregation with a combiner is only valid for associative and
commutative reduce functions; re-execution is only safe when tasks are
deterministic (or their outputs are committed atomically); and backup
(speculative) tasks only pay off when they are bounded, because an
unbounded speculator converts a straggler problem into a load problem.

Filed for developing-today/code#25184 (batch 21513-b124, Track A
follow-up; refs #21513, #18437, #20785). Source supplement:
research-supplement-mapreduce-osdi2004-fault-tolerance-combiner-backup-tasks-21513-b124-v1.

## 1. Scope and method

In scope: every pipeline in the repo that fans work out to workers and
collects results — batch jobs, queue-driven fan-out/fan-in, parallel
scans, and map/shuffle/reduce-shaped stages inside larger jobs, whatever
framework or hand-rolled shape they take. For each pipeline record:
the stage graph, where partial aggregation happens, the retry policy
per stage, and whether duplicate execution is possible (retries,
speculation, redelivery) — duplication is assumed possible unless the
transport proves otherwise.

## 2. Combiner / pre-aggregation safety

A combiner is a local, pre-shuffle application of the reduce function.
It is an optimisation the framework may apply zero, one, or many times,
to any subset of a key's values. That contract decides admissibility:

- [ ] The reduce function is associative and commutative over the
      combiner's input type, or no combiner is configured. Canonical
      passes: sum, min, max, count, set union. Canonical failures:
      mean (combine partial means ≠ mean — carry (sum, count) pairs
      instead), median/quantiles (carry a sketch or nothing), top-k
      with a k smaller than the final k, string concatenation in
      arrival order, and any "first/last wins" rule.
- [ ] Combiner input type == combiner output type == reducer input
      type. A combiner that changes the value shape (e.g. emits a
      partial average as a bare number where the reducer expects raw
      values) is a finding on sight, even if today's data happens to
      survive it.
- [ ] No combiner or reducer depends on seeing all values for a key in
      one call: grouping, spilling, and re-combining may split them.
      Logic that needs the full group belongs after a barrier that
      actually guarantees it, and the guarantee is named.
- [ ] Floating-point aggregation is flagged wherever it appears:
      addition is not associative in floating point, so a combiner
      changes results run-to-run. Either the pipeline documents an
      accepted error bound, or aggregation moves to integers /
      fixed-point / a compensated (Kahan) sum.

## 3. Deterministic retry safety

MapReduce's fault tolerance is re-execution: a failed or slow task is
run again, possibly concurrently with the original. Safety therefore
rests on determinism plus atomic commit, not on hoping tasks run once.

- [ ] Every mappable stage is deterministic for a fixed input split:
      no wall-clock, random, or environment reads that change output;
      where randomness is inherent (sampling), the seed is derived
      from the input identity and recorded, so a retry reproduces the
      same output rather than a second, different sample.
- [ ] Task output commits atomically: write to a task-attempt-unique
      temporary location, rename/commit once on success; the committer
      accepts exactly one attempt's output per task (the paper's
      master-side rule). A stage that appends directly to shared
      output fails this check — a retried append is a duplicate.
- [ ] Side effects outside the framework (HTTP calls, database writes,
      queue sends) are idempotent under a key derived from the input
      identity, or the stage is explicitly marked non-retryable and
      the orchestrator honours that mark. "Probably won't fail" is
      not an idempotency strategy.
- [ ] Non-deterministic functions that cannot be made deterministic
      (e.g. a call to an external model) record their output keyed by
      input hash on first success, so retries replay the record
      instead of re-rolling the result.
- [ ] Retry budgets are bounded per stage with backoff, and a poison
      input (deterministically crashing its task) terminates in a
      dead-letter / skip record after the budget — never in an
      infinite re-execution loop that stalls the job at 99%.

## 4. Bounded speculative execution

Backup tasks exist for one reason: the last stragglers dominate job
completion time. The paper's mechanism works because it is restrained —
backups start only near the end, and total extra work stays small.

- [ ] Speculation is enabled only for stages whose tasks are proven
      retry-safe under §3 (deterministic + atomic commit + idempotent
      side effects). Speculating an unsafe stage doubles its side
      effects, not just its cost.
- [ ] A trigger threshold exists and is explicit: e.g. speculate only
      tasks slower than a stated multiple of the stage median, and
      only after a stated fraction of the stage has completed. "On"
      with framework defaults nobody has read is a finding.
- [ ] A hard cap bounds concurrent speculative copies (count or
      fraction of stage parallelism) and a speculative attempt is
      killed as soon as any attempt for that task commits.
- [ ] Speculation is disabled or separately justified for stages whose
      bottleneck is shared (a saturated database, a rate-limited
      API): there the straggler is a symptom, and duplicating its
      work deepens the saturation.
- [ ] Straggler cause is recorded, not just masked: the run record
      distinguishes slow-node, skewed-key, and bad-input stragglers;
      a stage that speculates on every run has a data or placement
      bug the speculation is hiding.

## 5. Data skew and shuffle hygiene

- [ ] Hot keys are measured per stage; a single key carrying a large
      share of records is a finding with a named remedy (salting,
      two-phase aggregation, range splitting) — the reducer for that
      key is a straggler no amount of speculation fixes.
- [ ] Intermediate output is not materialised more times than the
      stage graph requires; every materialisation is a retry boundary
      with the §3 rules, or it is removed.

## 6. Findings format and acceptance

Per pipeline, one block: stage graph; combiner verdict per stage
(safe / absent / finding + the algebra reason); retry verdict per stage
(deterministic? commit atomic? side effects idempotent? budget?);
speculation verdict (trigger, cap, disabled-where-shared). Findings are
filed as focused issues against the owning pipeline.

- [ ] Every in-scope pipeline inventoried, or "no pipeline in scope"
      recorded with the search that established it.
- [ ] Every combiner scored against the associativity/commutativity
      contract, with the value-type rule checked.
- [ ] Every stage scored for deterministic retry and atomic commit.
- [ ] Speculation, where enabled, has a stated trigger and a hard cap.
