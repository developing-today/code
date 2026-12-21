# Metronome & Tap Tempo

Set a steady beat and see exactly when each beat falls. Tap a tempo in, or type it; choose a time signature and which beats of the bar are accented; then list beats from the start with their times in milliseconds.

Four taps half a second apart, `taps 0 500 1000 1500`, average to 120 BPM. In 3/4 at 90 BPM, `bpm 90`, `sig 3/4` and `beats 7` list beats 666.67 ms apart with an accent on every third beat. The `example` and `reset` commands work across hosts.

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
