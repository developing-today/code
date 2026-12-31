# id-midway-kit

The save, replay and result plumbing that seeded one-seat Midway games share.
It is pure Roc: it reads no clock, file or host. [`package.roc`](package.roc) exports five modules ([`Tape.roc`](Tape.roc),
[`Record.roc`](Record.roc), [`Inspect.roc`](Inspect.roc),
[`CommandLog.roc`](CommandLog.roc), and [`HistorySave.roc`](HistorySave.roc)).
Its dependencies are [id-json](../id-json/README.md) (`json: "../id-json/package.roc"`)
for string escaping and the pure
[roc-world helpers](../../examples/roc-world/package.roc)
(`lib: "../../examples/roc-world/package.roc"`) for canonical integer parsing
and JSON replay.

```roc
import kit.Tape
import kit.Record

snapshot = |m| Tape.write("WT1", m.seed, m.difficulty, m.path)
restore = |text| Tape.replay(text, "WT1", { seeds: 90, levels: 3, budget: 900 }, start, |m, key| update(m, 1, key), snapshot) ?? init(0)
records = |m| Record.completion({ app_id: "window-tax", title: "Window Tax", phase: m.phase, level: level_name(m), difficulty: m.difficulty, score: points(m), fields: [{ name: "marks", value: m.marks }] })
```

## Tape

A save is a tag, the seed plus 10 as two digits, the level as one digit, then
every key the game accepted. Seeds therefore run from 0 to 89 and levels from 1
to 9.

- `Tape.Header` (`{ seed : U64, difficulty : U64, keys : Str }`) and
  `Tape.Limits` (`{ seeds : U64, levels : U64, budget : U64 }`) define the
  decoded header and validation bounds.
- `Tape.write(tag, seed, difficulty, keys)` builds that text.
- `Tape.read(text, tag, limits)` reads it back as a `Tape.Header`. It returns `Err(BadLength)` for
  a text shorter than the header or longer than the header plus
  `limits.budget` keys, `Err(WrongTag)` for another tag, `Err(BadSeed)` for a
  seed at or past `limits.seeds`, and `Err(BadLevel)` for a level outside 1 to
  `limits.levels`.
- `Tape.play(state, keys, step)` feeds each byte of `keys` to `step` as a
  one-character key.
- `Tape.replay(text, tag, limits, start, step, snapshot)` reads the header,
  starts that game, replays the keys, and returns the state only when it saves
  back to exactly the same text. Any other text, including a tape with a key
  the game would ignore, returns `Err(Refused)`, so a game falls back to its
  fresh start with `?? init(0)`.
- `Tape.write_seed(tag, seed, keys)` and
  `Tape.replay_seed(text, tag, { seeds, budget }, start, step, snapshot)` are
  the same pair for a save with no level digit. `start` then takes only the
  seed.

## Record

`Record.completion(c)` accepts a `Record.Completion`
(`{ app_id : Str, title : Str, phase : Str, level : Str, difficulty : U64, score : U64, fields : List(Field) }`)
and renders the JSON object a one-seat Midway playthrough reads:

```json
{
  "seat": 1,
  "humans": 1,
  "difficulty": 1,
  "cpu": false,
  "score": 42,
  "p1": 42,
  "<field>": 0,
  "app_result": {
    "app_id": "window-tax",
    "result_kind": "completion",
    "players": ["p1"],
    "score": 42,
    "outcome": "won",
    "summary": "Window Tax won on Easy, 42 points"
  }
}
```

Each extra entry in `fields` is a `Record.Field` (`{ name : Str, value : U64 }`)
emitted in the order given after `p1` (games with signed or non-`U64` record
fields keep their own record renderer). Every text field is escaped as a JSON
string via `id-json`.

## Consumers

100 Midway games under `pkgs/id/apps/` import `id-midway-kit` (all 100 use
`Inspect.stdio` in `stdio/main.roc`):

- **`Tape` and `Record` (20):** `artillery-wind`, `berzerk-rooms`, `binairo`,
  `bomber-arena`, `bridge-builder`, `centipede-trail`, `elevator-dispatch`,
  `fish-tank-sim`, `lantern-logic`, `marble-roll`, `maze-race`, `mirror-market`,
  `orbit-arcade`, `particle-playground`, `river-crossing`, `shikaku`,
  `tents-and-trees`, `tower-defense-grid`, `wildfire-spread`, and `window-tax`.
