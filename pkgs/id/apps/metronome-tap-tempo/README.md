# Metronome & Tap Tempo

Set a steady beat and see exactly when each beat falls. Tap a tempo in, or type it; choose a time signature and which beats of the bar are accented; then list beats from the start with their times in milliseconds. Or play it: `challenge` starts a fresh tap-along game at the current tempo (or `challenge 90` picks one), and your taps are scored against the target beat — accuracy, streak, a grade (S/A/B/C/D/E/F, provisional until the round is judged), banked points and lives. The panel always shows GOAL, DANGER and SCORE lines, hides the exact beat length during a challenge, and ends with a declared `Buttons: [...]` row whose entries are verbatim commands that succeed and do something in the current state (for example `Buttons: [challenge] [help]` before a game, `[hint]` only inside a round with no unpaid hint debt, `[retry]` only when there is a run to clear, `[next]` only once a round is cleared; the deck, text box and terminal all drive the same commands exactly as written). Commands are case-insensitive, with aliases (`tempo`, `signature`, `accents`, `play`/`start`, `advance`, `clue`, `clear`/`again`, `restart`); unknown commands are named in the refusal, wrong-arity commands show their usage, every refusal is a loud `ERROR:` and none of them changes any game state.

Taps spaced evenly in the plain metronome average to the tempo their spacing implies. In 3/4 at 90 BPM, `bpm 90`, `sig 3/4` and `beats 7` list beats 666.67 ms apart with an accent on every third beat. In a challenge you tap on the beat with `tap <ms>`; the round is judged as soon as the required taps are in. The `example`, `help` and `reset` commands work across hosts; `example` is refused during a challenge (it would abandon the round and show a worked spacing), and `reset`/`restart` clears the game and tap run but keeps your tempo, signature, accents, listed beats, seed and any unpaid hint debt. Seed 0 starts at 120 BPM in 4/4 with beat 1 accented and 0 beats listed; other seeds start at a different tempo and step differently on `next`, so replays vary. Single-line inputs are capped at 160 UTF-8 bytes.

| Command               | What it does                                                                                                                                                                                                                                                                                                                                                                            |
| --------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `bpm 92.5`            | Sets the tempo, from 20 to 300 BPM with up to two decimals. Clears the tap run and any challenge.                                                                                                                                                                                                                                                                                       |
| `tap 1500`            | Adds a tap at a time in whole milliseconds. Two or more taps set the tempo to their average interval (in a challenge they are scored instead).                                                                                                                                                                                                                                          |
| `taps 0 700 1400`     | Adds up to nine taps at once. If any is refused, none is kept.                                                                                                                                                                                                                                                                                                                          |
| `tap clear` / `retry` | Clears the tap run. In a challenge, retrying a judged miss is free, forfeiting a bad unjudged run costs a life, and a cleared round cannot be cleared.                                                                                                                                                                                                                                  |
| `sig 6/8`             | Sets 1 to 16 beats of a 1, 2, 4, 8, 16 or 32 note. Accents reset to beat 1.                                                                                                                                                                                                                                                                                                             |
| `accent 1 4`          | Accents those beats of the bar; `accent none` removes all accents.                                                                                                                                                                                                                                                                                                                      |
| `beats 12`            | Lists the first 0 to 64 beats with bar and beat; start times are shown outside a challenge and hidden during one.                                                                                                                                                                                                                                                                       |
| `challenge`           | Starts a fresh game (score 0, three lives, level 1) at the current tempo; `challenge 90` picks a target from 40 to 240 BPM; `challenge off` ends the game. An unpaid hint debt carries into the fresh game.                                                                                                                                                                             |
| `next`                | After a cleared round, raises the target by 8, 12 or 16 BPM depending on seed and level (top tempo 240) and clears the run. Clearing 240 BPM wins; `next` then starts a victory lap with a 250-point bonus and a life back (only when points were actually banked for the win, so a legacy snapshot of a cleared top round earns neither). Refused before the goal and after game over. |
| `hint`                | Only inside a challenge round, one unpaid hint at a time: how the last gap felt and the tolerances, never the exact beat length. The 15 points are a debt deducted from the next round that banks; it survives retry, quitting (`bpm`, `challenge off`, `example`), `reset` and losing, so it cannot be shed. Refused outside a challenge.                                              |
| `reset` / `restart`   | Clears the game, score and tap run, keeping tempo, signature, accents, listed beats, seed and any unpaid hint debt.                                                                                                                                                                                                                                                                     |

