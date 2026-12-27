# ID schedule

A pure, zero-dependency helper for finite focus plans. It reads neither a
wall clock nor a timer. Pass elapsed whole seconds from the same plan's
start; the app decides how to measure pause or sleep time.

`Focus.position` reports working or resting with one-based block number
and remaining seconds, or finished starting at the exact end. The block
reported during rest is the one just completed. Zero break seconds skip
rest, and the final work block is not followed by rest. Valid plans have
1–31 blocks, 1–86,400 work seconds and 0–86,400 break seconds per block.
An invalid plan returns a typed error even if elapsed is already large.

Run `roc test packages/id-schedule/tests/package.roc` from `pkgs/id` on
the pinned toolchain through Fleet.

WeekWindow.position evaluates one recurring weekly window on a caller's
local civil clock. Day 0 is Monday; minute 0 is midnight. Start is
inclusive and close is exclusive, including windows across the end of
Sunday. Open reports minutes until closing, Closed reports minutes until
the next opening, and a full 10,080-minute week is Always. No time zone,
daylight saving, or triggering behavior is implied: a host should
recompute from current civil time rather than sleeping the countdown
through a clock change.

WeekWindow.combined evaluates the union of up to 64 nonempty weekly
windows on that same clock. The countdown ends at the next change in
coverage, not an individual boundary. Overlap and back-to-back windows
therefore stay open continuously, and Always means the union covers all
week. Invalid entries reject the whole request. The helper checks only
window boundaries; it does not simulate every minute.

`WeekWindow.covered_minutes` reports the number of distinct civil
minutes covered per week. It counts overlapping, adjacent or duplicate
windows once and honors the Sunday-to-Monday wrap. Like `combined`,
it rejects an empty or invalid window list and does not use a real clock
or account for daylight-saving elapsed time.

`WeekWindow.covered_by_day(windows)` reports seven civil-minute totals
from Monday to Sunday. It uses the same deduplicated union as the
weekly total, splitting spans at midnight. Each day is in 0–1,440 and
the sum matches `covered_minutes`. The result does not use a real
clock or account for elapsed time during daylight-saving changes.

`Focus.progress(plan, elapsed)` separates completed work and break
seconds and reports the completed work-block count and total seconds
remaining. A block counts as soon as its work interval ends, including
at the start of a break. Totals stop changing at plan completion,
without including a break after the final work block.

`Focus.timeline(plan)` describes the entire plan as half-open elapsed
intervals, with one-based work block numbers. Each break belongs to the
work block it follows. Zero-duration breaks and the final break are
omitted. Use it for previews; it reads no clock and schedules no work.

`WeekWindow.open_ranges(windows)` gives sorted, merged half-open ranges
for a weekly preview. Endpoints are minutes since Monday midnight, so
coverage across the week boundary becomes two ranges and full coverage
is `[0, 10080)`. Adjacent and overlapping windows stay merged. Like the
other weekly helpers, this describes civil time, not elapsed real time.

`WeekWindow.next_slot(windows, now, minimum)` reports the earliest start
that can fit the requested positive number of civil minutes in continuous
weekly coverage. `Wait(0)` means it fits now; `NoSlot` means no start in the
repeating week can fit. The calculation can retain coverage across Sunday
midnight. It schedules nothing and does not account for clock changes.

`Focus.remaining_timeline(plan, elapsed)` projects the remaining
segments relative to the supplied elapsed time. It removes completed
segments, clips an active segment at the current position, and keeps the
original block numbers. A completed plan has no remaining segments.
This is a resume preview; it neither starts a timer nor reads a clock.

`WeekWindow.closed_ranges(windows)` reports sorted half-open gaps in
weekly availability, with the same Monday-origin coordinates and
validation as `open_ranges`. A fully covered week has no gaps. The
preview does not read a clock or schedule anything.

`WeekWindow.longest_span(windows)` returns the longest continuous open
span, joining coverage across Sunday midnight where appropriate.
`start` is a minute since Monday midnight and `length` is in civil
minutes; an equal-length tie keeps the earliest start, and a fully
covered week is reported from minute zero. This schedules nothing.

`Focus.elapsed_for_work(plan, target)` returns the earliest elapsed time
needed to complete a target number of work seconds, including completed
intervening breaks. At the end of a block it returns the instant before
the following break. An impossible target is refused. This reads no
clock and does not start a timer.

### Worked example: availability across midnight

A window starting at Sunday 23:00 (day 6, minute 1380) with length
120 covers Sunday 23:00 through Monday 01:00, excluding 01:00 itself.

- `open_ranges` shows two pieces: `[0, 60)` and `[10020, 10080)`.
  `closed_ranges` shows the remaining gap, `[60, 10020)`.
- `covered_by_day` counts 60 minutes on Monday and 60 on Sunday.
  `longest_span` still reports one continuous span starting at minute
  10020 with length 120.
- At Sunday 23:30, `next_slot` for 90 minutes returns `Wait(0)`:
  the slot ends exactly at Monday 01:00. For 91 minutes it returns
  `Wait(10050)`, because fitting it requires waiting for Sunday 23:00
  in the next weekly cycle.

These values are for a civil-week preview. The host is responsible for
mapping the selected slot to real instants if it wants to set a timer.

### Resume a focus timer during a break

A two-block plan with ten seconds of work and a four-second break runs
for 24 seconds: work at `[0, 10)`, break at `[10, 14)`, and work
at `[14, 24)`. There is no break after the last block.

