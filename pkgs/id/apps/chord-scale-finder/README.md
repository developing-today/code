# Guitar Chord & Scale Finder

Spell any chord or scale and see how to play it on a guitar in standard tuning, without a network connection. `chord C` reads `C: C major triad, C E G` with the open `x 3 2 0 1 0` fingering and a fret diagram, and `scale A minor` lists `A natural minor: A B C D E F G`.

## Commands and limits

Commands work the same on every host. Single-line inputs are capped at 200 UTF-8 bytes; multiline input is rejected. Invalid inputs keep the previous result intact.

- `chord <root>[quality]` (for example `chord C`, `chord F#m7`, `chord Bb maj7`, `chord Cdim7`) — joins all tokens after `chord`, accepts roots `A`–`G` (case-insensitive) with optional `#` or `b`, spells the chord one letter per chord tone, shows intervals and semitones, and draws a guitar fingering.
  - Qualities are **case-sensitive** (for example `M7` is major seventh while `m7` is minor seventh): major (`""`, `maj`, `M`, `major`), minor (`m`, `min`, `minor`, `-`), `dim` (`o`), `aug` (`+`), `sus2`, `sus4` (`sus`), `7` (`dom7`), `maj7` (`M7`), `m7` (`min7`, `-7`), `m7b5` (`m7-5`), `dim7` (`o7`), `6`, `m6`, `9`, `add9`, and `5`.
- `scale <root> [mode]` (for example `scale C`, `scale A minor`, `scale D dorian`, `scale E harmonic minor`) — accepts roots `A`–`G` (case-insensitive) with optional `#` or `b`; omitting the mode defaults to `major`. Multi-word names match case-insensitively with spaces or hyphens.
  - Supported scales: `major` (alias `ionian`), `minor` (aliases `aeolian`, `natural-minor`), `dorian`, `phrygian`, `lydian`, `mixolydian`, `locrian`, `harmonic-minor`, `melodic-minor`, `major-pentatonic` (alias `pentatonic`), `minor-pentatonic`, and `blues`.
  - Output lists spelled notes, step pattern (`W`, `H`, `WH`) with semitones, and degrees. `major` also reports its `Relative minor`, `minor` reports its `Relative major`, and the other five diatonic modes report their `Parent major`; harmonic minor, melodic minor, pentatonic, and blues scales omit that line.
- `example` (`chord C`), `reset`, and `help`.

## Fingerings, snapshots, and hosts

The low E string is on the left of the diagram; `#` marks a fretted note, `o` an open string, and `x` a muted string. Sixteen common open-position shapes are built in (`C`, `Cmaj7`, `C7`, `Cadd9`, `D`, `Dm`, `D7`, `Dm7`, `Dmaj7`, `Dsus2`, `Dsus4`, `G`, `G7`, `G6`, `Fmaj7`, `B7`); all other chords use the lowest-top-fret movable E-shape or A-shape barre. Every fingering plays only the chord's notes with the root in the bass; chords of four or more notes may omit the perfect fifth, such as `x 3 2 3 1 0` for `C7`.

`snapshot` writes the canonical command (`chord <Root><suffix>` or `scale <Root> <key>`); `restore` replays valid `chord ` or `scale ` snapshots and falls back to a fresh session otherwise.

## Platforms and build

Declared in `app.toml` (`id = "chord-scale-finder"`, `version = "0.1.0"`, `primary_genre = "music"`, `genres = ["music", "utility"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/chord-scale-finder"`):

- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/chord-scale-finder-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`core/App.roc` defines `wants = |_model| "{}"`)
- **Tests:** 44 inline `expect` tests in `core/App.roc` (`roc test core/main.roc`)

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
node test-web.mjs
```

## Challenge mode

`challenge` (or `challenge <seed>`) starts a seeded 9-round arcade quiz:
level 1 major/minor triads on natural roots, level 2 seventh and altered triads with accidentals, level 3 scales. Answer the spelled notes, like `answer F# A C# E` (case, spaces and commas are ignored; spelling matters).
Correct answers pay 50 + 50 per level plus a streak bonus; the goal is
600 points with 3 lives. `hint` costs 25 points once per round, `next`
skips a round (after the end it starts the next seed), `restart` retries
the seed, and `guess` is an alias for `answer`. The view declares a
`[Challenge] [Hint] [Next] [Help]` button row for the default-controls
deck, auto text box and Quake terminal. With no challenge running the
snapshot is exactly the legacy form; a challenge snapshot prefixes its
numeric state (`challenge-state …`) ahead of the same legacy text, and
legacy snapshots restore unchanged.
