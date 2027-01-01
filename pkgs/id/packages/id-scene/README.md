# id-scene

Portable integer geometry, tile addressing, simulation timing, sprite playback and deterministic easing.
All inputs are values. The host supplies elapsed time, surface dimensions and
pointer positions. No renderer, clock or input device is required.

Use `scene: "../package.roc"` from a sibling consumer directory such as
[`tests`](tests/package.roc). The [consumer](tests/Consumer.roc) exercises the
public imports.

```roc
import scene.Viewport
import scene.Grid

# Resolve a surface pixel to the index of a logical tile on an 8 by 6 board.
pick_tile : Viewport.Point -> Try(U64, [Miss])
pick_tile = |pixel| match Viewport.fit({ width: 8, height: 6 }, { width: 640, height: 400 }) {
    Err(_) => Err(Miss)
    Ok(view) => match Viewport.pick(view, pixel) {
        Err(_) => Err(Miss)
        Ok(cell) => match Grid.index({ columns: 8, rows: 6 }, { x: cell.x, y: cell.y }) {
            Ok(index) => Ok(index)
            Err(_) => Err(Miss)
        }
    }
}
```

| Module                         | Contract                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| ------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| [`Viewport`](Viewport.roc)     | Fit a logical canvas into the surface using the largest whole-number scale (`fit`, `project`, `pick`, `bounds`, `contains_pixel`, `cell_rect`, `has_letterbox`, `clamp_pixel`) or fractional scaling (`contain`, `pick_contained`, `project_contained`, `contain_bounds`, `contains_contained_pixel`, `has_contain_letterbox`). Ignore margin clicks. Downscaling in `fit` returns `TooSmall`; `bounds` / `contain_bounds` return `Overflow` on `U64` overflow; `clamp_pixel` returns `EmptyCanvas` on a zero-sized canvas.            |
| [`Camera`](Camera.roc)         | Call `follow(extent, window, target)` on each axis. Intervals are half-open. Use `tiles` to bound draw loops, `clip` to intersect dirty regions, `pad` / `shift` / `union` to adjust or combine spans, `width` / `is_empty` / `center` / `contains` / `overlaps` / `clamp_point` (`EmptySpan`) for span checks, and `to_local` / `from_local` (returning `Invisible` outside the span) to rebase coordinates.                                                                                                                          |
| [`Grid`](Grid.roc)             | Coordinates start at the top left, increasing right and down. `cell_count`, `contains`, `is_on_edge`, `clamp` (`Empty`), `at`, and `index` validate and map row-major offsets; `opposite`, `turn_right`, and `turn_left` rotate cardinal directions. `neighbors`, `step`, `step_by`, `advance_axis`, `cardinal_distance`, `axis_distance`, `step_toward`, `toward_positive`, `obstacle_distance`, `obstacle_route`, and `obstacle_layer` cover movement, distance, and budgeted BFS pathing on `Stop` or `Wrap` edges.                 |
| [`StepClock`](StepClock.roc)   | Call `advance(period, budget, carry, elapsed)` or cursor-based `start_at` / `observe` for stateless steps (`has_dropped`, `due_ticks`), or `create(now, period, budget)` + `pause` / `resume` / `step_next_tick` / `advance_play` / `is_paused` / `is_playing` / `next_tick_assisted` / `last_mode_label` / `total_ticks` / `play_ticks` / `time_until_next_tick` / `elapsed_since` (`TimeWentBackwards`) / `with_period` (`ZeroPeriod`) / `with_budget` / `encode_json` / `decode_json` for pause-aware play vs single-step sessions. |
| [`Animation`](Animation.roc)   | `sample(frames, duration, mode, elapsed)` and variable-duration `sample_timed(durations, mode, elapsed)` use total elapsed time from the start of the clip (`total_duration`, `timed_total`, `frame_remaining`, `timed_frame_remaining`, `is_finished`, `cycle_count`, `progress_thousandths`). Frames are zero-based. Ping-pong playback visits each endpoint once per reversal.                                                                                                                                                      |
| [`SpringEase`](SpringEase.roc) | Deterministic fixed-point milli-unit (`0..1000`, `scale = 1000`, where `1000` represents one) easing (`clamp_t`, `linear`, `ease_in_quad`, `ease_out_quad`, `ease_in_out_quad`, `smoothstep`), signed interpolation (`lerp_i64`), bounded stepping (`step_towards`), and settled-distance checks (`is_settled`).                                                                                                                                                                                                                       |

