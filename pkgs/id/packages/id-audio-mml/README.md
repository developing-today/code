# ID audio MML

`Track.lower` turns an already-normalized monophonic note/rest sequence
into MIDI pitch, start tick and duration. A whole note is 64 ticks;
denominators are 1, 2, 4, 8, 16 and 32, with an optional dot adding one
half of the original length. Rests contribute to elapsed time, including
at the end, but never generate an event. There are at most 128 tokens.

Octave 4, pitch class 0 is middle C (MIDI 60). Supported octaves are 0–8
and pitch classes are C=0 through B=11. The caller must normalize
accidentals first. This is a typed lowering step, not an MML source
parser, sequencer or browser audio hook.

`Tempo.at(bpm, tick)` maps a boundary to whole microseconds at a constant
20–400 BPM. `Tempo.span` subtracts two rounded absolute boundaries, so
adjacent notes and rests sum to the same time as the whole span. The
maximum tick is 12,288, matching the longest supported track. This does
not add tempo changes or schedule playback.

`Source.parse` supports a small text subset: notes A–G and
rests R, case insensitive, with optional lengths (default quarter note)
and one optional dot. Notes start in octave four. Use `o0` through `o8` to select an absolute
octave for subsequent notes. `>` raises the octave by one, and `<` lowers it.
A step outside 0–8 is rejected at the operator byte. Octave directives
consume neither time nor a note/rest token. ASCII whitespace can
separate tokens; it does not separate a note from its length. For
example, `C r8. d32.` produces two notes over 31 ticks. Errors reject the
whole source and report zero-based byte offsets for bad symbols or
lengths. A note may have one immediate sharp (# or +) or flat (-) before
its length; the pitch is normalized into the adjacent octave where needed
without changing the running octave. Out-of-range pitches fail at the
accidental byte. Inputs are capped at 512 bytes and 128 tokens. This
constant-tempo parser rejects tempo controls and ties; use the score parser
below for those. Neither parser schedules playback.

Midi.encode returns Standard MIDI File format 0 bytes for one monophonic Track.Timeline. It preserves leading and trailing silence, sets constant tempo, and rejects invalid or overlapping events. Reference: https://midi.org/standard-midi-files .

The source starts with quarter-note default duration. An l directive,
such as l8 or l8., sets the length for subsequent notes and rests that
omit a denominator. Explicit lengths override that default for one token.
A dot on an implicit note still means one dot, even when the default
is already dotted. Changing the default does not consume time or a token.

TempoMap.at and TempoMap.span handle a supplied list of tempo changes
starting at tick zero. Changes use whole microseconds per quarter note,
as in Standard MIDI Files. They accumulate weighted tick counts before
rounding, so adjacent intervals add exactly; the older Tempo helper's
constant rational timing is unchanged. No source tempo directives or
variable-tempo MIDI export are added by this arithmetic helper.

`Midi.encode_with_tempos(timeline, changes)` writes a validated `TempoMap` into
the same format-0 file. Changes inside a held note or rest retain their tick;
at a shared tick, note-off comes first, then tempo, then note-on. Changes
beyond the track are rejected as `BadTempo`. `Midi.encode` stays compatible.

`Source.parse_with_tempos(text, initial_bpm)` also accepts `t20` through `t400`
(case insensitive). A directive applies at the current tick, after preceding notes
and rests; the last directive at a tick wins. It returns both timeline and tempo
map for `Midi.encode_with_tempos`; `Source.parse` keeps the older grammar.
The score parser also joins adjacent notes of the same normalized pitch
with `&`. For example, `c8&t60 c8 r8` at 120 BPM is one held note with
a tempo change at its midpoint, followed by a rest. A tie across a rest
or a different pitch is rejected with the tie's byte offset.

Arrangement.repeat copies a normalized, monophonic timeline from one to
128 times. It keeps the original phrase's leading/trailing silence and
inserts the requested silence only between copies (nothing after the
last). Output remains limited to 128 events and 12,288 ticks, so it can
be passed to Midi.encode. A source with overlapping, unordered, invalid
or out-of-range events is rejected, not clipped. Tempo maps and looping
playback are separate concerns; this returns only a finite timeline.

Arrangement.repeat_with_tempos copies a validated tempo map alongside the
phrase. The original opening tempo is restored at each new copy. In a gap,
the preceding phrase's final tempo remains in effect. With zero gap the
new opening tempo wins over an end marker at the same tick, so the output
remains strictly ordered and suitable for Midi.encode_with_tempos.
A map with more than 128 effective changes is refused rather than trimmed.

`Arrangement.transpose(timeline, Up|Down, semitones)` shifts pitch without
changing tick positions, note lengths, or silence. It validates the input
phrase and rejects the whole operation if a note would fall outside MIDI
0–127, giving the zero-based note index. Tempo maps are separate and can
be passed through unchanged to the exporter.

`Arrangement.stretch(timeline, factor)` lengthens a phrase by a whole-number
factor from 1 through 128. It scales note starts, durations, and all
silence exactly without changing pitch. A result exceeding 12,288 ticks is
rejected. This does not rewrite a separate tempo map or schedule playback.

`Arrangement.stretch_with_tempos` also scales existing tempo-change tick
positions with the phrase. BPM values stay the same; the performance
becomes longer instead of playing faster at a changed tempo. The map must
start at tick zero and may have a final change at, but not after, the end.

`Arrangement.concat_with_tempos(left, right, gap)` joins two scores while
preserving silence. The first score's tempo stays active through the
gap; at a shared tick the second opening tempo wins. Each tempo map must
stay inside its own phrase, and the combined map has at most 128 entries.

`Arrangement.clip(phrase, start, stop)` extracts a half-open tick
window and rebases its start to zero. Notes crossing either boundary
are shortened, edge and inner silence are kept, and invalid ranges or
malformed input are refused. It clips a monophonic note timeline only;
it does not transform a tempo map or play audio.

`Arrangement.clip_with_tempos(score, start, stop)` applies the same
clipping to the note timeline and seeds output tick zero with the BPM
active at the source start tick. Strictly interior changes are rebased;
the stop boundary is excluded. Empty clips keep their opening tempo.
Invalid or out-of-source tempo markers are rejected before returning a
score. This preserves tempo directions and exact tick positions.

`Arrangement.retrograde(timeline)` mirrors note intervals around the
timeline duration, swapping leading and trailing silence. Note pitches and
durations are unchanged, and running it twice restores the original
validated timeline. This does not transform a separate tempo map.

`Arrangement.retrograde_with_tempos(score)` mirrors the intervals during
which each BPM is active as well as the notes. Elapsed time for the whole
score is preserved. A terminal marker has no interval and is dropped on
nonempty scores; a zero-length score retains its opening tempo.

`TempoMap.bpm_at(changes, tick)` returns the BPM in effect at the tick.
A tempo change is active at its exact tick and stays active until the next
change. The independent `TempoMap.at` API returns elapsed microseconds,
not BPM; both validate the full map.

`TempoMap.tick_at(changes, microseconds, end_tick)` returns the greatest
tick whose rounded elapsed time is no greater than the requested time.
The end boundary is inclusive; requests past it return `Outside`.
The timing and rounding convention is the same as `TempoMap.at`.

`TempoMap.spans(changes, start, stop)` returns tempo intervals clipped to
the half-open tick range, keeping absolute tick positions. It retains
explicit equal-tempo boundaries, rejects malformed maps even for an
empty range, and does not play or rewrite the score.
### Helper queries and constants
- `Track`: `duration_ticks(length)` returns exact tick duration for a supported
  length; `empty` is the zero-event, zero-tick timeline; `is_empty`,
  `event_count`, `active_ticks`, and `silence_ticks` inspect a lowered
  `Timeline`; `midi_pitch(octave, pitch_class)` converts validated `0..=8` and
  `0..=11` values into MIDI pitch; `pitch_range(timeline)` returns
  `Try({ low : U64, high : U64 }, [Empty])`.
- `Source`: `max_bytes` (`512`), `max_tokens` (`128`), `min_bpm` (`20`), and
  `max_bpm` (`400`) expose parser bounds; `remaining_bytes(text)` returns
  remaining UTF-8 byte budget (saturating at `0`); `is_valid_bpm(bpm)` checks
  `20..=400`; `is_valid_source(text)` checks constant-tempo MML validity;
  `tempo_count(score)` counts tempo-map entries on a parsed `Score`.
- `Midi`: `ticks_per_quarter` (`16`) and `header_size` (`22`, 14-byte `MThd` +
  8-byte `MTrk` prefix) expose SMF constants; `microseconds_per_quarter(bpm)`
  converts `20..=400` BPM via `60000000 / bpm` (else `BadTempo`); `vlq_len(ticks)`
  returns `1` for `< 128` and `2` otherwise; `track_data_size(smf)` validates
  the `MThd`/`MTrk` header and total byte length, returning the `MTrk` payload
  byte count (or `BadTimeline`).
- `Arrangement`: `concat(first, second, gap)` joins two validated timelines
  with an optional silent gap (enforcing `12,288` ticks and `128` events);
  `max_repeats(phrase, gap)` computes the maximum valid repeat count in
  `0..=128` (returning `0` on invalid input); `transpose_headroom(phrase)`
  returns `Try({ up : U64, down : U64 }, Failure)` before hitting MIDI `0..=127`
  (`{ up: 127, down: 127 }` for a valid silent phrase).
## Additional exported helpers, constants, and nominal types
- **`Source`**: constants `max_bytes`, `max_tokens`, `min_bpm`, `max_bpm`;
  helpers `remaining_bytes(text)`, `is_valid_bpm(bpm)`, `is_valid_source(text)`,
  and `tempo_count(score)`. Exported nominal types: `Failure`
  (`TooManyBytes`, `TooManyTokens`, `UnexpectedByte(U64)`, `BadLength(U64)`,
  `BadOctave(U64)`, `BadAccidental(U64)`, `TrackError(Track.Failure)`),
  `TempoFailure` (`SourceError(Failure)`, `InvalidInitialTempo`,
  `BadTempo(U64)`, `TooManyTempos(U64)`, `BadTie(U64)`), and `Score`
  (`{ timeline, tempos }`).
- **`Track`**: helpers `duration_ticks(length)`, `is_empty(timeline)`,
  `event_count(timeline)`, `active_ticks(timeline)`, `silence_ticks(timeline)`,
  `midi_pitch(octave, pitch_class)`, and `pitch_range(timeline)` (returning
  `Try({ low, high }, [Empty])`). Exported nominal types: `Length`
  (`{ denominator, dotted }`), `Tone` (`{ octave, pitch_class, length }`),
  `Token` (`Note(Tone)`, `Rest(Length)`), `NoteEvent`
  (`{ start_tick, duration_ticks, midi }`), `Timeline`
  (`{ events, length_ticks }`), and `Failure` (`TooManyTokens`,
  `InvalidLength`, `InvalidPitch`).
- **`Arrangement`**: helpers `max_repeats(timeline, gap)` (maximum valid repeat
  count in `0..=128` fitting the 12,288-tick and 128-event bounds) and
  `transpose_headroom(timeline)` (returns `Try({ up, down }, Failure)` for safe
  semitone shifts within MIDI `0..=127`). Exported nominal types: `Failure`
  (`InvalidCount`, `InvalidGap`, `InvalidPhrase`, `BadEvent(U64)`,
  `OutputTooLong`, `TooManyEvents`), `Direction` (`Up`, `Down`),
  `TransposeFailure`, `ClipFailure`, `StretchFailure`, `Score`, `TempoFailure`,
  `ClipScoreFailure`, and `StretchScoreFailure`.
- **`Midi`**: constants `ticks_per_quarter`, `header_size`; helpers
  `microseconds_per_quarter(bpm)`, `vlq_len(delta)`, and
  `track_data_size(bytes)`. Exported nominal type: `Failure` (`BadTempo`,
  `BadTimeline`, `BadEvent(U64)`).
- **`Tempo` and `TempoMap`**: `Tempo.Failure` (`InvalidTempo`,
  `OutsideTrackLimit`, `ReversedSpan`); `TempoMap.Change` (`{ tick, bpm }`),
  `TempoMap.Failure` (`InvalidMap`, `Outside`, `Reversed`), and
  `TempoMap.Span` (`{ start, stop, bpm }`).

### Time a selection without editing the score

Use `TempoMap.spans` to draw the tempo boundaries in a selection, and
`TempoMap.span(changes, start, stop)` for its duration in microseconds.
For a relative playhead, subtract the selection's absolute start time
from each absolute tick boundary, or call `span` from the selection
start to that tick. This uses the same rounding for every boundary.

For example, with 120 BPM starting at tick 0 and 60 BPM starting at
tick 16, the selection [8, 24) lasts 750,000 microseconds. Its tempo
changes at tick 16, which is 250,000 microseconds into the selection.
The reported spans still use absolute ticks: [8, 16) and [16, 24).

Use `Arrangement.clip_with_tempos` instead when exporting a stand-alone
selection that starts at tick zero. Its rebased timing may differ by one
microsecond from a span measured on the original score because absolute
boundaries are rounded before subtraction.

## Exported Module Surface

- **`Track`** (types: `Length`, `Tone`, `Token`, `NoteEvent`, `Timeline`, `Failure`): `lower`, `duration_ticks`, `max_tokens`, `is_empty`, `event_count`, `active_ticks`, `silence_ticks`, `midi_pitch`, `pitch_range` (`Empty`), `note_at_tick` (`Silent`), `transpose_up` (`OutOfRange`), `transpose_down` (`OutOfRange`).
- **`Tempo`** (type: `Failure`): `ticks_per_beat` (`16`), `max_tick` (`12_288`), `at`, `span`, `is_valid_bpm`, `micros_per_quarter`, `micros_per_tick`, `beats_to_ticks`, `beat_microseconds` (`U64 -> Try(U64, Failure)`), `measure_microseconds` (`U64, U64 -> Try(U64, Failure)`, returning `InvalidTempo` or `OutsideTrackLimit`).
- **`Source`** (types: `Failure`, `TempoFailure`, `Score`): `parse`, `parse_with_tempos`, `max_bytes`, `max_tokens`, `min_bpm`, `max_bpm`, `remaining_bytes`, `is_valid_bpm`, `is_valid_source`, `tempo_count`.
- **`Midi`** (type: `Failure`): `encode`, `encode_with_tempos`, `ticks_per_quarter`, `header_size`, `max_ticks`, `max_events`, `is_valid_bpm`, `is_valid_smf`, `encoded_size`, `microseconds_per_quarter`, `vlq_len`, `track_data_size`.
- **`TempoMap`** (types: `Change`, `Failure`, `Span`): `at`, `span`, `bpm_at`, `tick_at` (`Outside`), `spans`, `is_valid`, `change_count`, `constant`.
- **`Arrangement`** (types: `Failure`, `Direction`, `TransposeFailure`, `ClipFailure`, `StretchFailure`, `Score`, `TempoFailure`, `ClipScoreFailure`, `StretchScoreFailure`, `PitchBounds`): `repeat`, `repeat_with_tempos`, `max_repeats`, `transpose`, `transpose_headroom`, `stretch`, `stretch_with_tempos`, `max_stretch`, `concat`, `concat_with_tempos`, `clip`, `clip_with_tempos`, `retrograde`, `retrograde_with_tempos`, `is_silent`, `note_count`, `sounding_ticks`, `pitch_bounds`.

## Testing

Run with the repository-pinned Roc compiler on Fleet:

```sh
roc test pkgs/id/packages/id-audio-mml/tests/package.roc
```

`tests/package.roc` currently exports `[Consumer, ArrangementConsumer]`
(`tests/Consumer.roc` with 52 `expect` assertions and
`tests/ArrangementConsumer.roc` with 35 `expect` assertions). One additional
on-disk test module — `tests/TempoMap0110z.roc` (6 `expect` assertions) — is
present under `tests/` but is not yet exported by `tests/package.roc`, so
`roc test` does not execute it until it is wired into `tests/package.roc`.
