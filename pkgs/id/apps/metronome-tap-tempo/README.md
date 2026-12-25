# Metronome & Tap Tempo

Set a steady beat and see exactly when each beat falls. Tap a tempo in, or type it; choose a time signature and which beats of the bar are accented; then list beats from the start with their times in milliseconds.

Four taps half a second apart, `taps 0 500 1000 1500`, average to 120 BPM. In 3/4 at 90 BPM, `bpm 90`, `sig 3/4` and `beats 7` list beats 666.67 ms apart with an accent on every third beat. The `example`, `help` and `reset` commands work across hosts. Initial state starts at 120 BPM in 4/4 with beat 1 accented and 0 beats listed; single-line inputs are capped at 160 UTF-8 bytes.

| Command           | What it does                                                                                          |
| ----------------- | ----------------------------------------------------------------------------------------------------- |
| `bpm 92.5`        | Sets the tempo, from 20 to 300 BPM with up to two decimals. Clears the tap run.                       |
| `tap 1500`        | Adds a tap at a time in whole milliseconds. Two or more taps set the tempo to their average interval. |
| `taps 0 500 1000` | Adds up to nine taps at once. If any is refused, none is kept.                                        |
| `tap clear`       | Clears the tap run and keeps the tempo.                                                               |
| `sig 6/8`         | Sets 1 to 16 beats of a 1, 2, 4, 8, 16 or 32 note. Accents reset to beat 1.                           |
| `accent 1 4`      | Accents those beats of the bar; `accent none` removes all accents.                                    |
| `beats 12`        | Lists the first 0 to 64 beats with bar, beat and start time.                                          |

BPM counts beats of the time signature's own unit, so 6/8 at 120 BPM is 120 eighth notes a minute.

Taps must come in order. A gap under 200 ms is faster than 300 BPM and is refused, with the run left as it was. A gap over 3 seconds starts a new run. The run keeps its latest nine taps, so the tempo is the average of up to eight intervals.

Tempo is kept in hundredths of a BPM and times in hundredths of a millisecond. Each beat's start is computed from zero and rounded half up, so long lists never drift. The app makes no network requests.

## Snapshots

`snapshot` encodes the state as six space-separated fields:
`metronome <bpm> <beats>/<unit> <accents> <taps> <show>`, where `<accents>`
and `<taps>` are comma-separated lists or `-` when empty. `restore` replays
the fields through `sig`, `bpm`, `accent`, `taps`, and `beats` from `init(0)`
and checks that `snapshot(state) == text`; otherwise it falls back to
`init(0)`.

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
`core/App.roc` contains 25 `expect` checks):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/metronome-tap-tempo/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/metronome-tap-tempo/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/metronome-tap-tempo/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/metronome-tap-tempo/stdio/build.sh
node pkgs/id/apps/metronome-tap-tempo/test-web.mjs
```

The build scripts emit `program/metronome-tap-tempo.wasm`,
`web/metronome-tap-tempo-web.wasm`, and `stdio/metronome-tap-tempo-stdio`.