BPM counts beats of the time signature's own unit, so 6/8 at 120 BPM is 120 eighth notes a minute.

Taps must come in order. A gap under 200 ms is faster than 300 BPM and is refused, with the run left as it was. A gap over 3 seconds starts a new run. The run keeps its latest nine taps, so the tempo is the average of up to eight intervals.

Challenge scoring: accuracy is 100 minus the mean gap error as a percentage of the target beat, the streak counts trailing gaps within 8% of the beat, and the grade is S at 97%+, A at the goal, B at 80%+, C at 70%+, D at 60%+, E at 50%+, else F — every grade is reachable at judgment (provisional until the required gaps are in, pending before the first gap). A round starts at five taps averaging at least 90% accuracy; every two levels raise the goal by a point (to 95%) and every three levels add a required gap (to eight). The round is judged the moment the required gaps are in and then locks: a pass banks points (accuracy plus 5 per streak gap plus 10 per level, minus any unpaid hint debt, which banking pays off), a miss costs one of three lives, and losing the last life is game over until `challenge` starts fresh (still carrying any hint debt). Sending more taps than the round needs is refused, a long gap counts as the bad gap it is instead of resetting the run, and re-challenging always starts a fresh game, so points cannot be farmed or re-earned; `next` is the only way to carry a score forward. While a challenge runs the tempo stays on the target instead of following the taps and exact beat times are hidden; `bpm` or `challenge off` ends the game and returns to the plain metronome, and `challenge` restarts it fresh — the DANGER line says so in the panel.

Tempo is kept in hundredths of a BPM and times in hundredths of a millisecond. Each beat's start is computed from zero and rounded half up, so long lists never drift. The app makes no network requests.

## Snapshots

`snapshot` ([`core/App.roc`](core/App.roc) L790–L791) encodes the state as eight space-separated fields:
`metronome <bpm> <beats>/<unit> <accents> <taps> <show> <target>
<score>,<lives>,<level>,<hints>,<seed>,<check>`, where
`<accents>` and `<taps>` are comma-separated lists or `-` when empty,
`<target>` is the challenge tempo or `0` for none, and `<check>` is a
tamper-evident checksum over every field, so editing the score (or any
field) without recomputing it restores fresh; the score is also bounded
by what the encoded level could reachably have banked (at most one
banked round per level plus the current one, each paying at most
140 + 10 per level, plus win bonuses that need a climb back to 240 BPM
between them), and unreachable combinations such as a cleared round at
zero lives are rejected, so an inflated or impossible state is refused
even with a recomputed checksum. A hint debt with no challenge in
progress is a reachable state and round-trips. `restore` ([`core/App.roc`](core/App.roc) L802–L849, accepting 6-, 7-, or 8-field snapshots at L806 and rejecting `lives == 0` when `challenge_done` at L842) replays the
fields through `sig`, `bpm`, `accent`, `challenge` (before the taps, so they
score rather than set the tempo), `taps`, and `beats` from `init(0)`, applies
the arcade field, and checks that `snapshot(state) == text`; otherwise it
falls back to `init(0)`. Legacy six-field snapshots without `<target>` and
seven-field snapshots without the arcade field still restore exactly as
before, with arcade defaults (score 0, three lives, level 1, no hint used,
seed 0) — including legacy challenge runs of up to nine taps.

### Records & Status-Wrapped Snapshots