Geometry, frame timing and easing progress use U64. `SpringEase.lerp_i64`
and `SpringEase.step_towards` use signed I64 endpoints. Durations and elapsed
values must share a unit.
For deterministic replay, record the accepted simulation steps or drive playback
from a shared tick sequence. Rendering frequency remains a host choice.

## Exported Types

- **`Viewport`**: `Size`, `Point`, `Fit`, `Rect`, `Contain`.
- **`Camera`**: `Span`.
- **`Grid`**: `Board`, `Cell`, `Direction`, `Edges`, `Route`, `RouteVisit`.
- **`StepClock`**: `Batch`, `StepMode`, `ClockState`, `Cursor`, `Observation` (inspection helpers include `is_assisted` and `remaining_to_next_tick`).
- **`Animation`**: `Mode`, `Sample`, `TimedMode`.
- **`SpringEase`**: value-only fixed-point easing and signed integer interpolation module (`scale` and functions; no extra nominal types).

Run both manifests from the repository root with the pinned Roc compiler:

```sh
nix develop ./pkgs/id --command roc check pkgs/id/packages/id-scene/package.roc
nix develop ./pkgs/id --command roc check pkgs/id/packages/id-scene/tests/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-scene/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-scene/tests/package.roc
```

The [package manifest](package.roc) (`package [Viewport, Camera, Grid, StepClock, Animation, SpringEase] { foundation: "../id-foundation/package.roc" }`) runs `49` inline `expect` assertions across six library modules (`SpringEase.roc` 18, `Camera.roc` 11, `Grid.roc` 9, `Viewport.roc` 5, `Animation.roc` 4, `StepClock.roc` 2), and the [consumer test manifest](tests/package.roc) (`scene: "../package.roc"`) runs `84` `expect` assertions across six test modules (`tests/Consumer.roc` 60, `tests/ContainConsumer.roc` 6, `tests/CameraEase0110z.roc` 5, `tests/SceneClock2009z.roc` 5, `tests/AnimationDurationConsumer.roc` 4, `tests/ViewportParity0400z.roc` 4; `133` total).

Viewport.contain fits a logical surface at a fractional scale when integer
scaling would waste space or refuse a smaller display. The non-limiting
extent is floored to whole pixels; if an extent would disappear, it returns
TooSmall instead. Pointer picking excludes letterbox margins and maps to
the first logical cell covered by each pixel, so some cells are not
individually selectable when the display is smaller than the canvas.
Each extent is bounded to U32 (larger values return `ExtentTooLarge`); use `Viewport.pick_contained` to map pixels on a `Contain` result. Existing whole-number scaling is unchanged.

## Package export boundary and test entry list

- **Exposed package modules ([`package.roc`](package.roc))**: `package [Viewport, Camera, Grid, StepClock, Animation, SpringEase] { foundation: "../id-foundation/package.roc" }` (depends only on [`id-foundation`](../id-foundation/package.roc); [`StepClock.roc`](StepClock.roc) imports `foundation.Ascii`, and the other five modules have zero imports).
- **Inline library `expect`s (49 across 6 modules)**: [`SpringEase.roc`](SpringEase.roc) (18), [`Camera.roc`](Camera.roc) (11), [`Grid.roc`](Grid.roc) (9), [`Viewport.roc`](Viewport.roc) (5), [`Animation.roc`](Animation.roc) (4), and [`StepClock.roc`](StepClock.roc) (2).
- **Consumer test modules ([`tests/package.roc`](tests/package.roc))**: mounts `scene: "../package.roc"` and runs 84 `expect` assertions across six modules (133 total with inline checks):
  - [`tests/Consumer.roc`](tests/Consumer.roc) (60 `expect`s)
  - [`tests/ContainConsumer.roc`](tests/ContainConsumer.roc) (6 `expect`s)
  - [`tests/AnimationDurationConsumer.roc`](tests/AnimationDurationConsumer.roc) (4 `expect`s)
  - [`tests/CameraEase0110z.roc`](tests/CameraEase0110z.roc) (5 `expect`s)
  - [`tests/SceneClock2009z.roc`](tests/SceneClock2009z.roc) (5 `expect`s)
  - [`tests/ViewportParity0400z.roc`](tests/ViewportParity0400z.roc) (4 `expect`s)

## Scheduled CI & Fleet Registry

Recurring `pkgs/id` verification schedules are tracked in [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md):

- [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml): scheduled daily at `17 7 * * *` (UTC) and on `workflow_dispatch`.
- [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml): scheduled daily at `41 8 * * *` (UTC) and on `workflow_dispatch`.
- [Patch-Series Exchange Protocol](../../../../doc/living/patch-series-exchange.md) — governs producer/consumer patch bundles for `pkgs/id/` changes.
