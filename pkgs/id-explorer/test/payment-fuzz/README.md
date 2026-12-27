# Payments simulation and failure corpus (#32587)

The ID Explorer test command discovers `test/payment-fuzz.test.mjs`.
A focused Fleet Actions or repository CI run can use
`node --test pkgs/id-explorer/test/payment-fuzz.test.mjs`. No dependencies or
credentials are needed. Every run replays all saved cases before generating
the default 4,096 new schedules. Set `PAYMENT_FUZZ_SEED` to a reported uint32
and `PAYMENT_FUZZ_COUNT=1` to repeat one case, including its arrival order.
Use the numeric environment variables on a remote runner.

The default backend is `model`. After #32536 lands, set
`PAYMENT_FUZZ_BACKEND=ledger` in a separate run to check the same schedules
against LedgerCore's pure stage function. Missing ledger code fails that
run. The ledger backend delegates only settlement arithmetic. The test
scheduler handles the executor, signatures, policy and virtual clock, and
the model still performs the reserved revocation operation until #32537.
Neither backend invokes a production ledger or signs a real transaction.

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
positive decimal integer movements. Wallet keys are `unit:account`.
The event journal and post-state include successful, failed and rejected
requests. All execution rights, signature checks and policy decisions use
synthetic records. No credentials are created or sent.

This scaffold covers ordered settlement, contests for a shared balance,
stage resumes and counters, quorum accumulation, delegation checks,
combining, provisional acceptance and the operator sink. It does not prove
full contract, signing or provisional lifecycle conformance. Generation
derives the expected results from scenario-specific arithmetic and selected
faults. The executor receives the input alone. A future authority adapter
can use the same fixtures and comparison.

## Timing and triage

`budgets.json` records initial limits for this single-threaded harness.
The class budget applies to nearest-rank p99 per simulation, in microseconds.
The generated run limit scales with case count. The separate fixed corpus
limit includes replay and comparison. The report shows both counts and all
distributions, so corpus growth can be distinguished from a slower class.
The monotonic clock measures wall time. There is one execution lane regardless
of CPU count. Report available parallelism and process CPU time for assessment
without multiplying the budget by idle cores. The limits are initial targets
pending measurement on Fleet. Changes to a budget require their own recorded
commit or PR with the reason.

A failure stays red. Record each assessment on the run with supporting
measurements and classify as a true regression, budget too tight, CI/test
unreliability or worker noise. Fix regressions and unreliable measurements.
Raise only a genuinely tight limit. Never auto-retry or assume noise.

A main run emits new regression rows to the runner's temporary directory
for a corpus PR. WIP runs log a diagnostic without promoting the case.
The same unresolved observation is retained only once. At least 20 cases
with 90% mismatches trigger systemic failure reporting instead of mass
promotion. The harness cannot write to the checkout or push a commit.
The every-commit gate and PR publisher still need CI integration.