- **Records (`core/App.roc:142-143`):** `records = |model| Panel.records(panel(model))` delegates to [`Panel.records`](../../packages/id-app-kit/Panel.roc) (`Panel.roc:189-190, 202-227`), emitting JSON with `app_id` (`"metronome-tap-tempo"`), `message` (`Str`), `ok` (`Bool`), and `lines` (`List(Str)`), with a `"{}"` fallback if JSON encoding fails.
- **Status-wrapped snapshots (`core/App.roc:20`):** `program = Panel.keep_status(...)` (`Panel.roc:154-200`) appends `\n#status <1|0> <escaped_message>` to `program.snapshot` so `restore` preserves `message` and `ok` whenever the inner snapshot body round-trips cleanly, while remaining backward-compatible with legacy snapshots lacking `#status`.

## Manifest and capabilities

In [`app.toml`](app.toml), `metronome-tap-tempo` (`name = "Metronome & Tap Tempo"`, `version = "0.1.0"`, `[program]` `kind = "roc-world"`, `source = "program/"`)
declares `primary_genre = "calculator"`,
`genres = ["calculator", "everyday-tool"]`, `route = "/metronome-tap-tempo"`
(`mode = "adapter"`), `supported = ["roc-world", "roc-web-wasm", "roc-stdio",
"roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`,
`default_surface = "semantic"`, `line_mode = true`,
`wasm_bundle = "web/metronome-tap-tempo-web.wasm"`, `purity = "pure"`, and
`permissions = []`. `wants` returns `"{}"`.

### Manifest (`app.toml`) Audit

| Field                                     | Declared in `app.toml`                                                                                                | Source & Contract Verification                                                                                                               |
| ----------------------------------------- | --------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------- |
| `app.id` / `name` / `version`             | `metronome-tap-tempo` / `Metronome & Tap Tempo` / `0.1.0`                                                             | Matches `title` (`L65`) and `app_id` (`L66`) in [`core/App.roc`](core/App.roc) (`91` inline `expect` checks)                                 |
| `app.primary_genre` / `genres`            | `calculator` / `["calculator", "everyday-tool"]`                                                                      | Matches calculator catalog metadata in [`app.toml`](app.toml) (`app.toml:6-7`)                                                               |
| `program.kind` / `source`                 | `roc-world` / `program/`                                                                                              | [`program/main.roc`](program/main.roc) (`L10`) exposes `App.program` (`core/App.roc:10-20`, wrapped via `Panel.keep_status`)                 |
| `interfaces.web`                          | `mode = "adapter"`, `route = "/metronome-tap-tempo"`                                                                  | [`web/main.roc`](web/main.roc) (`L10`) exposes `App.program`; builds `web/metronome-tap-tempo-web.wasm`                                      |
| `platforms.supported`                     | 8 targets (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) | [`stdio/main.roc`](stdio/main.roc) (`L10`) exposes `App.stdio_program` (`core/App.roc:22-31`); build scripts in `program/`, `web/`, `stdio/` |
| `platforms.default_surface` / `line_mode` | `semantic` / `true`                                                                                                   | Semantic panel output with line-oriented command interface in `core/App.roc`                                                                 |
| `platforms.purity` / `permissions`        | `pure` / `[]` (`app.toml:22-23`)                                                                                      | Matches `wants = \|_model\| "{}"` in [`core/App.roc`](core/App.roc) (`L127-128`)                                                             |

## Build and test

From the repository root (remote CI is the supported verification path; `core/App.roc` has 1,188 lines and 91 col-0 `expect` checks at `L853–1188`, re-audited line-by-line against `app.toml` on `2027-01-02T09:03:21Z` / `2027-01-02T03:03:21-06:00` at `b8db97568e` by `Gemini` [executing runtime exposes only the generic name `Gemini`], seed `Gemini|2027-01-02T09:03:21Z` — 0 manifest/source drift; `compiled_by_producer: false`):

```sh
nix develop ./pkgs/id --command roc check pkgs/id/apps/metronome-tap-tempo/core/App.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/metronome-tap-tempo/core/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/metronome-tap-tempo/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/metronome-tap-tempo/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/metronome-tap-tempo/stdio/main.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/metronome-tap-tempo/core/main.roc
nix develop ./pkgs/id --command python3 -I pkgs/id/scripts/roc_app_census.py --check --app metronome-tap-tempo
nix develop ./pkgs/id --command bash pkgs/id/apps/metronome-tap-tempo/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/metronome-tap-tempo/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/metronome-tap-tempo/stdio/build.sh
node pkgs/id/apps/metronome-tap-tempo/test-web.mjs
```

