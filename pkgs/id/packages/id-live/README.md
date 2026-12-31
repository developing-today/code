# id-live

A pure Roc loop for interactive apps, live games and remote views. The host
supplies elapsed milliseconds, input and transport. All state is explicit.
The same guest can run under a rendering callback, an authoritative room timer
or replayed inputs. No host imports are required.

Use `live: "../package.roc"` in a sibling consumer such as
[the tests](tests/package.roc). Import only the modules the app needs.

## Frame loop

1. Call `Frame.start(now_ms)` at startup or resume. Use a monotonic integer
   millisecond clock. Keep sub-millisecond precision until converting each
   absolute timestamp, so rounding individual frame durations cannot accumulate.
2. Feed full masks through `Controls.sample`, or individual buttons through
   `Controls.press` and `Controls.release`. Preserve the returned state on every
   event. A short tap can set both edge masks between ticks.
3. On each callback call `Frame.plan(clock, now_ms, 60, 20, 4)`. This requests
   60 simulation ticks per second and 20 snapshots per second, with at most
   four catch-up ticks per callback. Rates must be from 1 through 1000 Hz.
   Keep the returned clock and run `steps` updates. Apply `held` on every tick.
   Read `pressed` and `released` before calling `Controls.consume` after each
   simulated tick. With zero ticks keep the input unchanged.
4. If `publish` is true, send the newest complete state once. Record
   `skipped` publication opportunities and `dropped` simulation ticks for
   diagnostics. Only advance the authoritative tick ID for steps actually run.
   Clients should follow the room's tick sequence for replay.
5. For each render, blend the previous and current simulated positions with
   `Interpolate.blend(previous, current, plan.clock.simulation)`. The phase is
   an integer from 0 to 999. A renderer may draw multiple times between ticks.

For a single rate use `Frame.advance(hz, budget, carry, elapsed_ms)`, starting
with carry 0. Keep the returned `carry` for the next call. Invalid rates,
carry outside 0–999 and a reversed timestamp in `plan` return explicit errors.
Use `Frame.resume(clock, now_ms)` after host suspension to discard carry,
`Frame.step_ms(hz)` (returning `InvalidRate` outside 1–1000 Hz) for integer
floor milliseconds per tick, and `Frame.has_work(plan)` / `Frame.did_drop(plan)`
to inspect whether a planned frame requires work or dropped ticks/publications.

## Controls

| Bit | Constant             | Meaning              |
| --- | -------------------- | -------------------- |
| 1   | `Controls.left`      | Negative x           |
| 2   | `Controls.right`     | Positive x           |
| 4   | `Controls.up`        | Negative y           |
| 8   | `Controls.down`      | Positive y           |
| 16  | `Controls.primary`   | Main action          |
| 32  | `Controls.secondary` | Alternate action     |
| 64  | `Controls.auxiliary` | App-specific action  |
| 128 | `Controls.menu`      | Open or close a menu |

`Controls.axis(mask)` returns signed x and y components in −1, 0, 1.
Opposite directions cancel. Normalize diagonal movement in the app if a
constant radial speed is required. `Controls.valid` accepts 0 through 255.
An invalid mask leaves the previous state intact. `is_down`, `was_pressed`, `was_released`, `press` and
`release` take a single bit at a time, while `any_down(mask)`, `has_edges(state)`
and `is_idle(state)` query held or latched state across all bits. Repeated key
events produce one press edge until released. Multiple taps of one button in a tick coalesce.
Use a separate ordered event queue when each tap must be preserved.

```roc
import live.Controls

held = Controls.press(Controls.initial, Controls.right)
tapped = Controls.press(held, Controls.primary)
moving = Controls.release(tapped, Controls.primary)
expect Controls.is_down(moving.pressed, Controls.primary)
expect Controls.axis(moving.held).x == 1
expect Controls.consume(moving).pressed == 0
```

Call `Controls.blur` when the app loses focus, input is cancelled or a remote
controller times out. This drops pending presses, releases held buttons and
retains any releases until consumed. On reconnect, start a fresh input state
and request a current mask. Aggregate multiple devices before sampling.

## Snapshot transport

Keep a `Sequence.initial` cursor per authenticated participant, session and
channel. Validate the sender, room, payload and mask before accepting the
sequence. Call `Sequence.receive(cursor, n)`, keep the returned `state` and
only apply the payload when `accepted` is true. A gap reports `missed`
intermediate sequence numbers. The first valid number establishes a baseline.
For stateless comparisons use `Sequence.newer(previous, incoming)`.

