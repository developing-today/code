# id-runtime

Pure state transitions for event loops. These modules have no platform imports.
A terminal, a browser and a worker can all drive the same model. The host owns
the clock, timers, I/O, serialization and permission checks.

From a sibling consumer, use `package [Consumer] { runtime: "../id-runtime/package.roc" }`.
For example, use this model for a search box.

```roc
import runtime.Debounce
import runtime.Request

Consumer := {}.{}

# Call on each edit, storing the returned pair in the model.
edit : Request.State, U64 -> { request : Request.State, timer : Debounce.State }
edit = |request, now| {
    request: Request.cancel(request),
    timer: Debounce.arm(now, 250),
}
```

On each clock event store `Debounce.poll(timer, now).state`. When that poll
returns `fire`, call `Request.begin(request)`. On success save the new state
and submit the query with its ticket. On any completion save the result of
`Request.complete(request, ticket).state` and apply the reply only when
`accepted` is true. Keep one gate per independent resource. Reuse the gate
until outstanding callbacks are gone, even across view changes. An exhausted
gate rejects new work instead of wrapping tickets.

| Module         | Contract                                                                                                                                                                                                                                                                                        |
| -------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Request        | The latest start supersedes all earlier requests. Cancellation invalidates the ticket and leaves host I/O untouched.                                                                                                                                                                            |
| Backoff        | `next(policy, used)` returns `Wait(delay)` or `Stop`; `remaining(policy, used)` reports retries left; `total_wait(policy)` sums the capped schedule with U64 saturation. Count retries already scheduled, excluding the initial attempt. The caller chooses retryable failures and any jitter.  |
| Debounce       | Supply monotonic, non-wrapping ticks in a consistent unit. Rearm on every change. Cancel with `Debounce.State.Idle`. A clock sample earlier than the start counts as zero elapsed and cannot fire.                                                                                              |
| Agenda         | Start with `[]`. Schedule by unique string key and absolute deadline. Drain in insertion order among ready jobs and retain only the pending list. `wake` gives the next deadline. Linear scans suit small UI queues. Treat payloads as data.                                                    |
| History        | `start(text, capacity)` retains at most that many earlier or later snapshots combined. `can_undo` and `can_redo` report stack availability; `clear` drops both stacks while keeping `current` and `capacity`. `push` clears redo only on a real edit. Empty-stack undo and redo preserve state. |
| RateLimit      | Pure monotonic token-bucket rate limiter portable across CLI, desktop, web, Android, and cloud hosts.                                                                                                                                                                                           |
| CircuitBreaker | Pure monotonic circuit-breaker state machine portable across CLI, desktop, web, Android, and cloud hosts.                                                                                                                                                                                       |
| Lease          | Pure monotonic fenced lease state machine portable across CLI, desktop, web, Android, and cloud hosts.                                                                                                                                                                                          |
| RetryBudget    | Pure deterministic sliding-window retry budget to prevent retry storms across platforms.                                                                                                                                                                                                        |
| Semaphore      | Pure bounded concurrency semaphore permit tracker portable across CLI, desktop, web, Android, and cloud hosts.                                                                                                                                                                                  |
| SlidingWindow  | Pure deterministic two-bucket approximate sliding-window rate limiter.                                                                                                                                                                                                                          |
| HealthGate     | Pure deterministic readiness and liveness health gate tracking consecutive probe outcomes.                                                                                                                                                                                                      |
| TimeoutBudget  | Pure deterministic deadline and nested sub-operation budget tracker.                                                                                                                                                                                                                            |
| Cooldown       | Pure deterministic action cooldown gate using explicit monotonic millisecond clocks.                                                                                                                                                                                                            |
| HeartbeatWatch | Pure deterministic liveness and heartbeat watchdog.                                                                                                                                                                                                                                             |
| HedgeTimer     | Pure deterministic hedged-request fan-out timer.                                                                                                                                                                                                                                                |
| ConcurrencyCap | Pure deterministic AIMD adaptive concurrency controller.                                                                                                                                                                                                                                        |
| DeadLetterCap  | Pure deterministic dead-letter retry and quarantine cap controller.                                                                                                                                                                                                                             |
| WarmupRamp     | Pure deterministic linear warmup ramp calculator.                                                                                                                                                                                                                                               |
| BatchFlush     | Pure deterministic count-and-age batch flusher.                                                                                                                                                                                                                                                 |
| IdleTimeout    | Pure deterministic session and connection idle-timeout tracker.                                                                                                                                                                                                                                 |
| DrainGate      | Pure deterministic graceful-shutdown and drain-gate state machine.                                                                                                                                                                                                                              |
| BulkheadPool   | Pure deterministic bulkhead isolation pool tracking bounded active slots and wait queue.                                                                                                                                                                                                        |
| CircuitWindow  | Pure deterministic fixed-window circuit health evaluator tracking warmup samples and failure thresholds.                                                                                                                                                                                        |
| EpochBarrier   | Pure deterministic monotonic epoch barrier and quorum acknowledgement fence.                                                                                                                                                                                                                    |

Use the states returned by the API. Persisting or restoring arbitrary records
requires application validation. Run `roc test tests/package.roc` from this
directory for the public consumer and short-trace invariants. The suite
includes `RuntimeResilience2009z` for backoff, circuit breakers and concurrency
limits.

## Exported functions and nominal types