The build scripts emit `program/metronome-tap-tempo.wasm`,
`web/metronome-tap-tempo-web.wasm`, and `stdio/metronome-tap-tempo-stdio`.

## Host ABI & Platform Contracts

- **Canonical ABI specs**: [roc-world/ABI.md](../../examples/roc-world/ABI.md) (Wasm32 8-callback Plaza guest ABI v1: 16 `plaza_*` exports + `memory`, `plaza_abi_version() -> 1`, plus paired profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`, compiled to `program/metronome-tap-tempo.wasm`), [roc-web-wasm/ABI.md](../../examples/roc-web-wasm/ABI.md) (browser Web Wasm ABI v1: 14 `web_*` exports + `memory`, `web_abi_version() -> 1`, 12 required + 2 optional diagnostic exports), and [roc-stdio/README.md](../../examples/roc-stdio/README.md) (stdio host adapter driven by [stdio_host.zig](../../examples/roc-stdio/host/src/stdio_host.zig)).
- **Capabilities (`wants`) protocol**: [WANTS_PROTOCOL.md](../../crates/id-caps/WANTS_PROTOCOL.md) and [roc-world/ABI.md#capability-protocol](../../examples/roc-world/ABI.md#capability-protocol) — `wants` in [core/App.roc](core/App.roc) (`core/App.roc:127-128`, `wants = |_model| "{}"`, wrapped via `Panel.keep_status`) returns `"{}"` unconditionally, matching `purity = "pure"` and `permissions = []` in [app.toml](app.toml) (`app.toml:22-23`).
- **Platform bindings**:
  - [program/main.roc](program/main.roc) — binds `App.program` (`core/App.roc:10-20`) to [roc-world/platform.roc](../../examples/roc-world/platform.roc).
  - [web/main.roc](web/main.roc) — binds `App.program` to [roc-web-wasm/platform.roc](../../examples/roc-web-wasm/platform.roc) (`wasm_bundle = "web/metronome-tap-tempo-web.wasm"`).
  - [stdio/main.roc](stdio/main.roc) — binds `App.stdio_program` (`core/App.roc:22-31`) to [roc-stdio/platform.roc](../../examples/roc-stdio/platform.roc).
- **Manifest parity ([app.toml](app.toml))**:
  - `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []`.

## Scheduled CI coverage

Scheduled validation for `pkgs/id` is tracked in the [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md), runs via [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (`id`, daily at `08:41 UTC` via `41 8 * * *`, plus `workflow_dispatch`, with `5`–`60` minute per-job timeouts) and [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (daily at `07:17 UTC` via `17 7 * * *`, plus `workflow_dispatch`, invoking [`roc_app_census.py`](../../scripts/roc_app_census.py)), and follows [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md).

### Manifest (`app.toml`) Audit

- **Run:** `20270102-110232z` (`2027-01-02T11:02:32Z` / `2027-01-02T05:02:32-06:00`)
- **Model:** `Gemini (executing runtime exposes only the generic name Gemini)`
- **Selection seed:** `Gemini|2027-01-02T11:02:32Z`
- **Base SHA:** `3dba1da61b7c75642b1f5b9a8ae0aa4eb465cbf9`
- **Parity:** `id = "metronome-tap-tempo"`, `name = "Metronome & Tap Tempo"`, `version = "0.1.0"`, `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/metronome-tap-tempo-web.wasm"`, `purity = "pure"`, `permissions = []`; matches `core/App.roc` (`1,188` lines, `91` col-0 `expect` checks at `L853-1188`, `program` `L10-20`, `stdio_program` `L22-31`, `title`/`app_id` `L65-66`, `wants` `L127-128`, `records` `L142-143`), `program/main.roc:10`, `web/main.roc:10`, `stdio/main.roc:10`, `program/build.sh:16`, `web/build.sh:16`, and `stdio/build.sh:14`; zero code drift.
- **Status:** Producer-complete and statically audited (`compiled_by_producer: false`).
