# Metronome & Tap Tempo

Set a steady beat and see exactly when each beat falls. Tap a tempo in, or type it; choose a time signature and which beats of the bar are accented; then list beats from the start with their times in milliseconds. Or play it: `challenge` starts a tap-along game at the current tempo (or `challenge 90` picks one), and your taps are scored against the target beat — accuracy, streak and a grade (S/A/B/C/D). Five taps averaging at least 90% accuracy clear the tempo, and `next` raises the target by 12 BPM; `hint` states the beat length and the streak tolerance. The panel ends with a button row: `[Tap tap] [Challenge challenge] [Next next] [Hint hint] [Help help]`.

Four taps half a second apart, `taps 0 500 1000 1500`, average to 120 BPM. In 3/4 at 90 BPM, `bpm 90`, `sig 3/4` and `beats 7` list beats 666.67 ms apart with an accent on every third beat. In a challenge at 120 BPM, `taps 0 500 1000 1500 2000` scores 100% accuracy, streak 4, grade S, and unlocks `next` at 132 BPM. The `example`, `help` and `reset` commands work across hosts. Initial state starts at 120 BPM in 4/4 with beat 1 accented and 0 beats listed; single-line inputs are capped at 160 UTF-8 bytes.

| Command           | What it does                                                                                          |
| ----------------- | ----------------------------------------------------------------------------------------------------- |
| `bpm 92.5`        | Sets the tempo, from 20 to 300 BPM with up to two decimals. Clears the tap run and any challenge.     |
| `tap 1500`        | Adds a tap at a time in whole milliseconds. Two or more taps set the tempo to their average interval (in a challenge they are scored instead). |
| `taps 0 500 1000` | Adds up to nine taps at once. If any is refused, none is kept.                                        |
| `tap clear`       | Clears the tap run and keeps the tempo (in a challenge, retries the same target).                     |
| `sig 6/8`         | Sets 1 to 16 beats of a 1, 2, 4, 8, 16 or 32 note. Accents reset to beat 1.                           |
| `accent 1 4`      | Accents those beats of the bar; `accent none` removes all accents.                                    |
| `beats 12`        | Lists the first 0 to 64 beats with bar, beat and start time.                                          |
| `challenge`       | Starts a tap-along challenge at the current tempo; `challenge 90` picks a target from 40 to 240 BPM; `challenge off` ends it. |
| `next`            | After five taps at 90% accuracy or better, raises the target by 12 BPM (top tempo 240) and clears the run. Refused before the goal. |
| `hint`            | States the target beat length and how close each gap must be to hold the streak.                      |

BPM counts beats of the time signature's own unit, so 6/8 at 120 BPM is 120 eighth notes a minute.

Taps must come in order. A gap under 200 ms is faster than 300 BPM and is refused, with the run left as it was. A gap over 3 seconds starts a new run. The run keeps its latest nine taps, so the tempo is the average of up to eight intervals.

Challenge scoring is derived from the tap run and the target, with no extra state: accuracy is 100 minus the mean gap error as a percentage of the target beat, the streak counts trailing gaps within 8% of the beat, and the grade is S at 97%+, A at 90%+, B at 80%+, C at 70%+, else D (pending until four gaps are in). While a challenge runs the tempo stays on the target instead of following the taps; `bpm` or `challenge off` returns to the plain metronome.

Tempo is kept in hundredths of a BPM and times in hundredths of a millisecond. Each beat's start is computed from zero and rounded half up, so long lists never drift. The app makes no network requests.

## Snapshots

`snapshot` encodes the state as seven space-separated fields:
`metronome <bpm> <beats>/<unit> <accents> <taps> <show> <target>`, where
`<accents>` and `<taps>` are comma-separated lists or `-` when empty and
`<target>` is the challenge tempo or `0` for none. `restore` replays the
fields through `sig`, `bpm`, `accent`, `challenge` (before the taps, so they
score rather than set the tempo), `taps`, and `beats` from `init(0)` and
checks that `snapshot(state) == text`; otherwise it falls back to `init(0)`.
A legacy six-field snapshot without `<target>` still restores, as no
challenge.

## Manifest and capabilities

In `app.toml`, `metronome-tap-tempo` declares `primary_genre = "calculator"`,
`genres = ["calculator", "everyday-tool"]`, `route = "/metronome-tap-tempo"`
(`mode = "adapter"`), `supported = ["roc-world", "roc-web-wasm", "roc-stdio",
"roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`,
`default_surface = "semantic"`, `line_mode = true`,
`wasm_bundle = "web/metronome-tap-tempo-web.wasm"`, `purity = "pure"`, and
`permissions = []`. `wants` returns `"{}"`.

## Build and test

From the repository root (remote CI is the supported verification path;
`core/App.roc` contains 40 `expect` checks):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/metronome-tap-tempo/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/metronome-tap-tempo/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/metronome-tap-tempo/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/metronome-tap-tempo/stdio/build.sh
node pkgs/id/apps/metronome-tap-tempo/test-web.mjs
```

The build scripts emit `program/metronome-tap-tempo.wasm`,
`web/metronome-tap-tempo-web.wasm`, and `stdio/metronome-tap-tempo-stdio`.