- `Request`
  - Functions: `initial`, `begin`, `complete`, `cancel`, `is_active`, `is_idle`, `current_ticket`, `matches`, `can_begin`.
  - Types: `State := { ticket, active }`, `Reply := { state, accepted }`, `Failure := [Exhausted]`.
- `Backoff`
  - Functions: `next`, `remaining`, `total_wait`, `elapsed_wait`, `is_exhausted`, `schedule` (materializes up to 64 retry delays as `Try(List(U64), [TooManyRetries])`), `remaining_wait`, `none`, `fixed`, `cap_policy`, `delay_for` (`Try(U64, [Exhausted])`), `with_jitter`, `with_equal_jitter` (`[delay / 2, delay]`), `with_full_jitter` (`[0, delay]`), `next_at` (`[Stop, At(U64)]`), `scale_policy`, `with_retries`, `attempts_within`, `is_immediate`, `with_floor`, `capped_at_attempt` (`Try(U64, [NeverCapped])`), `normalize`, `with_decorrelated_jitter` (deterministic jitter in `[initial, min(ceiling, prev * 3)]`), `is_fixed`, `last_delay` (`Try(U64, [Exhausted])`), `remaining_schedule` (`Try(List(U64), [TooManyRetries])`, up to 64 remaining delays), `jitter_bounds` (`{ min : U64, max : U64 }`), `equal_jitter_bounds` (`{ min : U64, max : U64 }` range for `with_equal_jitter`), `can_finish_within` (all scheduled retries fit within total wait `budget`), `remaining_attempts_within` (count of remaining retries from `used` fitting within `budget`), `add_retries` (saturating retry increment), `sub_retries` (saturating retry decrement at `0`), `with_initial`, `with_ceiling`, `progress_permille` (overflow-safe `0..=1000` retry-count progress).
  - Types: `Policy := { initial, ceiling, retries }`, `Decision := [Stop, Wait(U64)]`.
- `Debounce`
  - Functions: `idle`, `arm`, `cancel`, `is_armed`, `is_idle`, `is_due`, `poll`, `remaining`, `elapsed` (`[Idle, Elapsed(U64)]`), `overdue_by` (`[Idle, Overdue(U64)]`, monotonic time elapsed past the deadline, or `Overdue(0)` when not yet due), `deadline` (`Try(U64, [Idle])`), `flush` (`State -> Poll`), `arm_unless_armed`, `arm_at_deadline` (`U64, U64 -> State`, arms at `now` targeting an absolute `target_deadline`, clamping delay to `0` if `target_deadline <= now`), `reschedule`, `reschedule_if_armed` (`State, U64 -> State`, updates delay while preserving start time; `Idle` stays `Idle`), `extend` (saturating delay extension), `started_at` (`Try(U64, [Idle])`), `delay_of` (`Try(U64, [Idle])`), `shorten` (saturating delay reduction at 0), `arm_clamped` (clamps delay to `[min_delay, max_delay]`, or `min_delay` if inverted), `poll_or_arm` (`State, U64, U64 -> Poll`, polls if armed or arms if idle without re-arming on the firing tick), `progress_permille` (`[Idle, Progress(U64)]`, overflow-safe `0..=1000`), `cap_deadline` (caps deadline to `max_deadline`), `rearm_if_due` (`State, U64, U64 -> Poll`, fires and immediately re-arms when due), `arm_earliest` (keeps whichever schedule has the earlier saturating deadline), `arm_latest` (keeps whichever schedule has the later saturating deadline), `has_elapsed` (`Bool.True` when armed and at least `threshold` monotonic ticks have elapsed).
  - Types: `State := [Idle, Armed(U64, U64)]`, `Poll := { state, fire }`.
- `Agenda`
  - Functions: `schedule`, `cancel`, `drain : List(Job), U64 -> Batch`, `wake`, `has_key`, `find`, `due_count`, `next_delay`.
  - Types: `Job := { key, due, payload }`, `Batch := { ready, pending }`.
- `History`
  - Functions: `start`, `can_undo`, `can_redo`, `clear`, `push`, `undo`, `redo`, `undo_depth`, `redo_depth`, `is_empty`, `peek_undo` (`Try(Str, [Empty])`), `peek_redo` (`Try(Str, [Empty])`), `undo_steps`, `redo_steps`, `total_entries` (retained snapshots including current), `clear_redo` (drops pending redo snapshots while keeping current and undo stack), `replace_current` (replaces current snapshot in place without recording an undo step), `resize_capacity` (adjusts capacity, dropping oldest undo and furthest redo entries when shrinking, or clearing both stacks at `0`), `undo_all` (rewinds to the oldest retained undo snapshot), `redo_all` (fast-forwards to the newest retained redo snapshot), `is_at_capacity` (true when the undo stack has reached or exceeded configured capacity), `remaining_undo_capacity` (additional undo entries that fit before oldest snapshots evict), `clear_undo` (drops the undo stack while keeping the current snapshot and pending redo stack).
  - Types: `State := { current, past, future, capacity }`.

## Scheduled CI & Fleet Registry

Automated schedules covering `pkgs/id` packages are tracked in the canonical [fleet schedule registry](../../../../doc/fleet-schedule-registry.md):

- [`id roc game`](../../../../.github/workflows/id-roc-game.yml) — runs daily at `07:17 UTC` (`17 7 * * *`) and on `workflow_dispatch` (per-job timeouts `5`–`180` min).
- [`id`](../../../../.github/workflows/id-check.yml) — runs daily at `08:41 UTC` (`41 8 * * *`) and on `workflow_dispatch` (per-job timeouts `10`–`360` min).