The 16-bit numbers wrap from 65535 to 0 with `Sequence.next` (or multi-step
`Sequence.advance_by`, both returning `OutOfRange` above 65535). `Sequence.delta`
computes the signed wrapped distance (returning `OutOfRange` or `Ambiguous`),
`Sequence.is_valid` checks 16-bit bounds (0–65535), `Sequence.is_duplicate`
checks whether an incoming number matches a known cursor, and cursor helpers
`Sequence.is_known`, `Sequence.latest` (`Unknown`), `Sequence.expected_next`
(`Unknown`), and `Sequence.reset` inspect or reset stream baseline state. The forward window is 1 through 32767. Duplicates, ambiguous half-cycle
jumps and older numbers are ignored. Start a new stream after a disconnect or a gap that
may span half a cycle. Periodic full masks repair losses of held state.
Use reliable ordered delivery for one-shot app actions and durable writes.
These cursors provide ordering only. Authentication, membership, traffic
limits and session isolation remain host responsibilities.

Maintain remote snapshots ordered by the authority's tick time. Use
`Interpolate.playhead(latest_ms, elapsed_since_arrival_ms, delay_ms)` to
estimate a delayed display time in the authority's timeline. Select the two
snapshots that bracket it. `Interpolate.phase(older_ms, newer_ms, target_ms)`
returns 0 through 1000 or an error for equal or reversed endpoints.
Use `is_settled(elapsed_since_arrival_ms, delay_ms)` to check whether the
playhead delay has elapsed. Apply the phase to each unsigned coordinate with
`blend` (optionally eased via `smoothstep` or combined in `smooth_blend`),
compute overflow-safe `midpoint` and unsigned `distance`, move toward a target
by a fixed budget with `step_toward`, or use `wrapped(extent, first, last, phase)`
and `wrapped_distance(extent, first, last)` on a circular axis (both returning
`Outside` when coordinates fall outside the half-open range from 0 to extent). `wrapped` chooses the shortest path, taking
the direct path on a tie. Motion freezes at the latest known sample during a stall.
Never feed interpolated pixels back into authoritative simulation state.

## Seed and run lifecycle (`Seed`, `TickLoop`)

- `Seed` provides deterministic xorshift64 PRNG state (`recovery_seed`, `step_fallback`, `max_json_bytes`, `from_u64`, `reset`, `advance`, `split`, `is_fresh`, `same_stream`), draws (`next_u64`, `next_n`, `next_bool`, `bounded` with `EmptyRange`, `range_u64` with `InvalidRange`, `pick` with `EmptyList`, `chance_bps` with `InvalidBps`), and total JSON serialization (`encode_json`, `decode_json` with `InvalidSeed`) using only `foundation.Ascii` from `id-foundation`.
- `TickLoop` manages run lifecycle state (`start`, `pause` with `AlreadyPaused`/`AlreadyEnded`, `resume` with `NotPaused`/`AlreadyEnded`, `toggle_pause` with `AlreadyEnded`, `end` with `AlreadyEnded`, `apply_settings` with `AlreadyEnded`, `mark_offline`, `is_paused`, `is_playing`, `is_ended`, `is_active`, `is_unmodified` and `is_clean_run` (true when no `next_tick_assisted`, `adjusted`, or `offline` flag has been recorded), `is_leaderboard_eligible`, `can_step_play` (`Playing` state), `can_step_next_tick` (`Paused` state), `run_mode_label`, `step_mode_label`), separates continuous `step_play` (`Playing` only) from single-step `step_next_tick` (`Paused` only, both returning `WrongRunMode` otherwise, with `step_next_tick` remaining paused and setting `next_tick_assisted`), preserves settings revisions across `restart` (returning `AlreadyEnded` if ended), and emits `id.run/v1` metadata via `encode_state_json` and `encode_event_json`.

## Exported Types

- **`Controls`**: `State`, `Axis`.
- **`Frame`**: `Batch`, `Clock`, `Plan`.
- **`Sequence`**: `State`, `Decision`.
- **`Interpolate`**: pure interpolation helpers (`playhead`, `phase`, `is_settled`, `blend`, `smoothstep`, `smooth_blend`, `midpoint`, `distance`, `step_toward`, `wrapped`, `wrapped_distance`); no nominal types.
- **`Seed`**: `State`.
- **`TickLoop`**: `RunMode`, `StepMode`, `State`.
- **`FrameBudget`**: `State`; microsecond frame-time pacing tracker with `init` (`Try(State, [InvalidConfig])`), `record_frame`, `is_over_budget`, `headroom_us`, `overrun_us`, and `reset_stats`.

Run `roc test packages/id-live/tests/package.roc` from `pkgs/id` on Fleet
with the pinned compiler to exercise the public contracts.

## Package export boundary and test entry list

- **Exposed package modules (`package.roc`)**: `package [Controls, Frame, Sequence, Interpolate, Seed, TickLoop, FrameBudget] { foundation: "../id-foundation/package.roc" }` (`Seed.roc` imports `foundation.Ascii`; `TickLoop.roc` imports `foundation.JsonString` and `Seed`; all other modules have zero imports).
- [Consumer tests](tests/package.roc) expose `Consumer`, `SequenceDeltaConsumer`, and `FrameBudgetInterp0110z` for frame budgets and interpolation.

## Schedule & CI Governance

- Fleet schedule registry: [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md)
- Workspace CI check workflow: [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml)
- Patch-series exchange contract: [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md)
