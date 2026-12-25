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

| Module   | Contract                                                                                                                                                                                                                                                                                        |
| -------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Request  | The latest start supersedes all earlier requests. Cancellation invalidates the ticket and leaves host I/O untouched.                                                                                                                                                                            |
| Backoff  | `next(policy, used)` returns `Wait(delay)` or `Stop`; `remaining(policy, used)` reports retries left; `total_wait(policy)` sums the capped schedule with U64 saturation. Count retries already scheduled, excluding the initial attempt. The caller chooses retryable failures and any jitter.  |
| Debounce | Supply monotonic, non-wrapping ticks in a consistent unit. Rearm on every change. Cancel with `Debounce.State.Idle`. A clock sample earlier than the start counts as zero elapsed and cannot fire.                                                                                              |
| Agenda   | Start with `[]`. Schedule by unique string key and absolute deadline. Drain in insertion order among ready jobs and retain only the pending list. `wake` gives the next deadline. Linear scans suit small UI queues. Treat payloads as data.                                                    |
| History  | `start(text, capacity)` retains at most that many earlier or later snapshots combined. `can_undo` and `can_redo` report stack availability; `clear` drops both stacks while keeping `current` and `capacity`. `push` clears redo only on a real edit. Empty-stack undo and redo preserve state. |

Use the states returned by the API. Persisting or restoring arbitrary records
requires application validation. Run `roc test tests/package.roc` from this
directory for the public consumer and short-trace invariants.

## Exported functions and nominal types

- `Request`
  - Functions: `initial`, `begin`, `complete`, `cancel`, `is_active`, `is_idle`, `current_ticket`, `matches`, `can_begin`.
  - Types: `State := { ticket, active }`, `Reply := { state, accepted }`, `Failure := [Exhausted]`.
- `Backoff`
  - Functions: `next`, `remaining`, `total_wait`, `elapsed_wait`, `is_exhausted`, `schedule` (materializes up to 64 retry delays as `Try(List(U64), [TooManyRetries])`), `remaining_wait`, `none`, `fixed`, `cap_policy`, `delay_for` (`Try(U64, [Exhausted])`), `with_jitter`, `with_equal_jitter` (`[delay / 2, delay]`), `with_full_jitter` (`[0, delay]`), `next_at` (`[Stop, At(U64)]`), `scale_policy`, `with_retries`, `attempts_within`, `is_immediate`, `with_floor`, `capped_at_attempt` (`Try(U64, [NeverCapped])`), `normalize`, `with_decorrelated_jitter` (deterministic jitter in `[initial, min(ceiling, prev * 3)]`), `is_fixed`, `last_delay` (`Try(U64, [Exhausted])`), `remaining_schedule` (`Try(List(U64), [TooManyRetries])`, up to 64 remaining delays), `jitter_bounds` (`{ min : U64, max : U64 }`).
  - Types: `Policy := { initial, ceiling, retries }`, `Decision := [Stop, Wait(U64)]`.
- `Debounce`
  - Functions: `idle`, `arm`, `cancel`, `is_armed`, `is_idle`, `is_due`, `poll`, `remaining`, `elapsed` (`[Idle, Elapsed(U64)]`), `overdue_by` (`[Idle, Overdue(U64)]`, monotonic time elapsed past the deadline, or `Overdue(0)` when not yet due), `deadline` (`Try(U64, [Idle])`), `flush` (`State -> Poll`), `arm_unless_armed`, `arm_at_deadline` (`U64, U64 -> State`, arms at `now` targeting an absolute `target_deadline`, clamping delay to `0` if `target_deadline <= now`), `reschedule`, `reschedule_if_armed` (`State, U64 -> State`, updates delay while preserving start time; `Idle` stays `Idle`), `extend` (saturating delay extension), `started_at` (`Try(U64, [Idle])`), `delay_of` (`Try(U64, [Idle])`), `shorten` (saturating delay reduction at 0), `arm_clamped` (clamps delay to `[min_delay, max_delay]`, or `min_delay` if inverted), `poll_or_arm` (`State, U64, U64 -> Poll`, polls if armed or arms if idle without re-arming on the firing tick), `progress_permille` (`[Idle, Progress(U64)]`, overflow-safe `0..=1000`), `cap_deadline` (caps deadline to `max_deadline`), `rearm_if_due` (`State, U64, U64 -> Poll`, fires and immediately re-arms when due).
  - Functions: `idle`, `arm`, `cancel`, `is_armed`, `is_idle` (`!is_armed`), `is_due`, `poll`, `remaining`, `elapsed` (`[Idle, Elapsed(U64)]`), `overdue_by` (`[Idle, Overdue(U64)]`, monotonic time elapsed past the deadline or `Overdue(0)` when not yet due), `deadline` (`Try(U64, [Idle])`), `flush` (`State -> Poll`), `arm_unless_armed`, `arm_at_deadline` (`U64, U64 -> State`, arms at `now` targeting an absolute `target_deadline`, clamping delay to `0` if already passed), `reschedule`, `reschedule_if_armed` (`State, U64 -> State`, updates delay while preserving start time; `Idle` stays `Idle`), `extend` (saturating delay extension), `started_at` (`Try(U64, [Idle])`), `delay_of` (`Try(U64, [Idle])`), `shorten` (saturating delay reduction at 0), `arm_clamped` (clamps delay to `[min_delay, max_delay]`, or `min_delay` if inverted), `poll_or_arm` (`State, U64, U64 -> Poll`, polls if armed or arms if idle without re-arming on the firing tick), `progress_permille` (`[Idle, Progress(U64)]`, overflow-safe `0..=1000`), `cap_deadline` (caps deadline to `max_deadline`), `rearm_if_due` (`State, U64, U64 -> Poll`, fires and immediately re-arms when due).
  - Types: `State := [Idle, Armed(U64, U64)]`, `Poll := { state, fire }`.
- `Agenda`
  - Functions: `schedule`, `cancel`, `drain : List(Job), U64 -> Batch`, `wake`, `has_key`, `find`, `due_count`, `next_delay`.
  - Types: `Job := { key, due, payload }`, `Batch := { ready, pending }`.
- `History`
  - Functions: `start`, `can_undo`, `can_redo`, `clear`, `push`, `undo`, `redo`, `undo_depth`, `redo_depth`, `is_empty`, `peek_undo` (`Try(Str, [Empty])`), `peek_redo` (`Try(Str, [Empty])`), `undo_steps`, `redo_steps`.
  - Types: `State := { current, past, future, capacity }`.