- **`Tape` without `Record` (4, keeping custom record renderers such as
  `minesweeper`'s signed count):** `cave-copter`, `domino-topple`,
  `lemming-rescue`, and `minesweeper`.
- **`Record` without `Tape` (6):** `burrow-bell`, `orbit-sweep`, `pipe-puzzle`,
  `reef-rush`, `ribbon-rush`, and `volt-vault`.
- **`Inspect` only (70):** 70 additional Midway games importing `id-midway-kit`
  solely for `Inspect.stdio` in `stdio/main.roc`.


## Inspect

`Inspect.stdio(game)` turns a game program `{ init, update, view, records }`
into the stdio platform's `{ init, update, view }`. Each line goes to
`game.update` as player 1's key, and the line `records` shows
`game.records` once in place of the board. A game's `stdio/main.roc` is then:

```roc
app [program] {
    pf: platform "../../../examples/roc-stdio/platform.roc",
    game: "../game/main.roc",
    midway: "../../../packages/id-midway-kit/package.roc",
}

import game.Game
import midway.Inspect

Model : { state : Game.State, inspect : Bool }

program = Inspect.stdio(Game.program)
```

`Inspect.stdio_resettable(game)` does the same, and also shows the records on
`state` and starts over from seed 0 on `reset`.

`Inspect.stdio_full(game, app_id)` is for games with a save: `state` and
`records` show the records, `snapshot` shows the save text,
`restore <text>` loads one, `view` returns to the board, and `quit` or `exit`
prints `BYE <app_id>`. Its model is `{ state, inspect : U64 }`.

`Inspect.stdio_turns(game, app_id, summary, seat)` is the line protocol of
two-seat board games. Every line gets a reply that ends in `summary(state)`:
`READY` on start, `OK` for an empty line, `BYE` on `quit` or `exit`, and
`RESET` on `reset` or `RESET`. `records` and `state` show the records. Any
other line is a move by `seat(state)`. The reply is `OK <app_id> move=<line>`
when the game's snapshot changes, and `ERR: move refused <line>` when it
does not. The game needs `init`, `update`, `records` and `snapshot`. Its
model is `{ game, reply }`.

`Inspect.stdio_status(game, app_id, summary, status)` is the same kind of
adapter for live games: `READY` and `BYE` end in `summary(state)`, `view`
shows the board, `records` and `state` show the records, and any other line
is player 1's input answered with `OK <status(next)>`.

## Small rules

- `Record.level_name(difficulty)` is the word a game shows for its level:
  Easy for 1, Normal for 2 and Hard for anything else.
- `Tape.capped(model, max_path)` turns a game still `in_progress` into
  `lost` once its key path reaches `max_path` keys.

## CommandLog

Some games save every command they accepted rather than every key:
`CommandLog.write(tag, seed, log)` gives `AS1:42:2:fire;wait`, and
`CommandLog.restore(text, tag, max_count, start, step, snapshot)` replays it
from the seed. A seed of 1,000,000 or more, a count over `max_count` or not
matching the commands, an empty command, or a replay that saves back
differently all give `start(0)`.

## HistorySave

Puzzles that save their seed, every command and a hash use
`HistorySave.write(seed, history, hash)`, which gives
`{"version":1,"seed":7,"history":["bulb A2"],"hash":"219"}`, and
`HistorySave.restore(text, start, step, history_of, hash_of)`. Restoring
replays the history from the seed and keeps the result only when every
command changed the game, the replayed history matches and the hash agrees;
anything else gives `start(0)`.

A game that answers a refused command with a notice but does not tape the
refusal can keep that one line beside the save, so a world host that restores
the save publishes the same records (#32066):

```roc
snapshot = |model| HistorySave.with_note(snapshot_body(model), "notice", model.notice)
restore = |text| HistorySave.keep_note(text, "notice", restore_body(text), |m| m.notice, |m, note| { ..m, notice: note }, snapshot)
```

`keep_note` keeps the note only when the text is exactly the save of the
noted game, so an edited or refused save restores as `restore_body` left it,
and a save written before the note existed keeps the replayed note.

`with_list` and `keep_list` do the same for a list of lines, such as the audio
cues of the last frame:

```roc
snapshot = |model| HistorySave.with_list(snapshot_body(model), "audio_cues", model.cues)
restore = |text| HistorySave.keep_list(text, "audio_cues", restore_body(text), |m| m.cues, |m, cues| { ..m, cues }, snapshot)
```

## Testing

Run with the repository-pinned Roc compiler from the repository root:

```sh
nix develop ./pkgs/id --command roc check pkgs/id/packages/id-midway-kit/package.roc
nix develop ./pkgs/id --command roc check pkgs/id/packages/id-midway-kit/tests/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-midway-kit/package.roc
nix develop ./pkgs/id --command roc test pkgs/id/packages/id-midway-kit/tests/package.roc
```

The [package manifest](package.roc) has 0 inline `expect` checks across its 5 library modules, and the [consumer test manifest](tests/package.roc) (`kit: "../package.roc"`) exposes [`tests/Consumer.roc`](tests/Consumer.roc) (33 `expect`s).

## Host ABI & Platform Contract

- **Pure Roc library boundary:** [`package.roc`](package.roc) declares `package [Tape, Record, Inspect, CommandLog, HistorySave] { json: "../id-json/package.roc", lib: "../../examples/roc-world/package.roc" }` with only pure Roc sibling package dependencies (`json` and `lib`), zero host imports, and zero runtime capabilities.
- **Distinct from host-bound app contracts:** Unlike Wasm guests targeting [`pkgs/id/examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md) (Plaza ABI v1) or [`pkgs/id/examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) (Web Wasm ABI v1), or native stdio apps targeting [`pkgs/id/examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md), this package exports no host entry points (`layout`, `records`, `snapshot`, `restore`) and declares no capability `wants` (see [`pkgs/id/crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)).

## Scheduled Checks & Fleet Registry

Recurring CI verification covering the shared `id-midway-kit` Roc package (`pkgs/id/packages/id-midway-kit`) is cataloged in the [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md):

- [ID Roc Game Checks](../../../../.github/workflows/id-roc-game.yml) (`id roc game`, daily at `07:17 UTC` via `17 7 * * *` and on `workflow_dispatch`; `5`–`180` minute per-job timeouts)
- [ID Workspace Checks](../../../../.github/workflows/id-check.yml) (`id`, daily at `08:41 UTC` via `41 8 * * *` and on `workflow_dispatch`; `5`–`60` minute per-job timeouts)
- [Patch-Series Exchange Protocol](../../../../doc/living/patch-series-exchange.md) — governs producer/consumer patch bundles for `pkgs/id/` changes.