At elapsed second 11:

- `Focus.position` reports three seconds left in the break after block 1.
- `Focus.progress` reports ten seconds of work, one second of break, one
  completed block, and thirteen seconds left in the plan.
- `Focus.remaining_timeline` reports the break at `[0, 3)` and block
  2 at `[3, 13)`, relative to the resume point. Do not use these
  offsets as absolute elapsed values.

Save the plan and its elapsed seconds together. While paused, retain the
saved elapsed value. On resume, add only the time the host has chosen to
count since that resume, and derive all three views from that same value.
If the host wants laptop sleep to advance the timer, it must record and
apply that policy itself.

`WeekWindow.longest_gap(windows)` reports the longest continuous
closed span in the repeating civil week, joining Sunday to Monday
when needed. The start is a minute since Monday midnight; equal
lengths choose the earliest start. Fully covered weeks return
`NoGap`. This is a preview and does not schedule anything.

### Exported API and nominal types

- **`Focus`**:
  - Nominal types: `Plan` (`{ work_seconds, break_seconds, blocks }`), `Phase` (`Working`, `Resting`, `Finished`), `Failure` (`InvalidWork`, `InvalidBreak`, `InvalidBlockCount`), `WorkTargetFailure` (`InvalidPlan(Failure)`, `BeyondWorkTotal`), `BlockFailure` (`InvalidPlan(Failure)`, `InvalidBlock`), `Progress` (`{ work_elapsed, break_elapsed, completed_blocks, remaining }`), `SegmentKind` (`Work`, `Break`), `Segment` (`{ block, start_seconds, end_seconds, kind }`).
  - Duration, predicate, & completion helpers: `total_seconds`, `work_total_seconds`, `break_total_seconds`, `remaining_seconds`, `is_finished`, `is_working`, `is_resting`, `completion_permille` (`0..=1000`, clamped at `1000` once finished), `work_completion_permille` (`0..=1000`, excluding breaks), `next_transition_seconds` (seconds until the next phase boundary, or `0` once finished), `block_start_seconds` (elapsed second where 1-indexed `block` begins its working interval; returns `Try(U64, BlockFailure)`).
  - Position, progress, & timeline queries: `position`, `progress`, `timeline`, `remaining_timeline`, `elapsed_for_work`.
- **`WeekWindow`**:
  - Nominal types: `Time` (`{ day, minute }`), `Window` (`{ starts, length }`), `Position` (`Open(U64)`, `Closed(U64)`, `Always`), `Failure` (`InvalidStart`, `InvalidLength`, `InvalidNow`), `ManyFailure` (`InvalidCount`, `InvalidWindow(Failure)`, `InvalidCurrent`), `Slot` (`Wait(U64)`, `NoSlot`), `SlotFailure` (`Window(ManyFailure)`, `InvalidDuration`), `Range` (`{ start, stop }`), `Span` (`{ start, length }`), `Gap` (`NoGap`, `ClosedSpan(Span)`).
  - Constants & civil-time/position helpers: `minutes_per_day` (`1440`), `minutes_per_week` (`10080`), `max_windows` (`64`), `is_valid_time`, `to_week_minute` (`Try(U64, [InvalidTime])`), `from_week_minute` (`Try(Time, [OutOfWeek])`), `shift_time` (`Try(Time, [InvalidTime])`), `is_open`, `is_always`, `minutes_until_change` (`Try(U64, [NoChange])`).
  - Coverage, ranges, & slot queries: `position`, `combined`, `covered_minutes`, `uncovered_minutes`, `is_fully_covered`, `covered_by_day`, `next_slot`, `open_ranges`, `closed_ranges`, `longest_span`, `longest_gap`.

### Package export boundary & sibling modules

`package.roc` currently exposes only `[Focus, WeekWindow]`, and
`tests/package.roc` exposes only `[Consumer, WeekConsumer]`. Two additional
pure Roc modules and three additional test modules exist in this directory but
are **not yet wired into `package.roc` / `tests/package.roc`**:

- **`RateBucket.roc`** (not yet exported by `package.roc`): deterministic
  integer token-bucket rate limiter defining `Bucket`
  (`{ capacity, tokens, refill_per_window, window_ms, last_refill_ms }`),
  `make` (`Try(Bucket, [InvalidConfig])`), `refill`, `try_take`
  (`Try(Bucket, [ExceedsCapacity, RateLimited])`), `available`, `is_full`, and
  `ms_until_ready` (`Try(U64, [ExceedsCapacity])`), with inline `expect` tests.
- **`TimeWindow.roc`** (not yet exported by `package.roc`): half-open daily
  minute-offset windows `[start_min, end_min)` within `0..1440` defining
  `MINUTES_PER_DAY` (`1440`), `Window` (`{ start_min, end_min }`), `create`
  (`Try(Window, [InvalidOrder, OutOfDayBounds])`), `duration_min`,
  `contains_minute`, `overlaps`, `intersection` (`Try(Window, [Disjoint])`),
  and `gap_min`, with inline `expect` tests.
- **Unwired test modules (`tests/`)**: `tests/ScheduleEdge1925z.roc`,
  `tests/RateBucket2320z.roc` (imports `schedule.RateBucket`), and
  `tests/TimeWeekFocus0716z.roc` (imports `schedule.TimeWindow`) are not yet
  listed in `tests/package.roc`, and the latter two require `package.roc` to
  export `RateBucket` and `TimeWindow` before they can be imported through
  `schedule`.
