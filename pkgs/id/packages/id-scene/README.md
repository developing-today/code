# id-scene

Portable integer geometry, tile addressing, simulation timing and sprite playback.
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

| Module | Contract |
| --- | --- |
| `Viewport` | Fit a logical canvas into the surface using the largest whole-number scale. Pass the returned fit unchanged to `project` and `pick`. Ignore margin clicks. Downscaling returns `TooSmall`. |
| `Camera` | Call `follow(extent, window, target)` on each axis. Intervals are half-open. Use `tiles` to bound draw loops and `clip` to intersect dirty regions. |
| `Grid` | Coordinates start at the top left, increasing right and down. `at` and `index` map row-major offsets. `step` can stop or wrap at an edge. |
| `StepClock` | Call `advance(period, budget, carry, elapsed)` for stateless steps, or `create(now, period, budget)` + `pause` / `resume` / `step_next_tick` / `advance_play` / `encode_json` / `decode_json` for pause-aware play vs single-step sessions. |
| `Animation` | `sample(frames, duration, mode, elapsed)` uses total elapsed time from the start of the clip. Frames are zero-based. Ping-pong playback visits each endpoint once per reversal. |

All quantities use U64. Durations and elapsed values must share a unit.
For deterministic replay, record the accepted simulation steps or drive playback
from a shared tick sequence. Rendering frequency remains a host choice.

Run `roc test packages/id-scene/tests/package.roc` from `pkgs/id` with the
repository compiler on the remote runner.

Viewport.contain fits a logical surface at a fractional scale when integer
scaling would waste space or refuse a smaller display. The non-limiting
extent is floored to whole pixels; if an extent would disappear, it returns
TooSmall instead. Pointer picking excludes letterbox margins and maps to
the first logical cell covered by each pixel, so some cells are not
individually selectable when the display is smaller than the canvas.
Each extent is bounded to U32; existing whole-number scaling is unchanged.
