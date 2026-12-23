# Guitar Chord & Scale Finder

Spell any chord or scale and see how to play it on a guitar in standard tuning, without a network connection. `chord C` reads "C: C major triad, C E G" with the open x32010 fingering and a fret diagram, and `scale A minor` lists A B C D E F G.

Commands work the same on every host:

- `chord F#m7`, `chord Bb maj7` or `chord Cdim7` spells the chord one letter per chord tone, gives its intervals, and shows a fingering: an open chord where a common one exists, otherwise the lowest E-shape or A-shape barre. The low E string is on the left of the diagram, `#` marks a fretted note, `o` an open string and `x` a muted one. Qualities are major, `m`, `dim`, `aug`, `sus2`, `sus4`, `7`, `maj7`, `m7`, `m7b5`, `dim7`, `6`, `m6`, `9`, `add9` and `5`, with the usual other spellings such as `min`, `M7`, `-7` and `o7`.
- `scale D dorian` lists a scale's notes, whole and half steps and degrees, and names the relative or parent major. Scales are major, minor, the other five modes, harmonic and melodic minor, major and minor pentatonic, and blues.
- `example`, `reset` and `help`.

Every fingering plays only the chord's notes, with the root in the bass; a few open seventh chords, such as x32310 for C7, leave out the fifth as guitarists usually do. The app makes no network requests.
