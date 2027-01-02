# Guitar Chord & Scale Finder

Spell any chord or scale and see how to play it on a guitar in standard tuning, without a network connection. `chord C` reads `C: C major triad, C E G` with the open `x 3 2 0 1 0` fingering and a fret diagram, and `scale A minor` lists `A natural minor: A B C D E F G`.

## Commands and limits

Commands work the same on every host. Single-line inputs are capped at 200 UTF-8 bytes; multiline input is rejected. Invalid inputs are a loud `ERROR:` and keep the previous result and game state intact.

- `chord <root>[quality]` (for example `chord C`, `chord F#m7`, `chord Bb maj7`, `chord Cdim7`) — joins all tokens after `chord`, accepts roots `A`–`G` (case-insensitive) with optional `#` or `b`, spells the chord one letter per chord tone, shows intervals and semitones, and draws a guitar fingering.
  - Qualities are **case-sensitive** (for example `M7` is major seventh while `m7` is minor seventh): major (`""`, `maj`, `M`, `major`), minor (`m`, `min`, `minor`, `-`), `dim` (`o`), `aug` (`+`), `sus2`, `sus4` (`sus`), `7` (`dom7`), `maj7` (`M7`), `m7` (`min7`, `-7`), `m7b5` (`m7-5`), `dim7` (`o7`), `6`, `m6`, `9`, `add9`, and `5`.
- `scale <root> [mode]` (for example `scale C`, `scale A minor`, `scale D dorian`, `scale E harmonic minor`) — accepts roots `A`–`G` (case-insensitive) with optional `#` or `b`; omitting the mode defaults to `major`. Multi-word names match case-insensitively with spaces or hyphens.
  - Supported scales: `major` (alias `ionian`), `minor` (aliases `aeolian`, `natural-minor`), `dorian`, `phrygian`, `lydian`, `mixolydian`, `locrian`, `harmonic-minor`, `melodic-minor`, `major-pentatonic` (alias `pentatonic`), `minor-pentatonic`, and `blues`.
  - Output lists spelled notes, step pattern (`W`, `H`, `WH`) with semitones, and degrees. `major` also reports its `Relative minor`, `minor` reports its `Relative major`, and the other five diatonic modes report their `Parent major`; harmonic minor, melodic minor, pentatonic, and blues scales omit that line.
- `example` (`chord C`), `reset`, and `help`.

## Fingerings, snapshots, and hosts

The low E string is on the left of the diagram; `#` marks a fretted note, `o` an open string, and `x` a muted string. Sixteen common open-position shapes are built in (`C`, `Cmaj7`, `C7`, `Cadd9`, `D`, `Dm`, `D7`, `Dm7`, `Dmaj7`, `Dsus2`, `Dsus4`, `G`, `G7`, `G6`, `Fmaj7`, `B7`); all other chords use the lowest-top-fret movable E-shape or A-shape barre. Every fingering plays only the chord's notes with the root in the bass; chords of four or more notes may omit the perfect fifth, such as `x 3 2 3 1 0` for `C7`.

`snapshot` writes the canonical command (`chord <Root><suffix>` or `scale <Root> <key>`); `restore` replays valid `chord ` or `scale ` snapshots and falls back to a fresh session otherwise. The host seed from `init` is the pending challenge seed (folded into 1–100000000); it is not stored in a legacy snapshot.

## Host ABI & Platform Contracts

Declared in `pkgs/id/apps/chord-scale-finder/app.toml` and verified against `core/App.roc` and the host adapters (conforms to the [`roc-world` ABI](../../examples/roc-world/ABI.md) and [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md)):

- **Manifest & Routing:** `id = "chord-scale-finder"`, `name = "Guitar Chord & Scale Finder"`, `version = "0.1.0"`, `primary_genre = "music"`, `genres = ["music", "utility"]`, `[program]` `kind = "roc-world"` (`source = "program/"`), `[interfaces.web]` `mode = "adapter"` (`route = "/chord-scale-finder"`), `wasm_bundle = "web/chord-scale-finder-web.wasm"`.
- **Supported Platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`).
- **Purity & Permissions:** `purity = "pure"`, `permissions = []`, matching `wants = |_model| "{}"` at `core/App.roc:45` (118 inline `expect` tests; exports the 8-field `program` record `init`, `update`, `view`, `layout`, `records`, `wants`, `snapshot`, `restore`).
- **Adapter Bindings:** `program/main.roc` and `web/main.roc` export `program = App.program`; `stdio/main.roc` exports `program = App.stdio_program`.

Build and test commands (from repository root):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/chord-scale-finder/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/chord-scale-finder/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/chord-scale-finder/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/chord-scale-finder/stdio/build.sh
nix develop ./pkgs/id --command node pkgs/id/apps/chord-scale-finder/test-web.mjs
```

