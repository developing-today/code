# id-replay-overlay

A zero-dependency pure Roc timeline engine for simultaneous multi-attempt
replay overlays ("Super Meat Boy" style). Hosts record attempts as sampled
frames plus a terminal outcome (`Cleared` or `Failed`), then sample every
ghost concurrently at any playback tick, project cumulative failure markers,
drive fixed-point playback controls, and serialize canonical JSON for JS
`replay-overlay.mjs`.

Use `replay: "../package.roc"` in a sibling consumer such as
[the tests](tests/package.roc).

## API overview (`Overlay`)

- **Timeline construction**:
  - `Overlay.empty` (default cap `Overlay.default_max_attempts` = `64`), `Overlay.empty_with_cap(cap)`
  - `Overlay.add_attempt(timeline, attempt)` stably sorts frames by `tick` and evicts oldest attempts when over `max_attempts`
  - `Overlay.duration_ticks(timeline)` returns the maximum tick across all frames and failure events
  - `Overlay.attempt_count(timeline)`, `is_empty(timeline)`, `cleared_count(timeline)`, `failed_count(timeline)`, and `clear_attempts(timeline)` (clears retained attempts while preserving `max_attempts`)
- **Filtering**:
  - `Overlay.filter_attempts(timeline, filter)` supports `All`, `LastN(n)`, `WinnersOnly`, `FailuresOnly`, and `ByPlayer(id)`
- **Simultaneous sampling & markers**:
  - `Overlay.sample_at(timeline, tick)` returns every ghost's status (`Waiting`, `Active`, `Cleared`, `Failed`) and linearly interpolated (overflow-safe integer) or terminal position
  - `Overlay.failure_markers(timeline, up_to_tick)` returns exact `{ x, y, attempt_id, label, cause, tick }` markers stably ordered by failure tick
- **Playback controller (fixed-point hundredths)**:
  - `Overlay.control_init`, `play`, `pause`, `toggle_play`
  - `Overlay.set_speed_x100(ctrl, speed)` clamped to `Overlay.min_speed_x100`..`Overlay.max_speed_x100` (`25..1600`, defaulting to `Overlay.default_speed_x100` = `100`; e.g. `25`, `50`, `100`, `200`, `400`, `800`, `1600`)
  - `Overlay.set_loop(ctrl, enabled)`, `playhead_tick(ctrl)`
  - `Overlay.step_ticks(ctrl, delta)`, `seek(ctrl, tick)`, `seek_clamped(ctrl, duration, tick)`
  - `Overlay.advance(ctrl, duration, dt_ticks_x100)` scales by `speed_x100 / 100`, wrapping when looping and clamping + pausing at `duration` when not looping
  - `Overlay.is_at_end(ctrl, duration)`, `reset_playhead(ctrl)` (rewinds to tick `0` and pauses), and `progress_permille(ctrl, duration)` (integer fixed-point progress in `[0, 1000]`, returning `0` for zero duration)
- **Serialization**:
  - `Overlay.status_label(status)` formats a `GhostStatus` variant as a lowercase label string
  - `Overlay.encode_json(timeline)` emits compact canonical JSON with schema `"id.replay-overlay/v1"` and properly escaped strings
- **Exported type aliases**: `Frame`, `FailureInfo`, `Outcome`, `Attempt`, `Filter`, `GhostStatus`, `GhostSample`, `FailureMarker`, `Timeline`, and `Control`.

## JSON schema

```json
{
  "schema": "id.replay-overlay/v1",
  "maxAttempts": 64,
  "durationTicks": 40,
  "attempts": [
    {
      "attemptId": "a1",
      "playerId": "p1",
      "label": "Run #1",
      "seed": 42,
      "frames": [{ "tick": 0, "x": 0, "y": 0, "state": "run" }],
      "outcome": { "kind": "cleared" }
    },
    {
      "attemptId": "a2",
      "playerId": "p2",
      "label": "Run #2",
      "seed": 43,
      "frames": [{ "tick": 0, "x": 0, "y": 0, "state": "run" }],
      "outcome": { "kind": "failed", "tick": 20, "x": 100, "y": -5, "cause": "spike" }
    }
  ]
}
```

## Testing

```bash
roc test tests/package.roc
```

The consumer suite includes `OverlayControl0225z` for playback, speed limits,
seeking and progress.
