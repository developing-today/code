# Rhythm Lanes

A four-lane rhythm game for `id`. Notes fall down four lanes toward a line, and you tap the lane as each note reaches it: `d`, `f`, `j` and `k` (or `1` to `4`, or `tap 1` to `tap 4`).

The chart comes from the seed. After a four-beat lead-in, each of 48 beats, 8 ticks apart, holds a note in one of the four lanes or a rest, so a chart has about 32 notes. While play is in progress (`!over(model)`), `wants` subscribes to `time.tick:50`
(50 ms per tick, so a beat lasts 400 ms) and clears the subscription once the chart
ends; `tick` and `step N` (up to 1000) move the clock without a host.

Judging uses the tick count only:

- **Perfect:** within one tick of the beat, 300 points.
- **Good:** within three ticks, 100 points, reported as **early** or **late** so you can correct your timing.
- **Stray:** tapping a lane with no note due breaks your combo, so mashing every lane cannot farm hits.
- **Miss:** a note more than three ticks past the line. A miss resets the combo.
- **Combo:** each hit in a row adds a tenth to the points of the next, up to four times.

A tap with no note in its window is a stray and changes nothing. At the end the panel shows a grade from accuracy, where a perfect counts 3, a good 1 and a miss 0: S from 95 percent, A from 85, B from 70, C from 50, D below.

The same seed and the same taps on the same ticks always give the same score, because nothing reads the wall clock. A snapshot holds the seed, the clock, the score and combo, and one judgement per note; the chart is rebuilt from the seed. A snapshot that play could not reach, such as a note past the line left unjudged, restores a new game.

Records are JSON with the tick, score, combo, best combo, counts of each judgement and accuracy, plus an `app_result` block of kind `score`. `test-web.mjs` plays random tap scripts at three skill levels on four seeds and checks every tick against an independent JavaScript model.

The web adapter plays no sound. A beat-clock audio cue in `id-live` that follows the tick index would let a page play the chart in time; it is not part of this app.

## Manifest, build, and test (`app.toml`)

- **App ID & version:** `id = "rhythm-lanes"`, `version = "0.1.0"`.
- **Route & bundle:** `[interfaces.web]` serves `/rhythm-lanes` (`mode = "adapter"`)
  using `wasm_bundle = "web/rhythm-lanes-web.wasm"`.
- **Platforms:** `supported = ["roc-world", "roc-web-wasm", "roc-stdio"]`,
  with `default_surface = "text"` and `line_mode = false`.
- **Capabilities:** `purity = "impure"`, `permissions = ["time.tick"]`.
- **Build scripts:** `program/build.sh` (`roc-world`), `web/build.sh` (`roc-web-wasm`),
  and `stdio/build.sh` (`roc-stdio`).

```sh
# Run the 30 inline `expect` tests in game/Game.roc
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
node test-web.mjs
```