## Challenge mode

`challenge` (or `challenge <seed>`) starts a seeded 9-round arcade quiz:
level 1 major/minor triads on natural roots, level 2 seventh and altered
triads with accidentals, level 3 scales (crossing a level announces
"Level up!"). The view states the GOAL and DANGER up front: reach the
tier goal in 9 rounds, and a wrong answer costs a life. Difficulty
tiers run easy / relaxed / standard / hard / expert (goals 900 / 1050 /
1200 / 1350 / 1500; lives 5 / 4 / 3 / 3 / 2, starting at standard).
Winning escalates the next game a tier and losing eases it — even when
the player names the seed, so seed choice cannot dodge the adjustment —
while quitting keeps the tier, so quit-farming cannot ease it. Answer
the spelled notes, like `answer F# A C# E` (case, spaces and commas are
ignored; spelling matters). Correct answers pay 50 + 50 per level plus
a streak bonus (perfect play scores 1650, so even the easiest goal
cannot be reached by skipping to the level-3 rounds); finishing reports
a grade (S ≥ goal + 300, A ≥ goal, B ≥ ¾ goal, C ≥ ½ goal, D ≥ ¼ goal,
else F), and the view warns "⚠ Danger" on the last life and when the
goal is out of reach. `hint` costs 25 points once per round — what the
score cannot pay yet is owed from the next correct answer and survives
skips, so a round-1 hint is never free. `next` skips a round without
revealing its answer (after the end it starts the next seed at the
adjusted tier, wrapping 100000000 → 1), `quit` ends the game with no
win, and `restart` retries the seed once the game has ended (mid-game
it, re-dealing with `challenge`, and `reset` are refused — reset would
refund lives and hint debt). Restart and re-naming the seed just played
deal fresh questions at the next attempt, so quitting, looking every
prompt up in the finder and restarting cannot replay a memorised board;
a loss eases only on the next seed, never on the retry. `guess` is an
alias for `answer`. Chord/scale/example lookups pause during a round
and the previous lookup is hidden until the game ends, so the finder
cannot spell the answer for you. Junk — unknown commands, wrong arity,
empty, multiline or over-200-byte input — is a loud `ERROR:` with zero
state change. The view declares a state-aware verbatim button row —
`Buttons: challenge | example | reset | help` before a game,
`Buttons: hint | next | quit | help` during one, `Buttons: next |
restart | example | reset | help` after — whose entries are exact
accepted commands in that state. With no challenge running the snapshot
is exactly the legacy form; a challenge snapshot prefixes its numeric
state (`challenge-state …`, hint field packing debt and hinted as
`debt * 2 + hinted` and a final field packing `attempt * 5 + tier`, so
older snapshots decode as attempt 0 on the standard tier, and an old
quit recorded as a loss with lives left restores as a quit) ahead of
the same legacy text, and legacy snapshots restore unchanged.
`challenge-state` is restored by the host only — typing it is refused —
and only reachable states validate (score caps by round, a new-format
win must reach its tier goal, lives fit the tier); a win recorded under
the old 600 goal still restores as a win.

## Manifest Drift Audit

Audited at base `4c92801bac0e77dbef0873ed23f77ad694a6666b` (run `20270101-221528z`, model `Gemini`, `2027-01-01T22:15:28Z` / `2027-01-01T16:15:28-06:00`, seed `Gemini|2027-01-01T22:15:28Z|2027-01-01T16:15:28-06:00`):

- **Manifest:** `app.toml` parses cleanly (`tomllib`).
- **Identity:** `id = "chord-scale-finder"`, `name = "Guitar Chord & Scale Finder"`, `version = "0.1.0"`.
- **Classification:** `primary_genre = "music"`, `genres = ["music", "utility"]`.
- **Program & Interface:** `program.kind = "roc-world"`, `program.source = "program/"`, `interfaces.web.mode = "adapter"`, `interfaces.web.route = "/chord-scale-finder"`.
- **Platforms:** 8 declared (`roc-world, roc-web-wasm, roc-stdio, roc-html, roc-gopher, roc-gemini, roc-telnet, roc-ssh`), `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/chord-scale-finder-web.wasm"`.
- **Purity & Permissions:** `purity = "pure"`, `permissions = []`.
- **Source Verification (`core/App.roc`):** `wants = |_model| "{}"` (lines 45-45); **118** inline `expect` blocks.
- **Drift Result:** **0 code/manifest drift** detected between `app.toml` and `core/App.roc`.
