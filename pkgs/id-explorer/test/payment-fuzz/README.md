# Payments simulation and failure corpus (#32587)

The ID Explorer test command discovers `test/payment-fuzz.test.mjs`.
A focused Fleet Actions or repository CI run uses Node 24.13.0 with
`pkgs/id-explorer` and `pkgs/id/packages/id-sprites/web` present. Run
`node --test pkgs/id-explorer/test/payment-fuzz.test.mjs`. No dependencies or
credentials are needed. Every run replays all saved cases before generating
the default 4,096 new schedules on each backend. Set `PAYMENT_FUZZ_SEED` to a reported uint32
and `PAYMENT_FUZZ_COUNT=1` to repeat one case, including its arrival order.
Use the numeric environment variables on a remote runner.

Three backends run by default, `model`, `ledger` and `integrated`. Each has its own report and
must pass the same budgets. For focused reproduction only, set
`PAYMENT_FUZZ_BACKEND=model`, `PAYMENT_FUZZ_BACKEND=ledger` or `PAYMENT_FUZZ_BACKEND=integrated`. The first
uses independent arithmetic. The second invokes LedgerCore's pure staging
function for every settlement, including account freezes, revocations and
compensating reversals. Missing ledger code fails that run. The shared
scheduler handles the executor, synthetic authorization, policy and virtual
clock. The third exercises the production contract planner, predicates, grant
liveness, deny conditions, cycle decomposition, posting and receipt policy
with deterministic post-authorization inputs. The independent generator
computes expected results before simulation.

## Signed production checks (#32971)

The integrated runner also executes five signed schedules in each consecutive
4,096 seeds. The low 12 bits select the host path. These are additional to
the existing work on those seeds. Production code receives the input alone.
The oracle uses amounts and ordered outcomes derived before signing.

| Seed modulo 4,096 | Additional check                                                                             |
| ----------------- | -------------------------------------------------------------------------------------------- |
| 1,025             | Real stage failure, persisted prefix, invalid and valid signed resume, replay after recovery |
| 1,026             | Joined contracts, duplicate executor, durable quorum and ordered settlement                  |
| 1,027             | Hosted purchase, denied and accepted app charges, signed chargeback and idempotent restart   |
| 2,050             | A signed denial prevents combination without consuming attempts                              |
| 2,051             | Early conversion refusal, then issuer and buyer signatures, both ledger postings and replay  |

Only the external purchase method and storage platform interfaces use local
doubles. Keys are ephemeral. Restart reconstructs the actors over their
existing SQLite storage. The virtual clock jumps to both sides of the
method deadline. The signed schedules, projections and failures are part of
the normal integrated corpus and trusted promotion path. A stored case
replays its original input, including after the generator changes.

The report includes raw host wall-time distributions in `signedTimingsUs`.
Each host call also counts toward its complete schedule's nearest-rank p99
and the existing full-phase elapsed time. No timing limits change. A single
signed case alone will generally exceed the class p99 because that one sample
sets the entire percentile. For a focused correctness replay use
`node --test pkgs/id-explorer/test/payments-fuzz-signed.test.mjs`.
For timing and assessment keep the full default count.

Each v1 JSON Lines record contains a class, seed, complete input and expected
result. `fixture` marks a hand-checked vector. A real failure starts as
`unresolved`, adds the observed result, source commit and a `fixes` array of
PR numbers. Keep the original observation, add PR numbers as they arrive,
then mark the row `fixed` on verification. Fixed rows stay in every run.
The stored input is replayed directly, even if future generators change.
Only synthetic values belong here.

Time is in simulated milliseconds. Each event names an existing order and
a unique arrival ID. `at` and `rank` specify delivery order. A rank breaks
ties between concurrent requests. Each order contains ordered stages of
positive decimal integer movements or a freeze without an amount.
Wallet keys are `unit:account`. A single-leg stage may save a receipt
under `record`. Later legs reference its alias in the same unit with
`freeze_id` or `reversal_of`. The receipt aliases are local to a schedule.
Each backend projects its own freeze links, reversed sales and unpaid
obligations. Empty projections are omitted for compatibility with v1 rows.
The event journal and post-state include successful, failed and rejected
requests. All execution rights, signature checks and policy decisions use
synthetic records. No credentials are created or sent.

The model and ledger cover ordered settlement, contests for a shared balance,
stage resumes and counters, quorum accumulation, delegation checks,
combining, provisional acceptance and the operator sink. The policy class
also tests incoming credits to frozen accounts, blocked debits, mismatched
freeze links and duplicate compensation. A generated sale can be refunded
in full or recorded as an obligation when proceeds are spent or frozen.
The staging adapter uses fee-free single-payment reversals. Generation
derives the expected results from scenario-specific arithmetic and selected
faults. The executor receives the input alone.

## Timing and triage

`budgets.json` records initial limits for this single-threaded harness.
The class budget applies to nearest-rank p99 per simulation, in microseconds.
The generated run limit scales with case count. The separate fixed corpus
limit includes replay and comparison. The report shows both counts and all
distributions, so corpus growth can be distinguished from a slower class.
The monotonic clock measures wall time. There is one execution lane regardless
of CPU count. Report available parallelism and process CPU time for assessment
without multiplying the budget by idle cores. The integrated classes start at 3,000 µs p99 for combined plans and posting.
The pre-existing limits remain unchanged. Changes to a budget require their own recorded
commit or PR with the reason.

A failure stays red. Record each assessment on the run with supporting
measurements and classify as a true regression, budget too tight, CI/test
unreliability or worker noise. Fix regressions and unreliable measurements.
Raise only a genuinely tight limit. Never auto-retry or assume noise.

## CI and permanent cases

`id-payment-fuzz.yml` runs the path-filtered push revisions and the tip,
deduplicated by full SHA. The fail-fast option is off. Each revision uploads
a report for each backend. Use the run URL, attempt, SHA, backend and metric
when recording the assessment on #32587. Compare wall and process CPU by
phase with worker capacity and the previous distribution. Record evidence
and remedy for each occurrence. Worker noise needs explicit evidence too.
A missing report fails the job. Never rerun to replace a red assessment.

Main failures retain input, expected, actual and originating revision.
An explicit main dispatch with a reviewed full `significant_wip` SHA is
the only WIP promotion route. A separate job on trusted main regenerates
the input and oracle, rejects malformed data and opens a corpus-only PR
on a worktree branch. A systemic failure (at least 20 cases with 90%
mismatches) emits diagnostics without flooding the corpus. An unresolved
observation is retained once. To associate a fix, dispatch on main with
`failure` (the 64-hex observation ID) and `fix_pr` (the PR number).
Set `fixed` only after merge and verification. The publisher requires a
merged PR and green replay at the main tip to record resolution. The
original observation is never deleted. Corpus PRs require independent
review and Fleet verification before a merge commit.

For a budget or intermittent failure, dispatch the workflow on main with
only `occurrence`, `classification` and `evidence`. The occurrence is
`run/attempt/sha/backend/metric`. The assessment job verifies the failed
matrix job in the original attempt, associates the human decision with its
log link on #32587, and writes a job summary without running the simulation
again. Choose `true-regression` for performance work, `budget-too-tight`
for an explicit limits PR, `ci-unreliability` for CI or test repairs, or
`worker-noise` for an isolated worker event with evidence. No default
classification is accepted. Regular dispatches replay main and preserve
new failures. Pending fixes can be linked while replay is still red.
